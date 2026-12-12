use super::matcher::MetadataFilters;
use super::serde_helpers::TrxidSet;
use super::transaction::{TransactionFilters, TransactionMatches};
use crate::domain::time_range::TimeRange;
use crate::model::LogRecord;
use crate::pipeline::{FiltersFeature, LogProcessor};

pub(crate) struct FilterProcessor {
    range: TimeRange,
    metadata: MetadataFilters,
    transactions: TransactionFilters,
    trxids: Option<TrxidSet>,
    prescanned: bool,
}

impl std::fmt::Debug for FilterProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilterProcessor")
            .field("transaction_ids", &self.trxids.as_ref().map(TrxidSet::len))
            .finish_non_exhaustive()
    }
}

impl FilterProcessor {
    pub(crate) fn compile(feature: &FiltersFeature) -> Option<Self> {
        let mut processor = Self::from_feature(feature);
        if !processor.transactions.is_empty()
            && let Some(ids) = processor.trxids.take()
        {
            processor.transactions.include_explicit(ids);
        }
        (feature.include.has_filters()
            || feature.exclude.has_filters()
            || !processor.transactions.is_empty())
        .then_some(processor)
    }

    pub(super) fn from_feature(feature: &FiltersFeature) -> Self {
        Self {
            range: TimeRange {
                from: feature.include.start_ts.clone(),
                to: feature.include.end_ts.clone(),
            },
            metadata: MetadataFilters::new(feature),
            transactions: TransactionFilters::new(feature),
            trxids: feature.include.trxids.clone(),
            prescanned: false,
        }
    }

    pub(crate) fn transaction_filters(&self) -> Option<&TransactionFilters> {
        (!self.prescanned && !self.transactions.is_empty()).then_some(&self.transactions)
    }

    /// Store only vetoes for exclude-only scans. Otherwise store the selected IDs.
    pub(crate) fn apply_prescan(&mut self, matches: TransactionMatches) {
        self.trxids = Some(if self.transactions.exclude_only() {
            matches.excluded
        } else {
            matches.finish(self.trxids.take())
        });
        self.prescanned = true;
    }
}

impl LogProcessor for FilterProcessor {
    fn process(&self, record: &LogRecord) -> bool {
        if !self.range.contains(&record.ts) || !self.metadata.accepts(record) {
            return false;
        }
        if self.prescanned {
            // Events without a transaction ID cannot be grouped with other events.
            if record.trxid.is_empty() {
                return !self.transactions.is_empty() && self.transactions.accepts(record);
            }
            let found = self
                .trxids
                .as_ref()
                .is_some_and(|ids| ids.contains(&record.trxid));
            found != self.transactions.exclude_only()
        } else {
            self.transactions.accepts(record)
                && self
                    .trxids
                    .as_ref()
                    .is_none_or(|ids| ids.contains(record.transaction_id()))
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/domain/pipeline/filters/processor.rs"]
mod tests;
