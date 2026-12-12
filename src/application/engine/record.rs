//! Stream input records through filtering, parameter binding and the active exporter.
use super::progress::FileProgress;
use crate::config::Config;
use crate::error::{ErrorStats, Result};
use crate::exporter::ExporterManager;
use crate::input::{InputParseError, export_records};
use crate::model::LogRecord;
use crate::pipeline::Pipeline;
use crate::pipeline::normalizer::Normalizer;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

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
    normalization: Option<Normalizer<'a>>,
    plain_csv: bool,
    collect_parse_errors: bool,
}

impl<'a> RecordWriter<'a> {
    pub(super) fn new(
        cfg: &'a Config,
        pipeline: &'a Pipeline,
        exporter: &'a mut ExporterManager,
    ) -> Self {
        let normalization = cfg
            .replace_parameters
            .as_ref()
            .filter(|_| exporter.includes_normalized_sql())
            .map(Normalizer::new);
        let plain_csv = exporter.is_csv() && pipeline.is_empty() && normalization.is_none();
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
                normalization.observe_filtered(record);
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
        stats: &mut ErrorStats,
    ) {
        if let Some(normalization) = &mut self.normalization {
            normalization.reset();
        }
        let path = file.path;
        let records = match export_records(path, self.plain_csv) {
            Ok(records) => records,
            Err(e) => {
                log::log!(e.log_level(), "parse failed for '{}': {e}", path.display());
                stats.record_parse_failure(path, &e, self.collect_parse_errors);
                return;
            }
        };
        Self::process_records(
            file,
            interrupted,
            stats,
            records,
            self.collect_parse_errors,
            |record, stats| self.write_record(record, stats),
        );
    }

    pub(super) fn process_records(
        file: &FileProgress<'_>,
        interrupted: &AtomicBool,
        stats: &mut ErrorStats,
        records: impl Iterator<Item = std::result::Result<LogRecord, InputParseError>>,
        collect_errors: bool,
        mut write: impl FnMut(&LogRecord, &mut ErrorStats) -> Result<()>,
    ) {
        let path = file.path;

        for (index, result) in records.enumerate() {
            match result {
                Ok(record) => {
                    if let Err(e) = write(&record, stats)
                        && record_export_error(stats, path, &e)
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
                    stats.record_parse_failure(path, &e, collect_errors);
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
    }
}
