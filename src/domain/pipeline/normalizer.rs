//! Parameter parsing, SQL substitution and per-session record correlation.

use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;

use crate::model::LogRecord;

mod params;
mod placeholders;

pub use params::{ParamValue, parse_params};
use placeholders::apply_params_into;
pub use placeholders::count_placeholders;

/// `[replace_parameters]` 配置段
#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct NormalizeConfig {
    /// 需要回填参数的 SQL 日志标签。默认仅处理查询语句。
    #[serde(default = "default_tags")]
    pub tags: Vec<String>,

    /// 显式声明 SQL 中使用的占位符列表，例如 `["?"]` 或 `[":1"]`。
    /// - 只含 `"?"` → 仅匹配 `?` 顺序占位符
    /// - 只含 `:N` 风格（如 `":1"`）→ 仅匹配 `:N` 序号占位符
    /// - 空数组（默认）或同时声明两种风格 → 自动检测
    #[serde(default)]
    pub placeholders: Vec<String>,
}

fn default_tags() -> Vec<String> {
    vec!["SEL".to_string()]
}

impl Default for NormalizeConfig {
    fn default() -> Self {
        Self {
            tags: default_tags(),
            placeholders: Vec::new(),
        }
    }
}

impl NormalizeConfig {
    /// 将 `placeholders` 列表转换为 `compute_normalized` 所需的 `placeholder_override`：
    /// - `None`        → 自动检测
    /// - `Some(false)` → 强制 `?` 风格
    /// - `Some(true)`  → 强制 `:N` 风格
    #[must_use]
    pub fn placeholder_override(&self) -> Option<bool> {
        let has_question = self.placeholders.iter().any(|p| p == "?");
        let has_colon = self.placeholders.iter().any(|p| {
            p.starts_with(':') && p[1..].chars().next().is_some_and(|c| c.is_ascii_digit())
        });
        match (has_question, has_colon) {
            (true, false) => Some(false),
            (false, true) => Some(true),
            _ => None,
        }
    }
}

/// Bindings indexed by session and statement. The transaction ID can change
/// between binding and execution under autocommit.
pub type ParamBuffer = HashMap<String, HashMap<String, Arc<Vec<ParamValue>>>>;

/// Reuse the substitution buffer across files while keeping bindings file-local.
pub(crate) struct Normalizer<'a> {
    tags: &'a [String],
    placeholder: Option<bool>,
    params: ParamBuffer,
    scratch: Vec<u8>,
}

impl<'a> Normalizer<'a> {
    pub(crate) fn new(options: &'a NormalizeConfig) -> Self {
        Self {
            tags: &options.tags,
            placeholder: options.placeholder_override(),
            params: ParamBuffer::new(),
            scratch: Vec::with_capacity(4096),
        }
    }

    pub(crate) fn reset(&mut self) {
        self.params.clear();
    }

    pub(crate) fn observe_filtered(&mut self, record: &LogRecord) {
        cache_params(record, &record.sql, &mut self.params);
    }

    pub(crate) fn normalized_sql(&mut self, record: &LogRecord) -> Option<&str> {
        if self.params.is_empty() && record.tag.is_some() {
            return None;
        }
        compute_normalized(
            record,
            &record.sql,
            &mut self.params,
            self.tags,
            self.placeholder,
            &mut self.scratch,
        )
    }
}

/// Remember untagged binding records, including those hidden by an export filter.
fn cache_params(record: &LogRecord, sql: &str, buffer: &mut ParamBuffer) {
    if record.tag.is_some() || !sql.starts_with("PARAMS(") {
        return;
    }
    if let Some(params) = parse_params(sql) {
        buffer
            .entry(record.sess_id.clone())
            .or_default()
            .insert(record.statement.clone(), Arc::new(params));
    } else if let Some(statements) = buffer.get_mut(&record.sess_id) {
        // A failed rebind supersedes the old values for this statement only.
        statements.remove(&record.statement);
    }
}

/// Cache an untagged PARAMS record or expand a configured execution tag with
/// the bindings for its session and statement. A successful expansion borrows
/// the caller's reusable `scratch` buffer.
///
/// `placeholder_override` selects numbered (`Some(true)`) or sequential
/// (`Some(false)`) substitution. By default, a positive numbered placeholder
/// takes precedence over a question mark.
///
/// # Panics
///
/// Panics if the internal substitution routine produces invalid UTF-8.
pub fn compute_normalized<'a>(
    record: &LogRecord,
    pm_sql: &str,
    buffer: &mut ParamBuffer,
    tags: &[String],
    placeholder_override: Option<bool>,
    scratch: &'a mut Vec<u8>,
) -> Option<&'a str> {
    let Some(tag) = &record.tag else {
        cache_params(record, pm_sql, buffer);
        return None;
    };
    if !tags.contains(tag) {
        return None;
    }

    let params = buffer
        .get(record.sess_id.as_str())?
        .get(record.statement.as_str())?;
    let (placeholder_count, detected_colon) =
        placeholders::count_for_style(pm_sql, placeholder_override);
    if placeholder_count == 0 {
        return None;
    }
    if params.len() != placeholder_count {
        log::warn!(
            "replace_parameters: param count mismatch (params={}, placeholders={}) for sql: {}",
            params.len(),
            placeholder_count,
            pm_sql
                .char_indices()
                .nth(80)
                .map_or(pm_sql, |(i, _)| &pm_sql[..i])
        );
        return None;
    }

    apply_params_into(
        pm_sql,
        params,
        placeholder_override.unwrap_or(detected_colon),
        scratch,
    );
    Some(std::str::from_utf8(scratch).expect("apply_params_into produced invalid UTF-8"))
}

#[cfg(test)]
#[path = "../../../tests/unit/domain/pipeline/normalizer.rs"]
mod tests;
