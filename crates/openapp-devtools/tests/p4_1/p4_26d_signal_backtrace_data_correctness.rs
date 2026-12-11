//! P4.26d Sub-deliverable C — `SignalBacktrace` exhaustive
//! data-correctness.
//!
//! Field-precise assertions on every `SignalBacktrace::entries(&sub)`
//! return value. Pins:
//! 1. `file` + `line` field extraction from the macro-synthesized
//!    `("file", str)` + `("line", u64)` shape (the `event!` macro
//!    auto-tags every emission).
//! 2. Filtering by `signal_id` — writes to other signals are absent.
//! 3. Boundary values: `signal_id = 0` (the default scope's first
//!    `Signal::new()` allocation) and `signal_id = u64::MAX`.
//! 4. Empty result when the queried signal_id was never written.

use openapp_devtools::panes::SignalBacktrace;
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_BACKTRACE_FILE_LINE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=SignalBacktrace::entries reads the macro-synthesized file + line fields and returns SignalBacktraceEntry with file and line populated to the exact recorded values
#[test]
fn extracts_file_and_line_from_macro_synthesized_fields() {
    if std::env::var("OPENAPP_P4_26D_BACKTRACE_FILE_LINE_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_BACKTRACE_FILE_LINE_REVERT=1 — backtrace file/line revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(50);
    let fields: [Field<'_>; 3] = [
        ("file", FieldValue::Str("test.rs")),
        ("line", FieldValue::U64(42)),
        ("signal", FieldValue::U64(7)),
    ];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &fields,
        wall_time_ns: 1000,
    });
    let entries = SignalBacktrace { signal_id: 7 }.entries(&sub);
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e.signal_id, 7);
    assert_eq!(e.file.as_deref(), Some("test.rs"));
    assert_eq!(e.line, Some(42));
    assert_eq!(e.wall_time_ns, 1000);
    assert_eq!(e.parent, None);
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_BACKTRACE_FILTER_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=SignalBacktrace::entries filters by self.signal_id exclusively — writes to other signal_ids never appear in the returned entries vector
#[test]
fn filters_by_signal_id_exclusively() {
    if std::env::var("OPENAPP_P4_26D_BACKTRACE_FILTER_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_BACKTRACE_FILTER_REVERT=1 — backtrace filter revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(50);
    // 3 writes to signal_id=0, 2 writes to signal_id=1.
    let f0: [Field<'_>; 3] = [
        ("file", FieldValue::Str("a.rs")),
        ("line", FieldValue::U64(10)),
        ("signal", FieldValue::U64(0)),
    ];
    let f0b: [Field<'_>; 3] = [
        ("file", FieldValue::Str("a.rs")),
        ("line", FieldValue::U64(20)),
        ("signal", FieldValue::U64(0)),
    ];
    let f0c: [Field<'_>; 3] = [
        ("file", FieldValue::Str("a.rs")),
        ("line", FieldValue::U64(30)),
        ("signal", FieldValue::U64(0)),
    ];
    let f1: [Field<'_>; 3] = [
        ("file", FieldValue::Str("b.rs")),
        ("line", FieldValue::U64(40)),
        ("signal", FieldValue::U64(1)),
    ];
    let f1b: [Field<'_>; 3] = [
        ("file", FieldValue::Str("b.rs")),
        ("line", FieldValue::U64(50)),
        ("signal", FieldValue::U64(1)),
    ];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &f0,
        wall_time_ns: 100,
    });
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &f1,
        wall_time_ns: 200,
    });
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &f0b,
        wall_time_ns: 300,
    });
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &f1b,
        wall_time_ns: 400,
    });
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &f0c,
        wall_time_ns: 500,
    });
    let entries_0 = SignalBacktrace { signal_id: 0 }.entries(&sub);
    assert_eq!(entries_0.len(), 3, "exactly 3 writes to signal_id=0");
    // Field-precise: in insertion order, lines 10, 20, 30 (skipping the
    // signal_id=1 writes); wall_time_ns matches.
    assert_eq!(entries_0[0].line, Some(10));
    assert_eq!(entries_0[0].wall_time_ns, 100);
    assert_eq!(entries_0[0].file.as_deref(), Some("a.rs"));
    assert_eq!(entries_0[1].line, Some(20));
    assert_eq!(entries_0[1].wall_time_ns, 300);
    assert_eq!(entries_0[2].line, Some(30));
    assert_eq!(entries_0[2].wall_time_ns, 500);
    // None of signal_id=1's writes leak in.
    assert!(entries_0.iter().all(|e| e.signal_id == 0));
    // And the reverse: querying signal_id=1 returns the 2 writes.
    let entries_1 = SignalBacktrace { signal_id: 1 }.entries(&sub);
    assert_eq!(entries_1.len(), 2);
    assert_eq!(entries_1[0].line, Some(40));
    assert_eq!(entries_1[1].line, Some(50));
    assert!(entries_1.iter().all(|e| e.signal_id == 1));
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_BACKTRACE_ID_ZERO_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=SignalBacktrace::entries correctly captures signal_id=0 (the default scope's first Signal::new() allocation) — the field extractor does not collapse 0 to None
#[test]
fn signal_id_zero_captured_correctly() {
    if std::env::var("OPENAPP_P4_26D_BACKTRACE_ID_ZERO_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_BACKTRACE_ID_ZERO_REVERT=1 — backtrace id=0 revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(50);
    let fields: [Field<'_>; 3] = [
        ("file", FieldValue::Str("zero.rs")),
        ("line", FieldValue::U64(1)),
        ("signal", FieldValue::U64(0)),
    ];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &fields,
        wall_time_ns: 12345,
    });
    let entries = SignalBacktrace { signal_id: 0 }.entries(&sub);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].signal_id, 0);
    assert_eq!(entries[0].file.as_deref(), Some("zero.rs"));
    assert_eq!(entries[0].line, Some(1));
    assert_eq!(entries[0].wall_time_ns, 12345);
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_BACKTRACE_ID_MAX_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=SignalBacktrace::entries correctly captures the u64::MAX boundary signal_id value
#[test]
fn signal_id_u64_max_captured_correctly() {
    if std::env::var("OPENAPP_P4_26D_BACKTRACE_ID_MAX_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_BACKTRACE_ID_MAX_REVERT=1 — backtrace u64::MAX revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(50);
    let fields: [Field<'_>; 3] = [
        ("file", FieldValue::Str("max.rs")),
        ("line", FieldValue::U64(u64::MAX)),
        ("signal", FieldValue::U64(u64::MAX)),
    ];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &fields,
        wall_time_ns: u64::MAX,
    });
    let entries = SignalBacktrace {
        signal_id: u64::MAX,
    }
    .entries(&sub);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].signal_id, u64::MAX);
    assert_eq!(entries[0].file.as_deref(), Some("max.rs"));
    assert_eq!(entries[0].line, Some(u64::MAX));
    assert_eq!(entries[0].wall_time_ns, u64::MAX);
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_BACKTRACE_EMPTY_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=SignalBacktrace::entries returns an empty Vec when querying a signal_id that was never written, even if writes to other signal_ids exist
#[test]
fn empty_result_when_signal_never_written() {
    if std::env::var("OPENAPP_P4_26D_BACKTRACE_EMPTY_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_BACKTRACE_EMPTY_REVERT=1 — backtrace empty-result revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(50);
    // Write only to signal_id 5 and 6.
    let f5: [Field<'_>; 3] = [
        ("file", FieldValue::Str("x.rs")),
        ("line", FieldValue::U64(1)),
        ("signal", FieldValue::U64(5)),
    ];
    let f6: [Field<'_>; 3] = [
        ("file", FieldValue::Str("x.rs")),
        ("line", FieldValue::U64(2)),
        ("signal", FieldValue::U64(6)),
    ];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &f5,
        wall_time_ns: 10,
    });
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &f6,
        wall_time_ns: 20,
    });
    // Query for signal_id=999 (never written).
    let entries = SignalBacktrace { signal_id: 999 }.entries(&sub);
    assert_eq!(entries.len(), 0);
    assert!(entries.is_empty(), "no writes to signal_id=999 → empty Vec");
}
