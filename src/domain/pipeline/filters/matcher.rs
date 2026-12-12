//! Parser-independent predicates used by the filter pipeline.

use crate::model::LogRecord;
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub(super) enum Predicate {
    Username(Vec<String>),
    ClientIp(Vec<String>),
    Session(Vec<String>),
    Thread(Vec<String>),
    App(Vec<String>),
    Tag(Vec<String>),
    SqlContains(String),
    ExecIds(HashSet<i64>),
    RuntimeAtLeast(f32),
    RowCountAtLeast(u32),
}

impl Predicate {
    pub(super) fn matches(&self, record: &LogRecord) -> bool {
        match self {
            Self::Username(expected) => expected.contains(&record.username),
            Self::ClientIp(expected) => expected.contains(&record.client_ip),
            Self::Session(expected) => expected.contains(&record.sess_id),
            Self::Thread(expected) => expected.contains(&record.thrd_id),
            Self::App(expected) => expected.contains(&record.appname),
            Self::Tag(expected) => record
                .tag
                .as_ref()
                .is_some_and(|tag| expected.contains(tag)),
            Self::SqlContains(expected) => record.sql.contains(expected),
            Self::ExecIds(ids) => ids.contains(&record.exec_id),
            Self::RuntimeAtLeast(expected) => record.exectime >= *expected,
            Self::RowCountAtLeast(expected) => record.rowcount >= *expected,
        }
    }
}
