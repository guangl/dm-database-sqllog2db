use super::support::cli;

#[test]
fn stats_ranks_normalized_sql_by_total_time_within_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let record = |time: &str, tag: &str, sql: &str, duration: &str| {
        format!(
            "2025-01-15 10:30:{time} (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [{tag}] {sql}. EXECTIME: {duration} ROWCOUNT: 1(rows) EXEC_ID: 1.\n"
        )
    };
    std::fs::write(
        dir.path().join("first.log"),
        [
            record("27.999", "ORA", ": SELECT outside_window", "80(ms)"),
            record("28.000", "ORA", ": SELECT 1 FROM orders", "750(us)"),
            record("28.010", "ORA", ": SELECT slowest", "1(ms)"),
            record("28.020", "ORA", ": SELECT frequent", "125(us)"),
            record("28.030", "SEL", "SELECT other_tag", "90(ms)"),
        ]
        .concat(),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("second.log"),
        [
            record("28.040", "ORA", ": SELECT frequent", "125(us)"),
            record("28.050", "ORA", ": SELECT frequent", "125(us)"),
            record("28.999", "ORA", ": SELECT 2 FROM orders", "750(us)"),
        ]
        .concat(),
    )
    .unwrap();

    let report = |rank_args: &[&str]| {
        let output = cli()
            .current_dir(dir.path())
            .args(["stats", "first.log", "second.log", "--top", "1"])
            .args([
                "--from",
                "2025-01-15 10:30:28",
                "--to",
                "2025-01-15 10:30:28",
            ])
            .args(rank_args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };

    let counts = report(&[]);
    assert_eq!(counts, report(&["--rank-by", "count"]));
    let (frequent, p95) = counts.split_once("===== P95 SQL").unwrap();
    assert!(frequent.contains("===== Frequent SQL"));
    assert!(frequent.contains("SELECT frequent"), "{frequent}");
    assert!(p95.contains("SELECT slowest"), "{p95}");
    assert!(!counts.contains("===== Slow SQL"));

    let totals = report(&["--rank-by", "total-time"]);
    let (slow, aggregate) = totals.split_once("===== Total SQL time").unwrap();
    assert!(slow.contains("===== Slow SQL (top 1) ====="));
    assert!(slow.contains("SELECT slowest"), "{slow}");
    assert!(!totals.contains("===== Frequent SQL") && !totals.contains("===== P95 SQL"));
    let mut lines = aggregate
        .lines()
        .skip(1)
        .filter(|line| !line.trim().is_empty());
    let columns: Vec<_> = lines.next().unwrap().split_whitespace().collect();
    assert_eq!(
        columns,
        [
            "total_ms", "pct_time", "count", "avg_ms", "max_ms", "p95_ms", "SQL"
        ]
    );
    let row = lines.next().unwrap();
    let metrics: Vec<_> = row.split_whitespace().take(6).collect();
    // All three matched patterns contribute 2.875 ms, including the two outside the top 1.
    assert_eq!(metrics, ["1.500", "52.17", "2", "0.750", "0.750", "0.750"]);
    assert!(row.contains("SELECT ? FROM orders"), "{row}");
    assert!(lines.next().is_none(), "{aggregate}");
    let filtered = report(&["--rank-by", "total-time", "--min-calls", "2"]);
    let (slow, aggregate) = filtered.split_once("===== Total SQL time").unwrap();
    assert!(slow.contains("SELECT slowest"), "{slow}");
    let winner = aggregate
        .lines()
        .find(|line| line.contains("SELECT ? FROM orders"))
        .unwrap();
    assert_eq!(winner.split_whitespace().nth(1), Some("52.17"));
}

#[test]
fn stats_p95_distinguishes_one_spike_from_tail_latency() {
    let dir = tempfile::tempdir().unwrap();
    let record = |sql: &str, duration: &str| {
        format!(
            "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : {sql}.{duration} ROWCOUNT: 1(rows) EXEC_ID: 1.\n"
        )
    };
    let quick = record("SELECT 1 FROM occasional_spike", " EXECTIME: 1(ms)");
    let mut first = quick.repeat(10);
    first.push_str(&record("SELECT 1 FROM 订单", " EXECTIME: 4(ms)"));
    first.push_str(&record("SELECT z_peer", " EXECTIME: 4(ms)"));
    first.push_str(&record("SELECT unmeasured", ""));
    std::fs::write(dir.path().join("first.log"), first).unwrap();
    let mut second = quick.repeat(9);
    for (sql, duration) in [
        ("SELECT 2 FROM occasional_spike", " EXECTIME: 100(ms)"),
        ("SELECT 2 FROM 订单", ""),
        ("SELECT 3 FROM 订单", " EXECTIME: -1(ms)"),
        ("SELECT a_peer", " EXECTIME: 4(ms)"),
        ("SELECT no_delay", " EXECTIME: 0(ms)"),
    ] {
        second.push_str(&record(sql, duration));
    }
    std::fs::write(dir.path().join("second.log"), second).unwrap();

    let invoke = |rank_args: &[&str]| {
        cli()
            .current_dir(dir.path())
            .args(["stats", "first.log", "second.log"])
            .args(rank_args)
            .output()
            .unwrap()
    };
    let report = |rank_args: &[&str]| {
        let output = invoke(rank_args);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let default = report(&[]);
    let (counts, p95) = default.split_once("===== P95 SQL").unwrap();
    let header = ["count", "p95_ms", "timed_count", "avg_ms", "max_ms", "SQL"];
    for table in [counts, p95] {
        let columns = table.lines().find(|line| line.contains("avg_ms")).unwrap();
        assert_eq!(columns.split_whitespace().collect::<Vec<_>>(), header);
    }
    let unmeasured = counts
        .lines()
        .find(|line| line.contains("SELECT unmeasured"))
        .unwrap();
    assert_eq!(
        unmeasured.split_whitespace().take(5).collect::<Vec<_>>(),
        ["1", "-", "0", "-", "-"]
    );

    let p95_only = report(&["--rank-by", "p95"]);
    assert!(p95_only.contains("===== P95 SQL"));
    assert!(!p95_only.contains("===== Frequent SQL") && !p95_only.contains("===== Slow SQL"));
    let mut rows = p95.lines().filter(|line| line.contains("SELECT "));
    let p95_only_rows: Vec<_> = p95_only
        .lines()
        .filter(|line| line.contains("SELECT "))
        .collect();
    assert_eq!(p95_only_rows, rows.clone().collect::<Vec<_>>());
    for (sql, metrics) in [
        ("SELECT ? FROM 订单", ["3", "4", "1", "4", "4"]),
        ("SELECT a_peer", ["1", "4", "1", "4", "4"]),
        ("SELECT z_peer", ["1", "4", "1", "4", "4"]),
        (
            "SELECT ? FROM occasional_spike",
            ["20", "1", "20", "5.950", "100"],
        ),
        ("SELECT no_delay", ["1", "0", "1", "0", "0"]),
    ] {
        let row = rows.next().unwrap();
        assert!(row.contains(sql), "{row}");
        assert_eq!(row.split_whitespace().take(5).collect::<Vec<_>>(), metrics);
        let frequent_row = counts.lines().find(|line| line.contains(sql)).unwrap();
        assert_eq!(
            frequent_row.split_whitespace().take(5).collect::<Vec<_>>(),
            metrics
        );
    }
    assert!(rows.next().is_none(), "{p95}");

    let repeated = report(&["--rank-by", "p95", "--min-calls", "3"]);
    let mut rows = repeated.lines().filter(|line| line.contains("SELECT "));
    assert!(rows.next().unwrap().contains("SELECT ? FROM 订单"));
    assert!(
        rows.next()
            .unwrap()
            .contains("SELECT ? FROM occasional_spike")
    );
    assert!(rows.next().is_none(), "{repeated}");
    let empty = report(&["--rank-by", "p95", "--min-calls", "21"]);
    assert!(
        !empty.contains("SELECT ") && empty.contains("21"),
        "{empty}"
    );
    let invalid = invoke(&["--rank-by", "p95", "--min-calls", "0"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("--min-calls"));
}

#[test]
fn stats_total_time_orders_decimal_ties_and_skips_invalid_durations() {
    use std::fmt::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let mut input = String::new();
    for (sql, duration) in [
        ("c", " EXECTIME: 150(us)"),
        ("b", " EXECTIME: 0.150(ms)"),
        ("a", " EXECTIME: 50(us)"),
        ("a", " EXECTIME: 50(us)"),
        ("a", " EXECTIME: 50(us)"),
        ("b", " EXECTIME: -50(us)"),
        ("a", ""),
    ] {
        writeln!(input, "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT {sql}.{duration} ROWCOUNT: 1(rows) EXEC_ID: 1.").unwrap();
    }
    std::fs::write(dir.path().join("ties.log"), input).unwrap();
    let output = cli()
        .current_dir(dir.path())
        .args(["stats", "ties.log", "--rank-by", "total-time", "--top", "3"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let report = String::from_utf8(output.stdout).unwrap();
    let (_, table) = report.split_once("===== Total SQL time").unwrap();
    let mut rows = table.lines().filter(|line| line.contains("SELECT "));
    for (sql, count) in [("a", "3"), ("b", "1"), ("c", "1")] {
        let row = rows.next().unwrap();
        assert!(row.contains(&format!("SELECT {sql}")), "{row}");
        assert_eq!(
            row.split_whitespace().take(3).collect::<Vec<_>>(),
            ["0.150", "33.33", count]
        );
    }
    assert!(rows.next().is_none());
    assert!(
        report
            .lines()
            .any(|line| line.contains("跳过") && line.contains("2 条")),
        "{report}"
    );
}

#[test]
fn stats_total_time_with_zero_or_no_matches() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("zero.log"),
        "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT zero. EXECTIME: 0(ms) ROWCOUNT: 0(rows) EXEC_ID: 1.\n",
    )
    .unwrap();
    let report = |range: &[&str]| {
        let output = cli()
            .current_dir(dir.path())
            .args(["stats", "zero.log", "--rank-by", "total-time"])
            .args(range)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let zero = report(&[]);
    let (_, table) = zero.split_once("===== Total SQL time").unwrap();
    let row = table
        .lines()
        .find(|line| line.contains("SELECT zero"))
        .unwrap();
    assert_eq!(
        row.split_whitespace().take(6).collect::<Vec<_>>(),
        ["0", "0.00", "1", "0", "0", "0"]
    );
    let empty = report(&["--from", "2099-01-01"]);
    assert_eq!(
        empty.trim(),
        "已打开 1 个文件，有 1 条 [ORA] 记录，均在所选时间范围之外。"
    );
}
