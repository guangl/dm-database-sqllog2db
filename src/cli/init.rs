//! Configuration file creation and interactive questions.
use crate::config::template::DEFAULT_INPUT;
use crate::config::{CsvExporterConfig, ParquetExporterConfig, template};
use crate::error::{ConfigError, Error, FileError, Result};
use crate::infrastructure::io_diagnostic;
use log::{error, info, warn};
use std::fs;
use std::io::{BufRead, Write};
use std::path::Path;

/// 生成默认配置文件
///
/// # Errors
///
/// 目标文件已存在且未指定 `--force`、父目录创建失败或文件写入失败时返回错误。
pub fn handle_init(output_path: &str, force: bool) -> Result<()> {
    let content = template::parquet(DEFAULT_INPUT, ParquetExporterConfig::DEFAULT_FILE);
    write_config_file(Path::new(output_path), &content, force)
}

fn check_destination(path: &Path, force: bool) -> Result<bool> {
    let exists = path.exists();
    if exists && !force {
        error!("Configuration file already exists: {}", path.display());
        info!("Tip: use --force to overwrite");
        return Err(FileError::AlreadyExists {
            path: path.to_path_buf(),
        }
        .into());
    }
    Ok(exists)
}

fn write_config_file(path: &Path, content: &str, force: bool) -> Result<()> {
    let output_path = path.display();
    info!("Preparing to generate configuration file: {output_path}");
    let file_existed = check_destination(path, force)?;
    if file_existed {
        warn!("Will overwrite existing configuration file");
    }
    if let Some(parent) = path.parent().filter(|p| !p.exists()) {
        info!("Creating directory: {}", parent.display());
        fs::create_dir_all(parent).map_err(|e| {
            Error::File(FileError::CreateDirectoryFailed {
                path: parent.to_path_buf(),
                reason: io_diagnostic::describe(&e),
            })
        })?;
    }
    fs::write(path, content).map_err(|e| {
        Error::File(FileError::WriteFailed {
            path: path.to_path_buf(),
            reason: io_diagnostic::describe(&e),
        })
    })?;
    if file_existed {
        info!("Configuration file overwritten: {output_path}");
    } else {
        info!("Configuration file generated: {output_path}");
    }
    info!("Next steps:");
    info!("  1. Edit configuration file: {output_path}");
    info!("  2. Run export: sqllog2db run -c {output_path}");
    Ok(())
}

/// 交互式配置向导入口
///
/// # Errors
///
/// 目标文件已存在且未指定 `--force`、向导交互 IO 失败或配置文件写入失败时返回错误。
pub fn handle_init_interactive(output_path: &str, force: bool) -> Result<()> {
    let path = Path::new(output_path);
    // Fail before prompting and check again after the user finishes the wizard.
    check_destination(path, force)?;
    let answers = run_wizard(&mut std::io::stdin().lock(), &mut std::io::stdout().lock())?;
    write_config_file(path, &answers.render(), force)
}

#[derive(Debug, PartialEq, Eq)]
pub enum ExporterChoice {
    Parquet,
    Csv,
    DuckDb {
        file: String,
    },
    Dameng {
        host: String,
        port: u16,
        user: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct WizardAnswers {
    pub inputs: String,
    pub exporter: ExporterChoice,
    pub parquet_file: Option<String>,
    pub csv_file: Option<String>,
}

fn prompt_line(
    reader: &mut impl BufRead,
    writer: &mut impl Write,
    prompt: &str,
    default: &str,
    buf: &mut String,
) -> Result<String> {
    write!(writer, "{prompt}")?;
    writer.flush()?;
    buf.clear();
    reader.read_line(buf)?;
    Ok(if buf.trim().is_empty() {
        default.to_owned()
    } else {
        buf.trim().to_owned()
    })
}

fn ask_exporter(
    reader: &mut impl BufRead,
    writer: &mut impl Write,
    buf: &mut String,
) -> Result<ExporterChoice> {
    write!(
        writer,
        "导出格式 (parquet/csv/duckdb/dameng) [default: parquet]: "
    )?;
    writer.flush()?;
    let mut last_input = String::new();
    for _ in 0..3 {
        buf.clear();
        reader.read_line(buf)?;
        buf.trim().clone_into(&mut last_input);
        match last_input.as_str() {
            "" | "parquet" => return Ok(ExporterChoice::Parquet),
            "csv" => return Ok(ExporterChoice::Csv),
            "duckdb" => {
                let file = prompt_line(
                    reader,
                    writer,
                    "DuckDB 输出文件路径 [default: outputs/logs.duckdb]: ",
                    "outputs/logs.duckdb",
                    buf,
                )?;
                return Ok(ExporterChoice::DuckDb { file });
            }
            "dameng" => {
                let host = prompt_line(
                    reader,
                    writer,
                    "达梦主机 [default: 127.0.0.1]: ",
                    "127.0.0.1",
                    buf,
                )?;
                let raw = prompt_line(reader, writer, "端口 [default: 5236]: ", "5236", buf)?;
                let port = raw.parse::<u16>().ok().filter(|p| *p != 0).ok_or_else(|| {
                    ConfigError::InvalidValue {
                        field: "exporter.database.port".into(),
                        value: raw,
                        reason: "expected 1..65535".into(),
                    }
                })?;
                let user = prompt_line(
                    reader,
                    writer,
                    "用户名 [default: LOG_WRITER]: ",
                    "LOG_WRITER",
                    buf,
                )?;
                writeln!(writer, "运行导入前请设置环境变量 DM_PASS。")?;
                return Ok(ExporterChoice::Dameng { host, port, user });
            }
            _ => {
                write!(
                    writer,
                    "无效格式\"{last_input}\"，请输入 parquet、csv、duckdb 或 dameng: "
                )?;
                writer.flush()?;
            }
        }
    }
    Err(Error::Config(ConfigError::InvalidValue {
        field: "exporter".to_owned(),
        value: last_input,
        reason: "must be 'parquet', 'csv', 'duckdb' or 'dameng'".to_owned(),
    }))
}

/// 运行交互式向导，逐项读取用户输入并返回答案集合。
///
/// # Errors
///
/// 从 `reader` 读取或向 `writer` 写入提示失败（IO 错误）时返回错误。
pub fn run_wizard(reader: &mut impl BufRead, writer: &mut impl Write) -> Result<WizardAnswers> {
    let mut buf = String::new();
    let inputs = prompt_line(
        reader,
        writer,
        &format!("SQL log 输入目录（可以是目录、文件或 glob 模式）[default: {DEFAULT_INPUT}]: "),
        DEFAULT_INPUT,
        &mut buf,
    )?;
    let exporter = ask_exporter(reader, writer, &mut buf)?;
    let mut file = |name: &str, default: &str| {
        prompt_line(
            reader,
            writer,
            &format!("{name} 输出文件路径 [default: {default}]: "),
            default,
            &mut buf,
        )
    };
    let (parquet_file, csv_file) = match exporter {
        ExporterChoice::Parquet => (
            Some(file("Parquet", ParquetExporterConfig::DEFAULT_FILE)?),
            None,
        ),
        ExporterChoice::Csv => (None, Some(file("CSV", CsvExporterConfig::DEFAULT_FILE)?)),
        ExporterChoice::DuckDb { .. } | ExporterChoice::Dameng { .. } => (None, None),
    };
    Ok(WizardAnswers {
        inputs,
        exporter,
        parquet_file,
        csv_file,
    })
}

impl WizardAnswers {
    fn render(&self) -> String {
        match &self.exporter {
            ExporterChoice::DuckDb { file } => template::duckdb(&self.inputs, file),
            ExporterChoice::Dameng { host, port, user } => {
                template::dameng(&self.inputs, host, *port, user)
            }
            ExporterChoice::Parquet => template::parquet(
                &self.inputs,
                self.parquet_file
                    .as_deref()
                    .unwrap_or(ParquetExporterConfig::DEFAULT_FILE),
            ),
            ExporterChoice::Csv => template::csv(
                &self.inputs,
                self.csv_file
                    .as_deref()
                    .unwrap_or(CsvExporterConfig::DEFAULT_FILE),
            ),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/cli/init.rs"]
mod tests;
