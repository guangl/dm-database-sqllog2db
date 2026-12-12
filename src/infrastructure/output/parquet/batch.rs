//! Convert projected records into bounded Arrow batches without touching the output file.
use super::super::fields::{FieldValue, RecordValues};
use super::{ARROW_BATCH_ROWS, MAX_BUFFERED_BYTES};
use crate::model::LogRecord;
use crate::pipeline::{FieldKind, OutputField};
use arrow_array::builder::{Int32Builder, Int64Builder, StringBuilder};
use arrow_array::{ArrayRef, RecordBatch};
use arrow_schema::{ArrowError, DataType, Field, Schema, SchemaRef};
use std::sync::Arc;

enum ColumnBuffer {
    Utf8(StringBuilder),
    Int32(Int32Builder),
    Int64(Int64Builder),
}

impl ColumnBuffer {
    /// Derive each Arrow field and its matching builder together.
    fn for_field(field: OutputField, capacity: usize) -> (Field, (OutputField, Self)) {
        let (data_type, nullable, buffer) = match field.kind() {
            kind @ (FieldKind::Text | FieldKind::OptionalText) => (
                DataType::Utf8,
                kind == FieldKind::OptionalText,
                Self::Utf8(StringBuilder::with_capacity(
                    capacity,
                    capacity.saturating_mul(16),
                )),
            ),
            FieldKind::ExecutionPoint => (
                DataType::Int32,
                false,
                Self::Int32(Int32Builder::with_capacity(capacity)),
            ),
            FieldKind::Metric => (
                DataType::Int64,
                true,
                Self::Int64(Int64Builder::with_capacity(capacity)),
            ),
        };
        (
            Field::new(field.name(), data_type, nullable),
            (field, buffer),
        )
    }

    fn append(&mut self, value: FieldValue<'_>) {
        match (self, value) {
            (Self::Utf8(buffer), FieldValue::Text(value) | FieldValue::Sql(value)) => {
                buffer.append_option(value);
            }
            (Self::Int32(buffer), FieldValue::Ep(value)) => buffer.append_value(i32::from(value)),
            (Self::Int64(buffer), FieldValue::Integer(value)) => buffer.append_option(value),
            _ => unreachable!("column type matches the projected value"),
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

pub(super) struct ArrowBatch {
    pub(super) schema: SchemaRef,
    columns: Vec<(OutputField, ColumnBuffer)>,
    row_limit: usize,
    pub(super) rows: usize,
    pub(super) bytes: usize,
}

impl ArrowBatch {
    pub(super) fn new(fields: &[OutputField], row_group_rows: usize) -> Self {
        let row_limit = row_group_rows.min(ARROW_BATCH_ROWS);
        let (schema, columns): (Vec<_>, _) = fields
            .iter()
            .map(|&field| ColumnBuffer::for_field(field, row_limit))
            .unzip();
        Self {
            schema: Arc::new(Schema::new(schema)),
            columns,
            row_limit,
            rows: 0,
            bytes: 0,
        }
    }

    pub(super) fn append(&mut self, record: &LogRecord, normalized: Option<&str>) {
        let values = RecordValues::new(record, normalized);
        for (field, column) in &mut self.columns {
            column.append(values.get(*field));
        }
        self.rows += 1;
        // Keep the byte threshold based on the source record, independent of column order.
        self.bytes += record.ts.len()
            + record.sess_id.len()
            + record.thrd_id.len()
            + record.username.len()
            + record.trxid.len()
            + record.statement.len()
            + record.appname.len()
            + record.client_ip.len()
            + record.tag.as_ref().map_or(0, String::len)
            + record.sql.len()
            + normalized.map_or(0, str::len)
            + 32;
    }

    pub(super) fn is_full(&self) -> bool {
        self.rows >= self.row_limit || self.bytes >= MAX_BUFFERED_BYTES
    }

    pub(super) fn take(&mut self) -> Result<Option<RecordBatch>, ArrowError> {
        if self.rows == 0 {
            return Ok(None);
        }
        let arrays = self
            .columns
            .iter_mut()
            .map(|(_, column)| column.take_array())
            .collect();
        self.rows = 0;
        self.bytes = 0;
        RecordBatch::try_new(self.schema.clone(), arrays).map(Some)
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/infrastructure/output/parquet_batch.rs"]
mod tests;
