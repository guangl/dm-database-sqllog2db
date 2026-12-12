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
    let (mut cfg, range, config_path) = runtime::load_source(source)?;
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
    let started = Instant::now();
    if let Some(error) = &cfg.error {
        crate::input::check_destination("error.file", error.file.as_ref(), config_path.as_ref())?;
    }
    let output = cfg
        .exporter
        .output_file()
        .ok_or(crate::error::ConfigError::NoExporters)?;
    crate::input::check_destination("exporter.file", output.as_ref(), config_path.as_ref())?;
    let inputs = preflight::check(&cfg);
    engine::check_logging_identity(&cfg, &inputs.files, true)?;
    if let Some(log) = cfg.logging.as_ref().and_then(|log| log.file.as_deref()) {
        crate::input::check_destination("logging.file", log.as_ref(), config_path.as_ref())?;
    }
    verbosity.init_logging(&mut cfg)?;
    log::info!("Application started");
    log::info!("Configuration validation passed");

    if inputs.print_and_check() {
        return Ok(EXIT_FATAL);
    }
    let interrupted = Arc::new(AtomicBool::new(false));
    let _ = ctrlc::set_handler(interrupt_callback(Arc::clone(&interrupted)));
    let options = RunOptions {
        quiet: verbosity == Verbosity::Quiet,
        verbose: verbosity == Verbosity::Verbose,
        range,
    };
    let stats = engine::run_with_files(&cfg, options, &interrupted, inputs.files, started)?;
    Ok(exit_code(&stats))
}

pub(super) fn interrupt_callback(flag: Arc<AtomicBool>) -> impl Fn() {
    move || {
        flag.store(true, Ordering::Release);
    }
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
