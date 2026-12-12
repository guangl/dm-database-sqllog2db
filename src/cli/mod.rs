//! CLI arguments, command dispatch, configuration setup and presentation.
mod export;
mod runtime;

pub mod completion;
pub mod init;
pub mod opts;
pub mod stats;
pub mod validate;

use self::opts::{Cli, Commands};
use self::runtime::{format_error_output, format_validate_error, init_simple_logging};
use crate::config::Config;
use crate::error::{Error, ErrorStats, Result};
use clap::{CommandFactory, Parser};

const EXIT_PARTIAL: i32 = 1;
const EXIT_FATAL: i32 = 2;
const EXIT_INTERRUPTED: i32 = 130;

/// Execute the CLI and return its process exit code.
#[must_use]
pub fn run() -> i32 {
    match dispatch(Cli::parse()) {
        Ok(code) => code,
        Err(Error::Interrupted) => EXIT_INTERRUPTED,
        Err(e) => {
            crate::logging::report_error(format_args!("{}", format_error_output(&e)));
            EXIT_FATAL
        }
    }
}

fn export_exit_code(stats: &ErrorStats) -> i32 {
    if stats.has_fatal() {
        EXIT_FATAL
    } else if stats.has_errors() {
        EXIT_PARTIAL
    } else {
        0
    }
}

fn dispatch(cli: Cli) -> Result<i32> {
    let Cli {
        command,
        quiet,
        verbose,
    } = cli;
    match command {
        Some(Commands::Run { source, output }) => {
            return export::execute(source, output.as_deref(), quiet, verbose);
        }
        Some(Commands::Stats {
            source,
            top,
            rank_by,
            min_calls,
        }) => {
            stats::execute(source, top, rank_by, min_calls, quiet, verbose)?;
        }
        Some(Commands::Init {
            output,
            force,
            interactive,
        }) => {
            init_simple_logging(if quiet || verbose {
                runtime::console_level(quiet, verbose)
            } else {
                log::LevelFilter::Info
            });
            if interactive {
                init::handle_init_interactive(&output, force)?;
            } else {
                init::handle_init(&output, force)?;
            }
        }
        Some(Commands::Validate { config }) => {
            init_simple_logging(runtime::console_level(quiet, verbose));
            let cfg = Config::from_file(config)?;
            if let Err(e) = cfg.validate() {
                eprintln!("{}", format_validate_error(&e));
                return Ok(EXIT_FATAL);
            }
            validate::handle_validate(&cfg);
        }
        None => Cli::command().print_help()?,
    }
    Ok(0)
}

#[cfg(test)]
#[path = "../../tests/unit/cli/mod.rs"]
mod tests;
