use super::*;

#[test]
fn test_basic_where_number_and_string() {
    assert_eq!(
        normalize_sql("SELECT * FROM t WHERE id = 42 AND name = 'alice'"),
        "SELECT * FROM t WHERE id = ? AND name = ?"
    );
}

#[test]
fn test_multiple_numeric_literals() {
    assert_eq!(
        normalize_sql("INSERT INTO t VALUES (1, 2, 3)"),
        "INSERT INTO t VALUES (?, ?, ?)"
    );
}

#[test]
fn test_escaped_quote_in_string() {
    assert_eq!(normalize_sql("WHERE name = 'O''Brien'"), "WHERE name = ?");
}

#[test]
fn test_no_literals_unchanged() {
    let sql_with_placeholder = "SELECT col FROM t WHERE id = ?";
    assert_eq!(normalize_sql(sql_with_placeholder), sql_with_placeholder);

    let sql_plain = "SELECT col FROM t";
    assert_eq!(normalize_sql(sql_plain), sql_plain);
}

#[test]
fn test_insert_multiple_columns_with_float() {
    assert_eq!(
        normalize_sql("INSERT INTO orders (id, name, amount) VALUES (100, 'test', 3.14)"),
        "INSERT INTO orders (id, name, amount) VALUES (?, ?, ?)"
    );
}

#[test]
fn test_identifier_with_digits_not_replaced() {
    assert_eq!(
        normalize_sql("SELECT col1, table2 FROM t WHERE id = 1"),
        "SELECT col1, table2 FROM t WHERE id = ?"
    );
}

#[test]
fn test_unclosed_string_does_not_panic() {
    // 未闭合字符串：进入字符串状态后到达末尾，应产生单个 `?` 且不 panic
    let result = normalize_sql("SELECT 'unclosed");
    assert_eq!(result, "SELECT ?");
}

#[test]
fn regression_binary_signs_survive_normalization() {
    assert_eq!(
        normalize_sql("SELECT 1+2, 1-2, (3) -4, col +5, -6, a=-7"),
        "SELECT ?+?, ?-?, (?) -?, col +?, ?, a=?"
    );
}

#[test]
fn regression_quoted_identifiers_survive_normalization() {
    let sql = r#"SELECT "1","2","a""3","it's 4" FROM "123" WHERE x=1"#;
    assert_eq!(normalize_sql(sql), sql.replace("x=1", "x=?"));
}

#[test]
fn scientific_literals_keep_binary_operators_and_identifiers() {
    assert_eq!(
        normalize_sql("SELECT 1e3, -2.3E-4, +3E+5, col1e3, 1e2-3e4"),
        "SELECT ?, ?, ?, col1e3, ?-?"
    );
    assert_eq!(
        normalize_sql("SELECT .5e-2, -.5E3, 1.e6, 1."),
        "SELECT ?, ?, ?, ?."
    );
    assert_eq!(normalize_sql("SELECT 1e+, 2E"), "SELECT ?e+, ?E");
}

#[test]
fn preserve_comments_and_consume_multidigit_exponents() {
    assert_eq!(
        normalize_sql("select /* 22 */ 1e-123 -- 'abc'\n"),
        "select /* 22 */ ? -- 'abc'\n"
    );
}
