use crate::error::{ConfigError, Error, Result};
use serde::Deserialize;

pub const LOG_LEVELS: &[&str] = &["trace", "debug", "info", "warn", "error"];

#[derive(Debug, Deserialize, Clone)]
pub struct LoggingConfig {
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default = "default_level")]
    pub level: String,
    #[serde(default = "default_retention_days")]
    pub retention_days: usize,
}

fn default_level() -> String {
    "info".to_string()
}

fn default_retention_days() -> usize {
    7
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            file: None,
            level: default_level(),
            retention_days: default_retention_days(),
        }
    }
}

impl LoggingConfig {
    /// 校验日志配置。
    ///
    /// # Errors
    ///
    /// 日志文件路径为空白、日志级别不在合法集合内或 `retention_days` 越界时返回错误。
    pub fn validate(&self) -> Result<()> {
        if let Some(file) = &self.file
            && file.trim().is_empty()
        {
            return Err(Error::Config(ConfigError::InvalidValue {
                field: "logging.file".to_string(),
                value: file.clone(),
                reason: "Log file path cannot be empty".to_string(),
            }));
        }
        parse_log_level(&self.level)?;
        if self.retention_days == 0 || self.retention_days > 365 {
            return Err(Error::Config(ConfigError::InvalidValue {
                field: "logging.retention_days".to_string(),
                value: self.retention_days.to_string(),
                reason: "Retention days must be between 1 and 365".to_string(),
            }));
        }
        Ok(())
    }
}

/// Use the same five levels for config validation and logger initialization.
/// Parsing `Level` excludes "off".
pub(crate) fn parse_log_level(value: &str) -> Result<log::LevelFilter> {
    value
        .parse::<log::Level>()
        .map(|level| level.to_level_filter())
        .map_err(|_| {
            Error::Config(ConfigError::InvalidLogLevel {
                level: value.to_owned(),
                valid_levels: LOG_LEVELS.iter().copied().map(str::to_owned).collect(),
            })
        })
}
