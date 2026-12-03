//! Parquet row-group export.
use super::fields::{FieldValue, Projection, RecordValues};
use super::{ExportStats, Exporter, ensure_parent_dir};
use crate::config::{ParquetCompression, ParquetExporterConfig};
use crate::error::{Error, ExportError, Result};
use crate::infrastructure::io_diagnostic;
use crate::model::LogRecord;
use crate::pipeline::OutputField;
use arrow_array::builder::{Int32Builder, Int64Builder, StringBuilder};
use arrow_array::{ArrayRef, RecordBatch};
use arrow_schema::{DataType, Field, Schema, SchemaRef};
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;
use std::fs::{File, OpenOptions};
use std::path::PathBuf;
use std::sync::Arc;

const MAX_BUFFERED_BYTES: usize = 64 * 1024 * 1024;
// Feed the encoder regularly while the parser reads ahead. ArrowWriter combines
// these batches into physical row groups according to the configured limits.
const ARROW_BATCH_ROWS: usize = 1024;

enum ColumnBuffer {
    Utf8(StringBuilder),
    Int32(Int32Builder),
    Int64(Int64Builder),
}

impl ColumnBuffer {
    fn with_capacity(data_type: &DataType, capacity: usize) -> Self {
        match data_type {
            DataType::Int32 => Self::Int32(Int32Builder::with_capacity(capacity)),
            DataType::Int64 => Self::Int64(Int64Builder::with_capacity(capacity)),
            DataType::Utf8 => Self::Utf8(StringBuilder::with_capacity(
                capacity,
                capacity.saturating_mul(16),
            )),
            _ => unreachable!("unsupported export column type {data_type}"),
        }
    }

    fn take_array(&mut self) -> ArrayRef {
        match self {
            Self::Utf8(values) => Arc::new(values.finish()),
            Self::Int32(values) => Arc::new(values.finish()),
            Self::Int64(values) => Arc::new(values.finish()),
        }
    }
}

pub struct ParquetExporter {
    path: PathBuf,
    overwrite: bool,
    compression: ParquetCompression,
    row_group_rows: usize,
    writer: Option<ArrowWriter<File>>,
    schema: Option<SchemaRef>,
    columns: Vec<ColumnBuffer>,
    buffered_rows: usize,
    buffered_bytes: usize,
    stats: ExportStats,
    pub(super) projection: Projection,
}

impl std::fmt::Debug for ParquetExporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParquetExporter")
            .field("path", &self.path)
            .field("compression", &self.compression)
            .field("row_group_rows", &self.row_group_rows)
            .field("buffered_rows", &self.buffered_rows)
            .field("buffered_bytes", &self.buffered_bytes)
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl ParquetExporter {
    #[must_use]
    pub fn from_config(config: &ParquetExporterConfig) -> Self {
        Self {
            path: PathBuf::from(&config.file),
            overwrite: config.overwrite,
            compression: config.compression,
            row_group_rows: config.row_group_rows,
            writer: None,
            schema: None,
            columns: Vec::new(),
            buffered_rows: 0,
            buffered_bytes: 0,
            stats: ExportStats::new(),
            projection: Projection::from_config(None, true),
        }
    }

    fn build_schema(fields: &[OutputField]) -> SchemaRef {
        let fields = fields
            .iter()
            .map(|&field| {
                let (data_type, nullable) = match field {
                    OutputField::Ep => (DataType::Int32, false),
                    OutputField::ExecTimeMs
                    | OutputField::RowCount
                    | OutputField::ExecId
                    | OutputField::ExecTimeUs => (DataType::Int64, true),
                    OutputField::Tag | OutputField::NormalizedSql => (DataType::Utf8, true),
                    _ => (DataType::Utf8, false),
                };
                Field::new(field.name(), data_type, nullable)
            })
            .collect::<Vec<_>>();
        Arc::new(Schema::new(fields))
    }

    fn compression(&self) -> Compression {
        match self.compression {
            ParquetCompression::Zstd => {
                Compression::ZSTD(ZstdLevel::try_new(1).expect("zstd level 1 is always valid"))
            }
            ParquetCompression::Snappy => Compression::SNAPPY,
            ParquetCompression::Uncompressed => Compression::UNCOMPRESSED,
        }
    }

    fn append_record(&mut self, sqllog: &LogRecord, normalized: Option<&str>) {
        let values = RecordValues::new(sqllog, normalized);
        for (column, &field) in self.columns.iter_mut().zip(&self.projection.fields) {
            match (column, values.get(field)) {
                (ColumnBuffer::Utf8(buffer), FieldValue::Text(value) | FieldValue::Sql(value)) => {
                    buffer.append_option(value);
                }
                (ColumnBuffer::Int32(buffer), FieldValue::Ep(value)) => {
                    buffer.append_value(i32::from(value));
                }
                (ColumnBuffer::Int64(buffer), FieldValue::Integer(value)) => {
                    buffer.append_option(value);
                }
                _ => unreachable!("column buffer matches the schema for {field:?}"),
            }
        }
        self.buffered_rows += 1;
        self.buffered_bytes += sqllog.ts.len()
            + sqllog.sess_id.len()
            + sqllog.thrd_id.len()
            + sqllog.username.len()
            + sqllog.trxid.len()
            + sqllog.statement.len()
            + sqllog.appname.len()
            + sqllog.client_ip.len()
            + sqllog.tag.as_ref().map_or(0, String::len)
            + sqllog.sql.len()
            + normalized.map_or(0, str::len)
            + 32;
    }

    fn flush_batch(&mut self) -> Result<()> {
        if self.buffered_rows == 0 {
            return Ok(());
        }
        let arrays = self
            .columns
            .iter_mut()
            .map(ColumnBuffer::take_array)
            .collect();
        let schema = self.schema.as_ref().expect("initialized schema").clone();
        let batch = RecordBatch::try_new(schema, arrays).map_err(|e| {
            self.write_error(format!(
                "build record batch failed: {}",
                io_diagnostic::describe_source(&e)
            ))
        })?;
        let path = self.path.clone();
        self.writer
            .as_mut()
            .ok_or_else(|| {
                Error::Export(ExportError::WriteFailed {
                    path: path.clone(),
                    reason: "not initialized".to_string(),
                })
            })?
            .write(&batch)
            .map_err(|e| {
                Error::Export(ExportError::WriteFailed {
                    path,
                    reason: format!(
                        "write row group failed: {}",
                        io_diagnostic::describe_source(&e)
                    ),
                })
            })?;
        self.buffered_rows = 0;
        self.buffered_bytes = 0;
        Ok(())
    }

    fn write_error(&self, reason: String) -> Error {
        Error::Export(ExportError::WriteFailed {
            path: self.path.clone(),
            reason,
        })
    }
}

impl Exporter for ParquetExporter {
    fn initialize(&mut self) -> Result<()> {
        ensure_parent_dir(&self.path).map_err(|e| self.write_error(io_diagnostic::describe(&e)))?;
        let file = OpenOptions::new()
            .write(true)
            .create(self.overwrite)
            .create_new(!self.overwrite)
            .truncate(self.overwrite)
            .open(&self.path)
            .map_err(|e| {
                self.write_error(format!(
                    "open failed: {}",
                    io_diagnostic::describe_source(&e)
                ))
            })?;

        let schema = Self::build_schema(&self.projection.fields);
        let properties = WriterProperties::builder()
            .set_compression(self.compression())
            .set_max_row_group_row_count(Some(self.row_group_rows))
            .set_max_row_group_bytes(Some(MAX_BUFFERED_BYTES))
            .build();
        let writer = ArrowWriter::try_new(file, schema.clone(), Some(properties)).map_err(|e| {
            self.write_error(format!(
                "initialize writer failed: {}",
                io_diagnostic::describe_source(&e)
            ))
        })?;
        let capacity = self.row_group_rows.min(ARROW_BATCH_ROWS);
        self.columns = schema
            .fields()
            .iter()
            .map(|field| ColumnBuffer::with_capacity(field.data_type(), capacity))
            .collect();
        self.schema = Some(schema);
        self.writer = Some(writer);
        Ok(())
    }

    fn export(&mut self, sqllog: &LogRecord) -> Result<()> {
        self.export_one_normalized(sqllog, None)
    }

    fn export_one_normalized(
        &mut self,
        sqllog: &LogRecord,
        normalized: Option<&str>,
    ) -> Result<()> {
        if self.writer.is_none() {
            return Err(self.write_error("not initialized".to_string()));
        }
        self.append_record(sqllog, normalized);
        self.stats.record_success();
        if self.buffered_rows >= self.row_group_rows.min(ARROW_BATCH_ROWS)
            || self.buffered_bytes >= MAX_BUFFERED_BYTES
        {
            self.flush_batch()?;
        }
        Ok(())
    }

    fn finalize(&mut self) -> Result<()> {
        self.flush_batch()?;
        if let Some(writer) = self.writer.take() {
            writer.close().map_err(|e| {
                self.write_error(format!(
                    "finalize failed: {}",
                    io_diagnostic::describe_source(&e)
                ))
            })?;
        }
        Ok(())
    }

    fn stats_snapshot(&self) -> Option<ExportStats> {
        Some(self.stats)
    }
}

impl Drop for ParquetExporter {
    fn drop(&mut self) {
        if self.writer.is_some() {
            let _ = self.finalize();
        }
    }
}

#[cfg(all(test, feature = "sqllog"))]
#[path = "../../../tests/unit/infrastructure/output/parquet.rs"]
mod tests;
