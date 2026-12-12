//! Export lifecycle: resolve inputs, prepare filters, execute and report.
mod prepare;
mod progress;
mod record;
mod report;
mod sequential;

#[cfg(all(test, feature = "sqllog"))]
#[path = "../../../tests/unit/application/engine/mod.rs"]
mod tests;

use self::prepare::ExportPlan;
use self::progress::{Console, make_progress_bar};
use self::report::{RunSummary, print_run_summary, write_error_log};
use self::sequential::run_sequential;
use crate::config::Config;
use crate::domain::time_range::TimeRange;
use crate::error::{Error, ErrorStats, Result};
pub(crate) use crate::input::check_logging_identity;
use crate::input::configured_files;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// 主编排函数：解析日志文件并导出到配置的导出器。
/// 所有导出器共用顺序流式处理和进度展示。
///
/// # Errors
///
/// 未找到任何输入文件、导出器初始化/写出发生致命错误，或运行期间收到中断信号
/// （返回 [`Error::Interrupted`]）时返回错误。
pub fn run(
    cfg: &Config,
    quiet: bool,
    verbose: bool,
    interrupted: &Arc<AtomicBool>,
) -> Result<ErrorStats> {
    cfg.validate_filter_time_range()?;
    cfg.validate_output_fields()?;
    let total_start = Instant::now();
    run_with_files(
        cfg,
        RunOptions {
            quiet,
            verbose,
            range: TimeRange::default(),
        },
        interrupted,
        configured_files(cfg)?,
        total_start,
    )
}

/// Runtime settings that do not come from the TOML configuration.
pub(crate) struct RunOptions {
    pub(crate) quiet: bool,
    pub(crate) verbose: bool,
    pub(crate) range: TimeRange,
}

pub(crate) fn run_with_files(
    cfg: &Config,
    options: RunOptions,
    interrupted: &AtomicBool,
    log_files: Vec<PathBuf>,
    total_start: Instant,
) -> Result<ErrorStats> {
    let RunOptions {
        quiet,
        verbose,
        range,
    } = options;
    let plan = ExportPlan::prepare(cfg, log_files, range, interrupted)?;
    let pb = make_progress_bar(!quiet, plan.files.len());
    let console = Console {
        quiet,
        verbose,
        pb: pb.as_ref(),
    };
    let result = run_sequential(cfg, &plan.pipeline, plan.files, &console, interrupted);
    if let Some(pb) = &pb {
        pb.finish_and_clear();
    }
    let output = result?;
    // A dangling symlink or case-insensitive alias may resolve only after export.
    if !output.stats.parse_error_records.is_empty()
        && let Some(error) = &cfg.error
    {
        crate::input::check_destination(
            "error.file",
            error.file.as_ref(),
            plan.output_file.as_ref(),
        )?;
    }
    let error_file = write_error_log(cfg, &output.stats);
    if interrupted.load(Ordering::Acquire) {
        return Err(Error::Interrupted);
    }
    print_run_summary(
        quiet,
        verbose,
        &RunSummary {
            output_file: plan.output_file,
            error_file,
            elapsed: total_start.elapsed().as_secs_f64(),
            processed_files: &output.files,
        },
        &output.stats,
    );
    Ok(output.stats)
}
