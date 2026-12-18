//! Shared CLI, log and CSV fixtures.
use dm_database_sqllog2db::config::{Config, CsvExporterConfig, ExporterConfig, SqllogConfig};
use dm_database_sqllog2db::error::ErrorStats;
use dm_database_sqllog2db::pipeline::FiltersFeature;
use dm_database_sqllog2db::pipeline::filters::types::IncludeFilters;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Keep local configuration overrides out of subprocesses.
pub(super) fn cli() -> assert_cmd::Command {
    let mut cmd = assert_cmd::Command::new(env!("CARGO_BIN_EXE_sqllog2db"));
    cmd.env_remove("SQLLOG2DB_CONFIG");
    cmd
}

#[track_caller]
pub(super) fn run_export(cfg: &Config) -> ErrorStats {
    dm_database_sqllog2db::engine::run(cfg, true, false, &Arc::default()).unwrap()
}

pub(super) fn include_user(username: &str) -> FiltersFeature {
    FiltersFeature {
        include: IncludeFilters {
            users: Some(vec![username.to_owned()]),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(super) fn write_test_log(path: &Path, count: usize) {
    write_user_log(path, count, 0, "TESTUSER");
}

/// Vary transaction IDs across files to detect dropped or duplicated records.
pub(super) fn write_user_log(path: &Path, count: usize, trxid_offset: usize, username: &str) {
    use std::fmt::Write as _;
    let mut buf = String::with_capacity(count * 200);
    for i in 0..count {
        let trxid = trxid_offset + i;
        writeln!(
            buf,
            "2025-01-15 10:30:28.001 (EP[0] sess:0x{trxid:04x} user:{username} trxid:{trxid} \
             stmt:0x1 appname:App ip:10.0.0.1) [SEL] SELECT * FROM t WHERE id={trxid}. \
             EXECTIME: {}(ms) ROWCOUNT: {}(rows) EXEC_ID: {trxid}.",
            (trxid * 13) % 1000,
            trxid % 100,
        )
        .unwrap();
    }
    std::fs::write(path, buf).unwrap();
}

pub(super) fn make_run_config(inputs: &[&Path], csv_file: &Path) -> Config {
    Config {
        sqllog: SqllogConfig {
            inputs: inputs
                .iter()
                .map(|input| input.to_str().unwrap().to_owned())
                .collect(),
            path_deprecated: None,
        },
        exporter: ExporterConfig {
            database: None,
            parquet: None,
            csv: Some(CsvExporterConfig {
                file: csv_file.to_str().unwrap().to_string(),
                overwrite: true,
                append: false,
                ..CsvExporterConfig::default()
            }),
        },
        ..Default::default()
    }
}

/// 写入 N 条 DML 记录到测试日志文件的辅助函数（含不同 SQL 模板）。
pub(super) fn write_stats_test_log(path: &Path, count: usize) {
    use std::fmt::Write as _;
    let mut buf = String::with_capacity(count * 200);
    for idx in 0..count {
        writeln!(
            buf,
            "2025-01-15 10:30:{:02}.001 (EP[0] sess:0x{idx:04x} user:U trxid:{idx} stmt:0x1 appname:A ip:10.0.0.1) [ORA] : SELECT * FROM table_{idx} WHERE id={idx}. EXECTIME: {exec}(ms) ROWCOUNT: 1(rows) EXEC_ID: {idx}.",
            idx % 60,
            exec = (idx * 11) % 500 + 1,
        ).unwrap();
    }
    std::fs::write(path, buf).unwrap();
}

pub(super) fn write_csv_config(cfg_path: PathBuf, input: &Path, output: &Path) -> PathBuf {
    let content = format!(
        "[sqllog]\ninputs = [\"{}\"]\n[exporter.csv]\nfile = \"{}\"\noverwrite = true\n",
        input.to_string_lossy().replace('\\', "/"),
        output.to_string_lossy().replace('\\', "/"),
    );
    std::fs::write(&cfg_path, content).unwrap();
    cfg_path
}
