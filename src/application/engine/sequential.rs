use super::progress::{Console, FileProgress};
use super::record::RecordWriter;
use crate::config::Config;
use crate::error::{ErrorStats, ExportError, Result};
use crate::exporter::ExporterManager;
use crate::pipeline::Pipeline;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) struct RunOutput {
    pub(super) files: Vec<(PathBuf, usize)>,
    pub(super) stats: ErrorStats,
}

pub(super) fn run_sequential(
    cfg: &Config,
    pipeline: &Pipeline,
    log_files: Vec<PathBuf>,
    console: &Console<'_>,
    interrupted: &AtomicBool,
) -> Result<RunOutput> {
    super::prepare::check_interrupted(interrupted)?;
    let mut exporter = ExporterManager::from_config(cfg)?;
    exporter.initialize()?;
    log::info!("Parsing and exporting SQL logs...");
    let result = run_file_loop(
        RecordWriter::new(cfg, pipeline, &mut exporter),
        log_files,
        console,
        interrupted,
    );
    // An unfinished database writer rolls back on drop. File writers still flush on failure.
    let result = if exporter.is_database() {
        let output = result?;
        super::prepare::check_interrupted(interrupted)?;
        Ok(output)
    } else {
        result
    };
    let finalized = exporter.finalize();
    if !console.quiet {
        exporter.log_stats();
    }
    finish_export(result, finalized)
}

pub(super) fn finish_export(result: Result<RunOutput>, finalized: Result<()>) -> Result<RunOutput> {
    match result {
        Ok(output) => finalized.map(|()| output),
        Err(error) => {
            if let Err(finalize_error) = finalized {
                log::warn!("finalize failed during loop error cleanup: {finalize_error}");
            }
            Err(error)
        }
    }
}

fn run_file_loop(
    mut writer: RecordWriter<'_>,
    log_files: Vec<PathBuf>,
    console: &Console<'_>,
    interrupted: &AtomicBool,
) -> Result<RunOutput> {
    let mut output = RunOutput {
        files: Vec::with_capacity(log_files.len()),
        stats: ErrorStats::default(),
    };
    let total = log_files.len();
    for (index, path) in log_files.into_iter().enumerate() {
        if interrupted.load(Ordering::Acquire) {
            break;
        }
        let file = FileProgress::start(console, &path, index + 1, total, &output.stats);
        writer.write_file(&file, interrupted, &mut output.stats);
        let records = file.finish(&output.stats);
        output.add_file(path, records)?;
    }
    Ok(output)
}

impl RunOutput {
    pub(super) fn add_file(&mut self, path: PathBuf, records: usize) -> Result<()> {
        if let Some(reason) = self.stats.fatal_error.take() {
            return Err(ExportError::Fatal { reason }.into());
        }
        self.files.push((path, records));
        Ok(())
    }
}
