//! CSV export: lifecycle and field serialization.
mod row;

use super::fields::Projection;
use super::{ExportStats, Exporter, ensure_parent_dir};
use crate::config;
use crate::error::{Error, ExportError, Result};
use crate::infrastructure::io_diagnostic;
use crate::model::LogRecord;
use row::CsvRow;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WriteMode {
    Truncate,
    Append,
}

pub struct CsvExporter {
    path: PathBuf,
    write_mode: WriteMode,
    writer: Option<BufWriter<File>>,
    needs_separator: bool,
    stats: ExportStats,
    row: CsvRow,
    pub(super) projection: Projection,
    include_performance_metrics: bool,
}

impl std::fmt::Debug for CsvExporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CsvExporter")
            .field("path", &self.path)
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl CsvExporter {
    #[must_use]
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            write_mode: WriteMode::Truncate,
            writer: None,
            needs_separator: false,
            stats: ExportStats::new(),
            row: CsvRow::new(),
            projection: Projection::from_config(None, true),
            include_performance_metrics: true,
        }
    }

    #[must_use]
    pub fn from_config(config: &config::CsvExporterConfig) -> Self {
        let mut e = Self::new(&config.file);
        if config.append {
            e.write_mode = WriteMode::Append;
        }
        e.include_performance_metrics = config.include_performance_metrics;
        e
    }

    fn build_header(&self) -> Vec<u8> {
        let mut header = Vec::with_capacity(128);
        for (index, field) in self
            .projection
            .csv_fields(self.include_performance_metrics)
            .enumerate()
        {
            if index > 0 {
                header.push(b',');
            }
            header.extend_from_slice(field.name().as_bytes());
        }
        header.push(b'\n');
        header
    }
}

fn writer_ref<'a>(
    w: &'a mut Option<BufWriter<File>>,
    path: &Path,
) -> Result<&'a mut BufWriter<File>> {
    w.as_mut().ok_or_else(|| {
        Error::Export(ExportError::WriteFailed {
            path: path.to_path_buf(),
            reason: "not initialized".to_string(),
        })
    })
}

fn open_for_write(path: &Path, write_mode: WriteMode) -> Result<(File, bool)> {
    ensure_parent_dir(path).map_err(|e| {
        Error::Export(ExportError::WriteFailed {
            path: path.to_path_buf(),
            reason: format!("create dir failed: {}", io_diagnostic::describe(&e)),
        })
    })?;

    let append_mode = write_mode == WriteMode::Append;

    let file = if append_mode {
        OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)
    } else {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)
    }
    .map_err(|e| {
        Error::Export(ExportError::WriteFailed {
            path: path.to_path_buf(),
            reason: format!("open failed: {}", io_diagnostic::describe(&e)),
        })
    })?;

    Ok((file, append_mode))
}

impl Exporter for CsvExporter {
    fn initialize(&mut self) -> Result<()> {
        let current_path = self.path.clone();
        let (file, append_mode) = open_for_write(&current_path, self.write_mode)?;

        // Determine whether to write a header AFTER opening the file, using the
        // actual file size rather than a pre-open exists() check. This eliminates
        // the TOCTOU window where a concurrent writer could create the file between
        // exists() and open(), causing a duplicate header row to be appended.
        // If metadata() fails (e.g. /dev/null), write the header to be safe.
        let file_is_empty = file.metadata().map_or(true, |meta| meta.len() == 0);

        let header = self.build_header();
        self.needs_separator = false;
        if append_mode && !file_is_empty {
            let mut existing = Vec::new();
            BufReader::new(&file)
                .take(header.len() as u64 + 1)
                .read_until(b'\n', &mut existing)
                .map_err(|e| {
                    Error::Export(ExportError::WriteFailed {
                        path: current_path.clone(),
                        reason: format!("read CSV header failed: {}", io_diagnostic::describe(&e)),
                    })
                })?;
            if existing
                .strip_suffix(b"\r\n")
                .or_else(|| existing.strip_suffix(b"\n"))
                .unwrap_or(&existing)
                != &header[..header.len() - 1]
            {
                return Err(Error::Export(ExportError::WriteFailed {
                    path: current_path,
                    reason:
                        "existing CSV header differs from export columns; use a new output file"
                            .into(),
                }));
            }
            // The final CSV row may have no line terminator. Defer the delimiter
            // until a new row is actually exported.
            let mut last = [0];
            let mut reader = &file;
            reader
                .seek(SeekFrom::End(-1))
                .and_then(|_| reader.read_exact(&mut last))
                .map_err(|e| {
                    Error::Export(ExportError::WriteFailed {
                        path: current_path.clone(),
                        reason: format!("read CSV tail failed: {}", io_diagnostic::describe(&e)),
                    })
                })?;
            self.needs_separator = last[0] != b'\n';
        }
        let mut writer = BufWriter::with_capacity(1024 * 1024, file);

        if !append_mode || file_is_empty {
            writer.write_all(&header).map_err(|e| {
                Error::Export(ExportError::WriteFailed {
                    path: current_path,
                    reason: format!("write header failed: {}", io_diagnostic::describe(&e)),
                })
            })?;
        }

        self.writer = Some(writer);
        Ok(())
    }

    fn export(&mut self, sqllog: &LogRecord) -> Result<()> {
        self.export_one_preparsed(sqllog, self.include_performance_metrics, None)
    }

    fn export_one_normalized(
        &mut self,
        sqllog: &LogRecord,
        normalized: Option<&str>,
    ) -> Result<()> {
        self.export_one_preparsed(sqllog, self.include_performance_metrics, normalized)
    }

    fn export_one_preparsed(
        &mut self,
        sqllog: &LogRecord,
        include_pm: bool,
        normalized: Option<&str>,
    ) -> Result<()> {
        let path = self.path.as_path();
        let writer = writer_ref(&mut self.writer, path)?;
        let bytes = self
            .row
            .encode(sqllog, normalized, &self.projection, include_pm);
        let separator: &[u8] = if self.needs_separator { b"\n" } else { b"" };
        writer
            .write_all(separator)
            .and_then(|()| writer.write_all(bytes))
            .map_err(|e| {
                Error::Export(ExportError::WriteFailed {
                    path: path.to_path_buf(),
                    reason: format!("write failed: {}", io_diagnostic::describe(&e)),
                })
            })?;
        self.needs_separator = false;
        self.stats.record_success();
        Ok(())
    }

    fn finalize(&mut self) -> Result<()> {
        if let Some(mut writer) = self.writer.take() {
            let path = self.path.clone();
            writer.flush().map_err(|e| {
                Error::Export(ExportError::WriteFailed {
                    path,
                    reason: format!("flush failed: {}", io_diagnostic::describe(&e)),
                })
            })?;
        }
        Ok(())
    }

    fn stats_snapshot(&self) -> Option<ExportStats> {
        Some(self.stats)
    }
}

impl Drop for CsvExporter {
    fn drop(&mut self) {
        if self.writer.is_some() {
            let _ = self.finalize();
        }
    }
}

#[cfg(all(test, feature = "sqllog"))]
#[path = "../../../tests/unit/infrastructure/output/csv.rs"]
mod tests;
