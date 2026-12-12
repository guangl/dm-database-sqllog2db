//! SQL 统计分析模块：提供 SQL 标准化、聚合与终端展示。

pub mod aggregate;
pub mod config;
pub mod normalize;
mod percentile;
mod runner;

#[cfg(all(test, feature = "sqllog"))]
#[path = "../../tests/unit/stats/mod.rs"]
mod tests;

pub use runner::run_stats;
pub(crate) use runner::{run_stats_with_detail, stats_files};

// Public re-exports for lib API consumers; may be unused in the bin target.
pub use config::StatsConfig;
