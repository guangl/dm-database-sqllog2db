use super::support::{make_run_config, write_test_log, write_user_log};
use dm_database_sqllog2db::config::Config;
use dm_database_sqllog2db::engine::run as handle_run;
use dm_database_sqllog2db::pipeline::OutputConfig;
use std::sync::Arc;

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
        let mut cfg = make_run_config(&[&input], &export);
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
    let mut cfg = make_run_config(&[&input], &export);
    cfg.error = Some(dm_database_sqllog2db::config::ErrorLogConfig {
        file: link.display().to_string(),
    });
    let err = handle_run(&cfg, true, false, &Arc::default()).unwrap_err();
    assert!(err.to_string().contains("error.file"), "{err}");
    assert!(!export.exists(), "reject the dangling alias before writing");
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
    let mut cfg = make_run_config(&[&input], &export);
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
    let mut cfg = make_run_config(&[&input], &export);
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
    let mut cfg = make_run_config(&[dir.path()], &export);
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
    let mut cfg = make_run_config(&[&input], &output);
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
    write_user_log(&dir.path().join("server.log"), 1, 1, "TESTUSER");
    std::fs::write(dir.path().join("driver.log"),
        "[INFO - 2026-09-16 17:45:19.763] tid:119 - [worker] { conn-3, pstmt-854 } executeQuery(): rs-2216; [USED TIME]: 98.5ms; [EXEC_ID]: 1;\n").unwrap();
    let mut cfg = make_run_config(&[dir.path()], &output);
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
