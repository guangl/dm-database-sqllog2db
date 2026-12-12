use super::*;
use crate::config::Config;
use crate::model::LogRecord;
use crate::pipeline::filters::types::{ExcludeFilters, FiltersFeature, IncludeFilters};

fn make_record(username: &str, client_ip: &str, trxid: &str, tag: Option<&str>) -> LogRecord {
    LogRecord {
        ts: "2024-01-01 00:00:00.000".to_string(),
        tag: tag.map(String::from),
        ep: 2,
        sess_id: "s".to_string(),
        thrd_id: "t".to_string(),
        username: username.to_string(),
        trxid: trxid.to_string(),
        statement: "st".to_string(),
        appname: "app".to_string(),
        client_ip: client_ip.to_string(),
        sql: "SELECT 1".to_string(),
        source_duration: None,
        exectime: 100.0,
        rowcount: 1,
        exec_id: 1,
    }
}

fn make_feature(include: IncludeFilters, exclude: ExcludeFilters) -> FiltersFeature {
    FiltersFeature { include, exclude }
}

#[test]
fn transaction_conditions_apply_per_record_without_prescan() {
    let cfg: Config = toml::from_str(
        r#"
        [filter.include]
        min_runtime_ms = 50
        [filter.exclude]
        sql = ["DROP"]
    "#,
    )
    .unwrap();
    let pipeline = FilterProcessor::from_feature(cfg.filter.as_ref().unwrap());
    assert!(pipeline.transaction_filters().is_some());
    let mut record = make_record("U", "127.0.0.1", "1", Some("SEL"));
    assert!(pipeline.process(&record));
    record.sql = "DROP TABLE t".into();
    assert!(!pipeline.process(&record));
    record.sql = "SELECT 1".into();
    record.exectime = 1.0;
    assert!(!pipeline.process(&record));
}

#[test]
fn execution_ids_are_alternatives_to_other_transaction_conditions() {
    let cfg: Config = toml::from_str(
        r#"
        [filter.include]
        exec_ids = [12, 34, 56]
        min_runtime_ms = 50
        [filter.exclude]
        exec_ids = [34, 78]
        sql = ["DROP"]
        "#,
    )
    .unwrap();
    let pipeline = FilterProcessor::from_feature(cfg.filter.as_ref().unwrap());
    let mut record = make_record("U", "127.0.0.1", "1", None);
    for (id, runtime, sql, expected) in [
        (56, 1.0, "SELECT 1", true),
        (99, 50.0, "SELECT 1", true),
        (99, 1.0, "SELECT 1", false),
        (34, 1.0, "SELECT 1", false),
        (78, 50.0, "SELECT 1", false),
        (12, 1.0, "DROP TABLE t", false),
    ] {
        record.exec_id = id;
        record.exectime = runtime;
        record.sql = sql.into();
        assert_eq!(pipeline.process(&record), expected, "id={id}");
    }
}

#[test]
fn test_no_filters_passes_all() {
    let proc = FilterProcessor::from_feature(&make_feature(
        IncludeFilters::default(),
        ExcludeFilters::default(),
    ));
    assert!(proc.process_with_meta(&make_record("any", "1.2.3.4", "tx", None)));
}

#[test]
fn test_include_username_passes_matching() {
    let include = IncludeFilters {
        users: Some(vec!["admin_dba".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    assert!(proc.process_with_meta(&make_record("admin_dba", "1.2.3.4", "tx", None)));
    assert!(!proc.process_with_meta(&make_record("guest_01", "1.2.3.4", "tx", None)));
}

#[test]
fn test_include_username_or_semantics() {
    let include = IncludeFilters {
        users: Some(vec!["admin_user".into(), "sys_dba".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    assert!(proc.process_with_meta(&make_record("admin_user", "ip", "tx", None)));
    assert!(proc.process_with_meta(&make_record("sys_dba", "ip", "tx", None)));
    assert!(!proc.process_with_meta(&make_record("regular_user", "ip", "tx", None)));
}

#[test]
fn test_include_and_semantics_between_fields() {
    let include = IncludeFilters {
        users: Some(vec!["admin_dba".into()]),
        ips: Some(vec!["192.168.1.1".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    assert!(proc.process_with_meta(&make_record("admin_dba", "192.168.1.1", "tx", None)));
    assert!(!proc.process_with_meta(&make_record("admin_dba", "10.0.0.1", "tx", None)));
    assert!(!proc.process_with_meta(&make_record("sys_user", "192.168.1.1", "tx", None)));
}

#[test]
fn test_include_tag_none_rejected() {
    let include = IncludeFilters {
        tags: Some(vec!["SEL".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    assert!(!proc.process_with_meta(&make_record("u", "ip", "tx", None)));
    assert!(proc.process_with_meta(&make_record("u", "ip", "tx", Some("SEL"))));
    assert!(!proc.process_with_meta(&make_record("u", "ip", "tx", Some("INS"))));
}

#[test]
fn test_include_trxid_and_semantics() {
    use crate::pipeline::filters::serde_helpers::TrxidSet;
    let trxids: TrxidSet = ["TX123".to_string()].into_iter().collect();
    let include = IncludeFilters {
        users: Some(vec!["admin_user".into()]),
        trxids: Some(trxids),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    assert!(proc.process_with_meta(&make_record("admin_user", "ip", "TX123", None)));
    assert!(!proc.process_with_meta(&make_record("admin_user", "ip", "TX999", None)));
    assert!(!proc.process_with_meta(&make_record("other_user", "ip", "TX123", None)));
}

#[test]
fn test_exclude_drops_matching_record() {
    let exclude = ExcludeFilters {
        users: Some(vec!["guest_01".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(IncludeFilters::default(), exclude));
    assert!(!proc.process_with_meta(&make_record("guest_01", "1.2.3.4", "tx", None)));
    assert!(proc.process_with_meta(&make_record("admin_dba", "1.2.3.4", "tx", None)));
}

#[test]
fn test_exclude_or_veto_any_hit_drops() {
    let exclude = ExcludeFilters {
        users: Some(vec!["guest".into()]),
        ips: Some(vec!["10.0.0.1".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(IncludeFilters::default(), exclude));
    assert!(!proc.process_with_meta(&make_record("admin", "10.0.0.1", "tx", None)));
    assert!(proc.process_with_meta(&make_record("admin", "192.168.1.1", "tx", None)));
}

#[test]
fn test_exclude_tag_none_retained() {
    let exclude = ExcludeFilters {
        tags: Some(vec!["SEL".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(IncludeFilters::default(), exclude));
    assert!(!proc.process_with_meta(&make_record("u", "ip", "tx", Some("SEL"))));
    assert!(proc.process_with_meta(&make_record("u", "ip", "tx", None)));
    assert!(proc.process_with_meta(&make_record("u", "ip", "tx", Some("INS"))));
}

#[test]
fn test_exclude_veto_wins_over_include() {
    let include = IncludeFilters {
        users: Some(vec!["admin".into()]),
        ..Default::default()
    };
    let exclude = ExcludeFilters {
        ips: Some(vec!["10.0.0.1".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, exclude));
    assert!(!proc.process_with_meta(&make_record("admin", "10.0.0.1", "tx", None)));
    assert!(proc.process_with_meta(&make_record("admin", "192.168.1.1", "tx", None)));
    assert!(!proc.process_with_meta(&make_record("sys_user", "192.168.1.1", "tx", None)));
}

#[test]
fn test_timestamp_range_filter() {
    let include = IncludeFilters {
        start_ts: Some("2024-06-01".into()),
        end_ts: Some("2024-06-30".into()),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    let mut record = make_record("u", "ip", "tx", None);
    record.ts = "2024-06-15 10:00:00.000".to_string();
    assert!(proc.process_with_meta(&record));
    record.ts = "2024-05-31 23:59:59.999".to_string();
    assert!(!proc.process_with_meta(&record));
    record.ts = "2024-07-01 00:00:00.000".to_string();
    assert!(!proc.process_with_meta(&record));
}

#[test]
fn test_include_session_filter() {
    let include = IncludeFilters {
        sessions: Some(vec!["s".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    assert!(proc.process_with_meta(&make_record("u", "ip", "tx", None)));
    let mut other = make_record("u", "ip", "tx", None);
    other.sess_id = "other_session".to_string();
    assert!(!proc.process_with_meta(&other));
}

#[test]
fn test_include_app_filter() {
    let include = IncludeFilters {
        apps: Some(vec!["app".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    assert!(proc.process_with_meta(&make_record("u", "ip", "tx", None)));
    let mut other = make_record("u", "ip", "tx", None);
    other.appname = "other_app".to_string();
    assert!(!proc.process_with_meta(&other));
}

#[test]
fn test_include_statement_filter() {
    // 语句类型过滤匹配记录的 `tag` 字段（INS/UPD/DEL/SEL/ORA...），而非 `stmt` 句柄。
    let include = IncludeFilters {
        tags: Some(vec!["SEL".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    assert!(proc.process_with_meta(&make_record("u", "ip", "tx", Some("SEL"))));
    // tag 不匹配则拒绝
    assert!(!proc.process_with_meta(&make_record("u", "ip", "tx", Some("INS"))));
    // 无 tag 的记录（如 TRX: START）不匹配任何语句类型
    assert!(!proc.process_with_meta(&make_record("u", "ip", "tx", None)));
}

#[test]
fn test_include_thread_filter() {
    let include = IncludeFilters {
        threads: Some(vec!["t".into()]),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    assert!(proc.process_with_meta(&make_record("u", "ip", "tx", None)));
    let mut other = make_record("u", "ip", "tx", None);
    other.thrd_id = "other_thread".to_string();
    assert!(!proc.process_with_meta(&other));
}

#[test]
fn test_debug_format() {
    let proc = FilterProcessor::from_feature(&make_feature(
        IncludeFilters::default(),
        ExcludeFilters::default(),
    ));
    let debug_str = format!("{proc:?}");
    assert!(debug_str.contains("FilterProcessor"));
}

// ── build_pipeline 在 indicators/sql 过滤器下的行为测试（WR-02）──────────────

/// 验证：trxids 为空集合（预扫描无命中的 sentinel）时，
/// `FilterProcessor` 仍进入 pipeline 并拒绝所有记录。
#[test]
fn test_empty_trxid_sentinel_rejects_all_records() {
    use crate::pipeline::filters::serde_helpers::TrxidSet;
    // 模拟 apply_prescan 运行后 trxids 被初始化为空集合（预扫描无命中）
    let empty_trxids: TrxidSet = TrxidSet::default();
    let include = IncludeFilters {
        trxids: Some(empty_trxids),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    // 空 trxids sentinel 应拒绝所有记录，而不是放行所有记录
    assert!(
        !proc.process_with_meta(&make_record("any_user", "1.2.3.4", "TX001", None)),
        "trxids 为空集合时应拒绝所有记录"
    );
    assert!(
        !proc.process_with_meta(&make_record("other", "10.0.0.1", "TX999", None)),
        "trxids 为空集合时应拒绝任意 trxid 的记录"
    );
}

/// 验证：trxids 非空时，仅匹配 trxid 的记录通过过滤器。
#[test]
fn test_nonempty_trxid_set_filters_correctly() {
    use crate::pipeline::filters::serde_helpers::TrxidSet;
    let mut trxids: TrxidSet = TrxidSet::default();
    trxids.insert("TX_MATCH".to_string());
    let include = IncludeFilters {
        trxids: Some(trxids),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    assert!(
        proc.process_with_meta(&make_record("any_user", "1.2.3.4", "TX_MATCH", None)),
        "trxid 匹配时应通过过滤器"
    );
    assert!(
        !proc.process_with_meta(&make_record("any_user", "1.2.3.4", "TX_OTHER", None)),
        "trxid 不匹配时应被过滤"
    );
}

#[test]
fn regression_end_ts_includes_entire_final_second() {
    let include = IncludeFilters {
        start_ts: Some("2025-01-15 10:30:28".into()),
        end_ts: Some("2025-01-15 10:30:28".into()),
        ..Default::default()
    };
    let proc = FilterProcessor::from_feature(&make_feature(include, ExcludeFilters::default()));
    let mut record = make_record("u", "ip", "tx", None);
    for (time, accepted) in [
        ("27.999", false),
        ("28.000", true),
        ("28.999", true),
        ("29.000", false),
    ] {
        record.ts = format!("2025-01-15 10:30:{time}");
        assert_eq!(proc.process_with_meta(&record), accepted);
    }
}

#[test]
fn excluded_threads_match_through_the_processor_trait() {
    let f: FiltersFeature = toml::from_str("[exclude]\nthreads=['t']\nsql=['secret']").unwrap();
    let filter = FilterProcessor::from_feature(&f);
    assert!(!filter.process(&make_record("user", "127.0.0.1", "trx", None)));
    assert!(!format!("{filter:?}").contains("secret"));
    assert_eq!(
        crate::pipeline::FieldMask::default(),
        crate::pipeline::FieldMask::ALL
    );
}

#[test]
fn every_metadata_list_activates_the_filter_independently() {
    for field in ["users", "ips", "sessions", "threads", "apps", "tags"] {
        for group in ["include", "exclude"] {
            let cfg: Config =
                toml::from_str(&format!("[filter.{group}]\n{field}=['absent']")).unwrap();
            let pipeline = FilterProcessor::compile(cfg.filter.as_ref().unwrap()).unwrap();
            assert_eq!(
                pipeline.process(&make_record("user", "ip", "trx", None)),
                group == "exclude"
            );
        }
    }
}

#[test]
fn exclude_only_prescan_retains_just_the_vetoes() {
    let mut feature = FiltersFeature::default();
    feature.exclude.exec_ids = Some([42].into());
    let mut processor = FilterProcessor::compile(&feature).unwrap();
    let mut scan = TransactionMatches::default();
    for id in 0..1000 {
        scan.observe(
            processor.transaction_filters().unwrap(),
            LogRecord {
                trxid: id.to_string(),
                exec_id: id,
                ..Default::default()
            },
        );
    }
    processor.apply_prescan(scan);
    assert_eq!(processor.trxids.unwrap(), ["42".into()].into());
}
