use super::*;

#[test]
#[should_panic(expected = "column type matches the projected value")]
fn mismatched_value_cannot_silently_shift_column_values() {
    let (_, (_, mut column)) = ColumnBuffer::for_field(OutputField::Sql, 1);
    column.append(FieldValue::Ep(1));
}
