use super::*;

const VALID_RECORD: &str = "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n";

#[test]
fn scan_files_visits_records_from_every_file() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.log");
    let second = dir.path().join("second.log");
    std::fs::write(&first, VALID_RECORD).unwrap();
    std::fs::write(&second, VALID_RECORD).unwrap();

    let mut seen = 0;
    let mut stats = ErrorStats::default();
    scan_files(&[first, second], &mut |_, _, _| seen += 1, &mut stats);

    assert_eq!(seen, 2);
    assert_eq!(stats.parse_errors, 0);
    assert_eq!(stats.total_errors, 0);
}

#[test]
fn scan_files_skips_unopenable_file_and_continues() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.log");
    let valid = dir.path().join("valid.log");
    std::fs::write(&valid, VALID_RECORD).unwrap();

    let mut seen = 0;
    let mut stats = ErrorStats::default();
    scan_files(&[missing, valid], &mut |_, _, _| seen += 1, &mut stats);

    assert_eq!(seen, 1, "a bad file must not hide records in later files");
    assert_eq!(stats.parse_errors, 1);
    assert_eq!(stats.total_errors, 1);
}

#[test]
fn scan_files_skips_malformed_record_and_continues() {
    let dir = tempfile::tempdir().unwrap();
    let mixed = dir.path().join("mixed.log");
    std::fs::write(&mixed, format!("not a DM SQL log record\n{VALID_RECORD}")).unwrap();

    let mut seen = 0;
    let mut stats = ErrorStats::default();
    crate::logging::tests::ensure_test_logger();
    scan_files(
        &[dir.path().join("missing.log"), mixed],
        &mut |_, _, _| seen += 1,
        &mut stats,
    );

    assert_eq!(seen, 1, "valid records after a malformed one must survive");
    assert_eq!(stats.parse_errors, 2);
    assert_eq!(stats.total_errors, 2);
}

#[test]
fn scan_files_keeps_source_timings_in_microseconds() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("timings.log");
    let elapsed = [
        "50(us)",
        "16777217(us)",
        "0.1235(ms)",
        "0(ms)",
        "-1(ms)",
        "3(s)",
        "1e308(ms)",
        "1e307(us)",
    ];
    let mut log = elapsed
        .iter()
        .map(|value| VALID_RECORD.replace("1(ms)", value))
        .collect::<String>();
    log.push_str(&VALID_RECORD.replace("EXECTIME: 1(ms) ", ""));
    std::fs::write(&path, log).unwrap();
    let mut timings = Vec::new();
    let mut stats = ErrorStats::default();
    scan_files(&[path], &mut |_, _, us| timings.push(us), &mut stats);
    assert_eq!(stats.parse_errors, 0);
    assert_eq!(
        timings,
        [
            Some(50.0),
            Some(16_777_217.0),
            Some(123.5),
            Some(0.0),
            None,
            None,
            None,
            None,
            None
        ]
    );
}
