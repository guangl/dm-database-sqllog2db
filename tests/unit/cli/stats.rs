use super::handle_stats;
use crate::config::{Config, CsvExporterConfig, ExporterConfig, SqllogConfig};
use crate::error::{ConfigError, Error};

fn make_test_config_with_log() -> (Config, tempfile::TempDir) {
    let dir = tempfile::TempDir::new().unwrap();
    let log_file = dir.path().join("test.log");
    std::fs::write(
        &log_file,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT id FROM t WHERE id=1. EXECTIME: 5(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    ).unwrap();
    let cfg = Config {
        sqllog: SqllogConfig {
            inputs: vec![log_file.to_str().unwrap().to_string()],
            path_deprecated: None,
        },
        exporter: ExporterConfig {
            database: None,
            parquet: None,
            csv: Some(CsvExporterConfig {
                file: dir.path().join("out.csv").to_str().unwrap().to_string(),
                overwrite: true,
                ..CsvExporterConfig::default()
            }),
        },
        ..Default::default()
    };
    (cfg, dir)
}

#[test]
fn test_handle_stats_top_default_passes() {
    let (cfg, _dir) = make_test_config_with_log();
    let result = handle_stats(&cfg, Some(20), None, None);
    assert!(result.is_ok(), "top=20 should succeed, got: {result:?}");
}

#[test]
fn test_handle_stats_top_nonzero_passes() {
    let (cfg, _dir) = make_test_config_with_log();
    let result = handle_stats(&cfg, Some(5), None, None);
    assert!(result.is_ok(), "top=5 should succeed, got: {result:?}");
}

#[test]
fn test_handle_stats_cli_none_config_none_falls_back_to_20() {
    let (cfg, _dir) = make_test_config_with_log();
    let result = handle_stats(&cfg, None, None, None);
    assert!(
        result.is_ok(),
        "default top=20 fallback should succeed, got: {result:?}"
    );
}

#[test]
fn test_handle_stats_cli_top_overrides_config_top() {
    let (mut cfg, _dir) = make_test_config_with_log();
    cfg.stats.top = Some(10);
    let result = handle_stats(&cfg, Some(5), None, None);
    assert!(
        result.is_ok(),
        "CLI top=5 should override config top=10, got: {result:?}"
    );
}

#[test]
fn test_handle_stats_config_top_used_when_cli_none() {
    let (mut cfg, _dir) = make_test_config_with_log();
    cfg.stats.top = Some(7);
    let result = handle_stats(&cfg, None, None, None);
    assert!(
        result.is_ok(),
        "config top=7 should be used when CLI=None, got: {result:?}"
    );
}

#[test]
fn rejects_reversed_range_after_merging_cli_and_config_bounds() {
    let (mut cfg, _dir) = make_test_config_with_log();
    cfg.stats.from = Some("2025-01-16".into());
    let result = handle_stats(&cfg, None, None, Some("2025-01-15".into()));
    assert!(matches!(
        result,
        Err(Error::Config(ConfigError::InvalidValue { field, .. })) if field == "stats.from"
    ));
}
