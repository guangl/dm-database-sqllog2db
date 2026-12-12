//! Prepare the run command and hand the preflight file list to the engine.
use super::opts::SourceArgs;
use super::runtime::{self, Verbosity};
use super::{EXIT_FATAL, EXIT_PARTIAL};
use crate::engine::{self, RunOptions};
use crate::error::{ErrorStats, Result};
use crate::preflight;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub(super) fn execute(
    source: SourceArgs,
    output: Option<String>,
    verbosity: Verbosity,
) -> Result<i32> {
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
    verbosity.init_logging(&mut cfg)?;
    log::info!("Application started");
    log::info!("Configuration validation passed");

    let started = Instant::now();
    let inputs = preflight::check(&cfg);
    if inputs.print_and_check() {
        return Ok(EXIT_FATAL);
    }
    let interrupted = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&interrupted);
    let _ = ctrlc::set_handler(move || flag.store(true, Ordering::Release));
    let options = RunOptions {
        quiet: verbosity == Verbosity::Quiet,
        verbose: verbosity == Verbosity::Verbose,
        range,
    };
    let stats = engine::run_with_files(&cfg, options, &interrupted, inputs.files, started)?;
    Ok(exit_code(&stats))
}

pub(super) fn exit_code(stats: &ErrorStats) -> i32 {
    if stats.has_fatal() {
        EXIT_FATAL
    } else if stats.has_errors() {
        EXIT_PARTIAL
    } else {
        0
    }
}
