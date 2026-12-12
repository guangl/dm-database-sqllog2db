//! Prepare the input sources and collect transaction IDs for the export filters.

use crate::config::Config;
use crate::domain::time_range::TimeRange;
use crate::error::{ConfigError, ParserError, Result};
use crate::input::{check_output_identity, open_log_file};
use crate::pipeline::filters::FilterProcessor;
use crate::pipeline::filters::transaction::{TransactionFilters, TransactionMatches};
use crate::pipeline::{FiltersFeature, Pipeline};
use log::info;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// Only an export with distinct input and output files may open the writer.
pub(super) struct ExportPlan<'a> {
    pub(super) output_file: &'a str,
    pub(super) files: Vec<PathBuf>,
    pub(super) pipeline: Pipeline,
    _spool: Option<tempfile::NamedTempFile>,
}

impl<'a> ExportPlan<'a> {
    pub(super) fn prepare(
        cfg: &'a Config,
        files: Vec<PathBuf>,
        range: TimeRange,
        interrupted: &std::sync::atomic::AtomicBool,
    ) -> Result<Self> {
        let mut stdin = std::io::stdin();
        let piped = cfg!(unix) && !stdin.is_terminal();
        let (files, spool) = resolve_input_files(
            cfg,
            files,
            piped.then_some(&mut stdin as &mut dyn std::io::Read),
            interrupted,
        )?;
        let output_file = cfg.exporter.output_file().ok_or(ConfigError::NoExporters)?;
        check_output_identity(cfg, &files)?;
        let pipeline = prepare_pipeline(cfg.filter.as_ref(), &files, range, interrupted)?;
        Ok(Self {
            output_file,
            files,
            pipeline,
            _spool: spool,
        })
    }
}

/// The parser adapters reopen their path for detection and parsing. Keep the
/// spool alive until all iterators (including any prescan) have been dropped.
pub(super) fn resolve_input_files(
    cfg: &Config,
    log_files: Vec<PathBuf>,
    stdin: Option<&mut dyn std::io::Read>,
    interrupted: &std::sync::atomic::AtomicBool,
) -> Result<(Vec<PathBuf>, Option<tempfile::NamedTempFile>)> {
    if !log_files.is_empty() {
        return Ok((log_files, None));
    }
    if let Some(input) = stdin {
        check_output_identity(cfg, &[PathBuf::from("/dev/stdin")])?;
        let spool = spool_input(input, interrupted)?;
        if spool.as_file().metadata()?.len() > 0 {
            return Ok((vec![spool.path().to_owned()], Some(spool)));
        }
    }
    Err(ParserError::NoFilesFound {
        inputs: cfg.sqllog.inputs.clone(),
    }
    .into())
}

pub(super) fn spool_input(
    input: &mut dyn std::io::Read,
    interrupted: &std::sync::atomic::AtomicBool,
) -> Result<tempfile::NamedTempFile> {
    use std::io::Write;
    let mut spool = tempfile::NamedTempFile::new()?;

    let mut buffer = [0; 8192];
    let mut has_data = false;
    loop {
        if interrupted.load(std::sync::atomic::Ordering::Acquire) {
            return Err(crate::error::Error::Interrupted);
        }
        match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                has_data |= buffer[..n].iter().any(|byte| !byte.is_ascii_whitespace());
                spool.write_all(&buffer[..n])?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    if !has_data {
        spool.as_file().set_len(0)?;
    }
    Ok(spool)
}

/// Spooling allows the same transaction prescan for file and pipe inputs.
pub(super) fn prepare_pipeline(
    feature: Option<&FiltersFeature>,
    files: &[PathBuf],
    range: TimeRange,
    interrupted: &AtomicBool,
) -> Result<Pipeline> {
    let mut pipeline = Pipeline::new();
    if let Some(mut processor) = feature.and_then(FilterProcessor::compile) {
        if let Some(filters) = processor.transaction_filters() {
            processor.apply_prescan(scan_transactions(files, filters, interrupted)?);
        }
        pipeline.add(Box::new(processor));
    }
    if range.from.is_some() || range.to.is_some() {
        pipeline.add(Box::new(range));
    }
    Ok(pipeline)
}

pub(super) fn scan_transactions(
    log_files: &[PathBuf],
    filters: &TransactionFilters,
    interrupted: &AtomicBool,
) -> Result<TransactionMatches> {
    info!(
        "Pre-scanning {} files for transaction-level filters...",
        log_files.len()
    );
    let mut matches = TransactionMatches::default();
    for path in log_files {
        check_interrupted(interrupted)?;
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
            check_interrupted(interrupted)?;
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
    Ok(matches)
}

pub(super) fn check_interrupted(interrupted: &AtomicBool) -> Result<()> {
    if interrupted.load(Ordering::Acquire) {
        return Err(crate::error::Error::Interrupted);
    }
    Ok(())
}
