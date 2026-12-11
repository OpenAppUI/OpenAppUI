//! **P4.14.3 — U1 gate: the two P4.14.3 emit sites cost nothing without a
//! subscriber (§15.1).**
//!
//! The card lands two emit sites in `openapp-signals`:
//!
//! - `signal::unsubscribe` — an `event!` in
//!   `SignalRuntime::unregister_widget_subscriptions`;
//! - `signal::flush` — a `span_enter!`/`span_exit!` pair around
//!   `flush_graph`, plus a companion `signal::flush.counts` `event!` inside it.
//!
//! ARCH §15.1 budgets the **no-subscriber** emit at ~3 ns: one relaxed
//! `is_active()` load and a branch, because every emit macro gates its whole
//! body on that load. Card `w5-67` replaced this gate's wall-clock ceilings
//! (the ~3 ns budget × a 5× CI margin) with that mechanism itself, counted:
//!
//! - **no subscriber (DECISIVE):** the unsubscribe event and the flush
//!   triple (span pair + companion event) never reach `dispatch` — 0
//!   dispatches (`openapp_trace::take_dispatches_for_test`). That the
//!   macros allocate nothing is pinned by `p4_26i_perf_zero_alloc_hot_path.rs`.
//! - **subscriber installed:** the unsubscribe event is one dispatch and one
//!   record; the flush triple is three of each.
//!
//! The no-subscriber leg runs first in the single test, before any
//! `set_subscriber`, so `is_active() == false` holds deterministically.

use std::sync::{Arc, Mutex};

use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{
    event, is_active, set_subscriber, span_enter, span_exit, take_dispatches_for_test, Subscriber,
    Trace,
};

/// The installed subscriber, readable after install.
struct Shared(Arc<Mutex<DevToolsSubscriber>>);

impl Subscriber for Shared {
    fn on_trace(&mut self, trace: Trace<'_>) {
        self.0.lock().expect("subscriber lock").on_trace(trace);
    }
}

const N: u64 = 1_000;

fn unsubscribe_emits() {
    for _ in 0..N {
        event!("signal::unsubscribe", "signal" => 1_u64, "widget" => 2_u64);
    }
}

/// The exact emit shape `SignalRuntime::flush` performs around `flush_graph`.
fn flush_triples() {
    for _ in 0..N {
        let id = span_enter!("signal::flush");
        event!("signal::flush.counts", "n_signals" => 0_u64, "n_subscribers" => 0_u64);
        span_exit!(id);
    }
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=work-count; mechanism=U1 gate — without a subscriber the P4.14.3 signal::unsubscribe event and the signal::flush span-pair + companion-event triple reach dispatch 0 times (the is_active() short-circuit); with one, 1 dispatch + 1 record per event and 3 + 3 per triple (w5-67 replaced a ~3ns × 5 wall-clock ceiling)
#[test]
fn u1_signal_unsubscribe_and_flush_emits_short_circuit_without_a_subscriber() {
    // ─── No-subscriber path (DECISIVE) ───────────────────────────────────
    assert!(
        !is_active(),
        "[P4.14.3 U1] precondition: no subscriber installed at the top of this test"
    );
    let _ = take_dispatches_for_test();
    unsubscribe_emits();
    flush_triples();
    assert_eq!(
        take_dispatches_for_test(),
        0,
        "[P4.14.3 U1] with no subscriber, the unsubscribe event and the flush triple must never \
         reach dispatch: every emit gates entirely on is_active()"
    );

    // ─── Subscriber installed ────────────────────────────────────────────
    let shared = Arc::new(Mutex::new(DevToolsSubscriber::with_capacity(
        4 * N as usize + 1,
    )));
    let _prev = set_subscriber(Box::new(Shared(Arc::clone(&shared))));
    assert!(
        is_active(),
        "[P4.14.3 U1] a subscriber must be installed for this leg"
    );
    let _ = take_dispatches_for_test();

    unsubscribe_emits();
    assert_eq!(
        (take_dispatches_for_test(), shared.lock().unwrap().len()),
        (N, N as usize),
        "[P4.14.3 U1] each unsubscribe event is one dispatch and one record (dispatches, records)"
    );
    shared.lock().unwrap().clear();
    flush_triples();
    assert_eq!(
        (take_dispatches_for_test(), shared.lock().unwrap().len()),
        (3 * N, 3 * N as usize),
        "[P4.14.3 U1] each flush triple is three dispatches and three records (span enter, the \
         counts event, span exit)"
    );
}
