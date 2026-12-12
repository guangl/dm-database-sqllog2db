//! Prepare and execute the run command. Resolve all paths before logging to disk.
use super::opts::SourceArgs;
use super::runtime::{Source, apply_output, init_config_logging, load_source};
use crate::domain::time_range::validate_bounds;
use crate::error::Result;
use crate::{engine, preflight};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub(super) fn execute(
    source: SourceArgs,
    output: Option<&str>,
    quiet: bool,
    verbose: bool,
) -> Result<i32> {
    let Source {
        mut cfg,
        range,
        config_path,
    } = load_source(source)?;
    if let Some(output) = output {
        apply_output(&mut cfg, output)?;
    }
    validate_bounds(range.from.as_deref(), range.to.as_deref(), "--from", "--to")?;
    cfg.validate()?;

    let started = Instant::now();
    let preflight = preflight::check_with_config_path(&cfg, Some(&config_path));
    if preflight.print_and_check() {
        return Ok(super::EXIT_FATAL);
    }
    init_config_logging(&mut cfg, verbose, quiet)?;
    log::info!("Application started");
    log::info!("Configuration validation passed");

    let interrupted = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&interrupted);
    if let Err(error) = ctrlc::set_handler(move || signal.store(true, Ordering::Release)) {
        log::warn!("Could not install interrupt handler: {error}");
    }
    let stats = engine::run_with_files(
        &cfg,
        quiet,
        verbose,
        &interrupted,
        range,
        preflight.files,
        started,
    )?;
    Ok(super::export_exit_code(&stats))
}
