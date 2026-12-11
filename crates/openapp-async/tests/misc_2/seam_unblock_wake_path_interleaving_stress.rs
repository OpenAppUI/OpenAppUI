//! Phase 7.4 · C1 WITNESS W6 — the REAL cross-thread wake path under
//! post/drain interleaving (ARCHITECTURE.md §13.2 drive seam / §13.3).
//!
//! This is the LOAD-BEARING wake arm. Under the real reference spawner
//! (`tokio_spawner()` / `smol_spawner()`), `spawn_local` many tasks, each
//! awaiting a short chain of `unblock(...).await` steps that each really hop to
//! the blocking pool. The runtime plays the frame loop
//! (`drain_main_thread_queue()`, deadline-bounded) until every task records its
//! result and the queue is idle. This genuinely exercises worker-completion
//! `w.wake()` → `DriveWaker` → `schedule_tick` → `post` → drain → re-poll under
//! many concurrent completions racing the drain.
//!
//! Band-aid-immune observables (AP#15): the M chained RESULTS delivered through
//! the real wake path, every post-await resuming on the install thread, and a
//! trailing drain finding the queue empty (no stranded task).
//!
//!   - AP#18 (the load-bearing wake mutation): delete `unblock`'s `w.wake()` →
//!     completed workers publish `slot` but never re-schedule the parked tasks →
//!     the drain loop never re-polls them → deadline STRAND → RED. The manual-
//!     drive witnesses (W3/W5) cannot reach the real `DriveWaker`, so this arm
//!     is the non-vacuous home of that mutation.
//!
//! is_red = false after the fix. Watchdog thread turns a strand/deadlock into a
//! red assertion instead of a hung CI job (`--test-threads=1`).

use openapp_async::{
    drain_main_thread_queue, has_queued_main_thread_work, install_spawner, spawn_local, unblock,
    Spawner,
};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

/// Run `f` on a fresh runtime thread; fail (return `None`) if it does not finish
/// within `deadline` — the anti-hang watchdog that turns a lost-wakeup strand
/// into a red assertion instead of a stuck CI job.
fn with_main_thread_deadline<R, F>(f: F, deadline: Duration) -> Option<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let (done_tx, done_rx) = mpsc::channel::<thread::Result<R>>();
    thread::Builder::new()
        .name("openapp-async-c1-wake-stress-main".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            let _ = done_tx.send(result);
        })
        .expect("spawn wake-stress test main thread");
    match done_rx.recv_timeout(deadline) {
        Ok(Ok(v)) => Some(v),
        Ok(Err(panic)) => std::panic::resume_unwind(panic),
        Err(_) => None,
    }
}

const TASKS: u64 = 32;
const STEPS: u64 = 3;

// The spawner is constructed INSIDE the runtime thread via a factory fn pointer:
// `Arc<dyn Spawner>` is deliberately `!Send` (main-thread-only, §13.2), so it
// cannot be moved across the watchdog thread boundary — but a `fn` pointer is.
fn run_stress(make_spawner: fn() -> Arc<dyn Spawner>) {
    let outcome = with_main_thread_deadline(
        move || {
            let install = thread::current().id();
            install_spawner(make_spawner());

            // (task_index, final_value, resume_thread_id)
            let results: Arc<Mutex<Vec<(u64, u64, ThreadId)>>> = Arc::new(Mutex::new(Vec::new()));

            for i in 0..TASKS {
                let res = results.clone();
                drop(spawn_local(async move {
                    let mut v = i;
                    for _ in 0..STEPS {
                        let cur = v;
                        // Each step really hops to the blocking pool and resumes
                        // through the real DriveWaker wake path.
                        v = unblock(move || cur + 1).await;
                    }
                    res.lock()
                        .expect("results poisoned")
                        .push((i, v, thread::current().id()));
                }));
            }

            // Play the frame loop: drain until every task recorded AND the queue
            // is idle (no stranded task/tick), bounded.
            let dl = Instant::now() + Duration::from_secs(30);
            loop {
                drain_main_thread_queue();
                let all_done = results.lock().expect("results poisoned").len() as u64 == TASKS;
                if all_done && !has_queued_main_thread_work() {
                    break;
                }
                if Instant::now() >= dl {
                    panic!(
                        "STRANDED: {} / {TASKS} tasks completed before the deadline — a \
                         lost wakeup left tasks parked (worker completion did not drive a \
                         re-poll through the DriveWaker wake path)",
                        results.lock().expect("results poisoned").len()
                    );
                }
                thread::sleep(Duration::from_millis(1));
            }

            // A trailing drain must find the queue empty (nothing stranded).
            drain_main_thread_queue();
            let idle_after = !has_queued_main_thread_work();
            let snapshot = results.lock().expect("results poisoned").clone();
            (install, snapshot, idle_after)
        },
        Duration::from_secs(60),
    );

    let Some((install, results, idle_after)) = outcome else {
        panic!(
            "WATCHDOG: the unblock wake-path stress never finished (deadlock or lost \
             wakeup — the worker's cross-thread wake did not drive a re-poll)"
        );
    };

    assert_eq!(
        results.len() as u64,
        TASKS,
        "every task must complete through the real wake path"
    );
    for (i, v, resume_tid) in &results {
        assert_eq!(
            *v,
            i + STEPS,
            "task {i} chained {STEPS} unblock steps → expected {}, got {v} (a value \
             lost/corrupted across the worker→post→drain→wake→re-poll chain)",
            i + STEPS
        );
        assert_eq!(
            *resume_tid, install,
            "task {i} post-await work MUST resume on the install thread (the !Send invariant)"
        );
    }
    assert!(
        idle_after,
        "a trailing drain must find the main-thread queue empty (no stranded task/tick)"
    );
}

#[cfg(feature = "tokio")]
#[test]
fn unblock_wake_path_interleaving_stress_tokio() {
    run_stress(openapp_async::tokio_spawner);
}

#[cfg(feature = "smol")]
#[test]
fn unblock_wake_path_interleaving_stress_smol() {
    run_stress(openapp_async::smol_spawner);
}
