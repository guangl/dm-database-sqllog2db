# sqllog2db

[![Crates.io](https://img.shields.io/crates/v/dm-database-sqllog2db?style=flat-square&logo=rust&logoColor=white&label=crates.io&color=d96109)](https://crates.io/crates/dm-database-sqllog2db)
[![CI](https://img.shields.io/github/actions/workflow/status/guangl/dm-database-sqllog2db/ci.yaml?style=flat-square&logo=github-actions&logoColor=white&label=ci)](https://github.com/guangl/dm-database-sqllog2db/actions/workflows/ci.yaml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue?style=flat-square)](https://opensource.org/licenses/Apache-2.0)
[![Release](https://img.shields.io/github/v/release/guangl/dm-database-sqllog2db?style=flat-square&logo=github&logoColor=white&label=release)](https://github.com/guangl/dm-database-sqllog2db/releases)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)

**达梦数据库 SQL 日志高性能解析工具** — 流式处理百万级记录，常量内存占用，支持 Parquet/CSV 导出。

---

## 安装并查看日志

本页对应 `main` 分支。使用 Rust 1.95 或更高版本安装包含以下命令的开发版：

```bash
cargo install --locked --git https://github.com/guangl/dm-database-sqllog2db --branch main dm-database-sqllog2db
```

将 `./sqllogs` 换成日志目录，或直接列出多个文件。以下命令查看指定日期调用次数最多和 P95 执行耗时最高的 SQL 模式，再把同一天的日志导出为 CSV。

```bash
sqllog2db stats ./sqllogs --from 2026-12-01 --to 2026-12-01 --top 10
sqllog2db run ./sqllogs --from 2026-12-01 --to 2026-12-01 -o dec01.csv
```

日期包含整天。输出文件名换成 `dec01.parquet` 即可导出 Parquet。[多个输入、时间边界与榜单示例](quickstart.md)

## 文档

- [快速入门](quickstart.md) — 从安装到导出，逐步引导完成常见使用场景
- [配置参考](config-reference.md) — 所有配置项的完整说明
- [架构说明](architecture.md) — 数据流、模块划分和关键设计
- [贡献指南](contributing.md) — 环境搭建、编码规约和 PR 提交流程

---

## 链接

- [GitHub 仓库](https://github.com/guangl/dm-database-sqllog2db)
- [crates.io](https://crates.io/crates/dm-database-sqllog2db)
- [变更日志](https://github.com/guangl/dm-database-sqllog2db/blob/main/CHANGELOG.md)
- [许可证](https://github.com/guangl/dm-database-sqllog2db/blob/main/LICENSE) — Apache-2.0

---

*Built with [mdBook](https://rust-lang.github.io/mdBook/). Deployed via GitHub Actions.*
