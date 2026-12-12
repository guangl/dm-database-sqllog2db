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
    let (_, data) = body.strip_prefix("PARAMS(")?.split_once("={")?;
    let mut rest = data.trim_end().strip_suffix('}')?.trim();
    let mut entries = Vec::new();
    while !rest.is_empty() {
        let (seq, value, tail) = parse_one_entry(rest)?;
        entries.push((seq, value));
        rest = tail.trim_start();
        if let Some(tail) = rest.strip_prefix(',') {
            rest = tail.trim_start();
        }
    }

    // Sort by the recorded ordinal, without sizing a buffer from an untrusted
    // sequence number. Accept both contiguous zero- and one-based sequences.
    entries.sort_unstable_by_key(|(seq, _)| *seq);
    let base = entries.first().map_or(0, |(seq, _)| *seq);
    if base > 1
        || entries
            .iter()
            .enumerate()
            .any(|(index, (seq, _))| *seq != base + index)
    {
        return None;
    }
    Some(entries.into_iter().map(|(_, value)| value).collect())
}

/// Parse one (sequence, type, value) tuple and return the unconsumed tail.
fn parse_one_entry(s: &str) -> Option<(usize, ParamValue, &str)> {
    let (seq, fields) = s.strip_prefix('(')?.split_once(',')?;
    let seq = seq.trim().parse().ok()?;
    let (_, value) = fields.split_once(',')?;
    let value = value.trim_start();

    if value.starts_with('\'') {
        let end = crate::domain::sql_text::quoted_end(value.as_bytes())?;
        let tail = value[end..].trim_start().strip_prefix(')')?;
        return Some((seq, ParamValue::Quoted(value[..end].to_owned()), tail));
    }

    let (raw, tail) = value.split_once(')')?;
    let value = match raw.trim() {
        "" => ParamValue::Null,
        literal => ParamValue::Bare(literal.to_owned()),
    };
    Some((seq, value, tail))
}
