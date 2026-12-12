use super::support::{cli, write_csv_config, write_stats_test_log};

/// 创建仅含 CSV exporter 的统计配置文件。
fn make_stats_csv_config(dir: &std::path::Path, log_path: &std::path::Path) -> std::path::PathBuf {
    write_csv_config(
        dir.join("stats_csv.toml"),
        log_path,
        &dir.join("out").join("data.csv"),
    )
}

/// stats 不要求配置导出器，输入配置即可运行。
#[test]
fn test_stats_runs_without_exporter_section() {
    let dir = tempfile::tempdir().unwrap();
    let log_file = dir.path().join("test.log");
    write_stats_test_log(&log_file, 2);
    let cfg_path = dir.path().join("stats.toml");
    let content = format!(
        "[sqllog]\ninputs = [\"{}\"]\n",
        log_file.to_string_lossy().replace('\\', "/")
    );
    std::fs::write(&cfg_path, content).unwrap();

    let output = cli()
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
    let dir = tempfile::tempdir().unwrap();
    let log_file = dir.path().join("test.log");
    write_stats_test_log(&log_file, 3);
    let cfg_path = make_stats_csv_config(dir.path(), &log_file);

    let output = cli()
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
    let dir = tempfile::tempdir().unwrap();
    let log_file = dir.path().join("test.log");
    write_stats_test_log(&log_file, 8);
    let cfg_path = make_stats_csv_config(dir.path(), &log_file);

    let output = cli()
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
    let dir = tempfile::tempdir().unwrap();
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

    cli()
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
    let dir = tempfile::tempdir().unwrap();
    let log_file = dir.path().join("test.log");
    // 写入 exectime = 0 的记录
    std::fs::write(
        &log_file,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT zero FROM t. EXECTIME: 0(ms) ROWCOUNT: 0(rows) EXEC_ID: 0.\n",
    ).unwrap();

    let cfg_path = make_stats_csv_config(dir.path(), &log_file);
    let output = cli()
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
fn test_stats_from_to_filters_to_single_day() {
    let dir = tempfile::tempdir().unwrap();
    let log_file = dir.path().join("input.log");
    let lines = [
        "2024-01-14 10:00:00.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM t WHERE id=1. EXECTIME: 10(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.",
        "2024-01-15 10:00:00.001 (EP[0] sess:0x0002 user:U trxid:2 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM t WHERE id=2. EXECTIME: 20(ms) ROWCOUNT: 1(rows) EXEC_ID: 2.",
        "2024-01-16 10:00:00.001 (EP[0] sess:0x0003 user:U trxid:3 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM t WHERE id=3. EXECTIME: 30(ms) ROWCOUNT: 1(rows) EXEC_ID: 3.",
    ];
    std::fs::write(&log_file, lines.join("\n") + "\n").unwrap();
    let cfg_path = make_stats_csv_config(dir.path(), &log_file);
    let output = cli()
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
    let dir = tempfile::tempdir().unwrap();
    let log_file = dir.path().join("input.log");
    let lines = [
        "2024-01-14 10:00:00.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM t WHERE id=1. EXECTIME: 10(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.",
        "2024-01-16 10:00:00.001 (EP[0] sess:0x0002 user:U trxid:2 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM t WHERE id=2. EXECTIME: 20(ms) ROWCOUNT: 1(rows) EXEC_ID: 2.",
    ];
    std::fs::write(&log_file, lines.join("\n") + "\n").unwrap();
    let cfg_path = make_stats_csv_config(dir.path(), &log_file);
    let output = cli()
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
