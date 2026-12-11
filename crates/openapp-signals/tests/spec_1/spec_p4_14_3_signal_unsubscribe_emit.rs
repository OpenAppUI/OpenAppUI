//! SPEC — P4.14.3 §15.3:6137 `signal::unsubscribe` emit (D2 close).
//!
//! **What this pins.** `SignalRuntime::unregister_widget` (reached through
//! the P1.12 slotmap drop-handler trampoline
//! `SignalRuntime::unregister_widget_subscriptions`) emits a
//! `signal::unsubscribe` **event** with `signal` (u64) + `widget` (u64)
//! fields, **per signal-side removal** — exactly one emit per
//! `(widget, signal)` pair actually removed from a signal's
//! `widget_subscribers` index, NOT one per widget-side `(SignalKey,
//! FieldTag)` edge.
//!
//! **Band-aid-immunity (AP#15/AP#18).** The observable is the genuine
//! downstream trace stream: a real `openapp_trace::Subscriber` installed
//! via `set_subscriber` records every `Trace::Event` named
//! `signal::unsubscribe` together with its `signal`/`widget` field values
//! (copied out of the borrowed field slice at capture time). No
//! return-value / trace-string proxy — the assertion reads the dispatched
//! `Trace::Event`s a real subscriber saw.
//!
//! **The decisive case (deliverable 1, council-pinned).** A widget that
//! read the SAME signal from BOTH `paint()` and `layout()` carries two
//! widget-side edges `(S, PaintOnly)` + `(S, LayoutAffecting)` but appears
//! at most ONCE on `S.widget_subscribers`. A naive per-edge emit
//! double-fires; the per-pair contract requires exactly ONE
//! `signal::unsubscribe` for that signal. The mutation that drops the
//! "did the retain actually remove anything?" guard (emit unconditionally
//! inside the loop) makes `two_field_tag_edges_emit_once` see TWO emits and
//! turns it red.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.
//! The trace-subscriber slot is process-global; we install at the top of
//! each test body and clear before returning so neighbours in this binary
//! are unaffected.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::mpsc;

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_trace::{clear_subscriber, set_subscriber, FieldValue, Subscriber, Trace};

use openapp_test_worker::on_main;

/// A recorded `signal::unsubscribe` event: the `(signal, widget)` field
/// values, copied out at capture time (the borrowed slice does not outlive
/// the dispatch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Unsub {
    signal: u64,
    widget: u64,
}

/// Records every `Trace::Event` named `signal::unsubscribe` into a
/// per-test mpsc channel.
///
/// `set_subscriber` requires `Send`; an `mpsc::Sender<Unsub>` is `Send`
/// (the recorder is only ever invoked on the singleton worker thread, but
/// the trait bound demands `Send` regardless), so the channel is the
/// `unsafe`-free way to hand the captured events back to the test body.
struct ChannelRecorder {
    tx: mpsc::Sender<Unsub>,
}

impl Subscriber for ChannelRecorder {
    fn on_trace(&mut self, trace: Trace<'_>) {
        if let Trace::Event { name, fields, .. } = trace {
            if name == "signal::unsubscribe" {
                let mut signal = None;
                let mut widget = None;
                for (k, v) in fields {
                    match (*k, v) {
                        ("signal", FieldValue::U64(n)) => signal = Some(*n),
                        ("widget", FieldValue::U64(n)) => widget = Some(*n),
                        _ => {}
                    }
                }
                if let (Some(signal), Some(widget)) = (signal, widget) {
                    // Best-effort: the receiver is alive for the test's
                    // duration; ignore send errors after teardown.
                    let _ = self.tx.send(Unsub { signal, widget });
                }
            }
        }
    }
}

fn fake_widget(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
}

/// Run `body` with a fresh `signal::unsubscribe` recorder installed, then
/// clear the subscriber and return the recorded events in dispatch order.
fn with_unsub_recorder<F: FnOnce()>(body: F) -> Vec<Unsub> {
    let (tx, rx) = mpsc::channel::<Unsub>();
    let _prev = set_subscriber(Box::new(ChannelRecorder { tx }));
    body();
    let _ = clear_subscriber();
    let mut out = Vec::new();
    while let Ok(u) = rx.try_recv() {
        out.push(u);
    }
    out
}

/// One widget, one signal, one edge → exactly ONE `signal::unsubscribe`
/// carrying that signal's u64 + the widget's raw u64.
#[test]
fn single_edge_emits_one_unsubscribe_with_correct_fields() {
    let (got, sig_u64, widget_u64) = on_main(|| {
        let scope = SignalScope::new();
        let mut sig_u64 = 0u64;
        let widget = fake_widget(0xA11CE);
        let widget_u64 = widget.raw().get();

        let got = scope.run(|| {
            let s = Signal::new(0_i32);
            sig_u64 = s.id_for_test_support();
            with_unsub_recorder(|| {
                SignalRuntime::subscribe_widget(widget, &s, FieldTag::PaintOnly);
                // The P1.12 drop-handler path:
                SignalRuntime::unregister_widget_subscriptions(None, widget);
            })
        });
        (got, sig_u64, widget_u64)
    });

    assert_eq!(
        got.len(),
        1,
        "exactly ONE signal::unsubscribe must fire for a single \
         (widget, signal) edge; got {got:?}"
    );
    assert_eq!(
        got[0],
        Unsub {
            signal: sig_u64,
            widget: widget_u64
        },
        "the emit MUST carry the signal's opaque u64 and the widget's raw \
         u64 (§15.3:6137 fields); got {:?}",
        got[0]
    );
}

/// **Decisive (deliverable 1).** A widget with BOTH FieldTag edges on the
/// SAME signal emits EXACTLY ONE `signal::unsubscribe` — per signal-side
/// removal, not per widget-side edge. The naive per-edge emit double-fires
/// and turns this red.
#[test]
fn two_field_tag_edges_emit_once() {
    let (got, sig_u64, widget_u64) = on_main(|| {
        let scope = SignalScope::new();
        let mut sig_u64 = 0u64;
        let widget = fake_widget(0xB0B);
        let widget_u64 = widget.raw().get();

        let got = scope.run(|| {
            let s = Signal::new(0_i32);
            sig_u64 = s.id_for_test_support();
            with_unsub_recorder(|| {
                // Same signal, two distinct FieldTags (paint + layout).
                SignalRuntime::subscribe_widget(widget, &s, FieldTag::PaintOnly);
                SignalRuntime::subscribe_widget(widget, &s, FieldTag::LayoutAffecting);
                SignalRuntime::unregister_widget_subscriptions(None, widget);
            })
        });
        (got, sig_u64, widget_u64)
    });

    assert_eq!(
        got.len(),
        1,
        "LOAD-BEARING (per-pair semantics): a widget with TWO FieldTag \
         edges on ONE signal must emit EXACTLY ONE signal::unsubscribe \
         (the signal-side widget_subscribers list removed the widget once). \
         A per-edge emit double-fires → 2. Got {got:?}"
    );
    assert_eq!(
        got[0],
        Unsub {
            signal: sig_u64,
            widget: widget_u64
        }
    );
}

/// Two distinct signals, one widget on each → two `signal::unsubscribe`
/// events, one per signal-side removal, with the correct distinct signal
/// keys.
#[test]
fn two_signals_emit_two_unsubscribes() {
    let (got, sa, sb, widget_u64) = on_main(|| {
        let scope = SignalScope::new();
        let mut sa = 0u64;
        let mut sb = 0u64;
        let widget = fake_widget(0xF00D);
        let widget_u64 = widget.raw().get();

        let got = scope.run(|| {
            let s_a = Signal::new(0_i32);
            let s_b = Signal::new("b".to_string());
            sa = s_a.id_for_test_support();
            sb = s_b.id_for_test_support();
            with_unsub_recorder(|| {
                SignalRuntime::subscribe_widget(widget, &s_a, FieldTag::LayoutAffecting);
                SignalRuntime::subscribe_widget(widget, &s_b, FieldTag::PaintOnly);
                SignalRuntime::unregister_widget_subscriptions(None, widget);
            })
        });
        (got, sa, sb, widget_u64)
    });

    assert_eq!(
        got.len(),
        2,
        "two distinct signals each get one signal-side removal → two \
         signal::unsubscribe events; got {got:?}"
    );
    let mut signals: Vec<u64> = got.iter().map(|u| u.signal).collect();
    signals.sort_unstable();
    let mut want = [sa, sb];
    want.sort_unstable();
    assert_eq!(
        signals, want,
        "the two emits must carry the two signal keys"
    );
    assert!(
        got.iter().all(|u| u.widget == widget_u64),
        "both emits carry the same widget raw u64"
    );
}

/// Unregistering an unknown widget removes nothing → emits nothing.
#[test]
fn unknown_widget_emits_nothing() {
    let got = on_main(|| {
        with_unsub_recorder(|| {
            SignalRuntime::unregister_widget_subscriptions(None, fake_widget(0xDEAD));
        })
    });
    assert!(
        got.is_empty(),
        "no signal-side removal happened (unknown widget) → no \
         signal::unsubscribe; got {got:?}"
    );
}
