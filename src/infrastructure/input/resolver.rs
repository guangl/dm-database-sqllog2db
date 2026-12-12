//! Discover input files from explicit paths, directories and glob patterns.
use super::identity::{self, Purpose};
use crate::config::Config;
use crate::error::{Error, ParserError, Result};
use crate::infrastructure::io_diagnostic;
use log::{debug, info, warn};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Accumulate matches per input so preflight can report every invalid or empty path.
#[derive(Default)]
pub(crate) struct InputFiles {
    paths: Vec<PathBuf>,
    explicit: HashSet<PathBuf>,
}

impl InputFiles {
    pub(crate) fn add(&mut self, input: &str) -> Result<usize> {
        let matches = expand_single(input)?;
        let count = matches.len();
        if count == 1 && matches[0] == Path::new(input) {
            self.explicit.insert(matches[0].clone());
        }
        self.paths.extend(matches);
        Ok(count)
    }

    /// Both statistics and export read the same ordered, deduplicated files.
    pub(crate) fn finish(
        mut self,
        cfg: &Config,
        purpose: Purpose,
        config_path: Option<&Path>,
    ) -> Result<Vec<PathBuf>> {
        self.paths.sort();
        self.paths.dedup();
        identity::resolve(cfg, purpose, self.paths, &self.explicit, config_path)
    }
}

pub(crate) fn configured_files(
    cfg: &Config,
    purpose: Purpose,
    config_path: Option<&Path>,
) -> Result<Vec<PathBuf>> {
    let mut files = InputFiles::default();
    for input in &cfg.sqllog.inputs {
        files.add(input)?;
    }
    files.finish(cfg, purpose, config_path)
}

/// 展开单条 input（文件/目录/glob 模式）为日志文件列表
fn expand_single(input: &str) -> Result<Vec<PathBuf>> {
    let path = Path::new(input);
    // Brackets are valid in literal file and directory names.
    if input.contains(['*', '?', '[']) && !path.exists() {
        return scan_glob(input);
    }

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

    let entries = glob::glob(pattern).map_err(|e| {
        Error::Parser(ParserError::InvalidPath {
            path: PathBuf::from(pattern),
            reason: format!("invalid glob pattern: {e}. Check glob syntax (e.g. wildcards must not include unmatched brackets)"),
            line_number: None,
        })
    })?;
    let mut log_files = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| ParserError::ReadDirFailed {
            path: e.path().to_owned(),
            reason: io_diagnostic::describe(e.error()),
        })?;
        if path.is_file() && path.extension().is_some_and(|ext| ext == "log") {
            log_files.push(path);
        }
    }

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
