use super::*;

// ── ExportStats ────────────────────────────────────────────
#[test]
fn test_export_stats_default() {
    let s = ExportStats::new();
    assert_eq!(s.exported, 0);
    assert_eq!(s.total(), 0);
}

#[test]
fn test_export_stats_record_success() {
    let mut s = ExportStats::new();
    s.record_success();
    s.record_success();
    assert_eq!(s.exported, 2);
    assert_eq!(s.total(), 2);
}

#[test]
fn test_export_stats_total_includes_all() {
    let mut s = ExportStats::new();
    s.exported = 5;
    s.skipped = 2;
    s.failed = 1;
    assert_eq!(s.total(), 8);
}

// ── strip_ip_prefix ────────────────────────────────────────
#[test]
fn test_strip_ip_prefix_with_prefix() {
    assert_eq!(strip_ip_prefix("::ffff:192.168.1.1"), "192.168.1.1");
}

#[test]
fn test_strip_ip_prefix_uppercase() {
    assert_eq!(strip_ip_prefix("::FFFF:10.0.0.1"), "10.0.0.1");
}

#[test]
fn test_strip_ip_prefix_no_prefix() {
    assert_eq!(strip_ip_prefix("192.168.1.1"), "192.168.1.1");
}

#[test]
fn test_strip_ip_prefix_ipv6() {
    assert_eq!(strip_ip_prefix("2001:db8::1"), "2001:db8::1");
}

#[test]
fn test_strip_ip_prefix_empty() {
    assert_eq!(strip_ip_prefix(""), "");
}

// ── ensure_parent_dir ──────────────────────────────────────
#[test]
fn test_ensure_parent_dir_existing() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("out.csv");
    // Parent exists → should not error
    ensure_parent_dir(&path).unwrap();
}

#[test]
fn test_ensure_parent_dir_creates_new() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("sub/dir/out.csv");
    ensure_parent_dir(&path).unwrap();
    assert!(dir.path().join("sub/dir").exists());
}

// ── ExporterManager constructors ───────────────────────────
#[test]
fn test_from_csv_constructor() {
    let exporter = CsvExporter::new(std::path::PathBuf::from("/tmp/test.csv"));
    let manager = ExporterManager::from_csv(exporter);
    assert_eq!(manager.name(), "CSV");
}

#[test]
fn test_from_config_no_exporters_error() {
    use crate::config::{Config, ExporterConfig, SqllogConfig};
    let cfg = Config {
        exporter: ExporterConfig {
            database: None,
            parquet: None,
            csv: None,
        },
        sqllog: SqllogConfig {
            inputs: vec!["sqllogs".to_string()],
            path_deprecated: None,
        },
        ..Default::default()
    };
    let result = ExporterManager::from_config(&cfg);
    assert!(result.is_err());
}

#[test]
fn test_exporter_manager_log_stats_no_panic() {
    let exporter = CsvExporter::new(std::path::PathBuf::from("/tmp/test.csv"));
    let manager = ExporterManager::from_csv(exporter);
    manager.log_stats();
}

#[test]
fn test_exporter_manager_debug_format() {
    let exporter = CsvExporter::new(std::path::PathBuf::from("/tmp/test.csv"));
    let manager = ExporterManager::from_csv(exporter);
    let s = format!("{manager:?}");
    assert!(s.contains("ExporterManager"));
}

#[test]
fn test_strip_ip_prefix_colon_non_ffff() {
    // Starts with ':' but not the exact ffff prefix
    assert_eq!(strip_ip_prefix("::1"), "::1");
}

#[test]
fn normalization_requires_both_parameter_replacement_and_a_projected_column() {
    use crate::config::{Config, ExporterConfig};
    use crate::pipeline::{NormalizeConfig, OutputConfig};

    for csv in [true, false] {
        let mut config = Config {
            exporter: ExporterConfig {
                database: None,
                csv: csv.then(Default::default),
                parquet: (!csv).then(Default::default),
            },
            ..Config::default()
        };
        let exporter = ExporterManager::from_config(&config).unwrap();
        assert_eq!(exporter.is_csv(), csv);
        assert!(!exporter.includes_normalized_sql());

        config.replace_parameters = Some(NormalizeConfig::default());
        for (fields, expected) in [
            (None, true),
            (Some(vec![]), true),
            (Some(vec!["sql".to_owned()]), false),
            (
                Some(vec!["normalized_sql".to_owned(), "sql".to_owned()]),
                true,
            ),
        ] {
            config.output = Some(OutputConfig { fields });
            let exporter = ExporterManager::from_config(&config).unwrap();
            assert_eq!(exporter.includes_normalized_sql(), expected);
        }
    }
}

#[test]
fn minimum_exporter_inherits_the_default_forwarding_methods() {
    #[derive(Default)]
    struct Sink(usize);
    impl Exporter for Sink {
        fn initialize(&mut self) -> Result<()> {
            Ok(())
        }
        fn export(&mut self, _: &LogRecord) -> Result<()> {
            self.0 += 1;
            Ok(())
        }
        fn finalize(&mut self) -> Result<()> {
            Ok(())
        }
    }
    let mut sink = Sink::default();
    sink.initialize().unwrap();
    sink.export_one_preparsed(&LogRecord::default(), false, Some("select 1"))
        .unwrap();
    sink.finalize().unwrap();
    assert_eq!(sink.0, 1);
    assert!(sink.stats_snapshot().is_none());
}

#[test]
fn flush_summary_includes_batch_size_only_when_flushed() {
    let stats = ExportStats {
        flush_operations: 3,
        last_flush_size: 17,
        ..Default::default()
    };
    assert!(
        stats
            .flush_summary()
            .contains("3 times (recent 17 entries)")
    );
    assert_eq!(ExportStats::default().flush_summary(), "");
}

#[test]
fn projection_mask_distinguishes_normalized_sql_from_raw_sql() {
    use crate::pipeline::FieldMask;
    assert!(FieldMask::ALL.includes_normalized_sql());
    assert!(
        !FieldMask::from_names(&["sql".into()])
            .unwrap()
            .includes_normalized_sql()
    );
    assert!(
        FieldMask::from_names(&["normalized_sql".into()])
            .unwrap()
            .includes_normalized_sql()
    );
}

#[test]
fn non_ascii_ip_text_is_not_sliced_inside_a_character() {
    assert_eq!(strip_ip_prefix(":ab地址"), ":ab地址");
}
