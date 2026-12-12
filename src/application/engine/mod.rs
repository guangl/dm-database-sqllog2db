//! Export lifecycle: resolve inputs, prepare filters, execute and report.
mod prepare;
mod progress;
mod record;
mod report;
mod sequential;

#[cfg(all(test, feature = "sqllog"))]
#[path = "../../../tests/unit/application/engine/mod.rs"]
mod tests;

use self::prepare::{check_interrupted, prescan, resolve_input_files};
use self::progress::{Console, make_progress_bar};
use self::report::{RunSummary, print_run_summary, write_error_log};
use self::sequential::run_sequential;
use crate::config::Config;
use crate::domain::time_range::TimeRange;
use crate::error::{ErrorStats, Result};
use crate::input::configured_files;
use crate::pipeline::filters::build_pipeline;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

/// 主编排函数：解析日志文件并导出到配置的导出器。
/// 所有导出器共用顺序流式处理和进度展示。
///
/// # Errors
///
/// 未找到任何输入文件、导出器初始化/写出发生致命错误，或运行期间收到中断信号
/// （返回 [`crate::error::Error::Interrupted`]）时返回错误。
pub fn run(
    cfg: &Config,
    quiet: bool,
    verbose: bool,
    interrupted: &Arc<AtomicBool>,
) -> Result<ErrorStats> {
    let total_start = Instant::now();
    check_interrupted(interrupted)?;
    cfg.validate()?;
    run_with_files(
        cfg,
        quiet,
        verbose,
        interrupted,
        TimeRange::default(),
        configured_files(cfg, crate::input::Purpose::Export, None)?,
        total_start,
    )
}

pub(crate) fn run_with_files(
    cfg: &Config,
    quiet: bool,
    verbose: bool,
    interrupted: &AtomicBool,
    range: TimeRange,
    log_files: Vec<PathBuf>,
    total_start: Instant,
) -> Result<ErrorStats> {
    check_interrupted(interrupted)?;
    let (log_files, is_stdin_pipe) = resolve_input_files(cfg, log_files)?;
    let selection = prescan(cfg, &log_files, is_stdin_pipe, quiet, interrupted)?;
    let mut pipeline = build_pipeline(cfg, selection);
    if range.from.is_some() || range.to.is_some() {
        pipeline.add(Box::new(range));
    }
    let pb = make_progress_bar(!quiet, log_files.len());
    let console = Console {
        quiet,
        verbose,
        pb: pb.as_ref(),
    };
    let output = run_sequential(cfg, &pipeline, &log_files, &console, interrupted)?;
    if let Some(pb) = &pb {
        pb.finish_and_clear();
    }
    let error_file = write_error_log(cfg, &output.stats);
    check_interrupted(interrupted)?;
    print_run_summary(
        quiet,
        verbose,
        &RunSummary {
            output_file: cfg
                .exporter
                .output_file()
                .ok_or(crate::error::ConfigError::NoExporters)?,
            error_file,
            elapsed: total_start.elapsed().as_secs_f64(),
            processed_files: &output.files,
        },
        &output.stats,
    );
    Ok(output.stats)
}
