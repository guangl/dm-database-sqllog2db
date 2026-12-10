//! Byte offsets for quoted SQL tokens and comments. Delimiters are ASCII.

/// The slice starts at a quote. Two adjacent delimiters escape one delimiter.
pub(crate) fn quoted_end(bytes: &[u8]) -> Option<usize> {
    let quote = bytes[0];
    let mut pos = 1;
    loop {
        pos += memchr::memchr(quote, &bytes[pos..])? + 1;
        if bytes.get(pos) != Some(&quote) {
            return Some(pos);
        }
        pos += 1;
    }
}

/// Return the length of a comment starting here, including its delimiters.
pub(crate) fn comment_end(bytes: &[u8]) -> Option<usize> {
    if bytes.starts_with(b"--") {
        return Some(memchr::memchr2(b'\r', b'\n', bytes).unwrap_or(bytes.len()));
    }
    let body = bytes.strip_prefix(b"/*")?;
    Some(memchr::memmem::find(body, b"*/").map_or(bytes.len(), |end| end + 4))
}
