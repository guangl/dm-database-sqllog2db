//! Unix stdin is not seekable. Keep the probe bytes for the parser, including
//! when the entire stream fits into the first read.
use super::{InputFormat, InputParseError, RecordIterator, open_with_format};
use std::io::{self, BufRead, IsTerminal, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::mpsc;

pub(crate) const STDIN: &str = "/dev/stdin";

/// Look ahead before creating a truncating exporter. Stdin locks share the
/// same buffered reader, so the next lock will see the unconsumed bytes.
pub(crate) fn has_stdin() -> io::Result<bool> {
    Ok(!io::stdin().is_terminal() && peek_format(&mut io::stdin().lock())?.is_some())
}

fn peek_format(reader: &mut impl BufRead) -> io::Result<Option<InputFormat>> {
    loop {
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            return Ok(None);
        }
        let skip = bytes.iter().take_while(|b| b.is_ascii_whitespace()).count();
        if skip == 0 {
            return Ok(InputFormat::from_prefix(bytes));
        }
        reader.consume(skip);
    }
}

pub(super) fn open() -> Result<RecordIterator, InputParseError> {
    let mut input = io::stdin().lock();
    let format = peek_format(&mut input)
        .map_err(InputParseError::Io)?
        .unwrap_or(InputFormat::SqlLog);
    // The driver builder opens the path once to identify JDBC vs provider,
    // then reopens it for parsing. Give only that probe a copy of line one.
    let mut header = Vec::new();
    if format == InputFormat::DriverLog {
        input
            .read_until(b'\n', &mut header)
            .map_err(InputParseError::Io)?;
    }
    drop(input);

    // Both upstream parsers take paths. A bounded OS pipe lets us forward the
    // already buffered input without materializing a potentially huge log.
    let (reader, mut writer) = io::pipe().map_err(InputParseError::Io)?;
    let path = PathBuf::from(format!("/dev/fd/{}", reader.as_raw_fd()));
    let (start, ready) = mpsc::channel();
    let pump = std::thread::Builder::new()
        .spawn(move || -> io::Result<()> {
            if !header.is_empty() {
                writer.write_all(&header)?;
                if !header.ends_with(b"\n") {
                    writer.write_all(b"\n")?;
                }
            }
            // Prevent the driver's probe from reading ahead into the actual stream.
            if ready.recv().is_ok() {
                writer.write_all(&header)?;
                io::copy(&mut io::stdin().lock(), &mut writer)?;
            }
            Ok(())
        })
        .map_err(InputParseError::Io)?;
    let records = open_with_format(&path, format)?;
    drop(reader);
    let _ = start.send(());
    // Join only on EOF. An early cancellation must not wait on an idle producer.
    let completion = std::iter::once_with(move || match pump.join() {
        Ok(result) => result.err().map(|e| Err(InputParseError::Io(e))),
        Err(panic) => std::panic::resume_unwind(panic),
    })
    .flatten();
    Ok(Box::new(records.chain(completion)))
}
