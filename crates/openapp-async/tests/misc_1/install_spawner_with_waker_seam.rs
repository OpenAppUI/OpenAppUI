//! ASYNC-AUDIT-FIX WITNESS (finding A3, docs/openapp-async-deficiency.md) —
//! a PUBLIC seam exists through which the runtime installs a REAL main-thread
//! waker (`install_spawner_with_waker`), `post` from a worker thread actually
//! FIRES it (ARCH §13.2: post "enqueue[s] `work` … then wake[s] the runtime's
//! main-thread waker"), and the ENQUEUE-BEFORE-WAKE ordering holds through
//! the public path.
//!
//! RED STATE (verified 2026-06-10 against commit 4c661bb): this file did NOT
//! COMPILE — `install_spawner_with_waker` did not exist. That API-absence IS
//! the A3 finding: `install_spawner` constructed the proxy with a structurally
//! `None` waker via the `pub(crate)` `with_waker`, so no production
//! configuration (and no integration test) could ever observe a wake. The
//! crate-internal unit witness (`src/main_thread.rs::tests`) pins the same
//! ordering over the `pub(crate)` ctor; THIS witness pins it over the public
//! install surface.
//!
//! Band-aid-immune observables (AP#15):
//!   - WAKE FIRES: a fire-count incremented by the REAL waker closure, once
//!     per worker-thread `main_thread_post` (not a return value, not a flag
//!     production code sets);
//!   - ENQUEUE-BEFORE-WAKE: at the instant each wake fires, the just-posted
//!     job is already VISIBLE — the waker drains and the per-post liveness
//!     bit records whether the job actually RAN inside that wake-driven
//!     drain. A wake-then-send mutation flips bit 0 false → RED;
//!   - FIFO GROUND TRUTH: the ordered run-buffer of payloads the wake-driven
//!     drains executed equals `[0..POSTS]` exactly;
//!   - NO STRANDED JOB: a trailing drain after all wakes runs nothing.
//!
//! Deliberate contract bend, documented: the waker closure calls
//! `drain_main_thread_queue()` on the POSTING thread. The drain's "main
//! thread" requirement is a frame-loop convention, not a memory-safety
//! precondition (the queue is the `Send + Sync` proxy; the jobs posted here
//! are thread-agnostic atomics). Draining inside the wake is the ONLY public
//! observation of enqueue-state at wake time — the same shape the
//! `src/main_thread.rs` unit witness uses via its `pub(crate)` seam.
//!
//! SINGLE TEST PER PROCESS: the proxy global is a first-install-wins
//! `OnceLock`; installing THE real waker requires that no other test in this
//! process has installed a proxy first. is_red = false after the A3 fix.

use openapp_async::{drain_main_thread_queue, main_thread_post};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

const POSTS: usize = 10;

#[test]
fn public_waker_seam_fires_on_post_with_enqueue_before_wake() {
    // Observables shared with the REAL waker.
    let fires = Arc::new(AtomicUsize::new(0));
    let saw_job_on_wake = Arc::new(Mutex::new(Vec::<bool>::new()));
    let ran = Arc::new(Mutex::new(Vec::<usize>::new()));

    // Install through the PUBLIC seam: the runtime-supplied waker. On every
    // fire it drains (on the firing thread — see the banner's contract-bend
    // note) and records whether the just-posted job was already visible by
    // whether it RAN (the `ran` buffer grows).
    {
        let fires = fires.clone();
        let saw = saw_job_on_wake.clone();
        let ran = ran.clone();
        openapp_async::install_spawner_with_waker(openapp_async::noop_spawner(), move || {
            fires.fetch_add(1, Ordering::SeqCst);
            let before = ran.lock().unwrap().len();
            // The load-bearing observation: a wake-driven drain must find
            // its job already enqueued (enqueue-before-wake).
            drain_main_thread_queue();
            let after = ran.lock().unwrap().len();
            saw.lock().unwrap().push(after > before);
        });
    }

    // Post POSTS jobs from a WORKER thread (the §13.3 worker→main hop). Each
    // post must fire the waker synchronously after enqueuing.
    {
        let ran = ran.clone();
        thread::spawn(move || {
            for i in 0..POSTS {
                let ran = ran.clone();
                main_thread_post(move || {
                    ran.lock().unwrap().push(i);
                });
            }
        })
        .join()
        .expect("worker thread panicked");
    }

    // (1) posting from a worker thread TRIGGERED the wake — once per post.
    assert_eq!(
        fires.load(Ordering::SeqCst),
        POSTS,
        "the runtime waker must fire exactly once per main_thread_post \
         (the §13.2 'then wakes the runtime's main-thread waker' contract)"
    );

    // (2) enqueue-before-wake through the PUBLIC path: every wake found its
    //     job already visible and ran it.
    let bits = saw_job_on_wake.lock().unwrap().clone();
    assert_eq!(bits.len(), POSTS, "one liveness bit per wake");
    assert!(
        bits.iter().all(|&b| b),
        "LOST WAKEUP through the public seam: a wake fired before its job was \
         visible to a drain. Per-post bits: {bits:?}"
    );

    // (3) FIFO ground truth: the wake-driven drains ran every posted job
    //     exactly once, in order.
    let ran_now = ran.lock().unwrap().clone();
    let expected: Vec<usize> = (0..POSTS).collect();
    assert_eq!(
        ran_now, expected,
        "wake-driven drains must run every posted job exactly once, FIFO"
    );

    // (4) nothing stranded: a trailing drain on this thread runs no extra job.
    drain_main_thread_queue();
    assert_eq!(
        ran.lock().unwrap().len(),
        POSTS,
        "a trailing drain ran extra jobs — some post was NOT delivered by its \
         own wake (stranded until an unrelated drain)"
    );
}
