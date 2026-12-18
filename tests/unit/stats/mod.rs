use super::config::{ReportOptions, StatsConfig};
use super::runner::{collect_report, run_stats};
use crate::config::{Config, CsvExporterConfig, ExporterConfig, SqllogConfig};
use crate::error::{ConfigError, Error};

fn make_csv_config(log_path: &str, csv_path: &str) -> Config {
    Config {
        sqllog: SqllogConfig {
            inputs: vec![log_path.to_string()],
            path_deprecated: None,
        },
        exporter: ExporterConfig {
            database: None,
            parquet: None,
            csv: Some(CsvExporterConfig {
                file: csv_path.to_string(),
                overwrite: true,
                ..CsvExporterConfig::default()
            }),
        },
        ..Default::default()
    }
}

fn write_test_log(path: &std::path::Path, count: usize) {
    use std::fmt::Write as _;
    let mut buf = String::with_capacity(count * 180);
    for idx in 0..count {
        writeln!(
            buf,
            "2025-01-15 10:30:28.001 (EP[0] sess:0x{idx:04x} user:TESTUSER trxid:{idx} stmt:0x1 appname:App ip:10.0.0.1) [ORA] : SELECT * FROM t WHERE id={idx}. EXECTIME: {exec}(ms) ROWCOUNT: 1(rows) EXEC_ID: {idx}.",
            exec = (idx * 7) % 100 + 1,
        ).unwrap();
    }
    std::fs::write(path, buf).unwrap();
}

#[test]
fn test_run_stats_does_not_create_export_files() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_file = dir.path().join("test.log");
    write_test_log(&log_file, 3);
    let csv_path = dir.path().join("out").join("data.csv");
    let cfg = make_csv_config(log_file.to_str().unwrap(), csv_path.to_str().unwrap());
    run_stats(&cfg, 10).unwrap();
    assert!(!dir.path().join("out").exists());
}

#[test]
fn test_run_stats_propagates_no_files_found() {
    let dir = tempfile::TempDir::new().unwrap();
    let csv_path = dir.path().join("out.csv");
    // 传入存在但为空目录（log_files 返回空列表触发 NoFilesFound）
    let empty_dir = dir.path().join("empty");
    std::fs::create_dir_all(&empty_dir).unwrap();
    let cfg = make_csv_config(empty_dir.to_str().unwrap(), csv_path.to_str().unwrap());
    let result = run_stats(&cfg, 5);
    assert!(result.is_err(), "empty input should return Err");
}

#[test]
fn test_run_stats_skips_parse_errors() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_file = dir.path().join("mixed.log");
    let content = "not a DM SQL log record\n2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT id FROM orders. EXECTIME: 5(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n";
    std::fs::write(&log_file, content).unwrap();
    let csv_path = dir.path().join("out.csv");
    let cfg = make_csv_config(log_file.to_str().unwrap(), csv_path.to_str().unwrap());
    // 应返回 Ok，且不产生聚合结果文件。
    run_stats(&cfg, 5).unwrap();
    assert!(!dir.path().join("slow_sql.csv").exists());
    assert!(!dir.path().join("frequent_sql.csv").exists());
}

#[test]
fn test_run_stats_rejects_invalid_from() {
    let dir = tempfile::TempDir::new().unwrap();
    let csv_path = dir.path().join("out.csv");
    let mut cfg = make_csv_config(dir.path().to_str().unwrap(), csv_path.to_str().unwrap());
    cfg.stats.from = Some("bad".to_string());
    let result = run_stats(&cfg, 5);
    assert!(result.is_err(), "invalid from should return Err");
    match result.unwrap_err() {
        Error::Config(ConfigError::InvalidValue { field, .. }) => {
            assert_eq!(field, "stats.from");
        }
        other => panic!("expected ConfigError::InvalidValue, got: {other:?}"),
    }
}

#[test]
fn test_run_stats_rejects_invalid_to() {
    let dir = tempfile::TempDir::new().unwrap();
    let csv_path = dir.path().join("out.csv");
    let mut cfg = make_csv_config(dir.path().to_str().unwrap(), csv_path.to_str().unwrap());
    cfg.stats.to = Some("20240101".to_string());
    let result = run_stats(&cfg, 5);
    assert!(result.is_err(), "invalid to should return Err");
    match result.unwrap_err() {
        Error::Config(ConfigError::InvalidValue { field, .. }) => {
            assert_eq!(field, "stats.to");
        }
        other => panic!("expected ConfigError::InvalidValue, got: {other:?}"),
    }
}

#[test]
fn report_retains_scan_counts_when_the_window_excludes_all_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mixed.log");
    write_test_log(&path, 2);
    let records = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("not a DM SQL log record\n{records}")).unwrap();
    let cfg = make_csv_config(path.to_str().unwrap(), "ignored.csv");
    let stats = StatsConfig {
        from: Some("2025-01-16".into()),
        ..Default::default()
    };
    let report = collect_report(&cfg, stats, ReportOptions::default()).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(
        report.to_string(),
        "已打开 1 个文件，有 2 条 [ORA] 记录，均在所选时间范围之外，读取或解析失败 1 次。\n"
    );
}

#[test]
fn one_approximation_notice_covers_both_default_rankings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("frequent.log");
    write_test_log(&path, super::percentile::EXACT_LIMIT + 1);
    let cfg = make_csv_config(path.to_str().unwrap(), "ignored.csv");
    let report = collect_report(&cfg, StatsConfig::default(), ReportOptions::default())
        .unwrap()
        .to_string();

    assert!(report.contains("Frequent SQL (top 1)"));
    assert!(report.contains("P95 SQL (top 1)"));
    assert_eq!(report.matches("使用近似 P95").count(), 1);
}

#[test]
fn zero_top_is_a_config_error_even_at_the_library_boundary() {
    let cfg = Config::default();
    for result in [
        run_stats(&cfg, 0),
        crate::cli::stats::handle_stats(&cfg, Some(0), None, None),
    ] {
        assert!(
            matches!(result, Err(Error::Config(ConfigError::InvalidValue { field, .. })) if field == "stats.top")
        );
    }
}
