use super::super::Exporter;
use super::CsvExporter;
use super::Projection;
use super::row::write_csv_escaped;
use crate::input::open_log_file;
use crate::model::LogRecord;
use crate::pipeline::OutputField;

fn parse_records(path: &std::path::Path) -> Vec<LogRecord> {
    open_log_file(path)
        .unwrap()
        .filter_map(std::result::Result::ok)
        .collect()
}

fn write_test_log(path: &std::path::Path, count: usize) {
    use std::fmt::Write as _;
    let mut buf = String::with_capacity(count * 170);
    for i in 0..count {
        writeln!(
            buf,
            "2025-01-15 10:30:28.001 (EP[0] sess:0x{i:04x} user:TESTUSER trxid:{i} stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT * FROM t WHERE id={i}. EXECTIME: {exec}(ms) ROWCOUNT: {rows}(rows) EXEC_ID: {i}.",
            exec = (i * 13) % 1000,
            rows = i % 100,
        ).unwrap();
    }
    std::fs::write(path, buf).unwrap();
}

#[test]
fn test_csv_basic_export() {
    let dir = tempfile::TempDir::new().unwrap();
    let logfile = dir.path().join("test.log");
    let outfile = dir.path().join("out.csv");
    write_test_log(&logfile, 5);

    let records = parse_records(&logfile);
    assert_ne!(records, vec![]);

    let mut exporter = CsvExporter::new(&outfile);
    exporter.initialize().unwrap();
    for r in &records {
        exporter.export_one_normalized(r, None).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&outfile).unwrap();
    assert!(content.starts_with("ts,ep,"));
    assert!(content.contains("normalized_sql"));
    // Should have header + 5 data rows
    assert_eq!(content.lines().count(), 6);
}

#[test]
fn test_csv_no_normalize() {
    let dir = tempfile::TempDir::new().unwrap();
    let logfile = dir.path().join("test.log");
    let outfile = dir.path().join("out.csv");
    write_test_log(&logfile, 2);

    let records = parse_records(&logfile);

    let mut exporter = CsvExporter::new(&outfile);
    exporter.projection = Projection::from_config(None, false);
    exporter.initialize().unwrap();
    for r in &records {
        exporter.export_one_normalized(r, None).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&outfile).unwrap();
    assert!(!content.contains("normalized_sql"));
}

#[test]
fn test_csv_export_with_normalized() {
    let dir = tempfile::TempDir::new().unwrap();
    let logfile = dir.path().join("test.log");
    let outfile = dir.path().join("out.csv");
    write_test_log(&logfile, 3);

    let records = parse_records(&logfile);

    let mut exporter = CsvExporter::new(&outfile);
    exporter.initialize().unwrap();
    for (i, r) in records.iter().enumerate() {
        let ns = format!("SELECT * FROM t WHERE id=?_{i}");
        exporter.export_one_normalized(r, Some(&ns)).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&outfile).unwrap();
    assert!(content.contains("SELECT * FROM t WHERE id=?_0"));
}

#[test]
fn append_to_legacy_header_leaves_file_intact() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.csv");
    let legacy = crate::pipeline::FIELD_NAMES[..15].join(",") + "\n";
    std::fs::write(&path, &legacy).unwrap();
    let mut exporter = CsvExporter::new(&path);
    exporter.write_mode = super::WriteMode::Append;
    assert!(
        exporter
            .initialize()
            .unwrap_err()
            .to_string()
            .contains("existing CSV header")
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), legacy);
}

#[test]
fn test_csv_append_mode() {
    let dir = tempfile::TempDir::new().unwrap();
    let logfile = dir.path().join("test.log");
    let outfile = dir.path().join("out.csv");
    write_test_log(&logfile, 2);

    let records = parse_records(&logfile);

    // First write
    {
        let mut exporter = CsvExporter::from_config(&crate::config::CsvExporterConfig {
            file: outfile.to_string_lossy().into(),
            overwrite: true,
            append: false,
            ..crate::config::CsvExporterConfig::default()
        });
        exporter.initialize().unwrap();
        for r in &records {
            exporter.export_one_normalized(r, None).unwrap();
        }
        exporter.finalize().unwrap();
    }
    let first_count = std::fs::read_to_string(&outfile).unwrap().lines().count();

    // Append second write
    {
        let mut exporter = CsvExporter::from_config(&crate::config::CsvExporterConfig {
            file: outfile.to_string_lossy().into(),
            overwrite: false,
            append: true,
            ..crate::config::CsvExporterConfig::default()
        });
        exporter.initialize().unwrap();
        for r in &records {
            exporter.export_one_normalized(r, None).unwrap();
        }
        exporter.finalize().unwrap();
    }
    let second_count = std::fs::read_to_string(&outfile).unwrap().lines().count();
    // append mode must add only data rows (no second header): first_count + records written
    assert_eq!(
        second_count,
        first_count + records.len(),
        "append mode must add only data rows, not a second header"
    );
}

#[test]
fn test_csv_empty_export_is_noop() {
    let dir = tempfile::TempDir::new().unwrap();
    let outfile = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&outfile);
    exporter.initialize().unwrap();
    exporter.finalize().unwrap();
    // Only header
    let content = std::fs::read_to_string(&outfile).unwrap();
    assert_eq!(content.lines().count(), 1);
}

#[test]
fn test_csv_debug_format() {
    let dir = tempfile::TempDir::new().unwrap();
    let exporter = CsvExporter::new(dir.path().join("debug.csv"));
    let s = format!("{exporter:?}");
    assert!(s.contains("CsvExporter"));
}

#[test]
fn test_csv_export_method() {
    let dir = tempfile::TempDir::new().unwrap();
    let logfile = dir.path().join("test.log");
    let outfile = dir.path().join("out.csv");
    write_test_log(&logfile, 3);

    let records = parse_records(&logfile);

    let mut exporter = CsvExporter::new(&outfile);
    exporter.initialize().unwrap();
    for r in &records {
        // Use export() directly instead of export_one_normalized
        exporter.export(r).unwrap();
    }
    exporter.finalize().unwrap();

    let lines = std::fs::read_to_string(&outfile).unwrap().lines().count();
    assert_eq!(lines, records.len() + 1); // data + header
}

#[test]
fn test_csv_stats_snapshot() {
    let dir = tempfile::TempDir::new().unwrap();
    let logfile = dir.path().join("test.log");
    let outfile = dir.path().join("out.csv");
    write_test_log(&logfile, 5);

    let records = parse_records(&logfile);

    let mut exporter = CsvExporter::new(&outfile);
    exporter.initialize().unwrap();
    for r in &records {
        exporter.export(r).unwrap();
    }
    let snap = exporter.stats_snapshot().unwrap();
    assert_eq!(snap.exported, 5);
    exporter.finalize().unwrap();
}

#[test]
fn test_write_csv_escaped_with_quotes() {
    // write_csv_escaped handles '"' characters by doubling them
    let mut buf = Vec::new();
    write_csv_escaped(&mut buf, b"say \"hello\"");
    assert_eq!(buf, b"say \"\"hello\"\"");
}

#[test]
fn test_write_csv_escaped_no_quotes() {
    let mut buf = Vec::new();
    write_csv_escaped(&mut buf, b"no quotes here");
    assert_eq!(buf, b"no quotes here");
}

#[test]
fn test_csv_from_config() {
    use crate::config;
    let dir = tempfile::TempDir::new().unwrap();
    let cfg = config::CsvExporterConfig {
        file: dir.path().join("cfg.csv").to_string_lossy().into_owned(),
        overwrite: true,
        append: false,
        ..config::CsvExporterConfig::default()
    };
    let exporter = CsvExporter::from_config(&cfg);
    let s = format!("{exporter:?}");
    assert!(s.contains("CsvExporter"));
    // 验证 from_config 正确映射 include_performance_metrics 字段
    assert_eq!(
        exporter.include_performance_metrics, cfg.include_performance_metrics,
        "from_config must map include_performance_metrics correctly"
    );
}

#[test]
fn test_csv_header_field_order() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&path);
    exporter.projection = Projection::new(vec![OutputField::Sql, OutputField::Username], true);
    exporter.initialize().unwrap();
    exporter.finalize().unwrap();
    let content = std::fs::read_to_string(&path).unwrap();
    let header_line = content.lines().next().unwrap();
    assert_eq!(header_line, "sql,username");
}

#[test]
fn test_csv_header_full_order() {
    use crate::pipeline::FIELD_NAMES;
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&path);
    exporter.initialize().unwrap();
    exporter.finalize().unwrap();
    let content = std::fs::read_to_string(&path).unwrap();
    let header_line = content.lines().next().unwrap();
    let expected: Vec<&str> = FIELD_NAMES.to_vec();
    assert_eq!(header_line, expected.join(","));
}

#[test]
fn test_csv_header_no_normalized_sql_when_normalize_false() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&path);
    exporter.projection = Projection::from_config(None, false);
    exporter.initialize().unwrap();
    exporter.finalize().unwrap();
    let content = std::fs::read_to_string(&path).unwrap();
    let header_line = content.lines().next().unwrap();
    assert!(!header_line.contains("normalized_sql"));
    assert!(header_line.contains("sql")); // idx=10 的 "sql" 字段仍存在
}

#[test]
fn test_csv_field_order() {
    let dir = tempfile::TempDir::new().unwrap();
    let log = dir.path().join("t.log");
    std::fs::write(
        &log,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:testuser trxid:1 stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    )
    .unwrap();

    let out = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&out);
    exporter.projection = Projection::new(vec![OutputField::Sql, OutputField::Username], false);
    exporter.initialize().unwrap();

    for record in parse_records(&log) {
        exporter.export(&record).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    let mut lines = content.lines();
    let header = lines.next().unwrap();
    let data = lines.next().unwrap();

    assert_eq!(header, "sql,username");
    // 数据行第一列是 sql 内容（含引号），第二列是 username=testuser
    assert!(data.ends_with(",testuser"), "data line: {data}");
}

#[test]
fn test_csv_field_order_normalized_sql_skipped_when_normalize_false() {
    let dir = tempfile::TempDir::new().unwrap();
    let log = dir.path().join("t.log");
    std::fs::write(
        &log,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    )
    .unwrap();

    let out = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&out);
    exporter.projection =
        Projection::new(vec![OutputField::Sql, OutputField::NormalizedSql], false);
    exporter.initialize().unwrap();

    for record in parse_records(&log) {
        exporter.export(&record).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    let header = content.lines().next().unwrap();
    // normalize=false 时 normalized_sql 不出现在 header 中
    assert!(!header.contains("normalized_sql"), "header: {header}");
}

#[test]
fn test_csv_reserve_boundary_short_sql() {
    // 回归：极短 SQL（10 字节级）触发 reserve 路径，输出格式必须完整
    let dir = tempfile::TempDir::new().unwrap();
    let log = dir.path().join("short.log");
    std::fs::write(
        &log,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    ).unwrap();

    let out = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&out);
    exporter.initialize().unwrap();

    for record in parse_records(&log) {
        exporter.export(&record).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    // header + 1 data row
    assert_eq!(content.lines().count(), 2);
    let data = content.lines().nth(1).unwrap();
    assert!(data.contains("\"SELECT 1"), "data row: {data}");
}

#[test]
fn test_csv_reserve_boundary_long_sql() {
    // 回归：长 SQL（>2KB）触发 reserve 扩容路径，line_buf 容量正确扩展
    let dir = tempfile::TempDir::new().unwrap();
    let log = dir.path().join("long.log");
    let big_sql = "x".repeat(4096);
    let line = format!(
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT '{big_sql}'. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n"
    );
    std::fs::write(&log, &line).unwrap();

    let out = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&out);
    exporter.initialize().unwrap();

    for record in parse_records(&log) {
        exporter.export(&record).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    assert_eq!(content.lines().count(), 2);
    // 长 SQL 在数据行内完整存在
    assert!(content.contains(&big_sql), "long SQL missing from output");
}

#[test]
fn test_csv_header_skips_pm_when_disabled() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&path);
    exporter.include_performance_metrics = false;
    exporter.initialize().unwrap();
    exporter.finalize().unwrap();
    let content = std::fs::read_to_string(&path).unwrap();
    let header = content.lines().next().unwrap();
    assert!(!header.contains("exec_time_ms"), "header: {header}");
    assert!(!header.contains("row_count"), "header: {header}");
    assert!(!header.contains("exec_id"), "header: {header}");
    assert!(header.contains("sql"), "sql column should remain");
}

#[test]
fn test_csv_data_row_skips_pm_when_disabled() {
    let dir = tempfile::TempDir::new().unwrap();
    let logfile = dir.path().join("test.log");
    let outfile = dir.path().join("out.csv");
    write_test_log(&logfile, 3);

    let records = parse_records(&logfile);

    let mut exporter = CsvExporter::new(&outfile);
    exporter.include_performance_metrics = false;
    exporter.initialize().unwrap();
    for r in &records {
        exporter.export(r).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&outfile).unwrap();
    let header = content.lines().next().unwrap();
    // 验证 header 中不含性能指标列（关闭后应被排除）
    assert!(
        !header.contains("exec_time_ms"),
        "exec_time_ms should be absent: {header}"
    );
    assert!(
        !header.contains("row_count"),
        "row_count should be absent: {header}"
    );
    assert!(
        !header.contains("exec_id"),
        "exec_id should be absent: {header}"
    );
    // sql 列应保留
    assert!(header.contains("sql"), "sql column should remain: {header}");
    // header 列数通过 header 分割验证（header 本身不含 SQL 数据，不含带引号的逗号）
    let header_cols = header.split(',').count();
    assert_eq!(header_cols, 12, "header col count: {header}");
}

#[test]
fn test_csv_default_include_pm_true_keeps_existing_behavior() {
    // 默认（include_performance_metrics=true）输出与历史行为一致
    let dir = tempfile::TempDir::new().unwrap();
    let logfile = dir.path().join("test.log");
    let outfile = dir.path().join("out.csv");
    write_test_log(&logfile, 2);

    let records = parse_records(&logfile);

    let mut exporter = CsvExporter::new(&outfile);
    // 不显式设置 include_performance_metrics，应为默认 true
    exporter.initialize().unwrap();
    for r in &records {
        exporter.export(r).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&outfile).unwrap();
    let header = content.lines().next().unwrap();
    assert!(header.contains("exec_time_ms"));
    assert!(header.contains("row_count"));
    assert!(header.contains("exec_id"));
}

// ---- 新增覆盖测试（Plan 02 Task 1）----

#[test]
fn test_csv_all_zero_metrics_outputs_empty_columns() {
    let dir = tempfile::TempDir::new().unwrap();
    let log = dir.path().join("zero.log");
    // EXECTIME: 0(ms) ROWCOUNT: 0(rows) EXEC_ID: 0 => has_metrics = false
    std::fs::write(
        &log,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 0(ms) ROWCOUNT: 0(rows) EXEC_ID: 0.\n",
    )
    .unwrap();

    let out = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&out);
    exporter.initialize().unwrap();

    for record in parse_records(&log) {
        exporter.export(&record).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    let data_row = content.lines().nth(1).unwrap();
    // has_metrics=false 时，exec_time_ms/row_count/exec_id 三列为空，输出 ",,"
    assert!(
        data_row.contains(",,"),
        "has_metrics=false 时数据行应含 ',,' 表示空指标列，实际: {data_row}"
    );
}

#[test]
fn test_csv_projection_subset_emits_only_requested_columns() {
    let dir = tempfile::TempDir::new().unwrap();
    let log = dir.path().join("t.log");
    write_test_log(&log, 3);

    let out = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&out);
    exporter.projection = Projection::new(
        vec![
            OutputField::Timestamp,
            OutputField::Ep,
            OutputField::SessionId,
        ],
        false,
    );
    exporter.initialize().unwrap();

    for record in parse_records(&log) {
        exporter.export(&record).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    let header = content.lines().next().unwrap();
    assert_eq!(
        header, "ts,ep,sess_id",
        "header 应只含投影字段，实际: {header}"
    );

    // 每行数据只有 3 列
    for (i, line) in content.lines().skip(1).enumerate() {
        let col_count = line.split(',').count();
        assert_eq!(col_count, 3, "数据行 {i} 应有 3 列，实际: {line}");
    }
}

#[test]
fn test_csv_projection_statement_appname_client_ip_tag() {
    let dir = tempfile::TempDir::new().unwrap();
    let log = dir.path().join("t.log");
    std::fs::write(
        &log,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x99 appname:MyApp ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    )
    .unwrap();

    let out = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&out);
    exporter.projection = Projection::new(
        vec![
            OutputField::Statement,
            OutputField::AppName,
            OutputField::ClientIp,
            OutputField::Tag,
        ],
        false,
    );
    exporter.initialize().unwrap();

    for record in parse_records(&log) {
        exporter.export(&record).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    let header = content.lines().next().unwrap();
    assert_eq!(
        header, "statement,appname,client_ip,tag",
        "header 应含 statement/appname/client_ip/tag，实际: {header}"
    );
    let data = content.lines().nth(1).unwrap();
    // appname 字段应含 MyApp
    assert!(
        data.contains("MyApp"),
        "数据行应含 appname=MyApp，实际: {data}"
    );
    // client_ip 字段应含 10.0.0.1
    assert!(
        data.contains("10.0.0.1"),
        "数据行应含 client_ip=10.0.0.1，实际: {data}"
    );
}

#[test]
fn test_csv_projection_preserves_explicit_zero_ms() {
    let dir = tempfile::TempDir::new().unwrap();
    let log = dir.path().join("zero.log");
    // EXEC_ID=0, EXECTIME=0, ROWCOUNT=0 => has_metrics = false
    std::fs::write(
        &log,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 0(ms) ROWCOUNT: 0(rows) EXEC_ID: 0.\n",
    )
    .unwrap();

    let out = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&out);
    exporter.projection = Projection::new(
        vec![
            OutputField::ExecTimeMs,
            OutputField::ExecTimeUs,
            OutputField::RowCount,
            OutputField::ExecId,
        ],
        false,
    );
    exporter.initialize().unwrap();

    for record in parse_records(&log) {
        exporter.export(&record).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    let data_row = content.lines().nth(1).unwrap();
    assert_eq!(data_row, "0,,,");
}

#[test]
fn test_csv_projection_with_normalize_idx_14() {
    let dir = tempfile::TempDir::new().unwrap();
    let log = dir.path().join("t.log");
    std::fs::write(
        &log,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT * FROM t WHERE id=1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    )
    .unwrap();

    let out = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&out);
    exporter.projection = Projection::new(vec![OutputField::NormalizedSql], true);
    exporter.initialize().unwrap();

    let normalized_sql = "SELECT * FROM t WHERE id=?";
    for record in parse_records(&log) {
        exporter
            .export_one_normalized(&record, Some(normalized_sql))
            .unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    let header = content.lines().next().unwrap();
    assert_eq!(
        header, "normalized_sql",
        "header 应为 normalized_sql，实际: {header}"
    );
    let data = content.lines().nth(1).unwrap();
    assert!(
        data.contains(normalized_sql),
        "数据行应含 normalized SQL，实际: {data}"
    );
}

#[test]
fn test_csv_projection_with_normalize_none_emits_empty_idx_14() {
    let dir = tempfile::TempDir::new().unwrap();
    let log = dir.path().join("t.log");
    std::fs::write(
        &log,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    )
    .unwrap();

    let out = dir.path().join("out.csv");
    let mut exporter = CsvExporter::new(&out);
    exporter.projection = Projection::new(vec![OutputField::NormalizedSql], true);
    exporter.initialize().unwrap();

    for record in parse_records(&log) {
        exporter.export_one_normalized(&record, None).unwrap();
    }
    exporter.finalize().unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    let data_row = content.lines().nth(1).unwrap();
    // normalized_sql=None 时列应为空字符串（数据行为空行）
    assert_eq!(
        data_row, "",
        "normalized_sql=None 时数据行应为空，实际: {data_row}"
    );
}

#[test]
fn default_and_projected_rows_preserve_column_values_and_sql_quoting() {
    use super::row::CsvRow;
    use crate::model::SourceDuration;

    let record = LogRecord {
        ts: "time".into(),
        ep: 2,
        sess_id: "session".into(),
        thrd_id: "thread".into(),
        username: "user".into(),
        trxid: "transaction".into(),
        statement: "statement".into(),
        appname: "app".into(),
        client_ip: "::FFFF:127.0.0.1".into(),
        sql: "SELECT \"x\", 1".into(),
        rowcount: 3,
        source_duration: Some(SourceDuration::Microseconds(0)),
        ..LogRecord::default()
    };
    let mut row = CsvRow::new();
    let normalized = Some("SELECT \"x\", ?");
    assert_eq!(
        row.encode(&record, normalized, &Projection::from_config(None, true), true),
        b"time,2,session,thread,user,transaction,statement,app,127.0.0.1,,\"SELECT \"\"x\"\", 1\",,3,0,\"SELECT \"\"x\"\", ?\",0\n",
    );

    let projection = Projection::new(
        vec![
            OutputField::ExecTimeUs,
            OutputField::Sql,
            OutputField::NormalizedSql,
            OutputField::Sql,
        ],
        true,
    );
    assert_eq!(
        row.encode(&record, normalized, &projection, false),
        b"\"SELECT \"\"x\"\", 1\",\"SELECT \"\"x\"\", ?\",\"SELECT \"\"x\"\", 1\"\n",
    );
}

#[test]
fn append_accepts_crlf_header_with_filtered_and_repeated_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("append.csv");
    std::fs::write(&path, b"sql,ep,sql\r\n").unwrap();
    let mut exporter = CsvExporter::with_projection(
        &crate::config::CsvExporterConfig {
            file: path.to_string_lossy().into_owned(),
            append: true,
            include_performance_metrics: false,
            ..Default::default()
        },
        Projection::new(
            vec![
                OutputField::ExecTimeUs,
                OutputField::Sql,
                OutputField::Ep,
                OutputField::NormalizedSql,
                OutputField::Sql,
            ],
            false,
        ),
    );
    exporter.initialize().unwrap();
    exporter
        .export(&LogRecord {
            ep: 3,
            sql: "SELECT 1".into(),
            ..Default::default()
        })
        .unwrap();
    exporter.finalize().unwrap();
    assert_eq!(
        std::fs::read(path).unwrap(),
        b"sql,ep,sql\r\n\"SELECT 1\",3,\"SELECT 1\"\n"
    );
}

#[test]
fn csv_writer_surfaces_open_write_and_flush_failures() {
    use std::io::BufWriter;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    let mut csv = CsvExporter::new(&path);
    assert!(
        csv.export(&LogRecord::default())
            .unwrap_err()
            .to_string()
            .contains("not initialized")
    );
    assert!(
        CsvExporter::new(dir.path())
            .initialize()
            .unwrap_err()
            .to_string()
            .contains("open failed")
    );
    std::fs::write(&path, "unchanged").unwrap();
    assert!(
        CsvExporter::new(path.join("dir/out.csv"))
            .initialize()
            .unwrap_err()
            .to_string()
            .contains("create dir failed")
    );
    let readonly = || std::fs::File::open(&path).unwrap();
    csv.writer = Some(BufWriter::with_capacity(1, readonly()));
    assert!(
        csv.export(&LogRecord::default())
            .unwrap_err()
            .to_string()
            .contains("write failed")
    );
    csv.writer = Some(BufWriter::new(readonly()));
    csv.export(&LogRecord::default()).unwrap();
    assert!(
        csv.finalize()
            .unwrap_err()
            .to_string()
            .contains("flush failed")
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"unchanged");
    csv.initialize().unwrap();
    drop(csv);
    assert!(std::fs::read_to_string(path).unwrap().starts_with("ts,"));
}

#[test]
fn csv_finalize_is_safe_before_initialization() {
    CsvExporter::new("unused.csv").finalize().unwrap();
}

#[test]
fn text_columns_escape_csv_delimiters_in_both_encoding_paths() {
    let record = LogRecord {
        username: "a,b".into(),
        appname: "x\"y".into(),
        statement: "a\rb\nc".into(),
        ..Default::default()
    };
    let mut row = super::row::CsvRow::new();
    let fields = vec![
        OutputField::Username,
        OutputField::Statement,
        OutputField::AppName,
    ];
    let projection = Projection::new(fields, false);
    assert_eq!(
        row.encode(&record, None, &projection, false),
        b"\"a,b\",\"a\rb\nc\",\"x\"\"y\"\n"
    );
    let default = Projection::from_config(None, false);
    assert_eq!(
        row.encode(&record, None, &default, false),
        b",0,,,\"a,b\",,\"a\rb\nc\",\"x\"\"y\",,,\"\"\n"
    );
}

#[test]
fn append_separates_an_unterminated_last_row_without_adding_blank_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("append.csv");
    std::fs::write(&path, "username\r\nold").unwrap();
    let mut exporter = CsvExporter::new(&path);
    exporter.write_mode = super::WriteMode::Append;
    exporter.projection = Projection::new(vec![OutputField::Username], false);
    exporter.initialize().unwrap();
    exporter.finalize().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"username\r\nold");
    exporter.initialize().unwrap();
    exporter
        .export(&LogRecord {
            username: "new".into(),
            ..Default::default()
        })
        .unwrap();
    exporter.finalize().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"username\r\nold\nnew\n");
}

#[test]
fn direct_exporter_cannot_truncate_when_overwrite_is_disabled() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("previous.csv");
    std::fs::write(&path, "keep").unwrap();
    let mut exporter = CsvExporter::from_config(&crate::config::CsvExporterConfig {
        file: path.display().to_string(),
        overwrite: false,
        append: false,
        ..Default::default()
    });
    assert!(exporter.initialize().is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"keep");
}
