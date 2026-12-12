use super::FilterProcessor;
use super::transaction::{TransactionFilters, TransactionMatches};
use super::types::FiltersFeature;
use crate::model::LogRecord;
use crate::pipeline::LogProcessor;

// ── has_filters ────────────────────────────────────────────

#[test]
fn test_has_filters_empty() {
    assert!(FilterProcessor::compile(&FiltersFeature::default()).is_none());
}

#[test]
fn test_has_filters_with_username() {
    let mut f = FiltersFeature::default();
    f.include.users = Some(vec!["USER".into()]);
    assert!(FilterProcessor::compile(&f).is_some());
}

#[test]
fn test_has_filters_with_start_ts() {
    let mut f = FiltersFeature::default();
    f.include.start_ts = Some("2025-01-01".into());
    assert!(FilterProcessor::compile(&f).is_some());
}

#[test]
fn test_has_filters_with_indicator() {
    let mut f = FiltersFeature::default();
    f.include.min_runtime_ms = Some(1000.0);
    assert!(FilterProcessor::compile(&f).is_some());
}

// ── has_transaction_filters ────────────────────────────────

#[test]
fn test_has_transaction_filters_no_indicators() {
    let mut f = FiltersFeature::default();
    f.include.users = Some(vec!["USER".into()]);
    assert!(TransactionFilters::new(&f).is_empty());
}

#[test]
fn test_has_transaction_filters_with_min_runtime() {
    let mut f = FiltersFeature::default();
    f.include.min_runtime_ms = Some(500.0);
    assert!(!TransactionFilters::new(&f).is_empty());
}

#[test]
fn test_has_transaction_filters_with_exec_ids() {
    let mut f = FiltersFeature::default();
    f.include.exec_ids = Some([1_i64, 2, 3].into_iter().collect());
    assert!(!TransactionFilters::new(&f).is_empty());
}

#[test]
fn prescan_without_hits_rejects_all_records() {
    let mut processor = FilterProcessor::from_feature(&FiltersFeature::default());
    processor.apply_prescan(TransactionMatches::default());
    assert!(!processor.process(&LogRecord::default()));
}

#[test]
fn prescan_unions_configured_ids_and_applies_vetoes_in_any_order() {
    let feature: FiltersFeature =
        toml::from_str("[include]\ntrxids = ['A', 'B']\nsql = ['keep']\n[exclude]\nsql = ['veto']")
            .unwrap();
    let mut processor = FilterProcessor::from_feature(&feature);
    let mut matches = TransactionMatches::default();
    for (id, sql) in [
        ("B", "veto"),
        ("B", "keep"),
        ("C", "keep"),
        ("D", "keep"),
        ("D", "veto"),
        ("E", "keep veto"),
    ] {
        matches.observe(
            processor.transaction_filters().unwrap(),
            LogRecord {
                trxid: id.into(),
                sql: sql.into(),
                ..LogRecord::default()
            },
        );
    }
    processor.apply_prescan(matches);
    assert!(processor.transaction_filters().is_none());
    for id in ["A", "B", "C", "D", "E", "F"] {
        let record = LogRecord {
            trxid: id.into(),
            ..LogRecord::default()
        };
        assert_eq!(processor.process(&record), matches!(id, "A" | "C"), "{id}");
    }
}
