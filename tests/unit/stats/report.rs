use super::*;

#[test]
fn brief_collapses_whitespace_and_truncates_at_unicode_boundaries() {
    assert_eq!(brief(" \n\t "), "");
    assert_eq!(
        brief("  SELECT \t *\nFROM\u{3000}表   "),
        "SELECT * FROM 表"
    );
    let full = "表".repeat(80);
    assert_eq!(brief(&full), full);
    assert_eq!(
        brief(&format!("{full}列")),
        format!("{}...", "表".repeat(77))
    );
}

#[test]
fn durations_distinguish_missing_values_from_zero_and_preserve_microseconds() {
    assert_eq!(optional_ms(None), "-");
    assert_eq!(optional_ms(Some(0.0)), "0");
    assert_eq!(display_ms(2.0_f32), "2");
    assert_eq!(display_ms(0.001), "0.001");
    assert_eq!(display_ms(3.45), "3.450");
}

#[test]
fn report_propagates_write_failures_in_each_section() {
    use crate::model::LogRecord;
    use crate::stats::{aggregate::StatsAccumulator, config::StatsConfig};
    use std::fmt::Write;

    struct Limited(usize);
    impl fmt::Write for Limited {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            self.0 = self.0.checked_sub(s.len()).ok_or(fmt::Error)?;
            Ok(())
        }
    }

    let mut accumulator = StatsAccumulator::for_report(
        StatsConfig {
            top: Some(1),
            ..StatsConfig::default()
        },
        true,
    );
    let record = LogRecord {
        tag: Some("ORA".into()),
        sql: "SELECT 1".into(),
        sess_id: "session".into(),
        ..LogRecord::default()
    };
    for _ in 0..=EXACT_LIMIT {
        accumulator.update_from(&record, Some(0), Some(1.0));
    }
    accumulator.update_from(&record, Some(0), None);
    let mut report = Report {
        results: accumulator.finish(),
        files: vec!["input.log".into()],
        opened: 1,
        parse_errors: 0,
        options: ReportOptions {
            verbose: true,
            ..ReportOptions::default()
        },
    };
    for (rank_by, min_calls) in [
        (RankBy::Count, 1),
        (RankBy::TotalTime, 1),
        (RankBy::Count, u64::MAX),
    ] {
        report.options.rank_by = rank_by;
        report.options.min_calls = min_calls;
        let rendered = report.to_string();
        if min_calls == 1 {
            assert!(rendered.contains("sess_id=session"));
            assert!(rendered.contains("近似 P95"));
            assert!(rendered.contains("耗时统计已跳过 1 条"));
        }
        // Fail at every byte limit, including writes after the last data row.
        for limit in 0..rendered.len() {
            assert!(
                write!(Limited(limit), "{report}").is_err(),
                "{rank_by:?}, limit {limit}"
            );
        }
        write!(Limited(rendered.len()), "{report}").unwrap();
    }
}

#[test]
fn total_time_with_zero_duration_and_no_source_is_finite() {
    use crate::stats::{aggregate::StatsAccumulator, config::StatsConfig};
    let mut accumulator = StatsAccumulator::for_report(StatsConfig::default(), true);
    let record = crate::model::LogRecord {
        tag: Some("ORA".into()),
        sql: "SELECT 0".into(),
        ..crate::model::LogRecord::default()
    };
    accumulator.update_from(&record, None, Some(0.0));
    let rendered = Report {
        results: accumulator.finish(),
        files: vec![],
        opened: 0,
        parse_errors: 0,
        options: ReportOptions {
            rank_by: RankBy::TotalTime,
            ..ReportOptions::default()
        },
    }
    .to_string();
    assert!(rendered.contains("Slow SQL") && rendered.contains("0.00"));
    assert!(!rendered.contains("NaN") && !rendered.contains("sess_id="));
}
