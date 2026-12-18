//! TOML templates shared by interactive and non-interactive initialization.

pub(crate) const DEFAULT_INPUT: &str = "sqllogs";

fn escape_path(path: &str) -> String {
    path.replace('\\', "/").replace('"', "\\\"")
}

fn render(input: &str, exporter: &str) -> String {
    let input = escape_path(input);
    format!(
        r#"# sqllog2db 默认配置文件（请按需修改）

[sqllog]
# SQL 日志路径列表：可为目录、单个文件或 glob 模式（例如 "./logs/2025-*.log"）
# 支持配置多个条目。
inputs = ["{input}"]

# [logging]
# 应用日志文件路径
# file = "logs/sqllog2db.log"
# 日志级别：trace | debug | info | warn | error
# level = "info"
# 日志保留天数（1-365）
# retention_days = 7

# 参数替换：取消下一行注释即启用；不配置时不生成 normalized_sql。
# [replace_parameters]
# tags = ["SEL"]  # 默认仅回填 SEL；可增加 "INS"、"UPD"、"DEL" 等标签
# placeholders = []  # 自动检测，也可指定 ["?"] 或 [":1"]

# 过滤条件按需填写；无条件时不过滤，不需要 enable 开关。
# 元数据逐条匹配；SQL / 指标命中整笔事务。完整字段见 docs/config-reference.md。
# [filter.include]
# users = ["SYSDBA"]
# tags = ["INS", "UPD", "DEL"]
# min_runtime_ms = 1000       # 保留含慢 SQL 的事务
# sql = ["FROM USER_TABLES"] # 保留包含指定 SQL 的事务

# [filter.exclude]
# users = ["guest"]
# sql = ["SELECT 1"]         # 排除包含指定 SQL 的整笔事务

# --- stats 子命令的时间范围过滤（可选） ---
# [stats]
# from = "2024-01-01"   # 时间范围起点。格式："YYYY-MM-DD" 或 "YYYY-MM-DD HH:MM:SS"
# to   = "2024-01-31"   # 时间范围终点。格式同 from。
# top  = 20             # 默认 top-N 数量。命令行 --top 会覆盖此值。
# 命令行参数 --from / --to / --top 会覆盖以上配置。命令行与配置均未提供时，stats 不做时间过滤（top 默认为 20）。

# ===================== 导出器配置 =====================
# 数据库导入时请注释文件导出器，以下两种配置任选一种。
# [exporter.database]
# driver = "duckdb"
# file = "outputs/logs.duckdb"
# table = "sqllog"
# batch_size = 500

# [exporter.database]
# driver = "dameng"
# host = "127.0.0.1"
# port = 5236
# user = "LOG_WRITER"
# password_env = "DM_PASS"
# table = "sqllog"

# 同时配置文件导出器时优先选择 Parquet

{exporter}"#
    )
}

pub(crate) fn csv(input: &str, file: &str) -> String {
    let file = escape_path(file);
    let exporter = format!(
        r#"# 方案 1：CSV 导出（默认）
[exporter.csv]
# CSV 输出文件路径
file = "{file}"
# 写入前删除并重建文件（true/false）
overwrite = true
# 追加到已有 CSV 文件而非覆盖（true/false）
append = false

"#
    );
    render(input, &exporter)
}

pub(crate) fn parquet(input: &str, file: &str) -> String {
    let csv_file = super::CsvExporterConfig::DEFAULT_FILE;
    let file = escape_path(file);
    let exporter = format!(
        r#"# 方案 1：Parquet 导出（默认）
[exporter.parquet]
file = "{file}"
overwrite = true
# zstd | snappy | uncompressed
compression = "zstd"
# 每个 row group 的最大记录数
row_group_rows = 65536

# 方案 2：CSV 导出
# [exporter.csv]
# CSV 输出文件路径
# file = "{csv_file}"
# 写入前删除并重建文件（true/false）
# overwrite = true
# 追加到已有 CSV 文件而非覆盖（true/false）
# append = false

"#
    );
    render(input, &exporter)
}

pub(crate) fn duckdb(input: &str, file: &str) -> String {
    let file = escape_path(file);
    render(
        input,
        &format!(
            r#"[exporter.database]
driver = "duckdb"
file = "{file}"
table = "sqllog"
batch_size = 500
"#
        ),
    )
}

pub(crate) fn dameng(input: &str, host: &str, port: u16, user: &str) -> String {
    let host = toml::Value::String(host.into());
    let user = toml::Value::String(user.into());
    render(
        input,
        &format!(
            r#"[exporter.database]
driver = "dameng"
host = {host}
port = {port}
user = {user}
password_env = "DM_PASS"
table = "sqllog"
batch_size = 500
"#
        ),
    )
}
