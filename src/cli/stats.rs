//! Merge CLI overrides before validating and running the statistics report.

use crate::config::{Config, StatsConfig};
use crate::error::Result;
use crate::stats::config::RankBy;

pub(super) fn execute(
    source: super::opts::SourceArgs,
    top: Option<u32>,
    rank_by: RankBy,
    min_calls: u64,
    quiet: bool,
    verbose: bool,
) -> Result<()> {
    let super::runtime::Source {
        mut cfg,
        range,
        config_path,
    } = super::runtime::load_source(source)?;
    cfg.stats = merge_stats_options(&cfg, top, range.from, range.to);
    cfg.validate_for_stats()?;
    let files = crate::stats::stats_files(&cfg, Some(&config_path))?;
    super::runtime::init_config_logging(&mut cfg, verbose, quiet)?;
    crate::stats::run_stats_with_detail(&files, &cfg.stats, verbose, rank_by, min_calls);
    Ok(())
}

fn merge_stats_options(
    cfg: &Config,
    cli_top: Option<u32>,
    cli_from: Option<String>,
    cli_to: Option<String>,
) -> StatsConfig {
    StatsConfig {
        top: cli_top.or(cfg.stats.top),
        from: cli_from.or_else(|| cfg.stats.from.clone()),
        to: cli_to.or_else(|| cfg.stats.to.clone()),
    }
}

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
    let options = merge_stats_options(cfg, top, from, to);
    options.validate()?;
    let files = crate::stats::stats_files(cfg, None)?;
    crate::stats::run_stats_with_detail(&files, &options, false, RankBy::Count, 1);
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/cli/stats.rs"]
mod tests;
