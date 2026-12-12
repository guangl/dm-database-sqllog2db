# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

```bash
# Build
cargo build --release

# Test
cargo test
python3 -B -m unittest discover -s tests/python -p 'test_*.py' -v

# Lint (must pass with no warnings)
cargo clippy --all-targets -- -D warnings

# Format
cargo fmt

# CLI usage
cargo run -- init -o config.toml --force
cargo run -- validate -c config.toml
cargo run -- run -c config.toml
```

## Architecture

**sqllog2db** parses DaMeng (达梦) database SQL log files and exports them to Parquet or CSV. It streams log records through an optional processing pipeline and writes to a single configured exporter.

### Data Flow

```
Input paths → resolver → parser adapter → LogRecord
    → RecordWriter (filters and parameter binding) → CSV / Parquet
```

### Key Modules

**Layering:** `cli/` is the thin command layer (arg parsing in `opts.rs`, per-command handlers). `cli/mod.rs` dispatches commands. `cli/export.rs` owns run preflight and signal handling. `cli/runtime.rs` applies config overrides, initializes logging and formats errors. Both standalone and hosted invocations use the same binary and default to `./config.toml`. Command-level orchestration lives in top-level domain modules — mirror this split when adding a command (see `stats/` + `cli/stats.rs`).

- `infrastructure/input/resolver.rs` expands, sorts and deduplicates paths. The CLI passes its preflight file list to the export engine.
- `application/engine/prepare.rs` checks the destination and builds the export plan. `domain/pipeline/filters/transaction.rs` resolves transaction IDs and vetoes across files without rewriting the configuration. `sequential.rs` manages the writer lifecycle and file order, `record.rs` handles filtering, parameter binding and export, `progress.rs` tracks file progress, and `report.rs` presents the summary and error details.
- `domain/pipeline/normalizer.rs` correlates bindings by session and statement. Its private modules parse bound values and substitute placeholders.
- `domain/pipeline/output.rs` defines the available fields. `infrastructure/output/fields.rs` supplies projection order and record values to the CSV and Parquet encoders.
- `config/mod.rs` defines the root configuration. Both `init` modes render TOML through `config/template.rs`.
- `stats/runner.rs` scans inputs, `stats/aggregate.rs` ranks patterns, and `stats/report.rs` formats the completed report.
- `infrastructure/output/parquet/batch.rs` constructs Arrow arrays while `parquet.rs` owns the writer. The engine consults the resolved projection before creating a parameter cache.

### Performance Design

- One ordered writer per export. Read-ahead for regular files uses a bounded batch queue in `infrastructure/input/prefetch.rs`.
- CSV uses a 1 MiB write buffer and reusable row storage. Parquet buffers Arrow columns within row-group limits.
- Parameter bindings, transaction filters and SQL statistics can grow with the number of distinct entries.

### Error Handling

Parse errors are not fatal — they are written to the configured error log file (`[error] file`) and processing continues. Structured errors use `thiserror`; all variants include path/reason context.

### Test organization

All test implementations and test-only helpers live under root `tests/`: Rust unit tests in `tests/unit/` mirror source modules, `tests/integration.rs` loads one Cargo target from behavior-specific modules under `tests/integration/`, and Python tests live in `tests/python/`. Production modules reference unit tests with `#[cfg(test)]` plus `#[path]`; keep private APIs private.
