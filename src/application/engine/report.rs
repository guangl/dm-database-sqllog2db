//! Run 收尾输出：终端运行摘要与解析错误日志文件写出。

use crate::error::ErrorStats;
use crate::infrastructure::io_diagnostic;
use std::io::Write;
use std::path::PathBuf;

/// 运行结果摘要数据（供 [`print_run_summary`] 渲染）。
pub(super) struct RunSummary<'a> {
    pub(super) output_file: &'a str,
    pub(super) error_file: Option<&'a str>,
    pub(super) elapsed: f64,
    pub(super) processed_files: &'a [(PathBuf, usize)],
}

/// 输出运行摘要（文件数、记录数、耗时、错误统计）。`quiet` 为 true 时不输出任何内容。
pub(super) fn print_run_summary(
    quiet: bool,
    verbose: bool,
    summary: &RunSummary<'_>,
    run_stats: &ErrorStats,
) {
    let RunSummary {
        output_file,
        error_file,
        elapsed,
        processed_files,
    } = *summary;
    let total_records = run_stats.records_exported;
    if !quiet {
        if verbose && !processed_files.is_empty() {
            for (path, count) in processed_files {
                eprintln!("Processed: {} — {} records", path.display(), count);
            }
        }
        eprintln!(
            "\n✓ SQL Log Export Task Completed in {elapsed:.2}s — {total_records} records → {output_file}",
        );
        if run_stats.has_errors() {
            eprintln!(
                "  Errors: {} total ({} parse, {} export)",
                run_stats.total_errors, run_stats.parse_errors, run_stats.export_errors
            );
            if let Some(path) = error_file {
                eprintln!("  Error log: {path}");
            }
        }
        if verbose && run_stats.has_errors() {
            eprintln!(
                "  errors by type: encoding={}, field_missing={}, parse_failed={}",
                run_stats
                    .by_type
                    .get(&crate::error::ErrorKind::EncodingError)
                    .copied()
                    .unwrap_or(0),
                run_stats
                    .by_type
                    .get(&crate::error::ErrorKind::FieldMissing)
                    .copied()
                    .unwrap_or(0),
                run_stats
                    .by_type
                    .get(&crate::error::ErrorKind::ParseFailed)
                    .copied()
                    .unwrap_or(0),
            );
        }
        if run_stats.filtered_out > 0 {
            let total_read = total_records as u64 + run_stats.filtered_out;
            // 整数千分数运算避免 u64 → f64 有损转换；显示一位小数百分比。
            let permille = run_stats
                .filtered_out
                .saturating_mul(1000)
                .checked_div(total_read)
                .unwrap_or(0);
            eprintln!(
                "  filtered: {} records ({}.{}% of {} total)",
                run_stats.filtered_out,
                permille / 10,
                permille % 10,
                total_read
            );
        }
        if run_stats
            .by_type
            .get(&crate::error::ErrorKind::EncodingError)
            .copied()
            .unwrap_or(0)
            > 0
        {
            eprintln!("  hint: 多行 encoding_error — 建议检查文件编码是否为 GBK/GB18030");
        }
        if run_stats
            .by_type
            .get(&crate::error::ErrorKind::FieldMissing)
            .copied()
            .unwrap_or(0)
            > 0
        {
            eprintln!("  hint: 多行 field_missing — 建议确认日志格式与 DM SQL log 格式一致");
        }
    }
}

/// 将本次解析错误记录批量写出到配置的 error log 文件，覆盖已有内容。
/// 无配置或无错误时为空操作；写出失败仅 warn 不终止。
pub(super) fn write_error_log<'a>(
    cfg: &'a crate::config::Config,
    stats: &ErrorStats,
) -> Option<&'a str> {
    let path = &cfg.error.as_ref()?.file;
    if stats.parse_error_records.is_empty() {
        return None;
    }
    match write_error_records(path, stats) {
        Ok(()) => Some(path),
        Err(e) => {
            log::error!(
                "Failed to write error log {path}: {}",
                io_diagnostic::describe(&e)
            );
            None
        }
    }
}

fn write_error_records(path: &str, stats: &ErrorStats) -> std::io::Result<()> {
    let mut writer = std::io::BufWriter::new(std::fs::File::create(path)?);
    render_errors(&mut writer, stats)?;
    writer.flush()
}

pub(super) fn render_errors(writer: &mut dyn Write, stats: &ErrorStats) -> std::io::Result<()> {
    let truncated = stats.parse_errors > stats.parse_error_records.len();
    for rec in &stats.parse_error_records {
        write!(writer, "[ERROR] ")?;
        if rec.line_number > 0 {
            write!(writer, "line {}: ", rec.line_number)?;
        }
        writeln!(
            writer,
            "{}  reason: {}",
            rec.raw_truncated,
            rec.kind.kind_display()
        )?;
    }
    if truncated {
        writeln!(
            writer,
            "[truncated; showing first 10000 of {} total parse errors]",
            stats.parse_errors
        )?;
    }
    Ok(())
}
