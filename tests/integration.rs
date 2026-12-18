//! CLI and export integration tests, compiled as one Cargo test target.

mod integration {
    mod commands;
    mod database;
    mod diagnostics;
    mod export;
    mod export_regressions;
    mod init;
    mod multi_file;
    mod pipeline;
    mod stats_options;
    mod stats_output;
    mod stats_ranking;
    mod support;
    mod validate;
}
