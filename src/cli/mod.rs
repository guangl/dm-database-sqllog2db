//! CLI arguments, command dispatch and process exit codes.
mod export;
mod runtime;

pub mod completion;
pub mod init;
pub mod opts;
pub mod stats;
pub mod validate;

use self::opts::{Cli, Commands};
use self::runtime::{Verbosity, format_error_output, format_validate_error};
use crate::config::Config;
use crate::error::{Error, Result};
use clap::{CommandFactory, Parser};
use log::LevelFilter;

const EXIT_PARTIAL: i32 = 1;
const EXIT_FATAL: i32 = 2;
const EXIT_INTERRUPTED: i32 = 130;

/// Execute the CLI and return its process exit code.
#[must_use]
pub fn run() -> i32 {
    finish(dispatch(Cli::parse()))
}

fn finish(outcome: Result<i32>) -> i32 {
    match outcome {
        Ok(code) => code,
        Err(Error::Interrupted) => EXIT_INTERRUPTED,
        Err(error) => {
            crate::logging::report_error(format_args!("{}", format_error_output(&error)));
            EXIT_FATAL
        }
    }
}

fn dispatch(cli: Cli) -> Result<i32> {
    let verbosity = Verbosity::from_cli(&cli);
    match cli.command {
        Some(Commands::Init {
            output,
            force,
            interactive,
        }) => {
            verbosity.init_console(LevelFilter::Info);
            if interactive {
                init::handle_init_interactive(&output, force)?;
            } else {
                init::handle_init(&output, force)?;
            }
        }
        Some(Commands::Run { source, output }) => {
            return export::execute(source, output, verbosity);
        }
        Some(Commands::Validate { config }) => {
            verbosity.init_console(LevelFilter::Warn);
            let cfg = Config::from_file(config)?;
            if let Err(e) = cfg.validate() {
                eprintln!("{}", format_validate_error(&e));
                return Ok(EXIT_FATAL);
            }
            validate::handle_validate(&cfg);
        }
        Some(Commands::Stats {
            source,
            top,
            rank_by,
            min_calls,
        }) => {
            let (mut cfg, range, config_path) = runtime::load_source(source)?;
            cfg.stats = cfg.stats.with_overrides(top, range);
            cfg.validate_for_stats()?;
            if cfg.logging.as_ref().is_some_and(|log| log.file.is_some()) {
                crate::engine::check_logging_identity(
                    &cfg,
                    &crate::input::configured_files(&cfg)?,
                    false,
                )?;
            }
            if let Some(log) = cfg.logging.as_ref().and_then(|log| log.file.as_deref()) {
                crate::input::check_destination(
                    "logging.file",
                    log.as_ref(),
                    config_path.as_ref(),
                )?;
            }
            verbosity.init_logging(&mut cfg)?;
            stats::handle_stats_with_detail(
                &cfg,
                None,
                crate::domain::time_range::TimeRange::default(),
                verbosity == Verbosity::Verbose,
                rank_by,
                min_calls,
            )?;
        }
        None => {
            verbosity.init_console(LevelFilter::Warn);
            let _ = Cli::command().print_help();
        }
    }
    Ok(0)
}

#[cfg(test)]
#[path = "../../tests/unit/cli/mod.rs"]
mod tests;
