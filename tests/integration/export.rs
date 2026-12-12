use super::support::{make_run_config, run_export, write_test_log};
use dm_database_sqllog2db::config::{Config, ExporterConfig, ParquetExporterConfig, SqllogConfig};
use dm_database_sqllog2db::engine::run as handle_run;
use dm_database_sqllog2db::pipeline::OutputConfig;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

#[cfg(feature = "driver-jdbc")]
fn write_driver_log(path: &std::path::Path) {
    std::fs::write(
        path,
        "[INFO - 2026-09-16 17:45:19.763] tid:119 - [worker] { conn-3, pstmt-854 } executeQuery(): rs-2216; [USED TIME]: 8.5ms; [EXEC_ID]: 19010657;\n",
    )
    .unwrap();
}

#[test]
#[cfg(target_os = "windows")]
fn test_handle_run_empty_dir_returns_no_files_found() {
    // Windows: stdin pipe fallback disabled, NoFilesFound is the only path
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log_dir], &csv_file);
    let interrupted = Arc::new(AtomicBool::new(false));
    let result = handle_run(&cfg, true, false, &interrupted);
    assert!(result.is_err());
    let err = result.unwrap_err().to_string();
    assert!(err.contains("No log files found matching inputs"));
}

#[test]
#[cfg(unix)]
fn test_handle_run_empty_dir_unix_behavior() {
    // An explicit empty, seekable stdin makes the fallback independent of the test runner's tty.
    let dir = tempfile::tempdir().unwrap();
    let stdin = tempfile::tempfile().unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .current_dir(dir.path())
        .env_remove("SQLLOG2DB_CONFIG")
        .args(["run", ".", "--verbose", "-o", "out.csv"])
        .stdin(stdin)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("Processing: /dev/stdin"), "{stderr}");
    let csv = std::fs::read_to_string(dir.path().join("out.csv")).unwrap();
    assert!(csv.starts_with("ts,ep,"));
    assert_eq!(csv.lines().count(), 1);
}

#[test]
fn default_csv_preserves_source_duration_and_unit() {
    use std::fmt::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("input.log");
    let csv = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log], &csv);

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
        run_export(&cfg);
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
    let mut cfg = make_run_config(&[&log], &csv);
    cfg.filter = Some(toml::from_str("[include]\nmin_runtime_ms = 0.25").unwrap());
    cfg.output = Some(OutputConfig {
        fields: Some(vec![
            "exec_time_us".into(),
            "exec_time_ms".into(),
            "trx_id".into(),
        ]),
    });
    cfg.validate().unwrap();
    run_export(&cfg);
    assert_eq!(
        std::fs::read_to_string(&csv).unwrap(),
        "exec_time_us,exec_time_ms,trx_id\n250,,2\n,2,3\n"
    );

    cfg.exporter
        .csv
        .as_mut()
        .unwrap()
        .include_performance_metrics = false;
    run_export(&cfg);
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
    run_export(&cfg);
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
fn test_handle_run_real_csv_export() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 10);

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log_dir], &csv_file);

    run_export(&cfg);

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
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_driver_log(&log_dir.join("driver.log"));

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log_dir], &csv_file);
    run_export(&cfg);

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
    let dir = tempfile::tempdir().unwrap();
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

    run_export(&cfg);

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
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 10);

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log_dir], &csv_file);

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

#[test]
fn test_handle_run_non_quiet_prints_summary() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("data.log"), 10);
    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log_dir], &csv_file);
    let interrupted = Arc::new(AtomicBool::new(false));
    // quiet=false exercises the summary print path
    handle_run(&cfg, false, false, &interrupted).unwrap();
}

#[test]
fn test_csv_throughput_baseline() {
    const RECORD_COUNT: usize = 20_000;

    // Debug builds run ~100k rec/s on dev machines, ~10k on slow CI (Windows).
    // Keep a low threshold to catch complete disasters only.
    #[cfg(debug_assertions)]
    const MIN_RECORDS_PER_SEC: f64 = 5_000.0;
    #[cfg(not(debug_assertions))]
    const MIN_RECORDS_PER_SEC: f64 = 500_000.0;

    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("perf.log"), RECORD_COUNT);

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log_dir], &csv_file);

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
fn test_e2e_field_projection() {
    // Arrange: 3 条记录，字段投影为 ts/username/sql
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 3);

    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&[&log_dir], &csv_file);
    cfg.output = Some(OutputConfig {
        fields: Some(vec![
            "ts".to_string(),
            "username".to_string(),
            "sql".to_string(),
        ]),
    });

    // Act
    run_export(&cfg);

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
            let mut cfg = make_run_config(&[&input], &output);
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
