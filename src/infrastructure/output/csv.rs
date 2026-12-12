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
    CreateNew,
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
        } else if !config.overwrite {
            e.write_mode = WriteMode::CreateNew;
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

fn write_error(path: &Path, reason: impl Into<String>) -> Error {
    ExportError::WriteFailed {
        path: path.to_owned(),
        reason: reason.into(),
    }
    .into()
}

fn io_error(path: &Path, operation: &str, error: &std::io::Error) -> Error {
    write_error(
        path,
        format!("{operation} failed: {}", io_diagnostic::describe(error)),
    )
}

fn open_for_write(path: &Path, mode: WriteMode) -> Result<File> {
    ensure_parent_dir(path).map_err(|e| io_error(path, "create dir", &e))?;
    let mut options = OpenOptions::new();
    match mode {
        WriteMode::Append => options.create(true).read(true).append(true),
        WriteMode::Truncate => options.create(true).write(true).truncate(true),
        WriteMode::CreateNew => options.write(true).create_new(true),
    }
    .open(path)
    .map_err(|e| io_error(path, "open", &e))
}

/// Validate a nonempty file without modifying it. A final record without
/// a line ending needs a separator only if we actually append a row.
fn check_append(path: &Path, file: &mut File, header: &[u8]) -> Result<bool> {
    let mut existing = Vec::new();
    BufReader::new(&mut *file)
        .take(header.len() as u64 + 1)
        .read_until(b'\n', &mut existing)
        .map_err(|e| io_error(path, "read CSV header", &e))?;
    let names = existing
        .strip_suffix(b"\r\n")
        .or_else(|| existing.strip_suffix(b"\n"))
        .unwrap_or(&existing);
    if Some(names) != header.strip_suffix(b"\n") {
        return Err(write_error(
            path,
            "existing CSV header differs from export columns; use a new output file",
        ));
    }
    let mut last = [0];
    file.seek(SeekFrom::End(-1))
        .and_then(|_| file.read_exact(&mut last))
        .map_err(|e| io_error(path, "read CSV last byte", &e))?;
    Ok(last[0] != b'\n')
}

impl Exporter for CsvExporter {
    fn initialize(&mut self) -> Result<()> {
        let path = self.path.as_path();
        let mut file = open_for_write(path, self.write_mode)?;
        let header = self.build_header();
        let existing = self.write_mode == WriteMode::Append
            && file
                .metadata()
                .map_err(|e| io_error(path, "read CSV metadata", &e))?
                .len()
                > 0;
        self.needs_separator = existing && check_append(path, &mut file, &header)?;
        let mut writer = BufWriter::with_capacity(1024 * 1024, file);
        if !existing {
            writer
                .write_all(&header)
                .map_err(|e| io_error(path, "write header", &e))?;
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
        let writer = self
            .writer
            .as_mut()
            .ok_or_else(|| write_error(path, "not initialized"))?;
        if self.needs_separator {
            writer
                .write_all(b"\n")
                .map_err(|e| io_error(path, "write separator", &e))?;
            self.needs_separator = false;
        }
        let bytes = self
            .row
            .encode(sqllog, normalized, &self.projection, include_pm);
        writer
            .write_all(bytes)
            .map_err(|e| io_error(path, "write", &e))?;
        self.stats.record_success();
        Ok(())
    }

    fn finalize(&mut self) -> Result<()> {
        if let Some(mut writer) = self.writer.take() {
            writer
                .flush()
                .map_err(|e| io_error(&self.path, "flush", &e))?;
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
