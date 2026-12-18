use super::*;
use crate::config::CsvExporterConfig;
use crate::pipeline::OutputConfig;

fn default_config() -> Config {
    Config {
        logging: Some(crate::config::LoggingConfig::default()),
        sqllog: crate::config::SqllogConfig {
            inputs: vec!["sqllogs".into()],
            ..Default::default()
        },
        exporter: crate::config::ExporterConfig {
            database: None,
            csv: Some(CsvExporterConfig::default()),
            ..Default::default()
        },
        ..Config::default()
    }
}

// ── validate ───────────────────────────────────────────────
#[test]
fn test_validate_default_config_passes() {
    assert!(default_config().validate().is_ok());
}

#[test]
fn test_validate_for_stats_does_not_require_exporter() {
    let mut cfg = default_config();
    cfg.exporter.parquet = None;
    cfg.exporter.csv = None;
    assert!(cfg.validate().is_err());
    assert!(cfg.validate_for_stats().is_ok());
}

#[test]
fn test_validate_empty_logging_file() {
    let mut cfg = default_config();
    cfg.logging.as_mut().unwrap().file = Some("  ".into());
    assert!(cfg.validate().is_err());
}

#[test]
fn test_validate_empty_csv_file() {
    let mut cfg = default_config();
    cfg.exporter.csv = Some(CsvExporterConfig {
        file: "  ".into(),
        ..CsvExporterConfig::default()
    });
    assert!(cfg.validate().is_err());
}

#[test]
fn test_validate_invalid_log_level() {
    let mut cfg = default_config();
    cfg.logging.as_mut().unwrap().level = "invalid".into();
    assert!(cfg.validate().is_err());
}

#[test]
fn test_validate_retention_days_zero() {
    let mut cfg = default_config();
    cfg.logging.as_mut().unwrap().retention_days = 0;
    assert!(cfg.validate().is_err());
}

#[test]
fn test_validate_retention_days_over_365() {
    let mut cfg = default_config();
    cfg.logging.as_mut().unwrap().retention_days = 366;
    assert!(cfg.validate().is_err());
}

#[test]
fn test_validate_rejects_whitespace_input_entry() {
    let mut cfg = default_config();
    cfg.sqllog.inputs = vec!["  ".to_string()];
    assert!(cfg.validate().is_err());
}

#[test]
fn test_validate_no_exporters() {
    let mut cfg = default_config();
    cfg.exporter.parquet = None;
    cfg.exporter.csv = None;
    assert!(cfg.validate().is_err());
}

#[test]
fn test_validate_new_nested_format_passes() {
    let toml = r#"
[sqllog]
inputs = ["sqllogs"]
[filter.include]
users = ["admin"]
[filter.exclude]
users = ["guest"]
[exporter.csv]
file = "out.csv"
"#;
    let cfg: Config = toml::from_str(toml).unwrap();
    assert!(cfg.validate().is_ok());
}

#[test]
fn test_validate_rejects_legacy_sqllog_path_key() {
    let toml = r#"
[sqllog]
path = "sqllogs"
[exporter.csv]
file = "out.csv"
"#;
    let cfg: Config = toml::from_str(toml).unwrap();
    let result = cfg.validate();
    assert!(result.is_err());
    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("sqllog.path"),
        "expect sqllog.path field name; got: {err_msg}"
    );
    assert!(
        err_msg.contains("inputs"),
        "expect migration hint to mention inputs; got: {err_msg}"
    );
}

#[test]
fn test_validate_new_top_level_format_passes() {
    let toml = r#"
[sqllog]
inputs = ["sqllogs"]
[filter]
[output]
fields = ["ts", "sql", "username"]
[exporter.csv]
file = "out.csv"
"#;
    let cfg: Config = toml::from_str(toml).unwrap();
    assert!(cfg.validate().is_ok());
}

// ── output.fields 校验 ───────────────────────────────────
#[test]
fn test_validate_output_fields_unknown_field_rejected() {
    let mut cfg = default_config();
    cfg.output = Some(OutputConfig {
        fields: Some(vec!["unknown_field".into()]),
    });
    let result = cfg.validate();
    assert!(result.is_err());
    let msg = result.unwrap_err().to_string();
    assert!(msg.contains("output.fields"), "actual: {msg}");
    assert!(msg.contains("unknown_field"), "actual: {msg}");
}

// ── stats.from / stats.to 时间格式校验 ───────────────────
#[test]
fn test_validate_rejects_invalid_stats_from() {
    let mut cfg = default_config();
    cfg.stats.from = Some("not-a-date".into());
    let result = cfg.validate();
    assert!(result.is_err());
    let msg = result.unwrap_err().to_string();
    assert!(msg.contains("stats.from"), "actual: {msg}");
    assert!(msg.contains("YYYY-MM-DD"), "actual: {msg}");
}

#[test]
fn test_validate_rejects_invalid_stats_to() {
    let mut cfg = default_config();
    cfg.stats.to = Some("20240101".into());
    let result = cfg.validate();
    assert!(result.is_err());
    let msg = result.unwrap_err().to_string();
    assert!(msg.contains("stats.to"), "actual: {msg}");
    assert!(msg.contains("YYYY-MM-DD"), "actual: {msg}");
}

#[test]
fn test_validate_accepts_valid_stats_time_strings() {
    let mut cfg = default_config();
    cfg.stats.from = Some("2024-01-01".into());
    cfg.stats.to = Some("2024-01-31 23:59:59".into());
    assert!(cfg.validate().is_ok());
}

#[test]
fn test_validate_accepts_none_stats_time() {
    let cfg = default_config();
    // stats 默认全 None，不应触发验证错误
    assert!(cfg.validate().is_ok());
}

#[test]
fn stats_skips_invalid_output_options_but_still_checks_shared_settings() {
    let mut cfg = default_config();
    cfg.exporter.csv.as_mut().unwrap().file.clear();
    cfg.output = Some(OutputConfig {
        fields: Some(vec!["unknown".into()]),
    });
    assert!(cfg.validate_for_stats().is_ok());
    assert!(
        cfg.validate()
            .unwrap_err()
            .to_string()
            .contains("exporter.csv.file")
    );
    let logging = cfg.logging.as_mut().unwrap();
    "OFF".clone_into(&mut logging.level);
    for result in [cfg.validate(), cfg.validate_for_stats()] {
        assert!(matches!(
            result,
            Err(Error::Config(ConfigError::InvalidLogLevel { .. }))
        ));
    }
}

#[test]
fn invalid_destinations_and_malformed_time_components_are_rejected() {
    let mut cfg = default_config();
    cfg.error = Some(crate::config::ErrorLogConfig { file: " ".into() });
    assert!(
        cfg.validate()
            .unwrap_err()
            .to_string()
            .contains("error.file")
    );
    cfg.error = None;
    cfg.exporter.csv.as_mut().unwrap().overwrite = false;
    assert!(
        cfg.validate()
            .unwrap_err()
            .to_string()
            .contains("overwrite")
    );
    cfg.exporter.csv = None;
    cfg.exporter.parquet = Some(crate::config::ParquetExporterConfig {
        file: " ".into(),
        ..Default::default()
    });
    assert!(
        cfg.validate()
            .unwrap_err()
            .to_string()
            .contains("parquet.file")
    );
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(Config::from_file(dir.path()), Err(Error::Io(_))));
    assert!(matches!(
        Config::from_file(dir.path().join("missing").as_path()),
        Err(Error::Config(ConfigError::NotFound(_)))
    ));
    for t in [
        "日期",
        "abcd-12-12",
        "2024-ab-12",
        "2024-12-xx",
        "2024-12-15 11:22:3x",
    ] {
        assert!(crate::domain::time_range::validate_time_str(t).is_err());
    }
}

#[test]
fn stats_validation_propagates_each_invalid_section() {
    for invalid in [
        "[logging]\nlevel='bogus'",
        "[stats]\nfrom='invalid'",
        "[error]\nfile=' '",
    ] {
        let cfg: Config =
            toml::from_str(&format!("[sqllog]\ninputs=['a.log']\n{invalid}")).unwrap();
        assert!(cfg.validate_for_stats().is_err());
    }
    assert!(Config::default().validate_for_stats().is_err());
    for date in ["2000-02-29", "1900-02-29"] {
        assert_eq!(
            crate::domain::time_range::validate_time_str(date).is_ok(),
            date.starts_with("2000")
        );
    }
}

#[test]
fn parquet_rejects_an_entirely_disabled_projection() {
    let mut cfg = default_config();
    cfg.exporter.csv = None;
    cfg.exporter.parquet = Some(crate::config::ParquetExporterConfig::default());
    cfg.validate().unwrap();
    cfg.output = Some(OutputConfig {
        fields: Some(vec!["normalized_sql".into()]),
    });
    assert!(
        cfg.validate()
            .unwrap_err()
            .to_string()
            .contains("no columns remain")
    );
}
