//! Stream input records through filtering, parameter binding and the active exporter.
use super::progress::FileProgress;
use crate::config::Config;
use crate::error::{ErrorKind, ErrorStats, ParseErrorRecord, Result};
use crate::exporter::ExporterManager;
use crate::input::{InputParseError, export_records};
use crate::model::LogRecord;
use crate::pipeline::normalizer::{ParamBuffer, cache_params, compute_normalized};
use crate::pipeline::{FieldMask, OutputConfig, Pipeline};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Bindings are local to one input file; the buffers can be reused between files.
struct Normalization<'a> {
    tags: &'a [String],
    placeholder: Option<bool>,
    params: ParamBuffer,
    scratch: Vec<u8>,
}

impl<'a> Normalization<'a> {
    fn from_config(cfg: &'a Config) -> Option<Self> {
        let options = cfg.replace_parameters.as_ref()?;
        let mask = cfg
            .output
            .as_ref()
            .map_or(FieldMask::ALL, OutputConfig::field_mask);
        mask.includes_normalized_sql().then(|| Self {
            tags: &options.tags,
            placeholder: options.placeholder_override(),
            params: ParamBuffer::new(),
            scratch: Vec::with_capacity(4096),
        })
    }

    fn normalized_sql(&mut self, record: &LogRecord) -> Option<&str> {
        if self.params.is_empty() && record.tag.is_some() {
            return None;
        }
        compute_normalized(
            record,
            &record.sql,
            &mut self.params,
            self.tags,
            self.placeholder,
            &mut self.scratch,
        )
    }
}

/// A fatal write invalidates this export. Recoverable errors only skip the row.
fn record_export_error(stats: &mut ErrorStats, path: &Path, error: &crate::error::Error) -> bool {
    crate::logging::report_error(format_args!(
        "[{}] {}: {error}",
        error.severity(),
        path.display()
    ));
    if error.is_fatal() {
        stats.set_fatal(error.to_string());
        true
    } else {
        stats.add_export_error();
        false
    }
}

pub(super) struct RecordWriter<'a> {
    pipeline: &'a Pipeline,
    exporter: &'a mut ExporterManager,
    normalization: Option<Normalization<'a>>,
    plain_csv: bool,
    collect_parse_errors: bool,
}

impl<'a> RecordWriter<'a> {
    pub(super) fn new(
        cfg: &'a Config,
        pipeline: &'a Pipeline,
        exporter: &'a mut ExporterManager,
    ) -> Self {
        let normalization = Normalization::from_config(cfg);
        let plain_csv = matches!(exporter, ExporterManager::Csv(_))
            && pipeline.is_empty()
            && normalization.is_none();
        Self {
            pipeline,
            normalization,
            exporter,
            plain_csv,
            collect_parse_errors: cfg.error.is_some(),
        }
    }

    fn write_record(&mut self, record: &LogRecord, stats: &mut ErrorStats) -> Result<()> {
        if !self.pipeline.is_empty() && !self.pipeline.run_with_meta(record) {
            if let Some(normalization) = &mut self.normalization {
                cache_params(record, &record.sql, &mut normalization.params);
            }
            stats.filtered_out += 1;
            return Ok(());
        }

        let normalized = self
            .normalization
            .as_mut()
            .and_then(|n| n.normalized_sql(record));
        self.exporter.export_one_normalized(record, normalized)?;
        stats.records_exported += 1;
        Ok(())
    }

    pub(super) fn write_file(
        &mut self,
        file: &FileProgress<'_>,
        interrupted: &AtomicBool,
    ) -> ErrorStats {
        if let Some(normalization) = &mut self.normalization {
            normalization.params.clear();
        }
        let path = file.path;
        let records = match export_records(path, self.plain_csv) {
            Ok(records) => records,
            Err(e) => {
                log::log!(e.log_level(), "parse failed for '{}': {e}", path.display());
                let mut stats = ErrorStats::default();
                Self::record_parse_error(self.collect_parse_errors, &mut stats, path, &e);
                return stats;
            }
        };
        Self::process_records(
            file,
            interrupted,
            records,
            self.collect_parse_errors,
            |record, stats| self.write_record(record, stats),
        )
    }

    pub(super) fn process_records(
        file: &FileProgress<'_>,
        interrupted: &AtomicBool,
        records: impl Iterator<Item = std::result::Result<LogRecord, InputParseError>>,
        collect_errors: bool,
        mut write: impl FnMut(&LogRecord, &mut ErrorStats) -> Result<()>,
    ) -> ErrorStats {
        let path = file.path;
        let mut stats = ErrorStats::default();
        for (index, result) in records.enumerate() {
            match result {
                Ok(record) => {
                    if let Err(e) = write(&record, &mut stats)
                        && record_export_error(&mut stats, path, &e)
                    {
                        break;
                    }
                }
                Err(e) => {
                    log::log!(
                        e.log_level(),
                        "skipping malformed record in '{}': {e}",
                        path.display()
                    );
                    Self::record_parse_error(collect_errors, &mut stats, path, &e);
                }
            }
            // Check every input batch even if all records were rejected or malformed.
            if index % 1024 == 1023 {
                file.update_speed(stats.records_exported);
                if interrupted.load(Ordering::Acquire) {
                    break;
                }
            }
        }
        stats
    }

    fn record_parse_error(
        collect_errors: bool,
        stats: &mut ErrorStats,
        path: &Path,
        error: &InputParseError,
    ) {
        stats.add_parse_error();
        *stats.by_type.entry(ErrorKind::ParseFailed).or_default() += 1;
        if collect_errors && stats.parse_error_records.len() < ErrorStats::MAX_PARSE_RECORDS {
            let detail: String = error.to_string().chars().take(512).collect();
            stats.parse_error_records.push(ParseErrorRecord {
                line_number: 0,
                raw_truncated: format!("{}: {detail}", path.display()),
                kind: ErrorKind::ParseFailed,
            });
        }
    }
}
