use super::rounded_duration;

#[test]
fn test_rounded_duration_normal() {
    assert_eq!(rounded_duration(100.0_f32), 100);
}

#[test]
fn test_rounded_duration_nan() {
    assert_eq!(rounded_duration(f32::NAN), 0);
}

#[test]
fn test_rounded_duration_pos_infinity() {
    assert_eq!(rounded_duration(f32::INFINITY), 0);
}

#[test]
fn test_rounded_duration_neg_infinity() {
    assert_eq!(rounded_duration(f32::NEG_INFINITY), 0);
}

#[test]
fn test_rounded_duration_zero() {
    assert_eq!(rounded_duration(0.0), 0);
}

#[test]
fn test_rounded_duration_negative() {
    assert_eq!(rounded_duration(-50.0), -50);
}

#[test]
fn test_rounded_duration_large_positive() {
    // Value larger than i64::MAX should return i64::MAX
    let result = rounded_duration(f32::MAX);
    assert_eq!(result, i64::MAX);
}
