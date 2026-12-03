# 快速入门

安装 `sqllog2db` 后，将下列示例中的 `./sqllogs` 换成自己的日志目录。工具会递归查找目录中的 `.log` 文件，跳过指向目录的符号链接。可以直接列出多个文件、目录和带引号的 glob，例如 `sqllog2db stats a.log b.log`。也可以重复使用 `-i`，或与直接列出的路径混用。命令行指定的输入会替换配置中的输入。[安装说明](index.md#安装并查看日志)

## 查看慢 SQL 和高频 SQL

```bash
sqllog2db stats ./sqllogs --top 10
```

统计范围为带 `[ORA]` 标签的记录。终端会分别列出执行时间最长的 SQL 和出现次数最多的 SQL 模式。省略 `--top` 时，每张表最多显示 20 条。慢 SQL 的耗时、高频 SQL 的平均和最大耗时都用毫秒显示，例如 `0.125`、`0.480` 和 `12`。

用 `-v` 查看完整的归一化 SQL，以及每条慢 SQL 的原文、来源文件和会话 ID。报告写到标准输出，扫描详情写到标准错误，可以直接保存报告。

```bash
sqllog2db stats -v ./sqllogs --top 10 > report.txt
```

如果榜单为空，终端会显示一行原因，包括是否读到了 `[ORA]` 记录、是否都在指定时段之外，以及读取或解析失败的次数（如有）。

## 找出累计执行耗时最高的 SQL

排查某个时段的数据库负载时，单次执行很快的 SQL 也值得看。例如，同一种 SQL 执行 1,000 次，每次 20 毫秒，累计耗时就有 20 秒。用 `--rank-by total-time` 可以找出这样的 SQL。

```bash
sqllog2db stats ./sqllogs --from "2026-12-01 09:00:00" --to "2026-12-01 09:59:59" --rank-by total-time --top 10
```

第一张表仍列出单次最慢的执行。第二张表只统计所选时段内 `EXECTIME` 为有效非负数、单位为毫秒（`ms`）或微秒（`us`）的 `[ORA]` 记录。耗时为零也计入执行次数。遇到耗时缺失或无效的记录时，报告会给出跳过的条数。

仅数字或字符串字面量不同的 SQL 会归为同一模式，按累计耗时（`total_ms`）降序排列。表中还列出执行次数（`count`）、平均耗时（`avg_ms`）和最大耗时（`max_ms`）。`pct_time` 表示此模式的累计耗时占时段内所有有效执行累计耗时的百分比。使用 `--top 10` 时，分母也包含十名以外的模式。同时执行的 SQL 各自累计耗时。

累计耗时在汇总后取到微秒。两个模式显示的累计耗时相同时，执行次数较多的排在前面，次数也相同时按归一化 SQL 文本升序排列。加 `-v` 可显示完整的归一化 SQL。要按执行次数排序，使用默认值 `--rank-by count`。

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
