//! Adapter for the traditional DM SQL log parser.

use super::{InputParseError, RecordIterator};
use crate::model::{LogRecord, SourceDuration};
use dm_database_parser_sqllog::{
    ExecutionTime, FileEncodingHint, LogParserBuilder, ParseError, Sqllog,
};
use std::path::Path;

pub(super) fn open(path: &Path) -> Result<RecordIterator, InputParseError> {
    let records = LogParserBuilder::new(path)
        .encoding_hint(FileEncodingHint::Auto)
        .build()?
        .iter()?;
    Ok(Box::new(records.map(|result| {
        result.map(LogRecord::from).map_err(InputParseError::from)
    })))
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
