//! P4.26i Sub-deliverable C — eight emitting threads lose no record (1 test).
//!
//! Card `w5-67` replaced this file's two wall-clock throughput floors with
//! the invariant behind them:
//!
//! - `single_thread_throughput_at_least_1m_per_second` is DELETED: a
//!   single-thread rate is the inverse of the per-event cost, which
//!   `p4_26i_perf_per_event_cost.rs` pins as work (one dispatch and one
//!   record per event).
//! - `eight_thread_throughput_at_least_4m_per_second` becomes
//!   `eight_emitting_threads_lose_no_record`: eight threads emitting through
//!   one `Arc<Mutex<DevToolsSubscriber>>` (the background-thread shape, per
//!   the P4.26c finding: `event!` is main-thread-only, so background threads
//!   call `on_trace` directly) leave EXACTLY 8 × N records in the ring, N per
//!   thread. Mutex serialisation may cost time; it must never cost records.

use std::sync::{Arc, Barrier, Mutex};

use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace};

const THREADS: u64 = 8;
const PER_THREAD: u64 = 10_000;

#[test]
fn eight_emitting_threads_lose_no_record() {
    let total = (THREADS * PER_THREAD) as usize;
    // A ring larger than the burst, so an eviction can never mask a loss.
    let sub = Arc::new(Mutex::new(DevToolsSubscriber::with_capacity(total + 1)));
    let barrier = Arc::new(Barrier::new(THREADS as usize));

    let handles: Vec<_> = (0..THREADS)
        .map(|tid| {
            let sub = Arc::clone(&sub);
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                for i in 0..PER_THREAD {
                    let fields: [Field<'_>; 2] =
                        [("tid", FieldValue::U64(tid)), ("i", FieldValue::U64(i))];
                    sub.lock().expect("emit lock").on_trace(Trace::Event {
                        name: "throughput.event",
                        parent: None,
                        fields: &fields,
                        wall_time_ns: tid * PER_THREAD + i,
                    });
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("an emitting thread must not panic");
    }

    let sub = sub.lock().expect("read lock");
    assert_eq!(
        sub.len(),
        total,
        "{THREADS} threads x {PER_THREAD} emits must leave exactly {total} records (none lost, \
         none duplicated)"
    );
    // Per thread: each record's `wall_time_ns` names its emitter.
    let mut per_thread = vec![0u64; THREADS as usize];
    for record in sub.records() {
        per_thread[(record.wall_time_ns / PER_THREAD) as usize] += 1;
    }
    assert!(
        per_thread.iter().all(|&n| n == PER_THREAD),
        "every thread's {PER_THREAD} emits must all be recorded; per thread: {per_thread:?}"
    );
}
