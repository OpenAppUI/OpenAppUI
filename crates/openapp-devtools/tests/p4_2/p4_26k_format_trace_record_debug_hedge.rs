//! P4.26k Sub-deliverable D — `TraceRecord` Debug stability HEDGE.
//!
//! Per card P4.26k binding contract #3 (Display ↔ Debug separation):
//! `Display` impls are pinned user-facing format; `Debug` impls are
//! best-effort developer output and **NOT** pinned. This test exists
//! to make the hedge **explicit + visible**: it asserts only that
//! `Debug` renders SOMETHING non-empty so the impl can't silently
//! degrade to `""`, but it INTENTIONALLY does not pin the exact
//! `Debug` format.
//!
//! # Why a hedge test rather than no test
//!
//! Without this file, a reader of the P4.26k card might believe
//! `TraceRecord` Debug is intentionally pinned (since the rest of
//! P4.26k pins formats). The hedge test makes the choice load-bearing
//! and machine-checked: Debug is unstable; future patches may freely
//! reformat it; only the non-empty contract is binding.
//!
//! See `docs/build/impl/p4-26k-format-stability-export.md` § Debug
//! hedge for the rationale.

use openapp_trace::{OwnedFieldValue, TraceKind, TraceRecord};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26K_TRACE_RECORD_DEBUG_HEDGE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=format-stability-witness; mechanism=TraceRecord Debug impl renders a non-empty string — intentionally does NOT pin the Debug format (per P4.26k binding contract #3 Display ↔ Debug separation); test enforces the hedge so future patches cannot silently reduce Debug to ""
#[test]
fn trace_record_debug_renders_non_empty_string_no_format_pin() {
    if std::env::var("OPENAPP_P4_26K_TRACE_RECORD_DEBUG_HEDGE_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26K_TRACE_RECORD_DEBUG_HEDGE_REVERT=1 — \
             TraceRecord Debug non-empty hedge revert active"
        );
    }
    let rec = TraceRecord::new(TraceKind::Event, "signal::set".to_string())
        .with_fields(vec![("signal".to_string(), OwnedFieldValue::U64(42))])
        .with_wall_time_ns(1_000_000);
    let dbg = format!("{rec:?}");
    assert!(
        !dbg.is_empty(),
        "TraceRecord Debug must render a non-empty string \
         (the hedge: format itself is not pinned; only non-emptiness is)"
    );
    // INTENTIONALLY no `assert_eq!(dbg, ...)` here — the Debug shape
    // is unstable per P4.26k binding contract #3. Adding a format
    // pin here would be a card-scope violation and should be a
    // follow-on card with a documented v0.1 → v0.2 migration.
}
