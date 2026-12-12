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
        let processor = Self::from_feature(feature);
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
        }
    }

    pub(crate) fn transaction_filters(&self) -> Option<&TransactionFilters> {
        (!self.transactions.is_empty()).then_some(&self.transactions)
    }

    /// Replace record-level conditions with the selected IDs. An empty result rejects all rows.
    pub(crate) fn apply_prescan(&mut self, matches: TransactionMatches) {
        self.trxids = Some(matches.finish(self.trxids.take()));
        self.transactions = TransactionFilters::default();
    }
}

impl LogProcessor for FilterProcessor {
    fn process(&self, record: &LogRecord) -> bool {
        self.range.contains(&record.ts)
            && self.transactions.accepts(record)
            && self.metadata.accepts(record)
            && self
                .trxids
                .as_ref()
                .is_none_or(|ids| ids.contains(&record.trxid))
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/domain/pipeline/filters/processor.rs"]
mod tests;
