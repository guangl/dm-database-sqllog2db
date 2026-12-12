use super::super::fields::{FieldValue, Projection, RecordValues};
use crate::model::LogRecord;

pub(super) struct CsvRow {
    bytes: Vec<u8>,
    integer: itoa::Buffer,
}

impl CsvRow {
    pub fn new() -> Self {
        Self {
            bytes: Vec::with_capacity(4096),
            integer: itoa::Buffer::new(),
        }
    }

    pub fn encode(
        &mut self,
        record: &LogRecord,
        normalized: Option<&str>,
        projection: &Projection,
        include_metrics: bool,
    ) -> &[u8] {
        self.bytes.clear();
        let normalized = if projection.includes_normalized_sql {
            normalized
        } else {
            None
        };
        self.bytes
            .reserve(128 + record.sql.len() + normalized.map_or(0, str::len));

        let values = RecordValues::new(record, normalized);
        projection.visit_csv(include_metrics, |first, field| {
            if !first {
                self.bytes.push(b',');
            }
            self.write(values.get(field));
        });
        self.bytes.push(b'\n');
        &self.bytes
    }

    #[inline]
    fn write(&mut self, value: FieldValue<'_>) {
        match value {
            FieldValue::Text(Some(text)) if !text.contains([',', '"', '\r', '\n']) => {
                self.bytes.extend_from_slice(text.as_bytes());
            }
            FieldValue::Text(Some(sql)) | FieldValue::Sql(Some(sql)) => {
                self.bytes.push(b'"');
                write_csv_escaped(&mut self.bytes, sql.as_bytes());
                self.bytes.push(b'"');
            }
            FieldValue::Ep(value) => self
                .bytes
                .extend_from_slice(self.integer.format(value).as_bytes()),
            FieldValue::Integer(Some(value)) => self
                .bytes
                .extend_from_slice(self.integer.format(value).as_bytes()),
            FieldValue::Text(None) | FieldValue::Sql(None) | FieldValue::Integer(None) => {}
        }
    }
}

#[inline]
pub(super) fn write_csv_escaped(buf: &mut Vec<u8>, bytes: &[u8]) {
    let mut remaining = bytes;
    while let Some(pos) = memchr::memchr(b'"', remaining) {
        buf.extend_from_slice(&remaining[..=pos]);
        buf.push(b'"');
        remaining = &remaining[pos + 1..];
    }
    buf.extend_from_slice(remaining);
}
