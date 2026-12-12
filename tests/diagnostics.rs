//! Exercise CLI diagnostics in isolated processes with logging enabled.
use std::path::Path;
use std::process::{Command, Output};

fn invoke(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sqllog2db"))
        .current_dir(dir)
        .env_remove("SQLLOG2DB_CONFIG")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn preflight_and_init_failures_leave_existing_entries_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(root.join("file"), "keep").unwrap();
    std::fs::create_dir(root.join("dir.csv")).unwrap();
    for args in [
        &["init", "-o", "file/sub/config.toml"][..],
        &["init", "-o", "dir.csv", "--force"],
        &["stats", "dir.csv"],
        &["run", "-i", "file", "-o", "file/sub/out.csv"],
        &["run", "-i", "file", "-o", "dir.csv"],
        &["run", "-i", "[bad", "-o", "out.csv"],
    ] {
        let result = invoke(root, args);
        assert_eq!(result.status.code(), Some(2), "{args:?}: {result:?}");
        assert_ne!(result.stderr, [] as [u8; 0]);
    }
    assert_eq!(std::fs::read(root.join("file")).unwrap(), b"keep");
    assert!(
        invoke(root, &["init", "-o", "new/config.toml"])
            .status
            .success()
    );
    assert!(root.join("new/config.toml").is_file());
}

#[test]
fn stats_distinguishes_unreadable_samples_approximation_and_min_calls() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.log");
    std::fs::write(&path, "invalid\n").unwrap();
    let query = |extra: &[&str]| {
        let result = invoke(dir.path(), &[&["-v", "stats", "*.log"][..], extra].concat());
        assert!(result.status.success(), "{result:?}");
        String::from_utf8(result.stdout).unwrap()
    };
    assert!(query(&[]).contains("读取或解析失败 1 次"));
    let line = "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT 1. EXECTIME: 2(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n";
    std::fs::write(&path, line.repeat(101)).unwrap();
    assert!(query(&[]).contains("近似 P95"));
    assert!(query(&["--min-calls", "102"]).contains("没有调用次数达到 102 次的 SQL 模式"));
}

#[test]
fn malformed_input_is_reported_during_prescan_and_export() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(root.join("config.toml"), "[sqllog]\ninputs=['*.log']\n[filter.include]\nsql=['SELECT']\n[error]\nfile='unknown/errors.log'\n[exporter.parquet]\nfile='out.parquet'\n").unwrap();
    std::fs::write(root.join("input.log"), "bad line\n").unwrap();
    let result = invoke(root, &["-v", "run"]);
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    let stderr = String::from_utf8(result.stderr).unwrap();
    for term in [
        "Pre-scan: skipping malformed",
        "Failed to write error log",
        "errors by type",
        "Export stats: Parquet",
    ] {
        assert!(stderr.contains(term), "{stderr}");
    }
}

#[cfg(unix)]
#[test]
fn empty_pipe_is_not_a_successful_export() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(root.join("config.toml"), "[sqllog]\ninputs=['*.log']\n[logging]\nfile='app.log'\nlevel='warn'\nretention_days=1\n[exporter.csv]\nfile='out.csv'\n").unwrap();
    let result = invoke(root, &["run"]);
    assert_eq!(result.status.code(), Some(2));
    assert!(!root.join("out.csv").exists());
}

#[test]
fn long_parameter_mismatch_logs_a_bounded_unicode_preview() {
    let dir = tempfile::tempdir().unwrap();
    let prefix =
        "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1)";
    std::fs::write(dir.path().join("a.log"),format!("{prefix} PARAMS(SEQNO, TYPE, DATA)={{(0, DEC, 1)}}\n{prefix} [SEL] SELECT 2. EXECTIME: 2(ms) ROWCOUNT: 1(rows) EXEC_ID: 2.\n{prefix} [SEL] SELECT {},?,?,tail_marker. EXECTIME: 2(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n","列".repeat(100))).unwrap();
    std::fs::write(
        dir.path().join("config.toml"),
        "[sqllog]\ninputs=['a.log']\n[replace_parameters]\n[exporter.csv]\nfile='out.csv'",
    )
    .unwrap();
    let out = invoke(dir.path(), &["run"]);
    let msg = String::from_utf8(out.stderr).unwrap();
    assert!(
        out.status.success()
            && msg.contains("param count mismatch")
            && !msg.contains("tail_marker"),
        "{msg}"
    );
}

#[test]
fn new_parent_is_created_before_first_export() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("empty.log"), "").unwrap();
    let output = invoke(dir.path(), &["run", "-i", "empty.log", "-o", "new/out.csv"]);
    assert!(output.status.success(), "{output:?}");
    assert!(dir.path().join("new/out.csv").exists());
}

#[test]
#[cfg(unix)]
fn glob_reports_unreadable_subdirectory_and_continues() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("blocked");
    std::fs::create_dir(&blocked).unwrap();
    std::fs::create_dir(dir.path().join("open")).unwrap();
    std::fs::write(dir.path().join("open/input.log"), "").unwrap();
    std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let restricted = std::fs::read_dir(&blocked).is_err();
    let output = invoke(dir.path(), &["-v", "stats", "-i", "*/*.log"]);
    std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(output.status.success(), "{output:?}");
    if restricted {
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("Skipping glob entry"),
            "{output:?}"
        );
    }
}

#[test]
fn missing_command_shows_help_without_writing_a_config() {
    let dir = tempfile::tempdir().unwrap();
    let result = invoke(dir.path(), &[]);
    assert!(result.status.success(), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stdout).contains("Usage: sqllog2db"));
    assert!(!dir.path().join("config.toml").exists());
}
