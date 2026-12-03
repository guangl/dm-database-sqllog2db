use crate::infrastructure::io_diagnostic;
use std::fmt;

/// Errors emitted at the input boundary.
#[derive(Debug)]
pub(crate) enum InputParseError {
    Io(std::io::Error),
    #[cfg(feature = "sqllog")]
    SqlLog(dm_database_parser_sqllog::ParseError),
    #[cfg(any(feature = "driver-jdbc", feature = "driver-dm-provider"))]
    DriverLog(dm_database_driver_log::ParseError),
    #[allow(dead_code)]
    Unsupported {
        format: &'static str,
        feature: &'static str,
    },
}

impl InputParseError {
    fn io_advice(&self) -> Option<&'static str> {
        match self {
            Self::Io(error) => Some(io_diagnostic::advice(error)),
            #[cfg(feature = "sqllog")]
            Self::SqlLog(dm_database_parser_sqllog::ParseError::IoError(reason)) => {
                Some(io_diagnostic::parser_io_advice(reason))
            }
            #[cfg(feature = "sqllog")]
            Self::SqlLog(dm_database_parser_sqllog::ParseError::FileNotFound { .. }) => {
                Some(io_diagnostic::OTHER)
            }
            #[cfg(any(feature = "driver-jdbc", feature = "driver-dm-provider"))]
            Self::DriverLog(dm_database_driver_log::ParseError::IoError(reason)) => {
                Some(io_diagnostic::parser_io_advice(reason))
            }
            _ => None,
        }
    }

    pub(crate) fn log_level(&self) -> log::Level {
        if self.io_advice().is_some() {
            log::Level::Error
        } else {
            log::Level::Warn
        }
    }
}

impl fmt::Display for InputParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            #[cfg(feature = "sqllog")]
            Self::SqlLog(error) => write!(f, "SQL log: {error}"),
            #[cfg(any(feature = "driver-jdbc", feature = "driver-dm-provider"))]
            Self::DriverLog(error) => write!(f, "driver log: {error}"),
            Self::Unsupported { format, feature } => write!(
                f,
                "{format} input support is disabled; enable the `{feature}` feature"
            ),
        }?;
        if let Some(advice) = self.io_advice() {
            write!(f, " {advice}")?;
        }
        Ok(())
    }
}

impl std::error::Error for InputParseError {}
