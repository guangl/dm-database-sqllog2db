use crate::error::{ConfigError, Result};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct DatabaseConfig {
    #[serde(default = "default_table")]
    pub table: String,
    #[serde(default = "default_batch_size")]
    pub batch_size: usize,
    #[serde(flatten)]
    pub driver: DatabaseDriver,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "driver", rename_all = "lowercase", deny_unknown_fields)]
pub enum DatabaseDriver {
    DuckDb {
        file: String,
    },
    Dameng {
        host: String,
        #[serde(default = "default_port")]
        port: u16,
        user: String,
        #[serde(default = "default_password_env")]
        password_env: String,
    },
}

fn default_port() -> u16 {
    5236
}
fn default_password_env() -> String {
    "DM_PASS".into()
}
fn default_table() -> String {
    "sqllog".into()
}
fn default_batch_size() -> usize {
    500
}

fn identifier(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

impl DatabaseConfig {
    pub(crate) fn duckdb(file: String) -> Self {
        Self {
            table: default_table(),
            batch_size: default_batch_size(),
            driver: DatabaseDriver::DuckDb { file },
        }
    }

    pub(crate) fn destination(&self) -> String {
        match &self.driver {
            DatabaseDriver::DuckDb { file } => format!("DuckDB {file} ({})", self.table),
            DatabaseDriver::Dameng { .. } => format!("Dameng ({})", self.table),
        }
    }

    pub(crate) fn file(&self) -> Option<&str> {
        match &self.driver {
            DatabaseDriver::DuckDb { file } => Some(file),
            DatabaseDriver::Dameng { .. } => None,
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let invalid = |field: &str, reason: &str| ConfigError::InvalidValue {
            field: format!("exporter.database.{field}"),
            value: String::new(),
            reason: reason.into(),
        };
        if !identifier(&self.table) {
            return Err(invalid("table", "expected a simple SQL identifier").into());
        }
        if self.batch_size == 0 {
            return Err(invalid("batch_size", "must be positive").into());
        }
        match &self.driver {
            DatabaseDriver::DuckDb { file } => {
                if file.trim().is_empty() || file == ":memory:" || file.contains('\0') {
                    return Err(invalid("file", "expected a persistent DuckDB file").into());
                }
            }
            DatabaseDriver::Dameng {
                host,
                port,
                user,
                password_env,
            } => {
                if host.trim().is_empty() || *port == 0 || user.trim().is_empty() {
                    return Err(
                        invalid("driver", "host, positive port and user are required").into(),
                    );
                }
                if !identifier(password_env) {
                    return Err(
                        invalid("password_env", "expected an environment variable name").into(),
                    );
                }
            }
        }
        Ok(())
    }
}
