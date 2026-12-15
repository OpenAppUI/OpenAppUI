//! P5.0H WITNESS — RE-ENTRANT `main_thread_post` DURING `drain_main_thread_queue`.
//!
//! ===================== FIXED — GREEN REGRESSION SEAM =========================
//! AP#18 revert-replay: reverting
//! `crates/openapp-async/src/main_thread.rs::drain` to the lock-held `while
//! let Ok(job) = rx.try_recv() { job() }` shape MUST re-RED these.
//!
//! GAP (file:line): `crates/openapp-async/src/main_thread.rs:108-116` —
//! `MainThreadProxy::drain` uses `while let Ok(job) = rx.try_recv()` while
//! holding the `rx` lock. A re-post during a drained `job()` goes through
//! `post` → `tx.send` (`main_thread.rs:88-99`), which does NOT touch the held
//! `rx` lock, so the re-posted job is consumed by the SAME drain's next
//! `try_recv()` instead of being deferred to the next frame.
//!
//! WHY RED: the spec (ARCHITECTURE.md §13.2 `MainThreadProxy::post` doc, "top of the *next* frame";
//! ARCHITECTURE.md §13.3 / CRATES.md Crate 16 Public API drain docs, "top of *each* frame")
//! and the drain's OWN doc comment (`main_thread.rs:105-107`, "jobs posted
//! *during* the drain run on the next frame") require a re-post to be DEFERRED.
//! The code does not implement it. Pre-fix, drain 1 yields
//! `["A-runs","A-done","B-runs"]` (B too early) and a self-re-posting chain runs
//! 5 steps in ONE drain (the infinite-loop signature for an unconditional
//! re-post). FIX (per the card): snapshot the batch at drain ENTRY
//! (`Mutex<VecDeque<Job>>` + `mem::take`, drop the lock before running the
//! batch) so re-posts land in the next drain.
//!
//! AP#18 revert-replay: this RED is keyed to the production gap, NOT to the test
//! text. After the fix lands, reverting `main_thread.rs:108-116` to the
//! `try_recv`-loop shape must make these assertions FAIL again (the witness
//! replays the bug); the test body MUST NOT be weakened to pass against the
//! buggy code.
//!
//! DO NOT delete, `#[ignore]`, or soften this witness to make CI green — it is a
//! load-bearing RED until the fix lands, then it converts to a GREEN regression
//! seam unchanged.
//!
//! Registry: docs/build/phase5.0-hardening/INDEX.md § Witness registry →
//! p50h-01-reentrant-post-during-drain.
//! ============================================================================
//!
//! AREA: a closure run *inside* a drain that itself calls `main_thread_post`
//! must have DEFINED behavior. The spec (ARCHITECTURE.md §13.2 `MainThreadProxy::post` doc — "Enqueue `work`
//! to run on the main thread at the top of the *next* frame"; ARCHITECTURE.md §13.3
//! / CRATES.md Crate 16 Public API drain docs — drain runs "at the top of *each* frame")
//! pins the contract: a re-post during a drain is DEFERRED to the NEXT drain,
//! with NO deadlock, NO double-run, and — critically — NO same-drain re-entry
//! that an unconditional self-re-post would turn into an INFINITE loop.
//!
//! This mirrors the openapp-trace H1 dispatch-reentrancy hazard, but on the
//! QUEUE side: trace guards `IN_DISPATCH`; the queue must guard "drain consumes
//! only the jobs enqueued at drain-entry, not jobs posted during the drain."
//!
//! Band-aid-immune observable (AP#15): a shared `Mutex<Vec<&'static str>>`
//! TIMELINE the closures push ordered tokens into — a REAL ordered buffer, NOT a
//! return value of post/drain, NOT a bool flag the code flips, NOT a trace /
//! NextWake proxy. The token order is the ground truth for "which drain ran
//! which closure":
//!   - A band-aid that runs the re-posted closure in the SAME drain is caught by
//!     the timeline showing `reposted` BEFORE `drain1-end` (it must appear AFTER).
//!   - A band-aid that DROPS the re-posted closure is caught by the
//!     second-drain assertion (the token never appears).
//!   - A band-aid that double-runs it is caught by the exact-count assertion.
//!
//! The self-re-posting test (`unconditional_self_repost...`) is the
//! INFINITE-LOOP / no-deadlock witness: a closure that re-posts itself every
//! time it runs MUST advance exactly one re-post per drain (one drain = one
//! frame's worth), never spin the first drain forever. It is run on a watchdog
//! thread so a hang fails the test (RED) instead of wedging the suite.
//!
//! RUN with `--test-threads=1`: `install_spawner` writes the process-global
//! `MainThreadProxy` `OnceLock` (first install wins); serializing keeps siblings
//! from racing on the shared global slot.

use openapp_async::{drain_main_thread_queue, install_spawner, main_thread_post, Spawner};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Minimal in-test `Spawner` — `install_spawner` needs SOME `Arc<dyn Spawner>`
/// to also install the `MainThreadProxy` this witness exercises. The `spawn_*`
/// methods are never called here (only the proxy/queue path is under test).
struct QueueOnlySpawner;
impl Spawner for QueueOnlySpawner {
    fn spawn_local(&self, _fut: openapp_async::LocalBoxFuture<'static, ()>) {
        unreachable!("reentrant-drain witness never spawns a future");
    }
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("reentrant-drain witness never spawns a closure");
    }
}

/// First install wins; subsequent tests in this binary reuse the same proxy.
/// Calling more than once is harmless (OnceLock::set is a no-op after the first).
fn ensure_installed() {
    install_spawner(Arc::new(QueueOnlySpawner));
}

#[test]
fn repost_during_drain_runs_on_the_next_drain_not_this_one() {
    ensure_installed();
    let timeline: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));

    // Job A: when run, push "A" then RE-POST a Job B. Per the spec, B must NOT
    // run inside THIS drain — it is deferred to the next.
    {
        let timeline = timeline.clone();
        main_thread_post(move || {
            timeline.lock().unwrap().push("A-runs");
            let inner = timeline.clone();
            // Re-post DURING the drain (this is the re-entrant call under test).
            main_thread_post(move || {
                inner.lock().unwrap().push("B-runs");
            });
            timeline.lock().unwrap().push("A-done");
        });
    }

    // ---- FRAME 1: drain. A runs; B is RE-POSTED but (per contract) deferred. ----
    drain_main_thread_queue();
    {
        let t = timeline.lock().unwrap();
        // A ran fully this drain.
        assert_eq!(
            *t,
            vec!["A-runs", "A-done"],
            "drain 1 must run A to completion and DEFER the re-posted B to the \
             next drain (spec ARCH §13.2 MainThreadProxy::post doc, 'top of the next frame'); a \
             same-drain consumption would show 'B-runs' here"
        );
    }

    // ---- FRAME 2: drain. The re-posted B runs now (the NEXT frame). ----
    drain_main_thread_queue();
    {
        let t = timeline.lock().unwrap();
        assert_eq!(
            *t,
            vec!["A-runs", "A-done", "B-runs"],
            "the re-posted B must run on the NEXT drain — exactly once, after A"
        );
    }

    // ---- FRAME 3: nothing left; drain is a no-op (no double-run / no drop). ----
    drain_main_thread_queue();
    {
        let t = timeline.lock().unwrap();
        assert_eq!(
            t.len(),
            3,
            "after B ran on drain 2, a third drain must be a no-op (B not double-run)"
        );
    }
}

#[test]
fn no_deadlock_when_reposting_during_drain() {
    // A re-post during drain calls `MainThreadProxy::post` -> `tx.send(..)`. If
    // the drain holds the rx Mutex across `job()` AND the post path ever touched
    // that same lock, this would self-deadlock. It must complete (bounded) on a
    // watchdog thread: a hang fails the test instead of wedging the runner.
    ensure_installed();
    let done = Arc::new(AtomicBool::new(false));
    let done_w = done.clone();

    let handle = std::thread::spawn(move || {
        let timeline: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));
        {
            let timeline = timeline.clone();
            main_thread_post(move || {
                let inner = timeline.clone();
                main_thread_post(move || {
                    inner.lock().unwrap().push("reposted");
                });
            });
        }
        drain_main_thread_queue(); // re-post happens here; must not deadlock
        drain_main_thread_queue(); // reposted closure runs here
        assert_eq!(*timeline.lock().unwrap(), vec!["reposted"]);
        done_w.store(true, Ordering::SeqCst);
    });

    // Watchdog: 5s is generous for two empty drains; a deadlock blows past it.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if done.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        done.load(Ordering::SeqCst),
        "drain DEADLOCKED on a re-entrant main_thread_post (the drained closure \
         re-posted and the drain never returned within 5s)"
    );
    handle.join().expect("drain worker panicked");
}

#[test]
fn unconditional_self_repost_advances_one_per_drain_not_infinite_loop() {
    // The strongest band-aid-immunity probe: a closure that ALWAYS re-posts a
    // fresh copy of itself. If the drain consumes jobs posted during the same
    // drain (the `while let Ok(job) = rx.try_recv()` shape), the FIRST drain
    // NEVER terminates — infinite loop. The contract says each drain advances
    // the chain by EXACTLY ONE step (one re-post deferred to the next frame).
    //
    // Run on a watchdog thread so an infinite first drain fails RED here instead
    // of hanging the whole test binary.
    ensure_installed();
    let runs = Arc::new(AtomicU32::new(0));
    let finished = Arc::new(AtomicBool::new(false));

    let runs_w = runs.clone();
    let finished_w = finished.clone();
    let handle = std::thread::spawn(move || {
        // Seed the chain with ONE job that re-posts itself while a budget remains.
        const CHAIN_LEN: u32 = 5;

        fn post_self(runs: Arc<AtomicU32>, budget: u32) {
            main_thread_post(move || {
                runs.fetch_add(1, Ordering::SeqCst);
                if budget > 1 {
                    post_self(runs.clone(), budget - 1);
                }
            });
        }
        post_self(runs_w.clone(), CHAIN_LEN);

        // Each drain must advance the chain by EXACTLY ONE. If a single drain
        // consumed same-drain re-posts, this first iteration would never return
        // (with `budget == CHAIN_LEN` finite it would run CHAIN_LEN times in ONE
        // drain; with a truly-unconditional re-post it would spin forever).
        for expected in 1..=CHAIN_LEN {
            drain_main_thread_queue();
            assert_eq!(
                runs_w.load(Ordering::SeqCst),
                expected,
                "each drain must advance a self-re-posting chain by EXACTLY one \
                 step (one re-post per frame). Got more in a single drain => the \
                 drain is consuming jobs posted DURING the drain (same-drain \
                 re-entry), which for an unconditional self-re-post is an \
                 INFINITE loop"
            );
        }
        // One more drain: chain exhausted, no further runs.
        drain_main_thread_queue();
        assert_eq!(
            runs_w.load(Ordering::SeqCst),
            CHAIN_LEN,
            "chain exhausted; no extra runs"
        );
        finished_w.store(true, Ordering::SeqCst);
    });

    // Watchdog: if the first drain infinite-loops, `finished` never flips.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if finished.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        finished.load(Ordering::SeqCst),
        "a self-re-posting closure caused the drain to NOT terminate within 5s \
         (same-drain re-entry => infinite loop). runs so far = {}",
        runs.load(Ordering::SeqCst)
    );
    handle.join().expect("self-repost worker panicked");
}
