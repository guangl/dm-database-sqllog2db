use super::support::{include_user, make_run_config, run_export, write_test_log};
use dm_database_sqllog2db::pipeline::FiltersFeature;
use dm_database_sqllog2db::pipeline::filters::types::{ExcludeFilters, IncludeFilters};

#[test]
fn test_handle_run_with_filters_builds_pipeline() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("data.log"), 20);
    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&[&log_dir], &csv_file);
    // Enable a record-level filter — exercises build_pipeline and FilterProcessor
    cfg.filter = Some(include_user("TESTUSER"));
    run_export(&cfg);
    // include.users = ["TESTUSER"]，全部 20 条匹配 → header + 20 = 21 行
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        21,
        "expected header + 20 matching records"
    );
}

#[test]
fn test_handle_run_with_transaction_filters_prescans() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("data.log"), 30);
    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&[&log_dir], &csv_file);
    // exec_ids filter triggers transaction pre-scan path
    cfg.filter = Some(FiltersFeature {
        exclude: ExcludeFilters::default(),
        include: IncludeFilters {
            exec_ids: Some([0_i64, 1, 2].into_iter().collect()),
            ..Default::default()
        },
    });
    run_export(&cfg);
    // exec_ids = [0, 1, 2]，30 条记录中匹配 3 条 → header + 3 = 4 行
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        4,
        "expected header + 3 records matching exec_ids [0,1,2]"
    );
}

#[test]
fn test_handle_run_with_min_runtime_filter() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("data.log"), 20);
    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&[&log_dir], &csv_file);
    // min_runtime filter — exercises the record-level runtime check
    cfg.filter = Some(FiltersFeature {
        exclude: ExcludeFilters::default(),
        include: IncludeFilters {
            min_runtime_ms: Some(1.0),
            ..Default::default()
        },
    });
    run_export(&cfg);
    // EXECTIME = (i*13)%1000：i=0 时为 0ms（被过滤），其余 19 条 ≥ 13ms
    // → header + 19 = 20 行
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        20,
        "expected header + 19 records with EXECTIME >= 1ms"
    );
}

#[test]
fn test_e2e_filter_pipeline() {
    // Arrange: 10 条 user=TESTUSER 记录
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 10);

    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&[&log_dir], &csv_file);
    // 配置 include.users = ["TESTUSER"]，全部 10 条应通过过滤
    cfg.filter = Some(include_user("TESTUSER"));

    // Act
    run_export(&cfg);

    // Assert: header + 10 条数据行 = 11 行
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        11,
        "expected header + 10 data rows"
    );

    // 追加一个包含 user=OTHER 的第二个日志文件
    let log_dir2 = dir.path().join("logs2");
    std::fs::create_dir_all(&log_dir2).unwrap();
    {
        use std::fmt::Write as _;
        let mut buf = String::with_capacity(5 * 180);
        for i in 100..105usize {
            writeln!(
                buf,
                "2025-01-15 10:30:28.001 (EP[0] sess:0x{i:04x} user:OTHER trxid:{i} stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT * FROM t WHERE id={i}. EXECTIME: 0(ms) ROWCOUNT: 1(rows) EXEC_ID: {i}.",
            )
            .unwrap();
        }
        std::fs::write(log_dir2.join("other.log"), buf).unwrap();
    }
    let csv_file2 = dir.path().join("out2.csv");
    let mut cfg2 = make_run_config(&[&log_dir2], &csv_file2);
    cfg2.filter = Some(include_user("TESTUSER"));
    run_export(&cfg2);
    let content2 = std::fs::read_to_string(&csv_file2).unwrap();
    // OTHER 全被过滤，只有 header
    assert_eq!(
        content2.lines().count(),
        1,
        "expected only header row when all records filtered out"
    );
}

#[test]
fn test_boundary_empty_log_file() {
    // Arrange: 0 字节 empty.log
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::write(log_dir.join("empty.log"), b"").unwrap();

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log_dir], &csv_file);

    // Act
    run_export(&cfg);

    // Assert: CSV 文件存在且只有 header（1 行）
    assert!(
        csv_file.exists(),
        "CSV file should exist even for empty input"
    );
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        1,
        "expected only header row for empty log"
    );
}

#[test]
fn test_boundary_all_filtered() {
    // Arrange: 5 条 user=TESTUSER 记录，但过滤器 include.users=["NONEXISTENT"]
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("test.log"), 5);

    let csv_file = dir.path().join("out.csv");
    let mut cfg = make_run_config(&[&log_dir], &csv_file);
    cfg.filter = Some(include_user("NONEXISTENT"));

    // Act
    run_export(&cfg);

    // Assert: CSV 只有 header（全部记录被过滤）
    let content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        content.lines().count(),
        1,
        "expected only header row when all records filtered"
    );
}

#[test]
fn test_boundary_malformed_line() {
    use std::fmt::Write as FmtWrite;

    // Arrange: 1 条无效行（文件开头）+ 4 条正常行 = 4 条正常记录
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();

    // 无效行放在文件开头：解析器会把它作为第一条记录处理 → 解析失败 → 跳过
    // 后续 4 条正常行继续被导出，验证不 panic 且正常行全部处理
    let mut content = String::from("not a DM SQL log record\n");
    for i in 0..4usize {
        writeln!(
            content,
            "2025-01-15 10:30:28.001 (EP[0] sess:0x{i:04x} user:TESTUSER trxid:{i} stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT * FROM t WHERE id={i}. EXECTIME: 0(ms) ROWCOUNT: 1(rows) EXEC_ID: {i}."
        )
        .unwrap();
    }
    std::fs::write(log_dir.join("mixed.log"), content).unwrap();

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log_dir], &csv_file);

    // Act
    let stats = run_export(&cfg);
    assert_eq!(stats.parse_errors, 1);

    // Assert: 无效行被跳过，4 条正常记录导出 → header + 4 data = 5 行
    let csv_content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        csv_content.lines().count(),
        5,
        "expected header + 4 data rows (malformed line skipped)"
    );
}

#[test]
fn test_boundary_long_sql() {
    // Arrange: 1 条超长 SQL 记录（SQL 字段 1MB），保持完整达梦日志格式
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();

    let huge_sql = "X".repeat(1_048_576);
    let log_line = format!(
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:TESTUSER trxid:1 stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT FROM t WHERE c='{huge_sql}'. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n"
    );
    std::fs::write(log_dir.join("long.log"), log_line).unwrap();

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log_dir], &csv_file);

    // Act: 不应 panic，不应 OOM
    run_export(&cfg);

    // Assert: 1 条记录正常导出 → header + 1 data = 2 行
    let csv_content = std::fs::read_to_string(&csv_file).unwrap();
    assert_eq!(
        csv_content.lines().count(),
        2,
        "expected header + 1 data row for long SQL"
    );
}
