use super::aggregate::{self, StatsAccumulator};
use super::config::{RankBy, validate_stats_time_range};
use crate::config::Config;
use crate::error::{Error, ErrorStats, ParserError, Result};
use std::borrow::Cow;

/// 执行统计分析：流式扫描日志文件，聚合慢 SQL 与高频 SQL，并打印到终端。
///
/// `top_n` 必须 ≥ 1（由 Phase 51 的 CLI 层保证）。
///
/// # Errors
///
/// 时间范围非法或未找到任何日志文件时返回错误。
pub fn run_stats(cfg: &Config, top_n: u32) -> Result<()> {
    run_stats_with_detail(cfg, top_n, false, RankBy::Count)
}

pub(crate) fn run_stats_with_detail(
    cfg: &Config,
    top_n: u32,
    verbose: bool,
    rank_by: RankBy,
) -> Result<()> {
    debug_assert!(top_n >= 1, "top_n must be >= 1 (Phase 51 CLI validation)");
    validate_stats_time_range(&cfg.stats)?;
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
        &mut |idx, record, source_us| {
            let elapsed_us = match rank_by {
                RankBy::Count => Some(f64::from(record.exectime) * 1000.0),
                RankBy::TotalTime => source_us,
            };
            accumulator.update_from(record, verbose.then_some(idx), elapsed_us);
        },
        &mut errors,
    );
    let (parsed, ora) = (accumulator.parsed, accumulator.ora);
    let missing_timing = accumulator.missing_timing;
    let results = accumulator.into_ranked_results(rank_by);
    if results.slow.is_empty() {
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
        print_slow_sql(&results.slow, &log_files);
        print_pattern_stats(&results, rank_by, verbose);
        if missing_timing > 0 {
            println!("累计耗时榜已跳过 {missing_timing} 条缺少有效执行耗时的 [ORA] 记录。");
        }
    }
    Ok(())
}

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

fn print_slow_sql(slow_rows: &[aggregate::RankedSlowSql], files: &[std::path::PathBuf]) {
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
}

fn print_pattern_stats(results: &aggregate::RankedResults, rank_by: RankBy, verbose: bool) {
    let n = results.patterns.len();
    match rank_by {
        RankBy::Count => println!("\n===== Frequent SQL (top {n}) ====="),
        RankBy::TotalTime => {
            println!("\n===== Total SQL time (top {n}) =====");
            print!("{:>12}  {:>8}  ", "total_ms", "pct_time");
        }
    }
    println!("{:>6}  {:>10}  {:>10}  SQL", "count", "avg_ms", "max_ms");
    for (sql, stats) in &results.patterns {
        if let RankBy::TotalTime = rank_by {
            let percent = if results.total_elapsed_us > 0.0 {
                stats.total_elapsed_us / results.total_elapsed_us * 100.0
            } else {
                0.0
            };
            print!(
                "{:>12}  {percent:>8.2}  ",
                display_ms(stats.ranked_total_us() / 1000.0)
            );
        }
        println!(
            "{:>6}  {:>10}  {:>10}  {}",
            stats.call_count,
            display_ms(stats.avg_elapsed_ms()),
            display_ms(stats.max_elapsed_us / 1000.0),
            if verbose {
                Cow::Borrowed(sql.as_str())
            } else {
                Cow::Owned(brief(sql))
            },
        );
    }
    println!();
}

/// Whole milliseconds stay compact; fractional durations show microsecond precision.
fn display_ms(value: impl Into<f64>) -> String {
    let mut text = format!("{:.3}", value.into());
    if text.ends_with(".000") {
        text.truncate(text.len() - 4);
    }
    text
}
