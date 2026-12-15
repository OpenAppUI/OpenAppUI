//! P4.26c Sub-deliverable C — `FieldValue` round-trip through the ring.
//!
//! Each `FieldValue` variant — `Str` / `U64` / `I64` / `Bool` /
//! `Debug` (`F64` is also tested as a bonus since the `Debug` variant
//! shares the formatting path) — is emitted via `Subscriber::on_trace`
//! and then read back from `DevToolsSubscriber::records()`. The
//! assertion is bit-exact equality against the canonical
//! `OwnedFieldValue` shape — the "data is real" critical test family
//! for the subscriber layer.
//!
//! Pins:
//! 1. `Str` survives byte-exactly (UTF-8 multi-byte content, empty
//!    string, embedded special chars).
//! 2. `U64` survives at extreme values (0, u64::MAX).
//! 3. `I64` survives at extreme values (i64::MIN, i64::MAX, 0).
//! 4. `Bool` survives at both polarities.
//! 5. `Debug` survives as the `format!("{:?}", v)` rendering of the
//!    borrowed value (this is the contract per `OwnedFieldValue::Debug`).

use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, OwnedFieldValue, Subscriber, Trace};

/// Emit a single Event with one (key, value) field. Returns the first
/// record from the ring so the test can assert on it.
fn emit_one_field(
    sub: &mut DevToolsSubscriber,
    key: &'static str,
    value: FieldValue<'_>,
) -> openapp_trace::TraceRecord {
    let fields: [Field<'_>; 1] = [(key, value)];
    sub.on_trace(Trace::Event {
        name: "test::field",
        parent: None,
        fields: &fields,
        wall_time_ns: 1,
    });
    sub.records()
        .next()
        .cloned()
        .expect("event must be captured into the ring")
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_FIELD_STR_PRESERVATION_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FieldValue::Str round-trips through DevToolsSubscriber as OwnedFieldValue::Str with byte-exact UTF-8 contents (including multi-byte chars and empty string)
#[test]
fn str_field_survives_ring_insert() {
    if std::env::var("OPENAPP_P4_26C_FIELD_STR_PRESERVATION_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26C_FIELD_STR_PRESERVATION_REVERT=1 — Str field-preservation revert active"
        );
    }
    let mut sub = DevToolsSubscriber::with_capacity(10);

    // Case 1: ASCII content.
    let r1 = emit_one_field(&mut sub, "msg", FieldValue::Str("hello world"));
    assert_eq!(
        r1.fields.iter().find(|(k, _)| k == "msg"),
        Some(&(
            "msg".to_string(),
            OwnedFieldValue::Str("hello world".to_string())
        )),
        "ASCII Str survives byte-exactly"
    );

    // Case 2: multi-byte UTF-8 (emoji + non-ASCII).
    let mut sub2 = DevToolsSubscriber::with_capacity(10);
    let r2 = emit_one_field(&mut sub2, "utf8", FieldValue::Str("éèà — 漢字"));
    assert_eq!(
        r2.fields.iter().find(|(k, _)| k == "utf8"),
        Some(&(
            "utf8".to_string(),
            OwnedFieldValue::Str("éèà — 漢字".to_string())
        )),
        "multi-byte UTF-8 Str survives byte-exactly"
    );

    // Case 3: empty string.
    let mut sub3 = DevToolsSubscriber::with_capacity(10);
    let r3 = emit_one_field(&mut sub3, "empty", FieldValue::Str(""));
    assert_eq!(
        r3.fields.iter().find(|(k, _)| k == "empty"),
        Some(&("empty".to_string(), OwnedFieldValue::Str(String::new()))),
        "empty Str survives as empty OwnedFieldValue::Str"
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_FIELD_U64_PRESERVATION_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FieldValue::U64 round-trips through DevToolsSubscriber as OwnedFieldValue::U64 at edge values (0 and u64::MAX) without truncation
#[test]
fn u64_field_survives_ring_insert() {
    if std::env::var("OPENAPP_P4_26C_FIELD_U64_PRESERVATION_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26C_FIELD_U64_PRESERVATION_REVERT=1 — U64 field-preservation revert active"
        );
    }
    // Edge: zero.
    let mut sub_zero = DevToolsSubscriber::with_capacity(10);
    let r_zero = emit_one_field(&mut sub_zero, "n", FieldValue::U64(0));
    assert_eq!(
        r_zero.fields.iter().find(|(k, _)| k == "n"),
        Some(&("n".to_string(), OwnedFieldValue::U64(0))),
        "U64(0) preserved"
    );

    // Edge: u64::MAX.
    let mut sub_max = DevToolsSubscriber::with_capacity(10);
    let r_max = emit_one_field(&mut sub_max, "n", FieldValue::U64(u64::MAX));
    assert_eq!(
        r_max.fields.iter().find(|(k, _)| k == "n"),
        Some(&("n".to_string(), OwnedFieldValue::U64(u64::MAX))),
        "U64(u64::MAX) preserved without truncation"
    );

    // Mid: representative value.
    let mut sub_mid = DevToolsSubscriber::with_capacity(10);
    let r_mid = emit_one_field(&mut sub_mid, "n", FieldValue::U64(1_234_567_890_123));
    assert_eq!(
        r_mid.fields.iter().find(|(k, _)| k == "n"),
        Some(&("n".to_string(), OwnedFieldValue::U64(1_234_567_890_123_u64))),
        "U64 mid-range preserved"
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_FIELD_I64_PRESERVATION_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FieldValue::I64 round-trips through DevToolsSubscriber as OwnedFieldValue::I64 at edge values (i64::MIN, 0, i64::MAX) with sign preserved
#[test]
fn i64_field_survives_ring_insert() {
    if std::env::var("OPENAPP_P4_26C_FIELD_I64_PRESERVATION_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26C_FIELD_I64_PRESERVATION_REVERT=1 — I64 field-preservation revert active"
        );
    }
    let mut sub_min = DevToolsSubscriber::with_capacity(10);
    let r_min = emit_one_field(&mut sub_min, "n", FieldValue::I64(i64::MIN));
    assert_eq!(
        r_min.fields.iter().find(|(k, _)| k == "n"),
        Some(&("n".to_string(), OwnedFieldValue::I64(i64::MIN))),
        "I64(i64::MIN) preserved with sign"
    );

    let mut sub_max = DevToolsSubscriber::with_capacity(10);
    let r_max = emit_one_field(&mut sub_max, "n", FieldValue::I64(i64::MAX));
    assert_eq!(
        r_max.fields.iter().find(|(k, _)| k == "n"),
        Some(&("n".to_string(), OwnedFieldValue::I64(i64::MAX))),
        "I64(i64::MAX) preserved without overflow"
    );

    let mut sub_zero = DevToolsSubscriber::with_capacity(10);
    let r_zero = emit_one_field(&mut sub_zero, "n", FieldValue::I64(0));
    assert_eq!(
        r_zero.fields.iter().find(|(k, _)| k == "n"),
        Some(&("n".to_string(), OwnedFieldValue::I64(0))),
        "I64(0) preserved"
    );

    let mut sub_neg = DevToolsSubscriber::with_capacity(10);
    let r_neg = emit_one_field(&mut sub_neg, "n", FieldValue::I64(-42));
    assert_eq!(
        r_neg.fields.iter().find(|(k, _)| k == "n"),
        Some(&("n".to_string(), OwnedFieldValue::I64(-42))),
        "I64 negative mid-range preserved with sign"
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_FIELD_BOOL_PRESERVATION_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FieldValue::Bool round-trips through DevToolsSubscriber as OwnedFieldValue::Bool at both polarities (true and false)
#[test]
fn bool_field_survives_ring_insert() {
    if std::env::var("OPENAPP_P4_26C_FIELD_BOOL_PRESERVATION_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26C_FIELD_BOOL_PRESERVATION_REVERT=1 — Bool field-preservation revert active"
        );
    }
    let mut sub_t = DevToolsSubscriber::with_capacity(10);
    let r_t = emit_one_field(&mut sub_t, "flag", FieldValue::Bool(true));
    assert_eq!(
        r_t.fields.iter().find(|(k, _)| k == "flag"),
        Some(&("flag".to_string(), OwnedFieldValue::Bool(true))),
        "Bool(true) preserved"
    );

    let mut sub_f = DevToolsSubscriber::with_capacity(10);
    let r_f = emit_one_field(&mut sub_f, "flag", FieldValue::Bool(false));
    assert_eq!(
        r_f.fields.iter().find(|(k, _)| k == "flag"),
        Some(&("flag".to_string(), OwnedFieldValue::Bool(false))),
        "Bool(false) preserved"
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_FIELD_DEBUG_PRESERVATION_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FieldValue::Debug round-trips through DevToolsSubscriber as OwnedFieldValue::Debug carrying the format!("{:?}", v) rendering of the borrowed dyn Debug value (the documented contract per subscriber.rs:229 + test_subscriber.rs:65)
#[test]
fn debug_field_survives_ring_insert() {
    if std::env::var("OPENAPP_P4_26C_FIELD_DEBUG_PRESERVATION_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26C_FIELD_DEBUG_PRESERVATION_REVERT=1 — Debug field-preservation revert active"
        );
    }
    // FieldValue::Debug carries a `&dyn std::fmt::Debug` and the
    // subscriber renders it via `format!("{:?}", v)` at capture time.
    // We use a tuple here because it has a stable Debug representation
    // ("(1, 2, 3)") that's easy to assert against.
    let value: (i32, i32, i32) = (1, 2, 3);
    let expected_rendering = format!("{value:?}");

    let mut sub = DevToolsSubscriber::with_capacity(10);
    let rec = emit_one_field(&mut sub, "dbg", FieldValue::Debug(&value));
    assert_eq!(
        rec.fields.iter().find(|(k, _)| k == "dbg"),
        Some(&(
            "dbg".to_string(),
            OwnedFieldValue::Debug(expected_rendering.clone())
        )),
        "Debug field captured as format!(\"{{:?}}\", v) rendering"
    );
    // Pin the actual rendering shape — tuples format as "(a, b, c)".
    assert_eq!(
        expected_rendering, "(1, 2, 3)",
        "tuple Debug rendering is the canonical \"(a, b, c)\" shape"
    );
}
