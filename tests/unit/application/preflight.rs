use super::*;
use crate::config::{Config, CsvExporterConfig, ExporterConfig, SqllogConfig};

fn config_with_log_dir(dir: &str) -> Config {
    Config {
        sqllog: SqllogConfig {
            inputs: vec![dir.to_string()],
            path_deprecated: None,
        },
        ..Default::default()
    }
}

// ── PreflightResult ───────────────────────────────────────────

#[test]
fn test_preflight_result_no_errors() {
    let result = PreflightResult::default();
    assert!(!result.has_errors());
    assert!(!result.print_and_check());
}

#[test]
fn test_preflight_result_with_errors() {
    let mut result = PreflightResult::default();
    result.errors.push("some error".to_string());
    assert!(result.has_errors());
    assert!(result.print_and_check());
}

#[test]
fn test_preflight_result_warnings_no_error() {
    let mut result = PreflightResult::default();
    result.warnings.push("some warning".to_string());
    assert!(!result.has_errors());
    assert!(!result.print_and_check());
}

// ── check: log dir ────────────────────────────────────────────

#[test]
fn test_check_nonexistent_log_dir_produces_error() {
    let cfg = config_with_log_dir("/this/path/definitely/does/not/exist");
    let result = check(&cfg);
    assert!(result.has_errors());
    assert!(result.errors[0].contains("不存在"));
}

#[test]
fn test_check_single_log_file_is_valid() {
    let dir = tempfile::TempDir::new().unwrap();
    let file_path = dir.path().join("test.log");
    std::fs::write(&file_path, "").unwrap();
    let cfg = config_with_log_dir(file_path.to_str().unwrap());
    let result = check(&cfg);
    assert!(!result.has_errors());
}

#[test]
fn test_check_log_dir_empty_produces_warning() {
    let dir = tempfile::TempDir::new().unwrap();
    let cfg = config_with_log_dir(dir.path().to_str().unwrap());
    let result = check(&cfg);
    assert!(!result.has_errors());
    assert_ne!(result.warnings, Vec::<String>::new());
}

#[test]
fn test_check_log_dir_with_log_files_no_warning() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("test.log"), "").unwrap();
    let cfg = config_with_log_dir(dir.path().to_str().unwrap());
    let result = check(&cfg);
    assert!(!result.has_errors());
    assert_eq!(result.warnings, Vec::<String>::new());
}

#[test]
fn test_check_glob_pattern_with_matches() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("a.log"), "").unwrap();
    let pattern = format!("{}/*.log", dir.path().display());
    let cfg = config_with_log_dir(&pattern);
    let result = check(&cfg);
    assert!(!result.has_errors());
    assert_eq!(result.warnings, Vec::<String>::new());
}

#[test]
fn test_check_glob_pattern_no_matches_produces_warning() {
    let dir = tempfile::TempDir::new().unwrap();
    let pattern = format!("{}/nomatch*.log", dir.path().display());
    let cfg = config_with_log_dir(&pattern);
    let result = check(&cfg);
    assert!(!result.has_errors());
    assert_ne!(result.warnings, Vec::<String>::new());
}

// ── check: output writable ────────────────────────────────────

#[test]
fn test_check_csv_output_in_existing_dir() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("test.log"), "").unwrap();
    let out_file = dir.path().join("out.csv");
    let mut cfg = config_with_log_dir(dir.path().to_str().unwrap());
    cfg.exporter = ExporterConfig {
        database: None,
        parquet: None,
        csv: Some(CsvExporterConfig {
            file: out_file.to_str().unwrap().to_string(),
            overwrite: false,
            append: false,
            ..CsvExporterConfig::default()
        }),
    };
    let result = check(&cfg);
    assert!(!result.has_errors());
}

#[test]
fn test_check_csv_existing_writable_file() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("test.log"), "").unwrap();
    let out_file = dir.path().join("out.csv");
    std::fs::write(&out_file, "").unwrap(); // pre-create file
    let mut cfg = config_with_log_dir(dir.path().to_str().unwrap());
    cfg.exporter = ExporterConfig {
        database: None,
        parquet: None,
        csv: Some(CsvExporterConfig {
            file: out_file.to_str().unwrap().to_string(),
            overwrite: false,
            append: false,
            ..CsvExporterConfig::default()
        }),
    };
    let result = check(&cfg);
    assert!(!result.has_errors());
}

#[test]
fn preflight_reuses_ordered_inputs_and_excludes_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.log");
    let b = dir.path().join("b.log");
    let errors = dir.path().join("errors.log");
    let diagnostic = dir.path().join("diagnostic.log");
    for path in [&b, &a, &errors, &diagnostic] {
        std::fs::write(path, "").unwrap();
    }

    let mut cfg = config_with_log_dir(dir.path().to_str().unwrap());
    cfg.sqllog.inputs.push(b.to_str().unwrap().to_owned());
    cfg.logging = Some(crate::config::LoggingConfig {
        file: Some(diagnostic.to_str().unwrap().to_owned()),
        ..Default::default()
    });
    cfg.error = Some(crate::config::ErrorLogConfig {
        file: errors.to_str().unwrap().to_owned(),
    });

    let preflight = check(&cfg);
    assert!(!preflight.has_errors());
    assert_eq!(preflight.files, vec![a, b]);
    assert_eq!(
        preflight.files,
        crate::input::configured_files(&cfg).unwrap()
    );
}

#[test]
fn invalid_glob_is_a_scan_error() {
    let result = check(&config_with_log_dir("[bad"));
    assert!(result.errors[0].contains("扫描日志路径失败"));
}

#[test]
fn parent_cannot_be_a_regular_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    std::fs::write(&file, "keep").unwrap();
    let mut result = super::PreflightResult::default();
    super::check_path_writable(file.join("sub/out.csv").to_str().unwrap(), &mut result);
    assert!(result.has_errors());
    assert_eq!(std::fs::read(file).unwrap(), b"keep");
}
