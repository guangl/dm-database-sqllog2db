//! Stats 子命令入口，合并 CLI 与配置中的统计选项。

use crate::config::Config;
use crate::domain::time_range::TimeRange;
use crate::error::Result;
use crate::stats::config::{RankBy, ReportOptions};

/// Handle the `stats` subcommand.
///
/// Merges CLI args with config values using priority: CLI > config > default.
/// `top` defaults to 20 when neither CLI nor config provides a value.
/// `cfg` must already have verbosity applied before calling this function.
///
/// # Errors
///
/// 时间范围格式非法或未找到任何日志文件时返回错误。
pub fn handle_stats(
    cfg: &Config,
    top: Option<u32>,
    from: Option<String>,
    to: Option<String>,
) -> Result<()> {
    handle_stats_with_detail(cfg, top, TimeRange { from, to }, false, RankBy::Count, 1)
}

pub(super) fn handle_stats_with_detail(
    cfg: &Config,
    top: Option<u32>,
    range: TimeRange,
    verbose: bool,
    rank_by: RankBy,
    min_calls: u64,
) -> Result<()> {
    let stats = cfg.stats.with_overrides(top, range);
    log::info!(
        "stats: top={} from={:?} to={:?}",
        stats.top_n(),
        stats.from,
        stats.to
    );
    let options = ReportOptions {
        verbose,
        rank_by,
        min_calls,
    };
    crate::stats::run_stats_with_detail(cfg, stats, options)
}

#[cfg(test)]
#[path = "../../tests/unit/cli/stats.rs"]
mod tests;
