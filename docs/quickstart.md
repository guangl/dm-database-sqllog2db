# 快速入门

安装 `sqllog2db` 后，将下列示例中的 `./sqllogs` 换成自己的日志目录。工具会递归查找目录中的 `.log` 文件，跳过指向目录的符号链接。可以直接列出多个文件、目录和带引号的 glob，例如 `sqllog2db stats a.log b.log`。也可以重复使用 `-i`，或与直接列出的路径混用。命令行指定的输入会替换配置中的输入。[安装说明](index.md#安装并查看日志)

## 查看慢 SQL 和高频 SQL

```bash
sqllog2db stats ./sqllogs --top 10
```

统计范围为带 `[ORA]` 标签的记录。终端会分别列出执行时间最长的 SQL 和出现次数最多的 SQL 模式。省略 `--top` 时，每张表最多显示 20 条。慢 SQL 的耗时、高频 SQL 的平均和最大耗时都用毫秒显示，例如 `0.125`、`0.480` 和 `12`。

用 `-v` 查看慢 SQL 的完整文本、来源文件和会话 ID。报告写到标准输出，扫描详情写到标准错误，可以直接保存报告。

```bash
sqllog2db stats -v ./sqllogs --top 10 > report.txt
```

如果榜单为空，终端会显示一行原因，包括是否读到了 `[ORA]` 记录、是否都在指定时段之外，以及读取或解析失败的次数（如有）。

## 导出 CSV 或 Parquet

```bash
sqllog2db run ./sqllogs -o result.csv
```

将输出名改为 `result.parquet` 即可切换格式。完成摘要会显示导出条数、输出路径和耗时。默认覆盖同名文件。如果配置了相同格式的导出器，沿用它的写入选项，例如 CSV 的追加模式。

## 统计和导出同一时段

```bash
sqllog2db stats ./sqllogs --from 2026-12-01 --to 2026-12-01
sqllog2db run ./sqllogs --from 2026-12-01 --to 2026-12-01 -o dec01.csv
```

可以只给起点或终点。日期包含整天，精确到秒的终点包含该秒内的全部记录，例如 `--to "2026-12-01 23:59:59"` 包含 `23:59:59.999`。`stats` 的参数覆盖配置中对应的 `[stats]` 边界。`run` 会在已有导出过滤条件上进一步限定时段。

## 复用过滤条件

经常使用同一组过滤条件时，可以保存一份配置。例如，将以下内容保存为 `writes.toml`，只导出写操作。

```toml
[sqllog]
inputs = ["./sqllogs"]

[filter.include]
tags = ["INS", "UPD", "DEL"]

[exporter.csv]
file = "writes.csv"
```

```bash
sqllog2db run -c writes.toml
```

临时更换输入或输出时，可在同一命令中加上 `-i` 或 `-o`。需要配置模板时运行 `sqllog2db init`。导出时会自动校验配置，也可以用 `sqllog2db validate -c writes.toml` 提前检查。

## 配置文件与插件

`run` 和 `stats` 依次使用 `-c`、`SQLLOG2DB_CONFIG` 或当前目录的 `config.toml`。如果当前目录没有默认文件，可以直接使用前面的命令。通过参数或环境变量指定的文件必须存在。

作为 dameng-cli 插件使用时，将示例中的 `sqllog2db` 换成 `dm @guangl/sqllog2db`，其余参数相同。[完整配置参考](config-reference.md)
