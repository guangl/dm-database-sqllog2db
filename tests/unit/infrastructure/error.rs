use super::*;

#[test]
fn test_no_files_found_display_contains_inputs() {
    let err = ParserError::NoFilesFound {
        inputs: vec!["a.log".into(), "b/*.log".into()],
    };
    let display = format!("{err}");
    assert!(
        display.contains("a.log"),
        "Display should contain 'a.log', got: {display}"
    );
    assert!(
        display.contains("b/*.log"),
        "Display should contain 'b/*.log', got: {display}"
    );
}

#[test]
fn test_no_files_found_suggestion_non_empty() {
    let err = Error::Parser(ParserError::NoFilesFound {
        inputs: vec!["x".into()],
    });
    let suggestion = err.suggestion();
    assert!(
        !suggestion.is_empty(),
        "suggestion() should not be empty for NoFilesFound"
    );
    assert!(
        suggestion.contains("glob"),
        "suggestion() should contain 'glob', got: {suggestion}"
    );
}

#[test]
fn test_no_files_found_not_fatal() {
    let err = Error::Parser(ParserError::NoFilesFound {
        inputs: vec!["x".into()],
    });
    assert!(!err.is_fatal(), "NoFilesFound should not be fatal");
    assert_eq!(
        err.severity(),
        ErrorSeverity::Warning,
        "NoFilesFound should have Warning severity"
    );
}

// ===== ConfigError 全 5 个变体 =====

#[test]
fn test_config_not_found_is_fatal_critical_suggestion() {
    let err = Error::Config(ConfigError::NotFound(PathBuf::from("/no/file")));
    assert!(err.is_fatal(), "ConfigError::NotFound should be fatal");
    assert_eq!(
        err.severity(),
        ErrorSeverity::Critical,
        "ConfigError::NotFound should have Critical severity"
    );
    assert!(
        err.suggestion().contains("init"),
        "ConfigError::NotFound suggestion should contain 'init', got: {}",
        err.suggestion()
    );
}

#[test]
fn test_config_parse_failed_suggestion_mentions_toml() {
    let err = Error::Config(ConfigError::ParseFailed {
        path: PathBuf::from("/cfg.toml"),
        reason: "unexpected key".into(),
    });
    assert!(err.is_fatal(), "ConfigError::ParseFailed should be fatal");
    assert_eq!(
        err.severity(),
        ErrorSeverity::Critical,
        "ConfigError::ParseFailed should have Critical severity"
    );
    assert!(
        err.suggestion().contains("TOML"),
        "ConfigError::ParseFailed suggestion should contain 'TOML', got: {}",
        err.suggestion()
    );
}

#[test]
fn test_config_invalid_log_level_suggestion() {
    let err = Error::Config(ConfigError::InvalidLogLevel {
        level: "verbose".into(),
        valid_levels: vec!["info".into(), "debug".into()],
    });
    assert!(
        err.is_fatal(),
        "ConfigError::InvalidLogLevel should be fatal"
    );
    assert!(
        err.suggestion().contains("log levels"),
        "ConfigError::InvalidLogLevel suggestion should contain 'log levels', got: {}",
        err.suggestion()
    );
}

#[test]
fn test_config_invalid_value_suggestion() {
    let err = Error::Config(ConfigError::InvalidValue {
        field: "buffer_size".into(),
        value: "-1".into(),
        reason: "must be positive".into(),
    });
    assert!(err.is_fatal(), "ConfigError::InvalidValue should be fatal");
    assert!(
        err.suggestion().contains("field value"),
        "ConfigError::InvalidValue suggestion should contain 'field value', got: {}",
        err.suggestion()
    );
}

#[test]
fn test_config_no_exporters_suggestion() {
    let err = Error::Config(ConfigError::NoExporters);
    assert!(err.is_fatal(), "ConfigError::NoExporters should be fatal");
    assert!(
        err.suggestion().contains("exporter"),
        "ConfigError::NoExporters suggestion should contain 'exporter', got: {}",
        err.suggestion()
    );
}

// ===== FileError 全 3 个变体 =====

#[test]
fn test_file_already_exists_is_fatal() {
    let err = Error::File(FileError::AlreadyExists {
        path: PathBuf::from("/out.csv"),
    });
    assert!(err.is_fatal(), "FileError::AlreadyExists should be fatal");
    assert_eq!(
        err.severity(),
        ErrorSeverity::Critical,
        "FileError::AlreadyExists should have Critical severity"
    );
    assert!(
        err.suggestion().contains("--force"),
        "FileError::AlreadyExists suggestion should contain '--force', got: {}",
        err.suggestion()
    );
}

#[test]
fn test_file_write_failed_not_fatal_error_severity() {
    let err = Error::File(FileError::WriteFailed {
        path: PathBuf::from("/out.csv"),
        reason: "permission denied".into(),
    });
    assert!(
        !err.is_fatal(),
        "FileError::WriteFailed should not be fatal"
    );
    assert_eq!(
        err.severity(),
        ErrorSeverity::Error,
        "FileError::WriteFailed should have Error severity"
    );
    assert!(
        err.suggestion().contains("disk space"),
        "FileError::WriteFailed suggestion should contain 'disk space', got: {}",
        err.suggestion()
    );
}

#[test]
fn test_file_create_directory_failed_is_fatal() {
    let err = Error::File(FileError::CreateDirectoryFailed {
        path: PathBuf::from("/no/dir"),
        reason: "permission denied".into(),
    });
    assert!(
        err.is_fatal(),
        "FileError::CreateDirectoryFailed should be fatal"
    );
    assert_eq!(
        err.severity(),
        ErrorSeverity::Critical,
        "FileError::CreateDirectoryFailed should have Critical severity"
    );
    assert!(
        err.suggestion().contains("parent directory"),
        "FileError::CreateDirectoryFailed suggestion should contain 'parent directory', got: {}",
        err.suggestion()
    );
}

// ===== ExportError 全 2 个变体 =====

#[test]
fn test_export_write_failed_not_fatal_error_severity() {
    let err = Error::Export(ExportError::WriteFailed {
        path: PathBuf::from("/out.db"),
        reason: "disk full".into(),
    });
    assert!(
        !err.is_fatal(),
        "ExportError::WriteFailed should not be fatal"
    );
    assert_eq!(
        err.severity(),
        ErrorSeverity::Error,
        "ExportError::WriteFailed should have Error severity"
    );
    assert!(
        err.suggestion().contains("disk space"),
        "ExportError::WriteFailed suggestion should contain 'disk space', got: {}",
        err.suggestion()
    );
}

#[test]
fn test_export_fatal_is_critical() {
    let err = Error::Export(ExportError::Fatal {
        reason: "locked".into(),
    });
    assert!(err.is_fatal(), "ExportError::Fatal should be fatal");
    assert_eq!(
        err.severity(),
        ErrorSeverity::Critical,
        "ExportError::Fatal should have Critical severity"
    );
    assert!(
        err.suggestion().contains("output"),
        "ExportError::Fatal suggestion should mention output, got: {}",
        err.suggestion()
    );
}

// ===== Error::Io 和 Error::Interrupted =====

#[test]
fn test_io_error_is_fatal_critical() {
    let err = Error::Io(std::io::Error::other("test io error"));
    assert!(err.is_fatal(), "Error::Io should be fatal");
    assert_eq!(
        err.severity(),
        ErrorSeverity::Critical,
        "Error::Io should have Critical severity"
    );
    assert!(
        err.suggestion().contains("filesystem"),
        "Error::Io suggestion should contain 'filesystem', got: {}",
        err.suggestion()
    );
}

#[test]
fn test_interrupted_is_fatal_critical() {
    let err = Error::Interrupted;
    assert!(err.is_fatal(), "Error::Interrupted should be fatal");
    assert_eq!(
        err.severity(),
        ErrorSeverity::Critical,
        "Error::Interrupted should have Critical severity"
    );
    assert!(
        err.suggestion().contains("interrupted"),
        "Error::Interrupted suggestion should contain 'interrupted', got: {}",
        err.suggestion()
    );
}

// ===== ParserError 3 个变体（不含已覆盖的 NoFilesFound）=====

#[test]
fn test_parser_path_not_found_suggestion() {
    let err = Error::Parser(ParserError::PathNotFound {
        path: PathBuf::from("/missing.log"),
    });
    assert!(
        !err.is_fatal(),
        "ParserError::PathNotFound should not be fatal"
    );
    assert_eq!(
        err.severity(),
        ErrorSeverity::Warning,
        "ParserError::PathNotFound should have Warning severity"
    );
    assert!(
        err.suggestion().contains("log file exists"),
        "ParserError::PathNotFound suggestion should contain 'log file exists', got: {}",
        err.suggestion()
    );
}

#[test]
fn test_parser_invalid_path_suggestion() {
    let err = Error::Parser(ParserError::InvalidPath {
        path: PathBuf::from("/bad\0path"),
        reason: "null byte in path".into(),
        line_number: Some(42),
    });
    assert!(
        !err.is_fatal(),
        "ParserError::InvalidPath should not be fatal"
    );
    assert!(
        err.suggestion().contains("path format"),
        "ParserError::InvalidPath suggestion should contain 'path format', got: {}",
        err.suggestion()
    );
}

#[test]
fn test_parser_read_dir_failed_is_fatal() {
    let err = Error::Parser(ParserError::ReadDirFailed {
        path: PathBuf::from("/locked/dir"),
        reason: "permission denied".into(),
    });
    assert!(
        err.is_fatal(),
        "ParserError::ReadDirFailed should be fatal (only fatal Parser variant)"
    );
    assert!(
        err.suggestion().contains("directory permissions"),
        "ParserError::ReadDirFailed suggestion should contain 'directory permissions', got: {}",
        err.suggestion()
    );
}

// ===== ErrorStats =====

#[test]
fn test_error_stats_add_and_count() {
    let mut s = ErrorStats::default();
    s.add_parse_error();
    s.add_export_error();
    assert_eq!(s.total_errors, 2);
    assert_eq!(s.parse_errors, 1);
    assert_eq!(s.export_errors, 1);
    assert!(
        s.has_errors(),
        "has_errors should be true after adding errors"
    );
    assert!(
        !s.has_fatal(),
        "has_fatal should be false when no fatal set"
    );
}

#[test]
fn test_error_stats_set_fatal_and_has_fatal() {
    let mut s = ErrorStats::default();
    assert!(!s.has_fatal());
    s.set_fatal("catastrophic failure".into());
    assert!(s.has_fatal(), "has_fatal should be true after set_fatal");
    assert_eq!(s.fatal_error.as_deref(), Some("catastrophic failure"));
}

#[test]
fn test_error_stats_merge_first_fatal_wins() {
    let mut a = ErrorStats::default();
    a.set_fatal("first".into());
    let mut b = ErrorStats::default();
    b.set_fatal("second".into());
    a.merge(&b);
    assert_eq!(
        a.fatal_error.as_deref(),
        Some("first"),
        "merge must not overwrite an existing fatal_error"
    );
}

#[test]
fn test_error_stats_merge_propagates_fatal_when_base_has_none() {
    let mut a = ErrorStats::default();
    let mut b = ErrorStats::default();
    b.set_fatal("only".into());
    a.merge(&b);
    assert_eq!(
        a.fatal_error.as_deref(),
        Some("only"),
        "merge should propagate fatal_error when base has none"
    );
}

#[test]
fn test_error_stats_merge_accumulates_counts() {
    let mut a = ErrorStats::default();
    a.add_parse_error();
    a.add_parse_error();
    let mut b = ErrorStats::default();
    b.add_export_error();
    a.merge(&b);
    assert_eq!(a.total_errors, 3, "merge should sum total_errors");
    assert_eq!(
        a.parse_errors, 2,
        "parse_errors should carry over from base"
    );
    assert_eq!(a.export_errors, 1, "export_errors should add from other");
}

#[test]
fn test_error_stats_default_has_no_errors() {
    let s = ErrorStats::default();
    assert!(!s.has_errors(), "default ErrorStats should have no errors");
    assert!(!s.has_fatal(), "default ErrorStats should have no fatal");
}

// ===== ErrorSeverity Display =====

#[test]
fn test_error_severity_display_strings() {
    assert_eq!(
        format!("{}", ErrorSeverity::Warning),
        "WARNING",
        "ErrorSeverity::Warning should display as 'WARNING'"
    );
    assert_eq!(
        format!("{}", ErrorSeverity::Error),
        "ERROR",
        "ErrorSeverity::Error should display as 'ERROR'"
    );
    assert_eq!(
        format!("{}", ErrorSeverity::Critical),
        "CRITICAL",
        "ErrorSeverity::Critical should display as 'CRITICAL'"
    );
}

// ===== ErrorStats by_type merge =====

#[test]
fn test_error_stats_by_type_merge() {
    let mut a = ErrorStats::default();
    *a.by_type.entry(ErrorKind::EncodingError).or_insert(0) += 2;

    let mut b = ErrorStats::default();
    *b.by_type.entry(ErrorKind::EncodingError).or_insert(0) += 3;
    *b.by_type.entry(ErrorKind::FieldMissing).or_insert(0) += 1;

    a.merge(&b);

    assert_eq!(
        a.by_type
            .get(&ErrorKind::EncodingError)
            .copied()
            .unwrap_or(0),
        5,
        "merge 后 EncodingError 计数应为 5"
    );
    assert_eq!(
        a.by_type
            .get(&ErrorKind::FieldMissing)
            .copied()
            .unwrap_or(0),
        1,
        "merge 后 FieldMissing 计数应为 1"
    );
}

#[test]
fn test_error_stats_merge_propagates_filtered_and_records() {
    let mut a = ErrorStats {
        filtered_out: 2,
        parse_error_records: vec![ParseErrorRecord {
            line_number: 1,
            raw_truncated: "raw_a".into(),
            kind: ErrorKind::ParseFailed,
        }],
        ..Default::default()
    };

    let b = ErrorStats {
        filtered_out: 5,
        parse_error_records: vec![
            ParseErrorRecord {
                line_number: 2,
                raw_truncated: "raw_b1".into(),
                kind: ErrorKind::EncodingError,
            },
            ParseErrorRecord {
                line_number: 3,
                raw_truncated: "raw_b2".into(),
                kind: ErrorKind::FieldMissing,
            },
        ],
        ..Default::default()
    };

    a.merge(&b);

    assert_eq!(a.filtered_out, 7, "merge 后 filtered_out 应为 7");
    assert_eq!(
        a.parse_error_records.len(),
        3,
        "merge 后 parse_error_records 应有 3 条"
    );
}

#[cfg(unix)]
#[test]
fn os_error_codes_select_actionable_diagnostics() {
    use crate::infrastructure::io_diagnostic::describe;
    for (errno, id) in [
        (libc::ENOENT, "001"),
        (libc::EACCES, "002"),
        (libc::EPERM, "002"),
        (libc::EEXIST, "003"),
        (libc::ENOTDIR, "004"),
        (libc::EISDIR, "004"),
        (libc::ENAMETOOLONG, "004"),
        (libc::ELOOP, "004"),
        (libc::ENOSPC, "005"),
        (libc::EDQUOT, "006"),
        (libc::EROFS, "007"),
        (libc::EFBIG, "008"),
        (libc::EIO, "009"),
        (libc::ENXIO, "009"),
        (libc::EBUSY, "010"),
        (libc::EMFILE, "011"),
        (libc::ENFILE, "011"),
        (libc::ESTALE, "012"),
        (libc::ETIMEDOUT, "012"),
        (libc::ECONNRESET, "012"),
    ] {
        let error = std::io::Error::from_raw_os_error(errno);
        let message = describe(&error);
        assert!(message.contains(&format!("[SQLLOG-IO-{id}]")), "{message}");
        assert!(message.contains(&error.to_string()), "{message}");
    }
}

#[test]
fn parse_failure_details_have_one_budget_and_keep_unicode_intact() {
    use std::path::Path;

    let mut stats = ErrorStats::default();
    stats.record_parse_failure(Path::new("skip"), &"hidden", false);
    assert!(stats.parse_error_records.is_empty());
    stats.record_parse_failure(Path::new("first"), &"错".repeat(513), true);
    assert_eq!(
        stats.parse_error_records[0].raw_truncated,
        format!("first: {}", "错".repeat(512))
    );
    for _ in 1..ErrorStats::MAX_PARSE_RECORDS {
        stats.record_parse_failure(Path::new("second"), &"details", true);
    }
    stats.record_parse_failure(Path::new("last"), &"excess", true);
    assert_eq!(
        stats.parse_error_records.len(),
        ErrorStats::MAX_PARSE_RECORDS
    );
    assert!(
        stats
            .parse_error_records
            .last()
            .unwrap()
            .raw_truncated
            .starts_with("second:")
    );
    assert_eq!(stats.parse_errors, ErrorStats::MAX_PARSE_RECORDS + 2);
    assert_eq!(stats.total_errors, stats.parse_errors);
    assert_eq!(
        stats.count(ErrorKind::ParseFailed),
        stats.parse_errors as u64
    );
}

#[test]
fn merge_at_the_diagnostic_cap_keeps_counting_without_growing() {
    let mut stats = ErrorStats {
        parse_error_records: vec![
            ParseErrorRecord {
                line_number: 1,
                raw_truncated: String::new(),
                kind: ErrorKind::ParseFailed
            };
            ErrorStats::MAX_PARSE_RECORDS
        ],
        ..Default::default()
    };
    let mut next = ErrorStats::default();
    next.add_parse_error();
    next.parse_error_records
        .push(stats.parse_error_records[0].clone());
    stats.merge(&next);
    assert_eq!(
        stats.parse_error_records.len(),
        ErrorStats::MAX_PARSE_RECORDS
    );
    assert_eq!(stats.parse_errors, 1);
}
