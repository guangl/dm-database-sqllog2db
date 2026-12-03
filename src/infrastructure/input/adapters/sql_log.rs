//! Adapter for the traditional DM SQL log parser.

use super::{InputParseError, RecordIterator, StatsRecord};
use crate::model::{LogRecord, SourceDuration};
use dm_database_parser_sqllog::{
    DurationValue, ExecutionTime, FileEncodingHint, LogParserBuilder, ParseError, Sqllog,
};
use std::path::Path;

pub(super) fn open<T>(
    path: &Path,
    convert: impl Fn(Sqllog) -> T + Send + 'static,
) -> Result<RecordIterator<T>, InputParseError> {
    let records = LogParserBuilder::new(path)
        .encoding_hint(FileEncodingHint::Auto)
        .build()?
        .iter()?;
    Ok(Box::new(records.map(move |result| {
        result.map(&convert).map_err(InputParseError::from)
    })))
}

pub(super) fn with_duration(record: Sqllog) -> StatsRecord {
    let elapsed_us = record.source_exectime.and_then(|duration| {
        let (value, scale) = match duration {
            ExecutionTime::Milliseconds(value) => (value, 1000.0),
            ExecutionTime::Microseconds(value) => (value, 1.0),
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "f64 preserves integer microseconds up to 2^53"
        )]
        let micros = match value {
            DurationValue::Integer(value) => value as f64,
            DurationValue::Fractional(value) => value,
        } * scale;
        (record.exectime.is_finite() && micros.is_finite() && micros >= 0.0).then_some(micros)
    });
    (LogRecord::from(record), elapsed_us)
}

impl From<Sqllog> for LogRecord {
    fn from(record: Sqllog) -> Self {
        Self {
            ts: record.ts,
            tag: record.tag,
            ep: record.ep,
            sess_id: record.sess_id,
            thrd_id: record.thrd_id,
            username: record.username,
            trxid: record.trxid,
            statement: record.statement,
            appname: record.appname,
            client_ip: record.client_ip,
            sql: record.sql,
            exectime: record.exectime,
            source_duration: record.source_exectime.map(|duration| match duration {
                ExecutionTime::Milliseconds(value) => SourceDuration::Milliseconds(value.rounded()),
                ExecutionTime::Microseconds(value) => SourceDuration::Microseconds(value.rounded()),
            }),
            rowcount: record.rowcount,
            exec_id: record.exec_id,
        }
    }
}

impl From<ParseError> for InputParseError {
    fn from(error: ParseError) -> Self {
        Self::SqlLog(error)
    }
}
