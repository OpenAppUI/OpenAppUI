//! **P4.4.3 — U1 gate: a span pair costs what an event costs without a
//! subscriber — nothing (§15.1).**
//!
//! The card's Step 0 converted `effect::run` / `derived::recompute` from
//! `event!` to `span_enter!` / `span_exit!` pairs (Approach A) ONLY IF the
//! span form keeps the ARCH §15.1 ~3 ns no-subscriber budget. Both forms gate
//! their ENTIRE macro body on the same relaxed `is_active()` load, so with no
//! subscriber installed neither reaches `dispatch`. Approach A landed; card
//! `w5-67` replaced this gate's wall-clock ceilings (event vs span, ~3 ns ×
//! a 5× CI margin) with that mechanism, counted
//! (`openapp_trace::take_dispatches_for_test`):
//!
//! - **no subscriber (DECISIVE):** events and span pairs → 0 dispatches;
//! - **subscriber installed:** an event is one dispatch and one record, a
//!   span pair two of each (the §15.9 DevTools-open cost is two dispatches
//!   instead of one, never an allocation on the emit path —
//!   `p4_26i_perf_zero_alloc_hot_path.rs`).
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

fn events() {
    for _ in 0..N {
        event!("u1::event", "k" => 1_u64);
    }
}

fn span_pairs() {
    for _ in 0..N {
        let id = span_enter!("u1::span", "k" => 1_u64);
        span_exit!(id);
    }
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=work-count; mechanism=U1 gate — without a subscriber neither an event! nor a span_enter!/span_exit! pair reaches dispatch (0, the shared is_active() short-circuit); with one, an event is 1 dispatch + 1 record and a span pair 2 + 2 (w5-67 replaced the event-vs-span wall-clock ceilings)
#[test]
fn u1_no_subscriber_span_and_event_never_dispatch_then_subscriber_counts() {
    assert!(
        !is_active(),
        "[P4.4.3 U1] precondition: no subscriber installed at the top of this test"
    );
    let _ = take_dispatches_for_test();
    events();
    span_pairs();
    assert_eq!(
        take_dispatches_for_test(),
        0,
        "[P4.4.3 U1 — DECISIVE] with no subscriber, neither the event form nor the span pair \
         may reach dispatch: both gate on the same is_active() short-circuit"
    );

    let shared = Arc::new(Mutex::new(DevToolsSubscriber::with_capacity(
        2 * N as usize + 1,
    )));
    let _prev = set_subscriber(Box::new(Shared(Arc::clone(&shared))));
    assert!(
        is_active(),
        "[P4.4.3 U1] a subscriber must be installed for this leg"
    );
    let _ = take_dispatches_for_test();

    events();
    assert_eq!(
        (take_dispatches_for_test(), shared.lock().unwrap().len()),
        (N, N as usize),
        "[P4.4.3 U1] an event is one dispatch and one record (dispatches, records)"
    );
    shared.lock().unwrap().clear();
    span_pairs();
    assert_eq!(
        (take_dispatches_for_test(), shared.lock().unwrap().len()),
        (2 * N, 2 * N as usize),
        "[P4.4.3 U1] a span pair is two dispatches and two records (dispatches, records)"
    );
}
