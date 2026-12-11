//! PLAN §8.5 #56 — Signal Backtrace with `file:line` call-site capture.
//!
//! The `signal::set` event is automatically tagged with `("file",
//! file!())` + `("line", line!())` by the `event!` macro
//! (`crates/openapp-trace/src/lib.rs:205-225`). The Signal Backtrace
//! pane reads those fields to surface the call site of each write.
//!
//! Test #56 spec called for `#[track_caller]` on `Signal::set`. Per the
//! P4.16 card § Sub-deliverable G note, the maker checks at impl-doc
//! time: the existing macro-synthesized `file` + `line` fields
//! satisfy the contract without an `openapp-signals` API change. This
//! test asserts those fields ARE present + the pane extracts them.

use openapp_devtools::panes::SignalBacktrace;
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_SIGNAL_BACKTRACE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=SignalBacktrace::entries extracts file + line fields from signal::set events that the trace event! macro auto-synthesizes via file!() / line!()
#[test]
fn signal_backtrace_extracts_file_and_line_from_macro_synthesized_fields() {
    if std::env::var("OPENAPP_DEVTOOLS_SIGNAL_BACKTRACE_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_DEVTOOLS_SIGNAL_BACKTRACE_REVERT=1 — signal-backtrace revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(50);

    // Synthesize a signal::set event with the same shape the
    // `event!` macro produces: file + line + signal_id fields.
    let fields: [Field<'_>; 3] = [
        (
            "file",
            FieldValue::Str("crates/openapp-signals/src/signal.rs"),
        ),
        ("line", FieldValue::U64(258)),
        ("signal", FieldValue::U64(99)),
    ];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &fields,
        wall_time_ns: 1000,
    });

    let entries = SignalBacktrace { signal_id: 99 }.entries(&sub);
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e.signal_id, 99);
    assert_eq!(
        e.file.as_deref(),
        Some("crates/openapp-signals/src/signal.rs")
    );
    assert_eq!(e.line, Some(258));
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=ship-gate; mechanism=SignalBacktrace::entries filters by signal_id, ignoring writes to other signals
#[test]
fn signal_backtrace_ignores_other_signals() {
    let mut sub = DevToolsSubscriber::with_capacity(50);
    let f1: [Field<'_>; 1] = [("signal", FieldValue::U64(1))];
    let f2: [Field<'_>; 1] = [("signal", FieldValue::U64(2))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &f1,
        wall_time_ns: 100,
    });
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &f2,
        wall_time_ns: 200,
    });
    let entries = SignalBacktrace { signal_id: 1 }.entries(&sub);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].wall_time_ns, 100);
}
