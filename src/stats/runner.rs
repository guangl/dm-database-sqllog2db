//! Resolve inputs and collect one report in a single scan.

use super::aggregate::StatsAccumulator;
use super::config::{ReportOptions, StatsConfig, validate_stats_time_range};
use super::report::Report;
use crate::config::Config;
use crate::domain::time_range::TimeRange;
use crate::error::{Error, ErrorStats, ParserError, Result};

/// 执行统计分析：流式扫描日志文件，按调用次数和 P95 耗时列出 SQL 模式。
///
/// `top_n` 必须 ≥ 1。
///
/// # Errors
///
/// 时间范围非法或未找到任何日志文件时返回错误。
pub fn run_stats(cfg: &Config, top_n: u32) -> Result<()> {
    let stats = cfg.stats.with_overrides(Some(top_n), TimeRange::default());
    run_stats_with_detail(cfg, stats, ReportOptions::default())
}

pub(crate) fn run_stats_with_detail(
    cfg: &Config,
    stats: StatsConfig,
    options: ReportOptions,
) -> Result<()> {
    let report = collect_report(cfg, stats, options)?;
    print!("{report}");
    Ok(())
}

pub(super) fn collect_report(
    cfg: &Config,
    stats: StatsConfig,
    options: ReportOptions,
) -> Result<Report> {
    debug_assert!(stats.top_n() >= 1, "top_n must be >= 1");
    validate_stats_time_range(&stats)?;
    let files = crate::input::configured_files(cfg)?;
    if files.is_empty() {
        return Err(Error::Parser(ParserError::NoFilesFound {
            inputs: cfg.sqllog.inputs.clone(),
        }));
    }
    let mut accumulator = StatsAccumulator::for_report(stats, options.show_slow());
    let mut errors = ErrorStats::default();
    let opened = crate::scanner::scan_files(
        &files,
        &mut |idx, record, source_us| {
            accumulator.update_from(record, options.verbose.then_some(idx), source_us);
        },
        &mut errors,
    );
    Ok(Report {
        results: accumulator.finish(),
        files,
        opened,
        parse_errors: errors.parse_errors,
        options,
    })
}
