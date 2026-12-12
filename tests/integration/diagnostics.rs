use super::support::{cli, write_csv_config, write_test_log};
use std::process::Output;

fn run_with_logging(flags: &[&str], inputs: &[(&str, usize)]) -> Output {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let log_dir = dir.join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    for &(name, count) in inputs {
        write_test_log(&log_dir.join(name), count);
    }
    let path = dir.join("config.toml");
    let config = format!(
        "[sqllog]\ninputs = [\"{logdir}\"]\n[error]\nfile = \"{errlog}\"\n\
         [logging]\nfile = \"{applog}\"\nlevel = \"warn\"\nretention_days = 1\n\
         [exporter.csv]\nfile = \"{csv}\"\noverwrite = true\nappend = false\n",
        logdir = log_dir.to_string_lossy().replace('\\', "/"),
        errlog = dir.join("errors.log").to_string_lossy().replace('\\', "/"),
        applog = dir.join("app.log").to_string_lossy().replace('\\', "/"),
        csv = dir.join("out.csv").to_string_lossy().replace('\\', "/"),
    );
    std::fs::write(&path, config).unwrap();
    cli()
        .args(flags)
        .args(["run", "-c"])
        .arg(path)
        .output()
        .unwrap()
}

/// Verify that fatal errors output "  hint: " prefix and not "Suggestion:" in real stderr.
/// Triggers `Config::ParseFailed` by passing an invalid TOML config file.
#[test]
fn test_cli_error_uses_hint_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let bad_toml = dir.path().join("bad.toml");
    std::fs::write(&bad_toml, "not valid toml ][[[").unwrap();

    let output = cli()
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

/// Verify that `-v -q` conflict is detected by clap and exits non-zero with a conflict message.
#[test]
fn test_cli_verbose_quiet_mutual_exclusion() {
    let output = cli()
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
#[test]
fn test_cli_verbose_prints_processing_line_per_file() {
    let output = run_with_logging(&["--verbose"], &[("a.log", 5)]);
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
    let output = run_with_logging(&["--verbose"], &[("a.log", 5), ("b.log", 5)]);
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
    let output = run_with_logging(&["--quiet"], &[("test.log", 5)]);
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

/// Verify that `--verbose run` stderr includes per-file `Processed: <path> — N records` lines
/// before the completion summary, covering at least 2 files.
#[test]
fn test_cli_verbose_summary_includes_per_file_counts() {
    let output = run_with_logging(&["--verbose"], &[("a.log", 5), ("b.log", 7)]);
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
    let output = run_with_logging(&[], &[("a.log", 5)]);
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

#[test]
fn test_cli_run_keeps_stdout_clean_and_quiet_hides_summary() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("input");
    std::fs::create_dir(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 1);
    let cfg = write_csv_config(
        dir.path().join("run_config.toml"),
        &log_dir,
        &dir.path().join("out.csv"),
    );
    let base = std::fs::read_to_string(&cfg).unwrap();
    for (logging_section, quiet) in [
        ("", false),
        ("", true),
        ("[logging]\nlevel = 'info'\n", false),
        ("[logging]\nlevel = 'warn'\n", false),
    ] {
        std::fs::write(&cfg, format!("{base}{logging_section}")).unwrap();
        let mut command = cli();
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
    let output = cli()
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
