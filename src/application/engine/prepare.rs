//! Prepare the input sources and collect transaction IDs for the export filters.

use crate::config::Config;
use crate::domain::time_range::TimeRange;
use crate::error::{ConfigError, ParserError, Result};
use crate::input::{check_output_identity, open_log_file};
use crate::pipeline::filters::FilterProcessor;
use crate::pipeline::filters::transaction::{TransactionFilters, TransactionMatches};
use crate::pipeline::{FiltersFeature, Pipeline};
use log::{info, warn};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

/// Only an export with distinct input and output files may open the writer.
pub(super) struct ExportPlan<'a> {
    pub(super) output_file: &'a str,
    pub(super) files: Vec<PathBuf>,
    pub(super) pipeline: Pipeline,
}

impl<'a> ExportPlan<'a> {
    pub(super) fn prepare(
        cfg: &'a Config,
        mut files: Vec<PathBuf>,
        range: TimeRange,
        quiet: bool,
    ) -> Result<Self> {
        let from_stdin = files.is_empty();
        if from_stdin {
            let piped = !std::io::stdin().is_terminal();
            if !piped || cfg!(windows) {
                #[cfg(windows)]
                if piped {
                    warn!("Stdin pipe mode is not supported on Windows. No log files found.");
                }
                return Err(ParserError::NoFilesFound {
                    inputs: cfg.sqllog.inputs.clone(),
                }
                .into());
            }
            info!("No log files found, reading from stdin (pipe mode)");
            files.push(PathBuf::from("/dev/stdin"));
        }

        let output_file = cfg.exporter.output_file().ok_or(ConfigError::NoExporters)?;
        check_output_identity(Path::new(output_file), &files)?;
        let prescan_files = (!from_stdin).then_some(files.as_slice());
        let pipeline = prepare_pipeline(cfg.filter.as_ref(), prescan_files, quiet, range);
        Ok(Self {
            output_file,
            files,
            pipeline,
        })
    }
}

/// Compile one filter chain. A regular file can be scanned twice, but a pipe
/// must evaluate the transaction conditions on individual records.
pub(super) fn prepare_pipeline(
    feature: Option<&FiltersFeature>,
    prescan_files: Option<&[PathBuf]>,
    quiet: bool,
    range: TimeRange,
) -> Pipeline {
    let mut pipeline = Pipeline::new();
    if let Some(mut processor) = feature.and_then(FilterProcessor::compile) {
        if let Some(filters) = processor.transaction_filters() {
            if let Some(files) = prescan_files {
                processor.apply_prescan(scan_transactions(files, filters));
            } else {
                warn_stdin_fallback(quiet);
            }
        }
        pipeline.add(Box::new(processor));
    }
    if range.from.is_some() || range.to.is_some() {
        pipeline.add(Box::new(range));
    }
    pipeline
}

fn warn_stdin_fallback(quiet: bool) {
    warn!(
        "Transaction-level filters are configured but stdin pipe mode \
             cannot pre-scan for transaction IDs. Degrading to per-record matching \
             (transaction integrity not guaranteed)."
    );
    if !quiet {
        eprintln!(
            "[WARN] Transaction-level filters with stdin: pre-scan disabled, \
                 degrading to per-record matching."
        );
    }
}

pub(super) fn scan_transactions(
    log_files: &[PathBuf],
    filters: &TransactionFilters,
) -> TransactionMatches {
    info!(
        "Pre-scanning {} files for transaction-level filters...",
        log_files.len()
    );
    let mut matches = TransactionMatches::default();
    for path in log_files {
        let records = match open_log_file(path) {
            Ok(records) => records,
            Err(e) => {
                log::log!(
                    e.log_level(),
                    "Pre-scan: failed to parse '{}': {e}",
                    path.display()
                );
                continue;
            }
        };
        for result in records {
            match result {
                Ok(record) => matches.observe(filters, record),
                Err(e) => log::log!(
                    e.log_level(),
                    "Pre-scan: skipping malformed record in '{}': {e}",
                    path.display()
                ),
            }
        }
    }
    matches
}
