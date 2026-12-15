// Included by the owning private module to exercise the actual sink/helper.
use super::*;
#[test]
fn lower_crates_l4_scalar_policy() {
    for n in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut out = String::new();
        value(&OwnedFieldValue::F64(n), &mut out);
        assert_eq!(out, "null");
    }
    let mut out = String::new();
    value(&OwnedFieldValue::Str("\"\\\n\r\t\0é".to_string()), &mut out);
    assert_eq!(out, r#""\"\\\n\r\t\u0000é""#);
    for (value_, expected) in [
        (OwnedFieldValue::I64(-7), "-7"),
        (OwnedFieldValue::U64(9), "9"),
        (OwnedFieldValue::Bool(true), "true"),
        (OwnedFieldValue::F64(1.25), "1.25"),
    ] {
        let mut out = String::new();
        value(&value_, &mut out);
        assert_eq!(out, expected);
    }
}
