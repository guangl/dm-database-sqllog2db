//! Discover input files from explicit paths, directories and glob patterns.
use crate::config::Config;
use crate::error::{Error, ParserError, Result};
use crate::infrastructure::io_diagnostic;
use log::{debug, info, warn};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

/// Resolve the parent without following a final symlink or requiring the file to exist.
pub(crate) fn destination(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    Some(parent.canonicalize().ok()?.join(path.file_name()?))
}

/// Accumulate matches per input so preflight can report every invalid or empty path.
#[derive(Default)]
pub(crate) struct InputFiles {
    paths: Vec<PathBuf>,
}

impl InputFiles {
    pub(crate) fn add(&mut self, input: &str) -> Result<usize> {
        let matches = expand_single(input)?;
        let count = matches.len();
        self.paths.extend(matches);
        Ok(count)
    }

    /// Both statistics and export read the same ordered, deduplicated files.
    pub(crate) fn finish(mut self, cfg: &Config) -> Vec<PathBuf> {
        self.paths.sort();
        self.paths.dedup();
        let diagnostics: Vec<_> = [
            cfg.logging.as_ref().and_then(|log| log.file.as_deref()),
            cfg.error.as_ref().map(|log| log.file.as_str()),
        ]
        .into_iter()
        .flatten()
        .filter_map(|path| destination(Path::new(path)))
        .collect();
        if !diagnostics.is_empty() {
            self.paths.retain(|path| {
                // Keep explicitly named inputs and other aliases for identity checks.
                destination(path).is_none_or(|name| !diagnostics.contains(&name))
                    || cfg
                        .sqllog
                        .inputs
                        .iter()
                        .any(|input| Path::new(input) == path)
            });
        }
        self.paths
    }
}

pub(crate) fn configured_files(cfg: &Config) -> Result<Vec<PathBuf>> {
    let mut files = InputFiles::default();
    for input in &cfg.sqllog.inputs {
        files.add(input)?;
    }
    Ok(files.finish(cfg))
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
pub(crate) fn check_output_identity(cfg: &Config, inputs: &[PathBuf]) -> Result<()> {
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
pub(crate) fn check_destination(field: &str, path: &Path, output: &Path) -> Result<()> {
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

/// 展开单条 input（文件/目录/glob 模式）为日志文件列表
fn expand_single(input: &str) -> Result<Vec<PathBuf>> {
    // Glob 模式检测
    if input.contains(['*', '?', '[']) {
        return scan_glob(input);
    }

    let path = Path::new(input);

    let metadata = std::fs::metadata(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            ParserError::PathNotFound { path: path.into() }
        } else {
            ParserError::InvalidPath {
                path: path.into(),
                reason: io_diagnostic::describe(&error),
                line_number: None,
            }
        }
    })?;

    if metadata.is_file() {
        info!("Parsing single log file: {}", path.display());
        return Ok(vec![path.to_owned()]);
    }
    if !metadata.is_dir() {
        return Err(ParserError::InvalidPath {
            path: path.to_owned(),
            reason: "既不是文件也不是目录".to_string(),
            line_number: None,
        }
        .into());
    }
    info!("Scanning log directory: {}", path.display());
    let log_files = scan_directory(path)?;
    if log_files.is_empty() {
        warn!("No .log files found in directory {}", path.display());
    } else {
        info!("Found {} log files", log_files.len());
    }
    Ok(log_files)
}

fn scan_directory(root: &Path) -> Result<Vec<PathBuf>> {
    let mut dirs = vec![root.to_path_buf()];
    let mut files = Vec::new();
    while let Some(dir) = dirs.pop() {
        let read_error = |error: std::io::Error| ParserError::ReadDirFailed {
            path: dir.clone(),
            reason: io_diagnostic::describe(&error),
        };
        for entry in std::fs::read_dir(&dir).map_err(read_error)? {
            let entry = entry.map_err(read_error)?;
            let kind = entry.file_type().map_err(read_error)?;
            let path = entry.path();
            if kind.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "log")
                && (kind.is_file() || (kind.is_symlink() && path.is_file()))
            {
                debug!("Found log file: {}", path.display());
                files.push(path);
            }
        }
    }
    Ok(files)
}

/// 使用 glob 模式扫描日志文件
fn scan_glob(pattern: &str) -> Result<Vec<PathBuf>> {
    // Windows 路径用反斜杠，glob crate 只接受正斜杠，统一替换
    #[cfg(windows)]
    let pattern_normalized = pattern.replace('\\', "/");
    #[cfg(windows)]
    let pattern = pattern_normalized.as_str();

    let log_files: Vec<PathBuf> = glob::glob(pattern)
        .map_err(|e| {
            Error::Parser(ParserError::InvalidPath {
                path: PathBuf::from(pattern),
                reason: format!("invalid glob pattern: {e}. Check glob syntax (e.g. wildcards must not include unmatched brackets)"),
                line_number: None,
            })
        })?
        .filter_map(|entry| match entry {
            Ok(path) => Some(path),
            Err(error) => {
                log::error!("Skipping glob entry {}: {}", error.path().display(), io_diagnostic::describe(error.error()));
                None
            }
        })
        .filter(|p| p.is_file() && p.extension().is_some_and(|ext| ext == "log"))
        .collect();

    if log_files.is_empty() {
        warn!("No .log files matched glob pattern: {pattern}");
    } else {
        info!(
            "Glob matched {} log files for pattern: {pattern}",
            log_files.len()
        );
    }

    Ok(log_files)
}

#[cfg(test)]
#[path = "../../../tests/unit/input/resolver.rs"]
mod tests;
