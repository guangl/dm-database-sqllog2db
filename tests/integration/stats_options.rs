use super::support::cli;
use predicates::str::contains;
use std::path::{Path, PathBuf};

fn write_stats_config(dir: &Path, tag: &str, section: &str) -> PathBuf {
    let cfg_path = dir.join("stats_cfg.toml");
    let app_log_path = dir.join("test.log");
    let input_log = dir.join("input.log");
    let record = format!(
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) \
         {tag} SELECT id FROM t WHERE id=1. EXECTIME: 5(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n"
    );
    std::fs::write(&input_log, record).unwrap();
    let content = format!(
        "[sqllog]\ninputs = [\"{}\"]\n\
         [exporter.csv]\nfile = \"{}\"\noverwrite = true\n\
         [logging]\nfile = \"{}\"\nlevel = \"info\"\nretention_days = 7\n{section}",
        input_log.to_string_lossy().replace('\\', "/"),
        dir.join("out.csv").to_string_lossy().replace('\\', "/"),
        app_log_path.to_string_lossy().replace('\\', "/"),
    );
    std::fs::write(&cfg_path, content).unwrap();
    cfg_path
}

fn make_stats_config_file(dir: &Path) -> PathBuf {
    write_stats_config(dir, "[SEL]", "")
}

/// S1: stats --help shows subcommand description and key arguments.
#[test]
fn test_cli_stats_help_shows_subcommand() {
    cli()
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
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());

    cli()
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .assert()
        .success();
}

/// S3: stats without --top uses default value of 20 (verified via log file).
#[test]
fn test_cli_stats_top_default_is_20() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());
    let log_path = dir.path().join("test.log");

    cli()
        .args(["stats", "-c"])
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
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());
    let log_path = dir.path().join("test.log");

    cli()
        .args(["stats", "-c"])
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
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());

    cli()
        .args(["stats", "-c"])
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
    let output = cli()
        .args(["stats", "-c"])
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

/// Phase 53 SC#1: stats --help 包含 --from / --to / YYYY-MM-DD 三个关键子串。
#[test]
fn test_cli_stats_help_shows_from_and_to() {
    cli()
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
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());

    cli()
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
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = write_stats_config(
        dir.path(),
        "[ORA] :",
        "[stats]\nfrom = \"2024-01-01\"\nto = \"2024-01-31\"\ntop = 10\n",
    );

    cli()
        .args(["validate", "-c"])
        .arg(&cfg_path)
        .assert()
        .success()
        .stdout(contains("Configuration valid."));
}

/// Phase 53 SC#4 + STATS-11: validate 命令拒绝含非法 from 格式的 config.toml。
#[test]
fn test_cli_stats_validate_rejects_bad_config_from_format() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = write_stats_config(dir.path(), "[ORA] :", "[stats]\nfrom = \"20240101\"\n");

    cli()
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
    let dir = tempfile::tempdir().unwrap();
    // config 中设置一个遥远未来的 from，CLI 覆盖为过去的日期
    let cfg_path = write_stats_config(dir.path(), "[ORA] :", "[stats]\nfrom = \"2099-12-31\"\n");

    cli()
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
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());

    cli()
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .args(["--from", "not-a-date"])
        .assert()
        .failure()
        .stderr(contains("stats.from"))
        .stderr(contains("YYYY-MM-DD"));
}

/// P57-SC5 / STATS-12: stats CLI 在 --from 晚于 --to 时退出非零，stderr 包含字段名与 "must be <=" 文案（D-01/D-02）。
#[test]
fn test_cli_stats_rejects_from_after_to() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = make_stats_config_file(dir.path());

    cli()
        .args(["stats", "-c"])
        .arg(&cfg_path)
        .args(["--from", "2024-01-31", "--to", "2024-01-01"])
        .assert()
        .failure()
        .stderr(contains("stats.from"))
        .stderr(contains("must be <="))
        .stderr(contains("2024-01-31"));
}
