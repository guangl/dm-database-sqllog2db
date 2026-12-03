//! Locate and substitute placeholders outside single-quoted SQL literals.

use std::ops::Range;

use super::{ParamValue, quoted_end};

enum Placeholder {
    Question,
    Numbered(usize),
}

/// When a marker is selected, memchr only searches for that byte and a quote.
/// With no marker, both placeholder styles participate in auto-detection.
fn placeholders(
    sql: &[u8],
    marker: Option<u8>,
) -> impl Iterator<Item = (Range<usize>, Placeholder)> {
    let mut pos = 0;
    std::iter::from_fn(move || {
        loop {
            let remaining = &sql[pos..];
            let offset = match marker {
                Some(byte) => memchr::memchr2(b'\'', byte, remaining),
                None => memchr::memchr3(b'\'', b'?', b':', remaining),
            }?;
            let start = pos + offset;
            pos = start + 1;
            match sql[start] {
                b'\'' => {
                    let literal = &sql[start..];
                    pos = start + quoted_end(literal).unwrap_or(literal.len());
                }
                b'?' => return Some((start..pos, Placeholder::Question)),
                b':' => {
                    let mut ordinal = 0usize;
                    while let Some(&digit @ b'0'..=b'9') = sql.get(pos) {
                        ordinal = ordinal
                            .saturating_mul(10)
                            .saturating_add(usize::from(digit - b'0'));
                        pos += 1;
                    }
                    if ordinal > 0 {
                        return Some((start..pos, Placeholder::Numbered(ordinal)));
                    }
                }
                _ => unreachable!(),
            }
        }
    })
}

/// Count positional slots outside single-quoted SQL literals. If the SQL
/// contains a positive `:N`, its highest ordinal determines the slot count.
/// Otherwise the count is the number of question marks.
#[inline]
#[must_use]
pub fn count_placeholders(sql: &str) -> (usize, bool) {
    let mut questions = 0;
    let mut highest_ordinal = 0;
    for (_, placeholder) in placeholders(sql.as_bytes(), None) {
        match placeholder {
            Placeholder::Question => questions += 1,
            Placeholder::Numbered(ordinal) => highest_ordinal = highest_ordinal.max(ordinal),
        }
    }

    if highest_ordinal > 0 {
        (highest_ordinal, true)
    } else {
        (questions, false)
    }
}

/// Write the SQL as unchanged slices interleaved with the bound values. All
/// slice boundaries are ASCII delimiters and each replacement is valid UTF-8.
#[inline]
pub(super) fn apply_params_into(
    sql: &str,
    params: &[ParamValue],
    colon_style: bool,
    out: &mut Vec<u8>,
) {
    out.clear();
    let bytes = sql.as_bytes();
    if params.is_empty() {
        out.extend_from_slice(bytes);
        return;
    }

    let extra: usize = params
        .iter()
        .map(|p| p.as_sql().len().saturating_sub(1))
        .sum();
    out.reserve(sql.len() + extra);
    let marker = if colon_style { b':' } else { b'?' };
    let mut copied = 0;
    for (sequence, (range, placeholder)) in placeholders(bytes, Some(marker)).enumerate() {
        let index = match placeholder {
            Placeholder::Question => sequence,
            Placeholder::Numbered(ordinal) => ordinal - 1,
        };
        if let Some(param) = params.get(index) {
            out.extend_from_slice(&bytes[copied..range.start]);
            out.extend_from_slice(param.as_sql().as_bytes());
            copied = range.end;
        }
    }
    out.extend_from_slice(&bytes[copied..]);
}
