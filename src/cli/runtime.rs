//! CLI configuration, logging setup and error presentation.
use crate::config::Config;
use crate::domain::time_range::TimeRange;
use crate::error::ConfigError;
use crate::error::{Error, Result};
use std::path::{Path, PathBuf};

/// Initialize console diagnostics without creating a log file.
/// Also used by run/stats when no logging section is configured.
pub(super) fn console_level(quiet: bool, verbose: bool) -> log::LevelFilter {
    if quiet {
        log::LevelFilter::Error
    } else if verbose {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Warn
    }
}

pub(super) fn init_simple_logging(filter: log::LevelFilter) {
    let _ = env_logger::Builder::from_default_env()
        .target(env_logger::Target::Stderr)
        .filter_level(filter)
        .try_init();
}

/// Apply CLI verbosity flags to configuration.
/// Sets the file logging level to match the CLI verbosity:
/// - verbose=true → "debug" (more detail in log file)
/// - quiet=true   → "error" (suppress most log output)
/// - neither      → leave the config value unchanged
pub(super) fn apply_verbosity_to_config(cfg: &mut Config, verbose: bool, quiet: bool) {
    let Some(logging) = cfg.logging.as_mut() else {
        return;
    };
    if verbose {
        logging.level = "debug".to_string();
    } else if quiet {
        logging.level = "error".to_string();
    }
}

/// Explicit paths replace all configured inputs.
pub(super) fn apply_cli_inputs_to_config(cfg: &mut Config, inputs: Vec<String>) {
    if !inputs.is_empty() {
        cfg.sqllog.inputs = inputs;
    }
}

pub(super) struct Source {
    pub(super) cfg: Config,
    pub(super) range: TimeRange,
    pub(super) config_path: PathBuf,
}

pub(super) fn load_source(source: super::opts::SourceArgs) -> Result<Source> {
    let mut cfg = load_config(source.config.as_deref())?;
    let mut inputs = source.input;
    inputs.extend(source.paths);
    apply_cli_inputs_to_config(&mut cfg, inputs);
    Ok(Source {
        cfg,
        range: TimeRange {
            from: source.from,
            to: source.to,
        },
        config_path: source.config.as_deref().unwrap_or("config.toml").into(),
    })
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
            reason: "expected a .csv or .parquet filename".into(),
        }));
    };
    output.clone_into(file);
    Ok(())
}

/// Initialize logging once CLI verbosity has been applied.
pub(super) fn init_config_logging(cfg: &mut Config, verbose: bool, quiet: bool) -> Result<()> {
    apply_verbosity_to_config(cfg, verbose, quiet);
    let console = console_level(quiet, verbose);
    if let Some(logging_config) = &cfg.logging {
        crate::logging::init_cli_logging(logging_config, console)
    } else {
        init_simple_logging(console);
        Ok(())
    }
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
