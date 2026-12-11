// Included by the owning private module to exercise the actual sink/helper.
use super::*;
#[test]
fn lower_crates_l28_redaction_string() {
    let fields = [
        ("password", FieldValue::Str("hunter2")),
        ("count", FieldValue::U64(7)),
    ];
    let rendered = render_fields(&fields);
    assert!(!rendered.contains("hunter2"), "password leaked: {rendered}");
    assert!(rendered.contains("count=7"));
    assert!(rendered.contains("password="));
}
#[test]
fn lower_crates_l28_redaction_debug() {
    let debug = "Credentials { token=opaque-secret }";
    let plain = (1, 2, 3);
    let fields = [
        ("details", FieldValue::Debug(&debug)),
        ("plain", FieldValue::Debug(&plain)),
    ];
    let rendered = render_fields(&fields);
    assert!(
        !rendered.contains("opaque-secret"),
        "Debug token leaked: {rendered}"
    );
    assert!(rendered.contains("details=<redacted>"));
    assert!(rendered.contains("plain=(1, 2, 3)"));
}
