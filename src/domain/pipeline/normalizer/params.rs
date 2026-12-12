//! Values and tuple syntax used in untagged PARAMS records.

/// A single parameter value parsed from a `PARAMS(...)` log record.
#[derive(Debug, Clone)]
pub enum ParamValue {
    /// Single-quoted string already including the surrounding quotes, e.g. `'3USJ29'`.
    Quoted(String),
    /// Bare numeric literal, e.g. `2370075`.
    Bare(String),
    /// NULL, BLOB, or any empty-value entry.
    Null,
}

impl ParamValue {
    pub(super) fn as_sql(&self) -> &str {
        match self {
            Self::Quoted(s) | Self::Bare(s) => s.as_str(),
            Self::Null => "NULL",
        }
    }
}

/// Parse a `PARAMS(SEQNO, TYPE, DATA)={...}` record body into an ordered list of values.
///
/// Returns `None` if the body does not match the expected format.
#[must_use]
pub fn parse_params(body: &str) -> Option<Vec<ParamValue>> {
    let brace = memchr::memmem::find(body.as_bytes(), b"={")?;
    let inner = body[brace + 2..].strip_suffix('}')?;

    let mut params = Vec::new();
    let mut rest = inner.trim_start();

    while !rest.is_empty() {
        let (sequence, value, tail) = parse_one_entry(rest)?;
        params.push((sequence, value));
        rest = tail.trim_start();
        if let Some(t) = rest.strip_prefix(',') {
            rest = t.trim_start();
        }
    }

    // Validate dense zero- or one-based slots without allocating by an untrusted index.
    params.sort_unstable_by_key(|(sequence, _)| *sequence);
    let base = usize::from(params.first().is_some_and(|(seq, _)| *seq == 1));
    params
        .into_iter()
        .enumerate()
        .map(|(index, (sequence, value))| (sequence == index + base).then_some(value))
        .collect()
}

/// Parse one `(seqno, type, value)` entry from the front of `s`.
/// Returns `(sequence, parsed_value, remaining_input)`.
fn parse_one_entry(s: &str) -> Option<(usize, ParamValue, &str)> {
    let (sequence, fields) = s.strip_prefix('(')?.split_once(',')?;
    let sequence = sequence.trim().parse().ok()?;
    let (_, value) = fields.split_once(',')?;
    let value = value.trim_start();

    if value.starts_with('\'') {
        let end = crate::domain::sql_text::quoted_end(value.as_bytes())?;
        let tail = value[end..].trim_start().strip_prefix(')')?;
        return Some((sequence, ParamValue::Quoted(value[..end].to_owned()), tail));
    }

    let (raw, tail) = value.split_once(')')?;
    let value = match raw.trim() {
        "" => ParamValue::Null,
        literal => ParamValue::Bare(literal.to_owned()),
    };
    Some((sequence, value, tail))
}
