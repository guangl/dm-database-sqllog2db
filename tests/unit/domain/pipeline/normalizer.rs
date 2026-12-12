use super::*;

fn bare(s: &str) -> ParamValue {
    ParamValue::Bare(String::from(s))
}
fn quoted(s: &str) -> ParamValue {
    ParamValue::Quoted(String::from(s))
}

// ── parse_params ──────────────────────────────────────────────────────────

#[test]
fn test_parse_single_varchar() {
    let params = parse_params("PARAMS(SEQNO, TYPE, DATA)={(0, VARCHAR, 'SM')}").unwrap();
    assert_eq!(params.len(), 1);
    assert_eq!(params[0].as_sql(), "'SM'");
}

#[test]
fn test_parse_mixed_types() {
    let params = parse_params(
        "PARAMS(SEQNO, TYPE, DATA)={(0, DEC, 3), (1, VARCHAR, 'send ok'), (2, DEC, 0), (3, INTEGER, 42)}",
    )
    .unwrap();
    assert_eq!(params.len(), 4);
    assert_eq!(params[0].as_sql(), "3");
    assert_eq!(params[1].as_sql(), "'send ok'");
    assert_eq!(params[2].as_sql(), "0");
    assert_eq!(params[3].as_sql(), "42");
}

#[test]
fn test_parse_blob_empty() {
    let params = parse_params("PARAMS(SEQNO, TYPE, DATA)={(0, DEC, 1), (1, BLOB, )}").unwrap();
    assert_eq!(params.len(), 2);
    assert_eq!(params[0].as_sql(), "1");
    assert_eq!(params[1].as_sql(), "NULL");
}

#[test]
fn test_parse_quoted_with_escaped_quote() {
    let params = parse_params("PARAMS(SEQNO, TYPE, DATA)={(0, VARCHAR, 'O''Brien')}").unwrap();
    assert_eq!(params[0].as_sql(), "'O''Brien'");
}

#[test]
fn test_parse_invalid_returns_none() {
    assert!(parse_params("not a params record").is_none());
}

// ── apply_params ──────────────────────────────────────────────────────────

#[test]
fn test_apply_single_string_param() {
    let params = vec![quoted("'3USJ29'")];
    let result = apply_params("WHERE code = ?", &params, false);
    assert_eq!(result, "WHERE code = '3USJ29'");
}

#[test]
fn test_apply_numeric_param() {
    let params = vec![bare("42")];
    let result = apply_params("WHERE id = ?", &params, false);
    assert_eq!(result, "WHERE id = 42");
}

#[test]
fn test_apply_null_param() {
    let params = vec![ParamValue::Null];
    let result = apply_params("WHERE tag = ?", &params, false);
    assert_eq!(result, "WHERE tag = NULL");
}

#[test]
fn test_apply_multiple_params() {
    let params = vec![bare("2370075"), quoted("'SJ-1'"), ParamValue::Null];
    let result = apply_params("VALUES (?, ?, ?)", &params, false);
    assert_eq!(result, "VALUES (2370075, 'SJ-1', NULL)");
}

#[test]
fn test_apply_no_placeholders() {
    let params = vec![bare("1")];
    let result = apply_params("SELECT 1", &params, false);
    assert_eq!(result, "SELECT 1");
}

#[test]
fn test_apply_skip_literal_contents() {
    // The '?' inside the string literal should NOT be replaced
    let params = vec![quoted("'real'")];
    let result = apply_params("WHERE a = '?' AND b = ?", &params, false);
    assert_eq!(result, "WHERE a = '?' AND b = 'real'");
}

#[test]
fn test_apply_insert_with_function() {
    // current_timestamp is not a placeholder; only the bare ? are replaced
    let params = vec![bare("1"), quoted("'hello'"), bare("99")];
    let result = apply_params(
        "INSERT INTO t VALUES (?,current_timestamp,?,?)",
        &params,
        false,
    );
    assert_eq!(
        result,
        "INSERT INTO t VALUES (1,current_timestamp,'hello',99)"
    );
}

#[test]
fn test_apply_chinese_in_param() {
    let params = vec![quoted("'张三'")];
    let result = apply_params("WHERE name = ?", &params, false);
    assert_eq!(result, "WHERE name = '张三'");
}

// ── colon-style placeholders ───────────────────────────────────────────────

#[test]
fn test_apply_colon_style_basic() {
    let params = vec![bare("10"), quoted("'abc'")];
    let result = apply_params("WHERE id = :1 AND code = :2", &params, true);
    assert_eq!(result, "WHERE id = 10 AND code = 'abc'");
}

#[test]
fn test_apply_colon_style_out_of_order() {
    let params = vec![bare("1"), bare("2"), bare("3")];
    let result = apply_params("SELECT :3, :1, :2", &params, true);
    assert_eq!(result, "SELECT 3, 1, 2");
}

#[test]
fn test_count_placeholders_question() {
    let (count, colon_style) = count_placeholders("WHERE a = ? AND b = ?");
    assert_eq!(count, 2);
    assert!(!colon_style);
}

#[test]
fn test_count_placeholders_colon() {
    let (count, colon_style) = count_placeholders("WHERE a = :1 AND b = :2 AND c = :3");
    assert_eq!(count, 3);
    assert!(colon_style);
}

#[test]
fn test_count_placeholders_skips_literals() {
    let (count, colon_style) = count_placeholders("WHERE a = '?' AND b = ?");
    assert_eq!(count, 1);
    assert!(!colon_style);
}

#[test]
fn test_count_placeholders_none() {
    let (count, colon_style) = count_placeholders("SELECT 1");
    assert_eq!(count, 0);
    assert!(!colon_style);
}

#[test]
fn test_count_placeholders_unclosed_string() {
    let (count, _) = count_placeholders("SELECT 'unclosed");
    assert_eq!(count, 0);
}

#[test]
fn test_count_placeholders_escaped_quote() {
    let (count, _) = count_placeholders("WHERE name = 'O''Brien' AND id = ?");
    assert_eq!(count, 1);
}

#[test]
fn test_count_placeholders_colon_not_followed_by_digit() {
    let (count, colon_style) = count_placeholders("SELECT a::text");
    assert_eq!(count, 0);
    assert!(!colon_style);
}

#[test]
fn test_apply_params_empty_params_returns_sql_unchanged() {
    let result = apply_params("SELECT * FROM t", &[], false);
    assert_eq!(result, "SELECT * FROM t");
}

#[test]
fn test_apply_params_with_string_literal_verbatim_copy() {
    // String literal in SQL is copied verbatim, ? inside is NOT replaced
    let params = vec![bare("42")];
    let result = apply_params("WHERE code = '?' AND id = ?", &params, false);
    assert_eq!(result, "WHERE code = '?' AND id = 42");
}

#[test]
fn test_apply_params_escaped_quote_in_literal() {
    let params = vec![bare("1")];
    let result = apply_params("WHERE name = 'O''Brien' AND id = ?", &params, false);
    assert_eq!(result, "WHERE name = 'O''Brien' AND id = 1");
}

#[test]
fn test_apply_params_unclosed_string_literal() {
    let params = vec![bare("1")];
    let result = apply_params("SELECT 'unclosed", &params, false);
    // Unclosed string: no ? found outside literal, result == original sql
    assert_eq!(result, "SELECT 'unclosed");
}

#[test]
fn test_compute_normalized_nested_lookup_missing_statement() {
    let mut buffer = ParamBuffer::new();
    let mut record = LogRecord {
        sess_id: "s1".to_owned(),
        statement: "a".to_owned(),
        ..LogRecord::default()
    };
    let mut scratch = Vec::new();
    let tags = vec!["SEL".to_owned()];
    cache_params(
        &record,
        "PARAMS(SEQNO, TYPE, DATA)={(0, DEC, 42)}",
        &mut buffer,
    );
    record.tag = Some("SEL".to_owned());
    record.statement = "b".to_owned();
    assert!(
        compute_normalized(&record, "SELECT ?", &mut buffer, &tags, None, &mut scratch).is_none()
    );
    record.statement = "a".to_owned();
    assert_eq!(
        compute_normalized(&record, "SELECT ?", &mut buffer, &tags, None, &mut scratch),
        Some("SELECT 42")
    );
}

#[test]
fn mixed_placeholders_and_invalid_ordinals_preserve_other_sql() {
    let sql = "SELECT ?, :0, :001, ':2''?', :1, :999999999999999999999999999999, '未结束?";
    let params = [bare("42")];
    assert_eq!(count_placeholders(sql), (usize::MAX, true));
    assert_eq!(
        apply_params(sql, &params, true),
        "SELECT ?, :0, 42, ':2''?', 42, :999999999999999999999999999999, '未结束?"
    );
    assert_eq!(
        apply_params(sql, &params, false),
        "SELECT 42, :0, :001, ':2''?', :1, :999999999999999999999999999999, '未结束?"
    );
}

fn apply_params(sql: &str, params: &[ParamValue], colon_style: bool) -> String {
    let mut buf = Vec::new();
    apply_params_into(sql, params, colon_style, &mut buf);
    String::from_utf8(buf).expect("apply_params produced invalid UTF-8")
}

#[test]
fn regression_placeholder_style_and_sql_comments() {
    let mut buffer = ParamBuffer::new();
    let mut record = LogRecord::default();
    cache_params(
        &record,
        "PARAMS(SEQNO, TYPE, DATA)={(0, DEC, 42)}",
        &mut buffer,
    );
    record.tag = Some("SEL".into());
    let tags = vec!["SEL".into()];
    let mut scratch = Vec::new();
    for (style, sql, expected) in [
        (Some(false), "SELECT ?, :2 /* ? */", "SELECT 42, :2 /* ? */"),
        (Some(true), "SELECT :1, ? -- :8", "SELECT 42, ? -- :8"),
        (
            None,
            "SELECT /* :2 */ \"?\", -- ?\n ?",
            "SELECT /* :2 */ \"?\", -- ?\n 42",
        ),
    ] {
        assert_eq!(
            compute_normalized(&record, sql, &mut buffer, &tags, style, &mut scratch),
            Some(expected)
        );
    }
}

#[test]
fn binding_slots_follow_sequence_numbers_and_reject_duplicates_or_gaps() {
    let params =
        parse_params("PARAMS(SEQNO, TYPE, DATA)={(1, VARCHAR, 'B'),(0, VARCHAR, 'A')}").unwrap();
    assert_eq!(apply_params("SELECT ?,?", &params, false), "SELECT 'A','B'");
    assert_eq!(
        apply_params("SELECT :2,:1", &params, true),
        "SELECT 'B','A'"
    );
    for invalid in [
        "(0, DEC, 1),(0, DEC, 2)",
        "(2, DEC, 3)",
        "(x, DEC, 4)",
        "(18446744073709551615, DEC, 5)",
    ] {
        assert!(parse_params(&format!("PARAMS(SEQNO, TYPE, DATA)={{{invalid}}}")).is_none());
    }
}

#[test]
fn failed_rebind_invalidates_only_the_affected_statement() {
    let mut buffer = ParamBuffer::new();
    let mut record = LogRecord::default();
    for statement in ["keep", "stale"] {
        statement.clone_into(&mut record.statement);
        cache_params(
            &record,
            "PARAMS(SEQNO, TYPE, DATA)={(0, VARCHAR, 'alice')}",
            &mut buffer,
        );
    }
    cache_params(
        &record,
        "PARAMS(SEQNO, TYPE, DATA)={(0, VARCHAR, 'bob)}",
        &mut buffer,
    );
    record.tag = Some("SEL".into());
    let tags = vec!["SEL".into()];
    let mut scratch = vec![];
    assert_eq!(
        compute_normalized(&record, "SELECT ?", &mut buffer, &tags, None, &mut scratch),
        None
    );
    "keep".clone_into(&mut record.statement);
    assert_eq!(
        compute_normalized(&record, "SELECT ?", &mut buffer, &tags, None, &mut scratch),
        Some("SELECT 'alice'")
    );
}

#[test]
fn skips_missing_slots_and_reports_long_unicode_mismatch() {
    let mut record = LogRecord::default();
    let mut params = ParamBuffer::new();
    let mut scratch = Vec::new();
    let tags = vec!["SEL".into()];
    cache_params(
        &record,
        "PARAMS(SEQNO, TYPE, DATA)={(0, DEC, 1)}",
        &mut params,
    );
    record.tag = Some("SEL".into());
    for sql in [
        "SELECT 2".to_owned(),
        format!("SELECT {},?,?", "列".repeat(92)),
    ] {
        assert!(
            compute_normalized(&record, &sql, &mut params, &tags, None, &mut scratch).is_none()
        );
    }
    assert_eq!(count_placeholders("select ? - 3 / 5"), (1, false));
}

#[test]
fn malformed_initial_binding_does_not_create_a_session() {
    let mut buffer = ParamBuffer::new();
    cache_params(&LogRecord::default(), "PARAMS(incomplete", &mut buffer);
    assert!(buffer.is_empty());
}

#[test]
fn malformed_rebinding_invalidates_only_the_affected_statement() {
    let mut buffer = ParamBuffer::new();
    let mut record = LogRecord::default();
    for statement in ["a", "b"] {
        record.statement = statement.into();
        cache_params(
            &record,
            "PARAMS(SEQNO, TYPE, DATA)={(0, DEC, 17)}",
            &mut buffer,
        );
    }
    cache_params(
        &record,
        "PARAMS(SEQNO, TYPE, DATA)={(0, VARCHAR, 'broken",
        &mut buffer,
    );
    record.tag = Some("SEL".into());
    let mut scratch = Vec::new();
    let tags = ["SEL".into()];
    assert!(
        compute_normalized(&record, "SELECT ?", &mut buffer, &tags, None, &mut scratch).is_none()
    );
    record.statement = "a".into();
    assert_eq!(
        compute_normalized(&record, "SELECT ?", &mut buffer, &tags, None, &mut scratch),
        Some("SELECT 17")
    );
}

#[test]
fn parameter_order_uses_seqno_and_rejects_ambiguous_slots() {
    let entries = |values: &str| parse_params(&format!("PARAMS(SEQNO, TYPE, DATA)={{{values}}}"));
    for tuples in ["(1, DEC, 20), (0, DEC, 10)", "(2, DEC, 20), (1, DEC, 10)"] {
        let params = entries(tuples).unwrap();
        assert_eq!(
            apply_params("VALUES (?, ?)", &params, false),
            "VALUES (10, 20)"
        );
    }
    for tuples in [
        "(0, DEC, 1), (0, DEC, 2)",
        "(0, DEC, 1), (2, DEC, 2)",
        "(x, DEC, 9)",
    ] {
        assert!(entries(tuples).is_none(), "{tuples}");
    }
}
