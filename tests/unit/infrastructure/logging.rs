use super::*;
use crate::config::LoggingConfig;

// The first global logger wins. Use the same file logger regardless of test order.
pub(crate) fn ensure_test_logger() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let dir = tempfile::tempdir().unwrap();
        init_logging(&make_logging_config(dir.path(), "info"), false).unwrap();
    });
}

fn make_logging_config(dir: &std::path::Path, level: &str) -> LoggingConfig {
    LoggingConfig {
        file: Some(dir.join("app.log").to_str().unwrap().to_string()),
        level: level.to_string(),
        retention_days: 7,
    }
}

#[test]
fn test_init_logging_valid_level_info() {
    ensure_test_logger();
    let dir = tempfile::TempDir::new().unwrap();
    let cfg = make_logging_config(dir.path(), "info");
    // May fail silently if logger already registered in this process; that is intentional
    let result = init_logging(&cfg, false);
    assert!(result.is_ok());
    assert!(dir.path().join("app.log").exists());
}

#[test]
fn test_init_logging_invalid_level_returns_error() {
    ensure_test_logger();
    let dir = tempfile::TempDir::new().unwrap();
    let cfg = make_logging_config(dir.path(), "nonsense_level");
    let result = init_logging(&cfg, false);
    assert!(result.is_err());
}

#[test]
fn test_init_logging_creates_parent_dir() {
    ensure_test_logger();
    let dir = tempfile::TempDir::new().unwrap();
    let nested = dir.path().join("sub/nested");
    let cfg = LoggingConfig {
        file: Some(nested.join("app.log").to_str().unwrap().to_string()),
        level: "warn".to_string(),
        retention_days: 7,
    };
    let result = init_logging(&cfg, false);
    assert!(result.is_ok());
    assert!(nested.exists());
}

#[test]
fn test_init_logging_all_valid_levels() {
    ensure_test_logger();
    let dir = tempfile::TempDir::new().unwrap();
    for level in &["trace", "debug", "info", "warn", "error"] {
        let cfg = LoggingConfig {
            file: Some(
                dir.path()
                    .join(format!("{level}.log"))
                    .to_str()
                    .unwrap()
                    .to_string(),
            ),
            level: (*level).to_string(),
            retention_days: 7,
        };
        assert!(init_logging(&cfg, false).is_ok());
    }
}

#[test]
fn test_init_logging_with_stdout() {
    ensure_test_logger();
    let dir = tempfile::TempDir::new().unwrap();
    let cfg = make_logging_config(dir.path(), "warn");
    // log_to_stdout=true exercises the stdout write path in SimpleLogger::log
    let result = init_logging(&cfg, true);
    assert!(result.is_ok());
}

#[test]
fn test_parse_log_level_all() {
    for level in &["trace", "debug", "info", "warn", "error"] {
        assert!(parse_log_level(level).is_ok());
    }
}

#[test]
fn test_parse_log_level_uppercase() {
    // parse_log_level lowercases, so uppercase should also work
    assert!(parse_log_level("INFO").is_ok());
    assert!(parse_log_level("DEBUG").is_ok());
}

#[test]
fn test_parse_log_level_invalid() {
    assert!(parse_log_level("verbose").is_err());
    assert!(parse_log_level("").is_err());
}

#[test]
fn logger_throttles_failed_writes_and_recovers() {
    use log::Log;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log");
    std::fs::write(&path, "").unwrap();
    let logger = SimpleLogger {
        file: Mutex::new(LogFile {
            writer: std::fs::File::open(&path).unwrap(),
            reporting_failure: false,
        }),
        path: path.clone(),
        level: LevelFilter::Warn,
        stderr_level: LevelFilter::Off,
        log_to_stdout: true,
    };
    let warning = Record::builder()
        .args(format_args!("retry"))
        .level(log::Level::Warn)
        .build();
    logger.log(&Record::builder().level(log::Level::Trace).build());
    assert!(!logger.file.lock().unwrap().reporting_failure);
    logger.log(&warning);
    logger.log(&warning);
    assert!(logger.file.lock().unwrap().reporting_failure);
    logger.file.lock().unwrap().writer = std::fs::File::create(&path).unwrap();
    logger.log(&warning);
    logger.flush();
    assert!(!logger.file.lock().unwrap().reporting_failure);
    assert!(std::fs::read_to_string(path).unwrap().contains("retry"));
}

#[test]
fn logging_rejects_bad_parents_and_directory_targets() {
    ensure_test_logger();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("not-a-dir");
    std::fs::write(&file, "unchanged").unwrap();
    for path in [
        file.join("sub/log"),
        dir.path().to_owned(),
        std::path::PathBuf::new(),
    ] {
        let cfg = LoggingConfig {
            file: Some(path.display().to_string()),
            ..Default::default()
        };
        assert!(init_logging(&cfg, false).is_err());
    }
    assert_eq!(std::fs::read(file).unwrap(), b"unchanged");
    let cfg = LoggingConfig {
        file: None,
        ..Default::default()
    };
    init_logging(&cfg, false).unwrap();
    init_cli_logging(&cfg, LevelFilter::Warn).unwrap();
}

#[test]
fn console_only_message_does_not_reach_file() {
    use log::Log;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("error.log");
    let logger = SimpleLogger {
        level: LevelFilter::Error,
        stderr_level: LevelFilter::Info,
        log_to_stdout: false,
        file: Mutex::new(LogFile {
            writer: std::fs::File::create(&path).unwrap(),
            reporting_failure: false,
        }),
        path: path.clone(),
    };
    logger.log(
        &Record::builder()
            .level(log::Level::Info)
            .args(format_args!("console only"))
            .build(),
    );
    assert_eq!(path.metadata().unwrap().len(), 0);
}
