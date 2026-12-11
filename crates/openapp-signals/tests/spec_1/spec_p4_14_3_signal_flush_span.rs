//! SPEC — P4.14.3 §15.3:6138 `signal::flush` span + companion counts event.
//!
//! **What this pins.** Each `SignalRuntime::flush()` call emits EXACTLY ONE
//! `signal::flush` **span** (one `SpanEnter` + one matching `SpanExit`),
//! and EXACTLY ONE companion **event** (`signal::flush.counts`) carrying
//! the `n_signals` / `n_subscribers` (u64) totals, **parented inside that
//! span** (the event's `parent` == the span's `SpanEnter` id).
//!
//! **Why a companion event, not at-entry span fields (council option a).**
//! Span fields ride `SpanEnter` only and `span_exit!` cannot carry fields,
//! but the totals are not knowable until `flush_graph` returns (rounds-2+
//! dirty work never escapes the function). So the counts ride a single
//! companion event emitted INSIDE the span, after `flush_graph` returns and
//! before `span_exit!`. `span_enter!` pushes the parent stack, so the
//! companion event parents under the flush span.
//!
//! **Band-aid-immunity (AP#15/AP#18).** The observable is the genuine
//! dispatched trace stream a real `openapp_trace::Subscriber` saw:
//! `SpanEnter`/`SpanExit` ids + the companion `Event`'s parent + field
//! values, all copied out at capture time. The counts assertions check real
//! drained-signal / notified-subscriber totals against a hand-constructed
//! graph, not a "plausible non-zero" proxy — a mutation that drops the
//! round-2 re-drain accumulation, or that emits the event OUTSIDE the span,
//! turns the relevant test red.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::sync::mpsc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};
use openapp_trace::{clear_subscriber, set_subscriber, FieldValue, SpanId, Subscriber, Trace};

use openapp_test_worker::on_main;

/// A flattened record of the trace events relevant to this witness.
#[derive(Debug, Clone)]
enum Rec {
    FlushEnter {
        id: u64,
    },
    FlushExit {
        id: u64,
    },
    Counts {
        parent: Option<u64>,
        n_signals: u64,
        n_subscribers: u64,
    },
}

struct FlushRecorder {
    tx: mpsc::Sender<Rec>,
}

fn parent_u64(p: Option<SpanId>) -> Option<u64> {
    p.map(|s| s.as_u64())
}

impl Subscriber for FlushRecorder {
    fn on_trace(&mut self, trace: Trace<'_>) {
        match trace {
            Trace::SpanEnter {
                id,
                name: "signal::flush",
                ..
            } => {
                let _ = self.tx.send(Rec::FlushEnter { id: id.as_u64() });
            }
            Trace::SpanExit { id, .. } => {
                // We can't read the name on exit, so record every exit id;
                // the assertions match it against the recorded enter id.
                let _ = self.tx.send(Rec::FlushExit { id: id.as_u64() });
            }
            Trace::Event {
                name: "signal::flush.counts",
                parent,
                fields,
                ..
            } => {
                let mut n_signals = None;
                let mut n_subscribers = None;
                for (k, v) in fields {
                    match (*k, v) {
                        ("n_signals", FieldValue::U64(n)) => n_signals = Some(*n),
                        ("n_subscribers", FieldValue::U64(n)) => n_subscribers = Some(*n),
                        _ => {}
                    }
                }
                let _ = self.tx.send(Rec::Counts {
                    parent: parent_u64(parent),
                    n_signals: n_signals.unwrap_or(u64::MAX),
                    n_subscribers: n_subscribers.unwrap_or(u64::MAX),
                });
            }
            _ => {}
        }
    }
}

/// Captured, filtered view of one recording session.
struct Captured {
    enters: Vec<u64>,
    exits: Vec<u64>,
    counts: Vec<(Option<u64>, u64, u64)>,
}

fn with_flush_recorder<F: FnOnce()>(body: F) -> Captured {
    let (tx, rx) = mpsc::channel::<Rec>();
    let _prev = set_subscriber(Box::new(FlushRecorder { tx }));
    body();
    let _ = clear_subscriber();
    let mut enters = Vec::new();
    let mut exits = Vec::new();
    let mut counts = Vec::new();
    while let Ok(r) = rx.try_recv() {
        match r {
            Rec::FlushEnter { id } => enters.push(id),
            Rec::FlushExit { id } => exits.push(id),
            Rec::Counts {
                parent,
                n_signals,
                n_subscribers,
            } => counts.push((parent, n_signals, n_subscribers)),
        }
    }
    Captured {
        enters,
        exits,
        counts,
    }
}

/// Exactly one `signal::flush` span + one companion counts event parented
/// inside it, per flush call. The counts are exact for a single source →
/// single derived → single effect chain.
#[test]
fn one_span_one_companion_event_parented_inside() {
    let cap = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);
            // `Signal<T>` is `Copy`, so the `move` closure copies `s` and the
            // outer `s` stays usable for `s.set(7)` below.
            let d = derived({
                let s = s.clone();
                move || s.get() + 1
            });
            let _e = guarded_effect(move || {
                let _ = d.get();
            });
            // Drain the registration-time dirtiness with an un-recorded
            // flush so the recorded flush below is a clean single write.
            SignalRuntime::flush();

            with_flush_recorder(|| {
                s.set(7);
                SignalRuntime::flush();
            })
        })
    });

    assert_eq!(
        cap.enters.len(),
        1,
        "exactly ONE signal::flush SpanEnter per flush() call; enters={:?}",
        cap.enters
    );
    let flush_id = cap.enters[0];
    assert!(
        cap.exits.contains(&flush_id),
        "the signal::flush span MUST be closed with a matching SpanExit \
         (id {flush_id}); exits={:?}",
        cap.exits
    );
    assert_eq!(
        cap.counts.len(),
        1,
        "EXACTLY ONE companion counts event per flush() call; counts={:?}",
        cap.counts
    );
    let (parent, n_signals, n_subscribers) = cap.counts[0];
    assert_eq!(
        parent,
        Some(flush_id),
        "the companion counts event MUST be parented INSIDE the \
         signal::flush span (parent == the span's SpanEnter id). \
         got parent={parent:?}, flush span id={flush_id}"
    );
    // One source write (`s`) drained in round 1; the derived's write to its
    // output signal `d` re-drains in round 2 → n_signals counts both.
    assert_eq!(
        n_signals, 2,
        "n_signals: source `s` (round 1) + derived output `d` (round 2) \
         both drained → 2. A mutation that drops the round-2 re-drain \
         accumulation reads 1. got {n_signals}"
    );
    // `s` has one computation subscriber (the derived); `d`'s output has one
    // computation subscriber (the effect) → 2 notified subscribers total.
    assert_eq!(
        n_subscribers, 2,
        "n_subscribers: `s`→derived (1) + `d`→effect (1) = 2. got {n_subscribers}"
    );
}

/// A standalone flush with no dirty work still emits exactly one span + one
/// companion event, with zero counts (the idempotent-flush case).
#[test]
fn empty_flush_still_emits_span_and_zero_counts() {
    let cap = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Nothing dirty.
            SignalRuntime::flush();
            with_flush_recorder(|| {
                SignalRuntime::flush();
            })
        })
    });

    assert_eq!(cap.enters.len(), 1, "one span even on an empty flush");
    assert!(cap.exits.contains(&cap.enters[0]), "span is closed");
    assert_eq!(
        cap.counts.len(),
        1,
        "one companion event even on an empty flush"
    );
    let (parent, n_signals, n_subscribers) = cap.counts[0];
    assert_eq!(
        parent,
        Some(cap.enters[0]),
        "companion parented inside the span"
    );
    assert_eq!(n_signals, 0, "no signals drained on an empty flush");
    assert_eq!(
        n_subscribers, 0,
        "no subscribers notified on an empty flush"
    );
}

/// Two flush calls → two spans + two companion events, each event parented
/// under its OWN flush span (no cross-parenting).
#[test]
fn two_flush_calls_two_spans_two_events() {
    let cap = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);
            SignalRuntime::flush();
            with_flush_recorder(|| {
                s.set(1);
                SignalRuntime::flush();
                s.set(2);
                SignalRuntime::flush();
            })
        })
    });

    assert_eq!(cap.enters.len(), 2, "two flush() calls → two spans");
    assert_eq!(
        cap.counts.len(),
        2,
        "two flush() calls → two companion events"
    );
    // Each companion event's parent is one of the two flush spans, and the
    // two events are parented under DISTINCT spans (the parent-stack pop
    // between flushes means no cross-parenting).
    let parents: Vec<Option<u64>> = cap.counts.iter().map(|c| c.0).collect();
    assert!(
        parents
            .iter()
            .all(|p| p.is_some_and(|id| cap.enters.contains(&id))),
        "each companion event parents under a signal::flush span; \
         parents={parents:?}, spans={:?}",
        cap.enters
    );
    assert_ne!(
        parents[0], parents[1],
        "the two companion events parent under DISTINCT flush spans \
         (the span is per-flush-call, parent stack pops between them); \
         parents={parents:?}"
    );
}
