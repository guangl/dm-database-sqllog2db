use super::strip_ip_prefix;
use crate::model::LogRecord;
use crate::pipeline::{FieldKind, OutputConfig, OutputField};

/// The configured order, with unavailable normalized SQL removed before writing begins.
#[derive(Debug)]
pub(super) struct Projection {
    pub fields: Vec<OutputField>,
    default_order: bool,
    pub includes_normalized_sql: bool,
}

impl Projection {
    pub fn from_config(output: Option<&OutputConfig>, normalize: bool) -> Self {
        let fields = output.map_or_else(|| OutputField::ALL.to_vec(), OutputConfig::ordered_fields);
        Self::new(fields, normalize)
    }

    pub fn new(mut fields: Vec<OutputField>, normalize: bool) -> Self {
        let default_order = fields == OutputField::ALL;
        if !normalize {
            fields.retain(|field| *field != OutputField::NormalizedSql);
        }
        Self {
            includes_normalized_sql: fields.contains(&OutputField::NormalizedSql),
            fields,
            default_order,
        }
    }

    /// Header and data rows share the same order and column switches.
    #[inline]
    pub fn visit_csv(&self, include_metrics: bool, mut write: impl FnMut(bool, OutputField)) {
        let mut first = true;
        let visit = |field: OutputField| {
            if (!include_metrics && field.kind() == FieldKind::Metric)
                || (!self.includes_normalized_sql && field == OutputField::NormalizedSql)
            {
                return;
            }
            write(first, field);
            first = false;
        };
        if self.default_order {
            OutputField::visit_default(visit);
        } else {
            self.fields.iter().copied().for_each(visit);
        }
    }
}

impl Default for Projection {
    fn default() -> Self {
        Self::from_config(None, true)
    }
}

/// SQL text is quoted in CSV. Both text variants use Arrow UTF-8 in Parquet.
#[derive(Clone, Copy)]
pub(super) enum FieldValue<'a> {
    Text(Option<&'a str>),
    Sql(Option<&'a str>),
    Ep(u8),
    Integer(Option<i64>),
}

pub(super) struct RecordValues<'a> {
    record: &'a LogRecord,
    normalized: Option<&'a str>,
    has_metrics: bool,
}

impl<'a> RecordValues<'a> {
    pub fn new(record: &'a LogRecord, normalized: Option<&'a str>) -> Self {
        let has_metrics = record.exec_id != 0 || record.exectime > 0.0 || record.rowcount != 0;
        Self {
            record,
            normalized,
            has_metrics,
        }
    }

    #[inline]
    pub fn get(&self, field: OutputField) -> FieldValue<'a> {
        let record = self.record;
        match field {
            OutputField::Timestamp => FieldValue::Text(Some(&record.ts)),
            OutputField::Ep => FieldValue::Ep(record.ep),
            OutputField::SessionId => FieldValue::Text(Some(&record.sess_id)),
            OutputField::ThreadId => FieldValue::Text(Some(&record.thrd_id)),
            OutputField::Username => FieldValue::Text(Some(&record.username)),
            OutputField::TransactionId => FieldValue::Text(Some(record.transaction_id())),
            OutputField::Statement => FieldValue::Text(Some(&record.statement)),
            OutputField::AppName => FieldValue::Text(Some(&record.appname)),
            OutputField::ClientIp => FieldValue::Text(Some(strip_ip_prefix(&record.client_ip))),
            OutputField::Tag => FieldValue::Text(record.tag.as_deref()),
            OutputField::Sql => FieldValue::Sql(Some(&record.sql)),
            OutputField::ExecTimeMs => FieldValue::Integer(record.exec_time_ms()),
            OutputField::RowCount => {
                FieldValue::Integer(self.has_metrics.then(|| i64::from(record.rowcount)))
            }
            OutputField::ExecId => FieldValue::Integer(self.has_metrics.then_some(record.exec_id)),
            OutputField::NormalizedSql => FieldValue::Sql(self.normalized),
            OutputField::ExecTimeUs => FieldValue::Integer(record.exec_time_us()),
        }
    }
}
