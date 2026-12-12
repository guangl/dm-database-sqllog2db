//! Export lifecycle: resolve inputs, prepare filters, execute and report.
mod prepare;
mod progress;
mod record;
mod report;
mod sequential;

#[cfg(all(test, feature = "sqllog"))]
#[path = "../../../tests/unit/application/engine/mod.rs"]
mod tests;

pub(crate) use self::prepare::check_logging_identity;
use self::prepare::{merge_trxid_prescan, resolve_input_files};
use self::progress::{Console, make_progress_bar};
use self::report::{RunSummary, print_run_summary, write_error_log};
use self::sequential::run_sequential;
use crate::config::Config;
use crate::domain::time_range::TimeRange;
use crate::error::{Error, ErrorStats, Result};
use crate::input::configured_files;
use crate::pipeline::filters::build_pipeline;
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
        quiet,
        verbose,
        interrupted,
        TimeRange::default(),
        configured_files(cfg)?,
        total_start,
    )
}

pub(crate) fn run_with_files(
    cfg: &Config,
    quiet: bool,
    verbose: bool,
    interrupted: &Arc<AtomicBool>,
    range: TimeRange,
    log_files: Vec<PathBuf>,
    total_start: Instant,
) -> Result<ErrorStats> {
    let mut stdin = std::io::stdin();
    let piped = cfg!(unix) && !std::io::IsTerminal::is_terminal(&stdin);
    let (log_files, _spool) = resolve_input_files(
        cfg,
        log_files,
        piped.then_some(&mut stdin as &mut dyn std::io::Read),
        interrupted,
    )?;
    prepare::check_output_identity(cfg, &log_files)?;
    let merged = merge_trxid_prescan(cfg, &log_files);
    let final_cfg: &Config = merged.as_ref().unwrap_or(cfg);
    let mut pipeline = build_pipeline(final_cfg, merged.is_some());
    if range.from.is_some() || range.to.is_some() {
        pipeline.add(Box::new(range));
    }
    let pb = make_progress_bar(!quiet, log_files.len());
    let console = Console {
        quiet,
        verbose,
        pb: pb.as_ref(),
    };
    let output = run_sequential(final_cfg, &pipeline, &log_files, &console, interrupted)?;
    if let Some(pb) = &pb {
        pb.finish_and_clear();
    }
    // A dangling symlink or case-insensitive alias may resolve only after export.
    if !output.stats.parse_error_records.is_empty()
        && let Some(error) = &final_cfg.error
        && let Some(file) = final_cfg.exporter.output_file()
    {
        prepare::check_destination("error.file", error.file.as_ref(), file.as_ref())?;
    }
    let error_file = write_error_log(final_cfg, &output.stats);
    if interrupted.load(Ordering::Acquire) {
        return Err(Error::Interrupted);
    }
    print_run_summary(
        quiet,
        verbose,
        &RunSummary {
            output_file: final_cfg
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
