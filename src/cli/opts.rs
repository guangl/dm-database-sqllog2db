use crate::stats::config::RankBy;
use clap::{Parser, Subcommand};

/// SQL log exporter tool for DM database
#[derive(Debug, Parser)]
#[command(
    name = "sqllog2db",
    bin_name = "sqllog2db",
    version,
    about = "Parse DM database SQL logs and export to Parquet/CSV, DuckDB or Dameng",
    long_about = "A lightweight and efficient CLI tool for parsing DM database SQL logs (streaming) and exporting to Parquet, CSV, DuckDB or Dameng.",
    after_help = "\
EXAMPLES:
    Export logs directly to CSV:
        sqllog2db run ./sqllogs -o result.csv

    Show frequent SQL patterns and those with high P95 latency:
        sqllog2db stats ./sqllogs --top 10

    Generate a default configuration file:
        sqllog2db init -o config.toml

    Validate a configuration file:
        sqllog2db validate -c config.toml"
)]
pub struct Cli {
    /// Show per-file processing details
    #[arg(
        short = 'v',
        long = "verbose",
        global = true,
        conflicts_with = "quiet",
        help = "Show scan details on stderr. Stats prints full SQL patterns, plus the full SQL, source file and session ID for slow executions."
    )]
    pub verbose: bool,

    /// Suppress non-error output
    #[arg(short = 'q', long = "quiet", global = true, conflicts_with = "verbose")]
    pub quiet: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Run the log export task
    #[command(
        long_about = "Run the log export task. Parses DM database SQL log files and exports them to Parquet, CSV, DuckDB or Dameng based on the configuration file.",
        after_help = "\
EXAMPLES:
    Export directly to CSV or Parquet:
        sqllog2db run ./sqllogs -o result.csv

    Append logs to a DuckDB table:
        sqllog2db run ./sqllogs -o logs.duckdb

    Export one full day:
        sqllog2db run ./sqllogs --from 2026-12-01 --to 2026-12-01 -o dec01.csv

    Pipe log data via stdin:
        cat sqllogs/2025-01-15.log | sqllog2db run -c config.toml

    Override input paths from CLI:
        sqllog2db run -c config.toml --input 'sqllogs/*.log' --input archive.log

Configuration file sections: [exporter.parquet] / [exporter.csv] / [exporter.database] for output, [filter] for filters (include and exclude; SQL and metrics inside each group)."
    )]
    Run {
        #[command(flatten)]
        source: SourceArgs,
        /// Output file (.csv, .parquet or .duckdb). Overrides the configured exporter.
        #[arg(short, long)]
        output: Option<String>,
    },
    /// Generate a default configuration file
    #[command(
        long_about = "Generate a default TOML configuration file with all available options and their default values.",
        after_help = "\
EXAMPLES:
    Generate a config file, overwriting if it already exists:
        sqllog2db init -o myconfig.toml --force"
    )]
    Init {
        /// Path for the generated default configuration file
        #[arg(
            short = 'o',
            long = "output",
            env = "SQLLOG2DB_CONFIG",
            default_value = "config.toml",
            help = "Path for the generated default configuration file."
        )]
        output: String,
        /// Force overwrite if file exists
        #[arg(short = 'f', long = "force")]
        force: bool,
        /// Start interactive configuration wizard
        #[arg(short = 'i', long = "interactive")]
        interactive: bool,
    },
    /// Validate a configuration file
    #[command(
        long_about = "Validate a TOML configuration file for correctness. Checks that all required sections and fields are present and valid.",
        after_help = "\
EXAMPLES:
    Validate a configuration file:
        sqllog2db validate -c config.toml

    Validate in quiet mode (suppress non-error output):
        sqllog2db validate -c config.toml --quiet"
    )]
    Validate {
        /// TOML configuration file path to validate
        #[arg(
            short = 'c',
            long = "config",
            default_value = "config.toml",
            env = "SQLLOG2DB_CONFIG",
            help = "TOML configuration file path to validate."
        )]
        config: String,
    },
    /// Run statistical analysis on SQL log files
    #[command(
        long_about = "Analyse [ORA] records and show the most frequent SQL patterns and those with the highest P95 execution time. Use -v to inspect individual slow executions.",
        after_help = "\
EXAMPLES:
    Run statistics with default top-20:
        sqllog2db stats ./sqllogs

    Find the highest P95 among patterns called at least 20 times:
        sqllog2db stats ./sqllogs --rank-by p95 --min-calls 20 --top 10

    Find SQL patterns with the highest total execution time:
        sqllog2db stats ./sqllogs --rank-by total-time --top 10

    Limit output to top 5 per table:
        sqllog2db stats -c config.toml --top 5

    Filter records by time range:
        sqllog2db stats -c config.toml --from \"2024-01-01\" --to \"2024-01-31\""
    )]
    Stats {
        #[command(flatten)]
        source: SourceArgs,
        /// Number of top records to display per table (default: 20)
        #[arg(
            long = "top",
            value_parser = clap::value_parser!(u32).range(1..),
            help = "Number of top records per table. Must be >= 1 (default: 20)."
        )]
        top: Option<u32>,
        /// Choose which SQL pattern rankings to display.
        #[arg(long, value_enum, default_value_t = RankBy::Count)]
        rank_by: RankBy,
        /// Minimum calls per SQL pattern in the selected time range, including calls without a valid duration.
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u64).range(1..), default_value_t = 1)]
        min_calls: u64,
    },
}

#[derive(Debug, clap::Args)]
pub struct SourceArgs {
    /// TOML configuration file path
    #[arg(
        short = 'c',
        long = "config",
        env = "SQLLOG2DB_CONFIG",
        help = "Read this TOML file (defaults to ./config.toml when present)."
    )]
    pub(super) config: Option<String>,
    /// Input log paths. Repeat for multiple entries. Overrides config \[sqllog\].inputs.
    #[arg(short = 'i', long = "input", action = clap::ArgAction::Append)]
    pub(super) input: Vec<String>,
    /// Log files, directories, or glob patterns. Can be combined with -i.
    #[arg(value_name = "PATH", value_hint = clap::ValueHint::AnyPath)]
    pub(super) paths: Vec<String>,
    /// Inclusive start date or second (YYYY-MM-DD or "YYYY-MM-DD HH:MM:SS").
    #[arg(long, value_name = "DATETIME")]
    pub(super) from: Option<String>,
    /// Inclusive end date or second, including fractional seconds.
    #[arg(long, value_name = "DATETIME")]
    pub(super) to: Option<String>,
}
