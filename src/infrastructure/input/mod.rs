//! Streaming input boundary and bounded prefetching.
//!
//! Parser implementations live behind feature-gated adapters. The rest of the application only
//! sees [`crate::model::LogRecord`], so adding another log format does not change filters,
//! normalization, statistics or exporters.

#[cfg(any(feature = "driver-jdbc", feature = "driver-dm-provider"))]
#[path = "adapters/driver_log.rs"]
mod driver_log;
#[cfg(feature = "sqllog")]
#[path = "adapters/sql_log.rs"]
mod sql_log;

mod error;
mod identity;
mod prefetch;
mod resolver;
#[cfg(unix)]
mod stdin;

#[cfg(unix)]
pub(crate) use stdin::{STDIN, has_stdin};

pub(crate) use error::InputParseError;
pub(crate) use identity::Purpose;
pub(crate) use resolver::{InputFiles, configured_files};

use crate::model::LogRecord;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

type Record<T = LogRecord> = Result<T, InputParseError>;
type RecordIterator<T = LogRecord> = Box<dyn Iterator<Item = Record<T>> + Send>;
type StatsRecord = (LogRecord, Option<f64>);

// Below this size most files fit in one prefetch batch, leaving little work to overlap.
const MIN_PREFETCH_BYTES: u64 = 32 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputFormat {
    SqlLog,
    DriverLog,
}

impl InputFormat {
    fn from_prefix(bytes: &[u8]) -> Option<Self> {
        let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace())?;
        Some(if *first == b'[' {
            Self::DriverLog
        } else {
            Self::SqlLog
        })
    }
}

/// Open one input through the adapter selected by the first non-empty record.
pub(crate) fn open_log_file(path: &Path) -> Result<RecordIterator, InputParseError> {
    open_with_format(path, detect_input_format(path)?)
}

/// Keep the original EXECTIME for statistics before adapting SQL log records for export.
pub(crate) fn open_stats_file(path: &Path) -> Result<RecordIterator<StatsRecord>, InputParseError> {
    let format = detect_input_format(path)?;
    #[cfg(feature = "sqllog")]
    if format == InputFormat::SqlLog {
        return sql_log::open(path, sql_log::with_duration);
    }
    // Driver events have no [ORA] tag, but still count as parsed in the scan summary.
    let records = open_with_format(path, format)?;
    Ok(Box::new(
        records.map(|item| item.map(|record| (record, None))),
    ))
}

fn open_with_format(path: &Path, format: InputFormat) -> Result<RecordIterator, InputParseError> {
    #[cfg(not(any(
        feature = "sqllog",
        feature = "driver-jdbc",
        feature = "driver-dm-provider"
    )))]
    let _ = path;
    match format {
        #[cfg(feature = "sqllog")]
        InputFormat::SqlLog => sql_log::open(path, LogRecord::from),
        #[cfg(not(feature = "sqllog"))]
        InputFormat::SqlLog => Err(InputParseError::Unsupported {
            format: "SQL log",
            feature: "sqllog",
        }),
        #[cfg(any(feature = "driver-jdbc", feature = "driver-dm-provider"))]
        InputFormat::DriverLog => driver_log::open(path),
        #[cfg(not(any(feature = "driver-jdbc", feature = "driver-dm-provider")))]
        InputFormat::DriverLog => Err(InputParseError::Unsupported {
            format: "driver log",
            feature: "driver-jdbc or driver-dm-provider",
        }),
    }
}

/// Detect the input family without reading the whole file.
fn detect_input_format(path: &Path) -> Result<InputFormat, InputParseError> {
    let file = File::open(path).map_err(InputParseError::Io)?;
    detect_format(file).map_err(InputParseError::Io)
}

fn detect_format(mut reader: impl Read) -> io::Result<InputFormat> {
    let mut buffer = [0; 8192];
    loop {
        let count = match reader.read(&mut buffer) {
            Ok(0) => return Ok(InputFormat::SqlLog),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if let Some(format) = InputFormat::from_prefix(&buffer[..count]) {
            return Ok(format);
        }
    }
}

/// Overlap parsing with export using two bounded batches, retaining input order.
/// Non-regular inputs stay synchronous so cancellation never waits on a blocked pipe.
pub(crate) fn export_records(
    path: &Path,
    plain_csv: bool,
) -> Result<RecordIterator, InputParseError> {
    #[cfg(unix)]
    if path == Path::new(STDIN) {
        return stdin::open();
    }
    let format = detect_input_format(path)?;
    let records = open_with_format(path, format)?;
    // With glibc, passing heap-owned SQL fields between threads costs more than
    // overlapping parsing with plain CSV writes. Keep their allocation and drop together.
    let read_directly = cfg!(all(target_os = "linux", target_env = "gnu"))
        && plain_csv
        && format == InputFormat::SqlLog;
    if read_directly
        || !path
            .metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() >= MIN_PREFETCH_BYTES)
    {
        return Ok(records);
    }
    Ok(prefetch::prefetch(records))
}

#[cfg(test)]
#[path = "../../../tests/unit/input/mod.rs"]
mod tests;
