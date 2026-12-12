use super::*;

#[test]
fn brief_collapses_whitespace_and_truncates_at_unicode_boundaries() {
    assert_eq!(brief(" \n\t "), "");
    assert_eq!(
        brief("  SELECT \t *\nFROM\u{3000}表   "),
        "SELECT * FROM 表"
    );
    let full = "表".repeat(80);
    assert_eq!(brief(&full), full);
    assert_eq!(
        brief(&format!("{full}列")),
        format!("{}...", "表".repeat(77))
    );
}

#[test]
fn durations_distinguish_missing_values_from_zero_and_preserve_microseconds() {
    assert_eq!(optional_ms(None), "-");
    assert_eq!(optional_ms(Some(0.0)), "0");
    assert_eq!(display_ms(2.0_f32), "2");
    assert_eq!(display_ms(0.001), "0.001");
    assert_eq!(display_ms(3.45), "3.450");
}
