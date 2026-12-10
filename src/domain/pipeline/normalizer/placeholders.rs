//! Locate and substitute placeholders outside quoted SQL tokens and comments.

use std::ops::Range;

use super::ParamValue;
use crate::domain::sql_text::{comment_end, quoted_end};

enum Placeholder {
    Question,
    Numbered(usize),
}

fn placeholders(
    sql: &[u8],
    marker: Option<u8>,
) -> impl Iterator<Item = (Range<usize>, Placeholder)> {
    let mut pos = 0;
    std::iter::from_fn(move || {
        loop {
            let start = pos;
            let &byte = sql.get(pos)?;
            pos += 1;
            match byte {
                b'\'' | b'"' => {
                    pos = start + quoted_end(&sql[start..]).unwrap_or(sql.len() - start);
                }
                b'-' | b'/' => {
                    if let Some(length) = comment_end(&sql[start..]) {
                        pos = start + length;
                    }
                }
                b'?' if marker != Some(b':') => return Some((start..pos, Placeholder::Question)),
                b':' if marker != Some(b'?') => {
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
                _ => {}
            }
        }
    })
}

/// Count positional slots outside quoted SQL tokens and comments. If the SQL
/// contains a positive `:N`, its highest ordinal determines the slot count.
/// Otherwise the count is the number of question marks.
#[inline]
#[must_use]
pub fn count_placeholders(sql: &str) -> (usize, bool) {
    count_for_style(sql, None)
}

pub(super) fn count_for_style(sql: &str, style: Option<bool>) -> (usize, bool) {
    let marker = style.map(|colon| if colon { b':' } else { b'?' });
    let mut questions = 0;
    let mut highest_ordinal = 0;
    for (_, placeholder) in placeholders(sql.as_bytes(), marker) {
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
