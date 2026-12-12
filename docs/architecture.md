# 架构说明

sqllog2db 将达梦数据库 SQL 日志流式导出为 Parquet 或 CSV。代码按命令入口、运行编排、记录处理、输出后端划分；统计分析拥有独立的领域模块。

## 项目目录

```text
src/          生产代码：CLI、配置、引擎、处理管道、导出、统计
tests/        所有测试：unit/、python/ 与根目录集成测试
benches/      性能基准与历史基线
docs/         使用说明、架构、验证记录和 mdBook 站点配置
scripts/      内存检查、基准结果收集脚本
.github/      CI、发布与文档站工作流
target/       本地构建产物与文档站输出（忽略提交）
```

源码按职责分层，`src/` 根目录只保留程序入口：

```text
src/
├── application/       运行编排、预检查、扫描
│   └── engine/        单次导出的生命周期与记录处理
├── cli/               命令行入口与交互
├── config/            配置模型、模板和校验
├── domain/            领域模型与处理管道
│   └── pipeline/      过滤、参数归一化、字段投影
├── infrastructure/    输入、输出、错误和日志边界
│   ├── input/
│   │   └── adapters/  按 feature 编译的日志解析器适配器
│   └── output/        CSV、Parquet 和导出器管理
├── stats/             统计聚合与终端展示
├── lib.rs
└── main.rs
```

`tests/unit/` 按同样的 `application/`、`domain/`、`infrastructure/`、`input/`、`cli/`、`config/` 和 `stats/` 层级组织，测试路径与生产代码职责一一对应。

`domain/pipeline/output.rs` 定义导出字段、配置名和默认顺序。`infrastructure/output/fields.rs` 根据配置生成投影，提供记录字段值供后端编码。CSV 的行缓冲、引号转义和整数编码位于 `infrastructure/output/csv/row.rs`。

## 从哪里开始阅读

| 要了解的行为 | 入口 | 职责 |
| --- | --- | --- |
| 命令如何执行 | `src/main.rs` → `src/cli/mod.rs` | 启动运行时、分派命令、决定退出码 |
| 配置如何生效 | `src/cli/runtime.rs`、`src/config/` | 加载配置、应用 CLI 覆盖、校验、初始化日志 |
| 配置如何生成 | `src/cli/init.rs` | 集中完成文件写入、交互问答、TOML 渲染 |
| 一次导出如何运行 | `src/cli/export.rs`、`src/application/engine/mod.rs` | 输入解析 → 事务预扫描 → 执行 → 汇总 |
| 哪些文件会被导出 | `src/application/preflight.rs`、`src/infrastructure/input/resolver.rs`、`input/identity.rs` | 展开路径、按文件身份去重、排除诊断日志并检查写入冲突 |
| 输入如何解析 | `src/infrastructure/input/mod.rs`、`src/infrastructure/input/adapters/` | 格式识别与按 feature 编译的解析器适配 |
| 统一记录模型 | `src/domain/model.rs` | 将不同日志格式映射为处理链共用的 `LogRecord` |
| 单条记录如何处理 | `src/application/engine/record.rs` | 过滤、参数缓存维护、参数回填、导出和错误计数 |
| 参数如何替换 | `src/domain/pipeline/normalizer.rs` | PARAMS 解析、占位符替换、session/statement 关联 |
| 输出如何写入 | `src/infrastructure/output/` | 导出器选择、字段投影、后端生命周期与写入 |
| 如何统计 SQL | `src/stats/runner.rs` | 按 SQL 模式统计调用次数、P95 和累计耗时 |
| 错误如何表达 | `src/infrastructure/error.rs` | 结构化错误、严重程度、建议和有界错误统计 |

## 数据流与职责边界

```text
main → cli::run
         ├─ init     → cli/init.rs → 配置文件
         ├─ validate → config → cli/validate
         ├─ stats    → cli/stats.rs → stats/runner → scanner → 聚合结果
         └─ run      → cli/export.rs → preflight → engine::run_with_files
                         ├─ prepare     事务预扫描
                         ├─ sequential  按文件顺序驱动 RecordWriter
                         │                adapter → LogRecord → pipeline → exporter
                         ├─ progress    逐文件进度与写出速率
                         └─ report      运行汇总与错误日志
```

- `main.rs` 只调用 CLI 并应用退出码。命令分派和终端错误格式放在 `cli/`，业务模块无需依赖 CLI。
- CLI 的 `run` 将预检得到的文件列表直接交给导出引擎，因此目录或 glob 只需展开一次。库入口 `engine::run` 和 `stats` 通过 `input::configured_files` 使用相同的排序、去重和诊断日志排除规则。Unix 使用设备号和 inode，Windows 使用卷序列号和文件索引。检查结束后才初始化文件日志。
- `infrastructure/input/mod.rs` 根据首个非空白字节选择解析器。`input/adapters/` 将解析器事件转换为统一记录，`input/prefetch.rs` 管理批次队列及后台线程的退出，`input/error.rs` 提供输入诊断。
- `domain/model.rs` 定义解析器无关的 `LogRecord`。过滤、归一化和导出使用这个模型。统计扫描还从输入适配器接收可选的原始执行耗时（统一为微秒），用于单次慢 SQL 排名、P95 和累计耗时。
- 解析器通过 Cargo feature 控制：`sqllog`、`driver-jdbc`、`driver-dm-provider` 和聚合 feature `all-parsers`。新增格式时增加一个 feature、在 `infrastructure/input/adapters/` 增加适配器，并在 `infrastructure/input/mod.rs` 增加格式选择分支即可。
- `config/` 聚合配置并负责校验，过滤、归一化、字段投影与统计选项由对应功能模块定义。
- `infrastructure/error.rs` 集中定义结构化错误、严重程度和有界错误统计。

## 执行路径

CSV 和 Parquet 统一由 `application/engine/sequential.rs` 按输入顺序逐文件导出，直接写入配置的单个输出文件。普通文件可由一个解析线程预读，单个写入器按顺序消费。队列最多容纳两个批次，每批最多 512 条，记录容量累计到约 1 MiB 时也会发送。单条超长记录可以超过这一目标。小于 32 KiB 的文件跳过预读。Unix 上的 `input/stdin.rs` 通过系统管道把已缓冲的前缀和后续内容交给按路径打开文件的解析器，驱动解析器探测格式时单独读取首行副本。在使用 glibc 的 Linux 上，直接将 SQL 日志导出为 CSV 且未启用过滤或参数替换时也采用同步读取。

输入切块、输出按行拆分和 CSV 专用并发路径已移除。旧 `max_rows_per_file` 配置会报错，需删除该字段。

## 记录处理与参数替换

`Pipeline` 通过 `LogProcessor` 链执行过滤；空管道使用快速路径。`application/engine/prepare.rs` 驱动事务预扫描并响应中断。`TransactionMatches` 跨文件收集命中的 ID，结束后将保留集合或排除集合直接移交给 `TransactionSelection`。只配置排除条件时，内存占用随排除的事务数增长。

参数绑定以 session 和 statement 为键，进入下一个文件时清空。即使 PARAMS 记录被过滤，也会更新缓存，后续通过过滤的执行记录仍能回填。空绑定或损坏的绑定会清除当前语句的旧值。`normalizer/params.rs` 解析绑定值，`normalizer/placeholders.rs` 识别引号外的 `?` 和 `:N` 并写入可复用的缓冲区。`domain/pipeline/normalizer.rs` 负责按标签和缓存选择是否回填。

## 导出与内存

`ExporterConfig::active()` 统一选择活跃后端，供预检查、导出创建共用；`ExporterManager` 直接用枚举持有并调用后端；导出器通过 `initialize()`、记录写入方法和 `finalize()` 管理生命周期。后端实现位于 `infrastructure/output/parquet.rs`、`infrastructure/output/csv.rs`。

解析过程逐条读取，不整文件加载。CSV 使用单个 1 MiB 写缓冲，Parquet 直接构建 Arrow 字符串列和整数列，每批最多提交 1,024 行，写入器再按配置的行数上限和 64 MiB 字节阈值组成 row group。但事务 ID 集合、参数关联缓存和统计聚合仍随不同事务、statement 或 SQL 的数量增长，因此不能将所有配置下的总内存描述为绝对恒定。内存验证方法见 [导出内存检查](export-memory-check.md)。

## 错误与退出码

可恢复的解析错误被记录并跳过，运行继续；致命配置、I/O 或导出错误终止处理。`cli/runtime.rs` 统一输出严重程度和修复建议，`application/engine/report.rs` 输出运行统计及配置的错误日志。

| 退出码 | 含义 |
| --- | --- |
| 0 | 成功 |
| 1 | 处理完成，但有非致命错误 |
| 2 | 致命错误或校验失败 |
| 130 | 用户中断 |

## 修改与验证

新增输出后端从 `infrastructure/output/` 开始；修改执行策略从 `application/engine/sequential.rs` 开始；增加参数语法从 `domain/pipeline/normalizer/` 开始；新增日志格式从 `Cargo.toml` 的 feature 和 `infrastructure/input/adapters/` 适配器开始。新增命令应让 CLI 负责参数与展示，让对应领域模块负责处理流程。

所有测试实现统一放在根目录 `tests/`：`tests/unit/` 按 `src/` 模块层次组织 Rust 单元测试，根目录的 `.rs` 文件是 Cargo 集成测试，`tests/python/` 是检查脚本的测试。生产模块仅通过 `#[cfg(test)]` 与 `#[path]` 引用单元测试文件，保留对私有实现的测试能力。测试辅助函数也放在测试目录；性能基准仍在 `benches/`。本地检查：

```bash
cargo fmt --all -- --check
cargo test --locked
python3 -B -m unittest discover -s tests/python -p 'test_*.py' -v
cargo clippy --locked --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps
```

文档站直接通过 `docs/book.toml` 构建本目录内容：`mdbook build docs`，输出到 `target/book/`。无需单独维护站点包装目录。

CLI 使用平台默认分配器。
