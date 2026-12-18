//! Exporter 模块：导出器 trait、统计、后端管理器、共享工具。

pub mod csv;
pub mod parquet;

mod database;
mod fields;
mod manager;

#[cfg(test)]
#[path = "../../../tests/unit/infrastructure/output/mod.rs"]
mod tests;

pub(crate) use csv::CsvExporter;
pub(crate) use manager::ExporterManager;
pub(crate) use parquet::ParquetExporter;

use crate::error::{Error, ExportError, Result};
use crate::infrastructure::io_diagnostic;
use crate::model::LogRecord;
use std::path::Path;

/// 所有导出器必须实现的接口
pub trait Exporter {
    /// 初始化导出目标（创建文件）。
    ///
    /// # Errors
    ///
    /// 输出目标创建或打开失败时返回错误（由具体实现决定，如文件 IO）。
    fn initialize(&mut self) -> Result<()>;

    /// 导出单条记录。
    ///
    /// # Errors
    ///
    /// 写出失败时返回错误（如磁盘写入失败）。
    fn export(&mut self, sqllog: &LogRecord) -> Result<()>;

    /// 流式导出单条记录，同时附带 `normalized_sql`（流式路径，无需 batch）。
    /// 默认实现忽略 normalized，调用 `export`。
    ///
    /// # Errors
    ///
    /// 同 [`Exporter::export`]：写出失败时返回错误。
    fn export_one_normalized(
        &mut self,
        sqllog: &LogRecord,
        normalized: Option<&str>,
    ) -> Result<()> {
        let _ = normalized;
        self.export(sqllog)
    }

    /// 热路径：使用已解析的统一记录直接导出。
    /// `include_pm` 控制是否写入性能指标列（仅 CSV 路径有意义）。
    /// 所有字段都已在适配边界物化，`meta`/`pm` 参数取消。
    ///
    /// # Errors
    ///
    /// 同 [`Exporter::export`]：写出失败时返回错误。
    fn export_one_preparsed(
        &mut self,
        sqllog: &LogRecord,
        include_pm: bool,
        normalized: Option<&str>,
    ) -> Result<()> {
        let _ = include_pm;
        self.export_one_normalized(sqllog, normalized)
    }

    /// 结束导出：flush 缓冲并关闭输出目标。
    ///
    /// # Errors
    ///
    /// 缓冲落盘或事务提交失败时返回错误。
    fn finalize(&mut self) -> Result<()>;

    fn stats_snapshot(&self) -> Option<ExportStats> {
        None
    }
}

/// 导出统计
#[derive(Debug, Default, Clone, Copy)]
pub struct ExportStats {
    pub exported: usize,
    pub skipped: usize,
    pub failed: usize,
    pub flush_operations: usize,
    pub last_flush_size: usize,
}

impl ExportStats {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn flush_summary(self) -> String {
        if self.flush_operations > 0 {
            format!(
                " | flushed: {} times (recent {} entries)",
                self.flush_operations, self.last_flush_size
            )
        } else {
            String::new()
        }
    }

    pub fn record_success(&mut self) {
        self.exported += 1;
    }

    #[must_use]
    pub fn total(&self) -> usize {
        self.exported + self.skipped + self.failed
    }
}

/// 去除 IPv4-mapped IPv6 地址前缀（如 `::ffff:192.168.1.1` → `192.168.1.1`）
#[inline]
#[must_use]
pub(crate) fn strip_ip_prefix(ip: &str) -> &str {
    const PREFIX: &str = "::ffff:";
    // 快速路径：IPv4 地址以数字开头，不以 ':' 开头，直接返回
    if ip.as_bytes().first() != Some(&b':') {
        return ip;
    }
    if ip.len() > PREFIX.len()
        && ip.as_bytes()[..PREFIX.len()].eq_ignore_ascii_case(PREFIX.as_bytes())
    {
        &ip[PREFIX.len()..]
    } else {
        ip
    }
}

fn write_error(path: &Path, reason: impl Into<String>) -> Error {
    Error::Export(ExportError::WriteFailed {
        path: path.to_path_buf(),
        reason: reason.into(),
    })
}

fn write_failure<'a, E: std::error::Error + 'static>(
    path: &'a Path,
    operation: &'static str,
) -> impl FnOnce(E) -> Error + 'a {
    move |source| {
        write_error(
            path,
            format!(
                "{operation} failed: {}",
                io_diagnostic::describe_source(&source)
            ),
        )
    }
}

/// 确保输出文件的父目录存在
pub(crate) fn ensure_parent_dir(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.exists()) {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}
