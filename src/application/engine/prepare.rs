//! Prepare the input sources and collect transaction IDs for the export filters.

use crate::config::Config;
use crate::error::Result;
use crate::input::open_log_file;
use crate::pipeline::filters::transaction::TransactionFilters;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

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
    Err(crate::error::ParserError::NoFilesFound {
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
    loop {
        if interrupted.load(std::sync::atomic::Ordering::Acquire) {
            return Err(crate::error::Error::Interrupted);
        }
        match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => spool.write_all(&buffer[..n])?,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(spool)
}

pub(crate) fn check_logging_identity(
    cfg: &Config,
    inputs: &[PathBuf],
    exporting: bool,
) -> Result<()> {
    let Some(file) = cfg.logging.as_ref().and_then(|log| log.file.as_deref()) else {
        return Ok(());
    };
    let path = Path::new(file);
    check_inputs(path, "logging.file", inputs)?;
    if exporting {
        if inputs.is_empty() && cfg!(unix) && !std::io::stdin().is_terminal() {
            check_inputs(path, "logging.file", &[PathBuf::from("/dev/stdin")])?;
        }
        if let Some(output) = cfg.exporter.output_file() {
            check_destination("logging.file", path, Path::new(output))?;
        }
        if let Some(error) = &cfg.error {
            check_destination("logging.file", path, Path::new(&error.file))?;
        }
    }
    Ok(())
}

/// Reject output aliases before opening a truncating or appending writer.
pub(super) fn check_output_identity(cfg: &Config, inputs: &[PathBuf]) -> Result<()> {
    let Some(output) = cfg.exporter.output_file().map(Path::new) else {
        return Ok(());
    };
    check_logging_identity(cfg, inputs, true)?;
    check_inputs(output, "exporter.file", inputs)?;
    if let Some(error) = &cfg.error {
        let path = Path::new(&error.file);
        check_inputs(path, "error.file", inputs)?;
        check_destination("error.file", path, output)?;
    }
    Ok(())
}

// Compare future destinations via their parents too, e.g. out.csv and ./out.csv.
pub(super) fn check_destination(field: &str, path: &Path, output: &Path) -> Result<()> {
    use crate::input::destination;
    if path == output
        || destination(path).is_some_and(|p| Some(p) == destination(output))
        || (path.try_exists()? && find_alias(output, std::slice::from_ref(&path))?.is_some())
    {
        return Err(crate::error::ConfigError::InvalidValue {
            field: field.into(),
            value: path.display().to_string(),
            reason: format!("log destination conflicts with file '{}'", output.display()),
        }
        .into());
    }
    Ok(())
}

fn check_inputs(output: &Path, field: &str, inputs: &[PathBuf]) -> Result<()> {
    if let Some(input) = find_alias(output, inputs)? {
        return Err(crate::error::ConfigError::InvalidValue {
            field: field.into(),
            value: output.display().to_string(),
            reason: format!("output refers to input file '{}'", input.display()),
        }
        .into());
    }
    Ok(())
}

fn find_alias<'a, P: AsRef<Path>>(output: &Path, inputs: &'a [P]) -> Result<Option<&'a Path>> {
    let metadata = match std::fs::metadata(output) {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    #[cfg(unix)]
    let same_as_output = |input: &Path| -> std::io::Result<bool> {
        use std::os::unix::fs::MetadataExt;
        let other = input.metadata()?;
        Ok(metadata.dev() == other.dev() && metadata.ino() == other.ino())
    };
    #[cfg(windows)]
    let same_as_output = {
        let _ = metadata;
        let handle = same_file::Handle::from_path(output)?;
        move |input: &Path| same_file::Handle::from_path(input).map(|other| other == handle)
    };
    for input in inputs {
        if same_as_output(input.as_ref())? {
            return Ok(Some(input.as_ref()));
        }
    }
    Ok(None)
}

/// 在有事务级过滤器时执行预扫描并合并 trxid，返回合并后的 Config。
/// `None` = 无需预扫描（无事务过滤器）；`Some` = 已合并 trxid 的新 Config。
pub(super) fn merge_trxid_prescan(cfg: &Config, log_files: &[PathBuf]) -> Option<Config> {
    let filters = cfg
        .filter
        .as_ref()
        .filter(|f| f.has_transaction_filters())?;
    let matches = scan_for_trxids_by_transaction_filters(
        log_files,
        &TransactionFilters::for_prescan(filters),
    );
    let mut final_cfg = cfg.clone();
    let merged = final_cfg.filter.as_mut()?;
    merged.merge_found_trxids(matches.included.into_iter().collect());
    merged
        .include
        .trxids
        .as_mut()
        .expect("merge initializes transaction IDs")
        .retain(|id| !matches.excluded.contains(id));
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
            Ok(record) if record.trxid.is_empty() => {}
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
