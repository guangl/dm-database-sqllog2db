use super::Config;
use crate::error::{ConfigError, Error, Result};

#[derive(Clone, Copy)]
enum Scope {
    Export,
    Stats,
}

impl Config {
    /// 校验整份配置（logging、exporter、sqllog、stats、output 各节）。
    ///
    /// # Errors
    ///
    /// 任一子配置节校验失败时返回该节的错误。
    pub fn validate(&self) -> Result<()> {
        self.validate_sections(Scope::Export)
    }

    /// 校验统计命令实际使用的配置，不要求配置任何导出器。
    ///
    /// # Errors
    ///
    /// logging、sqllog、stats 或 error 配置无效时返回错误。
    pub fn validate_for_stats(&self) -> Result<()> {
        self.validate_sections(Scope::Stats)
    }

    fn validate_sections(&self, scope: Scope) -> Result<()> {
        if let Some(logging) = &self.logging {
            logging.validate()?;
        }
        if matches!(scope, Scope::Export) {
            self.exporter.validate()?;
        }
        self.sqllog.validate()?;
        if matches!(scope, Scope::Export) {
            self.validate_output_fields()?;
            self.validate_filter_time_range()?;
        }
        crate::stats::config::validate_stats_time_range(&self.stats)?;
        self.validate_error_log()
    }

    pub(crate) fn validate_filter_time_range(&self) -> Result<()> {
        if let Some(filter) = &self.filter {
            crate::domain::time_range::validate_bounds(
                filter.include.start_ts.as_deref(),
                filter.include.end_ts.as_deref(),
                "filter.include.start_ts",
                "filter.include.end_ts",
            )?;
        }
        Ok(())
    }

    fn validate_error_log(&self) -> Result<()> {
        if let Some(err_cfg) = &self.error
            && err_cfg.file.trim().is_empty()
        {
            return Err(Error::Config(ConfigError::InvalidValue {
                field: "error.file".to_string(),
                value: err_cfg.file.clone(),
                reason: "error log file path must not be empty or whitespace".to_string(),
            }));
        }
        Ok(())
    }

    pub(crate) fn validate_output_fields(&self) -> Result<()> {
        if let Some(output) = &self.output
            && let Some(names) = &output.fields
        {
            for (index, name) in names.iter().enumerate() {
                if self.exporter.database.is_some() && names[..index].contains(name) {
                    return Err(ConfigError::InvalidValue {
                        field: "output.fields".into(),
                        value: name.clone(),
                        reason: "duplicate database column".into(),
                    }
                    .into());
                }
                if !crate::pipeline::FIELD_NAMES.contains(&name.as_str()) {
                    return Err(Error::Config(ConfigError::InvalidValue {
                        field: "output.fields".to_string(),
                        value: name.clone(),
                        reason: format!(
                            "unknown field '{name}'; valid fields: {}",
                            crate::pipeline::FIELD_NAMES.join(", ")
                        ),
                    }));
                }
            }
            let metrics = !matches!(self.exporter.active(), Some(super::exporter::ActiveExporter::Csv(csv)) if !csv.include_performance_metrics);
            if !names.is_empty()
                && !output.ordered_fields().iter().any(|field| {
                    (*field != crate::pipeline::OutputField::NormalizedSql
                        || self.replace_parameters.is_some())
                        && (metrics || field.kind() != crate::pipeline::FieldKind::Metric)
                })
            {
                return Err(ConfigError::InvalidValue {
                    field: "output.fields".into(),
                    value: format!("{names:?}"),
                    reason: "no columns remain after applying replace_parameters and include_performance_metrics".into(),
                }.into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/config/validate.rs"]
mod tests;
