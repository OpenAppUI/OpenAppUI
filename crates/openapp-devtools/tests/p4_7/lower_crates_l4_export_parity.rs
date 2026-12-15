// Included by the owning private module to exercise the actual sink/helper.
use super::*;

use openapp_trace::{FieldValue, TraceKind, TraceRecord};
#[test]
fn lower_crates_l4_export_scalar_parity() {
    let debug = (1, 2);
    let fields = [
        ("nan", FieldValue::F64(f64::NAN)),
        ("positive_inf", FieldValue::F64(f64::INFINITY)),
        ("negative_inf", FieldValue::F64(f64::NEG_INFINITY)),
        ("finite", FieldValue::F64(1.25)),
        ("text", FieldValue::Str("quote\" slash\\ C0\0 unicodeé")),
        ("debug", FieldValue::Debug(&debug)),
        ("password", FieldValue::Str("hunter2")),
    ];
    let values: Vec<_> = fields
        .iter()
        .map(|(key, value)| (*key, RedactedFieldValue::from_borrowed(key, value)))
        .collect();
    let chrome: serde_json::Value =
        serde_json::from_str(&render_instant_event("parity", &values, 1)).unwrap();
    let owned = values
        .into_iter()
        .map(|(key, value)| (key.to_string(), value.into_owned()))
        .collect();
    let record = TraceRecord::new(TraceKind::Event, "parity").with_fields(owned);
    let sub = crate::inner::subscriber::DevToolsSubscriber::new();
    let row = crate::inner::event_log_view::RowContext::new(&sub);
    let event: serde_json::Value = serde_json::from_str(&row.export_record(0, &record)).unwrap();
    assert_eq!(chrome["args"], event["fields"]);
    assert_eq!(
        chrome["args"],
        serde_json::json!({
            "nan": null, "positive_inf": null, "negative_inf": null, "finite": 1.25,
            "text": "quote\" slash\\ C0\0 unicodeé", "debug": "(1, 2)", "password": ""
        })
    );
}
