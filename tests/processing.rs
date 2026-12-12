#![cfg(feature = "sqllog")]

use assert_cmd::Command;
use predicates::str::contains;
use std::fs;
use std::path::Path;

const ROW: &str = "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT valid. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n";

fn cli(dir: &Path, command: &str) -> Command {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_sqllog2db"));
    cli.current_dir(dir)
        .env_remove("SQLLOG2DB_CONFIG")
        .arg(command);
    cli
}

fn config(dir: &Path, options: &str) {
    fs::write(
        dir.join("config.toml"),
        format!("[sqllog]\ninputs = ['input.log']\n[exporter.csv]\nfile = 'out.csv'\n{options}\n"),
    )
    .unwrap();
}

#[test]
fn invalid_config_is_rejected_before_opening_the_exporter() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    fs::write(path.join("input.log"), ROW).unwrap();
    fs::write(path.join("out.csv"), "keep").unwrap();
    for (options, field) in [
        (
            "[filter.include]\nstart_ts = '2025-02-29'",
            "filter.include.start_ts",
        ),
        (
            "[filter.include]\nstart_ts = '2025-03-01'\nend_ts = '2025-01-01'",
            "filter.include.end_ts",
        ),
        ("[output]\nfields = ['normalized_sql']", "output.fields"),
        (
            "include_performance_metrics = false\n[output]\nfields = ['exec_id']",
            "output.fields",
        ),
    ] {
        config(path, options);
        for command in ["validate", "run"] {
            cli(path, command).assert().code(2).stderr(contains(field));
        }
        assert_eq!(fs::read(path.join("out.csv")).unwrap(), b"keep");
    }
}

#[test]
fn stats_validates_effective_options_after_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    fs::write(path.join("input.log"), ROW).unwrap();
    config(path, "[stats]\ntop = 0");
    for command in ["validate", "stats"] {
        cli(path, command)
            .assert()
            .code(2)
            .stderr(contains("stats.top"));
    }
    config(path, "[stats]\ntop = 0\nfrom = 'invalid'");
    cli(path, "stats")
        .args(["--top", "1", "--from", "2025-01-01"])
        .assert()
        .success()
        .stdout(contains("SELECT valid"));
}

#[test]
fn slow_sql_only_ranks_valid_source_durations_at_microsecond_precision() {
    let dir = tempfile::tempdir().unwrap();
    let row = |name: &str, time: &str| {
        ROW.replace("SELECT valid", &format!("SELECT {name}"))
            .replace(" EXECTIME: 1(ms)", time)
    };
    let input = row("missing", "")
        + &row("negative", " EXECTIME: -3(ms)")
        + &row("zero", " EXECTIME: 0(ms)")
        + &row("longer", " EXECTIME: 99999999(us)");
    fs::write(dir.path().join("input.log"), input).unwrap();
    let output = cli(dir.path(), "stats")
        .args(["input.log", "--rank-by", "total-time"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let report = String::from_utf8(output).unwrap();
    let (slow, _) = report.split_once("===== Total SQL time").unwrap();
    assert!(
        slow.contains("Slow SQL (top 2)") && slow.contains("99999.999"),
        "{slow}"
    );
    assert!(
        slow.contains("SELECT zero") && !slow.contains("missing") && !slow.contains("negative")
    );
}

#[test]
fn diagnostics_never_write_to_explicit_inputs_or_result_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let input = path.join("input.log");
    fs::write(&input, ROW).unwrap();
    fs::hard_link(&input, path.join("alias.log")).unwrap();
    config(path, "");
    let before = fs::read(path.join("config.toml")).unwrap();
    fs::hard_link(path.join("config.toml"), path.join("settings.csv")).unwrap();
    cli(path, "run")
        .args(["-o", "settings.csv"])
        .assert()
        .code(2)
        .stderr(contains("exporter.file"));
    assert_eq!(fs::read(path.join("config.toml")).unwrap(), before);
    fs::remove_file(path.join("settings.csv")).unwrap();
    for (options, command) in [
        ("[logging]\nfile = 'alias.log'", "stats"),
        ("[logging]\nfile = 'config.toml'", "stats"),
        ("[error]\nfile = 'config.toml'", "run"),
        ("[logging]\nfile = 'input.log'", "run"),
        ("[logging]\nfile = 'new/../input.log'", "run"),
        ("[logging]\nfile = 'new/../out.csv'", "run"),
        ("[error]\nfile = 'alias.log'", "run"),
        ("[error]\nfile = 'input.log'", "run"),
        ("[error]\nfile = './out.csv'", "run"),
        ("[logging]\nfile = 'out.csv'", "run"),
        (
            "[logging]\nfile = 'diag.log'\n[error]\nfile = './diag.log'",
            "run",
        ),
    ] {
        config(path, options);
        let before = fs::read(path.join("config.toml")).unwrap();
        cli(path, command).assert().code(2);
        assert_eq!(fs::read(path.join("config.toml")).unwrap(), before);
        assert_eq!(fs::read_to_string(&input).unwrap(), ROW);
        assert!(!path.join("out.csv").exists());
        assert!(!path.join("diag.log").exists());
    }
}

#[test]
fn multiple_paths_to_one_file_count_once_for_both_commands() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    fs::write(path.join("input.log"), ROW).unwrap();
    fs::hard_link(path.join("input.log"), path.join("copy.log")).unwrap();
    let inputs = ["input.log", "copy.log", "*.log"];
    cli(path, "run")
        .args(inputs)
        .args(["-o", "out.csv"])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(path.join("out.csv"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    cli(path, "stats")
        .args(inputs)
        .arg("-v")
        .assert()
        .success()
        .stdout(contains("Slow SQL (top 1)"));
}

#[cfg(unix)]
#[test]
fn stdin_retains_the_first_record_and_empty_input_preserves_output() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let output = path.join("out.csv");
    let args = ["missing*.log", "-o", "out.csv"];
    for count in [1, 150] {
        cli(path, "run")
            .args(args)
            .write_stdin(ROW.repeat(count))
            .assert()
            .success();
        assert_eq!(
            fs::read_to_string(&output).unwrap().lines().count(),
            count + 1
        );
    }
    fs::write(&output, "keep").unwrap();
    cli(path, "run").args(args).write_stdin("").assert().code(2);
    assert_eq!(fs::read(output).unwrap(), b"keep");
}

#[cfg(all(unix, feature = "driver-jdbc"))]
#[test]
fn stdin_driver_format_probe_does_not_consume_records() {
    let dir = tempfile::tempdir().unwrap();
    let row = "[INFO - 2026-09-16 17:45:19.763] tid:119 - [worker] { conn-3, pstmt-854 } executeQuery(): rs-2216; [USED TIME]: 8.5ms; [EXEC_ID]: 19010657;";
    for count in [1, 50] {
        let input = format!("\n\r\n{}", vec![row; count].join("\n"));
        cli(dir.path(), "run")
            .args(["missing*.log", "-o", "driver.csv"])
            .timeout(std::time::Duration::from_secs(10))
            .write_stdin(input)
            .assert()
            .success();
        let csv = fs::read_to_string(dir.path().join("driver.csv")).unwrap();
        assert_eq!(csv.matches("executeQuery").count(), count * 2, "{csv}");
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn case_only_collision_between_new_writers_is_rejected_before_creation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    fs::write(path.join("input.log"), ROW).unwrap();
    config(path, "[logging]\nfile = 'OUT.CSV'");
    cli(path, "run")
        .assert()
        .code(2)
        .stderr(contains("logging.file"));
    assert!(!path.join("out.csv").exists());
    assert!(!path.join("OUT.CSV").exists());
}

#[cfg(unix)]
#[test]
fn unresolved_output_paths_fail_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    fs::write(path.join("input.log"), ROW).unwrap();
    std::os::unix::fs::symlink("missing", path.join("link.csv")).unwrap();
    cli(path, "run")
        .args(["input.log", "-o", "new/../link.csv"])
        .assert()
        .code(2);
    assert!(!path.join("missing").exists());
    let mut cfg = dm_database_sqllog2db::config::Config::default();
    cfg.exporter.csv = Some(dm_database_sqllog2db::config::CsvExporterConfig {
        file: path.join("input.log/sub/out.csv").display().to_string(),
        ..Default::default()
    });
    assert!(dm_database_sqllog2db::preflight::check(&cfg).print_and_check());
    assert_eq!(fs::read_to_string(path.join("input.log")).unwrap(), ROW);
}
