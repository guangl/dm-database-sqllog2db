//! Domain records shared by every parser, filter and exporter.
//!
//! Parser crates are intentionally kept behind the streaming adapters. This prevents a new
//! input format from forcing changes through the processing and export layers.

/// Integer duration for export, in the unit recorded by the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceDuration {
    Milliseconds(i64),
    Microseconds(i64),
}

/// A normalized log record used by the application pipeline.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LogRecord {
    /// Timestamp in the source log's display format.
    pub ts: String,
    /// Source-specific category, such as `SEL`, `ORA` or `execute`.
    pub tag: Option<String>,
    /// Execution point, when the source provides one.
    pub ep: u8,
    /// Session identifier.
    pub sess_id: String,
    /// Thread identifier.
    pub thrd_id: String,
    /// Database user, when available.
    pub username: String,
    /// Transaction or source execution identifier. Empty when unavailable.
    pub trxid: String,
    /// Statement or method identifier.
    pub statement: String,
    /// Application or driver name.
    pub appname: String,
    /// Client IP address, when available.
    pub client_ip: String,
    /// SQL text or the best source representation of the event.
    pub sql: String,
    /// Execution time in milliseconds.
    pub exectime: f32,
    /// Original unit and value for export. Missing durations have no value in either column.
    pub source_duration: Option<SourceDuration>,
    /// Affected row count, when available.
    pub rowcount: u32,
    /// Execution identifier, when available.
    pub exec_id: i64,
}

pub(crate) const JDBC_PREFIX: &str = "\0jdbc:";
pub(crate) const PROVIDER_PREFIX: &str = "\0provider:";

impl LogRecord {
    // Driver execution IDs and server transaction IDs are different namespaces.
    // Only the internal prescan key carries the prefix, never exported values.
    pub(crate) fn transaction_id(&self) -> &str {
        self.trxid
            .strip_prefix(JDBC_PREFIX)
            .or_else(|| self.trxid.strip_prefix(PROVIDER_PREFIX))
            .unwrap_or(&self.trxid)
    }

    pub(crate) fn exec_time_ms(&self) -> Option<i64> {
        match self.source_duration {
            Some(SourceDuration::Milliseconds(value)) => Some(value),
            _ => None,
        }
    }

    pub(crate) fn exec_time_us(&self) -> Option<i64> {
        match self.source_duration {
            Some(SourceDuration::Microseconds(value)) => Some(value),
            _ => None,
        }
    }
}

/// Convert a source or aggregated duration to its integer representation.
#[expect(
    clippy::cast_possible_truncation,
    reason = "round first, then saturate to the integer export type"
)]
pub(crate) fn rounded_duration(value: impl Into<f64>) -> i64 {
    let value = value.into();
    if value.is_finite() {
        value.round() as i64
    } else {
        0
    }
}

#[cfg(test)]
#[path = "../../tests/unit/domain/model.rs"]
mod tests;
