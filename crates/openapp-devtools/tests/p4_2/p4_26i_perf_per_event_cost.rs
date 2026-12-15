//! P4.26i Sub-deliverable A — per-event emit WORK (3 tests).
//!
//! Card `w5-67` replaced this file's wall-clock ceilings (1 µs per event,
//! 2 µs per 5-field event, 3 µs per span pair — ARCH §15.4's 200 ns × a 5×
//! CI margin) with the work those costs come from, counted exactly:
//!
//! - an `event!` is ONE dispatch and ONE record;
//! - a 5-field `event!` is still ONE record, carrying its 5 fields plus the
//!   two the macro adds (`file`, `line`);
//! - a `span_enter!` / `span_exit!` pair is TWO dispatches and TWO records.
//!
//! Dispatches are counted by `openapp_trace::take_dispatches_for_test`
//! (__test-support); records by reading the installed `DevToolsSubscriber`
//! back through a shared handle. That the macros themselves allocate nothing
//! is pinned by `p4_26i_perf_zero_alloc_hot_path.rs`.
//!
//! Each test runs in its own process under nextest, so the global
//! subscriber slot is not shared between them.

use std::sync::{Arc, Mutex};

use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{
    event, set_subscriber, span_enter, span_exit, take_dispatches_for_test, Subscriber, Trace,
};

/// The installed subscriber, readable after install: forwards every trace to
/// a shared `DevToolsSubscriber`.
struct Shared(Arc<Mutex<DevToolsSubscriber>>);

impl Subscriber for Shared {
    fn on_trace(&mut self, trace: Trace<'_>) {
        self.0.lock().expect("subscriber lock").on_trace(trace);
    }
}

/// Install a fresh shared `DevToolsSubscriber` and zero the dispatch count.
fn install(capacity: usize) -> Arc<Mutex<DevToolsSubscriber>> {
    let shared = Arc::new(Mutex::new(DevToolsSubscriber::with_capacity(capacity)));
    let _prev = set_subscriber(Box::new(Shared(Arc::clone(&shared))));
    let _ = take_dispatches_for_test();
    shared
}

const N: usize = 1_000;

#[test]
fn an_event_is_one_dispatch_and_one_record() {
    let sub = install(N + 1);
    for _ in 0..N {
        event!("measure");
    }
    assert_eq!(
        (take_dispatches_for_test(), sub.lock().unwrap().len()),
        (N as u64, N),
        "{N} events must be exactly {N} dispatches and {N} records (dispatches, records)"
    );
}

#[test]
fn a_five_field_event_is_one_record_carrying_its_fields() {
    let sub = install(N + 1);
    for i in 0_u64..N as u64 {
        event!(
            "measure.fields",
            "a" => i,
            "b" => i as i64,
            "c" => "fixed",
            "d" => i & 1 == 0,
            "e" => i as f64,
        );
    }
    assert_eq!(
        (take_dispatches_for_test(), sub.lock().unwrap().len()),
        (N as u64, N),
        "{N} five-field events must be exactly {N} dispatches and {N} records"
    );
    let sub = sub.lock().unwrap();
    for record in sub.records() {
        let names: Vec<&str> = record.fields.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["file", "line", "a", "b", "c", "d", "e"],
            "one record carries the 5 fields plus the macro's `file` / `line`"
        );
    }
}

#[test]
fn a_span_pair_is_two_dispatches_and_two_records() {
    let sub = install(2 * N + 1);
    for _ in 0..N {
        let id = span_enter!("measure.span");
        span_exit!(id);
    }
    assert_eq!(
        (take_dispatches_for_test(), sub.lock().unwrap().len()),
        (2 * N as u64, 2 * N),
        "{N} span pairs must be exactly {} dispatches and {} records (enter + exit)",
        2 * N,
        2 * N
    );
}
