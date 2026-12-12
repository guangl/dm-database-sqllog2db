//! SQL 字面量标准化：将 SQL 文本中的字符串字面量（单引号包裹，含 `''` 转义）
//! 和数字字面量（整数、浮点）替换为 `?` 占位符。
//!
//! 标识符中的数字（如 `col1`、`table2`）保持原样，不被替换。
//! 用于把参数不同但模板相同的 SQL 调用归并为同一字符串键（Phase 51/52 统计聚合）。

/// 将 SQL 文本中的字符串字面量（单引号包裹，含 `''` 转义）和数字字面量
/// （整数、浮点）替换为 `?` 占位符。标识符中的数字（如 `col1`）保持原样。
///
/// 用于把参数不同但模板相同的 SQL 调用归并为同一字符串键。
///
/// # Panics
///
/// 不会在实践中 panic：输出字节要么来自 UTF-8 输入的原样复制，要么是 ASCII
/// 字节 `b'?'`（单字节 ASCII 不会破坏多字节 UTF-8 序列）。`expect` 是内部
/// 一致性断言，正常情况下不会触发。
#[must_use]
pub fn normalize_sql(sql: &str) -> String {
    let bytes = sql.as_bytes();
    let len = bytes.len();
    let mut output = Vec::with_capacity(len);
    let mut cursor = 0usize;
    let mut expects_operand = true;

    while cursor < len {
        let start = cursor;
        let byte = bytes[start];
        let rest = &bytes[start..];
        if let Some(length) = crate::domain::sql_text::comment_end(rest) {
            cursor += length;
        } else if matches!(byte, b'\'' | b'"') {
            cursor += crate::domain::sql_text::quoted_end(rest).unwrap_or(rest.len());
            expects_operand = false;
            if byte == b'\'' {
                output.push(b'?');
                continue;
            }
        } else if starts_number(rest)
            || (expects_operand && matches!(byte, b'+' | b'-') && starts_number(&rest[1..]))
        {
            let digits = start + usize::from(matches!(byte, b'+' | b'-'));
            cursor = skip_number_literal(bytes, digits, len);
            output.push(b'?');
            expects_operand = false;
            continue;
        } else if is_ident_byte(byte) {
            cursor += 1;
            while cursor < len && is_ident_byte(bytes[cursor]) {
                cursor += 1;
            }
            let word = &bytes[start..cursor];
            expects_operand = [
                b"SELECT".as_slice(),
                b"DISTINCT",
                b"ALL",
                b"WHERE",
                b"AND",
                b"OR",
                b"NOT",
                b"BETWEEN",
                b"WHEN",
                b"THEN",
                b"ELSE",
                b"BY",
                b"RETURN",
                b"DEFAULT",
                b"HAVING",
                b"ON",
            ]
            .iter()
            .any(|keyword| word.eq_ignore_ascii_case(keyword));
        } else {
            cursor += 1;
            if !byte.is_ascii_whitespace() {
                expects_operand = !matches!(byte, b')' | b']' | b'?');
            }
        }
        output.extend_from_slice(&bytes[start..cursor]);
    }

    String::from_utf8(output).expect("normalize_sql produced invalid UTF-8")
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | b'#') || !byte.is_ascii()
}

fn starts_number(bytes: &[u8]) -> bool {
    bytes.first().is_some_and(u8::is_ascii_digit)
        || (bytes.first() == Some(&b'.') && bytes.get(1).is_some_and(u8::is_ascii_digit))
}

/// 跳过数字字面量（整数或浮点数）。
///
/// `start` 是数字或小数点的起始位置。
/// 返回数字字面量结束后的下一个游标位置。
/// 支持可选的十进制指数，如 3.14e-2、.5E3 和 1.e6。
fn skip_number_literal(bytes: &[u8], start: usize, len: usize) -> usize {
    let mut cursor = start;
    // 跳过整数部分
    while cursor < len && bytes[cursor].is_ascii_digit() {
        cursor += 1;
    }
    // 处理浮点小数部分：`.` 后必须跟数字才算浮点
    if cursor + 1 < len && bytes[cursor] == b'.' && bytes[cursor + 1].is_ascii_digit() {
        cursor += 1; // 跳过 `.`
        while cursor < len && bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }
    }
    // Keep the log's trailing period unless a complete exponent follows it.
    let exp_marker = cursor
        + usize::from(bytes.get(cursor) == Some(&b'.') && !bytes[start..cursor].contains(&b'.'));
    if matches!(bytes.get(exp_marker), Some(b'e' | b'E')) {
        let mut exponent = exp_marker + 1;
        if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
            exponent += 1;
        }
        if bytes.get(exponent).is_some_and(u8::is_ascii_digit) {
            cursor = exponent + 1;
            while cursor < len && bytes[cursor].is_ascii_digit() {
                cursor += 1;
            }
        }
    }
    cursor
}

#[cfg(test)]
#[path = "../../tests/unit/stats/normalize.rs"]
mod tests;
