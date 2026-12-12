use super::support::{include_user, make_run_config, run_export, write_test_log, write_user_log};
use dm_database_sqllog2db::pipeline::FiltersFeature;
use std::path::Path;

#[test]
fn test_handle_run_multi_file() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    write_test_log(&log_dir.join("a.log"), 20);
    write_test_log(&log_dir.join("b.log"), 10);

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log_dir], &csv_file);

    run_export(&cfg);
}

#[test]
fn test_handle_run_multi_file_csv() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    // Create 3 log files to exercise the multi-file path
    write_test_log(&log_dir.join("a.log"), 10);
    write_test_log(&log_dir.join("b.log"), 10);
    write_test_log(&log_dir.join("c.log"), 10);

    let csv_file = dir.path().join("out.csv");
    let cfg = make_run_config(&[&log_dir], &csv_file);

    run_export(&cfg);

    let content = std::fs::read_to_string(&csv_file).unwrap();
    let data_lines = content.lines().count().saturating_sub(1);
    assert_eq!(data_lines, 30, "expected 30 records from 3 × 10");
}

fn export_csv(inputs: &[&Path], csv: &Path, filter: Option<FiltersFeature>) -> String {
    let mut cfg = make_run_config(inputs, csv);
    cfg.filter = filter;
    run_export(&cfg);
    std::fs::read_to_string(csv).unwrap()
}

/// Compare the same data with separate and combined exports, independent of row order.
fn sorted_exports(
    dir: &Path,
    files: [&Path; 2],
    filter: Option<FiltersFeature>,
) -> (Vec<String>, Vec<String>) {
    let mut separate = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let csv = dir.join(format!("single_{index}.csv"));
        let content = export_csv(&[file], &csv, filter.clone());
        separate.extend(
            content
                .lines()
                .skip(1)
                .filter(|l| !l.is_empty())
                .map(String::from),
        );
    }
    let content = export_csv(&files, &dir.join("multi_file.csv"), filter);
    let mut rows = content.lines();
    let header = rows.next().expect("multi-file CSV must have a header");
    assert!(
        header.contains("ts") || header.contains("username"),
        "first line should be a header, got: {header}"
    );
    let mut combined: Vec<_> = rows.filter(|l| !l.is_empty()).map(String::from).collect();
    separate.sort();
    combined.sort();
    (separate, combined)
}

#[test]
fn test_multi_file_csv_content_matches_single_file_runs() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let file_a = log_dir.join("a.log");
    let file_b = log_dir.join("b.log");
    // 使用非重叠 ID 范围，使意外去重问题可检测
    write_user_log(&file_a, 20, 0, "TESTUSER");
    write_user_log(&file_b, 20, 20, "TESTUSER");

    let (separate, combined) = sorted_exports(dir.path(), [&file_a, &file_b], None);
    assert_eq!(
        separate.len(),
        combined.len(),
        "multi-file and single-file runs should produce the same number of records"
    );
    assert_eq!(
        separate, combined,
        "multi-file CSV content must match single-file runs after sorting"
    );
}

/// COMPAT-02: 多文件路径启用 include 过滤器时，与逐文件运行结果一致（集合排序后相等）。
///
/// 使用 `include.users = ["TESTUSER"]` 过滤器；合成记录的 user 字段均为 TESTUSER，
/// 因此所有记录应通过过滤，多文件与逐文件结果相同。
#[test]
fn test_multi_file_csv_filter_matches_single_file_runs() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let file_a = log_dir.join("filter_a.log");
    let file_b = log_dir.join("filter_b.log");
    // 使用非重叠 ID 范围，使意外去重问题可检测
    write_user_log(&file_a, 20, 0, "TESTUSER");
    write_user_log(&file_b, 20, 20, "TESTUSER");

    let filter_cfg = Some(include_user("TESTUSER"));

    let (separate, combined) = sorted_exports(dir.path(), [&file_a, &file_b], filter_cfg);
    assert_eq!(
        separate.len(),
        combined.len(),
        "filtered multi-file and single-file runs should produce the same number of records"
    );
    assert_eq!(
        separate, combined,
        "filtered multi-file CSV content must match single-file runs after sorting"
    );
}

/// 多文件异构输入不会丢失记录，且两个 user 均出现在输出中。
#[test]
fn test_multi_file_csv_heterogeneous_records() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let file_a = log_dir.join("a.log");
    let file_b = log_dir.join("b.log");
    write_user_log(&file_a, 20, 0, "USERA");
    write_user_log(&file_b, 15, 1000, "USERB");

    let csv = dir.path().join("multi_file_heterogeneous.csv");
    let content = export_csv(&[&file_a, &file_b], &csv, None);
    let data_lines: Vec<&str> = content.lines().skip(1).filter(|l| !l.is_empty()).collect();
    assert_eq!(
        data_lines.len(),
        35,
        "多文件路径应输出 35 条记录 (20+15)，实际 {}",
        data_lines.len()
    );
    assert!(content.contains("USERA"), "多文件输出应包含 USERA 的记录");
    assert!(content.contains("USERB"), "多文件输出应包含 USERB 的记录");
}

/// 异构数据（不重叠 trxid + 不同 user）下，多文件运行 == 逐文件运行；
/// 任何聚合 bug 都应立即可见。
#[test]
fn test_multi_file_csv_heterogeneous_matches_single_file_runs() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let file_a = log_dir.join("hetero_a.log");
    let file_b = log_dir.join("hetero_b.log");
    write_user_log(&file_a, 20, 0, "USERA");
    write_user_log(&file_b, 15, 1000, "USERB");

    let (separate, combined) = sorted_exports(dir.path(), [&file_a, &file_b], None);
    assert_eq!(
        separate.len(),
        combined.len(),
        "异构数据下多文件 ({}) 与逐文件 ({}) 行数应相同",
        combined.len(),
        separate.len()
    );
    assert_eq!(
        separate, combined,
        "异构数据下多文件 CSV 内容排序后应与逐文件基线完全一致"
    );
}
