use super::aggregate::{self, StatsAccumulator};
use super::config as stats_config;
use crate::config::Config;
use crate::error::{Error, ErrorStats, ParserError, Result};

/// 执行统计分析：流式扫描日志文件，聚合慢 SQL 与高频 SQL，并打印到终端。
///
/// `top_n` 必须 ≥ 1（由 Phase 51 的 CLI 层保证）。
///
/// # Errors
///
/// 时间范围非法或未找到任何日志文件时返回错误。
pub fn run_stats(cfg: &Config, top_n: u32) -> Result<()> {
    run_stats_with_detail(cfg, top_n, false)
}

pub(crate) fn run_stats_with_detail(cfg: &Config, top_n: u32, verbose: bool) -> Result<()> {
    debug_assert!(top_n >= 1, "top_n must be >= 1 (Phase 51 CLI validation)");
    stats_config::validate_stats_time_range(&cfg.stats)?;
    let log_files = crate::input::InputResolver::configured_files(cfg)?;
    if log_files.is_empty() {
        return Err(Error::Parser(ParserError::NoFilesFound {
            inputs: cfg.sqllog.inputs.clone(),
        }));
    }
    let mut accumulator =
        StatsAccumulator::new(top_n, cfg.stats.from.clone(), cfg.stats.to.clone());
    let mut errors = ErrorStats::default();
    let opened = crate::scanner::scan_files(
        &log_files,
        &mut |idx, record| {
            accumulator.update_from(record, verbose.then_some(idx));
        },
        &mut errors,
    );
    let (parsed, ora) = (accumulator.parsed, accumulator.ora);
    let (slow_rows, frequent_rows) = accumulator.into_ranked_results();
    if slow_rows.is_empty() {
        let reason = if ora == 0 {
            format!("已解析 {parsed} 条记录，其中 [ORA] 为 0 条")
        } else {
            format!("有 {ora} 条 [ORA] 记录，均在所选时间范围之外")
        };
        let failures = if errors.has_errors() {
            format!("，读取或解析失败 {} 次", errors.parse_errors)
        } else {
            String::new()
        };
        println!("已打开 {opened} 个文件，{reason}{failures}。");
    } else {
        print_stats_summary(&slow_rows, &frequent_rows, &log_files);
    }
    Ok(())
}

/// 将统计结果以可读表格打印到终端（stdout）。
///
/// `stats` 是用户显式请求分析结果的命令，因此始终在终端展示摘要。
fn print_stats_summary(
    slow_rows: &[aggregate::RankedSlowSql],
    frequent_rows: &[aggregate::FrequentSqlRow<f32>],
    files: &[std::path::PathBuf],
) {
    /// 截断过长 SQL 文本并压平换行，便于单行展示。
    fn brief(sql: &str) -> String {
        let flat = sql.split_whitespace().collect::<Vec<_>>().join(" ");
        if flat.chars().count() > 80 {
            let truncated: String = flat.chars().take(77).collect();
            format!("{truncated}...")
        } else {
            flat
        }
    }

    println!("\n===== Slow SQL (top {}) =====", slow_rows.len());
    println!("{:>10}  {:<23}  SQL", "elapsed_ms", "timestamp");
    for entry in slow_rows {
        let row = &entry.row;
        if let Some((idx, session)) = &entry.source {
            println!(
                "{:>10}  {:<23}  {}",
                display_ms(row.elapsed_ms),
                row.timestamp,
                row.sql_text
            );
            println!(
                "            file={}  sess_id={session}",
                files[*idx].display()
            );
        } else {
            println!(
                "{:>10}  {:<23}  {}",
                display_ms(row.elapsed_ms),
                row.timestamp,
                brief(&row.sql_text)
            );
        }
    }

    println!("\n===== Frequent SQL (top {}) =====", frequent_rows.len());

    println!("{:>6}  {:>10}  {:>10}  SQL", "count", "avg_ms", "max_ms");
    for row in frequent_rows {
        println!(
            "{:>6}  {:>10}  {:>10}  {}",
            row.call_count,
            display_ms(row.avg_elapsed_ms),
            display_ms(row.max_elapsed_ms),
            brief(&row.normalized_sql)
        );
    }
    println!();
}

/// Whole milliseconds stay compact; fractional durations show microsecond precision.
fn display_ms(value: f32) -> String {
    let mut text = format!("{value:.3}");
    if text.ends_with(".000") {
        text.truncate(text.len() - 4);
    }
    text
}
