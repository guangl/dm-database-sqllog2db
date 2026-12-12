use super::support::cli;
use dm_database_sqllog2db::cli::validate::handle_validate;
use dm_database_sqllog2db::config::Config;
use dm_database_sqllog2db::pipeline::{FiltersFeature, NormalizeConfig};
use predicates::str::contains;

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

/// Verify that `sqllog2db validate` on a valid config outputs exactly "Configuration valid." to stdout.
#[test]
fn test_cli_validate_valid_config_outputs_configuration_valid() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    // Write a minimal valid config: sqllog + csv exporter
    std::fs::write(
        &config_path,
        "[sqllog]\ninputs = [\"sqllogs\"]\n\n[exporter.csv]\nfile = \"out.csv\"\n",
    )
    .unwrap();

    let output = cli()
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
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("bad_config.toml");
    // Invalid: logging.level set to an invalid value
    std::fs::write(
        &config_path,
        "[sqllog]\ninputs = [\"sqllogs\"]\n\n[logging]\nlevel = \"verbose\"\n\n[exporter.csv]\nfile = \"out.csv\"\n",
    )
    .unwrap();

    let output = cli()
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
    let cfg = Config::from_file(&path).unwrap();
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

/// C3: legacy [sqllog] path = "..." config is rejected via validate subcommand,
/// stderr contains sqllog.path, inputs, and hint: (SC3 main validation path).
#[test]
fn test_cli_legacy_path_key_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("legacy.toml");
    let csv_path = dir.path().join("out.csv");
    let toml = format!(
        "[sqllog]\npath = \"sqllogs\"\n\n[exporter.csv]\nfile = \"{}\"\noverwrite = true\n",
        csv_path.to_string_lossy().replace('\\', "/")
    );
    std::fs::write(&cfg_path, &toml).unwrap();

    cli()
        .arg("validate")
        .arg("-c")
        .arg(&cfg_path)
        .assert()
        .failure()
        .stderr(contains("sqllog.path"))
        .stderr(contains("inputs"))
        .stderr(contains("hint:"));
}
