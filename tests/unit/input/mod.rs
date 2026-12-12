use super::*;

#[cfg(feature = "sqllog")]
fn fixture() -> tempfile::NamedTempFile {
    use std::io::Write;
    let mut file = tempfile::NamedTempFile::new().unwrap();
    writeln!(file, "malformed record").unwrap();
    for i in 0..4096 {
        writeln!(file, "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:{i} stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT {i}. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: {i}.").unwrap();
    }
    file
}

#[test]
#[cfg(feature = "sqllog")]
fn prefetch_preserves_records_errors_and_order() {
    let file = fixture();
    let direct: Vec<_> = open_log_file(file.path())
        .unwrap()
        .map(|r| format!("{r:?}"))
        .collect();
    assert_eq!(direct.len(), 4097);
    assert!(direct[0].starts_with("Err("));
    for plain_csv in [true, false] {
        let exported: Vec<_> = export_records(file.path(), plain_csv)
            .unwrap()
            .map(|r| format!("{r:?}"))
            .collect();
        assert_eq!(direct, exported);
    }
}

#[test]
#[cfg(feature = "sqllog")]
fn dropping_early_stops_the_producer() {
    let file = fixture();
    let mut records = export_records(file.path(), false).unwrap();
    assert!(records.next().is_some());
    drop(records);
    // Removing the fixture after Drop also checks the producer released its file handle.
    file.close().unwrap();
}

#[test]
#[cfg(feature = "driver-jdbc")]
fn jdbc_driver_logs_are_adapted_to_the_shared_record_model() {
    use std::io::Write;

    let mut file = tempfile::NamedTempFile::new().unwrap();
    writeln!(
        file,
        "[INFO - 2026-09-16 17:45:19.763] tid:119 - [worker] {{ conn-3, pstmt-854 }} executeQuery(): rs-2216; [USED TIME]: 8.5ms; [EXEC_ID]: 19010657;"
    )
    .unwrap();

    let record = open_log_file(file.path()).unwrap().next().unwrap().unwrap();
    assert_eq!(record.ts, "2026-09-16 17:45:19.763");
    assert_eq!(record.tag.as_deref(), Some("execute"));
    assert_eq!(record.sess_id, "3");
    assert_eq!(record.thrd_id, "119");
    assert_eq!(record.statement, "executeQuery");
    assert_eq!(record.exec_id, 19_010_657);
    assert!((record.exectime - 8.5).abs() < f32::EPSILON);
    assert!(record.sql.contains("executeQuery"));
}

#[test]
#[cfg(feature = "driver-dm-provider")]
fn dm_provider_logs_are_adapted_to_the_shared_record_model() {
    use std::io::Write;

    let mut file = tempfile::NamedTempFile::new().unwrap();
    writeln!(
        file,
        "[SQL - 2026-09-12 08:55:30.193] tid:68 (IsBackground-True) {{ conn-2095 (sessId:281421579449976), command-4579 }} ExecuteDbDataReader(CommandBehavior) [SQL]: SELECT 1 [USED TIME]: 2ms; [EXEC_ID]: 908131301;"
    )
    .unwrap();

    let record = open_log_file(file.path()).unwrap().next().unwrap().unwrap();
    assert_eq!(record.ts, "2026-09-12 08:55:30.193");
    assert_eq!(record.tag.as_deref(), Some("execute"));
    assert_eq!(record.sess_id, "281421579449976");
    assert_eq!(record.thrd_id, "68");
    assert_eq!(record.statement, "ExecuteDbDataReader");
    assert_eq!(record.exec_id, 908_131_301);
    assert!((record.exectime - 2.0).abs() < f32::EPSILON);
    assert_eq!(record.sql, "SELECT 1");
}

#[test]
#[cfg(feature = "sqllog")]
fn blank_files_keep_the_sql_log_parser_path() {
    let file = tempfile::NamedTempFile::new().unwrap();
    assert!(open_log_file(file.path()).unwrap().next().is_none());
}

#[test]
fn format_detection_retries_interrupted_reads_and_skips_whitespace() {
    struct InterruptOnce<R>(Option<io::Error>, R);
    impl<R: Read> Read for InterruptOnce<R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if let Some(err) = self.0.take() {
                return Err(err);
            }
            self.1.read(buf)
        }
    }

    let mut input = vec![b' '; 32 * 1024];
    input.extend_from_slice(b"\n\t [INFO");
    let reader = InterruptOnce(Some(io::ErrorKind::Interrupted.into()), input.as_slice());
    assert_eq!(detect_format(reader).unwrap(), InputFormat::DriverLog);
    for data in [&b"2025"[..], &b""[..], &b" "[..]] {
        assert_eq!(
            detect_format(InterruptOnce(None, data)).unwrap(),
            InputFormat::SqlLog
        );
    }
    assert!(
        detect_format(InterruptOnce(
            Some(io::ErrorKind::BrokenPipe.into()),
            input.as_slice()
        ))
        .is_err()
    );
}

#[test]
fn parser_diagnostics_distinguish_io_from_unsupported_formats() {
    use crate::infrastructure::io_diagnostic::{MISSING, OTHER};
    let unsupported = InputParseError::Unsupported {
        format: "SQL log",
        feature: "sqllog",
    };
    assert_eq!(unsupported.log_level(), log::Level::Warn);
    assert!(unsupported.to_string().contains("sqllog"));
    let missing = io::Error::from(io::ErrorKind::NotFound);
    assert!(InputParseError::Io(missing).to_string().contains(MISSING));
    #[cfg(feature = "sqllog")]
    {
        use dm_database_parser_sqllog::ParseError;
        for err in [
            ParseError::FileNotFound {
                path: "gone".into(),
            },
            ParseError::IoError("unavailable".into()),
        ] {
            let wrapped = InputParseError::from(err);
            assert_eq!(wrapped.log_level(), log::Level::Error);
            assert!(wrapped.to_string().contains(OTHER));
        }
    }
    #[cfg(any(feature = "driver-jdbc", feature = "driver-dm-provider"))]
    {
        let err = InputParseError::from(dm_database_driver_log::ParseError::IoError(
            "missing (os error 2)".into(),
        ));
        assert_eq!(err.log_level(), log::Level::Error);
        assert!(err.to_string().contains(MISSING));
    }
}

#[test]
fn io_diagnostics_preserve_causes_and_distinguish_remedies() {
    use crate::infrastructure::io_diagnostic::{advice, describe_source};
    use io::ErrorKind as K;
    for (kind, code) in [
        (K::NotFound, 1),
        (K::PermissionDenied, 2),
        (K::AlreadyExists, 3),
        (K::InvalidFilename, 4),
        (K::StorageFull, 5),
        (K::QuotaExceeded, 6),
        (K::ReadOnlyFilesystem, 7),
        (K::FileTooLarge, 8),
        (K::ResourceBusy, 10),
        (K::TimedOut, 12),
        (K::InvalidData, 99),
    ] {
        let error = io::Error::from(kind);
        assert!(advice(&error).contains(&format!("IO-{code:03}")));
        assert!(describe_source(&error).contains(advice(&error)));
    }
    #[cfg(unix)]
    for (errno, code) in [(libc::EMFILE, 11), (libc::EIO, 9), (libc::ELOOP, 4)] {
        assert!(advice(&io::Error::from_raw_os_error(errno)).contains(&format!("IO-{code:03}")));
    }
    let error = "invalid".parse::<u32>().unwrap_err();
    assert_eq!(describe_source(&error), error.to_string());
    assert!(
        detect_format(
            std::fs::File::create(tempfile::NamedTempFile::new().unwrap().path()).unwrap()
        )
        .is_err()
    );
}

#[test]
fn prefetch_propagates_worker_panics_on_exhaustion_and_early_drop() {
    for consume in [false, true] {
        let panic = std::panic::catch_unwind(|| {
            let mut records =
                prefetch::prefetch(Box::new(std::iter::once_with(|| panic!("reader failed"))));
            if consume {
                let _ = records.next();
            }
        })
        .unwrap_err();
        assert_eq!(panic.downcast_ref::<&str>(), Some(&"reader failed"));
    }
}

#[cfg(feature = "driver-jdbc")]
#[test]
fn untimed_driver_events_are_parseable_but_have_no_stats_duration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("driver.log");
    std::fs::write(&path,"[INFO - 2026-09-16 17:45:19.763] tid:119 - [worker] { conn-3, pstmt-854 } executeQuery(): rs-2216;\n").unwrap();
    let (event, elapsed) = open_stats_file(&path).unwrap().next().unwrap().unwrap();
    assert_eq!(event.exectime.to_bits(), 0.0f32.to_bits());
    assert!(elapsed.is_none());
    assert!(super::driver_log::open(&dir.path().join("gone")).is_err());
}
#[cfg(feature = "sqllog")]
#[test]
fn sql_adapter_returns_a_path_error_for_vanished_input() {
    let dir = tempfile::tempdir().unwrap();
    assert!(sql_log::open(&dir.path().join("missing"), LogRecord::from).is_err());
}

#[test]
fn direct_read_policy_is_specific_to_plain_glibc_sql_exports() {
    assert!(prefer_direct_read(InputFormat::SqlLog, true, true));
    assert!(!prefer_direct_read(InputFormat::DriverLog, true, true));
    assert!(!prefer_direct_read(InputFormat::SqlLog, false, true));
    assert!(!prefer_direct_read(InputFormat::SqlLog, true, false));
}

#[test]
fn formatting_errors_propagate_without_appending_advice() {
    use std::fmt::{self, Write};
    struct Broken;
    impl Write for Broken {
        fn write_str(&mut self, _: &str) -> fmt::Result {
            Err(fmt::Error)
        }
    }
    let err = InputParseError::Io(io::Error::from(io::ErrorKind::PermissionDenied));
    assert!(write!(Broken, "{err}").is_err());
}

#[cfg(feature = "driver-jdbc")]
#[test]
fn driver_iterator_detects_removal_after_format_selection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("driver.log");
    std::fs::write(&path,"[INFO - 2026-09-16 17:45:19.763] tid:119 - [worker] { conn-3, pstmt-854 } executeQuery(): rs-2216;\n").unwrap();
    let parser = dm_database_driver_log::LogParserBuilder::new(&path)
        .build()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(driver_log::open_parser(&parser).is_err());
}

#[cfg(all(feature = "driver-jdbc", feature = "driver-dm-provider"))]
#[test]
fn provider_falls_back_to_connection_for_missing_session_and_object() {
    use dm_database_driver_log::{LogEvent, parse_line};
    let LogEvent::DmProvider(mut event)=parse_line("[SQL - 2026-09-12 08:55:30.193] tid:68 (IsBackground-True) { conn-2095 (sessId:281421579449976), command-4579 } ExecuteDbDataReader(CommandBehavior) [SQL]: SELECT 1 [USED TIME]: 2ms; [EXEC_ID]: 908131301;").unwrap() else {panic!("expected provider event")};
    event.session_id = None;
    event.object_id = None;
    assert_eq!(driver_log::provider_to_model(event).sess_id, "2095");
}

#[test]
fn prefetch_exhausts_full_and_partial_batches() {
    for count in [0, 1, 512, 513] {
        let records = (0..count).map(|_| Ok(crate::model::LogRecord::default()));
        assert_eq!(prefetch::prefetch(Box::new(records)).count(), count);
    }
}
