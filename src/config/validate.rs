use super::Config;
use crate::error::{ConfigError, Error, Result};

impl Config {
    /// 校验整份配置（logging、exporter、sqllog、stats、output 各节）。
    ///
    /// # Errors
    ///
    /// 任一子配置节校验失败时返回该节的错误。
    pub fn validate(&self) -> Result<()> {
        self.validate_common()?;
        self.exporter.validate()?;
        self.validate_output_fields()?;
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

    /// 校验统计命令实际使用的配置，不要求配置任何导出器。
    ///
    /// # Errors
    ///
    /// logging、sqllog、stats 或 error 配置无效时返回错误。
    pub fn validate_for_stats(&self) -> Result<()> {
        self.validate_common()
    }

    fn validate_common(&self) -> Result<()> {
        if let Some(logging) = &self.logging {
            logging.validate()?;
        }
        self.sqllog.validate()?;
        self.stats.validate()?;
        self.validate_error_log()?;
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

    fn validate_output_fields(&self) -> Result<()> {
        if let Some(output) = &self.output
            && let Some(names) = &output.fields
        {
            for name in names {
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
            let metrics = !matches!(self.exporter.active(),
                Some(super::exporter::ActiveExporter::Csv(csv)) if !csv.include_performance_metrics);
            let normalize = self.replace_parameters.is_some();
            if !output
                .ordered_fields()
                .iter()
                .any(|field| field.available(normalize, metrics))
            {
                return Err(ConfigError::InvalidValue {
                    field: "output.fields".into(),
                    value: names.join(", "),
                    reason: "no columns enabled by the selected exporter and replace_parameters settings".into(),
                }.into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/config/validate.rs"]
mod tests;
