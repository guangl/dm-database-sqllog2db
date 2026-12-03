# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `stats --rank-by total-time` 按 SQL 模式的累计执行耗时排名，并显示每种模式占时段内全部有效 `[ORA]` 执行耗时的百分比。
- `stats` 默认显示调用次数和 P95 执行耗时两张 SQL 模式榜。每种模式列出 `count` 和 `p95_ms`，可用 `--rank-by p95 --min-calls 20` 查看调用至少 20 次的模式中 P95 最高的 SQL。加 `-v` 可以查看单次慢 SQL 的原文、来源文件和会话 ID。

## [4.0.0] - 2026-12-02

### Added

- `run` 和 `stats` 可直接接收多个文件或目录，例如 `sqllog2db stats a.log b.log`，也可与 `-i` 混用。
- `run` 新增 `--from`、`--to`，与 `stats` 共用时间边界。按日期筛选包含整天，按秒筛选包含终点所在的整秒。[统计和导出同一时段](https://guangl.github.io/dm-database-sqllog2db/quickstart.html#统计和导出同一时段)
- `stats` 的慢 SQL 耗时、高频 SQL 的平均和最大耗时支持小数毫秒。例如 `125(us)` 显示为 `0.125`，`12(ms)` 显示为 `12`。
- 支持开启 `EXECTIME_PREC_FLAG` 后生成的微秒 SQL 日志。CSV 和 Parquet 默认按每条日志的原始单位写入 `exec_time_ms` 或 `exec_time_us`，另一列为空。`min_runtime_ms` 仍使用毫秒。

### Changed

- GitHub Release 为每个平台提供一个可执行文件，可独立运行或作为达梦 CLI 插件安装。
- Arrow 和 Parquet 依赖更新至 60.2.0。
- `sqllog2db` 通过 `--dameng-plugin-info` 提供单文件插件 `@guangl/sqllog2db` 的元数据，支持 `dm install <可执行文件>`。已移除旧插件清单、SDK 依赖和专用二进制入口。
- 在使用 glibc 的 Linux 上，直接导出 SQL 日志到 CSV 时，解析和写出在同一线程完成，减少记录跨线程传递的开销。启用过滤或 SQL 归一化时继续使用预取。

## [3.0.2] - 2026-10-03

### Changed

- **dameng-cli 0.3.0 适配**：使用 `DM_PLUGIN_HOME` 宿主环境，移除清单中的旧权限字段，更新预编译安装说明，并在 Release 中提供插件二进制及 SHA-256 校验文件。

### Added

- **dameng-cli 插件兼容**：新增 `dm-plugin.toml`、`dm-sqllog2db` 插件入口与协议测试；保留原 `sqllog2db` 独立命令，可通过 `dm sqllog2db ...` 使用相同参数、标准流和退出码。
- **插件默认配置文件**：`dm sqllog2db run|validate|stats` 默认使用 `$DM_PLUGIN_CONFIG_DIR/config.toml`，文件不存在时按默认模板自动创建、已存在则复用；`dm sqllog2db init` 同样默认写入该文件，`-c`/--config 与 `SQLLOG2DB_CONFIG` 仍然优先。独立命令保持默认读取 `./config.toml` 且不自动创建。为此 `--help` 中的 `[default: ...]` 在插件模式下显示真实路径。

### Fixed

- **配置优先级**：显式 `-c`/`--config` 或 `SQLLOG2DB_CONFIG` 即使与插件默认路径相同也不自动创建文件；`init` 的输出路径遵守 `-o`/`--output` > `SQLLOG2DB_CONFIG` > 默认路径。
- **配置创建并发安全**：首次运行使用原子 create-new 创建配置，避免覆盖其他进程已创建或编辑的文件。
- **稳定版工具链检查**：调整空值测试断言，通过当前 stable Rust 的严格 Clippy 检查。

## [3.0.1] - 2026-09-19

### Removed

- **SQLite、watch 和文件拆分（BREAKING）**：移除 SQLite 后端与依赖、watch 命令与偏移跟踪、输入切块和 CSV 按行轮转。旧 `[exporter.sqlite]`、`max_rows_per_file` 配置会报错；导出仅保留 CSV/Parquet 单文件输出。
- **jemalloc**：移除 CLI 的 jemalloc 全局分配器、分配统计回归测试及相关依赖，恢复使用平台默认分配器。

### Changed

- **统一导出流程**：CSV 和 Parquet 共用按顺序处理的单写入器、进度条和错误统计。普通文件通过最多两个批次的有界队列重叠解析与写出，stdin 保持同步读取；不再维护 CSV 专用多文件并发和临时结果合并。
- **导出性能**：Parquet 直接构建 Arrow 字符串列；CSV 热路径借用输出路径。真实 101 文件、25.32 GiB 输入复测，CSV 耗时降低约 11%，Parquet 降低约 29%，两种输出与旧版逐字节一致。Parquet 峰值 RSS 从约 564 MiB 降至 94 MiB；结果不代表所有输入的进程硬内存上限。
- **项目结构**：压平 CLI、引擎、导出器和归一化模块，合并重复转发与小模块；所有单元、集成及 Python 测试统一到 `tests/`；文档站源文件并入 `docs/`，产物放入 `target/book/`，同步 CI。
- **后端选择**：预检查和后端创建共用 Parquet 优先规则，移除重复路由判断。
- **参数回填范围**：`[replace_parameters]` 支持 `tags`，默认仅对 `SEL` 回填；可显式增加 `INS`、`UPD`、`DEL`。

## [2.0.0] - 2026-09-12

### Added

- **Parquet 导出器**：新增按 row group 流式写入的 Parquet 输出，支持 ZSTD、Snappy 和不压缩，兼容字段投影与 `normalized_sql`。

### Changed

- **配置按存在启用（BREAKING）**：replace_parameters 移除 enable，省略配置时不替换参数、不输出 normalized_sql；空配置段即启用。logging 默认输出到 stdout、不写文件，exporter 不再自动选择 Parquet，输入路径不再默认指向 sqllogs。init 仅显式开启输入和导出器，可选功能保持注释。
- **过滤配置收敛（BREAKING）**：仅接受 `[filter.include]` / `[filter.exclude]`，SQL 与指标直接写入对应组，配置即生效；删除 enable、旧事务子表、扁平字段和 statements 同义字段，旧字段及未知字段直接报错。Rust 配置结构也同步移除兼容类型。默认模板只展示常用项。
- **事务排除修正**：SQL 或指标排除命中后丢弃整笔事务，跨文件仍生效；stdin 降级时会实际逐条应用 SQL / 指标条件。
- **初始化导出格式**：`sqllog2db init` 和交互式向导显式生成 Parquet + ZSTD；`Config::default()` 不配置导出器。
- **统计结果仅终端展示**：`stats` 不再生成 Parquet/CSV 聚合文件或 SQLite 聚合表，且运行时不再要求配置导出器。

## [1.21.0] - 2026-09-11

### Added

- **CSV 自动分片**：新增 `max_rows_per_file` 配置，可按最大行数将 CSV 输出拆分为多个文件，同时支持顺序和并行导出路径。
- **stats 终端输出**：未配置 CSV 或 SQLite 输出时，`stats` 可直接在终端展示慢 SQL 与高频 SQL 结果。

### Changed

- **CLI 架构精简**：重组配置、执行引擎、监听和导出模块，缩减 CLI 层职责，保持对外行为不变。
- **依赖更新**：升级 `clap` 4.6.6、`tokio` 1.53.1、`toml` 1.1.4、`rusqlite` 0.40.2、`serde` 1.0.229、`thiserror` 2.0.19、`env_logger` 0.11.11、`indicatif` 0.18.6、`memchr` 2.8.3 和 `glob` 0.3.4。
- **Linux 运行前提**：官方预编译 Linux 二进制文件基于 Debian 10（buster）构建，需要 glibc 2.28+，不支持 musl libc。

### Fixed

- **statement 过滤语义**：`statements` 现在正确按 SQL 日志标签（如 `SEL` / `INS` / `ORA`）匹配。
- **并行 CSV 分片**：并行路径现在正确遵守 `max_rows_per_file`，并避免在数据行数恰好整除分片上限时产生空的尾文件。

### CI/CD

- **发布质量门禁**：新增覆盖率、最低 Rust 1.95、发布包、内存峰值和导出完整性检查；标签发布会对实际候选二进制文件执行内存门禁。

## [1.20.1] - 2026-06-24

### Changed

- **流式解析迁移**：全部解析调用点（parallel/sqlite_parallel/顺序处理/事务过滤预扫描/collector/stats scanner）由 `AsyncLogParser::parse()`（一次性整文件读入 `Vec<Sqllog>`）切换为 `dm-database-parser-sqllog` 的流式 `LogParserBuilder::build()?.iter()?`；实测 175MB 单文件并行解析峰值 RSS 由文件大小量级降至约 120MB，4×175MB 多文件并行峰值约 72MB（STREAM-01）
- **单文件切块并行**：新增 `chunk.rs`，未启用参数替换/事务级过滤时，将单个大文件按行边界切分为临时分片复用现有多文件 rayon 管线，获得文件内并行解析收益（CHUNK-01）
- **多文件内存预算节流**：新增 `memory_budget.rs`，按文件大小估算并动态降低并行 `jobs`，为多文件并行场景设置内存上限防御（MEM-BUDGET-01）

### Fixed

- **逐记录错误隔离**：单条记录解析失败仅跳过该记录并计入错误统计，不再导致同文件其余正常记录被整体丢弃（旧 `AsyncLogParser::parse()` 在任意一条记录失败时返回整文件 0 条记录）
- **stdin 管道编码探测崩溃**：显式向 `LogParserBuilder` 传入 `FileEncodingHint::Auto`，避免默认的 seek 探测在管道（`/dev/stdin`）上触发 `Illegal seek` 失败

## [1.20.0] - 2026-06-11

### Added

- **SQLite multi-row batch INSERT**：SQLite 导出路径缓冲 64 条记录后一次执行 `INSERT INTO t VALUES (...),(...),...`，减少逐行调用开销；`multi_row_batch_size` 可配置（[1, 64]），BENCHMARKS.md 含量化对比（SQLITE-01/02，Phase 73）
- **tokio 异步解析路径**：全解析路径迁移至 `dm-database-parser-sqllog` async API，`#[tokio::main]` + `AsyncLogParser`，`block_in_place` 包裹 rayon/BufWriter 阻塞段，3.8MB release 二进制（ASYNC-01，Phase 76）

### Changed

- **ParamBuffer 二级化**：normalizer 热路径 HashMap key 从扁平 tuple 改为二级 HashMap，DML 查询路径使用 `Borrow<str>` 零分配 `&str` 查询，消除每条记录的 `String::clone`（MEM-01，Phase 74）
- **CSV line_buf 初始容量预热**：`CsvExporter::new()` 中 `line_buf` 初始容量由 2048 调整为 4096 字节，减少处理典型 SQL 记录时的 Vec grow（MEM-02，Phase 74）
- **record_iter 共享模块**：`parallel.rs` 与 `sqlite_parallel.rs` 重复迭代循环提取为 `src/cli/run/record_iter.rs::iterate_records`（FnMut 闭包注入差异写出），净消除 ~80 行重复代码（STRUCT-04，Phase 75）

### Performance

- **hyperfine 冷启动基线**：`--version` 2.1ms、`validate` 2.2ms，较 v1.9 (~3ms) 降约 0.7ms（BENCH-01，Phase 72）
- **criterion v1.20 baseline 存档**：`benches/baselines/` 目录含 4 个 benchmark group 的 v1.20 baseline，`cargo bench -- --baseline v1.20` 可加载版本间对比（BENCH-02，Phase 72）

## [1.16.0] - 2026-06-07

### Added

- **`watch` 子命令**：`sqllog2db watch -c config.toml` 持续监听目录，新增或追加 `.log` 文件时自动触发处理；500ms 路径防抖、HumanDuration 动态状态行、Ctrl+C 最终摘要（WATCH-01/02/05/06，Phase 69）
- **watch 增量处理**：`_watch_offsets` SQLite 辅助表持久化字节偏移，`trigger_incremental` 通过 Seek 只读新增字节，跨重启恢复不丢失、不重复（WATCH-03/04，Phase 70）
- **watch CSV 增量追加**：watch 触发时自动注入 `csv.append=true`，多次触发记录累计追加，header 仅写一次（WATCH-07，Phase 1）
- **watch error log 追加写入**：`write_error_log` 在 watch 路径使用 `OpenOptions::append`，历史错误不被覆盖（WATCH-08，Phase 1）
- **`init --interactive` 对话式向导**：逐字段提示示例与默认值，Enter 直接接受默认，生成格式与非交互式 `init` 完全一致（INIT-01/02/03，Phase 68）
- **进度条升级**：`[N/M]` 文件计数器 + records/sec 吞吐量 + indicatif ETA 实时渲染，非终端自动退化（PROG-01/02，Phase 67）
- **错误诊断增强**：`ErrorKind` 分类（field_missing/parse_failed/encoding_error），error log 含行号与原文前 120 字符，摘要按类型统计并触发 hint（DIAG-01/02/03，PROG-03，Phase 67）
- **多文件 CSV 并行处理**：2 个以上文件自动激活 rayon 并行路径，temp-file 拼接，输出内容与单线程路径逐行等价（PARALLEL-01–05，Phase 64–65）
- **SQL 统计分析**：`sqllog2db stats -c config.toml [--top N]` 输出慢 SQL TOP-N（按 elapsed 降序）与高频 SQL TOP-N（标准化分组，按调用次数降序），支持 CSV/SQLite 双格式（STATS-01–05，Phase 51–52）
- **stats 时间段过滤**：`--from`/`--to` CLI 参数与 `config.toml [stats]` 节，`YYYY-MM-DD` 格式，CLI 优先级高于 config（STATS-07–11，Phase 53–54）
- **glob 多输入支持**：`inputs: Vec<String>` 替代 `path: String`，config 和 `--input` CLI flag 均支持 glob 展开（INPUT-01/02，Phase 49）

### Changed

- **mod.rs 全面拆分**：10 个 `mod.rs` 文件拆分为命名子模块（`watch/mod.rs` 998 行拆为 11 个子文件），每个 `mod.rs` 仅保留声明与 `pub use` 重导出（Phase 71）
- **collector.rs 公共模块**：提取共享文件扫描逻辑，`sqlite_parallel` 与 CSV 并行路径复用（Phase 59）
- **ExportAction 枚举**：替代 `break 'outer`，消除内联控制流，语义更清晰（Phase 59）
- **`--verbose`/`--quiet` 运行控制**：`--verbose` 逐文件输出，`--quiet` 完全抑制进度与摘要，两者互斥（LOG-01/02/03，Phase 48）
- **validate 输出优化**：有效配置静默通过，失败输出 `[FAIL] 原因\n  hint: 修复建议`（CONFIG-02，Phase 47）
- **BufReader 扩容**：单文件读取缓冲区 16KB → 4MB，减少系统调用（IO-01，Phase 65）

### Fixed

- **watch Ctrl+C 退出码**：修正为 130，与 `run` 子命令保持一致（WATCH-09，Phase 1）
- **生产代码 unwrap/expect 全部注释**：标注 `// infallible` 或改为 `?` 传播（Phase 60）
- **Cross.toml SHA256 digest 固定**：`aarch64-unknown-linux-gnu` 镜像从 `:edge` 浮动标签替换为固定 digest（CROSS-01，Phase 61）
- **release workflow 竞争修复**：独立 `create-release` job 消除 4 并行 matrix 竞争写入（CICD-02/03，Phase 55）
- **GitHub Actions 版本统一**：`@v6/@v7` 全部修正为 `@v4`（CICD-01，Phase 55）

### CI/CD

- **Cross.toml SHA256 digest 固定**：将 `aarch64-unknown-linux-gnu` 构建镜像从浮动 `:edge` 标签替换为固定 `@sha256:de04c9cd16fb41658de2eb0177481cb2fc717128b784d565bafcb000250508d7`，任意时刻执行 `cross build` 均使用相同镜像层，构建结果可复现（CROSS-01，Phase 61）

## [1.15.0] - 2026-06-02

### CI/CD

- **GitHub Actions 版本统一**：修复 `.github/workflows/` 下 `ci.yaml`、`bench.yml`、`lychee.yml`、`pages.yml` 中误升级的 `actions/checkout@v6` 与 `actions/upload-artifact@v7`，全部回退到 `@v4`（CICD-01，Phase 55）
- **aarch64-linux 跨编译镜像配置**：新建 `Cross.toml` 锁定 `ghcr.io/cross-rs/aarch64-unknown-linux-gnu` 镜像（初期使用浮动 tag，v1.16 进一步替换为 SHA256 摘要）（CICD-04，Phase 55）
- **release workflow 竞争修复**：重构 `release.yaml`，拆出独立 `create-release` job 先于 4 个 matrix build job 运行，消除并行写入 release body 的竞争条件（CICD-02 + CICD-03，Phase 55）

### Changed

- **`cli/run/mod.rs` 拆分**：`handle_run` 提取为 7 个私有辅助函数（`resolve_input_files` / `merge_trxid_prescan` / `make_progress_bar` / `run_csv_parallel` / `run_sqlite_parallel` / `run_sequential` / `print_run_summary`），所有函数体 ≤40 行（CLEAN-02，Phase 58）
- **公共扫描模块**：新建 `src/scanner.rs` 抽取共享文件扫描逻辑，`stats` 模块与 `cli/run/processor.rs` 统一调用（Phase 56）

### Added

- **run / init 子命令端到端测试**：`tests/integration.rs` 新增 4 个 e2e 测试覆盖 TEST-01 + TEST-02——run 子命令 CSV 输出（字段名 + 记录数 + 退出码 0）、run 子命令 SQLite `sqllog_records` 表行数、init 子命令成功路径、init 子命令文件已存在时退出非零（Phase 57）
- **stats 时间范围跨字段校验**：`validate_stats_time_range` 新增 from ≤ to 检查 + 4 个单元测试 + 1 个 e2e 测试（TEST-03，Phase 57）

### Fixed

- **删除 stats 模块占位符**：移除 `src/cli/stats/mod.rs` 中遗留的 "not yet active" `warn!` 占位符调用（CLEAN-01，Phase 56）
- **benchmark 文档完善**：`benches/BENCHMARKS.md` 追加 CI Artifact 使用说明章节（命名规则、下载方式、JSON 结构、手动对比方法），benchmark workflow 设置 `continue-on-error: true` 不作为 merge 门控（BENCH-01，Phase 56）

---

## [1.14.0] - 2026-06-02

### Added

- **`stats` 命令时间范围过滤**：新增 `--from` / `--to` CLI 参数与 `config.toml` `[stats]` 节 `from` / `to` 字段，支持 `YYYY-MM-DD` 与 `YYYY-MM-DD HH:MM:SS` 两种格式；CLI 参数优先级高于 config（覆盖 STATS-07/08/09/11，Phase 53）
- **`StatsAccumulator` 时间过滤接入**：在聚合阶段按 `ts` 字段跳过窗口外记录，慢 SQL 与高频 SQL 两张表共享同一过滤逻辑，无 `--from`/`--to` 时行为与未过滤完全一致（覆盖 STATS-10，Phase 54）
- **`config.toml init` 模板**：追加 `[stats]` 节注释段，列出 `from`/`to`/`top` 三字段及格式示例与说明（Phase 53）
- **测试覆盖**：`tests/integration.rs` 新增 7 个 stats e2e 测试覆盖 STATS-07–11（Phase 53）+ 2 个 --from/--to 时间过滤效果测试（Phase 54）

### Changed

- **`opts.rs` Stats 变体**：`--top` 参数改为 `Option<u32>`，配合 CLI > config 优先级合并语义（Phase 53）

---

## [1.13.0] - 2026-06-01

### Added

- **`stats` 子命令**：`sqllog2db stats -c config.toml [--top N]` 流式扫描日志文件，输出慢 SQL 报告和高频 SQL 报告。
  - CSV 模式：在 `[exporter.csv].file` 的同级目录下生成 `slow_sql.csv`（字段：`sql_text,elapsed_ms,timestamp`）和 `frequent_sql.csv`（字段：`normalized_sql,call_count,avg_elapsed_ms,max_elapsed_ms`）。
  - SQLite 模式：在配置的数据库中写入 `slow_sql` 和 `frequent_sql` 表。
  - `--top N`（默认 20，最小 1）：每张表输出 Top N 条记录。
- **SQL 标准化引擎**（`src/stats/normalize.rs`）：状态机将 SQL 中的字面量（数字、字符串、绑定变量）替换为占位符，用于高频 SQL 聚合去重。
- **统计聚合器**（`src/stats/aggregate.rs`）：`StatsAccumulator` 持有固定大小的慢 SQL 堆和高频 SQL 频率表，流式扫描全程恒定内存。

---

## [1.12.0] - 2026-05-28

### Added

- **glob 输入支持**：`[sqllog].inputs` 接受文件路径、目录路径或 glob 模式（如 `./logs/2025-*.log`），支持多条目数组。
- **`--input` CLI 标志**：`sqllog2db run -c config.toml --input ./logs/*.log` 在命令行覆盖配置文件中的输入列表；`--input -` 映射到 stdin（跳过文件发现和预扫描）。
- **`-v`/`--verbose` 标志**：在 stderr 输出每文件处理详情；默认只在完成后输出汇总行。
- **`validate` 结构化输出**：通过校验时静默退出（exit 0），失败时输出 `[FAIL] <字段>: <原因>` 并退出非零码。
- **配置模板内联注释**：`sqllog2db init` 生成的模板为 `[exporter.csv]` 和 `[exporter.sqlite]` 所有字段添加了说明注释。

### Changed

- **`[sqllog].path` 已弃用**：改为 `inputs = ["sqllogs"]`（数组格式）。旧的 `path` 字段保留兼容性检测，使用时报错提示迁移。
- **错误信息**：所有错误提示统一加 `hint:` 前缀，可读性更好；`Config::from_file` 区分文件未找到与 IO 错误。

### Fixed

- **None 命令分支**：不带子命令直接运行 `sqllog2db` 现在打印帮助并以 exit 0 退出（之前报错）。

---

## [1.11.0] - 2026-05-25

### Added

- **Criterion benchmark suite** (`benches/bench_common.rs`): 共享 `synthetic_log` 辅助函数和 `bench_target_dir`，覆盖 CSV 导出、SQLite 导出、filter 启用/禁用、parser 原始吞吐四大场景。热循环用 `std::hint::black_box` 包装防止死代码消除。
- **GitHub Actions 基准 CI** (`.github/workflows/bench.yml`): PR 和 push to main 时运行 `cargo bench`，上传含时间戳、commit SHA、各组 mean/stddev 的 HTML/JSON artifact 供历史趋势对比。
- **SQLite 多文件并行解析路径** (`src/cli/run/sqlite_parallel.rs`): 基于 rayon 的并行记录收集，解析错误通过 `log::warn!` 上报，与顺序路径行为对齐。

### Changed

- **Parser API 适配**: `IndicatorFilters::matches` 签名更新为 `u32`，移除 `i64::from(rowcount)` 类型转换，清理过时的 v1.1.0 注释。
- **Filter 模块职责边界**: `compiled.rs` 和 `prescan.rs` 添加显式 Pre-scan / Main-pass 节注释，逻辑归属更清晰。

### Fixed

- **CSV 数据丢失** (`exporter/csv/writer.rs`): `has_metrics` 判断缺少 `|| sqllog.rowcount != 0`——`rowcount > 0` 但 `exec_id == 0` 且 `exectime == 0.0` 的记录在 CSV 中静默丢失，SQLite 导出器不受影响。
- **致命导出错误不中止循环**: 发生 `DatabaseFailed` 等致命错误后现在立即 `break`，不再继续向损坏连接发起导出。
- **记录计数器错误计数**: `records_in_file` 仅在导出成功时才递增，错误分支不再计数。
- **CSV 追加模式 TOCTOU 竞态** (`exporter/csv/mod.rs`): header 写入判断改为 open 文件后通过 `file.metadata().len() == 0` 确定，消除 `exists()` 预检查的竞态窗口。
- **不稳定的 jemalloc 测试** (`tests/jemalloc_peak.rs`): 移除暖运行时随机失败的 `heap_pressure > 0` 断言，测试改为纯基线测量。
- **死代码 GB18030 回退** (`pipeline/normalizer.rs`): 移除永远不可达的 GB18030 fallback 分支，同时从 `Cargo.toml` 删除 `encoding_rs` 依赖。
- **预扫描静默失败** (`cli/run/prescan.rs`): 文件打开错误和非 UTF-8 路径现在通过 `log::warn!` 记录，不再静默跳过。
- **预扫描进度日志**: `eprintln!` 替换为 `log::info!`，输出遵从 `RUST_LOG` 和 `--quiet` 设置。
- **基准死代码消除** (`benches/bench_parser.rs`): 热循环用 `std::hint::black_box` 包装，防止 LLVM 将整个循环判定为死代码。
- **基准 SQL 格式不一致**: 从合成日志模板移除多余的 `AND status='active'`，各基准间 records/sec 数字现在可直接比较。
- **SQLite 并行路径解析错误** (`cli/run/sqlite_parallel.rs`): 解析失败的行现在通过 `log::warn!` 上报，不再静默丢弃。
- **并行路径测试覆盖** (`cli/run/tests.rs`): `test_parallel_merge_consistent` 现在使用单文件目录正确触发顺序路径，不再仅测试两次并行运行。

---

## [1.10.0] - 2026-05-21

### Added

- **CLI `--help` 示例**: 所有三个子命令（`init`、`validate`、`run`）通过 `after_help` 添加达梦场景实用示例。
- **stdin 管道输入**: `--input -` 映射到 `/dev/stdin`，跳过文件发现和预扫描；事务级过滤降级时输出 stderr 警告。
- **进度显示**: 每 1024 条记录更新一次进度，非 TTY 模式降级为静态文本，不输出 ANSI 控制码。
- **运行摘要**: 完成后输出总记录数、成功导出数、错误数、处理速率（条/秒）和总耗时。

### Changed

- **错误体系重构**: `Error` 枚举拆分为 IO / 格式 / 配置 / 导出四类，每条错误包含文件路径和行号上下文。非致命错误继续处理，致命错误干净退出不 panic。
- **非致命错误实时输出**: 错误不再缓冲到运行结束，发生时立即写入 stderr。

---

## [1.7.0] - 2026-05-19

### Removed

- **Dead code elimination**: removed `show_config`, `stats`, `digest`, `update` CLI commands. Only `init`, `validate`, `run` remain.
- **Removed modules**: `color.rs`, `lang.rs`, `apply_one.rs`, `resume.rs`, `template_reporter.rs`, `fingerprint.rs`, `aggregator.rs`, `companion.rs`.
- **Removed test files**: `exporter/csv/tests.rs`, `exporter/sqlite/tests.rs`, `exporter/tests.rs` (consolidated into in-module tests).

### Changed

- **CLI slimmed**: command surface reduced to 3 subcommands (`init`, `validate`, `run`).
- **Config simplified**: removed legacy `apply_one` normalization, deprecated config fields.
- **Error module trimmed**: removed unused error variants.
- **Test consolidation**: tests migrated from standalone test modules into parent modules with `#[cfg(test)]`.
- **Dependency hygiene**: removed unused `proptest` dev-dependency.

---

## [1.6.0] - 2026-05-19

### Added

- **Template reporter** (`template_reporter.rs`): structured SQL template analysis with output aggregation.
- **Configuration enhancements**: extended validation and template-related config fields.

### Changed

- Updated `cli/init.rs` template generation.
- Improved `pipeline/mod.rs` with template reporter integration.
- Documentation site refinements (mdBook structure, architecture page).

---

## [1.5.0] - 2026-05-18

### Added

- **Documentation site**: mdBook-based site with architecture docs, config reference, quickstart guide, and security policy.
- **Chart gallery**: SVG chart examples for template frequency, latency histograms, and user distribution.
- **Quickstart guide** (`docs/quickstart.md`): step-by-step getting started with examples.
- **Config reference** (`docs/config-reference.md`): full configuration field documentation.

---

## [1.4.0] - 2026-05-18

### Changed

- **Nested sub-table config model**: `[filter.include]`, `[filter.exclude]`, `[template]`, `[charts]` moved to top-level TOML sections (v1.4 format). Old flat format supported through `RawFiltersFeature` intermediate struct and serde alias for backward compatibility.
- **Config validation**: `validate_and_compile()` validates the final form and rejects legacy layouts.
- **Module restructuring**: 5 large files split into focused modules for better maintainability.
- **ExporterManager tightened**: visibility reduced to `pub(crate)`.

### Added

- **Property-based testing**: `proptest` integration for filter pipeline and config validation.
- **Test coverage**: 933 tests, ~74% line coverage.

---

## [1.3.0] - 2026-05-17

### Added

- **SQL template normalization engine** (`normalize_template`): strips comments, folds IN-list values, uppercases keywords, collapses whitespace. Produces stable template keys from structurally identical queries with different parameter values.
- **TemplateAggregator**: streaming statistics engine that counts occurrences per template, accumulates execution time distribution via `hdrhistogram` (compact ~24 KB per template), and records first/last timestamps alongside a representative example SQL.
- **Dual-stat output**: aggregated template data written to both a CSV summary file and a dedicated SQLite table (`sql_templates`) in a single run.
- **Four SVG chart types**: frequency bar (top-N templates by occurrence), latency histogram (execution time distribution per template), trend line (normalized template frequency over time), and user pie (proportional share of queries by user). Rendered via plotters with SVG-only backend -- no system fonts or image libraries required.
- **8 new config fields**: `[template]` and `[charts]` TOML sections with per-chart type toggles and output directory.

### Performance

- **Parallel CSV map-reduce merge**: `merge()` function eliminates lock contention by merging per-thread CSVs in a single pass.
- Benchmark: ~5.2M records/sec CSV (synthetic), ~1.55M records/sec on a real 1.1 GB file.

---

## [1.2.1] - 2026-05-15

### Fixed

- Minor bug fixes and improvements discovered during v1.2 deployment.

---

## [1.2.0] - 2026-05-15

### Added

- **Exclude filters** (FILTER-03): record-level exclude filters with OR-veto semantics integrated into `CompiledMetaFilters`.
- **Unified filter interface**: `validate_and_compile()` eliminates double `Regex::new()` calls.

### Changed

- **Cargo features removed**: `csv`, `jsonl`, `sqlite`, `filters`, `replace_parameters`, `full` features removed. All functionality always compiled into the binary.
- **CLI startup optimization**: parallel feature compilation via `rayon` removed from prescan; `binrw` dependency removed.

### Performance

- Hot-path optimization based on PERF-10 gate analysis. No blind optimization -- every change verified by criterion benchmarks.
- CSV: ~2.13M records/sec, SQLite: ~1.11M records/sec.

### Fixed

- **SQLite technical debt** (DBUS-01/02/03): prepared statement caching, transaction handling, and PRAGMA tuning.
- **Nyquist audit remediation**: improved test coverage and validation gaps.

> **Note:** v1.1 profiling and benchmarking work laid the foundation for v1.2 performance improvements. v1.1 functionality is fully merged into v1.2.

---

## [1.0.0] - 2026-04-18

### Migration Note

This is the first stable release. Upgrading from 0.x:

- Configuration format changed from array `[[exporter.*]]` to single `[exporter.*]` sections.
- JSONL exporter removed; migrate to CSV or SQLite.
- Error logging changed from separate error log file to `log::trace!()` in application log.
- `--set` flag replaces direct config file edits for one-off overrides.

### Added

- **Regular expression multi-field filtering**: AND semantics for include + OR-veto for exclude.
- **Field projection via `ordered_indices`**: exact column order and subset selection.
- **FieldMask-based output field control**.
- **Initial CLI**: `init`, `validate`, `run`, `stats`, `digest`, `show-config`, `man`, `completions`.
- **690+ tests** with comprehensive coverage.

---

## [0.x] - 2025-11 to 2026-04

The 0.x series (0.1.0 through 0.10.7) covered the initial development of sqllog2db:

- Streaming SQL log parsing with multi-file, directory, and glob input modes
- Multi-exporter architecture (CSV, JSONL, SQLite, DuckDB, PostgreSQL, Oracle, DM) -- later simplified to CSV + SQLite
- Feature flags for conditional compilation (`[csv]`, `[jsonl]`, `[sqlite]`, `[filters]`, `replace_parameters`, `full`) -- later removed for unified binary
- CLI commands: `init`, `validate`, `run`, `stats`, `digest`, `show-config`, `completions`, `man`
- GB18030 encoding support, `replace_parameters` SQL normalization
- Error logging, progress bar, exit codes, graceful shutdown (SIGINT)
- Performance optimization: mmap + SIMD parser, `itoa` zero-alloc CSV formatting, batch writer, pipeline fast path, SQLite prepared statement caching
- Architecture simplification: single-exporter mode, JSONL removal, Cargo features removal, module restructuring
- Peak memory reduced from 2.42GB to ~179MB (-92.6%) through streaming and zero-copy design
- Extensive test coverage, CI with clippy, coverage gates, and performance benchmarks

See git history for full details.

[Unreleased]: https://github.com/guangl/dm-database-sqllog2db/compare/v4.0.0...HEAD
[4.0.0]: https://github.com/guangl/dm-database-sqllog2db/compare/v3.0.2...v4.0.0
[3.0.2]: https://github.com/guangl/dm-database-sqllog2db/compare/v3.0.1...8a44d51bedf793a097354282fb98280d12e751ec
[3.0.1]: https://github.com/guangl/dm-database-sqllog2db/compare/v3.0.0...v3.0.1
[3.0.0]: https://github.com/guangl/dm-database-sqllog2db/compare/v2.0.0...6c6d890667b0e6e2e36b9b5cfb58d561f4f94b57
[1.15.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.15.0
[1.14.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.14.0
[1.13.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.13.0
[1.12.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.12.0
[1.11.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.11.0
[1.10.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.10.0
[1.7.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.7.0
[1.6.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.6.0
[1.5.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.5.0
[1.4.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.4.0
[1.3.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.3.0
[1.2.1]: https://github.com/guangl/sqllog2db/releases/tag/v1.2.1
[1.2.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.2.0
[1.0.0]: https://github.com/guangl/sqllog2db/releases/tag/v1.0.0
[0.x]: https://github.com/guangl/sqllog2db/releases/tag/v0.10.7
