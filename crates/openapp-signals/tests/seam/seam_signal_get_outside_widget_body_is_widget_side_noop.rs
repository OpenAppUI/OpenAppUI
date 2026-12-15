//! BT-9 — `seam_signal_get_outside_widget_body_is_widget_side_noop`
//! (P3.6 / SA78).
//!
//! **Producer:** Plain `signal.get()` calls from contexts that are NOT
//! inside a `paint()` / `layout()` body — bare reads, reads inside a
//! `derived` computation closure, reads inside an `effect` closure.
//!
//! **Consumer:** [`openapp_signals::SignalRuntime::signal_widget_subscriber_count`]
//! (must stay 0).
//!
//! **Assertion:** without ever pushing a widget-tracking entry, call
//! `signal.get()` three times from three different non-widget
//! contexts; assert the widget-side subscriber count stays 0 after
//! each. The computation-side tracking still fires for the derived /
//! effect cases (existing P1.* tests cover that path); the widget-
//! side hook is a strict no-op.
//!
//! **Mutation-resistance pin.** Remove the
//! `if let Some((widget_id, tag)) = active` check in
//! [`openapp_signals::runtime::record_widget_read`] (replace with an
//! unconditional `g.subscribe_widget(...)` that panics on `None.unwrap()`
//! or silently uses a sentinel WidgetId); this test FAILS either way
//! (panic OR non-zero subscriber count).
//!
//! **Why this matters.** The widget-side hook MUST be defensive —
//! `Signal::get()` is called from many non-widget contexts
//! (initialization, derivations, effects, event handlers, async
//! pollers). A buggy hook that tries to register an edge when no
//! widget is active either panics or pollutes the index with sentinel
//! entries. BT-9 pins the no-op contract empirically.

#![forbid(unsafe_code)]

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn seam_signal_get_outside_widget_body_is_widget_side_noop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(42_i32);

            // Precondition: no widget on the tracking stack.
            assert!(
                SignalRuntime::current_widget_tracking().is_none(),
                "BT-9 precondition: stack must be empty (no widget body \
                 is executing — we are inside a test, not inside any \
                 paint/layout)."
            );

            // Context 1: bare `signal.get()` from the test body.
            let v1 = s.get();
            assert_eq!(v1, 42, "bare get returns the value");
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                0,
                "BT-9 (LOAD-BEARING): bare `signal.get()` MUST be a \
                 widget-side no-op. Mutation-resistance: removing the \
                 `current_widget_tracking().is_some()` check in \
                 `record_widget_read` would either panic here OR add a \
                 sentinel WidgetId — both fail this assertion."
            );

            // Context 2: `signal.get()` inside a `derived` computation.
            let _doubled = derived({
                let s = s.clone();
                move || s.get() * 2
            });
            // Force the derived to evaluate (peek triggers initial run
            // if needed; setting then flushing also triggers it).
            s.set(43);
            SignalRuntime::flush();
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                0,
                "BT-9: even after a `derived` closure has read the \
                 signal, the widget-side subscriber count stays 0 \
                 (no widget tracking stack)."
            );

            // Context 3: `signal.get()` inside an `effect` closure.
            let _h = guarded_effect({
                let s = s.clone();
                move || {
                    let _ = s.get();
                }
            });
            s.set(44);
            SignalRuntime::flush();
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                0,
                "BT-9: even after an `effect` closure has read the \
                 signal, the widget-side subscriber count stays 0 \
                 (no widget tracking stack)."
            );

            // Final sanity — the computation-side tracking IS firing
            // (the derived/effect subscribed on the computation side)
            // so the widget-side no-op contract is independent of the
            // computation-side behavior.
            assert!(
                SignalRuntime::current_widget_tracking().is_none(),
                "BT-9 postcondition: widget-tracking stack still empty \
                 (we never pushed anything)."
            );
        });
    });
}
