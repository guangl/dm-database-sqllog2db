use super::aggregate::{self, StatsAccumulator};
use super::config::{RankBy, StatsConfig};
use crate::config::Config;
use crate::error::{Error, ErrorStats, ParserError, Result};
use std::borrow::Cow;
use std::path::PathBuf;

/// 执行统计分析：流式扫描日志文件，按调用次数和 P95 耗时列出 SQL 模式。
///
/// `top_n` 必须 ≥ 1。
///
/// # Errors
///
/// 时间范围非法或未找到任何日志文件时返回错误。
pub fn run_stats(cfg: &Config, top_n: u32) -> Result<()> {
    let mut options = cfg.stats.clone();
    options.top = Some(top_n);
    options.validate()?;
    let files = stats_files(cfg, None)?;
    run_stats_with_detail(&files, &options, false, RankBy::Count, 1);
    Ok(())
}

pub(crate) fn stats_files(
    cfg: &Config,
    config_path: Option<&std::path::Path>,
) -> Result<Vec<PathBuf>> {
    let log_files = crate::input::configured_files(cfg, crate::input::Purpose::Stats, config_path)?;
    if log_files.is_empty() {
        return Err(Error::Parser(ParserError::NoFilesFound {
            inputs: cfg.sqllog.inputs.clone(),
        }));
    }
    Ok(log_files)
}

pub(crate) fn run_stats_with_detail(
    log_files: &[PathBuf],
    options: &StatsConfig,
    verbose: bool,
    rank_by: RankBy,
    min_calls: u64,
) {
    let top_n = options.top.unwrap_or(20);
    log::info!(
        "stats: top={top_n} from={:?} to={:?}",
        options.from,
        options.to
    );
    let show_slow = verbose || matches!(rank_by, RankBy::TotalTime);
    let mut accumulator =
        StatsAccumulator::for_report(top_n, options.from.clone(), options.to.clone(), show_slow);
    let mut errors = ErrorStats::default();
    let opened = crate::scanner::scan_files(
        log_files,
        &mut |idx, record, source_us| {
            accumulator.update_from(record, verbose.then_some(idx), source_us);
        },
        &mut errors,
    );
    let (parsed, ora) = (accumulator.parsed, accumulator.ora);
    let missing_timing = accumulator.missing_timing;
    let results = accumulator.finish();
    if results.patterns.is_empty() {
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
        if show_slow {
            print_slow_sql(&results.slow, log_files);
        }
        let mut approximate_p95 = print_pattern_stats(&results, rank_by, min_calls, verbose);
        if matches!(rank_by, RankBy::Count) {
            approximate_p95 |= print_pattern_stats(&results, RankBy::P95, min_calls, verbose);
        }
        if approximate_p95 {
            println!(
                "有效耗时样本超过 {} 次的 SQL 模式使用近似 P95，分桶相对误差小于 0.8%。",
                super::percentile::EXACT_LIMIT
            );
        }
        if missing_timing > 0 {
            println!("耗时统计已跳过 {missing_timing} 条缺少有效执行耗时的 [ORA] 记录。");
        }
    }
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

fn print_pattern_stats(
    results: &aggregate::StatsResults,
    rank_by: RankBy,
    min_calls: u64,
    verbose: bool,
) -> bool {
    let rows = results.top_patterns(rank_by, min_calls);
    let n = rows.len();
    let title = match rank_by {
        RankBy::Count => "Frequent SQL",
        RankBy::P95 => "P95 SQL",
        RankBy::TotalTime => "Total SQL time",
    };
    println!("\n===== {title} (top {n}) =====");
    if rows.is_empty() {
        match rank_by {
            RankBy::Count => println!("没有调用次数达到 {min_calls} 次的 SQL 模式。"),
            RankBy::P95 | RankBy::TotalTime => {
                println!("没有调用次数达到 {min_calls} 次且有有效耗时的 SQL 模式。");
            }
        }
        return false;
    }
    if matches!(rank_by, RankBy::TotalTime) {
        println!(
            "{:>12}  {:>8}  {:>6}  {:>10}  {:>10}  {:>10}  SQL",
            "total_ms", "pct_time", "count", "avg_ms", "max_ms", "p95_ms"
        );
    } else {
        println!(
            "{:>6}  {:>10}  {:>11}  {:>10}  {:>10}  SQL",
            "count", "p95_ms", "timed_count", "avg_ms", "max_ms"
        );
    }
    let mut approximate_p95 = false;
    for row in rows {
        let stats = &row.stats;
        approximate_p95 |= stats.timed_count > super::percentile::EXACT_LIMIT as u64;
        let avg = optional_ms((stats.timed_count > 0).then(|| stats.avg_elapsed_ms()));
        let max = optional_ms((stats.timed_count > 0).then_some(stats.max_elapsed_us / 1000.0));
        let p95 = optional_ms(row.p95_us.map(|us| us / 1000.0));
        let sql = if verbose {
            Cow::Borrowed(row.sql.as_str())
        } else {
            Cow::Owned(brief(&row.sql))
        };
        if matches!(rank_by, RankBy::TotalTime) {
            let percent = if results.total_elapsed_us > 0.0 {
                stats.total_elapsed_us / results.total_elapsed_us * 100.0
            } else {
                0.0
            };
            println!(
                "{:>12}  {percent:>8.2}  {:>6}  {avg:>10}  {max:>10}  {p95:>10}  {sql}",
                display_ms(stats.ranked_total_us() / 1000.0),
                stats.timed_count
            );
        } else {
            println!(
                "{:>6}  {p95:>10}  {:>11}  {avg:>10}  {max:>10}  {sql}",
                stats.call_count, stats.timed_count
            );
        }
    }
    println!();
    approximate_p95
}

fn optional_ms(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), display_ms)
}

/// Whole milliseconds stay compact; fractional durations show microsecond precision.
fn display_ms(value: impl Into<f64>) -> String {
    let mut text = format!("{:.3}", value.into());
    if text.ends_with(".000") {
        text.truncate(text.len() - 4);
    }
    text
}
