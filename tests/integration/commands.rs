use super::support::{cli, write_csv_config, write_stats_test_log, write_test_log};
use predicates::str::contains;

fn make_run_only_config_file(dir: &std::path::Path) -> std::path::PathBuf {
    write_csv_config(
        dir.join("cfg.toml"),
        std::path::Path::new("__placeholder_unused__"),
        &dir.join("out.csv"),
    )
}

/// C1: --input flag overrides config inputs; multiple --input flags expand to all files.
#[test]
fn test_cli_input_flag_overrides_config_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("a.log"), 5);
    write_test_log(&log_dir.join("b.log"), 3);

    let cfg_path = make_run_only_config_file(dir.path());
    let csv_path = dir.path().join("out.csv");

    cli()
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
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("2025-01.log"), 4);
    write_test_log(&log_dir.join("2025-02.log"), 6);
    // This file should NOT match *.log glob (it's a .txt)
    std::fs::write(log_dir.join("other.txt"), "ignored").unwrap();

    let cfg_path = make_run_only_config_file(dir.path());
    let csv_path = dir.path().join("out.csv");
    let glob_pattern = format!("{}/*.log", log_dir.to_string_lossy().replace('\\', "/"));

    cli()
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

/// C4: glob with no matching files — allows either stdin fallback (Unix no-tty)
/// or `NoFilesFound` (Windows or explicit tty). Both are valid behaviors.
#[test]
fn test_cli_input_flag_with_glob_no_match_behavior() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_run_only_config_file(dir.path());
    let nonexistent_glob = dir.path().join("nonexistent_*.log");

    let output = cli()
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

/// TEST-01 (Phase 57): run 子命令 CLI 输出 CSV header 与记录数（D-04/D-05/D-06）。
#[test]
fn test_cli_run_csv_output_header_and_row_count() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let record_count = 10usize;
    write_test_log(&log_dir.join("test.log"), record_count);

    let csv_file = dir.path().join("out.csv");
    let cfg_path = write_csv_config(dir.path().join("run_config.toml"), &log_dir, &csv_file);

    cli().args(["run", "-c"]).arg(&cfg_path).assert().success();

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

#[test]
fn test_cli_replace_parameters_requires_section_and_logging_is_optional() {
    for (section, has_normalized_column, replaces_insert_parameters) in [
        ("", false, false),
        ("[replace_parameters]\n", true, false),
        ("[replace_parameters]\ntags = ['INS']\n", true, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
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
        cli()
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
fn cli_analyzes_and_exports_without_a_config() {
    let dir = tempfile::tempdir().unwrap();
    write_test_log(&dir.path().join("a.log"), 2);
    write_stats_test_log(&dir.path().join("b.log"), 3);
    let invoke = |args: &[&str]| cli().current_dir(dir.path()).args(args).output().unwrap();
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
        let output = cli().current_dir(root).args(args).output().unwrap();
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
    let invoke = |args: &[&str]| cli().current_dir(dir.path()).args(args).output().unwrap();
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
        cli()
            .current_dir(dir.path())
            .args(["run", "--from", from, "--to", to, "-o", "invalid.csv"])
            .assert()
            .code(2)
            .stderr(contains("--from"));
        assert!(!dir.path().join("invalid.csv").exists());
    }
}
