use super::fields::Projection;
use super::{CsvExporter, ExportStats, Exporter, ParquetExporter};
use crate::config::Config;
use crate::config::exporter::ActiveExporter;
use crate::error::{ConfigError, Result};
use crate::model::LogRecord;
use log::info;

/// Owns the selected backend and dispatches export operations directly.
pub(crate) enum ExporterManager {
    Parquet(Box<ParquetExporter>),
    Csv(Box<CsvExporter>),
}

impl std::fmt::Debug for ExporterManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExporterManager")
            .field("exporter", &self.name())
            .finish()
    }
}

impl ExporterManager {
    /// 从已构建的 `CsvExporter` 创建管理器（测试辅助构造器）。
    #[cfg(test)]
    #[must_use]
    pub(crate) fn from_csv(exporter: CsvExporter) -> Self {
        Self::Csv(Box::new(exporter))
    }

    pub(crate) fn from_config(config: &Config) -> Result<Self> {
        info!("Initializing exporter manager...");

        let backend = config.exporter.active().ok_or(ConfigError::NoExporters)?;
        let projection =
            Projection::from_config(config.output.as_ref(), config.replace_parameters.is_some());
        Ok(match backend {
            ActiveExporter::Parquet(cfg) => {
                info!("Using Parquet exporter: {}", cfg.file);
                Self::Parquet(Box::new(ParquetExporter::with_projection(cfg, projection)))
            }
            ActiveExporter::Csv(cfg) => {
                info!("Using CSV exporter: {}", cfg.file);
                Self::Csv(Box::new(CsvExporter::with_projection(cfg, projection)))
            }
        })
    }

    pub(crate) fn is_csv(&self) -> bool {
        matches!(self, Self::Csv(_))
    }

    pub(crate) fn includes_normalized_sql(&self) -> bool {
        match self {
            Self::Csv(e) => e.projection.includes_normalized_sql,
            Self::Parquet(e) => e.projection.includes_normalized_sql,
        }
    }

    pub(crate) fn log_stats(&self) {
        if let Some(s) = self.stats_snapshot() {
            info!(
                "Export stats: {} => success: {}, failed: {}, skipped: {} (total: {}){}",
                self.name(),
                s.exported,
                s.failed,
                s.skipped,
                s.total(),
                if s.flush_operations > 0 {
                    format!(
                        " | flushed: {} times (recent {} entries)",
                        s.flush_operations, s.last_flush_size
                    )
                } else {
                    String::new()
                }
            );
        }
    }

    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Parquet(_) => "Parquet",
            Self::Csv(_) => "CSV",
        }
    }

    pub(crate) fn initialize(&mut self) -> Result<()> {
        match self {
            Self::Parquet(e) => e.initialize(),
            Self::Csv(e) => e.initialize(),
        }
    }

    #[inline]
    pub(crate) fn export_one_normalized(
        &mut self,
        sqllog: &LogRecord,
        normalized: Option<&str>,
    ) -> Result<()> {
        match self {
            Self::Parquet(e) => e.export_one_normalized(sqllog, normalized),
            Self::Csv(e) => e.export_one_normalized(sqllog, normalized),
        }
    }

    pub(crate) fn finalize(&mut self) -> Result<()> {
        match self {
            Self::Parquet(e) => e.finalize(),
            Self::Csv(e) => e.finalize(),
        }
    }

    pub(crate) fn stats_snapshot(&self) -> Option<ExportStats> {
        match self {
            Self::Parquet(e) => e.stats_snapshot(),
            Self::Csv(e) => e.stats_snapshot(),
        }
    }
}
