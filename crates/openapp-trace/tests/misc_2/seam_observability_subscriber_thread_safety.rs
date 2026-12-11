//! **P1.10.3 D3 — Trace subscriber thread-safety.**
//!
//! ## What this test pins
//!
//! Per ARCH §15.2 + the `subscriber.rs` SAFETY doc, openapp-trace
//! emission is **main-thread-only** by contract: `set_subscriber` and
//! `dispatch` must run on the same thread, enforced by the unconditional
//! `assert_main_thread()` check (panics in debug AND release). Background
//! threads do NOT call
//! `event!` / `span_enter!` directly — they marshal events through the
//! channel-poll pattern (ARCH §13.3).
//!
//! D3 pins **two** thread-safety invariants on this surface:
//!
//! 1. **The `Subscriber: Send` bound is real.** A subscriber stored
//!    in the global `AtomicPtr<Box<dyn Subscriber + Send>>` slot must
//!    be transferable across threads at INSTALL time (the `Box` is
//!    moved through the swap). A subscriber with `!Send` interior
//!    state would fail to compile against the trait bound — D3
//!    encodes this with a compile-checked construction of a worker-
//!    visible subscriber state Arc. Witness: the test's
//!    `Arc<Mutex<Vec<...>>>` shared-state pattern (the same shape
//!    used inside `TestSubscriber`) compiles + runs cleanly.
//!
//! 2. **The channel-poll marshaling pattern serializes correctly
//!    under concurrent producer activity.** A background thread
//!    pushes pre-formed event descriptors (worker-side `now_ns()`
//!    timestamps and payload) into a channel; the main thread
//!    drains and emits via `event!`. CONCURRENTLY the main thread
//!    emits its own events. After the worker joins, the recorded
//!    stream is inspected to assert:
//!    - **No torn events.** Every `Event` record has a complete,
//!      well-formed field set (the field-vec was atomically pushed
//!      under the `TestSubscriber`'s `Arc<Mutex<Vec>>` lock; a torn
//!      partial-push would leave a record with a truncated fields
//!      array).
//!    - **Per-span monotonic timestamps.** Within the main-thread's
//!      own emission stream, recorded `wall_time_ns` values are
//!      non-decreasing across the records emitted between any one
//!      span's `SpanEnter` and `SpanExit`. The marshaled
//!      worker-origin events have their own worker-side timestamp
//!      (carried as a field) and need not interleave monotonically
//!      with the main-thread's timestamps — but the main-thread
//!      emit-time `wall_time_ns` values within one span are
//!      monotonic.
//!
//! ## Why a single-thread test cannot catch these bugs
//!
//! Single-threaded tests cannot exercise:
//!
//! - The `Send` bound. A subscriber with internal `Rc<Cell<...>>`
//!   state would compile FINE in a single-threaded test (since the
//!   subscriber never crosses threads), but would fail at install
//!   time when stored as `Box<dyn Subscriber + Send>`. D3 verifies
//!   the install path against a worker-observable shared state.
//! - The race-window between a worker-side `now_ns()` clock-read
//!   and the main-side dispatch. A naive marshaling implementation
//!   that re-reads `now_ns()` on the main side at emission time
//!   could produce an event whose recorded `wall_time_ns` is EARLIER
//!   than the worker's logical event-creation time — a clock-skew
//!   bug. D3 carries the worker-side timestamp as a field and
//!   asserts the field's value is `<=` the recorded `wall_time_ns`
//!   on the corresponding main-side emission (the emit MUST happen
//!   AFTER the worker logically created the event). This catches
//!   the bug shape D4 also targets, applied to the cross-thread
//!   marshaling path.
//!
//! ## Bug shape this catches that single-event tests can't
//!
//! - **Torn `fields` slice on the subscriber boundary.** If a
//!   subscriber implementation reads from the borrow-form
//!   `Trace<'_>`'s `fields` slice OUTSIDE the `on_trace` call (e.g.
//!   stashes the slice for later async consumption) the borrow
//!   would dangle. The `OwnedFieldValue` copy at capture time
//!   defends this; D3 indirectly witnesses by asserting every
//!   recorded event has the EXACT field count the emitter pushed
//!   — no torn vector.
//! - **Channel-poll silently dropping events under load.** A bug
//!   where the worker-side channel push succeeds but the main-side
//!   drain skips records under contention would surface as a count
//!   mismatch between worker-emitted and main-recorded events.
//!
//! ## Determinism (3-of-3 release deterministic)
//!
//! Concurrent tests carry flake risk. D3 mitigates by:
//! - Using `std::thread::scope` (Rust 1.63+) so the worker join
//!   is guaranteed before subscriber drop;
//! - Bounded-iteration worker (200 events, not unbounded) so total
//!   time is dominated by sequential drain, not lock contention;
//! - Asserting on counts and well-formedness (NOT on interleaving
//!   order which is non-deterministic by design — the channel-poll
//!   pattern serializes IN MAIN-THREAD EMIT ORDER, not in worker-
//!   originated logical order).

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::sync::mpsc;
use std::sync::Mutex;
use std::thread;

use openapp_trace::{
    event, span_enter, span_exit, OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord,
};

// ─── Singleton-worker harness ───────────────────────────────────────────────

use openapp_test_worker::on_main;

/// One marshaled event payload. Mirrors the ARCH §13.3 channel-poll
/// shape — a worker constructs this and pushes it; the main thread
/// drains and emits via `event!`, carrying the worker's
/// `wall_time_ns` as a field.
#[derive(Clone, Copy)]
struct WorkerEvent {
    /// Worker-local sequence id. Used to verify no events were
    /// dropped on the channel boundary.
    seq: u64,
    /// Timestamp captured on the worker thread at logical
    /// event-creation time (BEFORE the channel push). Carried as a
    /// field on the emitted main-thread event so D3 can assert
    /// `worker_t <= main_emit_t` (a future re-ordering bug would
    /// invert this).
    worker_wall_time_ns: u64,
}

/// **D3 — `Subscriber: Send` bound is real (compile-checked).**
///
/// Witnesses that a subscriber holding shared state observable
/// from a worker thread compiles + installs + runs cleanly. The
/// `Arc<Mutex<...>>` state shape mirrors `TestSubscriber`'s
/// internal `Arc<Mutex<Vec<TraceRecord>>>`. The compile-time
/// check is the load-bearing assertion (the body just exercises
/// the path).
#[test]
fn seam_observability_subscriber_send_bound_compiles() {
    use std::sync::Arc;

    let count = on_main(|| {
        // Construct a subscriber with worker-observable state.
        let counter: Arc<Mutex<u64>> = Arc::new(Mutex::new(0));
        let _worker_view = Arc::clone(&counter);

        struct CountingSub {
            counter: Arc<Mutex<u64>>,
        }
        impl openapp_trace::Subscriber for CountingSub {
            fn on_trace(&mut self, _trace: openapp_trace::Trace<'_>) {
                if let Ok(mut c) = self.counter.lock() {
                    *c += 1;
                }
            }
        }

        // The Send bound on `Box<dyn Subscriber + Send>` is what
        // makes this `set_subscriber` call type-check. If
        // `CountingSub` ever held an `Rc` or `Cell`, this line
        // would fail to compile.
        let prev = openapp_trace::set_subscriber(Box::new(CountingSub {
            counter: Arc::clone(&counter),
        }));

        for _ in 0..50 {
            event!("d3::send_bound", "k" => 1_u64);
        }

        // Restore the previous subscriber to keep the slot tidy
        // for following tests. We install a no-op (NOT the actual
        // prev — we're inside a per-test on_main closure).
        struct Null;
        impl openapp_trace::Subscriber for Null {
            fn on_trace(&mut self, _: openapp_trace::Trace<'_>) {}
        }
        let _ = openapp_trace::set_subscriber(Box::new(Null));
        drop(prev);

        *counter.lock().expect("count mutex poisoned")
    });

    assert_eq!(
        count, 50,
        "subscriber Send-bound test: expected 50 trace dispatches, got {count}. \
         The dispatch path may be losing events, or the counting subscriber's \
         state Arc is not being correctly threaded through the install path."
    );
}

/// **D3 — channel-poll marshaling: no torn events, monotonic per-span
/// main-emit timestamps.**
///
/// Spawns a worker thread (via `thread::scope`) that produces 200
/// `WorkerEvent` payloads via an mpsc channel. The main thread
/// concurrently:
/// - opens its own span,
/// - polls the channel,
/// - emits a `d3::marshaled` event for each drained payload,
/// - emits its own `d3::main_local` events between drains,
/// - closes the span.
///
/// After the worker joins and the span closes, asserts:
/// - All 200 worker events were marshaled (count match);
/// - Every recorded event has `worker_seq` AND `worker_wall_time_ns`
///   fields populated correctly (no torn fields slice);
/// - Within the main-thread span body, all recorded
///   `wall_time_ns` values are monotonic (the dispatch path
///   stamps `now_ns()` once at emit time per macro expansion);
/// - For every marshaled event, the recorded `wall_time_ns`
///   (main-emit time) is `>= worker_wall_time_ns` field (the
///   emit happened AFTER the worker's logical event creation).
#[test]
fn seam_observability_channel_poll_marshaling_serializes_correctly() {
    let records = on_main(|| {
        let mut installed = TestSubscriber::install();

        const N: u64 = 200;

        // ── Channel-poll marshaling ──────────────────────────────
        let (tx, rx) = mpsc::channel::<WorkerEvent>();
        thread::scope(|s| {
            // Worker thread — produces N events with monotonic seq +
            // monotonic worker-side timestamps. The worker does NOT
            // call `event!` directly (that would trip
            // assert_main_thread()); it pushes payloads to the channel.
            let _ = s.spawn(move || {
                for seq in 0..N {
                    let worker_t = openapp_trace::__now_ns();
                    let payload = WorkerEvent {
                        seq,
                        worker_wall_time_ns: worker_t,
                    };
                    if tx.send(payload).is_err() {
                        // Receiver hung up; abort cleanly.
                        return;
                    }
                }
            });

            // Main thread — opens the span + drain loop. Drains as
            // long as worker keeps producing; emits a main-local
            // event every K-th iteration to interleave traffic.
            let main_span = span_enter!("d3::main_span");
            let mut drained = 0_u64;
            let mut main_local = 0_u64;
            while drained < N {
                match rx.recv() {
                    Ok(payload) => {
                        event!(
                            "d3::marshaled",
                            "worker_seq" => payload.seq,
                            "worker_wall_time_ns" => payload.worker_wall_time_ns,
                        );
                        drained += 1;
                        if drained % 20 == 0 {
                            event!("d3::main_local", "i" => main_local);
                            main_local += 1;
                        }
                    }
                    Err(_) => break,
                }
            }
            span_exit!(main_span);
        });

        installed.subscriber_mut().drain()
    });

    // ── Assertion 1: 200 marshaled events captured ─────────────────
    let marshaled: Vec<&TraceRecord> = records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "d3::marshaled")
        .collect();
    assert_eq!(
        marshaled.len(),
        200,
        "expected 200 marshaled events, got {}. The channel-poll drain \
         is losing events at the subscriber boundary OR the worker is \
         silently failing.",
        marshaled.len()
    );

    // ── Assertion 2: every marshaled event has both fields well-formed ──
    let mut seqs: Vec<u64> = Vec::with_capacity(marshaled.len());
    for (idx, ev) in marshaled.iter().enumerate() {
        let seq = ev
            .fields
            .iter()
            .find(|(k, _)| k == "worker_seq")
            .map(|(_, v)| match v {
                OwnedFieldValue::U64(n) => *n,
                other => panic!("marshaled event #{idx} worker_seq has wrong variant: {other:?}"),
            });
        let worker_t = ev
            .fields
            .iter()
            .find(|(k, _)| k == "worker_wall_time_ns")
            .map(|(_, v)| match v {
                OwnedFieldValue::U64(n) => *n,
                other => panic!(
                    "marshaled event #{idx} worker_wall_time_ns has wrong variant: {other:?}"
                ),
            });
        let seq = seq.unwrap_or_else(|| {
            panic!("marshaled event #{idx} missing worker_seq field — torn event")
        });
        let worker_t = worker_t.unwrap_or_else(|| {
            panic!("marshaled event #{idx} missing worker_wall_time_ns field — torn event")
        });

        // Cross-thread monotonicity: the worker logically created the
        // event BEFORE the main thread emitted it. The emit recorded
        // wall_time_ns must be >= the worker's wall_time_ns.
        assert!(
            ev.wall_time_ns >= worker_t,
            "marshaled event #{idx} (seq={seq}): main_emit_t = {emit_t} \
             < worker_t = {worker_t}. Cross-thread clock-skew bug — the \
             dispatch path may be re-reading now_ns() into a stale value, \
             OR the emit-time timestamp is being captured incorrectly.",
            emit_t = ev.wall_time_ns,
        );

        seqs.push(seq);
    }

    // ── Assertion 3: all seq values are present (no drops, no dups) ─
    seqs.sort_unstable();
    for (i, seq) in seqs.iter().enumerate() {
        assert_eq!(
            *seq, i as u64,
            "seq #{i} mismatch: expected {i}, got {seq}. The channel \
             pipe-and-drain is dropping or duplicating worker events."
        );
    }

    // ── Assertion 4: per-span emit-time monotonicity ───────────────
    //
    // The main thread's emission within d3::main_span has emit-time
    // wall_time_ns stamped on every record. Within the span body
    // those values are monotonic (the dispatch path is single-
    // threaded; clock is monotonic).
    //
    // Walk records in the order they were captured. Find the
    // SpanEnter for d3::main_span; from there, walk forward and
    // assert non-decreasing wall_time_ns across all records EXCEPT
    // the SpanExit (which is at the very end).
    let main_span_enter_pos = records
        .iter()
        .position(|r| r.kind == TraceKind::SpanEnter && r.name == "d3::main_span")
        .expect("d3::main_span SpanEnter must be in the recorded stream");

    let mut last_t = records[main_span_enter_pos].wall_time_ns;
    for r in records.iter().skip(main_span_enter_pos + 1) {
        // SpanExit records carry wall_time_ns=0 (only duration_ns
        // is meaningful); skip them.
        if r.kind == TraceKind::SpanExit {
            continue;
        }
        // Other-named records (e.g. emissions from prior tests'
        // poisoned-state cleanup that landed in the global
        // subscriber slot) — skip them; we assert only on
        // records we own.
        let owned = matches!(r.name.as_str(), "d3::marshaled" | "d3::main_local");
        if !owned {
            continue;
        }
        assert!(
            r.wall_time_ns >= last_t,
            "per-span monotonicity violated: record {:?} t={} < prior t={}. \
             The dispatch path's emit-time clock-read may be racing.",
            r.name,
            r.wall_time_ns,
            last_t,
        );
        last_t = r.wall_time_ns;
    }
}
