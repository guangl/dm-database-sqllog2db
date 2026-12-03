// 整个模块仅在 binary crate (main.rs) 中使用；lib crate 生产代码不调用。
// 其 `#[cfg(test)]` 单元测试直接引用当前模块中的 items，编译不受影响。

use crate::config::Config;
use crate::infrastructure::io_diagnostic;
use crate::input::InputResolver;
use std::path::Path;

/// 在 run 命令执行前检查基础条件。
/// 返回所有警告/错误，调用方决定是否中止。
#[must_use]
pub fn check(cfg: &Config) -> PreflightResult {
    let mut result = PreflightResult::default();
    for input in &cfg.sqllog.inputs {
        check_log_path(input, &mut result);
    }
    check_output_writable(cfg, &mut result);
    result
}

fn check_log_path(path_str: &str, result: &mut PreflightResult) {
    match InputResolver::new(vec![path_str.to_string()]).log_files() {
        Ok(files) if files.is_empty() => {
            result
                .warnings
                .push(format!("路径 {path_str} 中未找到 .log 文件"));
        }
        Ok(_) => {}
        Err(crate::error::Error::Parser(crate::error::ParserError::PathNotFound { .. })) => {
            result.errors.push(format!(
                "日志路径不存在: {path_str}  (检查 [sqllog].inputs 或 --input 标志) {}",
                io_diagnostic::MISSING
            ));
        }
        Err(e) => {
            result.errors.push(format!("扫描日志路径失败: {e}"));
        }
    }
}

fn check_output_writable(cfg: &Config, result: &mut PreflightResult) {
    if let Some(file) = cfg.exporter.output_file() {
        check_path_writable(file, result);
    }
}

fn check_path_writable(file_path: &str, result: &mut PreflightResult) {
    let path = Path::new(file_path);

    // 若父目录不存在，先尝试创建；创建失败则直接报错，无需继续检查文件。
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty())
        && !parent.exists()
    {
        if let Err(error) = std::fs::create_dir_all(parent) {
            result.errors.push(format!(
                "无法创建输出目录: {}: {}",
                parent.display(),
                io_diagnostic::describe(&error)
            ));
        }
        return;
    }

    // 新文件由导出器按覆盖策略创建，尤其是 Parquet 的 create_new 模式。
    if let Err(err) = std::fs::OpenOptions::new().write(true).open(path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        result.errors.push(format!(
            "输出文件不可写: {file_path}: {}",
            io_diagnostic::describe(&err)
        ));
    }
}

#[derive(Debug, Default)]
pub struct PreflightResult {
    pub(crate) errors: Vec<String>,
    pub(crate) warnings: Vec<String>,
}

impl PreflightResult {
    #[must_use]
    pub(crate) fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    /// 打印所有警告和错误，返回是否有致命错误。
    #[must_use]
    pub fn print_and_check(&self) -> bool {
        for warn in &self.warnings {
            eprintln!("Warning: {warn}");
        }
        for err in &self.errors {
            crate::logging::report_error(format_args!("Error: {err}"));
        }
        self.has_errors()
    }
}

#[cfg(test)]
#[path = "../../tests/unit/application/preflight.rs"]
mod tests;
