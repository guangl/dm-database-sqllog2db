//! Stats 子命令配置：时间段过滤字段与时间格式验证工具函数。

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
    pub(crate) fn validate(&self) -> crate::error::Result<()> {
        if self.top == Some(0) {
            return Err(crate::error::ConfigError::InvalidValue {
                field: "stats.top".into(),
                value: "0".into(),
                reason: "top must be at least 1".into(),
            }
            .into());
        }
        validate_stats_time_range(self)
    }
}

/// 验证 `StatsConfig` 的 from/to 字段格式；供 `Config::validate` 和 `run_stats` 共用（IN-02）。
///
/// # Errors
///
/// from/to 不符合 `YYYY-MM-DD[ HH:MM:SS]` 格式，或 from 晚于 to 时返回错误。
pub fn validate_stats_time_range(stats: &StatsConfig) -> crate::error::Result<()> {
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
