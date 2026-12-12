use super::matcher::Predicate;
use super::transaction::TransactionSelection;
use crate::config::Config;
use crate::domain::time_range::TimeRange;
use crate::model::LogRecord;
use crate::pipeline::{FiltersFeature, LogProcessor, Pipeline};

pub(crate) fn build_pipeline(cfg: &Config, selection: Option<TransactionSelection>) -> Pipeline {
    let mut pipeline = Pipeline::new();
    if let Some(feature) = cfg.filter.as_ref().filter(|f| f.has_filters()) {
        pipeline.add(Box::new(FilterProcessor::from_feature(feature, selection)));
    }
    pipeline
}

#[derive(Debug)]
struct FilterProcessor {
    range: TimeRange,
    transactions: TransactionSelection,
    include: Vec<Predicate>,
    exclude: Vec<Predicate>,
}

/// Each nonempty list produces one OR predicate. Only the combination of
/// predicates differs between the include and exclude groups.
fn metadata(
    users: Option<&[String]>,
    ips: Option<&[String]>,
    sessions: Option<&[String]>,
    threads: Option<&[String]>,
    apps: Option<&[String]>,
    tags: Option<&[String]>,
) -> Vec<Predicate> {
    let active =
        |values: Option<&[String]>| values.filter(|v| !v.is_empty()).map(<[String]>::to_vec);
    [
        active(users).map(Predicate::Username),
        active(ips).map(Predicate::ClientIp),
        active(sessions).map(Predicate::Session),
        active(threads).map(Predicate::Thread),
        active(apps).map(Predicate::App),
        active(tags).map(Predicate::Tag),
    ]
    .into_iter()
    .flatten()
    .collect()
}

impl FilterProcessor {
    fn from_feature(f: &FiltersFeature, selection: Option<TransactionSelection>) -> Self {
        let inc = &f.include;
        let exc = &f.exclude;
        Self {
            range: TimeRange {
                from: inc.start_ts.clone(),
                to: inc.end_ts.clone(),
            },
            transactions: selection.unwrap_or_else(|| TransactionSelection::from_feature(f)),
            include: metadata(
                inc.users.as_deref(),
                inc.ips.as_deref(),
                inc.sessions.as_deref(),
                inc.threads.as_deref(),
                inc.apps.as_deref(),
                inc.tags.as_deref(),
            ),
            exclude: metadata(
                exc.users.as_deref(),
                exc.ips.as_deref(),
                exc.sessions.as_deref(),
                exc.threads.as_deref(),
                exc.apps.as_deref(),
                exc.tags.as_deref(),
            ),
        }
    }
}

impl LogProcessor for FilterProcessor {
    fn process(&self, record: &LogRecord) -> bool {
        self.range.contains(&record.ts)
            && self.transactions.accepts(record)
            && !self.exclude.iter().any(|p| p.matches(record))
            && self.include.iter().all(|p| p.matches(record))
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/domain/pipeline/filters/processor.rs"]
mod tests;
