//! 统计范围、排行方式与报告选项。

use crate::domain::time_range::TimeRange;

/// Ranking metric for normalized SQL patterns in the stats report.
#[derive(Debug, Clone, Copy, Default, clap::ValueEnum)]
pub enum RankBy {
    /// Show the most frequent SQL patterns and the patterns with the highest P95.
    #[default]
    Count,
    /// Show SQL patterns with the highest 95th-percentile execution time.
    P95,
    /// Show patterns with the highest cumulative execution time and the slowest individual executions.
    TotalTime,
}

/// Stats 子命令的配置字段：起止时间（可选）与 top-N 数量（可选）。
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct StatsConfig {
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub top: Option<u32>,
}

impl StatsConfig {
    /// Only copy bounds that were not supplied by the caller.
    pub(crate) fn with_overrides(&self, top: Option<u32>, range: TimeRange) -> Self {
        Self {
            top: top.or(self.top),
            from: range.from.or_else(|| self.from.clone()),
            to: range.to.or_else(|| self.to.clone()),
        }
    }

    pub(crate) fn top_n(&self) -> u32 {
        self.top.unwrap_or(20)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ReportOptions {
    pub verbose: bool,
    pub rank_by: RankBy,
    pub min_calls: u64,
}

impl Default for ReportOptions {
    fn default() -> Self {
        Self {
            verbose: false,
            rank_by: RankBy::Count,
            min_calls: 1,
        }
    }
}

impl ReportOptions {
    /// The scan and the report must agree on whether to track individual executions.
    pub(super) fn show_slow(self) -> bool {
        self.verbose || matches!(self.rank_by, RankBy::TotalTime)
    }
}

/// 验证 `StatsConfig` 的 from/to 字段格式；供 `Config::validate` 和 `run_stats` 共用（IN-02）。
///
/// # Errors
///
/// from/to 不符合 `YYYY-MM-DD[ HH:MM:SS]` 格式，或 from 晚于 to 时返回错误。
pub fn validate_stats_time_range(stats: &StatsConfig) -> crate::error::Result<()> {
    if stats.top == Some(0) {
        return Err(crate::error::ConfigError::InvalidValue {
            field: "stats.top".into(),
            value: "0".into(),
            reason: "must be at least 1".into(),
        }
        .into());
    }
    crate::domain::time_range::validate_bounds(
        stats.from.as_deref(),
        stats.to.as_deref(),
        "stats.from",
        "stats.to",
    )
}

pub use crate::domain::time_range::validate_time_str;

#[cfg(test)]
#[path = "../../tests/unit/stats/config.rs"]
mod tests;
