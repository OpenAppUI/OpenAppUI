//! P4.26k Sub-deliverable C — `format_event_log_line` clipboard-copy
//! line format-stability witness.
//!
//! When the user (post P4.27b clipboard wiring) selects a row in the
//! EventLog pane and presses Cmd+C, the row is serialized via
//! [`openapp_devtools::panes::format_event_log_line`]. This card pins
//! that line's exact textual shape so downstream parsers + manual
//! grep-style debugging stay stable across patch versions.
//!
//! # Pinned v0.1 shape
//!
//! `[<wall_ns>] kind=<kind> name=<name> {<k>=<v>, ...}`
//!
//! - `<wall_ns>` is decimal `u64`.
//! - `<kind>` is one of `SpanEnter`, `SpanExit`, `Event`.
//! - `<name>` is the event name verbatim.
//! - The `{...}` block always renders, even when fields are empty
//!   (then `{}`). Fields are comma-`space` separated; the value is
//!   rendered per [`OwnedFieldValue`] variant — see the impl doc
//!   `docs/build/impl/p4-26k-format-stability-export.md`.

use openapp_devtools::panes::format_event_log_line;
use openapp_trace::{OwnedFieldValue, TraceKind, TraceRecord};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26K_EVENT_LOG_LINE_TWO_FIELDS_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=format-stability-witness; mechanism=format_event_log_line clipboard-copy line for an Event with two fields matches pinned shape "[<wall_ns>] kind=Event name=<name> {k=v, k=v}" — field order matches rec.fields insertion order, U64 values render as decimal
#[test]
fn event_log_clipboard_line_for_event_with_two_fields() {
    if std::env::var("OPENAPP_P4_26K_EVENT_LOG_LINE_TWO_FIELDS_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26K_EVENT_LOG_LINE_TWO_FIELDS_REVERT=1 — \
             format_event_log_line two-fields pin revert active"
        );
    }
    let rec = TraceRecord::new(TraceKind::Event, "signal::set".to_string())
        .with_fields(vec![
            ("signal".to_string(), OwnedFieldValue::U64(42)),
            ("value".to_string(), OwnedFieldValue::I64(1)),
        ])
        .with_wall_time_ns(1_234_567_890);
    let line = format_event_log_line(&rec);
    assert_eq!(
        line,
        "[1234567890] kind=Event name=signal::set {signal=42, value=1}"
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26K_EVENT_LOG_LINE_EMPTY_FIELDS_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=format-stability-witness; mechanism=format_event_log_line clipboard-copy line for an Event with no fields renders the empty-brace block "{}" — empty fields keep the brace block stable so downstream regex anchors on " {" boundary continue to match
#[test]
fn event_log_clipboard_line_for_event_with_empty_fields_renders_empty_braces() {
    if std::env::var("OPENAPP_P4_26K_EVENT_LOG_LINE_EMPTY_FIELDS_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26K_EVENT_LOG_LINE_EMPTY_FIELDS_REVERT=1 — \
             format_event_log_line empty-fields pin revert active"
        );
    }
    let rec = TraceRecord::new(TraceKind::Event, "frame::start".to_string()).with_wall_time_ns(500);
    let line = format_event_log_line(&rec);
    assert_eq!(line, "[500] kind=Event name=frame::start {}");
}
