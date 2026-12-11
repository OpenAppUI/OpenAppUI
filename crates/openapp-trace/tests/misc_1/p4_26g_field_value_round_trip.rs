//! **P4.26g sub-deliverable B — `FieldValue` variant round-trip.**
//!
//! Pins that each `FieldValue` variant — `Str`, `U64`, `I64`,
//! `Bool`, `Debug` — emitted through `event!` and captured by
//! `TestSubscriber::records()` round-trips byte-for-byte through
//! the borrowed→owned conversion in `OwnedFieldValue::from_borrowed`.
//! Boundary inputs are explicitly tested: empty string, very long
//! string (>1KB), strings with embedded NULs / backslashes /
//! quotes, `u64::MAX`, `i64::MIN`, both `bool` values, and a
//! derived-Debug struct rendered via `format!("{:?}", v)`.
//!
//! ## Why per-variant coverage
//!
//! `FieldValue` is the unit of data carried on every span/event;
//! a refactor that, say, accidentally drops the embedded-NUL byte
//! when copying `Str` would silently truncate signal-id payloads
//! that happen to contain a NUL. The five tests below catch each
//! variant's round-trip property in isolation so a regression
//! surfaces as a focused failure rather than a downstream
//! cascade.
//!
//! ## Note on F64 omission
//!
//! `FieldValue::F64` exists but is omitted from this card per
//! card §"Sub-deliverable B" — the five variants enumerated
//! (Str/U64/I64/Bool/Debug) match the card spec verbatim. F64
//! coverage is folded into the existing
//! `seam_observability_outcome_trace_correlation.rs` file and is
//! not duplicated here.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_trace::{event, OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};

// ─── Singleton-worker harness ───────────────────────────────────────────────

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main;

fn first_event<'a>(records: &'a [TraceRecord], name: &str) -> &'a TraceRecord {
    records
        .iter()
        .find(|r| r.kind == TraceKind::Event && r.name == name)
        .unwrap_or_else(|| panic!("expected event '{name}' in records: {records:?}"))
}

fn field<'a>(rec: &'a TraceRecord, key: &str) -> &'a OwnedFieldValue {
    &rec.fields
        .iter()
        .find(|(k, _)| k == key)
        .unwrap_or_else(|| panic!("field '{key}' missing from {:?}", rec.fields))
        .1
}

// ─── Tests ──────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_FIELD_VALUE_STR_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=FieldValue::Str(&str) round-trips through OwnedFieldValue::Str(String) byte-for-byte under boundary inputs (empty, >1KB, embedded NUL, backslash, quote)
#[test]
fn field_value_str_round_trips_unchanged() {
    if std::env::var("OPENAPP_TRACE_P4_26G_FIELD_VALUE_STR_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_FIELD_VALUE_STR_REVERT=1 — Str round-trip revert active; \
             FieldValue::Str→OwnedFieldValue::Str byte-for-byte BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let records = on_main(|| {
        let mut installed = TestSubscriber::install();

        // Boundary 1: empty string.
        event!("str.empty", "v" => "");
        // Boundary 2: simple ascii.
        event!("str.plain", "v" => "hello world");
        // Boundary 3: quoted + backslash sequences. Use string literal
        // with escapes to make the emitted byte sequence explicit.
        event!("str.quotes", "v" => "value with spaces and \"quotes\" and \\ bs");
        // Boundary 4: embedded NUL byte (Rust &str is UTF-8 NUL-tolerant).
        event!("str.nul", "v" => "before\0after");
        // Boundary 5: >1KB string. Use a 2048-byte payload of a known
        // repeating pattern. Emit as a `&str`.
        let long: String = "ABCDEFGH".repeat(256); // 2048 bytes
        let long_for_assert = long.clone();
        event!("str.long", "v" => long.as_str());

        (installed.subscriber_mut().drain(), long_for_assert)
    });
    let (records, expected_long) = records;

    let cases: &[(&str, &str)] = &[
        ("str.empty", ""),
        ("str.plain", "hello world"),
        ("str.quotes", "value with spaces and \"quotes\" and \\ bs"),
        ("str.nul", "before\0after"),
    ];
    for (name, want) in cases {
        let rec = first_event(&records, name);
        match field(rec, "v") {
            OwnedFieldValue::Str(got) => assert_eq!(
                got, want,
                "Str round-trip mismatch on '{name}': got {got:?}, want {want:?}",
            ),
            other => panic!("expected Str variant for '{name}', got {other:?}"),
        }
    }

    // Long string boundary — separate assertion path since `expected_long`
    // is dynamically constructed.
    let rec = first_event(&records, "str.long");
    match field(rec, "v") {
        OwnedFieldValue::Str(got) => {
            assert_eq!(
                got.len(),
                2048,
                "long-string boundary: expected 2048-byte payload, got {} bytes",
                got.len()
            );
            assert_eq!(
                got,
                &expected_long,
                "long-string boundary content mismatch (first 32 bytes: got={:?} want={:?})",
                &got[..32.min(got.len())],
                &expected_long[..32]
            );
        }
        other => panic!("expected Str variant for 'str.long', got {other:?}"),
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_FIELD_VALUE_U64_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=mechanism-witness; mechanism=FieldValue::U64(u64) round-trips through OwnedFieldValue::U64(u64) at boundary inputs (0, 1, u64::MAX) — the From<u64> impl + from_borrowed copy preserve every bit
#[test]
fn field_value_u64_round_trips_unchanged() {
    if std::env::var("OPENAPP_TRACE_P4_26G_FIELD_VALUE_U64_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_FIELD_VALUE_U64_REVERT=1 — U64 round-trip revert active; \
             FieldValue::U64→OwnedFieldValue::U64 bit-preservation BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let records = on_main(|| {
        let mut installed = TestSubscriber::install();
        event!("u64.zero", "v" => 0_u64);
        event!("u64.one", "v" => 1_u64);
        event!("u64.max", "v" => u64::MAX);
        installed.subscriber_mut().drain()
    });

    let cases: &[(&str, u64)] = &[("u64.zero", 0), ("u64.one", 1), ("u64.max", u64::MAX)];
    for (name, want) in cases {
        let rec = first_event(&records, name);
        match field(rec, "v") {
            OwnedFieldValue::U64(got) => assert_eq!(
                *got, *want,
                "U64 round-trip mismatch on '{name}': got {got}, want {want}",
            ),
            other => panic!("expected U64 variant for '{name}', got {other:?}"),
        }
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_FIELD_VALUE_I64_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=mechanism-witness; mechanism=FieldValue::I64(i64) round-trips through OwnedFieldValue::I64(i64) at boundary inputs (i64::MIN, -1, 0, i64::MAX) — the From<i64> impl + from_borrowed copy preserve sign + every bit
#[test]
fn field_value_i64_round_trips_unchanged() {
    if std::env::var("OPENAPP_TRACE_P4_26G_FIELD_VALUE_I64_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_FIELD_VALUE_I64_REVERT=1 — I64 round-trip revert active; \
             FieldValue::I64→OwnedFieldValue::I64 bit-preservation BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let records = on_main(|| {
        let mut installed = TestSubscriber::install();
        event!("i64.min", "v" => i64::MIN);
        event!("i64.neg_one", "v" => -1_i64);
        event!("i64.zero", "v" => 0_i64);
        event!("i64.max", "v" => i64::MAX);
        installed.subscriber_mut().drain()
    });

    let cases: &[(&str, i64)] = &[
        ("i64.min", i64::MIN),
        ("i64.neg_one", -1),
        ("i64.zero", 0),
        ("i64.max", i64::MAX),
    ];
    for (name, want) in cases {
        let rec = first_event(&records, name);
        match field(rec, "v") {
            OwnedFieldValue::I64(got) => assert_eq!(
                *got, *want,
                "I64 round-trip mismatch on '{name}': got {got}, want {want}",
            ),
            other => panic!("expected I64 variant for '{name}', got {other:?}"),
        }
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_FIELD_VALUE_BOOL_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L7; kind=mechanism-witness; mechanism=FieldValue::Bool(bool) round-trips through OwnedFieldValue::Bool(bool) for BOTH variants (true, false) — neither is silently coerced to the other
#[test]
fn field_value_bool_round_trips_unchanged() {
    if std::env::var("OPENAPP_TRACE_P4_26G_FIELD_VALUE_BOOL_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_FIELD_VALUE_BOOL_REVERT=1 — Bool round-trip revert active; \
             FieldValue::Bool→OwnedFieldValue::Bool BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let records = on_main(|| {
        let mut installed = TestSubscriber::install();
        event!("bool.t", "v" => true);
        event!("bool.f", "v" => false);
        installed.subscriber_mut().drain()
    });

    let cases: &[(&str, bool)] = &[("bool.t", true), ("bool.f", false)];
    for (name, want) in cases {
        let rec = first_event(&records, name);
        match field(rec, "v") {
            OwnedFieldValue::Bool(got) => assert_eq!(
                *got, *want,
                "Bool round-trip mismatch on '{name}': got {got}, want {want}",
            ),
            other => panic!("expected Bool variant for '{name}', got {other:?}"),
        }
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_FIELD_VALUE_DEBUG_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=FieldValue::Debug(&dyn Debug) lands as OwnedFieldValue::Debug(String) carrying the exact format!("{:?}", v) rendering of a derive-Debug struct
#[test]
fn field_value_debug_round_trips_unchanged() {
    if std::env::var("OPENAPP_TRACE_P4_26G_FIELD_VALUE_DEBUG_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_FIELD_VALUE_DEBUG_REVERT=1 — Debug round-trip revert active; \
             FieldValue::Debug→OwnedFieldValue::Debug(format!(\"{{:?}}\", v)) BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // A derived-Debug struct whose `{:?}` output we know precisely.
    #[derive(Debug)]
    #[allow(dead_code)]
    struct Sample {
        x: i32,
        label: &'static str,
    }
    // Note: emitter must hold &dyn Debug; FieldValue::Debug expects a
    // reference. We construct the value, take a &dyn Debug, and emit by
    // wrapping in FieldValue::Debug explicitly (since `From<T>` for
    // Debug variant is not blanket-impled in field.rs).
    let s = Sample {
        x: -7,
        label: "lbl",
    };
    let expected_render = format!("{s:?}");

    let records = on_main(move || {
        let mut installed = TestSubscriber::install();
        // The event! macro routes the user expression through `FieldValue::from`,
        // and `Sample` does not have a `From<Sample> for FieldValue`. We
        // emit through the Subscriber trait directly by building a Trace
        // value carrying FieldValue::Debug.
        use openapp_trace::{Field, FieldValue, Subscriber, Trace};
        let s_local = Sample {
            x: -7,
            label: "lbl",
        };
        // Dispatch through the global slot the same way `event!` does. We
        // can't reuse `event!` for `Debug` because the macro routes through
        // `FieldValue::from(...)` which has no `From<Sample>`. Hand-build
        // the borrow-form Trace::Event instead.
        let fields: [Field<'_>; 1] = [("v", FieldValue::Debug(&s_local))];
        openapp_trace::__dispatch(Trace::Event {
            name: "debug.sample",
            parent: None,
            fields: &fields,
            wall_time_ns: openapp_trace::__now_ns(),
        });
        // also exercise that the macro IS callable for the auto-derived
        // path: pass a simple Debug value via the explicit-FieldValue route
        // (`{:?}` of `()` is `()`).
        let unit_local = ();
        let fields_unit: [Field<'_>; 1] = [("v", FieldValue::Debug(&unit_local))];
        openapp_trace::__dispatch(Trace::Event {
            name: "debug.unit",
            parent: None,
            fields: &fields_unit,
            wall_time_ns: openapp_trace::__now_ns(),
        });
        // Silence the unused-Subscriber warning by referencing the trait.
        let _ = std::any::TypeId::of::<dyn Subscriber>;
        installed.subscriber_mut().drain()
    });

    // First case: Sample {-7, "lbl"}
    let rec = first_event(&records, "debug.sample");
    match field(rec, "v") {
        OwnedFieldValue::Debug(got) => assert_eq!(
            got, &expected_render,
            "Debug round-trip mismatch on 'debug.sample': got {got:?}, want {expected_render:?}",
        ),
        other => panic!("expected Debug variant for 'debug.sample', got {other:?}"),
    }

    // Second case: unit -> "()".
    let rec = first_event(&records, "debug.unit");
    match field(rec, "v") {
        OwnedFieldValue::Debug(got) => assert_eq!(
            got, "()",
            "Debug round-trip mismatch on 'debug.unit': got {got:?}, want \"()\"",
        ),
        other => panic!("expected Debug variant for 'debug.unit', got {other:?}"),
    }
}
