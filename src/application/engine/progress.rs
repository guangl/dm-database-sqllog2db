//! Terminal progress for an ordered stream of input files.
use crate::error::ErrorStats;
use indicatif::{ProgressBar, ProgressStyle};
use std::path::Path;
use std::time::Instant;

pub(super) struct Console<'a> {
    pub(super) quiet: bool,
    pub(super) verbose: bool,
    pub(super) pb: Option<&'a ProgressBar>,
}

pub(super) struct FileProgress<'a> {
    pub(super) path: &'a Path,
    index: usize,
    total: usize,
    bar: Option<&'a ProgressBar>,
    start: Instant,
    // The writer updates a single set of counters for the entire export.
    initial_records: usize,
    initial_errors: usize,
    initial_parse_errors: usize,
}

impl<'a> FileProgress<'a> {
    pub(super) fn start(
        console: &Console<'a>,
        path: &'a Path,
        index: usize,
        total: usize,
        stats: &ErrorStats,
    ) -> Self {
        if console.verbose {
            eprintln!("Processing: {}", path.display());
        }
        let file = Self {
            path,
            index,
            total,
            bar: console.pb,
            start: Instant::now(),
            initial_records: stats.records_exported,
            initial_errors: stats.total_errors,
            initial_parse_errors: stats.parse_errors,
        };
        if let Some(bar) = file.bar {
            bar.set_message(format!("[{index}/{total}] {}", file.name()));
        }
        file
    }

    fn name(&self) -> std::borrow::Cow<'_, str> {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
    }

    pub(super) fn update_speed(&self, exported: usize) {
        if let Some(bar) = self.bar {
            let records =
                f64::from(u32::try_from(exported - self.initial_records).unwrap_or(u32::MAX));
            let rate = records / self.start.elapsed().as_secs_f64().max(1e-9);
            let speed = if rate >= 10_000.0 {
                format!("{:.0}k rec/s", rate / 1000.0)
            } else {
                format!("{rate:.0} rec/s")
            };
            bar.set_message(format!("{} | {speed}", self.name()));
        }
    }

    pub(super) fn finish(self, stats: &ErrorStats) -> usize {
        let path = self.path.display();
        let records = stats.records_exported - self.initial_records;
        let errors = stats.total_errors - self.initial_errors;
        let parse_errors = stats.parse_errors - self.initial_parse_errors;
        let elapsed = self.start.elapsed().as_secs_f64();
        if parse_errors > 0 {
            log::warn!("{path}: {parse_errors} parse errors");
        }
        log::info!("File {path}: {records} records, {errors} errors, total {elapsed:.2}s");
        if let Some(bar) = self.bar {
            let errors_label = if errors > 0 {
                format!(", {errors} errors")
            } else {
                String::new()
            };
            bar.set_message(format!(
                "✓ [{}/{}] {path} — {records}{errors_label}, {elapsed:.2}s",
                self.index, self.total,
            ));
            bar.inc(1);
        }
        records
    }
}

/// 创建文件计数进度条，`show_progress` 为 false 时返回 `None`。
/// `total_files` 决定 `{pos}/{len}` 计数器的上限，ETA 由 indicatif 自动计算。
pub(super) fn make_progress_bar(show_progress: bool, total_files: usize) -> Option<ProgressBar> {
    if show_progress {
        let bar = ProgressBar::new(total_files as u64);
        bar.set_style(
            ProgressStyle::with_template("{spinner:.cyan} [{pos}/{len}] {wide_msg} | eta {eta}")
                .unwrap_or_else(|_| ProgressStyle::default_bar())
                .tick_chars("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏ "),
        );
        bar.enable_steady_tick(std::time::Duration::from_millis(80));
        Some(bar)
    } else {
        None
    }
}
