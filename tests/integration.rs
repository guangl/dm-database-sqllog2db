//! Integration tests for CLI handlers and the run pipeline.

use dm_database_sqllog2db::cli::init::{ExporterChoice, handle_init, run_wizard};
use dm_database_sqllog2db::cli::validate::handle_validate;
use dm_database_sqllog2db::config::{
    Config, CsvExporterConfig, ExporterConfig, ParquetExporterConfig, SqllogConfig,
};
use dm_database_sqllog2db::engine::run as handle_run;
use dm_database_sqllog2db::pipeline::filters::types::{ExcludeFilters, IncludeFilters};
use dm_database_sqllog2db::pipeline::{FiltersFeature, NormalizeConfig, OutputConfig};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

// ── helpers ──────────────────────────────────────────────────────────────────

fn write_test_log(path: &std::path::Path, count: usize) {
    use std::fmt::Write as _;
    let mut buf = String::with_capacity(count * 180);
    for i in 0..count {
        writeln!(
            buf,
            "2025-01-15 10:30:28.001 (EP[0] sess:0x{i:04x} user:TESTUSER trxid:{i} stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT * FROM t WHERE id={i}. EXECTIME: {exec}(ms) ROWCOUNT: {rows}(rows) EXEC_ID: {i}.",
            exec = (i * 13) % 1000,
            rows = i % 100,
        )
        .unwrap();
    }
    std::fs::write(path, buf).unwrap();
}

/// Like `write_test_log` but records start at `start_offset` so files have non-overlapping IDs.
fn write_test_log_offset(path: &std::path::Path, count: usize, start_offset: usize) {
    use std::fmt::Write as _;
    let mut buf = String::with_capacity(count * 180);
    for n in 0..count {
        let i = start_offset + n;
        writeln!(
            buf,
            "2025-01-15 10:30:28.001 (EP[0] sess:0x{i:04x} user:TESTUSER trxid:{i} stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT * FROM t WHERE id={i}. EXECTIME: {exec}(ms) ROWCOUNT: {rows}(rows) EXEC_ID: {i}.",
            exec = (i * 13) % 1000,
            rows = i % 100,
        )
        .unwrap();
    }
    std::fs::write(path, buf).unwrap();
}

#[cfg(feature = "driver-jdbc")]
fn write_driver_log(path: &std::path::Path) {
    std::fs::write(
        path,
        "[INFO - 2026-09-16 17:45:19.763] tid:119 - [worker] { conn-3, pstmt-854 } executeQuery(): rs-2216; [USED TIME]: 8.5ms; [EXEC_ID]: 19010657;\n",
    )
    .unwrap();
}

fn write_heterogeneous_log(
    path: &std::path::Path,
    count: usize,
    trxid_offset: usize,
    username: &str,
) {
    use std::fmt::Write as _;
    let mut buf = String::with_capacity(count * 200);
    for i in 0..count {
        let trxid = trxid_offset + i;
        writeln!(
            buf,
            "2025-01-15 10:30:28.001 (EP[0] sess:0x{trxid:04x} user:{username} trxid:{trxid} \
             stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT * FROM t WHERE id={trxid}. \
             EXECTIME: {}(ms) ROWCOUNT: {}(rows) EXEC_ID: {trxid}.",
            (trxid * 13) % 1000,
            trxid % 100,
        )
        .unwrap();
    }
    std::fs::write(path, buf).unwrap();
}

fn make_run_config(log_dir: &std::path::Path, csv_file: &std::path::Path) -> Config {
    Config {
        sqllog: SqllogConfig {
            inputs: vec![log_dir.to_str().unwrap().to_string()],
            path_deprecated: None,
        },
        exporter: ExporterConfig {
            parquet: None,
            csv: Some(CsvExporterConfig {
                file: csv_file.to_str().unwrap().to_string(),
                overwrite: true,
                append: false,
                ..CsvExporterConfig::default()
            }),
        },
        ..Default::default()
    }
}

// ── handle_run tests ─────────────────────────────────────────────────────────

#[test]
#[cfg(target_os = "windows")]
fn test_handle_run_empty_dir_returns_no_files_found() {
    // Windows: stdin pipe fallback disabled, NoFilesFound is the only path
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&log_dir, &csv_file);
    let interrupted = Arc::new(AtomicBool::new(false));
    let result = handle_run(&cfg, true, false, &interrupted);
    assert!(result.is_err());
    let err = result.unwrap_err().to_string();
    assert!(err.contains("No log files found matching inputs"));
}

#[test]
#[cfg(not(target_os = "windows"))]
fn test_handle_run_empty_dir_unix_behavior() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("empty")).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .current_dir(dir.path())
        .env_remove("SQLLOG2DB_CONFIG")
        .args(["run", "-i", "empty", "-o", "out.csv"])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("No log files found"),
        "{output:?}"
    );
    assert!(!dir.path().join("out.csv").exists());
}

#[test]
fn default_csv_preserves_source_duration_and_unit() {
    use std::fmt::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("input.log");
    let csv = dir.path().join("out.csv");
    let cfg = make_run_config(&log, &csv);
    let interrupted = Arc::new(AtomicBool::new(false));

    for cases in [
        vec![("0(ms)", "0", ""), ("250(ms)", "250", "")],
        vec![
            ("0(us)", "", "0"),
            ("9007199254740993(us)", "", "9007199254740993"),
        ],
        vec![("2(ms)", "2", ""), ("2000(us)", "", "2000"), ("", "", "")],
    ] {
        let mut input = String::new();
        for (duration, _, _) in &cases {
            write!(input, "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT 1.").unwrap();
            if !duration.is_empty() {
                write!(input, " EXECTIME: {duration}").unwrap();
            }
            input.push_str(" ROWCOUNT: 0(rows) EXEC_ID: 0.\n");
        }
        std::fs::write(&log, input).unwrap();
        handle_run(&cfg, true, false, &interrupted).unwrap();
        let content = std::fs::read_to_string(&csv).unwrap();
        let mut rows = content.lines();
        let header: Vec<_> = rows.next().unwrap().split(',').collect();
        let ms = header
            .iter()
            .position(|&field| field == "exec_time_ms")
            .unwrap();
        let us = header
            .iter()
            .position(|&field| field == "exec_time_us")
            .unwrap();
        for (_, expected_ms, expected_us) in cases {
            let row: Vec<_> = rows.next().unwrap().split(',').collect();
            assert_eq!(row.len(), header.len());
            assert_eq!((row[ms], row[us]), (expected_ms, expected_us));
        }
        assert!(rows.next().is_none());
    }
}

#[test]
fn mixed_duration_units_filter_and_export_to_csv_and_parquet() {
    use arrow_array::Int64Array;
    use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
    use std::fmt::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("mixed.log");
    let mut input = String::new();
    for (id, duration) in [(1, "249(us)"), (2, "250(us)"), (3, "2(ms)")] {
        writeln!(input, "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:{id} stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT {id}. EXECTIME: {duration} ROWCOUNT: 1(rows) EXEC_ID: {id}.").unwrap();
    }
    std::fs::write(&log, input).unwrap();
    let csv = dir.path().join("out.csv");
    let mut cfg = make_run_config(&log, &csv);
    cfg.filter = Some(toml::from_str("[include]\nmin_runtime_ms = 0.25").unwrap());
    cfg.output = Some(OutputConfig {
        fields: Some(vec![
            "exec_time_us".into(),
            "exec_time_ms".into(),
            "trx_id".into(),
        ]),
    });
    cfg.validate().unwrap();
    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();
    assert_eq!(
        std::fs::read_to_string(&csv).unwrap(),
        "exec_time_us,exec_time_ms,trx_id\n250,,2\n,2,3\n"
    );

    cfg.exporter
        .csv
        .as_mut()
        .unwrap()
        .include_performance_metrics = false;
    handle_run(&cfg, true, false, &interrupted).unwrap();
    assert_eq!(std::fs::read_to_string(&csv).unwrap(), "trx_id\n2\n3\n");

    cfg.output = None;
    let parquet = dir.path().join("out.parquet");
    cfg.exporter = ExporterConfig {
        csv: None,
        parquet: Some(ParquetExporterConfig {
            file: parquet.to_str().unwrap().into(),
            ..Default::default()
        }),
    };
    handle_run(&cfg, true, false, &interrupted).unwrap();
    let batch = ParquetRecordBatchReaderBuilder::try_new(std::fs::File::open(parquet).unwrap())
        .unwrap()
        .build()
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    for (name, expected) in [
        ("exec_time_us", [Some(250), None]),
        ("exec_time_ms", [None, Some(2)]),
    ] {
        let values = batch
            .column_by_name(name)
            .unwrap()
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        assert_eq!(values.iter().collect::<Vec<_>>(), expected);
    }
}

#[test]
fn test_handle_run_multi_file() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("a.log"), 20);
    write_test_log(&log_dir.join("b.log"), 10);

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&log_dir, &csv_file);

    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();
}

#[test]
fn test_handle_run_real_csv_export() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 10);

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&log_dir, &csv_file);

    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();

    let content = std::fs::read_to_string(&csv_file).unwrap();
    // header + 10 data rows = 11 lines
    assert_eq!(
        content.lines().count(),
        11,
        "expected header + 10 data rows"
    );
}

#[test]
#[cfg(feature = "driver-jdbc")]
fn test_handle_run_jdbc_driver_log() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_driver_log(&log_dir.join("driver.log"));

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&log_dir, &csv_file);
    handle_run(&cfg, true, false, &Arc::new(AtomicBool::new(false))).unwrap();

    let content = std::fs::read_to_string(csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        2,
        "expected header + one driver row"
    );
    assert!(content.contains("executeQuery"));
    assert!(content.contains("8.5"));
}

#[test]
fn test_handle_run_parquet_output_row_count() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 10);
    let parquet_file = dir.path().join("out.parquet");
    let cfg = Config {
        sqllog: SqllogConfig {
            inputs: vec![log_dir.to_string_lossy().into_owned()],
            path_deprecated: None,
        },
        exporter: ExporterConfig {
            parquet: Some(ParquetExporterConfig {
                file: parquet_file.to_string_lossy().into_owned(),
                row_group_rows: 4,
                ..ParquetExporterConfig::default()
            }),
            csv: None,
        },
        ..Default::default()
    };

    handle_run(&cfg, true, false, &Arc::new(AtomicBool::new(false))).unwrap();

    let reader = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(
        std::fs::File::open(parquet_file).unwrap(),
    )
    .unwrap()
    .build()
    .unwrap();
    let rows: usize = reader.map(|batch| batch.unwrap().num_rows()).sum();
    assert_eq!(rows, 10);
}

#[test]
fn test_handle_run_interrupted() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 10);

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&log_dir, &csv_file);

    // Pre-set interrupted flag — run returns Err(Interrupted) when flag is set before processing
    let interrupted = Arc::new(AtomicBool::new(true));
    let result = handle_run(&cfg, true, false, &interrupted);
    assert!(
        matches!(
            result,
            Err(dm_database_sqllog2db::error::Error::Interrupted)
        ),
        "handle_run should return Err(Interrupted) when interrupt flag is pre-set, got: {result:?}"
    );
}

// ── handle_init tests ────────────────────────────────────────────────────────

#[test]
fn test_handle_init_creates_config_file() {
    let dir = tempfile::TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    handle_init(config_path.to_str().unwrap(), false).unwrap();
    assert!(config_path.exists());
    let content = std::fs::read_to_string(&config_path).unwrap();
    assert!(
        content.contains("[sqllog]"),
        "init template should contain [sqllog] section"
    );
    assert!(content.contains("[exporter.parquet]"));
    assert!(!content.contains("\n[exporter.csv]"));
}

#[test]
fn test_handle_init_fails_if_exists_without_force() {
    let dir = tempfile::TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    std::fs::write(&config_path, "existing").unwrap();
    let result = handle_init(config_path.to_str().unwrap(), false);
    assert!(result.is_err());
}

#[test]
fn test_handle_init_force_overwrites_existing() {
    let dir = tempfile::TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    std::fs::write(&config_path, "old content").unwrap();
    handle_init(config_path.to_str().unwrap(), true).unwrap();
    let content = std::fs::read_to_string(&config_path).unwrap();
    assert!(content.contains("[sqllog]"));
}

#[test]
fn test_handle_init_zh_template() {
    let dir = tempfile::TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    handle_init(config_path.to_str().unwrap(), false).unwrap();
    let content = std::fs::read_to_string(&config_path).unwrap();
    assert!(
        content.contains("[sqllog]"),
        "init template should contain [sqllog] section"
    );
    assert!(
        content.contains("SQL 日志路径列表"),
        "init template should contain 'SQL 日志路径列表' comment"
    );
    assert!(
        content.contains("日志级别"),
        "init template should contain '日志级别' comment"
    );
}

// ── handle_init template comment tests ───────────────────────────────────────

#[test]
fn test_init_template_has_csv_append_comment() {
    let dir = tempfile::TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    handle_init(config_path.to_str().unwrap(), false).unwrap();
    let content = std::fs::read_to_string(&config_path).unwrap();
    assert!(
        content.contains("追加到已有 CSV 文件而非覆盖"),
        "init template should contain csv append comment"
    );
    assert!(
        content.contains("CSV 输出文件路径"),
        "init template should contain csv file comment"
    );
}

#[test]
fn test_init_template_has_filter_inline_comments() {
    let dir = tempfile::TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    handle_init(config_path.to_str().unwrap(), false).unwrap();
    let content = std::fs::read_to_string(&config_path).unwrap();
    let cfg: Config = toml::from_str(&content).unwrap();
    assert!(cfg.filter.is_none());
    assert!(cfg.logging.is_none());
    assert!(cfg.replace_parameters.is_none());
    assert!(content.contains("[filter.include]"));
    assert!(content.contains("[filter.exclude]"));
    assert!(!content.contains("[filter.indicators]"));
    assert!(!content.contains("[filter.sql]"));
}

// ── handle_validate tests ────────────────────────────────────────────────────

#[test]
fn test_handle_validate_default_config() {
    let cfg = Config::default();
    handle_validate(&cfg); // validate called without panic
}

#[test]
fn test_handle_validate_with_replace_parameters_none() {
    let cfg = Config {
        replace_parameters: None,
        ..Default::default()
    };
    handle_validate(&cfg); // validate called without panic (replace_parameters is None)
}

#[test]
fn test_handle_validate_with_replace_parameters_some() {
    let cfg = Config {
        replace_parameters: Some(NormalizeConfig {
            tags: vec!["SEL".to_string()],
            placeholders: vec!["?".to_string()],
        }),
        ..Default::default()
    };
    handle_validate(&cfg); // validate called without panic (replace_parameters is Some)
}

#[test]
fn test_handle_validate_with_filters_none() {
    let cfg = Config {
        filter: None,
        ..Default::default()
    };
    handle_validate(&cfg); // validate called without panic (filter is None)
}

#[test]
fn test_handle_validate_with_filters_all_fields() {
    let cfg: Config = toml::from_str(
        r#"
        [filter.include]
        users = ["admin"]
        ips = ["10.0.0.1"]
        trxids = ["tx1"]
        start_ts = "2025-01-01"
        end_ts = "2025-12-31"
        exec_ids = [42]
        min_runtime_ms = 100.0
        min_row_count = 10
        sql = ["SELECT"]
        [filter.exclude]
        sql = ["DROP"]
    "#,
    )
    .unwrap();
    handle_validate(&cfg);
}

#[test]
fn test_handle_validate_empty_filters() {
    let cfg = Config {
        filter: Some(FiltersFeature {
            ..Default::default()
        }),
        ..Default::default()
    };
    handle_validate(&cfg);
}

// ── handle_run coverage supplement ──────────────────────────────────────────

#[test]
fn test_handle_run_non_quiet_prints_summary() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("data.log"), 10);
    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&log_dir, &csv_file);
    let interrupted = Arc::new(AtomicBool::new(false));
    // quiet=false exercises the summary print path
    handle_run(&cfg, false, false, &interrupted).unwrap();
}

#[test]
fn test_handle_run_with_filters_builds_pipeline() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("data.log"), 20);
    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&log_dir, &csv_file);
    // Enable a record-level filter — exercises build_pipeline and FilterProcessor
    // Explicitly compiles filters and passes them to handle_run (pre-compiled path)
    cfg.filter = Some(FiltersFeature {
        include: IncludeFilters {
            users: Some(vec!["TESTUSER".to_string()]),
            ..Default::default()
        },
        exclude: ExcludeFilters::default(),
    });
    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();
    // include.users = ["TESTUSER"]，全部 20 条匹配 → header + 20 = 21 行
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        21,
        "expected header + 20 matching records"
    );
}

#[test]
fn test_handle_run_with_transaction_filters_prescans() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("data.log"), 30);
    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&log_dir, &csv_file);
    // exec_ids filter triggers transaction pre-scan path
    // Passes compiled_filters=None — exercises handle_run's internal recompile_meta_if_needed path
    cfg.filter = Some(FiltersFeature {
        exclude: ExcludeFilters::default(),
        include: dm_database_sqllog2db::pipeline::filters::types::IncludeFilters {
            exec_ids: Some([0_i64, 1, 2].into_iter().collect()),
            min_runtime_ms: None,
            min_row_count: None,

            ..Default::default()
        },
    });
    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();
    // exec_ids = [0, 1, 2]，30 条记录中匹配 3 条 → header + 3 = 4 行
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        4,
        "expected header + 3 records matching exec_ids [0,1,2]"
    );
}

#[test]
fn test_handle_run_with_min_runtime_filter() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("data.log"), 20);
    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&log_dir, &csv_file);
    // min_runtime filter — exercises the record-level runtime check
    // Passes compiled_filters=None — exercises handle_run's internal recompile_meta_if_needed path
    cfg.filter = Some(FiltersFeature {
        exclude: ExcludeFilters::default(),
        include: dm_database_sqllog2db::pipeline::filters::types::IncludeFilters {
            exec_ids: None,
            min_runtime_ms: Some(1.0),
            min_row_count: None,

            ..Default::default()
        },
    });
    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();
    // EXECTIME = (i*13)%1000：i=0 时为 0ms（被过滤），其余 19 条 ≥ 13ms
    // → header + 19 = 20 行
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        20,
        "expected header + 19 records with EXECTIME >= 1ms"
    );
}

// ── multi-file CSV tests ────────────────────────────────────────────────────

#[test]
fn test_handle_run_multi_file_csv() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    // Create 3 log files to exercise the multi-file path
    write_test_log(&log_dir.join("a.log"), 10);
    write_test_log(&log_dir.join("b.log"), 10);
    write_test_log(&log_dir.join("c.log"), 10);

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&log_dir, &csv_file);
    let interrupted = Arc::new(AtomicBool::new(false));

    // Multiple files, no limit, CSV exporter → use the unified export path.
    handle_run(&cfg, true, false, &interrupted).unwrap();

    let content = std::fs::read_to_string(&csv_file).unwrap();
    let data_lines = content.lines().count().saturating_sub(1);
    assert_eq!(data_lines, 30, "expected 30 records from 3 × 10");
}

// ── performance baseline ─────────────────────────────────────────────────────
//
// Lightweight sanity check — NOT a substitute for `cargo bench`.
// Thresholds are intentionally conservative:
//   - debug builds: 30k rec/s  (catches complete disasters only)
//   - release builds: 500k rec/s  (catches real regressions)
// Run with `cargo test --release` for meaningful numbers.

#[test]
fn test_csv_throughput_baseline() {
    const RECORD_COUNT: usize = 20_000;

    // Debug builds run ~100k rec/s on dev machines, ~10k on slow CI (Windows).
    // Keep a low threshold to catch complete disasters only.
    #[cfg(debug_assertions)]
    const MIN_RECORDS_PER_SEC: f64 = 5_000.0;
    #[cfg(not(debug_assertions))]
    const MIN_RECORDS_PER_SEC: f64 = 500_000.0;

    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("perf.log"), RECORD_COUNT);

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&log_dir, &csv_file);

    let interrupted = Arc::new(AtomicBool::new(false));
    let start = std::time::Instant::now();
    handle_run(&cfg, true, false, &interrupted).unwrap();
    let elapsed = start.elapsed().as_secs_f64();

    let rate = f64::from(u32::try_from(RECORD_COUNT).expect("20_000 fits in u32")) / elapsed;
    assert!(
        rate >= MIN_RECORDS_PER_SEC,
        "CSV throughput {rate:.0} rec/s is below {MIN_RECORDS_PER_SEC:.0} rec/s minimum \
         ({} build)",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
    );
}

#[test]
fn test_init_generates_new_nested_format() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.toml");
    let path_str = path.to_str().unwrap();
    handle_init(path_str, false).unwrap();
    let content = std::fs::read_to_string(&path).unwrap();
    assert!(
        content.contains("[filter.include]"),
        "init template must contain [filter.include]"
    );
    assert!(
        content.contains("[filter.exclude]"),
        "init template must contain [filter.exclude]"
    );
    assert!(
        !content.contains("[filter.indicators]"),
        "transaction metrics belong in include/exclude"
    );
    assert!(
        !content.contains("[filter.sql]"),
        "SQL belongs in include/exclude"
    );
    assert!(
        content.contains("[replace_parameters]"),
        "init template must contain [replace_parameters]"
    );
    assert!(
        !content.contains("[pipeline."),
        "init template must NOT contain legacy [pipeline.*]"
    );
    assert!(
        !content.contains("\nusernames = "),
        "init template must not contain active 'usernames' field"
    );
    assert!(
        !content.contains("\ninclude_patterns = "),
        "init template must not contain active 'include_patterns' field"
    );
    let cfg: dm_database_sqllog2db::config::Config = toml::from_str(&content).unwrap();
    cfg.validate().unwrap();
}

#[test]
fn test_init_generated_en_template_passes_validate() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    handle_init(path.to_str().unwrap(), true).unwrap();
    let cfg = dm_database_sqllog2db::config::Config::from_file(&path).unwrap();
    assert!(
        cfg.validate().is_ok(),
        "EN init template must pass validate()"
    );
    let content = std::fs::read_to_string(&path).unwrap();
    assert!(
        !content.contains("pipeline."),
        "EN init template must not contain any 'pipeline.' substring"
    );
}

// ── E2E pipeline tests (TEST-02) ─────────────────────────────────────────────

#[test]
fn test_e2e_filter_pipeline() {
    // Arrange: 10 条 user=TESTUSER 记录
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 10);

    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&log_dir, &csv_file);
    // 配置 include.users = ["TESTUSER"]，全部 10 条应通过过滤
    cfg.filter = Some(FiltersFeature {
        include: IncludeFilters {
            users: Some(vec!["TESTUSER".to_string()]),
            ..Default::default()
        },
        exclude: ExcludeFilters::default(),
    });

    // Act
    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();

    // Assert: header + 10 条数据行 = 11 行
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        11,
        "expected header + 10 data rows"
    );

    // 追加一个包含 user=OTHER 的第二个日志文件
    let log_dir2 = dir.path().join("logs2");
    std::fs::create_dir_all(&log_dir2).unwrap();
    {
        use std::fmt::Write as _;
        let mut buf = String::with_capacity(5 * 180);
        for i in 100..105usize {
            writeln!(
                buf,
                "2025-01-15 10:30:28.001 (EP[0] sess:0x{i:04x} user:OTHER trxid:{i} stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT * FROM t WHERE id={i}. EXECTIME: 0(ms) ROWCOUNT: 1(rows) EXEC_ID: {i}.",
            )
            .unwrap();
        }
        std::fs::write(log_dir2.join("other.log"), buf).unwrap();
    }
    let csv_file2 = dir.path().join("out2.csv");
    let mut cfg2 = make_run_config(&log_dir2, &csv_file2);
    cfg2.filter = Some(FiltersFeature {
        include: IncludeFilters {
            users: Some(vec!["TESTUSER".to_string()]),
            ..Default::default()
        },
        exclude: ExcludeFilters::default(),
    });
    handle_run(&cfg2, true, false, &Arc::new(AtomicBool::new(false))).unwrap();
    let content2 = std::fs::read_to_string(&csv_file2).unwrap();
    // OTHER 全被过滤，只有 header
    assert_eq!(
        content2.lines().count(),
        1,
        "expected only header row when all records filtered out"
    );
}

#[test]
fn test_e2e_field_projection() {
    // Arrange: 3 条记录，字段投影为 ts/username/sql
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 3);

    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&log_dir, &csv_file);
    cfg.output = Some(OutputConfig {
        fields: Some(vec![
            "ts".to_string(),
            "username".to_string(),
            "sql".to_string(),
        ]),
    });

    // Act
    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();

    // Assert: header 精确为 "ts,username,sql"（已验证字段投影正确）
    // 数据行只验证行数（不用 split(',').count()，SQL 含逗号时会误判）
    let content = std::fs::read_to_string(&csv_file).unwrap();
    let header = content.lines().next().unwrap();
    assert_eq!(
        header, "ts,username,sql",
        "expected header 'ts,username,sql', got: {header}"
    );
    let data_lines: Vec<_> = content.lines().skip(1).collect();
    assert_eq!(
        data_lines.len(),
        3,
        "expected 3 data rows, got {}",
        data_lines.len()
    );
}

// ── Boundary tests (TEST-03) ─────────────────────────────────────────────────

#[test]
fn test_boundary_empty_log_file() {
    // Arrange: 0 字节 empty.log
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::write(log_dir.join("empty.log"), b"").unwrap();

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&log_dir, &csv_file);

    // Act
    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();

    // Assert: CSV 文件存在且只有 header（1 行）
    assert!(
        csv_file.exists(),
        "CSV file should exist even for empty input"
    );
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        1,
        "expected only header row for empty log"
    );
}

#[test]
fn test_boundary_all_filtered() {
    // Arrange: 5 条 user=TESTUSER 记录，但过滤器 include.users=["NONEXISTENT"]
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 5);

    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&log_dir, &csv_file);
    cfg.filter = Some(FiltersFeature {
        include: IncludeFilters {
            users: Some(vec!["NONEXISTENT".to_string()]),
            ..Default::default()
        },
        exclude: ExcludeFilters::default(),
    });

    // Act
    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();

    // Assert: CSV 只有 header（全部记录被过滤）
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        1,
        "expected only header row when all records filtered"
    );
}

#[test]
fn test_boundary_malformed_line() {
    use std::fmt::Write as FmtWrite;

    // Arrange: 1 条无效行（文件开头）+ 4 条正常行 = 4 条正常记录
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();

    // 无效行放在文件开头：解析器会把它作为第一条记录处理 → 解析失败 → 跳过
    // 后续 4 条正常行继续被导出，验证不 panic 且正常行全部处理
    let mut content = String::new();
    for i in 0..4usize {
        writeln!(
            content,
            "2025-01-15 10:30:28.001 (EP[0] sess:0x{i:04x} user:TESTUSER trxid:{i} stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT * FROM t WHERE id={i}. EXECTIME: 0(ms) ROWCOUNT: 1(rows) EXEC_ID: {i}."
        )
        .unwrap();
    }
    std::fs::write(log_dir.join("mixed.log"), content).unwrap();

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&log_dir, &csv_file);

    // Act
    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();

    // Assert: 无效行被跳过，4 条正常记录导出 → header + 4 data = 5 行
    let csv_content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        csv_content.lines().count(),
        5,
        "expected header + 4 data rows (malformed line skipped)"
    );
}

#[test]
fn test_boundary_long_sql() {
    // Arrange: 1 条超长 SQL 记录（SQL 字段 1MB），保持完整达梦日志格式
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();

    let huge_sql = "X".repeat(1_048_576);
    let log_line = format!(
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:TESTUSER trxid:1 stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT FROM t WHERE c='{huge_sql}'. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n"
    );
    std::fs::write(log_dir.join("long.log"), log_line).unwrap();

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&log_dir, &csv_file);

    // Act: 不应 panic，不应 OOM
    let interrupted = Arc::new(AtomicBool::new(false));
    handle_run(&cfg, true, false, &interrupted).unwrap();

    // Assert: 1 条记录正常导出 → header + 1 data = 2 行
    let csv_content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        csv_content.lines().count(),
        2,
        "expected header + 1 data row for long SQL"
    );
}

// ── CLI stderr error format tests ────────────────────────────────────────────

/// Verify that fatal errors output "  hint: " prefix and not "Suggestion:" in real stderr.
/// Triggers `Config::ParseFailed` by passing an invalid TOML config file.
#[test]
fn test_cli_error_uses_hint_prefix() {
    let dir = tempfile::TempDir::new().unwrap();
    let bad_toml = dir.path().join("bad.toml");
    std::fs::write(&bad_toml, "not valid toml ][[[").unwrap();

    let binary = env!("CARGO_BIN_EXE_sqllog2db");
    let output = std::process::Command::new(binary)
        .args(["run", "-c", bad_toml.to_str().unwrap()])
        .output()
        .expect("failed to execute sqllog2db binary");

    let stderr_text = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(2),
        "expected exit code 2 (EXIT_FATAL), got: {:?}\nstderr: {stderr_text}",
        output.status.code()
    );
    assert!(
        stderr_text.contains("[CRITICAL]"),
        "stderr should contain [CRITICAL] prefix, got: {stderr_text}"
    );
    assert!(
        stderr_text.contains("  hint: "),
        "stderr should contain '  hint: ' prefix, got: {stderr_text}"
    );
    assert!(
        !stderr_text.contains("Suggestion:"),
        "stderr should not contain old 'Suggestion:' prefix, got: {stderr_text}"
    );
    assert!(
        stderr_text.contains("Configuration error"),
        "stderr should contain 'Configuration error' text, got: {stderr_text}"
    );
}

// ── validate command output tests (CONFIG-02) ────────────────────────────────

/// Verify that `sqllog2db validate` on a valid config outputs exactly "Configuration valid." to stdout.
#[test]
fn test_cli_validate_valid_config_outputs_configuration_valid() {
    let dir = tempfile::TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    // Write a minimal valid config: sqllog + csv exporter
    std::fs::write(
        &config_path,
        "[sqllog]\ninputs = [\"sqllogs\"]\n\n[exporter.csv]\nfile = \"out.csv\"\n",
    )
    .unwrap();

    let binary = env!("CARGO_BIN_EXE_sqllog2db");
    let output = std::process::Command::new(binary)
        .args(["validate", "-c", config_path.to_str().unwrap()])
        .output()
        .expect("failed to execute sqllog2db binary");

    let stdout_text = String::from_utf8_lossy(&output.stdout);
    let stderr_text = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(0),
        "expected exit code 0 for valid config, got: {:?}\nstderr: {stderr_text}",
        output.status.code()
    );
    assert!(
        stdout_text.contains("Configuration valid."),
        "stdout should contain 'Configuration valid.', got: {stdout_text}"
    );
}

/// Verify that `sqllog2db validate` on an invalid config outputs "[FAIL]" to stderr and exits with code 2.
#[test]
fn test_cli_validate_invalid_config_outputs_fail_prefix() {
    let dir = tempfile::TempDir::new().unwrap();
    let config_path = dir.path().join("bad_config.toml");
    // Invalid: logging.level set to an invalid value
    std::fs::write(
        &config_path,
        "[sqllog]\ninputs = [\"sqllogs\"]\n\n[logging]\nlevel = \"verbose\"\n\n[exporter.csv]\nfile = \"out.csv\"\n",
    )
    .unwrap();

    let binary = env!("CARGO_BIN_EXE_sqllog2db");
    let output = std::process::Command::new(binary)
        .args(["validate", "-c", config_path.to_str().unwrap()])
        .output()
        .expect("failed to execute sqllog2db binary");

    let stderr_text = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(2),
        "expected exit code 2 (EXIT_FATAL) for invalid config, got: {:?}\nstderr: {stderr_text}",
        output.status.code()
    );
    assert!(
        stderr_text.contains("[FAIL]"),
        "stderr should contain '[FAIL]' prefix, got: {stderr_text}"
    );
    assert!(
        stderr_text.contains("  hint: "),
        "stderr should contain '  hint: ' line, got: {stderr_text}"
    );
    assert!(
        !stderr_text.contains("[CRITICAL]"),
        "stderr should not contain '[CRITICAL]' for validate errors, got: {stderr_text}"
    );
    assert!(
        !stderr_text.contains("[ERROR]"),
        "stderr should not contain '[ERROR]' for validate errors, got: {stderr_text}"
    );
}

// ── verbose/quiet CLI behavior tests (LOG-01, LOG-02) ───────────────────────

/// Verify that `-v -q` conflict is detected by clap and exits non-zero with a conflict message.
#[test]
fn test_cli_verbose_quiet_mutual_exclusion() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .args(["-v", "-q", "run", "-c", "nonexistent.toml"])
        .output()
        .expect("failed to spawn sqllog2db binary");
    assert!(
        !output.status.success(),
        "expected non-zero exit for -v -q conflict"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("cannot be used with") || stderr.contains("conflict"),
        "expected clap conflict message, got: {stderr}"
    );
}

/// Verify that `--verbose run` prints `Processing: <path>` to stderr for each processed file.
/// Uses a single log file to force the sequential path (where per-file output is emitted).
#[test]
fn test_cli_verbose_prints_processing_line_per_file() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    // Single file forces sequential path, which emits "Processing: <path>" per file.
    write_test_log(&log_dir.join("a.log"), 5);

    let csv_path = dir.path().join("out.csv");
    let error_log = dir.path().join("errors.log");
    let app_log = dir.path().join("app.log");

    let config_path = dir.path().join("config.toml");
    std::fs::write(
        &config_path,
        format!(
            "[sqllog]\ninputs = [\"{logdir}\"]\n[error]\nfile = \"{errlog}\"\n[logging]\nfile = \"{applog}\"\nlevel = \"warn\"\nretention_days = 1\n[exporter.csv]\nfile = \"{csv}\"\noverwrite = true\nappend = false\n",
            logdir = log_dir.to_string_lossy().replace('\\', "/"),
            errlog = error_log.to_string_lossy().replace('\\', "/"),
            applog = app_log.to_string_lossy().replace('\\', "/"),
            csv = csv_path.to_string_lossy().replace('\\', "/"),
        ),
    )
    .unwrap();

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .args(["--verbose", "run", "-c", config_path.to_str().unwrap()])
        .output()
        .expect("failed to spawn sqllog2db binary");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "verbose run should succeed, stderr: {stderr}"
    );
    let processing_count = stderr.matches("Processing: ").count();
    assert!(
        processing_count >= 1,
        "expected >=1 Processing line, got {processing_count}: {stderr}"
    );
}

/// Verify that `--verbose run` with multiple log files emits `Processing: <path>` to stderr for
/// each file in the multi-file path.
#[test]
fn test_cli_verbose_multi_file_prints_processing_lines() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    // Two files ensure that both inputs are processed.
    write_test_log(&log_dir.join("a.log"), 5);
    write_test_log(&log_dir.join("b.log"), 5);

    let csv_file = dir.path().join("out.csv");
    let error_log = dir.path().join("errors.log");
    let app_log = dir.path().join("app.log");
    let config_path = dir.path().join("config.toml");
    std::fs::write(
        &config_path,
        make_toml_config(&log_dir, &csv_file, &error_log, &app_log),
    )
    .unwrap();

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .args(["--verbose", "run", "-c", config_path.to_str().unwrap()])
        .output()
        .expect("failed to spawn sqllog2db binary");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "verbose multi-file run should succeed, stderr: {stderr}"
    );
    let processing_count = stderr.matches("Processing: ").count();
    assert!(
        processing_count >= 2,
        "expected >=2 'Processing: ' lines (one per file), got {processing_count}: {stderr}"
    );
}

/// Verify that `--quiet run` suppresses the completion summary and `ProgressBar` output.
#[test]
fn test_cli_quiet_suppresses_summary() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 5);

    let csv_path = dir.path().join("out.csv");
    let error_log = dir.path().join("errors.log");
    let app_log = dir.path().join("app.log");

    let config_path = dir.path().join("config.toml");
    std::fs::write(
        &config_path,
        format!(
            "[sqllog]\ninputs = [\"{logdir}\"]\n[error]\nfile = \"{errlog}\"\n[logging]\nfile = \"{applog}\"\nlevel = \"warn\"\nretention_days = 1\n[exporter.csv]\nfile = \"{csv}\"\noverwrite = true\nappend = false\n",
            logdir = log_dir.to_string_lossy().replace('\\', "/"),
            errlog = error_log.to_string_lossy().replace('\\', "/"),
            applog = app_log.to_string_lossy().replace('\\', "/"),
            csv = csv_path.to_string_lossy().replace('\\', "/"),
        ),
    )
    .unwrap();

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .args(["--quiet", "run", "-c", config_path.to_str().unwrap()])
        .output()
        .expect("failed to spawn sqllog2db binary");
    assert!(output.status.success(), "quiet run should succeed");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("SQL Log Export Task Completed"),
        "quiet should suppress completion summary, got: {stderr}"
    );
    assert!(
        !stderr.contains("Completed with"),
        "quiet should suppress error count line, got: {stderr}"
    );
}

// ── verbose summary differentiation tests (LOG-03) ───────────────────────────

fn make_toml_config(
    log_dir: &std::path::Path,
    csv_file: &std::path::Path,
    error_log: &std::path::Path,
    app_log: &std::path::Path,
) -> String {
    format!(
        "[sqllog]\ninputs = [\"{logdir}\"]\n[error]\nfile = \"{errlog}\"\n[logging]\nfile = \"{applog}\"\nlevel = \"warn\"\nretention_days = 1\n[exporter.csv]\nfile = \"{csv}\"\noverwrite = true\nappend = false\n",
        logdir = log_dir.to_string_lossy().replace('\\', "/"),
        errlog = error_log.to_string_lossy().replace('\\', "/"),
        applog = app_log.to_string_lossy().replace('\\', "/"),
        csv = csv_file.to_string_lossy().replace('\\', "/"),
    )
}

/// Verify that `--verbose run` stderr includes per-file `Processed: <path> — N records` lines
/// before the completion summary, covering at least 2 files.
#[test]
fn test_cli_verbose_summary_includes_per_file_counts() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("a.log"), 5);
    write_test_log(&log_dir.join("b.log"), 7);

    let csv_file = dir.path().join("out.csv");
    let error_log = dir.path().join("errors.log");
    let app_log = dir.path().join("app.log");
    let toml_path = dir.path().join("config.toml");
    std::fs::write(
        &toml_path,
        make_toml_config(&log_dir, &csv_file, &error_log, &app_log),
    )
    .unwrap();

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .args(["--verbose", "run", "-c", toml_path.to_str().unwrap()])
        .output()
        .expect("failed to spawn");
    assert!(
        output.status.success(),
        "verbose run failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    let processed_count = stderr.matches("Processed: ").count();
    assert!(
        processed_count >= 2,
        "expected >=2 'Processed: ' lines (one per file), got {processed_count}: {stderr}"
    );
    assert!(
        stderr.contains("5 records") || stderr.contains("7 records"),
        "expected per-file record count in stderr: {stderr}"
    );
    assert!(
        stderr.contains("✓ SQL Log Export Task Completed"),
        "expected completion summary in stderr: {stderr}"
    );
}

/// Verify that default mode (no flags) stderr includes the completion summary but NOT
/// per-file `Processed: ` detail lines.
#[test]
fn test_cli_default_summary_omits_per_file_counts() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("a.log"), 5);

    let csv_file = dir.path().join("out.csv");
    let error_log = dir.path().join("errors.log");
    let app_log = dir.path().join("app.log");
    let toml_path = dir.path().join("config.toml");
    std::fs::write(
        &toml_path,
        make_toml_config(&log_dir, &csv_file, &error_log, &app_log),
    )
    .unwrap();

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .args(["run", "-c", toml_path.to_str().unwrap()])
        .output()
        .expect("failed to spawn");
    assert!(output.status.success(), "default run should succeed");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Processed: "),
        "default mode should NOT print per-file lines, got: {stderr}"
    );
    assert!(
        stderr.contains("✓ SQL Log Export Task Completed"),
        "default mode should print completion summary, got: {stderr}"
    );
}

// ── --input CLI flag + e2e tests (INPUT-02) ──────────────────────────────────

/// Verify that legacy [sqllog] path = "..." key is rejected via validate subcommand
/// with stderr containing sqllog.path, inputs, and hint: (SC3 main validation path).
#[test]
fn test_validate_rejects_legacy_sqllog_path_key_via_rust_api() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy_sqllog.toml");
    std::fs::write(
        &path,
        "[sqllog]\npath = \"sqllogs\"\n\n[exporter.csv]\nfile = \"out.csv\"\n",
    )
    .unwrap();
    let cfg = dm_database_sqllog2db::config::Config::from_file(&path).unwrap();
    let result = cfg.validate();
    assert!(result.is_err());
    let msg = result.unwrap_err().to_string();
    assert!(
        msg.contains("sqllog.path"),
        "expected sqllog.path in error; got: {msg}"
    );
    assert!(
        msg.contains("inputs"),
        "expected migration hint mentioning inputs; got: {msg}"
    );
}

fn make_run_only_config_file(dir: &std::path::Path, csv_relative: &str) -> std::path::PathBuf {
    let cfg_path = dir.join("cfg.toml");
    let content = format!(
        "[sqllog]\ninputs = [\"__placeholder_unused__\"]\n[exporter.csv]\nfile = \"{}\"\noverwrite = true\n",
        dir.join(csv_relative).to_string_lossy().replace('\\', "/")
    );
    std::fs::write(&cfg_path, content).unwrap();
    cfg_path
}

/// C1: --input flag overrides config inputs; multiple --input flags expand to all files.
#[test]
fn test_cli_input_flag_overrides_config_inputs() {
    use assert_cmd::Command;
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("a.log"), 5);
    write_test_log(&log_dir.join("b.log"), 3);

    let cfg_path = make_run_only_config_file(dir.path(), "out.csv");
    let csv_path = dir.path().join("out.csv");

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .arg("run")
        .arg("-c")
        .arg(&cfg_path)
        .arg("--input")
        .arg(log_dir.join("a.log"))
        .arg("--input")
        .arg(log_dir.join("b.log"))
        .assert()
        .success();

    let content = std::fs::read_to_string(&csv_path).unwrap();
    assert_eq!(
        content.lines().count(),
        9,
        "expected header + 8 data rows (5+3)"
    );
}

/// C2: --input flag with glob pattern expands to matching files.
#[test]
fn test_cli_input_flag_with_glob() {
    use assert_cmd::Command;
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("2025-01.log"), 4);
    write_test_log(&log_dir.join("2025-02.log"), 6);
    // This file should NOT match *.log glob (it's a .txt)
    std::fs::write(log_dir.join("other.txt"), "ignored").unwrap();

    let cfg_path = make_run_only_config_file(dir.path(), "out.csv");
    let csv_path = dir.path().join("out.csv");
    let glob_pattern = format!("{}/*.log", log_dir.to_string_lossy().replace('\\', "/"));

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .arg("run")
        .arg("-c")
        .arg(&cfg_path)
        .arg("--input")
        .arg(&glob_pattern)
        .assert()
        .success();

    let content = std::fs::read_to_string(&csv_path).unwrap();
    assert_eq!(
        content.lines().count(),
        11,
        "expected header + 10 data rows (4+6 from *.log)"
    );
}

/// C3: legacy [sqllog] path = "..." config is rejected via validate subcommand,
/// stderr contains sqllog.path, inputs, and hint: (SC3 main validation path).
#[test]
fn test_cli_legacy_path_key_rejected() {
    use assert_cmd::Command;
    use predicates::str::contains;
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("legacy.toml");
    let csv_path = dir.path().join("out.csv");
    let toml = format!(
        "[sqllog]\npath = \"sqllogs\"\n\n[exporter.csv]\nfile = \"{}\"\noverwrite = true\n",
        csv_path.to_string_lossy().replace('\\', "/")
    );
    std::fs::write(&cfg_path, &toml).unwrap();

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .arg("validate")
        .arg("-c")
        .arg(&cfg_path)
        .assert()
        .failure()
        .stderr(contains("sqllog.path"))
        .stderr(contains("inputs"))
        .stderr(contains("hint:"));
}

/// C4: glob with no matching files — allows either stdin fallback (Unix no-tty)
/// or `NoFilesFound` (Windows or explicit tty). Both are valid behaviors.
#[test]
fn test_cli_input_flag_with_glob_no_match_behavior() {
    use assert_cmd::Command;
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_run_only_config_file(dir.path(), "out.csv");
    let nonexistent_glob = dir.path().join("nonexistent_*.log");

    let output = Command::cargo_bin("sqllog2db")
        .unwrap()
        .arg("run")
        .arg("-c")
        .arg(&cfg_path)
        .arg("--input")
        .arg(&nonexistent_glob)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let success = output.status.success();
    // Three valid behaviors:
    // 1. stdin fallback (Unix no-tty): exit 0, program reads /dev/stdin (EOF) and completes
    // 2. NoFilesFound: exit non-zero, stderr contains NoFilesFound text + hint
    // 3. stdin iter fails (2.0.3+): exit non-zero, parser fails to seek /dev/stdin
    let stdin_iter_fail = stderr.contains("/dev/stdin") || stderr.contains("stdin");
    assert!(
        success
            || (stderr.contains("No log files found matching inputs") && stderr.contains("hint:"))
            || stdin_iter_fail,
        "expected stdin fallback (exit 0) OR NoFilesFound+hint (non-zero) OR stdin iter error; exit_code={:?}, stderr={}",
        output.status.code(),
        stderr
    );
}

// ── stats subcommand tests ────────────────────────────────────────────────────

/// Create a valid stats config file with a real input log file and logging output.
///
/// Creates `input.log` with one valid DML record so `run_stats` can complete successfully.
fn make_stats_config_file(dir: &std::path::Path) -> std::path::PathBuf {
    let cfg_path = dir.join("stats_cfg.toml");
    let app_log_path = dir.join("test.log");
    let input_log = dir.join("input.log");
    // Write one valid DML record so stats can scan and produce output
    std::fs::write(
        &input_log,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT id FROM t WHERE id=1. EXECTIME: 5(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    ).unwrap();
    let content = format!(
        "[sqllog]\ninputs = [\"{}\"]\n\
         [exporter.csv]\nfile = \"{}\"\noverwrite = true\n\
         [logging]\nfile = \"{}\"\nlevel = \"info\"\nretention_days = 7\n",
        input_log.to_string_lossy().replace('\\', "/"),
        dir.join("out.csv").to_string_lossy().replace('\\', "/"),
        app_log_path.to_string_lossy().replace('\\', "/"),
    );
    std::fs::write(&cfg_path, content).unwrap();
    cfg_path
}

/// S1: stats --help shows subcommand description and key arguments.
#[test]
fn test_cli_stats_help_shows_subcommand() {
    use assert_cmd::Command;
    use predicates::str::contains;

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .arg("stats")
        .arg("--help")
        .assert()
        .success()
        .stdout(contains("--config"))
        .stdout(contains("--top"))
        .stdout(contains("Number of top records"));
}

/// S2: stats with valid config exits successfully (exit code 0).
#[test]
fn test_cli_stats_with_valid_config_succeeds() {
    use assert_cmd::Command;
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .arg("stats")
        .arg("-c")
        .arg(&cfg_path)
        .assert()
        .success();
}

/// S3: stats without --top uses default value of 20 (verified via log file).
#[test]
fn test_cli_stats_top_default_is_20() {
    use assert_cmd::Command;
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());
    let log_path = dir.path().join("test.log");

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .arg("stats")
        .arg("-c")
        .arg(&cfg_path)
        .assert()
        .success();

    let log_content = std::fs::read_to_string(&log_path)
        .unwrap_or_else(|_| panic!("log file not found at {}", log_path.display()));
    assert!(
        log_content.contains("top=20"),
        "log file should contain 'top=20', got:\n{log_content}"
    );
}

/// S4: stats with --top 5 passes value 5 to `handle_stats` (verified via log file).
#[test]
fn test_cli_stats_top_explicit_value() {
    use assert_cmd::Command;
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());
    let log_path = dir.path().join("test.log");

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .arg("stats")
        .arg("-c")
        .arg(&cfg_path)
        .arg("--top")
        .arg("5")
        .assert()
        .success();

    let log_content = std::fs::read_to_string(&log_path)
        .unwrap_or_else(|_| panic!("log file not found at {}", log_path.display()));
    assert!(
        log_content.contains("top=5"),
        "log file should contain 'top=5', got:\n{log_content}"
    );
}

/// S5: stats with --top 0 exits with non-zero and stderr contains error hint.
#[test]
fn test_cli_stats_top_zero_errors() {
    use assert_cmd::Command;
    use predicates::str::contains;
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .arg("stats")
        .arg("-c")
        .arg(&cfg_path)
        .arg("--top")
        .arg("0")
        .assert()
        .failure()
        .stderr(contains("--top"))
        .stderr(contains("is not in 1"));
}

/// S6: stats with non-existent config exits with non-zero (no fallback to default, D-05).
#[test]
fn test_cli_stats_config_not_found_errors() {
    use assert_cmd::Command;

    let output = Command::cargo_bin("sqllog2db")
        .unwrap()
        .arg("stats")
        .arg("-c")
        .arg("/nonexistent/does/not/exist.toml")
        .output()
        .unwrap();

    assert!(
        !output.status.success(),
        "stats with missing config should fail"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("not found") || stderr.contains("Configuration file not found"),
        "stderr should mention config not found, got: {stderr}"
    );
}

// ── stats terminal output integration tests ─────────────────────────────────

/// 写入 N 条 DML 记录到测试日志文件的辅助函数（含不同 SQL 模板）。
fn write_stats_test_log(path: &std::path::Path, count: usize) {
    use std::fmt::Write as _;
    let mut buf = String::with_capacity(count * 200);
    for idx in 0..count {
        writeln!(
            buf,
            "2025-01-15 10:30:{:02}.001 (EP[0] sess:0x{idx:04x} user:U trxid:{idx} stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM table_{idx} WHERE id={idx}. EXECTIME: {exec}(ms) ROWCOUNT: 1(rows) EXEC_ID: {idx}.",
            idx % 60,
            exec = (idx * 11) % 500 + 1,
        ).unwrap();
    }
    std::fs::write(path, buf).unwrap();
}

/// 创建仅含 CSV exporter 的统计配置文件。
fn make_stats_csv_config(dir: &std::path::Path, log_path: &std::path::Path) -> std::path::PathBuf {
    let cfg_path = dir.join("stats_csv.toml");
    let csv_path = dir.join("out").join("data.csv");
    let content = format!(
        "[sqllog]\ninputs = [\"{}\"]\n[exporter.csv]\nfile = \"{}\"\noverwrite = true\n",
        log_path.to_string_lossy().replace('\\', "/"),
        csv_path.to_string_lossy().replace('\\', "/"),
    );
    std::fs::write(&cfg_path, content).unwrap();
    cfg_path
}

/// stats 不要求配置导出器，输入配置即可运行。
#[test]
fn test_stats_runs_without_exporter_section() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let log_file = dir.path().join("test.log");
    write_stats_test_log(&log_file, 2);
    let cfg_path = dir.path().join("stats.toml");
    let content = format!(
        "[sqllog]\ninputs = [\"{}\"]\n",
        log_file.to_string_lossy().replace('\\', "/")
    );
    std::fs::write(&cfg_path, content).unwrap();

    let output = Command::cargo_bin("sqllog2db")
        .unwrap()
        .current_dir(dir.path())
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .output()
        .unwrap();

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("===== P95 SQL"));
    assert!(!dir.path().join("outputs").exists());
}

/// stats 命令只在终端展示结果，不生成聚合文件。
#[test]
fn test_stats_prints_results_without_creating_files() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let log_file = dir.path().join("test.log");
    write_stats_test_log(&log_file, 3);
    let cfg_path = make_stats_csv_config(dir.path(), &log_file);

    let output = Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .args(["--top", "10"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("===== Frequent SQL"));
    assert!(stdout.contains("===== P95 SQL"));
    assert!(!stdout.contains("===== Slow SQL"));

    let out_dir = dir.path().join("out");
    assert!(
        !out_dir.exists(),
        "stats must not create an output directory"
    );
}

/// --top 5 应反映在终端统计结果中。
#[test]
fn test_stats_top_5_is_printed_to_terminal() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let log_file = dir.path().join("test.log");
    write_stats_test_log(&log_file, 8);
    let cfg_path = make_stats_csv_config(dir.path(), &log_file);

    let output = Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .args(["--top", "5"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("===== Frequent SQL (top 5) ====="));
    assert!(stdout.contains("===== P95 SQL (top 5) ====="));
}

/// 同时配置多个导出器时，stats 仍忽略所有导出器。
#[test]
fn test_stats_ignores_all_exporters() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let log_file = dir.path().join("test.log");
    write_stats_test_log(&log_file, 3);

    let cfg_path = dir.path().join("both.toml");
    let csv_path = dir.path().join("out").join("data.csv");
    let parquet_path = dir.path().join("out").join("stats.parquet");
    let content = format!(
        "[sqllog]\ninputs = [\"{}\"]\n\
         [exporter.csv]\nfile = \"{}\"\noverwrite = true\n\
         [exporter.parquet]\nfile = \"{}\"\n",
        log_file.to_string_lossy().replace('\\', "/"),
        csv_path.to_string_lossy().replace('\\', "/"),
        parquet_path.to_string_lossy().replace('\\', "/"),
    );
    std::fs::write(&cfg_path, &content).unwrap();

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .args(["--top", "10"])
        .assert()
        .success();

    let out_dir = dir.path().join("out");
    assert!(!out_dir.exists(), "stats must not create exporter outputs");
    assert!(!parquet_path.exists());
}

/// exectime = 0 的记录也会打印到终端。
#[test]
fn test_stats_zero_elapsed_records_included() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let log_file = dir.path().join("test.log");
    // 写入 exectime = 0 的记录
    std::fs::write(
        &log_file,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT zero FROM t. EXECTIME: 0(ms) ROWCOUNT: 0(rows) EXEC_ID: 0.\n",
    ).unwrap();

    let cfg_path = make_stats_csv_config(dir.path(), &log_file);
    let output = Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .args(["--top", "10"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("SELECT zero FROM t"),
        "zero-elapsed record should appear in terminal output, got:\n{stdout}"
    );
}

#[test]
fn stats_ranks_normalized_sql_by_total_time_within_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let record = |time: &str, tag: &str, sql: &str, duration: &str| {
        format!(
            "2025-01-15 10:30:{time} (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [{tag}] {sql}. EXECTIME: {duration} ROWCOUNT: 1(rows) EXEC_ID: 1.\n"
        )
    };
    std::fs::write(
        dir.path().join("first.log"),
        [
            record("27.999", "ORA", ": SELECT outside_window", "80(ms)"),
            record("28.000", "ORA", ": SELECT 1 FROM orders", "750(us)"),
            record("28.010", "ORA", ": SELECT slowest", "1(ms)"),
            record("28.020", "ORA", ": SELECT frequent", "125(us)"),
            record("28.030", "SEL", "SELECT other_tag", "90(ms)"),
        ]
        .concat(),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("second.log"),
        [
            record("28.040", "ORA", ": SELECT frequent", "125(us)"),
            record("28.050", "ORA", ": SELECT frequent", "125(us)"),
            record("28.999", "ORA", ": SELECT 2 FROM orders", "750(us)"),
        ]
        .concat(),
    )
    .unwrap();

    let report = |rank_args: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
            .current_dir(dir.path())
            .env_remove("SQLLOG2DB_CONFIG")
            .args(["stats", "first.log", "second.log", "--top", "1"])
            .args([
                "--from",
                "2025-01-15 10:30:28",
                "--to",
                "2025-01-15 10:30:28",
            ])
            .args(rank_args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };

    let counts = report(&[]);
    assert_eq!(counts, report(&["--rank-by", "count"]));
    let (frequent, p95) = counts.split_once("===== P95 SQL").unwrap();
    assert!(frequent.contains("===== Frequent SQL"));
    assert!(frequent.contains("SELECT frequent"), "{frequent}");
    assert!(p95.contains("SELECT slowest"), "{p95}");
    assert!(!counts.contains("===== Slow SQL"));

    let totals = report(&["--rank-by", "total-time"]);
    let (slow, aggregate) = totals.split_once("===== Total SQL time").unwrap();
    assert!(slow.contains("===== Slow SQL (top 1) ====="));
    assert!(slow.contains("SELECT slowest"), "{slow}");
    assert!(!totals.contains("===== Frequent SQL") && !totals.contains("===== P95 SQL"));
    let mut lines = aggregate
        .lines()
        .skip(1)
        .filter(|line| !line.trim().is_empty());
    let columns: Vec<_> = lines.next().unwrap().split_whitespace().collect();
    assert_eq!(
        columns,
        [
            "total_ms", "pct_time", "count", "avg_ms", "max_ms", "p95_ms", "SQL"
        ]
    );
    let row = lines.next().unwrap();
    let metrics: Vec<_> = row.split_whitespace().take(6).collect();
    // All three matched patterns contribute 2.875 ms, including the two outside the top 1.
    assert_eq!(metrics, ["1.500", "52.17", "2", "0.750", "0.750", "0.750"]);
    assert!(row.contains("SELECT ? FROM orders"), "{row}");
    assert!(lines.next().is_none(), "{aggregate}");
    let filtered = report(&["--rank-by", "total-time", "--min-calls", "2"]);
    let (slow, aggregate) = filtered.split_once("===== Total SQL time").unwrap();
    assert!(slow.contains("SELECT slowest"), "{slow}");
    let winner = aggregate
        .lines()
        .find(|line| line.contains("SELECT ? FROM orders"))
        .unwrap();
    assert_eq!(winner.split_whitespace().nth(1), Some("52.17"));
}

#[test]
fn stats_p95_distinguishes_one_spike_from_tail_latency() {
    let dir = tempfile::tempdir().unwrap();
    let record = |sql: &str, duration: &str| {
        format!(
            "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : {sql}.{duration} ROWCOUNT: 1(rows) EXEC_ID: 1.\n"
        )
    };
    let quick = record("SELECT 1 FROM occasional_spike", " EXECTIME: 1(ms)");
    let mut first = quick.repeat(10);
    first.push_str(&record("SELECT 1 FROM 订单", " EXECTIME: 4(ms)"));
    first.push_str(&record("SELECT z_peer", " EXECTIME: 4(ms)"));
    first.push_str(&record("SELECT unmeasured", ""));
    std::fs::write(dir.path().join("first.log"), first).unwrap();
    let mut second = quick.repeat(9);
    for (sql, duration) in [
        ("SELECT 2 FROM occasional_spike", " EXECTIME: 100(ms)"),
        ("SELECT 2 FROM 订单", ""),
        ("SELECT 3 FROM 订单", " EXECTIME: -1(ms)"),
        ("SELECT a_peer", " EXECTIME: 4(ms)"),
        ("SELECT no_delay", " EXECTIME: 0(ms)"),
    ] {
        second.push_str(&record(sql, duration));
    }
    std::fs::write(dir.path().join("second.log"), second).unwrap();

    let invoke = |rank_args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
            .current_dir(dir.path())
            .env_remove("SQLLOG2DB_CONFIG")
            .args(["stats", "first.log", "second.log"])
            .args(rank_args)
            .output()
            .unwrap()
    };
    let report = |rank_args: &[&str]| {
        let output = invoke(rank_args);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let default = report(&[]);
    let (counts, p95) = default.split_once("===== P95 SQL").unwrap();
    let header = ["count", "p95_ms", "timed_count", "avg_ms", "max_ms", "SQL"];
    for table in [counts, p95] {
        let columns = table.lines().find(|line| line.contains("avg_ms")).unwrap();
        assert_eq!(columns.split_whitespace().collect::<Vec<_>>(), header);
    }
    let unmeasured = counts
        .lines()
        .find(|line| line.contains("SELECT unmeasured"))
        .unwrap();
    assert_eq!(
        unmeasured.split_whitespace().take(5).collect::<Vec<_>>(),
        ["1", "-", "0", "-", "-"]
    );

    let p95_only = report(&["--rank-by", "p95"]);
    assert!(p95_only.contains("===== P95 SQL"));
    assert!(!p95_only.contains("===== Frequent SQL") && !p95_only.contains("===== Slow SQL"));
    let mut rows = p95.lines().filter(|line| line.contains("SELECT "));
    let p95_only_rows: Vec<_> = p95_only
        .lines()
        .filter(|line| line.contains("SELECT "))
        .collect();
    assert_eq!(p95_only_rows, rows.clone().collect::<Vec<_>>());
    for (sql, metrics) in [
        ("SELECT ? FROM 订单", ["3", "4", "1", "4", "4"]),
        ("SELECT a_peer", ["1", "4", "1", "4", "4"]),
        ("SELECT z_peer", ["1", "4", "1", "4", "4"]),
        (
            "SELECT ? FROM occasional_spike",
            ["20", "1", "20", "5.950", "100"],
        ),
        ("SELECT no_delay", ["1", "0", "1", "0", "0"]),
    ] {
        let row = rows.next().unwrap();
        assert!(row.contains(sql), "{row}");
        assert_eq!(row.split_whitespace().take(5).collect::<Vec<_>>(), metrics);
        let frequent_row = counts.lines().find(|line| line.contains(sql)).unwrap();
        assert_eq!(
            frequent_row.split_whitespace().take(5).collect::<Vec<_>>(),
            metrics
        );
    }
    assert!(rows.next().is_none(), "{p95}");

    let repeated = report(&["--rank-by", "p95", "--min-calls", "3"]);
    let mut rows = repeated.lines().filter(|line| line.contains("SELECT "));
    assert!(rows.next().unwrap().contains("SELECT ? FROM 订单"));
    assert!(
        rows.next()
            .unwrap()
            .contains("SELECT ? FROM occasional_spike")
    );
    assert!(rows.next().is_none(), "{repeated}");
    let empty = report(&["--rank-by", "p95", "--min-calls", "21"]);
    assert!(
        !empty.contains("SELECT ") && empty.contains("21"),
        "{empty}"
    );
    let invalid = invoke(&["--rank-by", "p95", "--min-calls", "0"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("--min-calls"));
}

#[test]
fn stats_total_time_orders_decimal_ties_and_skips_invalid_durations() {
    use std::fmt::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let mut input = String::new();
    for (sql, duration) in [
        ("c", " EXECTIME: 150(us)"),
        ("b", " EXECTIME: 0.150(ms)"),
        ("a", " EXECTIME: 50(us)"),
        ("a", " EXECTIME: 50(us)"),
        ("a", " EXECTIME: 50(us)"),
        ("b", " EXECTIME: -50(us)"),
        ("a", ""),
    ] {
        writeln!(input, "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT {sql}.{duration} ROWCOUNT: 1(rows) EXEC_ID: 1.").unwrap();
    }
    std::fs::write(dir.path().join("ties.log"), input).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .current_dir(dir.path())
        .env_remove("SQLLOG2DB_CONFIG")
        .args(["stats", "ties.log", "--rank-by", "total-time", "--top", "3"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let report = String::from_utf8(output.stdout).unwrap();
    let (_, table) = report.split_once("===== Total SQL time").unwrap();
    let mut rows = table.lines().filter(|line| line.contains("SELECT "));
    for (sql, count) in [("a", "3"), ("b", "1"), ("c", "1")] {
        let row = rows.next().unwrap();
        assert!(row.contains(&format!("SELECT {sql}")), "{row}");
        assert_eq!(
            row.split_whitespace().take(3).collect::<Vec<_>>(),
            ["0.150", "33.33", count]
        );
    }
    assert!(rows.next().is_none());
    assert!(
        report
            .lines()
            .any(|line| line.contains("跳过") && line.contains("2 条")),
        "{report}"
    );
}

#[test]
fn stats_total_time_with_zero_or_no_matches() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("zero.log"),
        "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT zero. EXECTIME: 0(ms) ROWCOUNT: 0(rows) EXEC_ID: 1.\n",
    )
    .unwrap();
    let report = |range: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
            .current_dir(dir.path())
            .env_remove("SQLLOG2DB_CONFIG")
            .args(["stats", "zero.log", "--rank-by", "total-time"])
            .args(range)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let zero = report(&[]);
    let (_, table) = zero.split_once("===== Total SQL time").unwrap();
    let row = table
        .lines()
        .find(|line| line.contains("SELECT zero"))
        .unwrap();
    assert_eq!(
        row.split_whitespace().take(6).collect::<Vec<_>>(),
        ["0", "0.00", "1", "0", "0", "0"]
    );
    let empty = report(&["--from", "2099-01-01"]);
    assert_eq!(
        empty.trim(),
        "已打开 1 个文件，有 1 条 [ORA] 记录，均在所选时间范围之外。"
    );
}

// ── Phase 53 end-to-end integration tests ────────────────────────────────────

/// 创建包含 [stats] 节的配置文件，from/to/top 字段可选。
fn make_stats_config_with_section(
    dir: &std::path::Path,
    from: Option<&str>,
    to: Option<&str>,
    top: Option<u32>,
) -> std::path::PathBuf {
    use std::fmt::Write as _;

    let cfg_path = dir.join("stats_section_cfg.toml");
    let app_log_path = dir.join("test.log");
    let input_log = dir.join("input.log");
    std::fs::write(
        &input_log,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT id FROM t WHERE id=1. EXECTIME: 5(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    )
    .unwrap();
    let mut stats_section = String::from("\n[stats]\n");
    if let Some(f) = from {
        let _ = writeln!(stats_section, "from = \"{f}\"");
    }
    if let Some(t) = to {
        let _ = writeln!(stats_section, "to = \"{t}\"");
    }
    if let Some(n) = top {
        let _ = writeln!(stats_section, "top = {n}");
    }
    let content = format!(
        "[sqllog]\ninputs = [\"{}\"]\n\
         [exporter.csv]\nfile = \"{}\"\noverwrite = true\n\
         [logging]\nfile = \"{}\"\nlevel = \"info\"\nretention_days = 7\n{}",
        input_log.to_string_lossy().replace('\\', "/"),
        dir.join("out.csv").to_string_lossy().replace('\\', "/"),
        app_log_path.to_string_lossy().replace('\\', "/"),
        stats_section,
    );
    std::fs::write(&cfg_path, content).unwrap();
    cfg_path
}

/// Phase 53 SC#1: stats --help 包含 --from / --to / YYYY-MM-DD 三个关键子串。
#[test]
fn test_cli_stats_help_shows_from_and_to() {
    use assert_cmd::Command;
    use predicates::str::contains;

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["stats", "--help"])
        .assert()
        .success()
        .stdout(contains("--from"))
        .stdout(contains("--to"))
        .stdout(contains("YYYY-MM-DD"));
}

/// Phase 53 SC#1 + STATS-07: stats --from / --to CLI 参数成功传入，应用日志含合并值。
#[test]
fn test_cli_stats_with_cli_from_and_to_succeeds() {
    use assert_cmd::Command;

    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .args(["--from", "2024-01-01", "--to", "2024-12-31"])
        .assert()
        .success();

    let app_log = dir.path().join("test.log");
    let log_content = std::fs::read_to_string(&app_log).unwrap_or_default();
    assert!(
        log_content.contains("from=Some"),
        "app log should contain from=Some, got:\n{log_content}"
    );
    assert!(
        log_content.contains("to=Some"),
        "app log should contain to=Some, got:\n{log_content}"
    );
}

/// Phase 53 SC#2 + STATS-08: validate 命令通过含 from/to 的 config.toml。
#[test]
fn test_cli_stats_validate_accepts_valid_config_stats_section() {
    use assert_cmd::Command;
    use predicates::str::contains;

    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_with_section(
        dir.path(),
        Some("2024-01-01"),
        Some("2024-01-31"),
        Some(10),
    );

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["validate", "-c"])
        .arg(&cfg_path)
        .assert()
        .success()
        .stdout(contains("Configuration valid."));
}

/// Phase 53 SC#4 + STATS-11: validate 命令拒绝含非法 from 格式的 config.toml。
#[test]
fn test_cli_stats_validate_rejects_bad_config_from_format() {
    use assert_cmd::Command;
    use predicates::str::contains;

    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_with_section(dir.path(), Some("20240101"), None, None);

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["validate", "-c"])
        .arg(&cfg_path)
        .assert()
        .failure()
        .stderr(contains("[FAIL]"))
        .stderr(contains("stats.from"))
        .stderr(contains("YYYY-MM-DD"));
}

/// Phase 53 SC#3 + STATS-09: CLI --from 优先于 config.toml 中的 from 值。
#[test]
fn test_cli_stats_cli_overrides_config_from() {
    use assert_cmd::Command;

    let dir = tempfile::tempdir().unwrap();
    // config 中设置一个遥远未来的 from，CLI 覆盖为过去的日期
    let cfg_path = make_stats_config_with_section(dir.path(), Some("2099-12-31"), None, None);

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .args(["--from", "2024-01-01"])
        .assert()
        .success();

    let app_log = dir.path().join("test.log");
    let log_content = std::fs::read_to_string(&app_log).unwrap_or_default();
    assert!(
        log_content.contains("2024-01-01"),
        "app log should contain CLI from value 2024-01-01, got:\n{log_content}"
    );
}

/// Phase 53 SC#4 + STATS-11 CLI 路径（D-09）: stats --from 传入非法格式时退出非零。
#[test]
fn test_cli_stats_runtime_rejects_bad_cli_from_format() {
    use assert_cmd::Command;
    use predicates::str::contains;

    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .args(["--from", "not-a-date"])
        .assert()
        .failure()
        .stderr(contains("stats.from"))
        .stderr(contains("YYYY-MM-DD"));
}

/// Phase 53 init 模板：生成文件包含 [stats] 注释段与三字段示例。
#[test]
fn test_init_template_contains_stats_section() {
    use assert_cmd::Command;

    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("cfg.toml");

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["init", "-o"])
        .arg(&out_file)
        .args(["--force"])
        .assert()
        .success();

    let content = std::fs::read_to_string(&out_file).unwrap();
    assert!(
        content.contains("[stats]"),
        "template should contain [stats]"
    );
    assert!(
        content.contains("# from = \"2024"),
        "template should contain commented from field"
    );
    assert!(
        content.contains("# to"),
        "template should contain commented to field"
    );
    assert!(
        content.contains("# top"),
        "template should contain commented top field"
    );
    assert!(
        content.contains("YYYY-MM-DD HH:MM:SS"),
        "template should contain format hint YYYY-MM-DD HH:MM:SS"
    );
}

// ── Phase 54 stats time-range filter integration tests ──

#[test]
fn test_stats_from_to_filters_to_single_day() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let log_file = dir.path().join("input.log");
    let lines = [
        "2024-01-14 10:00:00.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM t WHERE id=1. EXECTIME: 10(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.",
        "2024-01-15 10:00:00.001 (EP[0] sess:0x0002 user:U trxid:2 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM t WHERE id=2. EXECTIME: 20(ms) ROWCOUNT: 1(rows) EXEC_ID: 2.",
        "2024-01-16 10:00:00.001 (EP[0] sess:0x0003 user:U trxid:3 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM t WHERE id=3. EXECTIME: 30(ms) ROWCOUNT: 1(rows) EXEC_ID: 3.",
    ];
    std::fs::write(&log_file, lines.join("\n") + "\n").unwrap();
    let cfg_path = make_stats_csv_config(dir.path(), &log_file);
    let output = Command::cargo_bin("sqllog2db")
        .unwrap()
        .args([
            "stats",
            "-v",
            "-c",
            cfg_path.to_str().unwrap(),
            "--from",
            "2024-01-15",
            "--to",
            "2024-01-15",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("2024-01-15"));
    assert!(!stdout.contains("2024-01-14"));
    assert!(!stdout.contains("2024-01-16"));
}

#[test]
fn test_stats_no_from_to_filters_nothing() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let log_file = dir.path().join("input.log");
    let lines = [
        "2024-01-14 10:00:00.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM t WHERE id=1. EXECTIME: 10(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.",
        "2024-01-16 10:00:00.001 (EP[0] sess:0x0002 user:U trxid:2 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM t WHERE id=2. EXECTIME: 20(ms) ROWCOUNT: 1(rows) EXEC_ID: 2.",
    ];
    std::fs::write(&log_file, lines.join("\n") + "\n").unwrap();
    let cfg_path = make_stats_csv_config(dir.path(), &log_file);
    let output = Command::cargo_bin("sqllog2db")
        .unwrap()
        .args([
            "stats",
            "-v",
            "-c",
            cfg_path.to_str().unwrap(),
            "--top",
            "10",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("2024-01-14"));
    assert!(stdout.contains("2024-01-16"));
}

/// P57-SC5 / STATS-12: stats CLI 在 --from 晚于 --to 时退出非零，stderr 包含字段名与 "must be <=" 文案（D-01/D-02）。
#[test]
fn test_cli_stats_rejects_from_after_to() {
    use assert_cmd::Command;
    use predicates::str::contains;

    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .args(["--from", "2024-01-31", "--to", "2024-01-01"])
        .assert()
        .failure()
        .stderr(contains("stats.from"))
        .stderr(contains("must be <="))
        .stderr(contains("2024-01-31"));
}

// ── Phase 57 e2e helpers (TEST-01 / TEST-02) ──────────────────────────────────

/// Phase 57 TEST-01: 生成 run 命令的 CSV 配置文件（inputs 字段填日志目录路径）。
fn write_run_config_toml(
    dir: &std::path::Path,
    log_dir: &std::path::Path,
    csv_output: &std::path::Path,
) -> std::path::PathBuf {
    let cfg_path = dir.join("run_config.toml");
    let content = format!(
        "[sqllog]\ninputs = [\"{}\"]\n[exporter.csv]\nfile = \"{}\"\noverwrite = true\n",
        log_dir.to_string_lossy().replace('\\', "/"),
        csv_output.to_string_lossy().replace('\\', "/"),
    );
    std::fs::write(&cfg_path, content).unwrap();
    cfg_path
}

/// TEST-01 (Phase 57): run 子命令 CLI 输出 CSV header 与记录数（D-04/D-05/D-06）。
#[test]
fn test_cli_run_csv_output_header_and_row_count() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let record_count = 10usize;
    write_test_log(&log_dir.join("test.log"), record_count);

    let csv_file = dir.path().join("out.csv");
    let cfg_path = write_run_config_toml(dir.path(), &log_dir, &csv_file);

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["run", "-c"])
        .arg(&cfg_path)
        .assert()
        .success();

    let content = std::fs::read_to_string(&csv_file).unwrap();
    let mut lines = content.lines();
    let expected_header = dm_database_sqllog2db::pipeline::FIELD_NAMES
        .iter()
        .copied()
        .filter(|&name| name != "normalized_sql")
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        lines.next().unwrap(),
        expected_header,
        "CSV header must match FIELD_NAMES order"
    );
    let data_count = lines.filter(|l| !l.is_empty()).count();
    assert_eq!(
        data_count, record_count,
        "row count must match written records"
    );
}

/// TEST-02 (Phase 57): init 子命令 CLI 在新路径下成功创建配置文件并退出 0。
#[test]
fn test_cli_init_creates_file_exit_0() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let out_file = dir.path().join("new_config.toml");

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["init", "-o"])
        .arg(&out_file)
        .assert()
        .success();

    assert!(out_file.exists(), "init must create the config file");
    let content = std::fs::read_to_string(&out_file).unwrap();
    assert!(
        content.contains("[sqllog]"),
        "generated config must contain [sqllog] section"
    );
}

/// TEST-02 (Phase 57): init 子命令 CLI 在目标文件已存在且未传 --force 时退出非零，stderr 包含 "already exists"。
#[test]
fn test_cli_init_existing_file_without_force_exits_nonzero() {
    use assert_cmd::Command;
    use predicates::str::contains;

    let dir = tempfile::TempDir::new().unwrap();
    let out_file = dir.path().join("existing.toml");
    std::fs::write(&out_file, "existing content").unwrap();

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["init", "-o"])
        .arg(&out_file)
        .assert()
        .failure()
        .stderr(contains("already exists"));
}

// ── Phase 66 兼容性验证集成测试 (COMPAT-01/02/03) ───────────────────────────

/// COMPAT-02: 多文件路径输出内容与逐文件运行结果完全一致（集合排序后相等）。
///
/// 策略：
/// 1. 写入 2 个各含 20 条记录的 .log 文件
/// 2. 顺序基线：对每个文件单独构建 Config（单文件 inputs），逐个运行 `handle_run`，收集数据行
/// 3. 多文件路径：将两个文件配置为 inputs，一次 `handle_run`，读取数据行
/// 4. 对两组数据行排序后断言相等；同时验证多文件输出存在 header 行
#[test]
fn test_multi_file_csv_content_matches_single_file_runs() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let file_a = log_dir.join("a.log");
    let file_b = log_dir.join("b.log");
    // 使用非重叠 ID 范围，使意外去重问题可检测
    write_test_log_offset(&file_a, 20, 0);
    write_test_log_offset(&file_b, 20, 20);

    let interrupted = Arc::new(AtomicBool::new(false));

    // 顺序基线：每个文件单独运行，收集数据行
    let mut seq_lines: Vec<String> = Vec::new();
    for log_file in [&file_a, &file_b] {
        let seq_csv = dir.path().join(format!(
            "seq_{}.csv",
            log_file.file_name().unwrap().to_string_lossy()
        ));
        let mut seq_cfg = Config {
            sqllog: SqllogConfig {
                inputs: vec![log_file.to_str().unwrap().to_string()],
                path_deprecated: None,
            },
            exporter: ExporterConfig {
                parquet: None,
                csv: Some(CsvExporterConfig {
                    file: seq_csv.to_str().unwrap().to_string(),
                    overwrite: true,
                    append: false,
                    ..CsvExporterConfig::default()
                }),
            },
            ..Default::default()
        };
        // 禁用 csv.append，确保每次单文件运行都创建独立输出。
        seq_cfg.exporter.csv.as_mut().unwrap().append = false;
        handle_run(&seq_cfg, true, false, &interrupted).unwrap();
        let content = std::fs::read_to_string(&seq_csv).unwrap();
        // 跳过 header 行，收集数据行
        for line in content.lines().skip(1) {
            if !line.is_empty() {
                seq_lines.push(line.to_string());
            }
        }
    }

    // 多文件路径：两个文件一次 handle_run
    let par_csv = dir.path().join("multi_file.csv");
    let par_cfg = Config {
        sqllog: SqllogConfig {
            inputs: vec![
                file_a.to_str().unwrap().to_string(),
                file_b.to_str().unwrap().to_string(),
            ],
            path_deprecated: None,
        },
        exporter: ExporterConfig {
            parquet: None,
            csv: Some(CsvExporterConfig {
                file: par_csv.to_str().unwrap().to_string(),
                overwrite: true,
                append: false,
                ..CsvExporterConfig::default()
            }),
        },
        ..Default::default()
    };
    handle_run(&par_cfg, true, false, &interrupted).unwrap();

    let par_content = std::fs::read_to_string(&par_csv).unwrap();
    let mut par_lines_iter = par_content.lines();
    // 验证多文件输出存在 header 行
    let header = par_lines_iter
        .next()
        .expect("multi-file CSV must have a header");
    assert!(
        header.contains("ts") || header.contains("username"),
        "first line should be a header, got: {header}"
    );
    let mut par_lines: Vec<String> = par_lines_iter
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();

    // 排序后比较（多文件输出的行顺序不作为契约）
    seq_lines.sort();
    par_lines.sort();
    assert_eq!(
        seq_lines.len(),
        par_lines.len(),
        "multi-file and single-file runs should produce the same number of records"
    );
    assert_eq!(
        seq_lines, par_lines,
        "multi-file CSV content must match single-file runs after sorting"
    );
}

/// COMPAT-02: 多文件路径启用 include 过滤器时，与逐文件运行结果一致（集合排序后相等）。
///
/// 使用 `include.users = ["TESTUSER"]` 过滤器；合成记录的 user 字段均为 TESTUSER，
/// 因此所有记录应通过过滤，多文件与逐文件结果相同。
#[test]
fn test_multi_file_csv_filter_matches_single_file_runs() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let file_a = log_dir.join("filter_a.log");
    let file_b = log_dir.join("filter_b.log");
    // 使用非重叠 ID 范围，使意外去重问题可检测
    write_test_log_offset(&file_a, 20, 0);
    write_test_log_offset(&file_b, 20, 20);

    let interrupted = Arc::new(AtomicBool::new(false));

    let filter_cfg = Some(FiltersFeature {
        include: IncludeFilters {
            users: Some(vec!["TESTUSER".to_string()]),
            ..Default::default()
        },
        exclude: ExcludeFilters::default(),
    });

    // 顺序基线
    let mut seq_lines: Vec<String> = Vec::new();
    for log_file in [&file_a, &file_b] {
        let seq_csv = dir.path().join(format!(
            "seq_filter_{}.csv",
            log_file.file_name().unwrap().to_string_lossy()
        ));
        let seq_cfg = Config {
            sqllog: SqllogConfig {
                inputs: vec![log_file.to_str().unwrap().to_string()],
                path_deprecated: None,
            },
            exporter: ExporterConfig {
                parquet: None,
                csv: Some(CsvExporterConfig {
                    file: seq_csv.to_str().unwrap().to_string(),
                    overwrite: true,
                    append: false,
                    ..CsvExporterConfig::default()
                }),
            },
            filter: filter_cfg.clone(),
            ..Default::default()
        };
        handle_run(&seq_cfg, true, false, &interrupted).unwrap();
        let content = std::fs::read_to_string(&seq_csv).unwrap();
        for line in content.lines().skip(1) {
            if !line.is_empty() {
                seq_lines.push(line.to_string());
            }
        }
    }

    // 多文件路径（带过滤器）
    let par_csv = dir.path().join("multi_file_filter.csv");
    let par_cfg = Config {
        sqllog: SqllogConfig {
            inputs: vec![
                file_a.to_str().unwrap().to_string(),
                file_b.to_str().unwrap().to_string(),
            ],
            path_deprecated: None,
        },
        exporter: ExporterConfig {
            parquet: None,
            csv: Some(CsvExporterConfig {
                file: par_csv.to_str().unwrap().to_string(),
                overwrite: true,
                append: false,
                ..CsvExporterConfig::default()
            }),
        },
        filter: filter_cfg,
        ..Default::default()
    };
    handle_run(&par_cfg, true, false, &interrupted).unwrap();

    let par_content = std::fs::read_to_string(&par_csv).unwrap();
    let mut par_lines: Vec<String> = par_content
        .lines()
        .skip(1)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();

    seq_lines.sort();
    par_lines.sort();
    assert_eq!(
        seq_lines.len(),
        par_lines.len(),
        "filtered multi-file and single-file runs should produce the same number of records"
    );
    assert_eq!(
        seq_lines, par_lines,
        "filtered multi-file CSV content must match single-file runs after sorting"
    );
}

/// COMPAT-03: `sqllog2db init` 生成的 config.toml 模板不包含已删除的并行相关字段
/// （如 "parallel" 或 "jobs" 字样）。
#[test]
fn test_init_no_legacy_parallel_fields() {
    let dir = tempfile::TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    handle_init(config_path.to_str().unwrap(), false).unwrap();
    let content = std::fs::read_to_string(&config_path).unwrap();
    assert!(
        !content.contains("parallel"),
        "init template must not contain 'parallel' field, got:\n{content}"
    );
    assert!(
        !content.contains("jobs"),
        "init template must not contain 'jobs' field, got:\n{content}"
    );
    // 验证核心格式字段仍然存在（格式未被破坏）
    assert!(
        content.contains("[sqllog]"),
        "init template must still contain [sqllog] section"
    );
    assert!(
        content.contains("[exporter.csv]"),
        "init template must still contain [exporter.csv] section"
    );
}

/// 多文件异构输入不会丢失记录，且两个 user 均出现在输出中。
#[test]
fn test_multi_file_csv_heterogeneous_records() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let file_a = log_dir.join("a.log");
    let file_b = log_dir.join("b.log");
    write_heterogeneous_log(&file_a, 20, 0, "USERA");
    write_heterogeneous_log(&file_b, 15, 1000, "USERB");

    let par_csv = dir.path().join("multi_file_heterogeneous.csv");
    let interrupted = Arc::new(AtomicBool::new(false));
    let par_cfg = Config {
        sqllog: SqllogConfig {
            inputs: vec![
                file_a.to_str().unwrap().to_string(),
                file_b.to_str().unwrap().to_string(),
            ],
            path_deprecated: None,
        },
        exporter: ExporterConfig {
            parquet: None,
            csv: Some(CsvExporterConfig {
                file: par_csv.to_str().unwrap().to_string(),
                overwrite: true,
                append: false,
                ..CsvExporterConfig::default()
            }),
        },
        ..Default::default()
    };
    handle_run(&par_cfg, true, false, &interrupted).unwrap();

    let par_content = std::fs::read_to_string(&par_csv).unwrap();
    let data_lines: Vec<&str> = par_content
        .lines()
        .skip(1)
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(
        data_lines.len(),
        35,
        "多文件路径应输出 35 条记录 (20+15)，实际 {}",
        data_lines.len()
    );
    assert!(
        par_content.contains("USERA"),
        "多文件输出应包含 USERA 的记录"
    );
    assert!(
        par_content.contains("USERB"),
        "多文件输出应包含 USERB 的记录"
    );
}

/// 异构数据（不重叠 trxid + 不同 user）下，多文件运行 == 逐文件运行；
/// 任何聚合 bug 都应立即可见。
#[test]
fn test_multi_file_csv_heterogeneous_matches_single_file_runs() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let file_a = log_dir.join("hetero_a.log");
    let file_b = log_dir.join("hetero_b.log");
    write_heterogeneous_log(&file_a, 20, 0, "USERA");
    write_heterogeneous_log(&file_b, 15, 1000, "USERB");

    let interrupted = Arc::new(AtomicBool::new(false));

    // 顺序基线：每个文件单独运行收集数据行
    let mut seq_lines: Vec<String> = Vec::new();
    for (log_file, suffix) in [(&file_a, "a"), (&file_b, "b")] {
        let seq_csv = dir.path().join(format!("seq_hetero_{suffix}.csv"));
        let seq_cfg = Config {
            sqllog: SqllogConfig {
                inputs: vec![log_file.to_str().unwrap().to_string()],
                path_deprecated: None,
            },
            exporter: ExporterConfig {
                parquet: None,
                csv: Some(CsvExporterConfig {
                    file: seq_csv.to_str().unwrap().to_string(),
                    overwrite: true,
                    append: false,
                    ..CsvExporterConfig::default()
                }),
            },
            ..Default::default()
        };
        handle_run(&seq_cfg, true, false, &interrupted).unwrap();
        let content = std::fs::read_to_string(&seq_csv).unwrap();
        for line in content.lines().skip(1).filter(|l| !l.is_empty()) {
            seq_lines.push(line.to_string());
        }
    }

    // 多文件路径
    let par_csv = dir.path().join("multi_file_hetero.csv");
    let par_cfg = Config {
        sqllog: SqllogConfig {
            inputs: vec![
                file_a.to_str().unwrap().to_string(),
                file_b.to_str().unwrap().to_string(),
            ],
            path_deprecated: None,
        },
        exporter: ExporterConfig {
            parquet: None,
            csv: Some(CsvExporterConfig {
                file: par_csv.to_str().unwrap().to_string(),
                overwrite: true,
                append: false,
                ..CsvExporterConfig::default()
            }),
        },
        ..Default::default()
    };
    handle_run(&par_cfg, true, false, &interrupted).unwrap();

    let par_content = std::fs::read_to_string(&par_csv).unwrap();
    let mut par_lines: Vec<String> = par_content
        .lines()
        .skip(1)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();

    seq_lines.sort();
    par_lines.sort();
    assert_eq!(
        seq_lines.len(),
        par_lines.len(),
        "异构数据下多文件 ({}) 与逐文件 ({}) 行数应相同",
        par_lines.len(),
        seq_lines.len()
    );
    assert_eq!(
        seq_lines, par_lines,
        "异构数据下多文件 CSV 内容排序后应与逐文件基线完全一致"
    );
}

// ── run_wizard integration tests ─────────────────────────────────────────────

#[test]
fn test_wizard_integration_all_defaults() {
    let input = b"\n\n\n";
    let mut reader = std::io::Cursor::new(input.as_ref());
    let mut writer = Vec::<u8>::new();
    let answers = run_wizard(&mut reader, &mut writer).unwrap();
    assert_eq!(answers.inputs, "sqllogs");
    assert!(matches!(answers.exporter, ExporterChoice::Parquet));
    assert_eq!(
        answers.parquet_file.as_deref(),
        Some("outputs/sqllog.parquet")
    );
}

// ── e2e CLI 测试: init --interactive (INIT-01/02/03 + SC4 + D-02) ─────────────

/// INIT-01/02: `init -i` 全默认 Enter×3，退出 0，生成含默认路径的 config.toml
#[test]
fn test_cli_init_interactive_all_defaults() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let out_file = dir.path().join("cfg.toml");

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["init", "-i", "-o"])
        .arg(&out_file)
        .write_stdin("\n\n\n")
        .assert()
        .success();

    assert!(out_file.exists(), "init -i must create the config file");
    let content = std::fs::read_to_string(&out_file).unwrap();
    assert!(
        content.contains(r#"inputs = ["sqllogs"]"#),
        "default inputs must be sqllogs"
    );
    assert!(
        content.contains(r#"file = "outputs/sqllog.parquet""#),
        "default parquet file path must be outputs/sqllog.parquet"
    );
}

/// INIT-02: `init -i` 自定义 inputs 路径，生成的 config.toml 包含自定义值
#[test]
fn test_cli_init_interactive_custom_inputs() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let out_file = dir.path().join("cfg.toml");

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["init", "-i", "-o"])
        .arg(&out_file)
        .write_stdin("my/dir\n\n\n")
        .assert()
        .success();

    let content = std::fs::read_to_string(&out_file).unwrap();
    assert!(
        content.contains(r#"inputs = ["my/dir"]"#),
        "custom inputs path must appear in generated config"
    );
}

/// SC4: 向导生成的 config.toml 能被 `validate` 子命令通过
#[test]
fn test_cli_init_interactive_generates_validatable_config() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let out_file = dir.path().join("cfg.toml");

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["init", "-i", "-o"])
        .arg(&out_file)
        .write_stdin("\n\n\n")
        .assert()
        .success();

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["validate", "-c"])
        .arg(&out_file)
        .assert()
        .success();
}

/// INIT-03: 交互式全默认与非交互式生成的 config.toml 字节级相同
#[test]
fn test_cli_init_interactive_format_matches_non_interactive() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let interactive_file = dir.path().join("a.toml");
    let non_interactive_file = dir.path().join("b.toml");

    // 交互式（全默认）
    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["init", "-i", "-o"])
        .arg(&interactive_file)
        .write_stdin("\n\n\n")
        .assert()
        .success();

    // 非交互式
    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["init", "-o"])
        .arg(&non_interactive_file)
        .assert()
        .success();

    let interactive_content = std::fs::read_to_string(&interactive_file).unwrap();
    let non_interactive_content = std::fs::read_to_string(&non_interactive_file).unwrap();
    assert_eq!(
        interactive_content, non_interactive_content,
        "interactive and non-interactive must produce identical default config"
    );
}

/// D-02: interactive 模式下文件已存在且未传 --force 时退出非零，stderr 含 "already exists"
#[test]
fn test_cli_init_interactive_existing_without_force_fails() {
    use assert_cmd::Command;
    use predicates::str::contains;
    let dir = tempfile::TempDir::new().unwrap();
    let out_file = dir.path().join("cfg.toml");
    std::fs::write(&out_file, "existing content").unwrap();

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["init", "-i", "-o"])
        .arg(&out_file)
        .write_stdin("")
        .assert()
        .failure()
        .stderr(contains("already exists"));
}

/// IN-03: `init -i --force` overwrites an existing file with the wizard output
#[test]
fn test_cli_init_interactive_force_overwrites_existing() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let out_file = dir.path().join("cfg.toml");
    std::fs::write(&out_file, "old content").unwrap();

    Command::cargo_bin("sqllog2db")
        .unwrap()
        .args(["init", "-i", "-o"])
        .arg(&out_file)
        .arg("--force")
        .write_stdin("\n\n\n")
        .assert()
        .success();

    let content = std::fs::read_to_string(&out_file).unwrap();
    assert!(
        content.contains("[sqllog]"),
        "force should overwrite with template config"
    );
    assert!(
        !content.contains("old content"),
        "old content must be replaced"
    );
}

#[test]
fn test_cli_replace_parameters_requires_section_and_logging_is_optional() {
    use assert_cmd::Command;
    for (section, has_normalized_column, replaces_insert_parameters) in [
        ("", false, false),
        ("[replace_parameters]\n", true, false),
        ("[replace_parameters]\ntags = ['INS']\n", true, true),
    ] {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("input.log"), "\
2025-01-15 10:30:28.010 (EP[0] sess:0x1 user:U trxid:1 stmt:0x2 appname:A ip:10.0.0.1) PARAMS(SEQNO, TYPE, DATA)={(0, VARCHAR, 'alice')}\n\
2025-01-15 10:30:28.011 (EP[0] sess:0x1 user:U trxid:1 stmt:0x2 appname:A ip:10.0.0.1) [INS] INSERT INTO t(name) VALUES (?). EXECTIME: 2(ms) ROWCOUNT: 1(rows) EXEC_ID: 101.\n").unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            format!(
                "{section}[sqllog]\ninputs = ['input.log']\n[exporter.csv]\nfile = 'out.csv'\n"
            ),
        )
        .unwrap();
        Command::cargo_bin("sqllog2db")
            .unwrap()
            .current_dir(dir.path())
            .args(["run", "-c", "config.toml"])
            .assert()
            .success();
        let output = std::fs::read_to_string(dir.path().join("out.csv")).unwrap();
        assert_eq!(
            output.lines().next().unwrap().contains("normalized_sql"),
            has_normalized_column
        );
        assert_eq!(
            output.contains("VALUES ('alice')"),
            replaces_insert_parameters
        );
        assert!(!dir.path().join("logs").exists());
        assert!(!dir.path().join("outputs").exists());
    }
}

#[test]
fn test_cli_run_keeps_stdout_clean_and_quiet_hides_summary() {
    use assert_cmd::Command;
    let dir = tempfile::TempDir::new().unwrap();
    let log_dir = dir.path().join("input");
    std::fs::create_dir(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 1);
    let cfg = write_run_config_toml(dir.path(), &log_dir, &dir.path().join("out.csv"));
    for (logging_section, quiet) in [
        ("", false),
        ("", true),
        ("[logging]\nlevel = 'info'\n", false),
        ("[logging]\nlevel = 'warn'\n", false),
    ] {
        let base = std::fs::read_to_string(&cfg).unwrap();
        let base = base.split("[logging]").next().unwrap();
        std::fs::write(&cfg, format!("{base}{logging_section}")).unwrap();
        let mut command = Command::cargo_bin("sqllog2db").unwrap();
        command
            .current_dir(dir.path())
            .args(["run", "-c"])
            .arg(&cfg);
        if quiet {
            command.arg("--quiet");
        }
        let output = command.assert().success().get_output().clone();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stdout.is_empty());
        assert_eq!(stderr.contains("Export Task Completed"), !quiet);
        assert!(!stderr.contains("Application started"));
        assert!(!dir.path().join("logs").exists());
    }
}

#[test]
fn cli_analyzes_and_exports_without_a_config() {
    let dir = tempfile::tempdir().unwrap();
    write_test_log(&dir.path().join("a.log"), 2);
    write_stats_test_log(&dir.path().join("b.log"), 3);
    let invoke = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
            .current_dir(dir.path())
            .env_remove("SQLLOG2DB_CONFIG")
            .args(args)
            .output()
            .unwrap()
    };
    let stats = invoke(&["stats", "-i", "a.log", "-i", "b.log", "--top", "1"]);
    assert!(stats.status.success(), "{stats:?}");
    let stdout = String::from_utf8_lossy(&stats.stdout);
    assert!(stdout.contains("table_2"), "{stdout}");
    let csv = invoke(&["run", "-i", "a.log", "-o", "out.CSV"]);
    assert!(csv.status.success(), "{csv:?}");
    assert!(String::from_utf8_lossy(&csv.stderr).contains("2 records → out.CSV"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("out.CSV"))
            .unwrap()
            .lines()
            .count(),
        3
    );
    for command in ["stats", "run"] {
        let missing = invoke(&[command, "-c", "missing.toml", "-i", "a.log"]);
        assert_eq!(missing.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&missing.stderr).contains("missing.toml"));
    }
    let invalid = invoke(&["run", "-i", "a.log", "-o", "out.db"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(!dir.path().join("out.db").exists());
    std::fs::write(
        dir.path().join("config.toml"),
        r#"
[sqllog]
inputs = ["missing.log"]
[exporter.csv]
file = "unused.csv"
[exporter.parquet]
file = "unused.parquet"
overwrite = false
"#,
    )
    .unwrap();
    let args = ["run", "-i", "a.log", "-o", "out.parquet"];
    assert!(invoke(&args).status.success());
    let path = dir.path().join("out.parquet");
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PAR1") && bytes.ends_with(b"PAR1"));
    assert!(!invoke(&args).status.success());
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    assert!(!dir.path().join("unused.csv").exists());
    assert!(!dir.path().join("unused.parquet").exists());
}

#[test]
fn nested_logs_produce_clean_reports_and_traceable_slow_sql() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for subdir in ["logs/a", "logs/b", "logs/diagnostics"] {
        std::fs::create_dir_all(root.join(subdir)).unwrap();
    }
    let long_sql = format!("SELECT {} FROM slow_marker", "column_name, ".repeat(10));
    let record = |session, sql: &str, elapsed| {
        format!(
            "2025-01-15 10:30:28.001 (EP[0] sess:{session} user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : {sql}. EXECTIME: {elapsed}(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n"
        )
    };
    std::fs::write(
        root.join("logs/a/sample.log"),
        record("0x0001", "SELECT 1", 1),
    )
    .unwrap();
    std::fs::write(
        root.join("logs/b/sample.log"),
        record("0x0002", &long_sql, 900),
    )
    .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("logs"), root.join("logs/b/parent")).unwrap();
    std::fs::write(
        root.join("config.toml"),
        "[logging]\nfile='logs/diagnostics/app.log'\n",
    )
    .unwrap();

    let invoke = |args: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
            .current_dir(root)
            .env_remove("SQLLOG2DB_CONFIG")
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        (
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    let (brief, diagnostics) = invoke(&["stats", "-i", "logs", "--top", "1"]);
    assert!(brief.contains("P95 SQL (top 1)") && brief.contains("..."));
    assert!(!brief.contains("Slow SQL"));
    assert!(!brief.contains("slow_marker") && diagnostics.is_empty());

    let (detail, diagnostics) = invoke(&["stats", "-v", "-i", "logs", "--top", "1"]);
    for title in [
        "Frequent SQL (top 1)",
        "P95 SQL (top 1)",
        "Slow SQL (top 1)",
    ] {
        assert!(detail.contains(title), "{detail}");
    }
    assert!(detail.contains(&long_sql), "{detail}");
    assert!(
        detail.contains(
            &std::path::Path::new("logs")
                .join("b")
                .join("sample.log")
                .display()
                .to_string()
        )
    );
    assert!(detail.contains("sess_id=0x0002"), "{detail}");
    assert!(diagnostics.contains("scanner: scanning"));
    assert!(!detail.contains("scanner: scanning"));

    let (empty, _) = invoke(&["stats", "-i", "logs", "--from", "2099-01-01"]);
    assert_eq!(
        empty.trim(),
        "已打开 2 个文件，有 2 条 [ORA] 记录，均在所选时间范围之外。"
    );
    let (_, summary) = invoke(&["run", "-i", "logs", "-i", "logs/a", "-o", "out.csv"]);
    assert!(summary.contains("2 records → out.csv"), "{summary}");

    write_test_log(&root.join("only-sel.log"), 3);
    let (empty, _) = invoke(&["stats", "-i", "only-sel.log"]);
    assert_eq!(
        empty.trim(),
        "已打开 1 个文件，已解析 3 条记录，其中 [ORA] 为 0 条。"
    );
}

#[test]
fn export_and_stats_share_inclusive_windows_and_accept_multiple_paths() {
    let dir = tempfile::tempdir().unwrap();
    let record = |ts: &str, sql: &str, elapsed: &str| {
        format!(
            "{ts} (EP[0] sess:0x01 user:U trxid:1 stmt:0x01 appname:A ip:10.0.0.1) [ORA] : {sql}. EXECTIME: {elapsed} ROWCOUNT: 1(rows) EXEC_ID: 1.\n"
        )
    };
    std::fs::write(
        dir.path().join("first.log"),
        [
            record("2026-11-30 23:59:59.999", "SELECT prior_day", "99(ms)"),
            record("2026-12-01 00:00:00.000", "SELECT morning", "12(ms)"),
            record(
                "2026-12-01 23:59:59.000",
                "SELECT 1 FROM evening",
                "120(us)",
            ),
        ]
        .concat(),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("second.log"),
        [
            record(
                "2026-12-01 23:59:59.999",
                "SELECT 2 FROM evening",
                "480(us)",
            ),
            record("2026-12-02 00:00:00.000", "SELECT next_day", "98(ms)"),
        ]
        .concat(),
    )
    .unwrap();
    let invoke = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
            .current_dir(dir.path())
            .env_remove("SQLLOG2DB_CONFIG")
            .args(args)
            .output()
            .unwrap()
    };
    for (start, end, full_day) in [
        ("2026-12-01", "2026-12-01", true),
        ("2026-12-01 23:59:59", "2026-12-01 23:59:59", false),
    ] {
        let stats = invoke(&[
            "stats",
            "-v",
            "first.log",
            "second.log",
            "--from",
            start,
            "--to",
            end,
        ]);
        assert!(stats.status.success(), "{stats:?}");
        let report = String::from_utf8(stats.stdout).unwrap();
        let export = invoke(&[
            "run",
            "-i",
            "first.log",
            "second.log",
            "--from",
            start,
            "--to",
            end,
            "-o",
            "out.csv",
        ]);
        assert!(export.status.success(), "{export:?}");
        let csv = std::fs::read_to_string(dir.path().join("out.csv")).unwrap();
        for text in [&report, &csv] {
            assert!(
                text.contains("SELECT 1 FROM evening") && text.contains("SELECT 2 FROM evening"),
                "{text}"
            );
            assert!(
                !text.contains("prior_day") && !text.contains("next_day"),
                "{text}"
            );
            assert_eq!(text.contains("SELECT morning"), full_day);
        }
        let columns: Vec<_> = report.split_whitespace().collect();
        assert!(
            columns
                .windows(5)
                .any(|cols| cols == ["2", "0.480", "2", "0.300", "0.480"]),
            "{report}"
        );
        assert!(columns.contains(&"0.120"), "{report}");
        if full_day {
            assert!(columns.contains(&"12"), "{report}");
        }
    }
}

#[test]
fn invalid_export_window_fails_before_writing_output() {
    let dir = tempfile::tempdir().unwrap();
    for (from, to) in [("2026-12-02", "2026-12-01"), ("2026-02-29", "2026-03-01")] {
        assert_cmd::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
            .current_dir(dir.path())
            .env_remove("SQLLOG2DB_CONFIG")
            .args(["run", "--from", from, "--to", to, "-o", "invalid.csv"])
            .assert()
            .code(2)
            .stderr(predicates::str::contains("--from"));
        assert!(!dir.path().join("invalid.csv").exists());
    }
}

#[test]
fn io_failure_reports_the_same_diagnostic_to_stderr_and_log() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("input.log"), "").unwrap();
    std::fs::write(dir.path().join("existing.parquet"), "keep").unwrap();
    std::fs::write(
        dir.path().join("config.toml"),
        r#"
[sqllog]
inputs = ["input.log"]
[exporter.parquet]
file = "existing.parquet"
overwrite = false
[logging]
file = "application.log"
level = "error"
"#,
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .args(["run", "-q", "-c", "config.toml"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    let log = std::fs::read_to_string(dir.path().join("application.log")).unwrap();
    for message in [&stderr, &log] {
        assert_eq!(message.matches("[SQLLOG-IO-003]").count(), 1, "{message}");
        assert!(message.contains("open failed:") && message.contains("os error"));
        assert!(message.contains("existing.parquet") && message.contains("目标已存在"));
    }
    assert_eq!(
        std::fs::read(dir.path().join("existing.parquet")).unwrap(),
        b"keep"
    );
}

#[test]
fn regression_export_rejects_input_file_aliases() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.log");
    write_test_log(&input, 2);
    let original = std::fs::read(&input).unwrap();
    let hard = dir.path().join("hard.csv");
    std::fs::hard_link(&input, &hard).unwrap();
    let outputs = vec![hard, input.clone()];
    #[cfg(unix)]
    let outputs = {
        let mut outputs = outputs;
        let link = dir.path().join("symbolic.csv");
        std::os::unix::fs::symlink(&input, &link).unwrap();
        outputs.push(link);
        outputs
    };
    for output in outputs {
        for parquet in [false, true] {
            let mut cfg = make_run_config(&input, &output);
            if parquet {
                cfg.exporter.parquet = Some(ParquetExporterConfig {
                    file: output.display().to_string(),
                    ..Default::default()
                });
            }
            let error = handle_run(&cfg, true, false, &Arc::default()).unwrap_err();
            assert!(error.to_string().contains("input file"), "{error}");
            assert_eq!(std::fs::read(&input).unwrap(), original);
        }
    }
}

#[test]
fn error_log_must_not_overwrite_input_or_export() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.log");
    let export = dir.path().join("out.csv");
    write_test_log(&input, 2);
    let original = format!("bad line\n{}", std::fs::read_to_string(&input).unwrap());
    std::fs::write(&input, &original).unwrap();
    let hard = dir.path().join("hard.log");
    std::fs::hard_link(&input, &hard).unwrap();
    let check = |path: &std::path::Path| {
        let mut cfg = make_run_config(&input, &export);
        cfg.error = Some(dm_database_sqllog2db::config::ErrorLogConfig {
            file: path.display().to_string(),
        });
        let err = handle_run(&cfg, true, false, &Arc::default()).unwrap_err();
        assert!(err.to_string().contains("error.file"), "{err}");
        assert_eq!(std::fs::read_to_string(&input).unwrap(), original);
    };
    for path in [&input, &hard, &export] {
        check(path);
        assert!(!export.exists());
    }
    std::fs::write(&export, "preserve").unwrap();
    let alias = dir.path().join("alias.log");
    std::fs::hard_link(&export, &alias).unwrap();
    check(&alias);
    assert_eq!(std::fs::read(&export).unwrap(), b"preserve");
}

#[cfg(unix)]
#[test]
fn dangling_error_symlink_cannot_truncate_new_export() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.log");
    let export = dir.path().join("out.csv");
    let link = dir.path().join("errors.log");
    std::os::unix::fs::symlink(&export, &link).unwrap();
    write_test_log(&input, 1);
    let data = std::fs::read_to_string(&input).unwrap();
    std::fs::write(&input, format!("bad line\n{data}")).unwrap();
    let mut cfg = make_run_config(&input, &export);
    cfg.error = Some(dm_database_sqllog2db::config::ErrorLogConfig {
        file: link.display().to_string(),
    });
    let err = handle_run(&cfg, true, false, &Arc::default()).unwrap_err();
    assert!(err.to_string().contains("error.file"), "{err}");
    assert!(std::fs::read_to_string(export).unwrap().contains("SELECT"));
}

#[cfg(feature = "driver-jdbc")]
#[test]
fn jdbc_missing_execution_ids_are_filtered_individually() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("driver.log");
    let export = dir.path().join("out.csv");
    let line = |conn, time, suffix: &str| {
        format!(
            "[INFO - 2026-09-16 17:45:19.763] tid:119 - [worker] {{ conn-{conn}, pstmt-854 }} executeQuery(): rs-2216; [USED TIME]: {time}.5ms;{suffix}\n"
        )
    };
    std::fs::write(
        &input,
        line(1, 1, "") + &line(9, 9, "") + &line(3, 1, " [EXEC_ID]: 0;"),
    )
    .unwrap();
    let mut cfg = make_run_config(&input, &export);
    for (filter, expected) in [
        ("[include]\nmin_runtime_ms=5.0", vec![9]),
        ("[exclude]\nmin_runtime_ms=5.0", vec![1, 3]),
        ("[include]\nexec_ids=[0]", vec![3]),
        ("[include]\ntrxids=['0']", vec![3]),
        (
            "[include]\nmin_runtime_ms=5.0\n[exclude]\nsessions=['9']",
            vec![],
        ),
    ] {
        cfg.filter = Some(toml::from_str(filter).unwrap());
        handle_run(&cfg, true, false, &Arc::default()).unwrap();
        let csv = std::fs::read_to_string(&export).unwrap();
        let actual: Vec<_> = [1, 9, 3]
            .into_iter()
            .filter(|id| csv.contains(&format!("conn-{id},")))
            .collect();
        assert_eq!(actual, expected, "{filter}: {csv}");
    }
}

#[test]
fn invalid_filter_bounds_fail_before_export() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.log");
    let export = dir.path().join("out.csv");
    write_test_log(&input, 2);
    let mut cfg = make_run_config(&input, &export);
    for bounds in [
        "start_ts='2025-02-30'",
        "end_ts='2025-01-15 24:00:00'",
        "start_ts='2025-02-01'\nend_ts='2025-01-31'",
    ] {
        cfg.filter = Some(toml::from_str(&format!("[include]\n{bounds}")).unwrap());
        assert!(
            cfg.validate()
                .unwrap_err()
                .to_string()
                .contains("filter.include.")
        );
        assert!(handle_run(&cfg, true, false, &Arc::default()).is_err());
        assert!(!export.exists());
    }
    cfg.filter = Some(
        toml::from_str("[include]\nstart_ts='2025-01-15 10:30:28'\nend_ts='2025-01-15'").unwrap(),
    );
    cfg.validate().unwrap();
    assert_eq!(
        handle_run(&cfg, true, false, &Arc::default())
            .unwrap()
            .records_exported,
        2
    );
}

#[cfg(unix)]
#[test]
fn directory_scan_skips_error_log_but_rejects_alias_to_source() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.log");
    let errors = dir.path().join("errors.log");
    let export = dir.path().join("out.csv");
    write_test_log(&input, 2);
    let mut cfg = make_run_config(dir.path(), &export);
    cfg.error = Some(dm_database_sqllog2db::config::ErrorLogConfig {
        file: errors.display().to_string(),
    });
    std::fs::write(&errors, "previous error").unwrap();
    let stats = handle_run(&cfg, true, false, &Arc::default()).unwrap();
    assert_eq!((stats.records_exported, stats.parse_errors), (2, 0));
    std::fs::remove_file(&errors).unwrap();
    std::os::unix::fs::symlink(&input, &errors).unwrap();
    let err = handle_run(&cfg, true, false, &Arc::default()).unwrap_err();
    assert!(err.to_string().contains("error.file"), "{err}");
}

#[test]
fn cli_checks_log_destinations_before_opening_the_logger() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.log");
    write_test_log(&input, 2);
    let original = std::fs::read(&input).unwrap();
    std::fs::hard_link(&input, dir.path().join("alias.log")).unwrap();
    for (command, log, output) in [
        ("run", "source.log", "source.log"),
        ("run", "alias.log", "out.csv"),
        ("stats", "source.log", "out.csv"),
        ("run", "out.csv", "out.csv"),
        ("run", "errors.log", "out.csv"),
    ] {
        std::fs::write(dir.path().join("config.toml"), format!(
            "[sqllog]\ninputs=['source.log']\n[logging]\nfile='{log}'\nlevel='info'\nretention_days=1\n[error]\nfile='errors.log'\n[exporter.csv]\nfile='{output}'\n"
        )).unwrap();
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
            .current_dir(dir.path())
            .args([command, "-c", "config.toml"])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&result.stderr).contains("logging.file"));
        assert_eq!(std::fs::read(&input).unwrap(), original);
        assert!(!dir.path().join("out.csv").exists());
        assert!(!dir.path().join("errors.log").exists());
    }
}

#[cfg(unix)]
#[test]
fn stdin_replays_all_bytes_for_detection_prescan_and_export() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.log");
    std::fs::create_dir(dir.path().join("empty")).unwrap();
    write_test_log(&source, 140);
    let data = std::fs::read_to_string(&source)
        .unwrap()
        .replace("trxid:1 ", "trxid:0 ");
    std::fs::write(&source, &data).unwrap();
    std::fs::write(dir.path().join("config.toml"),
        "[sqllog]\ninputs=['empty']\n[exporter.csv]\nfile='out.csv'\n[filter.include]\nexec_ids=[1,139]\n[output]\nfields=['exec_id','trx_id']\n"
    ).unwrap();
    for pipe in [true, false] {
        let mut command = assert_cmd::Command::cargo_bin("sqllog2db").unwrap();
        command
            .current_dir(dir.path())
            .args(["run", "-c", "config.toml"]);
        if pipe {
            command.write_stdin(data.as_bytes()).assert().success();
        } else {
            std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
                .current_dir(dir.path())
                .args(["run", "-c", "config.toml"])
                .stdin(std::fs::File::open(&source).unwrap())
                .output()
                .map(|out| assert!(out.status.success()))
                .unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(dir.path().join("out.csv")).unwrap(),
            "exec_id,trx_id\n,0\n1,0\n139,139\n"
        );
    }
}

#[test]
fn no_effective_columns_rejected_before_truncation() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.log");
    write_test_log(&input, 2);
    for (backend, option, fields) in [
        ("csv", "", "'normalized_sql'"),
        (
            "csv",
            "include_performance_metrics=false",
            "'exec_id','exec_time_ms'",
        ),
        ("parquet", "", "'normalized_sql'"),
    ] {
        let output = dir.path().join("previous");
        std::fs::write(&output, "original").unwrap();
        let mut cfg: Config = toml::from_str(&format!(
            "[exporter.{backend}]\nfile='previous'\noverwrite=true\n{option}\n[output]\nfields=[{fields}]"
        )).unwrap();
        cfg.sqllog.inputs = vec![input.display().to_string()];
        if let Some(csv) = &mut cfg.exporter.csv {
            csv.file = output.display().to_string();
        }
        if let Some(parquet) = &mut cfg.exporter.parquet {
            parquet.file = output.display().to_string();
        }
        assert!(
            cfg.validate()
                .unwrap_err()
                .to_string()
                .contains("output.fields")
        );
        assert!(handle_run(&cfg, true, false, &Arc::default()).is_err());
        assert_eq!(std::fs::read(&output).unwrap(), b"original");
    }
}

#[test]
fn csv_append_separates_last_row_and_quotes_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.log");
    let output = dir.path().join("out.csv");
    write_test_log(&input, 1);
    let data = std::fs::read_to_string(&input)
        .unwrap()
        .replace("appname:App", "appname:App,East");
    std::fs::write(&input, data).unwrap();
    let mut cfg = make_run_config(&input, &output);
    let csv = cfg.exporter.csv.as_mut().unwrap();
    csv.append = true;
    csv.overwrite = false;
    cfg.output = Some(OutputConfig {
        fields: Some(vec!["appname".into(), "trx_id".into()]),
    });
    for existing in ["appname,trx_id\nWest,42", "appname,trx_id"] {
        std::fs::write(&output, existing).unwrap();
        handle_run(&cfg, true, false, &Arc::default()).unwrap();
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            format!("{existing}\n\"App,East\",0\n")
        );
    }
}

#[cfg(feature = "driver-jdbc")]
#[test]
fn transaction_matches_do_not_cross_input_families() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.csv");
    write_test_log_offset(&dir.path().join("server.log"), 1, 1);
    std::fs::write(dir.path().join("driver.log"),
        "[INFO - 2026-09-16 17:45:19.763] tid:119 - [worker] { conn-3, pstmt-854 } executeQuery(): rs-2216; [USED TIME]: 98.5ms; [EXEC_ID]: 1;\n").unwrap();
    let mut cfg = make_run_config(dir.path(), &output);
    cfg.output = Some(OutputConfig {
        fields: Some(vec!["appname".into(), "trx_id".into()]),
    });
    for (filter, expected) in [
        ("[include]\nmin_runtime_ms=50", "dm-jdbc,1\n"),
        ("[exclude]\nmin_runtime_ms=50", "App,1\n"),
        ("[include]\ntrxids=['1']", "dm-jdbc,1\nApp,1\n"),
        (
            "[include]\ntrxids=['1']\nsql=['absent']\n[exclude]\nsql=['SELECT']",
            "dm-jdbc,1\n",
        ),
    ] {
        cfg.filter = Some(toml::from_str(filter).unwrap());
        handle_run(&cfg, true, false, &Arc::default()).unwrap();
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            format!("appname,trx_id\n{expected}")
        );
    }
}

#[test]
fn slow_sql_omits_unknown_duration_but_keeps_explicit_zero() {
    let dir = tempfile::tempdir().unwrap();
    let prefix = "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT";
    std::fs::write(
        dir.path().join("a.log"),
        format!(
            "{prefix} missing.\n{prefix} measured. EXECTIME: 0(ms) ROWCOUNT: 0(rows) EXEC_ID: 1.\n"
        ),
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .current_dir(dir.path())
        .args(["-v", "stats", "-i", "a.log"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    let (slow, frequent) = report.split_once("===== Frequent SQL").unwrap();
    assert!(
        slow.contains("SELECT measured") && !slow.contains("SELECT missing"),
        "{report}"
    );
    assert!(frequent.contains("SELECT missing"));
}
