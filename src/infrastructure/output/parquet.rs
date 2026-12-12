//! Parquet file lifecycle and row-group settings.
mod batch;

use super::fields::Projection;
use super::{ExportStats, Exporter, ensure_parent_dir, write_error, write_failure};
use crate::config::{ParquetCompression, ParquetExporterConfig};
use crate::error::Result;
use crate::infrastructure::io_diagnostic;
use crate::model::LogRecord;
use batch::ArrowBatch;
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

const MAX_BUFFERED_BYTES: usize = 64 * 1024 * 1024;
// ArrowWriter combines batches into physical row groups according to the configured limits.
const ARROW_BATCH_ROWS: usize = 1024;

struct ParquetWriter {
    encoder: ArrowWriter<File>,
    batch: ArrowBatch,
}

impl ParquetWriter {
    fn flush_batch(&mut self, path: &Path) -> Result<()> {
        if let Some(batch) = self
            .batch
            .take()
            .map_err(|e| write_failure(path, "build record batch", &e))?
        {
            self.encoder
                .write(&batch)
                .map_err(|e| write_failure(path, "write row group", &e))?;
        }
        Ok(())
    }
}

pub struct ParquetExporter {
    path: PathBuf,
    overwrite: bool,
    compression: ParquetCompression,
    row_group_rows: usize,
    writer: Option<ParquetWriter>,
    stats: ExportStats,
    pub(super) projection: Projection,
}

impl std::fmt::Debug for ParquetExporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let batch = self.writer.as_ref().map(|writer| &writer.batch);
        f.debug_struct("ParquetExporter")
            .field("path", &self.path)
            .field("compression", &self.compression)
            .field("row_group_rows", &self.row_group_rows)
            .field("buffered_rows", &batch.map_or(0, |b| b.rows))
            .field("buffered_bytes", &batch.map_or(0, |b| b.bytes))
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl ParquetExporter {
    #[must_use]
    pub fn from_config(config: &ParquetExporterConfig) -> Self {
        Self::with_projection(config, Projection::default())
    }

    pub(super) fn with_projection(config: &ParquetExporterConfig, projection: Projection) -> Self {
        Self {
            path: PathBuf::from(&config.file),
            overwrite: config.overwrite,
            compression: config.compression,
            row_group_rows: config.row_group_rows,
            writer: None,
            stats: ExportStats::new(),
            projection,
        }
    }

    fn properties(&self) -> WriterProperties {
        let compression = match self.compression {
            ParquetCompression::Zstd => {
                Compression::ZSTD(ZstdLevel::try_new(1).expect("zstd level 1 is always valid"))
            }
            ParquetCompression::Snappy => Compression::SNAPPY,
            ParquetCompression::Uncompressed => Compression::UNCOMPRESSED,
        };
        WriterProperties::builder()
            .set_compression(compression)
            .set_max_row_group_row_count(Some(self.row_group_rows))
            .set_max_row_group_bytes(Some(MAX_BUFFERED_BYTES))
            .build()
    }
}

impl Exporter for ParquetExporter {
    fn initialize(&mut self) -> Result<()> {
        ensure_parent_dir(&self.path)
            .map_err(|e| write_error(&self.path, io_diagnostic::describe(&e)))?;
        let file = OpenOptions::new()
            .write(true)
            .create(self.overwrite)
            .create_new(!self.overwrite)
            .truncate(self.overwrite)
            .open(&self.path)
            .map_err(|e| write_failure(&self.path, "open", &e))?;

        let batch = ArrowBatch::new(&self.projection.fields, self.row_group_rows);
        let encoder = ArrowWriter::try_new(file, batch.schema.clone(), Some(self.properties()))
            .map_err(|e| write_failure(&self.path, "initialize writer", &e))?;
        self.writer = Some(ParquetWriter { encoder, batch });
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
        let writer = self
            .writer
            .as_mut()
            .ok_or_else(|| write_error(&self.path, "not initialized"))?;
        writer.batch.append(sqllog, normalized);
        self.stats.record_success();
        if writer.batch.is_full() {
            writer.flush_batch(&self.path)?;
        }
        Ok(())
    }

    fn finalize(&mut self) -> Result<()> {
        if let Some(writer) = &mut self.writer {
            writer.flush_batch(&self.path)?;
        }
        if let Some(writer) = self.writer.take() {
            writer
                .encoder
                .close()
                .map_err(|e| write_failure(&self.path, "finalize", &e))?;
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
