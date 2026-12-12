//! Compile transaction predicates once. A seekable source uses the resulting
//! ID selection, while a stream evaluates the predicates on each record.
use super::matcher::Predicate;
use super::serde_helpers::TrxidSet;
use super::types::FiltersFeature;
use crate::model::LogRecord;
use std::collections::HashSet;

#[derive(Debug)]
pub(crate) struct TransactionFilters {
    include: Vec<Predicate>,
    exclude: Vec<Predicate>,
}

impl TransactionFilters {
    pub(crate) fn new(feature: &FiltersFeature) -> Self {
        let inc = &feature.include;
        let exc = &feature.exclude;
        Self {
            include: predicates(
                inc.exec_ids.as_ref(),
                inc.min_runtime_ms,
                inc.min_row_count,
                inc.sql.as_deref(),
            ),
            exclude: predicates(
                exc.exec_ids.as_ref(),
                exc.min_runtime_ms,
                exc.min_row_count,
                exc.sql.as_deref(),
            ),
        }
    }

    fn includes(&self, record: &LogRecord) -> bool {
        self.include.iter().any(|p| p.matches(record))
    }

    fn excludes(&self, record: &LogRecord) -> bool {
        self.exclude.iter().any(|p| p.matches(record))
    }
}

fn predicates(
    ids: Option<&HashSet<i64>>,
    runtime: Option<f32>,
    rows: Option<u32>,
    sql: Option<&[String]>,
) -> Vec<Predicate> {
    let mut predicates = Vec::new();
    if let Some(ms) = runtime {
        predicates.push(Predicate::RuntimeAtLeast(ms));
    }
    if let Some(count) = rows {
        predicates.push(Predicate::RowCountAtLeast(count));
    }
    if let Some(ids) = ids.filter(|ids| !ids.is_empty()) {
        predicates.push(Predicate::ExecIds(ids.clone()));
    }
    predicates.extend(
        sql.unwrap_or_default()
            .iter()
            .cloned()
            .map(Predicate::SqlContains),
    );
    predicates
}

/// Exclusions have priority even when their matching record is in a later file.
/// Exclude-only scans do not allocate an entry for every unrelated transaction.
#[derive(Debug)]
pub(crate) struct TransactionMatches {
    filters: TransactionFilters,
    included: Option<TrxidSet>,
    excluded: TrxidSet,
}

impl TransactionMatches {
    pub(crate) fn new(feature: &FiltersFeature) -> Self {
        let filters = TransactionFilters::new(feature);
        let mut included = feature.include.trxids.clone();
        if !filters.include.is_empty() {
            included.get_or_insert_default();
        }
        Self {
            filters,
            included,
            excluded: TrxidSet::new(),
        }
    }

    pub(crate) fn observe(&mut self, record: LogRecord) {
        if self.filters.excludes(&record) {
            self.excluded.insert(record.trxid);
        } else if let Some(ids) = self.included.as_mut()
            && self.filters.includes(&record)
        {
            ids.insert(record.trxid);
        }
    }

    pub(crate) fn finish(self) -> TransactionSelection {
        if let Some(mut ids) = self.included {
            if !self.excluded.is_empty() {
                ids.retain(|id| !self.excluded.contains(id));
            }
            TransactionSelection::Only(ids)
        } else {
            TransactionSelection::Except(self.excluded)
        }
    }
}

#[derive(Debug)]
pub(crate) enum TransactionSelection {
    Only(TrxidSet),
    Except(TrxidSet),
    PerRecord(TransactionFilters, Option<TrxidSet>),
}

impl TransactionSelection {
    pub(super) fn from_feature(feature: &FiltersFeature) -> Self {
        let ids = feature.include.trxids.clone();
        if feature.has_transaction_filters() {
            Self::PerRecord(TransactionFilters::new(feature), ids)
        } else {
            ids.map_or_else(|| Self::Except(TrxidSet::new()), Self::Only)
        }
    }

    pub(super) fn accepts(&self, record: &LogRecord) -> bool {
        match self {
            Self::Only(ids) => ids.contains(&record.trxid),
            Self::Except(ids) => !ids.contains(&record.trxid),
            Self::PerRecord(filters, ids) => {
                !filters.excludes(record)
                    && ((filters.include.is_empty() && ids.is_none())
                        || ids.as_ref().is_some_and(|ids| ids.contains(&record.trxid))
                        || filters.includes(record))
            }
        }
    }
}
