use crate::config::{LOG_LEVELS, LoggingConfig};
use crate::error::{Error, FileError, Result};
use crate::infrastructure::io_diagnostic;
use log::{LevelFilter, Metadata, Record};
use std::collections::HashMap;
use std::fmt::Write as FmtWrite;
use std::fs::OpenOptions;
use std::io::Write as IoWrite;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

// 使用 LazyLock 缓存日志级别映射表，避免每次查找时重新构建
static LOG_LEVEL_MAP: LazyLock<HashMap<&'static str, LevelFilter>> = LazyLock::new(|| {
    let mut map = HashMap::with_capacity(5);
    map.insert("trace", LevelFilter::Trace);
    map.insert("debug", LevelFilter::Debug);
    map.insert("info", LevelFilter::Info);
    map.insert("warn", LevelFilter::Warn);
    map.insert("error", LevelFilter::Error);
    map
});

/// Manual UTC timestamp formatter using `std::time::SystemTime`.
///
/// Replaces an external datetime dependency with a pure-std implementation.
/// Uses Howard Hinnant's civil-from-days algorithm to convert Unix seconds
/// to year/month/day without any external crates.
fn format_utc_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    // try_from 溢出仅在 Unix 秒数超过 i64::MAX（约 2.9×10^11 年）时发生；回退到 epoch 起点。
    let days = i64::try_from(secs / 86400).unwrap_or(0);
    let rem = i64::try_from(secs % 86400).unwrap_or(0);

    let hours = rem / 3600;
    let rem = rem % 3600;
    let mins = rem / 60;
    let secs_part = rem % 60;

    // civil_from_days: days since Unix epoch (1970-01-01) → year/month/day
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + i64::from(m <= 2);

    let mut buf = String::with_capacity(19);
    write!(
        buf,
        "{y:04}-{m:02}-{d:02} {hours:02}:{mins:02}:{secs_part:02}",
    )
    .unwrap(); // infallible: writing to a String never fails
    buf
}

/// Errors raised before the CLI has installed a logger still need stderr.
pub(crate) fn report_error(message: std::fmt::Arguments<'_>) {
    if log::log_enabled!(log::Level::Error) {
        log::error!("{message}");
    } else {
        eprintln!("{message}");
    }
}

struct LogFile {
    writer: std::fs::File,
    reporting_failure: bool,
}

/// 自定义简单 Logger：写入文件，可选同时输出到 stdout。
struct SimpleLogger {
    level: LevelFilter,
    file: Mutex<LogFile>,
    path: PathBuf,
    log_to_stdout: bool,
    stderr_level: LevelFilter,
}

impl log::Log for SimpleLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= self.level.max(self.stderr_level)
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let now = format_utc_timestamp();
        let msg = format!(
            "[{}][{}] {} - {}\n",
            now,
            record.level(),
            record.target(),
            record.args()
        );
        if self.log_to_stdout {
            let _ = std::io::stdout().write_all(msg.as_bytes());
        }

        if record.level() <= self.stderr_level {
            let _ = std::io::stderr().write_all(msg.as_bytes());
        }
        if record.level() <= self.level
            && let Ok(mut f) = self.file.lock()
        {
            match f.writer.write_all(msg.as_bytes()) {
                Ok(()) => f.reporting_failure = false,
                Err(error) if !f.reporting_failure => {
                    // Reporting through the logger here would recurse into this same file.
                    f.reporting_failure = true;
                    let _ = writeln!(
                        std::io::stderr(),
                        "Failed to write application log {}: {}",
                        self.path.display(),
                        io_diagnostic::describe(&error)
                    );
                }
                Err(_) => {}
            }
        }
    }

    fn flush(&self) {}
}

/// 初始化日志系统
///
/// `log_to_stdout`: 是否同时向 stdout 输出日志。进度条模式下应传 `false`，
/// 避免日志输出干扰进度条渲染。
///
/// # Errors
///
/// 日志级别字符串非法，或日志目录/文件创建失败时返回错误。
pub fn init_logging(config: &LoggingConfig, log_to_stdout: bool) -> Result<()> {
    let level = parse_log_level(&config.level)?;
    install_logger(config, level, log_to_stdout, LevelFilter::Off)
}

pub(crate) fn init_cli_logging(config: &LoggingConfig, console: LevelFilter) -> Result<()> {
    let level = parse_log_level(&config.level)?;
    install_logger(config, level, false, console)
}

fn install_logger(
    config: &LoggingConfig,
    level: LevelFilter,
    log_to_stdout: bool,
    stderr_level: LevelFilter,
) -> Result<()> {
    let Some(file_path) = &config.file else {
        let _ = env_logger::Builder::new()
            .target(if stderr_level == LevelFilter::Off {
                env_logger::Target::Stdout
            } else {
                env_logger::Target::Stderr
            })
            .filter_level(if stderr_level == LevelFilter::Off {
                level
            } else {
                level.min(stderr_level)
            })
            .try_init();
        return Ok(());
    };
    // 获取显式指定的日志文件路径和目录
    let log_path = Path::new(file_path);
    let parent_dir = log_path.parent().ok_or_else(|| {
        Error::File(FileError::CreateDirectoryFailed {
            path: log_path.to_path_buf(),
            reason: "Failed to get parent directory".to_string(),
        })
    })?;

    // 创建日志目录（如果不存在）
    if !parent_dir.exists() {
        std::fs::create_dir_all(parent_dir).map_err(|e| {
            Error::File(FileError::CreateDirectoryFailed {
                path: parent_dir.to_path_buf(),
                reason: io_diagnostic::describe(&e),
            })
        })?;
    }

    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
        .map_err(|e| {
            Error::File(FileError::CreateDirectoryFailed {
                path: log_path.to_path_buf(),
                reason: io_diagnostic::describe(&e),
            })
        })?;

    let logger = SimpleLogger {
        level,
        file: Mutex::new(LogFile {
            writer: file,
            reporting_failure: false,
        }),
        path: log_path.into(),
        log_to_stdout,
        stderr_level,
    };

    // 注册 logger
    match log::set_boxed_logger(Box::new(logger)) {
        Ok(()) => {
            log::set_max_level(level.max(stderr_level));
        }
        Err(_) => {
            eprintln!(
                "warning: logging already initialized; config {:?} ignored",
                config.file
            );
        }
    }

    log::info!(
        "Logging initialized - level: {:?}, file: {}, retention_days: {}",
        level,
        file_path,
        config.retention_days
    );

    Ok(())
}

/// 解析日志级别字符串
fn parse_log_level(level_str: &str) -> Result<LevelFilter> {
    let lower = level_str.to_lowercase();
    LOG_LEVEL_MAP.get(lower.as_str()).copied().ok_or_else(|| {
        Error::Config(crate::error::ConfigError::InvalidLogLevel {
            level: level_str.to_string(),
            valid_levels: LOG_LEVELS.iter().map(|s| (*s).to_string()).collect(),
        })
    })
}

#[cfg(test)]
#[path = "../../tests/unit/infrastructure/logging.rs"]
pub(crate) mod tests;
