//! CSV export: lifecycle and field serialization.
mod row;

use super::fields::Projection;
use super::{ExportStats, Exporter, ensure_parent_dir, write_error, write_failure};
use crate::config::CsvExporterConfig;
use crate::error::Result;
use crate::model::LogRecord;
use row::CsvRow;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WriteMode {
    Disabled,
    Truncate,
    Append,
}

pub struct CsvExporter {
    path: PathBuf,
    write_mode: WriteMode,
    needs_separator: bool,
    writer: Option<BufWriter<File>>,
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
        Self::for_path(path.as_ref(), Projection::default())
    }

    #[must_use]
    pub fn from_config(config: &CsvExporterConfig) -> Self {
        Self::with_projection(config, Projection::default())
    }

    pub(super) fn with_projection(config: &CsvExporterConfig, projection: Projection) -> Self {
        let mut exporter = Self::for_path(Path::new(&config.file), projection);
        if config.append {
            exporter.write_mode = WriteMode::Append;
        } else if !config.overwrite {
            exporter.write_mode = WriteMode::Disabled;
        }
        exporter.include_performance_metrics = config.include_performance_metrics;
        exporter
    }

    fn for_path(path: &Path, projection: Projection) -> Self {
        Self {
            path: path.to_path_buf(),
            write_mode: WriteMode::Truncate,
            writer: None,
            needs_separator: false,
            stats: ExportStats::new(),
            row: CsvRow::new(),
            projection,
            include_performance_metrics: true,
        }
    }

    fn build_header(&self) -> Vec<u8> {
        let mut header = Vec::with_capacity(128);
        self.projection
            .visit_csv(self.include_performance_metrics, |first, field| {
                if !first {
                    header.push(b',');
                }
                header.extend_from_slice(field.name().as_bytes());
            });
        header.push(b'\n');
        header
    }
}

fn open_for_write(path: &Path, mode: WriteMode) -> Result<File> {
    ensure_parent_dir(path).map_err(write_failure(path, "create dir"))?;
    let mut options = OpenOptions::new();
    options.create(true);
    match mode {
        WriteMode::Disabled => {
            return Err(write_error(
                path,
                "CSV overwrite and append are both disabled",
            ));
        }
        WriteMode::Append => options.read(true).append(true),
        WriteMode::Truncate => options.write(true).truncate(true),
    };
    options.open(path).map_err(write_failure(path, "open"))
}

/// Read at most one header, allowing an extra byte for a CRLF terminator.
fn verify_header(file: &File, path: &Path, header: &[u8]) -> Result<()> {
    let mut existing = Vec::new();
    BufReader::new(file)
        .take(header.len() as u64 + 1)
        .read_until(b'\n', &mut existing)
        .map_err(write_failure(path, "read CSV header"))?;
    if existing
        .strip_suffix(b"\r\n")
        .or_else(|| existing.strip_suffix(b"\n"))
        .unwrap_or(&existing)
        != &header[..header.len() - 1]
    {
        return Err(write_error(
            path,
            "existing CSV header differs from export columns; use a new output file",
        ));
    }
    Ok(())
}

impl Exporter for CsvExporter {
    fn initialize(&mut self) -> Result<()> {
        let file = open_for_write(&self.path, self.write_mode)?;
        // Check the opened file, since it may have been created during open.
        let append_existing = self.write_mode == WriteMode::Append
            && file.metadata().is_ok_and(|meta| meta.len() > 0);
        let header = self.build_header();
        let mut writer = BufWriter::with_capacity(1024 * 1024, file);
        self.needs_separator = false;
        if append_existing {
            verify_header(writer.get_ref(), &self.path, &header)?;
            // Only add a missing line break if a new record actually follows.
            let mut last = [0];
            let mut reader = writer.get_ref();
            reader
                .seek(SeekFrom::End(-1))
                .and_then(|_| reader.read_exact(&mut last))
                .map_err(write_failure(&self.path, "read CSV tail"))?;
            self.needs_separator = last[0] != b'\n';
        } else {
            writer
                .write_all(&header)
                .map_err(write_failure(&self.path, "write header"))?;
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
        let bytes = self
            .row
            .encode(sqllog, normalized, &self.projection, include_pm);
        let separator: &[u8] = if self.needs_separator { b"\n" } else { b"" };
        writer
            .write_all(separator)
            .and_then(|()| writer.write_all(bytes))
            .map_err(write_failure(path, "write"))?;
        self.needs_separator = false;
        self.stats.record_success();
        Ok(())
    }

    fn finalize(&mut self) -> Result<()> {
        if let Some(mut writer) = self.writer.take() {
            writer.flush().map_err(write_failure(&self.path, "flush"))?;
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
