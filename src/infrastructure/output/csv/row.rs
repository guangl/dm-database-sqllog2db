use super::super::fields::{FieldValue, Projection, RecordValues};
use crate::model::LogRecord;
use crate::pipeline::OutputField;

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
        let normalized = if projection.normalize {
            normalized
        } else {
            None
        };
        if projection.default_order {
            self.bytes
                .reserve(128 + record.sql.len() + normalized.map_or(0, str::len));
        }

        let values = RecordValues::new(record, normalized);
        if projection.default_order {
            self.write_default_fields(&values, projection.normalize, include_metrics);
        } else {
            for (index, field) in projection.csv_fields(include_metrics).enumerate() {
                if index > 0 {
                    self.bytes.push(b',');
                }
                self.write(values.get(field));
            }
        }
        self.bytes.push(b'\n');
        &self.bytes
    }

    // Fixed field IDs let the compiler specialize the common full-row path.
    #[inline]
    fn write_default_fields(&mut self, row: &RecordValues<'_>, normalize: bool, metrics: bool) {
        use OutputField as F;
        self.write(row.get(F::Timestamp));
        self.write_next(row.get(F::Ep));
        self.write_next(row.get(F::SessionId));
        self.write_next(row.get(F::ThreadId));
        self.write_next(row.get(F::Username));
        self.write_next(row.get(F::TransactionId));
        self.write_next(row.get(F::Statement));
        self.write_next(row.get(F::AppName));
        self.write_next(row.get(F::ClientIp));
        self.write_next(row.get(F::Tag));
        self.write_next(row.get(F::Sql));
        if metrics {
            self.write_next(row.get(F::ExecTimeMs));
            self.write_next(row.get(F::RowCount));
            self.write_next(row.get(F::ExecId));
        }
        if normalize {
            self.write_next(row.get(F::NormalizedSql));
        }
        if metrics {
            self.write_next(row.get(F::ExecTimeUs));
        }
    }

    #[inline]
    fn write_next(&mut self, value: FieldValue<'_>) {
        self.bytes.push(b',');
        self.write(value);
    }

    #[inline]
    fn quoted(&mut self, bytes: &[u8]) {
        self.bytes.push(b'"');
        write_csv_escaped(&mut self.bytes, bytes);
        self.bytes.push(b'"');
    }

    #[inline]
    fn write(&mut self, value: FieldValue<'_>) {
        match value {
            FieldValue::Text(Some(text)) => {
                let bytes = text.as_bytes();
                if bytes
                    .iter()
                    .any(|b| matches!(b, b',' | b'"' | b'\r' | b'\n'))
                {
                    self.quoted(bytes);
                } else {
                    self.bytes.extend_from_slice(bytes);
                }
            }
            FieldValue::Sql(Some(sql)) => self.quoted(sql.as_bytes()),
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
