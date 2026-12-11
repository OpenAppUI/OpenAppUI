//! Card **T5** — DevTools trace-subscriber hardening witnesses.
//!
//! Three findings, one shared subsystem (the DevTools ring + the trace-slot
//! install/displace protocol). Report §7 Card T5, auditor 5:
//!   - **A5-14** — ring eviction is `Vec::remove(0)` at capacity → an O(n)
//!     memmove of the whole ring on every trace once full. Auditor: `on_trace`
//!     cost at capacity ≤ 3× cost at len 1.
//!   - **A5-05** — `ChromeJsonFileHandle::drop` blindly installs a `NullForward`
//!     instead of restoring the displaced subscriber, so an installed DevTools
//!     sink stops receiving traces forever after a chrome-json dump is dropped.
//!     Auditor: after dropping the chrome-json handle the DevTools shim still
//!     receives traces.
//!   - **A5-16** — `with_current_subscriber` runs the caller's closure while
//!     holding the shared subscriber mutex that `ForwardingShim::on_trace` also
//!     locks → a trace emitted inside the closure deadlocks. Auditor: emitting a
//!     trace inside the closure RETURNS.
//!
//! Each `#[test]` runs in its own process (nextest process-per-test), so the
//! process-global trace slot + `assert_main_thread` capture are fresh per test.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use openapp_devtools::{
    install_chrome_json_file, install_devtools, with_current_subscriber, DevToolsSubscriber,
};
use openapp_trace::{__dispatch as dispatch, Subscriber, Trace};

/// A minimal one-shot `Trace::Event` with a stable name and no fields — the
/// cheapest real trace the ring ingests (so the eviction memmove, not payload
/// construction, dominates the at-capacity cost).
fn probe_event(name: &'static str) -> Trace<'static> {
    Trace::Event {
        name,
        parent: None,
        fields: &[],
        wall_time_ns: 0,
    }
}

// ───────────────────────── A5-14 — ring eviction is O(n) ─────────────────────

/// Structural ring size that makes the O(n) memmove observable. This is NOT a
/// stress count (it sets the size of the per-eviction move, which is what the
/// ratio measures), so it is divisor-independent; the ratio bound below is
/// absolute.
const RING_CAP: usize = 8192;

/// Per-`on_trace` cost, in nanoseconds, measured as the MIN over `repeats`
/// batches of `batch` calls (min is robust to scheduler noise — it reflects the
/// true best-case cost without interference). `sub` must already be in the
/// regime under test (below-capacity or at-capacity); each batch keeps it there
/// (a below-cap sub stays below cap for the small batch; an at-cap sub stays at
/// cap because each push evicts one).
fn per_op_nanos(sub: &mut DevToolsSubscriber, batch: usize, repeats: usize) -> f64 {
    let mut best = f64::INFINITY;
    for _ in 0..repeats {
        let start = Instant::now();
        for _ in 0..batch {
            sub.on_trace(probe_event("t5_ring_cost"));
        }
        let per = start.elapsed().as_nanos() as f64 / batch as f64;
        if per < best {
            best = per;
        }
    }
    best
}

/// A5-14: at capacity, `on_trace` must not cost dramatically more than on a
/// nearly-empty ring. RED on `bd20dafc7` (`Vec::remove(0)` moves all
/// `RING_CAP` records on every full-ring trace); GREEN with an O(1) eviction
/// (`VecDeque` / head index).
#[test]
fn on_trace_cost_at_capacity_is_within_a_small_factor_of_len_one() {
    const BATCH: usize = 256;
    const REPEATS: usize = 24;

    // Below-capacity baseline: a huge cap so the measured batch never evicts.
    let mut empty = DevToolsSubscriber::with_capacity(RING_CAP * 4);
    empty.on_trace(probe_event("warm")); // len ~1 during measurement
    let baseline = per_op_nanos(&mut empty, BATCH, REPEATS);

    // At-capacity: fill to RING_CAP, then every measured `on_trace` evicts.
    let mut full = DevToolsSubscriber::with_capacity(RING_CAP);
    for _ in 0..RING_CAP {
        full.on_trace(probe_event("fill"));
    }
    let at_cap = per_op_nanos(&mut full, BATCH, REPEATS);

    let ratio = at_cap / baseline.max(1.0);
    assert!(
        ratio <= 3.0,
        "on_trace at capacity ({RING_CAP}) cost {at_cap:.1} ns/op vs {baseline:.1} ns/op at \
         len ~1 (ratio {ratio:.1}×); a full-ring trace must not cost more than 3× a \
         non-evicting one — an O(n) `Vec::remove(0)` memmove blows this bound"
    );
}

// ──────────────── A5-05 — chrome-json drop clobbers the DevTools sink ─────────

/// Live DevTools ring length (the shared subscriber's stored record count).
fn devtools_len() -> usize {
    with_current_subscriber(|s| s.len()).expect("DevTools shared subscriber installed")
}

/// A5-05: install DevTools, then a chrome-json dump on top (which chains the
/// DevTools shim as its `prior`); drop the dump; the DevTools sink must STILL
/// receive subsequently-dispatched traces. RED on `bd20dafc7`
/// (`ChromeJsonFileHandle::drop` installs a `NullForward`, orphaning the
/// DevTools shim); GREEN once drop restores the displaced subscriber.
#[test]
fn dropping_chrome_json_handle_leaves_devtools_still_receiving_traces() {
    install_devtools();

    // A chrome-json dump displaces the DevTools shim into its `prior` chain.
    let mut path = std::env::temp_dir();
    path.push(format!("t5_a5_05_chrome_{}.json", std::process::id()));
    let handle = install_chrome_json_file(&path);

    // Baseline: emit one trace with both installed — DevTools should observe it.
    let before_drop = devtools_len();
    dispatch(probe_event("t5_a5_05_before"));
    let after_emit = devtools_len();
    assert_eq!(
        after_emit,
        before_drop + 1,
        "with DevTools + chrome-json both installed, a dispatched trace must reach \
         the DevTools ring via the chrome-json `prior` chain"
    );

    // Drop the chrome-json dump: its Drop reinstalls the trace slot.
    drop(handle);

    // The load-bearing arm: DevTools must STILL receive traces after the drop.
    let pre = devtools_len();
    dispatch(probe_event("t5_a5_05_after"));
    let post = devtools_len();
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        post,
        pre + 1,
        "after the chrome-json handle is dropped, the DevTools shim must still \
         receive dispatched traces (ring len {pre} → {post}); a drop that installs \
         a NullForward instead of restoring the displaced subscriber silences \
         DevTools forever"
    );
}

// ──────────────── A5-16 — with_current_subscriber self-deadlock ───────────────

/// A5-16: a trace dispatched from inside the `with_current_subscriber` closure
/// must RETURN, not deadlock on the shared subscriber mutex. The whole trace
/// interaction runs on ONE spawned thread (so `assert_main_thread` is satisfied
/// consistently); the test thread only times out on a channel. RED on
/// `bd20dafc7` (`ForwardingShim::on_trace` re-locks the held mutex → deadlock,
/// the worker never signals); GREEN with a `try_lock` (or snapshot-then-release)
/// shim.
#[test]
fn dispatching_a_trace_inside_with_current_subscriber_returns() {
    let (tx, rx) = mpsc::channel::<()>();

    let worker = thread::Builder::new()
        .name("t5-a5-16-worker".into())
        .spawn(move || {
            // This thread is the FIRST to touch the trace slot, so it becomes
            // the captured main thread for `set_subscriber` / `dispatch`.
            install_devtools();
            // Emit a trace from INSIDE the closure — the documented footgun.
            with_current_subscriber(|_sub| {
                dispatch(probe_event("t5_a5_16_inside_closure"));
            });
            // Only reached if the closure did not deadlock.
            let _ = tx.send(());
        })
        .expect("spawn worker");

    let returned = rx.recv_timeout(Duration::from_secs(5)).is_ok();
    assert!(
        returned,
        "a trace dispatched inside with_current_subscriber must return within 5s; \
         it did not — the shim re-locked the mutex the closure already holds and \
         deadlocked the thread"
    );
    // Only join on the success path; on the (buggy) deadlock path the worker is
    // wedged on the mutex and is left detached (the process exits at test end).
    if returned {
        let _ = worker.join();
    }
}

// ─────────────── A5-05 edge (X6) — restore is durable, not one-shot ───────────

/// A5-05 edge: the chain-restore on `ChromeJsonFileHandle::drop` must be
/// RE-COMPOSABLE — installing a chrome-json dump on top of DevTools and dropping
/// it must leave DevTools not merely alive once, but able to be composed-with and
/// restored AGAIN on the next cycle. A one-shot restore (e.g. one that consumed
/// or mutated the shared handle) would pass the base arm but fail on the second
/// cycle. Each cycle asserts DevTools receives BOTH while chrome-json is installed
/// (via the `prior` chain) AND after it is dropped (via the restore).
#[test]
fn devtools_survives_repeated_chrome_json_install_drop_cycles() {
    install_devtools();

    for cycle in 0..3 {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "t5_a5_05_cycle_{cycle}_{}.json",
            std::process::id()
        ));
        let handle = install_chrome_json_file(&path);

        let pre = devtools_len();
        dispatch(probe_event("t5_a5_05_cycle_installed"));
        assert_eq!(
            devtools_len(),
            pre + 1,
            "cycle {cycle}: with chrome-json installed, a dispatched trace must reach \
             DevTools via the chrome-json `prior` chain"
        );

        drop(handle);

        let after_drop = devtools_len();
        dispatch(probe_event("t5_a5_05_cycle_after_drop"));
        assert_eq!(
            devtools_len(),
            after_drop + 1,
            "cycle {cycle}: after the chrome-json handle is dropped, DevTools must \
             STILL receive traces — the restore must be re-composable across cycles, \
             not a one-shot that silences DevTools on a later dump"
        );

        let _ = std::fs::remove_file(&path);
    }
}
