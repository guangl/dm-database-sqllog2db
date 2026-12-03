use crate::error::{Error, ParserError, Result};
/// 输入文件发现模块。
///
/// 解析器适配器由 `streaming` 模块负责；这里仅展开文件、目录和 glob 输入。
use crate::infrastructure::io_diagnostic;
use log::{debug, info, warn};
use std::path::{Path, PathBuf};

/// 日志输入解析器。
#[derive(Debug)]
pub(crate) struct InputResolver {
    /// 日志输入列表（每条可为文件路径、目录路径或 glob 模式）
    inputs: Vec<String>,
}

impl InputResolver {
    /// 创建新的输入解析器，接受多个输入路径/模式。
    pub(crate) fn new(inputs: Vec<String>) -> Self {
        Self { inputs }
    }

    /// Avoid reading our own diagnostic logs when a directory contains them.
    pub(crate) fn configured_files(cfg: &crate::config::Config) -> Result<Vec<PathBuf>> {
        let mut files = Self::new(cfg.sqllog.inputs.clone()).log_files()?;
        let diagnostic_files: Vec<_> = [
            cfg.logging.as_ref().and_then(|log| log.file.as_ref()),
            cfg.error.as_ref().map(|log| &log.file),
        ]
        .into_iter()
        .flatten()
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .collect();
        if !diagnostic_files.is_empty() {
            files.retain(|path| {
                !path
                    .canonicalize()
                    .is_ok_and(|p| diagnostic_files.contains(&p))
            });
        }
        Ok(files)
    }

    /// 返回所有日志文件的路径列表（已合并去重排序）
    /// 空结果返回 Ok(空 Vec)；NoFilesFound 由 `handle_run` 层触发
    pub(crate) fn log_files(&self) -> Result<Vec<PathBuf>> {
        let mut all = Vec::new();
        for input in &self.inputs {
            let mut files = Self::expand_single(input)?;
            all.append(&mut files);
        }
        all.sort();
        all.dedup();
        Ok(all)
    }

    /// 展开单条 input（文件/目录/glob 模式）为日志文件列表
    fn expand_single(input: &str) -> Result<Vec<PathBuf>> {
        // Glob 模式检测
        if input.contains('*') || input.contains('?') || input.contains('[') {
            return Self::scan_glob(input);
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

        let mut log_files = Vec::new();

        if metadata.is_file() {
            // 单个文件
            info!("Parsing single log file: {}", path.display());
            log_files.push(path.to_path_buf());
        } else if metadata.is_dir() {
            // 目录：扫描所有 .log 文件
            info!("Scanning log directory: {}", path.display());

            log_files = Self::scan_directory(path)?;

            if log_files.is_empty() {
                warn!("No .log files found in directory {}", path.display());
            } else {
                info!("Found {} log files", log_files.len());
            }
        } else {
            return Err(Error::Parser(ParserError::InvalidPath {
                path: PathBuf::from(input),
                reason: "既不是文件也不是目录".to_string(),
                line_number: None,
            }));
        }

        log_files.sort();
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
        #[cfg(not(windows))]
        let pattern_normalized = pattern.to_owned();
        let pattern = pattern_normalized.as_str();

        let mut log_files: Vec<PathBuf> = glob::glob(pattern)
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

        log_files.sort();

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
}

#[cfg(test)]
#[path = "../../../tests/unit/input/resolver.rs"]
mod tests;
