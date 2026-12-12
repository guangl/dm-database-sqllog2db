//! Transaction conditions and the IDs selected across all input files.
use super::serde_helpers::TrxidSet;
use super::types::FiltersFeature;
use crate::model::LogRecord;
use std::collections::HashSet;

enum Condition {
    RuntimeAtLeast(f32),
    RowCountAtLeast(u32),
    ExecIds(HashSet<i64>),
    SqlContains(String),
}

impl Condition {
    fn matches(&self, record: &LogRecord) -> bool {
        match self {
            Self::RuntimeAtLeast(ms) => record.exectime >= *ms,
            Self::RowCountAtLeast(count) => record.rowcount >= *count,
            Self::ExecIds(ids) => ids.contains(&record.exec_id),
            Self::SqlContains(pattern) => record.sql.contains(pattern),
        }
    }
}

fn conditions(
    min_runtime_ms: Option<f32>,
    min_row_count: Option<u32>,
    exec_ids: Option<&HashSet<i64>>,
    sql: Option<&[String]>,
) -> Vec<Condition> {
    // Zero is an active threshold, including on the exclude side.
    let mut conditions = Vec::new();
    conditions.extend(min_runtime_ms.map(Condition::RuntimeAtLeast));
    conditions.extend(min_row_count.map(Condition::RowCountAtLeast));
    if let Some(ids) = exec_ids.filter(|ids| !ids.is_empty()) {
        conditions.push(Condition::ExecIds(ids.clone()));
    }
    conditions.extend(
        sql.unwrap_or_default()
            .iter()
            .cloned()
            .map(Condition::SqlContains),
    );
    conditions
}

#[derive(Default)]
pub(crate) struct TransactionFilters {
    include: Vec<Condition>,
    exclude: Vec<Condition>,
}

impl TransactionFilters {
    pub(crate) fn new(feature: &FiltersFeature) -> Self {
        let (include, exclude) = (&feature.include, &feature.exclude);
        Self {
            include: conditions(
                include.min_runtime_ms,
                include.min_row_count,
                include.exec_ids.as_ref(),
                include.sql.as_deref(),
            ),
            exclude: conditions(
                exclude.min_runtime_ms,
                exclude.min_row_count,
                exclude.exec_ids.as_ref(),
                exclude.sql.as_deref(),
            ),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.include.is_empty() && self.exclude.is_empty()
    }

    pub(super) fn accepts(&self, record: &LogRecord) -> bool {
        self.includes(record) && !self.excludes(record)
    }

    fn includes(&self, record: &LogRecord) -> bool {
        self.include.is_empty() || self.include.iter().any(|rule| rule.matches(record))
    }

    fn excludes(&self, record: &LogRecord) -> bool {
        self.exclude.iter().any(|rule| rule.matches(record))
    }
}

#[derive(Default, Debug)]
pub(crate) struct TransactionMatches {
    included: TrxidSet,
    excluded: TrxidSet,
}

impl TransactionMatches {
    pub(crate) fn observe(&mut self, filters: &TransactionFilters, record: LogRecord) {
        // A veto wins even when an earlier or later file selects the same ID.
        if filters.excludes(&record) {
            self.excluded.insert(record.trxid);
        } else if filters.includes(&record) {
            self.included.insert(record.trxid);
        }
    }

    pub(crate) fn finish(mut self, explicit: Option<TrxidSet>) -> TrxidSet {
        if let Some(ids) = explicit {
            self.included.extend(ids);
        }
        if !self.excluded.is_empty() {
            self.included.retain(|id| !self.excluded.contains(id));
        }
        self.included
    }
}
