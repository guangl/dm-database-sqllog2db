use serde::Deserialize;

use super::serde_helpers::{TrxidSet, non_negative_finite_ms, nonempty_set};

/// 过滤只分保留和排除两组；配置条件自动生效。
#[derive(Debug, Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct FiltersFeature {
    #[serde(default)]
    pub include: IncludeFilters,
    #[serde(default)]
    pub exclude: ExcludeFilters,
}

#[derive(Debug, Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct IncludeFilters {
    #[serde(default)]
    pub sql: Option<Vec<String>>,
    #[serde(default, deserialize_with = "nonempty_set")]
    pub exec_ids: Option<std::collections::HashSet<i64>>,
    #[serde(default, deserialize_with = "non_negative_finite_ms")]
    pub min_runtime_ms: Option<f32>,
    pub min_row_count: Option<u32>,
    pub users: Option<Vec<String>>,
    pub ips: Option<Vec<String>>,
    pub sessions: Option<Vec<String>>,
    pub threads: Option<Vec<String>>,
    pub apps: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    pub start_ts: Option<String>,
    pub end_ts: Option<String>,
    #[serde(default, deserialize_with = "nonempty_set")]
    pub trxids: Option<TrxidSet>,
}

impl IncludeFilters {
    #[must_use]
    pub fn has_filters(&self) -> bool {
        self.users.as_ref().is_some_and(|v| !v.is_empty())
            || self.ips.as_ref().is_some_and(|v| !v.is_empty())
            || self.sessions.as_ref().is_some_and(|v| !v.is_empty())
            || self.threads.as_ref().is_some_and(|v| !v.is_empty())
            || self.apps.as_ref().is_some_and(|v| !v.is_empty())
            || self.tags.as_ref().is_some_and(|v| !v.is_empty())
            || self.start_ts.is_some()
            || self.end_ts.is_some()
            || self.trxids.is_some()
    }
}

#[derive(Debug, Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct ExcludeFilters {
    #[serde(default)]
    pub sql: Option<Vec<String>>,
    #[serde(default, deserialize_with = "nonempty_set")]
    pub exec_ids: Option<std::collections::HashSet<i64>>,
    #[serde(default, deserialize_with = "non_negative_finite_ms")]
    pub min_runtime_ms: Option<f32>,
    pub min_row_count: Option<u32>,
    pub users: Option<Vec<String>>,
    pub ips: Option<Vec<String>>,
    pub sessions: Option<Vec<String>>,
    pub threads: Option<Vec<String>>,
    pub apps: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
}

impl ExcludeFilters {
    #[must_use]
    pub fn has_filters(&self) -> bool {
        self.users.as_ref().is_some_and(|v| !v.is_empty())
            || self.ips.as_ref().is_some_and(|v| !v.is_empty())
            || self.sessions.as_ref().is_some_and(|v| !v.is_empty())
            || self.threads.as_ref().is_some_and(|v| !v.is_empty())
            || self.apps.as_ref().is_some_and(|v| !v.is_empty())
            || self.tags.as_ref().is_some_and(|v| !v.is_empty())
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/domain/pipeline/filters/types.rs"]
mod tests;
