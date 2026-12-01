//! Inclusive day- and second-resolution windows for export and statistics.
use crate::error::{ConfigError, Error, Result};
use crate::model::LogRecord;
use crate::pipeline::LogProcessor;

#[derive(Debug, Default)]
pub(crate) struct TimeRange {
    pub(crate) from: Option<String>,
    pub(crate) to: Option<String>,
}

impl TimeRange {
    pub(crate) fn contains(&self, ts: &str) -> bool {
        self.from
            .as_deref()
            .is_none_or(|from| ts.get(..from.len()).is_some_and(|prefix| prefix >= from))
            && self
                .to
                .as_deref()
                .is_none_or(|to| ts.get(..to.len()).is_some_and(|prefix| prefix <= to))
    }
}

impl LogProcessor for TimeRange {
    fn process(&self, record: &LogRecord) -> bool {
        self.contains(&record.ts)
    }
}

pub(crate) fn validate_bounds(
    from: Option<&str>,
    to: Option<&str>,
    from_name: &str,
    to_name: &str,
) -> Result<()> {
    for (name, bound) in [(from_name, from), (to_name, to)] {
        if let Some(value) = bound {
            validate_time_str(value).map_err(|reason| {
                Error::Config(ConfigError::InvalidValue {
                    field: name.to_owned(),
                    value: value.to_owned(),
                    reason,
                })
            })?;
        }
    }
    if let (Some(from), Some(to)) = (from, to) {
        let len = from.len().min(to.len());
        if from[..len] > to[..len] {
            return Err(Error::Config(ConfigError::InvalidValue {
                field: from_name.to_owned(),
                value: from.to_owned(),
                reason: format!("{from_name} ({from}) must be <= {to_name} ({to})"),
            }));
        }
    }
    Ok(())
}

/// 验证时间字符串格式。
///
/// 支持两种格式：
/// - `"YYYY-MM-DD"`（10 个字符）
/// - `"YYYY-MM-DD HH:MM:SS"`（19 个字符）
///
/// # Errors
///
/// 如果格式不符合要求，返回包含格式说明的错误字符串。
pub fn validate_time_str(s: &str) -> std::result::Result<(), String> {
    let err = || r#"格式不合法，支持 "YYYY-MM-DD" 或 "YYYY-MM-DD HH:MM:SS""#.to_string();

    if !s.is_ascii() {
        return Err(err());
    }

    let bytes = s.as_bytes();
    match bytes.len() {
        10 => {
            if check_date_part(bytes) {
                Ok(())
            } else {
                Err(err())
            }
        }
        19 => {
            if check_date_part(bytes) && check_time_part(bytes) {
                Ok(())
            } else {
                Err(err())
            }
        }
        _ => Err(err()),
    }
}

/// 检查 bytes[0..10] 是否符合 `YYYY-MM-DD` 格式（位置 + 数字 + 月/日范围校验）。
fn check_date_part(bytes: &[u8]) -> bool {
    debug_assert!(bytes.len() >= 10, "check_date_part: need at least 10 bytes");
    if !(bytes[4] == b'-' && bytes[7] == b'-') {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit) {
        return false;
    }
    if !bytes[5..7].iter().all(u8::is_ascii_digit) {
        return false;
    }
    if !bytes[8..10].iter().all(u8::is_ascii_digit) {
        return false;
    }
    let month = (bytes[5] - b'0') * 10 + (bytes[6] - b'0');
    let day = (bytes[8] - b'0') * 10 + (bytes[9] - b'0');
    if !(1..=12).contains(&month) {
        return false;
    }
    let max_day: u8 = match month {
        2 => {
            let year = bytes[..4]
                .iter()
                .fold(0u32, |year, digit| year * 10 + u32::from(digit - b'0'));
            if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=max_day).contains(&day)
}

/// 检查 bytes[10..19] 是否符合 ` HH:MM:SS` 格式（位置 + 数字 + 时/分/秒范围校验）。
fn check_time_part(bytes: &[u8]) -> bool {
    debug_assert!(bytes.len() >= 19, "check_time_part: need at least 19 bytes");
    if !(bytes[10] == b' ' && bytes[13] == b':' && bytes[16] == b':') {
        return false;
    }
    if !bytes[11..13]
        .iter()
        .chain(bytes[14..16].iter())
        .chain(bytes[17..19].iter())
        .all(u8::is_ascii_digit)
    {
        return false;
    }
    let hour = (bytes[11] - b'0') * 10 + (bytes[12] - b'0');
    let min = (bytes[14] - b'0') * 10 + (bytes[15] - b'0');
    let sec = (bytes[17] - b'0') * 10 + (bytes[18] - b'0');
    hour <= 23 && min <= 59 && sec <= 59
}
