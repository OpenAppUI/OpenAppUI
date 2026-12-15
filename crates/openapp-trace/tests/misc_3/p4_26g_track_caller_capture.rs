//! **P4.26g sub-deliverable F — `#[track_caller]`-equivalent callsite
//! capture.**
//!
//! Per the P4.16 maker's impl-doc decision (logged in
//! `docs/build/impl/p4-16-devtools-window.md` § "Decisions made"),
//! `openapp-trace`'s emit macros do NOT use `#[track_caller]`.
//! Instead, the macro expansion auto-synthesizes two well-known
//! fields at the call site:
//!
//! - `("file", FieldValue::Str(file!()))`
//! - `("line", FieldValue::U64(line!() as u64))`
//!
//! This is functionally equivalent to `#[track_caller]` for trace
//! attribution purposes (the captured location IS the macro
//! invocation site, since `file!()` / `line!()` resolve at the
//! expansion point under correct macro hygiene). The two tests
//! below pin the contract against THIS mechanism.
//!
//! ## Bug shape this catches
//!
//! - **Refactor that moves the `file!()` / `line!()` capture
//!   into a function call.** Such a refactor would surface the
//!   trace module's source location instead of the call site.
//!   The test asserts the captured `file` field ends with this
//!   test file's name; the test asserts the captured `line`
//!   field equals the exact emit-site line number.
//! - **Refactor that drops the synthesized fields entirely.**
//!   The test asserts a "file" field is present at all.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_trace::{event, OwnedFieldValue, TestSubscriber, TraceKind};

// ─── Singleton-worker harness ───────────────────────────────────────────────

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main;

// ─── Tests ──────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_CALLSITE_FILE_LINE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L18; kind=mechanism-witness; mechanism=event! macro synthesizes (file, FieldValue::Str(file!())) + (line, FieldValue::U64(line!() as u64)) at the CALL SITE per macros.rs §"File / line capture" — `file!()`/`line!()` resolve at expansion-point under standard macro hygiene
#[test]
fn event_captures_callsite_file_and_line() {
    if std::env::var("OPENAPP_TRACE_P4_26G_CALLSITE_FILE_LINE_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_CALLSITE_FILE_LINE_REVERT=1 — callsite file/line capture revert \
             active; auto-synthesized file/line BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // Capture the source-line of the upcoming `event!` call. The literal
    // call site is 3 lines below this `line!()` reference.
    let expected_line: u64 = line!() as u64 + 3;
    let records = on_main(|| {
        let mut installed = TestSubscriber::install();
        event!("p4_26g::callsite");
        installed.subscriber_mut().drain()
    });

    let evs: Vec<_> = records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "p4_26g::callsite")
        .collect();
    assert_eq!(evs.len(), 1, "expected one callsite event, got {evs:?}");

    let file_field = evs[0]
        .fields
        .iter()
        .find(|(k, _)| k == "file")
        .expect("event must carry a 'file' field");
    match &file_field.1 {
        OwnedFieldValue::Str(s) => assert!(
            s.ends_with("p4_26g_track_caller_capture.rs"),
            "file field should end with this test file's name, got {s:?}",
        ),
        other => panic!("file field should be Str, got {other:?}"),
    }

    let line_field = evs[0]
        .fields
        .iter()
        .find(|(k, _)| k == "line")
        .expect("event must carry a 'line' field");
    match &line_field.1 {
        OwnedFieldValue::U64(n) => assert_eq!(
            *n, expected_line,
            "line field must match call-site line ({expected_line}), got {n}",
        ),
        other => panic!("line field should be U64, got {other:?}"),
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_SIGNAL_BACKTRACE_CALLSITE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L19; kind=mechanism-witness; mechanism=an event named "signal::set" emitted from a synthetic callsite carries the auto-synthesized (file, line) — signal-backtrace pane attribution depends on this hook (devtools §15.5 binding)
#[test]
fn signal_set_captures_callsite_for_signal_backtrace() {
    if std::env::var("OPENAPP_TRACE_P4_26G_SIGNAL_BACKTRACE_CALLSITE_REVERT").as_deref() == Ok("1")
    {
        panic!(
            "OPENAPP_TRACE_P4_26G_SIGNAL_BACKTRACE_CALLSITE_REVERT=1 — signal-backtrace callsite \
             revert active; signal::set attribution BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // Emit a `signal::set` event from a specific line so the devtools
    // SignalBacktrace pane has a non-trivial attribution to inspect. We
    // pin both file and line.
    let expected_line: u64 = line!() as u64 + 3;
    let records = on_main(|| {
        let mut installed = TestSubscriber::install();
        event!("signal::set", "signal" => 42_u64, "value_kind" => "u64");
        installed.subscriber_mut().drain()
    });

    let evs: Vec<_> = records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "signal::set")
        .collect();
    assert_eq!(
        evs.len(),
        1,
        "expected one 'signal::set' event, got {evs:?}",
    );

    // Verify the file ends with this test file's name.
    let file_field = evs[0]
        .fields
        .iter()
        .find(|(k, _)| k == "file")
        .expect("event must carry 'file' field");
    match &file_field.1 {
        OwnedFieldValue::Str(s) => assert!(
            s.ends_with("p4_26g_track_caller_capture.rs"),
            "file field must end with this test file's name, got {s:?}",
        ),
        other => panic!("file field should be Str, got {other:?}"),
    }

    // Verify the line number is the emit site line.
    let line_field = evs[0]
        .fields
        .iter()
        .find(|(k, _)| k == "line")
        .expect("event must carry 'line' field");
    match &line_field.1 {
        OwnedFieldValue::U64(n) => assert_eq!(
            *n, expected_line,
            "signal::set callsite line mismatch (got {n}, want {expected_line})",
        ),
        other => panic!("line field should be U64, got {other:?}"),
    }

    // Verify signal_id is present as a u64 — proves the user-supplied
    // field passes through alongside auto-synthesized ones.
    let sid = evs[0]
        .fields
        .iter()
        .find(|(k, _)| k == "signal")
        .expect("event must carry signal_id");
    match &sid.1 {
        OwnedFieldValue::U64(n) => assert_eq!(*n, 42),
        other => panic!("signal_id should be U64(42), got {other:?}"),
    }
}
