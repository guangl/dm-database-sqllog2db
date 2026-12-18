//! CLI configuration, logging setup and error presentation.
use crate::config::Config;
use crate::domain::time_range::TimeRange;
use crate::error::{ConfigError, Error, Result};
use log::LevelFilter;
use std::path::Path;

/// Clap rejects simultaneous --quiet and --verbose. Convert the flags once.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Verbosity {
    Normal,
    Quiet,
    Verbose,
}

impl Verbosity {
    pub(super) fn from_cli(cli: &super::opts::Cli) -> Self {
        if cli.quiet {
            Self::Quiet
        } else if cli.verbose {
            Self::Verbose
        } else {
            Self::Normal
        }
    }

    fn level(self, default: LevelFilter) -> LevelFilter {
        match self {
            Self::Normal => default,
            Self::Quiet => LevelFilter::Error,
            Self::Verbose => LevelFilter::Debug,
        }
    }

    pub(super) fn init_console(self, default: LevelFilter) {
        let _ = env_logger::Builder::from_default_env()
            .target(env_logger::Target::Stderr)
            .filter_level(self.level(default))
            .try_init();
    }

    pub(super) fn apply(self, cfg: &mut Config) {
        if let Some(logging) = &mut cfg.logging {
            match self {
                Self::Normal => {}
                Self::Quiet => "error".clone_into(&mut logging.level),
                Self::Verbose => "debug".clone_into(&mut logging.level),
            }
        }
    }

    pub(super) fn init_logging(self, cfg: &mut Config) -> Result<()> {
        self.apply(cfg);
        if let Some(logging) = &cfg.logging {
            crate::logging::init_cli_logging(logging, self.level(LevelFilter::Warn))
        } else {
            self.init_console(LevelFilter::Warn);
            Ok(())
        }
    }
}

/// Explicit paths replace all configured inputs.
pub(super) fn apply_cli_inputs_to_config(cfg: &mut Config, inputs: Vec<String>) {
    if !inputs.is_empty() {
        cfg.sqllog.inputs = inputs;
    }
}

pub(super) fn load_source(source: super::opts::SourceArgs) -> Result<(Config, TimeRange, String)> {
    let mut cfg = load_config(source.config.as_deref())?;
    let mut inputs = source.input;
    inputs.extend(source.paths);
    apply_cli_inputs_to_config(&mut cfg, inputs);
    Ok((
        cfg,
        TimeRange {
            from: source.from,
            to: source.to,
        },
        source.config.unwrap_or_else(|| "config.toml".into()),
    ))
}

pub(super) fn load_config(config_path: Option<&str>) -> Result<Config> {
    match Config::from_file(config_path.unwrap_or("config.toml")) {
        Err(Error::Config(ConfigError::NotFound(_))) if config_path.is_none() => {
            Ok(Config::default())
        }
        result => result,
    }
}

pub(super) fn apply_output(cfg: &mut Config, output: &str) -> Result<()> {
    let extension = Path::new(output)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("");
    if extension.eq_ignore_ascii_case("duckdb") {
        use crate::config::database::{DatabaseConfig, DatabaseDriver};
        cfg.exporter.csv = None;
        cfg.exporter.parquet = None;
        if let Some(DatabaseConfig {
            driver: DatabaseDriver::DuckDb { file },
            ..
        }) = &mut cfg.exporter.database
        {
            output.clone_into(file);
        } else {
            cfg.exporter.database = Some(DatabaseConfig::duckdb(output.into()));
        }
        return Ok(());
    }
    let file = if extension.eq_ignore_ascii_case("csv") {
        cfg.exporter.parquet = None;
        &mut cfg.exporter.csv.get_or_insert_with(Default::default).file
    } else if extension.eq_ignore_ascii_case("parquet") {
        cfg.exporter.csv = None;
        &mut cfg
            .exporter
            .parquet
            .get_or_insert_with(Default::default)
            .file
    } else {
        return Err(Error::Config(ConfigError::InvalidValue {
            field: "--output".into(),
            value: output.into(),
            reason: "expected a .csv, .parquet or .duckdb filename".into(),
        }));
    };
    cfg.exporter.database = None;
    output.clone_into(file);
    Ok(())
}

/// Format a runtime error with its severity and recovery hint.
pub(super) fn format_error_output(error: &Error) -> String {
    format_diagnostic(error, &error.severity().to_string())
}

/// Format a configuration validation failure.
pub(super) fn format_validate_error(error: &Error) -> String {
    format_diagnostic(error, "FAIL")
}

fn format_diagnostic(error: &Error, label: &str) -> String {
    let hint = error.suggestion();
    if hint.is_empty() {
        format!("[{label}] {error}")
    } else {
        format!("[{label}] {error}\n  hint: {hint}")
    }
}
