use super::types::FiltersFeature;

// ── has_filters ────────────────────────────────────────────

#[test]
fn test_has_filters_empty() {
    assert!(!FiltersFeature::default().has_filters());
}

#[test]
fn test_has_filters_with_username() {
    let mut f = FiltersFeature::default();
    f.include.users = Some(vec!["USER".into()]);
    assert!(f.has_filters());
}

#[test]
fn test_has_filters_with_start_ts() {
    let mut f = FiltersFeature::default();
    f.include.start_ts = Some("2025-01-01".into());
    assert!(f.has_filters());
}

#[test]
fn test_has_filters_with_indicator() {
    let mut f = FiltersFeature::default();
    f.include.min_runtime_ms = Some(1000.0);
    assert!(f.has_filters());
}

// ── has_transaction_filters ────────────────────────────────

#[test]
fn test_has_transaction_filters_no_indicators() {
    let mut f = FiltersFeature::default();
    f.include.users = Some(vec!["USER".into()]);
    assert!(!f.has_transaction_filters());
}

#[test]
fn test_has_transaction_filters_with_min_runtime() {
    let mut f = FiltersFeature::default();
    f.include.min_runtime_ms = Some(500.0);
    assert!(f.has_transaction_filters());
}

#[test]
fn test_has_transaction_filters_with_exec_ids() {
    let mut f = FiltersFeature::default();
    f.include.exec_ids = Some([1_i64, 2, 3].into_iter().collect());
    assert!(f.has_transaction_filters());
}

use super::transaction::{TransactionMatches, TransactionSelection};
use crate::model::LogRecord;

#[test]
fn prescan_with_no_included_match_rejects_everything() {
    let mut feature = FiltersFeature::default();
    feature.include.sql = Some(vec!["keep".into()]);
    let selected = TransactionMatches::new(&feature).finish();
    assert!(matches!(selected, TransactionSelection::Only(ids) if ids.is_empty()));
}

#[test]
fn prescan_combines_explicit_ids_with_matches_and_applies_vetoes_last() {
    let mut feature = FiltersFeature::default();
    feature.include.trxids = Some(["given".into(), "veto".into()].into());
    feature.include.sql = Some(vec!["keep".into()]);
    feature.exclude.sql = Some(vec!["skip".into()]);
    let mut scan = TransactionMatches::new(&feature);
    for (id, sql) in [("veto", "skip"), ("found", "keep"), ("veto", "keep")] {
        scan.observe(LogRecord {
            trxid: id.into(),
            sql: sql.into(),
            ..Default::default()
        });
    }
    assert!(
        matches!(scan.finish(), TransactionSelection::Only(ids) if ids == ["found".into(), "given".into()].into())
    );
}

#[test]
fn exclude_only_prescan_retains_just_the_vetoes() {
    let mut feature = FiltersFeature::default();
    feature.exclude.exec_ids = Some([42].into());
    let mut scan = TransactionMatches::new(&feature);
    for id in 0..1000 {
        scan.observe(LogRecord {
            trxid: id.to_string(),
            exec_id: id,
            ..Default::default()
        });
    }
    assert!(
        matches!(scan.finish(), TransactionSelection::Except(ids) if ids == ["42".into()].into())
    );
}
