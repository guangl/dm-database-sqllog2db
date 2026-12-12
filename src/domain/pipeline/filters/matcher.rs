//! Parser-independent predicates used by the filter pipeline.

use crate::model::LogRecord;
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub(super) enum Predicate {
    Username(String),
    ClientIp(String),
    Session(String),
    Thread(String),
    App(String),
    Tag(String),
    SqlContains(String),
    ExecIds(HashSet<i64>),
    TransactionIds(HashSet<String>),
    RuntimeAtLeast(f32),
    RowCountAtLeast(u32),
}

impl Predicate {
    pub(super) fn matches(&self, record: &LogRecord) -> bool {
        match self {
            Self::Username(expected) => record.username == *expected,
            Self::ClientIp(expected) => record.client_ip == *expected,
            Self::Session(expected) => record.sess_id == *expected,
            Self::Thread(expected) => record.thrd_id == *expected,
            Self::App(expected) => record.appname == *expected,
            Self::Tag(expected) => record.tag.as_deref() == Some(expected.as_str()),
            Self::SqlContains(expected) => record.sql.contains(expected),
            Self::TransactionIds(ids) => ids.contains(record.transaction_id()),
            Self::ExecIds(ids) => !record.trxid.is_empty() && ids.contains(&record.exec_id),
            Self::RuntimeAtLeast(expected) => record.exectime >= *expected,
            Self::RowCountAtLeast(expected) => record.rowcount >= *expected,
        }
    }
}
