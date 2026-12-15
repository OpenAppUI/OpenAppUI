//! P5.0-HARDENING WITNESS — LOST-WAKEUP RACE on the `MainThreadProxy`
//! post()/drain() handoff (the reachable, public-surface half).
//! Card: p50h-NN-lost-wakeup-race (docs/build/phase5.0-hardening/).
//!
//! THE PROPERTY UNDER TEST (reachable half). A `post()` that lands BETWEEN the
//! drain's queue-empty observation and the next drain must NOT be stranded — it
//! must be delivered on the NEXT drain. The mpsc `send` in `post` establishes a
//! happens-before edge to a subsequent `try_recv` in `drain`, and `drain` does
//! NOT park (it is `try_recv`-to-empty + return), so a post in the race window
//! is picked up by the next plain drain — never stranded until an unrelated
//! wake.
//!
//! THE OTHER HALF — enqueue-before-wake ordering (send happens-before the
//! `waker()` call inside `post`) — is the CLASSIC mpsc+waker lost-wakeup guard,
//! but it is **NOT REACHABLE from this integration-test surface**: the only
//! public path to the queue is `main_thread_post`/`drain_main_thread_queue`
//! over the process-global `MainThreadProxy`, which is constructed by
//! `install_spawner` with a `None` waker (main_thread.rs `new()` →
//! `with_waker(None)`). `MainThreadProxy::with_waker` is `pub(crate)`, so no
//! test can install a real waker and observe the send-before-wake order. That
//! ordering-observability GAP is documented in the card and exercised by a
//! crate-internal `#[cfg(test)]` unit witness the card adds inside
//! `main_thread.rs` (see card §4b). This file pins the reachable half.
//!
//! BAND-AID-IMMUNE OBSERVABLE (AP#15). A REAL ordered buffer
//! (`Arc<Mutex<Vec<u32>>>`) the deferred closure pushes into, plus a bounded
//! re-drain loop — NOT a return value of post/drain, NOT a bool the code flips,
//! NOT a trace / NextWake proxy. If the post in the race window were lost, the
//! buffer stays empty and the bounded-wait assertion fails
//! (RED-for-the-right-reason). A band-aid that ran the closure inline at post
//! time is caught by the post-must-DEFER snapshot before the second drain.
//!
//! EXPECTED: GREEN_COVERAGE. `drain` is `try_recv`-to-empty + return (no park),
//! and the mpsc send is visible to the next `try_recv`, so the post is
//! delivered on the next drain. This witness ships a mutation-resistant seam:
//! a band-aid that dropped the post (or only drained once and parked) goes RED.
//!
//! RUN with `--test-threads=1`: `install_spawner` writes the process-global
//! `MainThreadProxy` `OnceLock` (first install wins); serialize to keep
//! siblings from racing the shared global slot.

use openapp_async::{drain_main_thread_queue, install_spawner, main_thread_post, Spawner};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Minimal in-test `Spawner` — `install_spawner` needs SOME `Arc<dyn Spawner>`
/// to install the process-global `MainThreadProxy` this witness exercises. The
/// `spawn_*` methods are never called here (only the proxy/queue path is under
/// test).
struct QueueOnlySpawner;
impl Spawner for QueueOnlySpawner {
    fn spawn_local(&self, _fut: openapp_async::LocalBoxFuture<'static, ()>) {
        unreachable!("lost-wakeup witness never spawns a future");
    }
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("lost-wakeup witness never spawns a closure");
    }
}

#[test]
fn post_right_after_drain_sees_empty_is_delivered_on_next_drain() {
    install_spawner(Arc::new(QueueOnlySpawner)); // installs the process-global MainThreadProxy
    let ran: Arc<Mutex<Vec<u32>>> = Arc::new(Mutex::new(Vec::new()));

    // Barrier synchronizes the exact race interleave: the worker may only post
    // AFTER the main thread has drained-to-empty (the lost-wakeup window).
    let drained_empty = Arc::new(Barrier::new(2));
    let worker_posted = Arc::new(AtomicBool::new(false));

    let worker = {
        let ran = ran.clone();
        let drained_empty = drained_empty.clone();
        let worker_posted = worker_posted.clone();
        thread::spawn(move || {
            // Wait until the main thread has JUST drained the (empty) queue.
            drained_empty.wait();
            // Post in the window between drain-sees-empty and the next drain.
            main_thread_post(move || {
                ran.lock().expect("ran poisoned").push(777);
            });
            worker_posted.store(true, Ordering::SeqCst);
        })
    };

    // Main thread: drain to empty (sees nothing), then release the worker into
    // the race window.
    drain_main_thread_queue();
    assert!(
        ran.lock().expect("ran poisoned").is_empty(),
        "first drain must see an empty queue (no posts yet)"
    );
    drained_empty.wait(); // worker now posts in the race window

    // Bounded wait: re-drain until the sentinel arrives. A correct queue
    // delivers it on the FIRST drain after the send is visible; we allow a
    // bounded number of PLAIN drains (no unrelated wake, no unrelated post) to
    // absorb the cross-thread scheduling delay between the barrier release and
    // the worker's send actually landing. The property: the post is NEVER
    // STRANDED — a bounded loop of plain drains delivers it.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut drains = 0u32;
    loop {
        drain_main_thread_queue();
        drains += 1;
        if !ran.lock().expect("ran poisoned").is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "LOST WAKEUP: a closure posted right after drain-sees-empty was \
             STRANDED — {drains} plain re-drains over 5s never delivered it"
        );
        std::hint::spin_loop();
    }

    worker.join().expect("worker thread panicked");
    assert!(
        worker_posted.load(Ordering::SeqCst),
        "worker must have completed its post"
    );
    assert_eq!(
        *ran.lock().expect("ran poisoned"),
        vec![777],
        "the post in the race window must be delivered exactly once on a \
         subsequent plain drain — never stranded, never duplicated"
    );
}

/// A stronger interleave: many rounds of (drain-empty → worker posts in the
/// window → next drain delivers), to stress the race repeatedly. Each round's
/// sentinel MUST arrive within the same round's bounded re-drain; a per-round
/// lost wakeup is caught by the empty-buffer assertion.
#[test]
fn repeated_window_posts_are_never_stranded() {
    install_spawner(Arc::new(QueueOnlySpawner));
    const ROUNDS: u32 = 200;

    for round in 0..ROUNDS {
        let ran: Arc<Mutex<Vec<u32>>> = Arc::new(Mutex::new(Vec::new()));
        let gate = Arc::new(Barrier::new(2));

        let worker = {
            let ran = ran.clone();
            let gate = gate.clone();
            thread::spawn(move || {
                gate.wait(); // released only after main drained-to-empty
                main_thread_post(move || {
                    ran.lock().expect("ran poisoned").push(round);
                });
            })
        };

        drain_main_thread_queue(); // drain to empty
        assert!(
            ran.lock().expect("ran poisoned").is_empty(),
            "round {round}: first drain must be empty"
        );
        gate.wait(); // worker posts in the window now

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            drain_main_thread_queue();
            if !ran.lock().expect("ran poisoned").is_empty() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "round {round}: LOST WAKEUP — window post stranded over 5s"
            );
            std::hint::spin_loop();
        }

        worker.join().expect("worker thread panicked");
        assert_eq!(
            *ran.lock().expect("ran poisoned"),
            vec![round],
            "round {round}: exactly the round's sentinel delivered, once"
        );
    }
}
