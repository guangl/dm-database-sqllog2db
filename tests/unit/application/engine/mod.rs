use super::run as handle_run;
use crate::config::Config;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

#[test]
fn test_include_performance_metrics_false_csv_excludes_pm_columns() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_path = dir.path().join("t.log");
    std::fs::write(
        &log_path,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    )
    .unwrap();
    let csv_path = dir.path().join("out.csv");
    let error_log = dir.path().join("errors.log");
    let app_log = dir.path().join("app.log");

    let toml = format!(
        "[sqllog]\ninputs = [\"{logdir}\"]\n[error]\nfile = \"{errlog}\"\n[logging]\nfile = \"{applog}\"\nlevel = \"warn\"\nretention_days = 1\n[exporter.csv]\nfile = \"{csv}\"\noverwrite = true\nappend = false\ninclude_performance_metrics = false\n",
        logdir = dir.path().to_string_lossy().replace('\\', "/"),
        errlog = error_log.to_string_lossy().replace('\\', "/"),
        applog = app_log.to_string_lossy().replace('\\', "/"),
        csv = csv_path.to_string_lossy().replace('\\', "/"),
    );
    let cfg: Config = toml::from_str(&toml).unwrap();

    handle_run(&cfg, true, false, &Arc::new(AtomicBool::new(false))).unwrap();

    let content = std::fs::read_to_string(&csv_path).unwrap();
    let header = content.lines().next().unwrap();
    assert!(
        !header.contains("exec_time_ms"),
        "header should skip exec_time_ms: {header}"
    );
    assert!(
        !header.contains("row_count"),
        "header should skip row_count: {header}"
    );
    assert!(
        !header.contains("exec_id"),
        "header should skip exec_id: {header}"
    );
    assert!(header.contains("sql"), "sql column should remain: {header}");
}

#[test]
fn test_handle_run_default_config_succeeds() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_path = dir.path().join("t.log");
    std::fs::write(
        &log_path,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    )
    .unwrap();
    let csv_path = dir.path().join("out.csv");
    let error_log = dir.path().join("errors.log");
    let app_log = dir.path().join("app.log");

    let toml = format!(
        "[sqllog]\ninputs = [\"{logdir}\"]\n[error]\nfile = \"{errlog}\"\n[logging]\nfile = \"{applog}\"\nlevel = \"warn\"\nretention_days = 1\n[exporter.csv]\nfile = \"{csv}\"\noverwrite = true\nappend = false\n",
        logdir = dir.path().to_string_lossy().replace('\\', "/"),
        errlog = error_log.to_string_lossy().replace('\\', "/"),
        applog = app_log.to_string_lossy().replace('\\', "/"),
        csv = csv_path.to_string_lossy().replace('\\', "/"),
    );
    let cfg: Config = toml::from_str(&toml).unwrap();

    let result = handle_run(&cfg, true, false, &Arc::new(AtomicBool::new(false)));
    assert!(result.is_ok(), "handle_run 应在默认配置时成功: {result:?}");
}

#[test]
fn test_filter_path() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_path = dir.path().join("t.log");
    std::fs::write(
        &log_path,
        "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    )
    .unwrap();
    let csv_path = dir.path().join("out.csv");
    let error_log = dir.path().join("errors.log");
    let app_log = dir.path().join("app.log");

    let toml = format!(
        "[sqllog]\ninputs = [\"{logdir}\"]\n[error]\nfile = \"{errlog}\"\n[logging]\nfile = \"{applog}\"\nlevel = \"warn\"\nretention_days = 1\n[filter.include]\nusers = [\"U\"]\n[exporter.csv]\nfile = \"{csv}\"\noverwrite = true\nappend = false\n",
        logdir = dir.path().to_string_lossy().replace('\\', "/"),
        errlog = error_log.to_string_lossy().replace('\\', "/"),
        applog = app_log.to_string_lossy().replace('\\', "/"),
        csv = csv_path.to_string_lossy().replace('\\', "/"),
    );
    let cfg: Config = toml::from_str(&toml).unwrap();

    handle_run(&cfg, true, false, &Arc::new(AtomicBool::new(false))).unwrap();

    let content = std::fs::read_to_string(&csv_path).unwrap();
    assert!(
        content.contains("SELECT 1"),
        "filtered record should appear in output: {content}"
    );
}

#[test]
fn test_multi_file_merge_consistent() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_line = "2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT id FROM orders WHERE user_id = 42. EXECTIME: 5(ms) ROWCOUNT: 3(rows) EXEC_ID: 1.\n";
    let error_log = dir.path().join("errors.log");
    let app_log = dir.path().join("app.log");

    let make_cfg_dir = |logdir: &std::path::Path, csv_file: &str| {
        let toml = format!(
            "[sqllog]\ninputs = [\"{logdir}\"]\n[error]\nfile = \"{errlog}\"\n[logging]\nfile = \"{applog}\"\nlevel = \"warn\"\nretention_days = 1\n[exporter.csv]\nfile = \"{csv}\"\noverwrite = true\nappend = false\n",
            logdir = logdir.to_string_lossy().replace('\\', "/"),
            errlog = error_log.to_string_lossy().replace('\\', "/"),
            applog = app_log.to_string_lossy().replace('\\', "/"),
            csv = csv_file,
        );
        toml::from_str::<Config>(&toml).unwrap()
    };

    // Single file in its own directory → log_files.len() == 1.
    let seq_dir = dir.path().join("seq");
    std::fs::create_dir(&seq_dir).unwrap();
    std::fs::write(seq_dir.join("only.log"), log_line).unwrap();
    let csv_seq = dir
        .path()
        .join("out_seq.csv")
        .to_string_lossy()
        .replace('\\', "/");
    let cfg_seq = make_cfg_dir(&seq_dir, &csv_seq);
    let result_seq = handle_run(&cfg_seq, true, false, &Arc::new(AtomicBool::new(false)));
    assert!(result_seq.is_ok(), "顺序路径应成功: {result_seq:?}");

    // Two files exercise the multi-file aggregation path.
    let par_dir = dir.path().join("par");
    std::fs::create_dir(&par_dir).unwrap();
    for name in ["a.log", "b.log"] {
        std::fs::write(par_dir.join(name), log_line).unwrap();
    }
    let csv_par = dir
        .path()
        .join("out_par.csv")
        .to_string_lossy()
        .replace('\\', "/");
    let cfg_par = make_cfg_dir(&par_dir, &csv_par);
    let result_par = handle_run(&cfg_par, true, false, &Arc::new(AtomicBool::new(false)));
    assert!(result_par.is_ok(), "多文件路径应成功: {result_par:?}");

    // Single-file output has 1 data row; multi-file output has 2 data rows.
    let seq_lines = std::fs::read_to_string(&csv_seq).unwrap().lines().count();
    let par_lines = std::fs::read_to_string(&csv_par).unwrap().lines().count();
    assert_eq!(
        par_lines,
        seq_lines + 1,
        "多文件路径（2 个文件）应比单文件路径（1 个文件）多 1 条数据行"
    );
}

// ── PROG-01/02: 进度条模板单元测试 ────────────────────────────────────────────

/// 验证 `make_progress_bar(true, 3)` 返回 `Some(pb)`，
/// `pb.length() == Some(3)`，`pb.position() == 0`，模板设置不 panic。
#[test]
fn test_progress_bar_template() {
    let pb = super::progress::make_progress_bar(true, 3);
    assert!(pb.is_some(), "show_progress=true 应返回 Some(ProgressBar)");
    let pb = pb.unwrap();
    assert_eq!(
        pb.length(),
        Some(3),
        "length() 应为 Some(3)，实际为 {:?}",
        pb.length()
    );
    assert_eq!(
        pb.position(),
        0,
        "初始 position() 应为 0，实际为 {}",
        pb.position()
    );
    // 确认模板已设置（调用 set_message 不应 panic）
    pb.set_message("test message");
    pb.finish_and_clear();
}

/// 验证 `make_progress_bar(false, 3)` 返回 `None`。
#[test]
fn test_progress_bar_disabled() {
    let pb = super::progress::make_progress_bar(false, 3);
    assert!(
        pb.is_none(),
        "show_progress=false 应返回 None，实际返回了 Some"
    );
}

// ── PROG-03/DIAG-03: error log 写出 + hint + 摘要扩展 ───────────────────────

/// 验证 `handle_run` 在有解析错误时写出 error log 文件。
/// 无效行放文件前面（独立记录），解析器以 `\n20` 时间戳为记录边界，
/// 前置无效行无时间戳前缀会独立返回 `InvalidFormat`，从而触发 `parse_error_records`。
#[test]
fn test_error_log_written() {
    let dir = tempfile::TempDir::new().unwrap();
    let log_path = dir.path().join("t.log");
    // 无效行放前面（独立记录）+ 合法 SEL 放后面
    std::fs::write(
        &log_path,
        "garbage line that cannot be parsed\n2025-01-15 10:30:28.001 (EP[0] sess:0x0001 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n",
    )
    .unwrap();
    let csv_path = dir.path().join("out.csv");
    let error_log = dir.path().join("errors.log");
    let app_log = dir.path().join("app.log");

    let toml = format!(
        "[sqllog]\ninputs = [\"{logdir}\"]\n[error]\nfile = \"{errlog}\"\n[logging]\nfile = \"{applog}\"\nlevel = \"warn\"\nretention_days = 1\n[exporter.csv]\nfile = \"{csv}\"\noverwrite = true\nappend = false\n",
        logdir = dir.path().to_string_lossy().replace('\\', "/"),
        errlog = error_log.to_string_lossy().replace('\\', "/"),
        applog = app_log.to_string_lossy().replace('\\', "/"),
        csv = csv_path.to_string_lossy().replace('\\', "/"),
    );
    let cfg: Config = toml::from_str(&toml).unwrap();

    handle_run(&cfg, true, false, &Arc::new(AtomicBool::new(false))).unwrap();

    let details = std::fs::read_to_string(error_log).unwrap();
    assert!(details.contains("t.log"));
    assert!(details.contains("garbage line"));
}

/// 验证 `print_run_summary` 接受含 `EncodingError` 的 `ErrorStats` 时不 panic。
/// hint 输出走 stderr，集成层手动验证；本测试只保证编译 + 不 panic（防回归）。
#[test]
fn test_hint_output() {
    use crate::error::{ErrorKind, ErrorStats};

    let stats = ErrorStats {
        total_errors: 3,
        parse_errors: 3,
        by_type: {
            let mut m = std::collections::HashMap::new();
            m.insert(ErrorKind::EncodingError, 3u64);
            m
        },
        ..Default::default()
    };
    // 验证 ErrorStats 字段正确构造（hint 行为由手动验证支撑）
    assert_eq!(
        stats
            .by_type
            .get(&ErrorKind::EncodingError)
            .copied()
            .unwrap_or(0),
        3,
        "by_type[EncodingError] 应为 3"
    );
    // 调用 print_run_summary 确认不 panic
    super::report::print_run_summary(
        false,
        false,
        &super::report::RunSummary {
            output_file: "result.csv",
            error_file: None,
            elapsed: 0.1,
            processed_files: &[],
        },
        &stats,
    );
}

/// 验证 `write_error_log` 覆盖旧内容。
#[test]
fn test_write_error_log_run_still_truncates() {
    use crate::config::ErrorLogConfig;
    use crate::error::{ErrorKind, ErrorStats, ParseErrorRecord};

    let tmp_file = tempfile::NamedTempFile::new().expect("failed to create tempfile");
    let tmp_path = tmp_file.path().to_string_lossy().into_owned();

    // 预置旧内容
    std::fs::write(&tmp_path, b"OLD CONTENT\n").expect("failed to write old content");

    let cfg = Config {
        error: Some(ErrorLogConfig {
            file: tmp_path.clone(),
        }),
        ..Config::default()
    };

    let stats = ErrorStats {
        parse_errors: 1,
        total_errors: 1,
        parse_error_records: vec![ParseErrorRecord {
            line_number: 1,
            raw_truncated: "bad line".to_string(),
            kind: ErrorKind::ParseFailed,
        }],
        ..ErrorStats::default()
    };

    assert_eq!(
        super::report::write_error_log(&cfg, &stats),
        Some(tmp_path.as_str())
    );

    let content = std::fs::read_to_string(&tmp_path).expect("failed to read error log");
    assert!(
        !content.contains("OLD CONTENT"),
        "旧内容应被截断，实际内容: {content}"
    );
    assert!(
        content.contains("[ERROR] line "),
        "error log 应含有新写入的 [ERROR] 行，实际内容: {content}"
    );
}

/// 验证含 `filtered_out` 的 `ErrorStats` 传入 `print_run_summary` 时不 panic（防回归）。
#[test]
fn test_run_summary() {
    use crate::error::{ErrorKind, ErrorStats};

    let stats = ErrorStats {
        total_errors: 2,
        parse_errors: 2,
        records_exported: 10,
        filtered_out: 5,
        by_type: {
            let mut m = std::collections::HashMap::new();
            m.insert(ErrorKind::EncodingError, 2u64);
            m
        },
        ..Default::default()
    };
    // 调用 print_run_summary 确认不 panic
    super::report::print_run_summary(
        false,
        false,
        &super::report::RunSummary {
            output_file: "result.csv",
            error_file: None,
            elapsed: 1.5,
            processed_files: &[],
        },
        &stats,
    );
}

#[test]
fn test_min_row_count_zero_matches_all_records() {
    use crate::pipeline::FiltersFeature;
    use std::fmt::Write as _;

    let dir = tempfile::TempDir::new().unwrap();
    let logfile = dir.path().join("test.log");

    let mut buf = String::new();
    for i in 0..3_usize {
        writeln!(
            buf,
            "2025-01-15 10:30:28.001 (EP[0] sess:0x{i:04x} user:U trxid:{i} stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT {i}. EXECTIME: 1(ms) ROWCOUNT: {i}(rows) EXEC_ID: {i}.",
        ).unwrap();
    }
    std::fs::write(&logfile, &buf).unwrap();

    let cfg = Config {
        filter: Some(FiltersFeature {
            include: crate::pipeline::filters::types::IncludeFilters {
                min_row_count: Some(0),
                ..Default::default()
            },
            ..FiltersFeature::default()
        }),
        ..Config::default()
    };

    let filters = crate::pipeline::filters::transaction::TransactionFilters::new(
        cfg.filter.as_ref().unwrap(),
    );
    let matched = super::prepare::scan_transactions(&[logfile], &filters, &AtomicBool::new(false))
        .unwrap()
        .finish(None);
    assert_eq!(
        matched.len(),
        3,
        "min_row_count=0 应匹配所有记录（全匹配 Filter），实际匹配: {matched:?}",
    );
}

#[test]
fn test_scan_for_trxids_by_transaction_filters_dedup_across_files() {
    use crate::pipeline::FiltersFeature;
    use std::fmt::Write as _;

    let dir = tempfile::TempDir::new().unwrap();

    let write_log = |filename: &str, ids: &[usize]| {
        let path = dir.path().join(filename);
        let mut buf = String::new();
        for &i in ids {
            writeln!(
                buf,
                "2025-01-15 10:30:28.001 (EP[0] sess:0x{i:04x} user:U trxid:{i} stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT {i}. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.",
            ).unwrap();
        }
        std::fs::write(&path, &buf).unwrap();
        path
    };

    let file1 = write_log("a.log", &[0, 1]);
    let file2 = write_log("b.log", &[1, 2]);

    let cfg = Config {
        filter: Some(FiltersFeature {
            include: crate::pipeline::filters::types::IncludeFilters {
                min_row_count: Some(0),
                ..Default::default()
            },
            ..FiltersFeature::default()
        }),
        ..Config::default()
    };

    let filters = crate::pipeline::filters::transaction::TransactionFilters::new(
        cfg.filter.as_ref().unwrap(),
    );
    let mut matched =
        super::prepare::scan_transactions(&[file1, file2], &filters, &AtomicBool::new(false))
            .unwrap()
            .finish(None)
            .into_iter()
            .collect::<Vec<_>>();
    matched.sort();
    assert_eq!(
        matched,
        vec!["0".to_string(), "1".to_string(), "2".to_string()],
        "跨文件应返回去重后的 trxid 列表，实际: {matched:?}"
    );
}

/// 同一事务的 SQL 分布在不同文件，排除条件必须优先于包含条件与显式 ID。
#[test]
fn test_two_group_transaction_filters_across_files() {
    let dir = tempfile::TempDir::new().unwrap();
    let files: Vec<_> = ["a.log", "b.log"].map(|name| dir.path().join(name)).into();
    let line = |id, sql: &str, ms| {
        format!(
            "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:{id} stmt:0x1 appname:A ip:10.0.0.1) [SEL] {sql}. EXECTIME: {ms}(ms) ROWCOUNT: 1(rows) EXEC_ID: {id}.\n"
        )
    };
    std::fs::write(
        &files[0],
        line(1, "SELECT keep", 100) + &line(2, "SELECT keep", 100) + &line(3, "SELECT other", 1),
    )
    .unwrap();
    std::fs::write(
        &files[1],
        line(1, "SELECT forbidden", 1) + &line(2, "SELECT companion", 1),
    )
    .unwrap();
    let cases = [
        (
            "[filter.include]\nsql = ['keep']\n[filter.exclude]\nsql = ['forbidden']",
            vec!["2", "2"],
        ),
        ("[filter.exclude]\nsql = ['forbidden']", vec!["2", "3", "2"]),
        (
            "[filter.include]\nmin_runtime_ms = 50\ntrxids = ['1']\n[filter.exclude]\nsql = ['forbidden']",
            vec!["2", "2"],
        ),
        ("[filter.exclude]\nmin_runtime_ms = 50", vec!["3"]),
        // Explicit IDs still restrict a scan with only exclusion predicates.
        (
            "[filter.include]\ntrxids=['1']\n[filter.exclude]\nmin_runtime_ms=50",
            vec![],
        ),
        (
            "[filter.include]\ntrxids=['1','3']\n[filter.exclude]\nsql=['forbidden']",
            vec!["3"],
        ),
        ("[filter.include]\nsql = ['absent']", vec![]),
        (
            "[filter.include]\nsql = ['absent']\nexec_ids = [2]",
            vec!["2", "2"],
        ),
        (
            "[filter.include]\nsql = []\n[filter.exclude]\nexec_ids = []",
            vec!["1", "2", "3", "1", "2"],
        ),
        ("[filter]", vec!["1", "2", "3", "1", "2"]),
        ("[filter.exclude]\nmin_row_count = 0", vec![]),
        ("[filter.exclude]\nexec_ids = [1]", vec!["2", "3", "2"]),
        (
            "[filter.include]\nmin_runtime_ms = 100",
            vec!["1", "2", "1", "2"],
        ),
        ("[filter.include]\nmin_runtime_ms = 100.1", vec![]),
    ];
    for (source, expected) in cases {
        let cfg: Config = toml::from_str(source).unwrap();
        let pipeline = super::prepare::prepare_pipeline(
            cfg.filter.as_ref(),
            &files,
            crate::domain::time_range::TimeRange::default(),
            &AtomicBool::new(false),
        )
        .unwrap();
        let mut actual = Vec::new();
        for path in &files {
            for record in crate::input::open_log_file(path).unwrap() {
                let record = record.unwrap();
                if pipeline.run_with_meta(&record) {
                    actual.push(record.trxid);
                }
            }
        }
        assert_eq!(actual, expected, "{source}");
    }
}

#[test]
fn csv_and_parquet_share_file_progress_and_single_output() {
    use super::progress::Console;
    use super::sequential::run_sequential;
    use crate::pipeline::Pipeline;
    for format in ["csv", "parquet"] {
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<_> = ["a.log", "b.log"].map(|name| dir.path().join(name)).into();
        for file in &files {
            std::fs::write(file, "2025-01-15 10:30:28.001 (EP[0] sess:0x1 user:U trxid:1 stmt:0x1 appname:A ip:10.0.0.1) [SEL] SELECT 1. EXECTIME: 1(ms) ROWCOUNT: 1(rows) EXEC_ID: 1.\n").unwrap();
        }
        let output = dir.path().join(format!("out.{format}"));
        let cfg: Config = toml::from_str(&format!(
            "[exporter.{format}]\nfile = {:?}\n",
            output.to_str().unwrap()
        ))
        .unwrap();
        let progress = super::progress::make_progress_bar(true, files.len()).unwrap();
        let console = Console {
            quiet: false,
            verbose: true,
            pb: Some(&progress),
        };
        let output_stats = run_sequential(
            &cfg,
            &Pipeline::default(),
            files,
            &console,
            &Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        assert_eq!(progress.position(), 2, "{format}");
        assert_eq!(output_stats.files.iter().map(|(_, n)| n).sum::<usize>(), 2);
        assert_eq!(output_stats.stats.records_exported, 2);
        assert!(!output_stats.stats.has_errors());
        assert!(output.metadata().unwrap().len() > 0);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
    }
}

const SELECT_RECORD: &str = "2025-01-15 10:30:28.011 (EP[0] sess:0x1 user:U trxid:1 stmt:0x2 appname:A ip:10.0.0.1) [SEL] SELECT ?. EXECTIME: 2(ms) ROWCOUNT: 1(rows) EXEC_ID: 101.\n";

fn csv_config(dir: &std::path::Path, options: &str) -> Config {
    toml::from_str(&format!(
        "{options}\n[sqllog]\ninputs = [{:?}]\n[exporter.csv]\nfile = {:?}\n",
        dir.to_str().unwrap(),
        dir.join("out.csv").to_str().unwrap()
    ))
    .unwrap()
}

#[test]
fn filtered_params_apply_only_within_the_same_file() {
    let dir = tempfile::tempdir().unwrap();
    let params = "2025-01-15 10:30:28.010 (EP[0] sess:0x1 user:U trxid:1 stmt:0x2 appname:A ip:10.0.0.1) PARAMS(SEQNO, TYPE, DATA)={(0, VARCHAR, 'alice')}\n";
    let update = SELECT_RECORD.replace("[SEL]", "[UPD]");
    std::fs::write(
        dir.path().join("a.log"),
        format!("{params}{update}{SELECT_RECORD}"),
    )
    .unwrap();
    std::fs::write(dir.path().join("b.log"), SELECT_RECORD).unwrap();
    let cfg = csv_config(
        dir.path(),
        "[filter.include]\ntags = ['SEL']\n[replace_parameters]\n[output]\nfields = ['sql','normalized_sql']",
    );
    let stats = handle_run(&cfg, true, false, &Arc::new(AtomicBool::new(false))).unwrap();
    assert_eq!(stats.filtered_out, 2);
    assert_eq!(stats.records_exported, 2);
    assert_eq!(stats.parse_errors, 0);
    let csv = std::fs::read_to_string(dir.path().join("out.csv")).unwrap();
    let rows: Vec<_> = csv.lines().skip(1).collect();
    assert_eq!(rows.len(), 2);
    assert!(rows[0].contains("SELECT 'alice'"), "{csv}");
    assert!(!rows[1].contains("alice"), "{csv}");
}

#[test]
fn interruption_is_observed_while_every_record_is_filtered() {
    use crate::pipeline::{LogProcessor, Pipeline};
    use std::sync::atomic::Ordering;

    #[derive(Debug)]
    struct InterruptAndReject(Arc<AtomicBool>);
    impl LogProcessor for InterruptAndReject {
        fn process(&self, _: &crate::model::LogRecord) -> bool {
            self.0.store(true, Ordering::Release);
            false
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("filtered.log");
    let records = 2050;
    std::fs::write(&file, SELECT_RECORD.repeat(records)).unwrap();
    let cfg = csv_config(dir.path(), "");
    let interrupted = Arc::new(AtomicBool::new(false));
    let mut pipeline = Pipeline::new();
    pipeline.add(Box::new(InterruptAndReject(interrupted.clone())));
    let console = super::progress::Console {
        quiet: true,
        verbose: false,
        pb: None,
    };
    let result = super::sequential::run_sequential(
        &cfg,
        &pipeline,
        vec![file.clone(), file],
        &console,
        &interrupted,
    )
    .unwrap();
    assert_eq!(result.stats.records_exported, 0);
    assert!(result.stats.filtered_out > 0 && result.stats.filtered_out < records as u64);
}

#[test]
fn missing_file_is_reported_and_later_inputs_still_export() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("removed.log");
    let good = dir.path().join("good.log");
    std::fs::write(&good, SELECT_RECORD).unwrap();
    let cfg = csv_config(
        dir.path(),
        &format!(
            "[error]\nfile = {:?}",
            dir.path().join("errors.log").to_str().unwrap()
        ),
    );
    let progress = indicatif::ProgressBar::hidden();
    let console = super::progress::Console {
        quiet: true,
        verbose: false,
        pb: Some(&progress),
    };
    let output = super::sequential::run_sequential(
        &cfg,
        &crate::pipeline::Pipeline::new(),
        vec![missing.clone(), good.clone()],
        &console,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(output.files, [(missing, 0), (good, 1)]);
    assert_eq!(progress.position(), 2);
    let stats = output.stats;
    assert_eq!(stats.records_exported, 1);
    assert_eq!(stats.total_errors, 1);
    assert_eq!(stats.parse_errors, 1);
    assert_eq!(stats.parse_error_records.len(), 1);
    assert!(
        stats.parse_error_records[0]
            .raw_truncated
            .contains("removed.log")
    );
}

#[cfg(unix)]
#[test]
fn non_utf8_filename_survives_prescan_and_export() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join(std::ffi::OsStr::from_bytes(b"log-\xff.log"));
    if let Err(error) = std::fs::write(&file, SELECT_RECORD) {
        // Some filesystems, including APFS, only accept valid Unicode filenames.
        if matches!(error.raw_os_error(), Some(libc::EILSEQ | libc::EINVAL)) {
            return;
        }
        panic!("{error}");
    }
    let cfg = csv_config(dir.path(), "[filter.include]\nsql = ['SELECT']");
    let stats = handle_run(&cfg, true, false, &Arc::new(AtomicBool::new(false))).unwrap();
    assert_eq!(stats.parse_errors, 0);
    assert_eq!(stats.records_exported, 1);
}

#[test]
fn records_without_transaction_ids_use_individual_conditions_and_the_cli_time_window() {
    use crate::domain::time_range::TimeRange;
    use crate::model::LogRecord;

    let cfg: Config =
        toml::from_str("[filter.include]\nsql = ['keep']\n[filter.exclude]\nsql = ['drop']")
            .unwrap();
    let range = TimeRange {
        from: Some("2025-01-15".into()),
        to: None,
    };
    let pipeline =
        super::prepare::prepare_pipeline(cfg.filter.as_ref(), &[], range, &AtomicBool::new(false))
            .unwrap();
    for (ts, sql, expected) in [
        ("2025-01-14", "keep", false),
        ("2025-01-15", "keep", true),
        ("2025-01-15", "other", false),
        ("2025-01-15", "keep drop", false),
    ] {
        let record = LogRecord {
            ts: ts.into(),
            trxid: String::new(),
            sql: sql.into(),
            ..LogRecord::default()
        };
        assert_eq!(pipeline.run_with_meta(&record), expected, "{ts} {sql}");
    }
}

#[test]
fn multiple_files_keep_separate_progress_and_ordered_error_details() {
    use crate::error::ErrorKind;
    use crate::pipeline::Pipeline;

    let dir = tempfile::tempdir().unwrap();
    let files = ["a.log", "b.log", "c.log"].map(|name| dir.path().join(name));
    for (i, path) in files.iter().enumerate() {
        let prefix = if i == 1 { "" } else { "broken record\n" };
        std::fs::write(path, format!("{prefix}{}", SELECT_RECORD.repeat(i + 1))).unwrap();
    }
    let cfg = csv_config(dir.path(), "[error]\nfile = 'unused.log'");
    let console = super::progress::Console {
        quiet: true,
        verbose: false,
        pb: None,
    };
    let result = super::sequential::run_sequential(
        &cfg,
        &Pipeline::new(),
        files.to_vec(),
        &console,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(
        result.files,
        files.into_iter().zip(1..=3).collect::<Vec<_>>()
    );
    let stats = result.stats;
    assert_eq!(stats.records_exported, 6);
    assert_eq!(stats.total_errors, 2);
    assert_eq!(stats.count(ErrorKind::ParseFailed), 2);
    assert_eq!(stats.parse_error_records.len(), 2);
    assert!(stats.parse_error_records[0].raw_truncated.contains("a.log"));
    assert!(stats.parse_error_records[1].raw_truncated.contains("c.log"));
}

#[test]
fn spooling_retries_transient_errors_but_propagates_failures_and_cancellation() {
    use std::io::{self, Read};
    struct Reader(bool);
    impl Read for Reader {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            if std::mem::take(&mut self.0) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }
    assert!(
        matches!(super::prepare::spool_input(&mut Reader(true),&AtomicBool::new(false)),Err(crate::error::Error::Io(e)) if e.kind()==io::ErrorKind::BrokenPipe)
    );
    assert!(matches!(
        super::prepare::spool_input(&mut Reader(false), &AtomicBool::new(true)),
        Err(crate::error::Error::Interrupted)
    ));
}

#[test]
fn progress_and_error_summary_preserve_details_and_truncation() {
    use super::progress::{Console, FileProgress};
    use super::report::{RunSummary, print_run_summary, write_error_log};
    use crate::error::{ErrorKind, ErrorStats, ParseErrorRecord};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("errors.log");
    let mut cfg = csv_config(dir.path(), "");
    cfg.error = Some(crate::config::ErrorLogConfig {
        file: path.display().to_string(),
    });
    let bar = indicatif::ProgressBar::hidden();
    let console = Console {
        quiet: false,
        verbose: true,
        pb: Some(&bar),
    };
    let file = FileProgress::start(&console, &path, 1, 1, &crate::error::ErrorStats::default());
    file.update_speed(0);
    assert!(bar.message().contains("0 rec/s"));
    file.update_speed(usize::MAX);
    assert!(bar.message().contains("k rec/s"));
    let mut stats = ErrorStats {
        total_errors: 10001,
        parse_errors: 10001,
        ..Default::default()
    };
    for kind in [ErrorKind::EncodingError, ErrorKind::FieldMissing] {
        stats.by_type.insert(kind, 1);
        stats.parse_error_records.push(ParseErrorRecord {
            line_number: 42,
            raw_truncated: "example".into(),
            kind,
        });
    }
    crate::logging::tests::ensure_test_logger();
    let error_file = write_error_log(&cfg, &stats);
    let report = std::fs::read_to_string(&path).unwrap();
    for term in [
        "line 42",
        "encoding_error",
        "field_missing",
        "truncated",
        "10001",
    ] {
        assert!(report.contains(term));
    }
    print_run_summary(
        false,
        true,
        &RunSummary {
            output_file: "out",
            error_file,
            elapsed: 0.5,
            processed_files: &[(path.clone(), 1)],
        },
        &stats,
    );
    print_run_summary(
        false,
        false,
        &RunSummary {
            output_file: "out",
            error_file: None,
            elapsed: 1.0,
            processed_files: &[],
        },
        &ErrorStats::default(),
    );
    stats.by_type.clear();
    stats.parse_errors = stats.parse_error_records.len();
    assert!(write_error_log(&cfg, &stats).is_some());
    assert!(
        !std::fs::read_to_string(&path)
            .unwrap()
            .contains("truncated")
    );
    print_run_summary(
        false,
        true,
        &RunSummary {
            output_file: "out",
            error_file: None,
            elapsed: 1.0,
            processed_files: &[],
        },
        &stats,
    );
    cfg.error.as_mut().unwrap().file = dir.path().display().to_string();
    assert!(write_error_log(&cfg, &stats).is_none());
}

fn matched_ids(cfg: &Config, files: &[std::path::PathBuf]) -> std::collections::HashSet<String> {
    let filters = crate::pipeline::filters::transaction::TransactionFilters::new(
        cfg.filter.as_ref().unwrap(),
    );
    super::prepare::scan_transactions(files, &filters, &AtomicBool::new(false))
        .unwrap()
        .finish(None)
}

#[test]
fn output_checks_propagate_bad_paths_and_prescan_skips_missing_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gone.log");
    crate::input::check_output_identity(&Config::default(), &[]).unwrap();
    let mut cfg = csv_config(dir.path(), "[filter.include]\nmin_runtime_ms=1");
    let merged = matched_ids(&cfg, std::slice::from_ref(&path));
    assert!(merged.is_empty());
    cfg.exporter.csv.as_mut().unwrap().file = dir.path().display().to_string();
    crate::input::check_output_identity(&cfg, &[]).unwrap();
    // Windows can report a child of a regular file as NotFound. An interior
    // NUL makes the metadata query fail on both Windows and Unix.
    cfg.exporter.csv.as_mut().unwrap().file = "invalid\0output.csv".into();
    assert!(matches!(
        crate::input::check_output_identity(&cfg, &[]),
        Err(crate::error::Error::Io(_))
    ));
}

#[test]
fn fatal_export_failure_takes_priority_over_finalization() {
    use super::sequential::{RunOutput, finish_export};
    use crate::error::{Error, ExportError};
    let path = std::path::Path::new("data.log");
    let console = super::progress::Console {
        quiet: true,
        verbose: false,
        pb: None,
    };
    let file = super::progress::FileProgress::start(
        &console,
        path,
        1,
        1,
        &crate::error::ErrorStats::default(),
    );
    let mut calls = 0;
    let mut stats = crate::error::ErrorStats::default();
    super::record::RecordWriter::process_records(
        &file,
        &AtomicBool::new(false),
        &mut stats,
        (0..2).map(|_| Ok(crate::model::LogRecord::default())),
        false,
        |_, _| {
            calls += 1;
            Err(Error::Export(ExportError::Fatal {
                reason: "primary failure".into(),
            }))
        },
    );
    assert_eq!(calls, 1);
    assert!(stats.has_fatal());
    let first = finish_export(Err(Error::Interrupted), Ok(()));
    assert!(matches!(first, Err(Error::Interrupted)));
    let mut run = RunOutput {
        files: vec![],
        stats,
    };
    let result = run.add_file(path.to_owned(), 0).map(|()| run);
    let err = finish_export(result, Err(Error::Interrupted))
        .err()
        .unwrap();
    assert!(err.to_string().contains("primary failure"));
}

#[test]
fn recoverable_write_errors_are_counted_per_record() {
    use super::{
        progress::{Console, FileProgress},
        record::RecordWriter,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.log");
    std::fs::write(&path, SELECT_RECORD.repeat(2)).unwrap();
    let cfg = csv_config(dir.path(), "");
    let mut exporter = crate::exporter::ExporterManager::from_config(&cfg).unwrap();
    let pipeline = crate::pipeline::Pipeline::new();
    let mut writer = RecordWriter::new(&cfg, &pipeline, &mut exporter);
    let console = Console {
        quiet: true,
        verbose: false,
        pb: None,
    };
    let file = FileProgress::start(&console, &path, 1, 1, &crate::error::ErrorStats::default());
    let mut stats = crate::error::ErrorStats::default();
    writer.write_file(&file, &AtomicBool::new(false), &mut stats);
    assert_eq!(stats.export_errors, 2);
    assert_eq!(stats.records_exported, 0);
    assert!(!stats.has_fatal());
}

#[test]
fn report_propagates_a_short_write_in_details_and_trailer() {
    use crate::error::{ErrorKind, ErrorStats, ParseErrorRecord};
    let stats = ErrorStats {
        parse_errors: 2,
        parse_error_records: vec![ParseErrorRecord {
            line_number: 0,
            raw_truncated: "diagnostic".into(),
            kind: ErrorKind::ParseFailed,
        }],
        ..Default::default()
    };
    let mut full = vec![];
    super::report::render_errors(&mut full, &stats).unwrap();
    for size in [10, full.len() - 1] {
        let mut buf = vec![0; size];
        assert_eq!(
            super::report::render_errors(&mut buf.as_mut_slice(), &stats)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::WriteZero
        );
    }
}

#[test]
fn terminal_input_and_missing_sources_are_not_silently_exported() {
    crate::logging::tests::ensure_test_logger();
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = csv_config(dir.path(), "[filter.include]\nmin_runtime_ms=1");
    let flag = AtomicBool::new(false);
    assert!(super::prepare::resolve_input_files(&cfg, vec![], None, &flag).is_err());
    let missing = dir.path().join("missing.log");
    let files = std::slice::from_ref(&missing);
    let merged = matched_ids(&cfg, files);
    assert!(merged.is_empty());
    let mut errors = crate::error::ErrorStats::default();
    assert_eq!(
        crate::scanner::scan_files(
            files,
            &mut |_, _, _| panic!("expected no records"),
            &mut errors
        ),
        0
    );
    assert_eq!(errors.parse_errors, 1);
    let output = super::sequential::run_sequential(
        &cfg,
        &crate::pipeline::Pipeline::new(),
        files.to_vec(),
        &super::progress::Console {
            quiet: true,
            verbose: false,
            pb: None,
        },
        &flag,
    )
    .unwrap();
    assert_eq!(output.stats.parse_errors, 1);
    cfg.exporter.csv = None;
    cfg.logging = Some(crate::config::LoggingConfig {
        file: Some(dir.path().join("app.log").display().to_string()),
        ..Default::default()
    });
    crate::input::check_logging_identity(&cfg, files, true).unwrap();
    cfg.exporter.csv = csv_config(dir.path(), "").exporter.csv;
    cfg.error = Some(crate::config::ErrorLogConfig {
        file: dir.path().join("errors.log").display().to_string(),
    });
    crate::input::check_logging_identity(&cfg, &[], true).unwrap();
    crate::input::check_logging_identity(&cfg, files, false).unwrap();
    let source = dir.path().join("source.log");
    std::fs::write(&source, format!("bad line\n{SELECT_RECORD}")).unwrap();
    let output = dir.path().join("out.csv");
    std::fs::write(&output, "keep").unwrap();
    crate::input::check_output_identity(&cfg, std::slice::from_ref(&source)).unwrap();
    assert!(crate::input::check_output_identity(&cfg, &[output]).is_err());
    let merged = matched_ids(&cfg, &[source]);
    assert_eq!(merged, std::collections::HashSet::from(["1".to_owned()]));
}

#[test]
fn row_error_storage_stops_at_the_cap() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("broken.log");
    std::fs::write(&file, "malformed").unwrap();
    let cfg = csv_config(dir.path(), "");
    let stats = handle_run(&cfg, true, false, &Arc::default()).unwrap();
    assert_eq!(stats.parse_errors, 1);
    assert!(stats.parse_error_records.is_empty());
}

#[test]
fn input_resolution_prefers_files_and_keeps_nonempty_stream_alive() {
    use super::prepare::resolve_input_files;
    let cfg = Config::default();
    let flag = AtomicBool::new(false);
    let mut data = &b"payload"[..];
    let (files, spool) =
        resolve_input_files(&cfg, vec!["existing".into()], Some(&mut data), &flag).unwrap();
    assert!(spool.is_none());
    assert_eq!(files, [std::path::PathBuf::from("existing")]);
    let (files, spool) = resolve_input_files(&cfg, vec![], Some(&mut data), &flag).unwrap();
    assert_eq!(std::fs::read(&files[0]).unwrap(), b"payload");
    drop(spool);
    assert!(!files[0].exists());
    assert!(resolve_input_files(&cfg, vec![], Some(&mut data), &flag).is_err());
}

#[test]
fn record_loop_distinguishes_recovery_cancellation_and_fatal_errors() {
    use crate::error::{Error, ExportError};
    crate::logging::tests::ensure_test_logger();
    let console = super::progress::Console {
        quiet: true,
        verbose: false,
        pb: None,
    };
    let file = super::progress::FileProgress::start(
        &console,
        std::path::Path::new("data.log"),
        1,
        1,
        &crate::error::ErrorStats::default(),
    );
    for (fatal, cancel, expected) in [(true, false, 1), (false, true, 1023), (false, false, 1024)] {
        let records = (0..1025).map(|i| {
            if i == 0 {
                Err(crate::input::InputParseError::Io(std::io::Error::other(
                    "bad input",
                )))
            } else {
                Ok(crate::model::LogRecord::default())
            }
        });
        let mut calls = 0;
        let mut stats = crate::error::ErrorStats::default();
        super::record::RecordWriter::process_records(
            &file,
            &AtomicBool::new(cancel),
            &mut stats,
            records,
            true,
            |_, _| {
                calls += 1;
                if fatal {
                    return Err(Error::Export(ExportError::Fatal {
                        reason: "abort".into(),
                    }));
                }
                if calls == 1 {
                    return Err(Error::Export(ExportError::WriteFailed {
                        path: "out".into(),
                        reason: "skip".into(),
                    }));
                }
                Ok(())
            },
        );
        assert_eq!(calls, expected);
        assert_eq!(stats.has_fatal(), fatal);
        assert_eq!(stats.parse_errors, 1);
    }
}

#[test]
fn interrupted_prescan_does_not_create_or_truncate_output() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = csv_config(dir.path(), "[filter.include]\nsql = ['SELECT']");
    let path = dir.path().join("source.log");
    let output = dir.path().join("out.csv");
    std::fs::write(&path, SELECT_RECORD).unwrap();
    std::fs::write(&output, "previous export").unwrap();
    let flag = Arc::new(AtomicBool::new(true));
    assert!(matches!(
        super::prepare::scan_transactions(
            &[path],
            &crate::pipeline::filters::transaction::TransactionFilters::new(
                cfg.filter.as_ref().unwrap()
            ),
            &flag
        ),
        Err(crate::error::Error::Interrupted)
    ));
    assert!(matches!(
        handle_run(&cfg, true, false, &flag),
        Err(crate::error::Error::Interrupted)
    ));
    assert_eq!(std::fs::read(output).unwrap(), b"previous export");
}
