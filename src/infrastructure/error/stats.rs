//! Error counts and bounded details for a complete export.
use std::collections::HashMap;
use std::path::Path;

/// 解析错误的分类枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    EncodingError,
    FieldMissing,
    ParseFailed,
}

impl ErrorKind {
    #[must_use]
    pub fn kind_display(self) -> &'static str {
        match self {
            Self::EncodingError => "encoding_error",
            Self::FieldMissing => "field_missing",
            Self::ParseFailed => "parse_failed",
        }
    }
}

/// 单条解析错误的详细记录。
#[derive(Debug, Clone)]
pub struct ParseErrorRecord {
    /// Zero when the diagnostic has no separate source line.
    pub line_number: u64,
    pub raw_truncated: String,
    pub kind: ErrorKind,
}

/// Accumulated error statistics for a processing run.
#[derive(Debug, Default, Clone)]
pub struct ErrorStats {
    pub total_errors: usize,
    pub parse_errors: usize,
    pub export_errors: usize,
    pub fatal_error: Option<String>,
    pub by_type: HashMap<ErrorKind, u64>,
    pub filtered_out: u64,
    pub parse_error_records: Vec<ParseErrorRecord>,
    pub records_exported: usize, // 累计成功导出的记录数
}

impl ErrorStats {
    pub(crate) const MAX_PARSE_RECORDS: usize = 10_000;

    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.total_errors > 0
    }

    #[must_use]
    pub fn has_fatal(&self) -> bool {
        self.fatal_error.is_some()
    }

    pub fn add_parse_error(&mut self) {
        self.total_errors += 1;
        self.parse_errors += 1;
    }

    pub(crate) fn record_parse_failure(
        &mut self,
        path: &Path,
        error: &impl std::fmt::Display,
        capture: bool,
    ) {
        self.add_parse_error();
        *self.by_type.entry(ErrorKind::ParseFailed).or_default() += 1;
        if capture && self.parse_error_records.len() < Self::MAX_PARSE_RECORDS {
            self.parse_error_records.push(ParseErrorRecord {
                line_number: 0,
                raw_truncated: format!("{}: {:.512}", path.display(), error.to_string()),
                kind: ErrorKind::ParseFailed,
            });
        }
    }

    pub(crate) fn count(&self, kind: ErrorKind) -> u64 {
        self.by_type.get(&kind).copied().unwrap_or_default()
    }

    pub fn add_export_error(&mut self) {
        self.total_errors += 1;
        self.export_errors += 1;
    }

    pub fn set_fatal(&mut self, msg: String) {
        self.fatal_error = Some(msg);
    }

    pub fn merge(&mut self, other: &ErrorStats) {
        self.total_errors += other.total_errors;
        self.parse_errors += other.parse_errors;
        self.export_errors += other.export_errors;
        if self.fatal_error.is_none() && other.fatal_error.is_some() {
            self.fatal_error.clone_from(&other.fatal_error);
        }
        for (kind, count) in &other.by_type {
            *self.by_type.entry(*kind).or_insert(0) += count;
        }
        self.filtered_out += other.filtered_out;
        self.records_exported += other.records_exported;
        let remaining_cap = Self::MAX_PARSE_RECORDS.saturating_sub(self.parse_error_records.len());
        if remaining_cap > 0 {
            self.parse_error_records.extend(
                other
                    .parse_error_records
                    .iter()
                    .take(remaining_cap)
                    .cloned(),
            );
        }
    }
}
