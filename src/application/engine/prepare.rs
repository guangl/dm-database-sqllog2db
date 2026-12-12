//! Prepare the input sources and collect transaction IDs for the export filters.

use crate::config::Config;
use crate::error::{Error, Result};
use crate::input::open_log_file;
use crate::pipeline::filters::transaction::{TransactionMatches, TransactionSelection};
use log::warn;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// 解析输入文件列表并检测 stdin pipe 模式。
/// 返回 `(log_files, is_stdin_pipe)`。当无文件且非 Unix stdin pipe 时返回错误。
pub(super) fn resolve_input_files(
    cfg: &Config,
    log_files: Vec<PathBuf>,
) -> Result<(Vec<PathBuf>, bool)> {
    if !log_files.is_empty() {
        return Ok((log_files, false));
    }
    #[cfg(unix)]
    if crate::input::has_stdin()? {
        log::info!("No log files found, reading from stdin (pipe mode)");
        return Ok((vec![PathBuf::from(crate::input::STDIN)], true));
    }
    #[cfg(windows)]
    if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        warn!("Stdin pipe mode is not supported on Windows. No log files found.");
    }
    Err(crate::error::ParserError::NoFilesFound {
        inputs: cfg.sqllog.inputs.clone(),
    }
    .into())
}

/// A prescan owns the ID sets until they are moved into the main pipeline.
pub(super) fn prescan(
    cfg: &Config,
    log_files: &[PathBuf],
    is_stdin_pipe: bool,
    quiet: bool,
    interrupted: &AtomicBool,
) -> Result<Option<TransactionSelection>> {
    let Some(feature) = cfg.filter.as_ref().filter(|f| f.has_transaction_filters()) else {
        return Ok(None);
    };
    if is_stdin_pipe {
        warn!(
            "Transaction-level filters are configured but stdin pipe mode \
             cannot pre-scan for transaction IDs. Degrading to per-record matching \
             (transaction integrity not guaranteed)."
        );
        if !quiet && !log::log_enabled!(log::Level::Warn) {
            eprintln!(
                "[WARN] Transaction-level filters with stdin: pre-scan disabled, degrading to per-record matching."
            );
        }
        return Ok(None);
    }
    log::info!(
        "Pre-scanning {} files for transaction-level filters...",
        log_files.len()
    );
    let mut matches = TransactionMatches::new(feature);
    for path in log_files {
        check_interrupted(interrupted)?;
        scan_file(path, &mut matches, interrupted)?;
    }
    Ok(Some(matches.finish()))
}

pub(super) fn check_interrupted(interrupted: &AtomicBool) -> Result<()> {
    if interrupted.load(Ordering::Acquire) {
        Err(Error::Interrupted)
    } else {
        Ok(())
    }
}

fn scan_file(
    path: &Path,
    matches: &mut TransactionMatches,
    interrupted: &AtomicBool,
) -> Result<()> {
    let records = match open_log_file(path) {
        Ok(records) => records,
        Err(e) => {
            log::log!(
                e.log_level(),
                "Pre-scan: failed to parse '{}': {e}",
                path.display()
            );
            return Ok(());
        }
    };
    for (index, result) in records.enumerate() {
        if index.is_multiple_of(1024) {
            check_interrupted(interrupted)?;
        }
        match result {
            Ok(record) => matches.observe(record),
            Err(e) => log::log!(
                e.log_level(),
                "Pre-scan: skipping malformed record in '{}': {e}",
                path.display()
            ),
        }
    }
    Ok(())
}
