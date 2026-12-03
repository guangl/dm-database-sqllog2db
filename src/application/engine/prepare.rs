//! Prepare the input sources and collect transaction IDs for the export filters.

use crate::config::Config;
use crate::error::Result;
use crate::input::open_log_file;
use crate::pipeline::filters::transaction::TransactionFilters;
use log::{info, warn};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

/// 解析输入文件列表并检测 stdin pipe 模式。
/// 返回 `(log_files, is_stdin_pipe)`。当无文件且非 Unix stdin pipe 时返回错误。
pub(super) fn resolve_input_files(
    cfg: &Config,
    log_files: Vec<PathBuf>,
) -> Result<(Vec<PathBuf>, bool)> {
    // Stdin pipe mode: fall back when no log files found AND stdin is not a terminal.
    // /dev/stdin is Unix-only; skip pipe mode on Windows.
    #[cfg(target_os = "windows")]
    let is_stdin_pipe = false;
    #[cfg(not(target_os = "windows"))]
    let is_stdin_pipe = log_files.is_empty() && !std::io::stdin().is_terminal();
    let log_files = if is_stdin_pipe {
        info!("No log files found, reading from stdin (pipe mode)");
        vec![PathBuf::from("/dev/stdin")]
    } else if log_files.is_empty() {
        // On Windows, if stdin is piped but no files found, warn the user that stdin
        // pipe mode is not supported on this platform.
        #[cfg(target_os = "windows")]
        if !std::io::stdin().is_terminal() {
            warn!("Stdin pipe mode is not supported on Windows. No log files found.");
        }
        return Err(crate::error::Error::Parser(
            crate::error::ParserError::NoFilesFound {
                inputs: cfg.sqllog.inputs.clone(),
            },
        ));
    } else {
        log_files
    };
    Ok((log_files, is_stdin_pipe))
}

/// 在有事务级过滤器时执行预扫描并合并 trxid，返回合并后的 Config。
/// `None` = 无需预扫描（无事务过滤器，或 stdin pipe 降级）；`Some` = 已合并 trxid 的新 Config。
pub(super) fn merge_trxid_prescan(
    cfg: &Config,
    log_files: &[PathBuf],
    is_stdin_pipe: bool,
    quiet: bool,
) -> Option<Config> {
    let filters = cfg
        .filter
        .as_ref()
        .filter(|f| f.has_transaction_filters())?;
    if is_stdin_pipe {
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
        return None;
    }

    let matches =
        scan_for_trxids_by_transaction_filters(log_files, &TransactionFilters::new(filters));
    let mut final_cfg = cfg.clone();
    let merged = final_cfg.filter.as_mut()?;
    merged.merge_found_trxids(matches.included.into_iter().collect());
    if let Some(ids) = &mut merged.include.trxids {
        ids.retain(|id| !matches.excluded.contains(id));
    }
    merged.include.clear_transaction_filters();
    merged.exclude.clear_transaction_filters();
    Some(final_cfg)
}

/// IDs selected or vetoed anywhere in the input set. Apply vetoes after all files.
#[derive(Debug, Default)]
pub(super) struct TransactionMatches {
    pub(super) included: std::collections::HashSet<String>,
    excluded: std::collections::HashSet<String>,
}

pub(super) fn scan_for_trxids_by_transaction_filters(
    log_files: &[PathBuf],
    filters: &TransactionFilters,
) -> TransactionMatches {
    log::info!(
        "Pre-scanning {} files for transaction-level filters...",
        log_files.len()
    );
    let mut matches = TransactionMatches::default();
    for path in log_files {
        scan_file(path, filters, &mut matches);
    }
    matches
}

fn scan_file(path: &Path, filters: &TransactionFilters, matches: &mut TransactionMatches) {
    let records = match open_log_file(path) {
        Ok(records) => records,
        Err(e) => {
            log::log!(
                e.log_level(),
                "Pre-scan: failed to parse '{}': {e}",
                path.display()
            );
            return;
        }
    };
    for result in records {
        match result {
            Ok(record) => {
                if filters.includes(&record) {
                    matches.included.insert(record.trxid.clone());
                }
                if filters.excludes(&record) {
                    matches.excluded.insert(record.trxid);
                }
            }
            Err(e) => log::log!(
                e.log_level(),
                "Pre-scan: skipping malformed record in '{}': {e}",
                path.display()
            ),
        }
    }
}
