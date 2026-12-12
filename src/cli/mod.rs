//! CLI arguments, command dispatch, configuration setup and presentation.
mod runtime;

pub mod completion;
pub mod init;
pub mod opts;
pub mod stats;
pub mod validate;

use crate::cli::{
    self as cli,
    runtime::{
        format_error_output, format_validate_error, init_config_logging, init_simple_logging,
    },
};
use crate::error::{Error, ErrorStats, Result};
use crate::{config::Config, engine, preflight};
use log::info;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const EXIT_PARTIAL: i32 = 1;
const EXIT_FATAL: i32 = 2;
const EXIT_INTERRUPTED: i32 = 130;

enum CommandOutcome {
    Finished(i32),
    Exported(ErrorStats),
}

/// Execute the CLI and return its process exit code.
#[must_use]
pub fn run() -> i32 {
    exit_code(dispatch())
}

fn exit_code(outcome: Result<CommandOutcome>) -> i32 {
    match outcome {
        Ok(CommandOutcome::Exported(stats)) => {
            if stats.has_fatal() {
                return EXIT_FATAL;
            }
            if stats.has_errors() {
                return EXIT_PARTIAL;
            }
            // EXIT_CLEAN (0) is default
        }
        Ok(CommandOutcome::Finished(code)) => return code,
        Err(e) => {
            if matches!(e, Error::Interrupted) {
                return EXIT_INTERRUPTED;
            }
            crate::logging::report_error(format_args!("{}", format_error_output(&e)));
            return EXIT_FATAL;
        }
    }
    0
}

fn install_interrupt_handler() -> Arc<AtomicBool> {
    let interrupted = Arc::new(AtomicBool::new(false));
    let interrupted_flag = Arc::clone(&interrupted);
    ctrlc::set_handler(interrupt_callback(interrupted_flag)).ok();

    interrupted
}

fn interrupt_callback(flag: Arc<AtomicBool>) -> impl Fn() {
    move || {
        flag.store(true, Ordering::Release);
    }
}

fn init_command_logging(cli: &cli::opts::Cli) {
    let needs_simple_logging = !matches!(
        &cli.command,
        Some(cli::opts::Commands::Run { .. } | cli::opts::Commands::Stats { .. })
    );
    if needs_simple_logging {
        let level = if matches!(cli.command, Some(cli::opts::Commands::Init { .. }))
            && !cli.quiet
            && !cli.verbose
        {
            log::LevelFilter::Info
        } else {
            runtime::console_level(cli.quiet, cli.verbose)
        };
        init_simple_logging(level);
    }
}

fn dispatch() -> Result<CommandOutcome> {
    use clap::{CommandFactory, Parser};

    let cli = cli::opts::Cli::parse();
    init_command_logging(&cli);
    match cli.command {
        Some(cli::opts::Commands::Init {
            output,
            force,
            interactive,
        }) => {
            if interactive {
                cli::init::handle_init_interactive(&output, force)?;
            } else {
                cli::init::handle_init(&output, force)?;
            }
            Ok(CommandOutcome::Finished(0))
        }
        Some(cli::opts::Commands::Run { source, output }) => {
            let (mut cfg, range) = runtime::load_source(source)?;
            if let Some(output) = output {
                runtime::apply_output(&mut cfg, &output)?;
            }
            crate::domain::time_range::validate_bounds(
                range.from.as_deref(),
                range.to.as_deref(),
                "--from",
                "--to",
            )?;
            cfg.validate()?;
            let started = std::time::Instant::now();
            let pf = preflight::check(&cfg);
            engine::check_logging_identity(&cfg, &pf.files, true)?;

            init_config_logging(&mut cfg, cli.verbose, cli.quiet)?;
            info!("Application started");
            info!("Configuration validation passed");

            if pf.print_and_check() {
                return Ok(CommandOutcome::Finished(EXIT_FATAL));
            }

            let interrupted = install_interrupt_handler();
            let stats = engine::run_with_files(
                &cfg,
                cli.quiet,
                cli.verbose,
                &interrupted,
                range,
                pf.files,
                started,
            )?;
            Ok(CommandOutcome::Exported(stats))
        }
        Some(cli::opts::Commands::Validate { config }) => {
            let cfg = Config::from_file(Path::new(&config))?;
            if let Err(e) = cfg.validate() {
                eprintln!("{}", format_validate_error(&e));
                return Ok(CommandOutcome::Finished(EXIT_FATAL));
            }
            cli::validate::handle_validate(&cfg);
            Ok(CommandOutcome::Finished(0))
        }
        Some(cli::opts::Commands::Stats {
            source,
            top,
            rank_by,
            min_calls,
        }) => {
            let (mut cfg, range) = runtime::load_source(source)?;
            cfg.validate_for_stats()?;
            if cfg.logging.as_ref().is_some_and(|log| log.file.is_some()) {
                engine::check_logging_identity(
                    &cfg,
                    &crate::input::configured_files(&cfg)?,
                    false,
                )?;
            }
            init_config_logging(&mut cfg, cli.verbose, cli.quiet)?;
            cli::stats::handle_stats_with_detail(
                &cfg,
                top,
                range,
                cli.verbose,
                rank_by,
                min_calls,
            )?;
            Ok(CommandOutcome::Finished(0))
        }
        None => {
            cli::opts::Cli::command().print_help().ok();
            Ok(CommandOutcome::Finished(0))
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/cli/mod.rs"]
mod tests;
