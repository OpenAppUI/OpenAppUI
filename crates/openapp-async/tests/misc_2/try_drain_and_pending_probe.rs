//! ASYNC-AUDIT-FIX WITNESS (finding A2, docs/openapp-async-deficiency.md) —
//! the two non-panicking frame-loop seams the `openapp-widget` runtime wiring
//! consumes exist and behave:
//!
//! - [`openapp_async::try_drain_main_thread_queue`] — the drain the widget
//!   frame loop calls at the top of every `Runtime::tick` (ARCH §13.3 "the
//!   same slot that drains queued widget drops"). Unlike
//!   [`openapp_async::drain_main_thread_queue`] (which panics when no
//!   `install_spawner*` variant has run), it must be a quiet no-op for apps
//!   that never installed a spawner — every frame of every app crosses this
//!   call, installed or not.
//! - [`openapp_async::has_queued_main_thread_work`] — the cheap pending-work
//!   probe `WidgetApp::about_to_wait` ORs into its `NextWake` decision (the
//!   ARCH §12.2 one-state wake path): a worker-thread `main_thread_post`
//!   must make the next `about_to_wait` schedule a frame, whose drain then
//!   runs the posted work.
//!
//! RED STATE (verified 2026-06-10 against commit 6127d37): this file did NOT
//! COMPILE — neither `try_drain_main_thread_queue` nor
//! `has_queued_main_thread_work` existed (E0425). That API-absence is the
//! frame-loop half of A2: `drain_main_thread_queue` panics on a missing
//! proxy, so the widget runtime could not call it unconditionally, and no
//! probe existed for the wake decision.
//!
//! Band-aid-immune observables (AP#15):
//!   - PRE-INSTALL NO-PANIC: `try_drain_main_thread_queue()` returns `false`
//!     (and does not panic) before any install — pinned FIRST, in the same
//!     process, before the install below makes the state unreachable;
//!   - PROBE TRACKS THE QUEUE: `has_queued_main_thread_work()` is `false`
//!     pre-install and post-drain, and `true` between a worker-thread post
//!     and the drain that consumes it (observed from BOTH the posting worker
//!     and the install thread — the probe is the cross-thread wake hint);
//!   - REAL WORK RUNS: the drain executes the posted closures FIFO on the
//!     calling (install) thread — an ordered run-buffer of payloads, not a
//!     flag.
//!
//! SINGLE TEST PER PROCESS: the proxy global is a first-install-wins
//! `OnceLock`, and the pre-install observations are only reachable before
//! the install — so the three phases live in ONE `#[test]` fn, in order.
//! is_red = false after the A2 fix.

use openapp_async::{
    has_queued_main_thread_work, install_spawner, main_thread_post, noop_spawner,
    try_drain_main_thread_queue,
};
use std::sync::{Arc, Mutex};
use std::thread::{self, ThreadId};

const POSTS: usize = 8;

#[test]
fn try_drain_is_noop_pre_install_and_probe_tracks_queue() {
    // ── Phase 1: BEFORE any install_spawner* variant has run. ──────────
    //
    // The frame-loop contract: every app's every frame calls the try_
    // drain, spawner installed or not. Pre-install it must be a quiet
    // no-op (`false`), never the `drain_main_thread_queue` panic.
    assert!(
        !try_drain_main_thread_queue(),
        "try_drain_main_thread_queue must return false (no proxy installed), \
         not panic — the openapp-widget frame loop calls it unconditionally"
    );
    assert!(
        !has_queued_main_thread_work(),
        "has_queued_main_thread_work must be false before any install"
    );

    // ── Phase 2: install, post from a worker, observe the probe. ───────
    install_spawner(noop_spawner());
    let install_thread = thread::current().id();

    assert!(
        !has_queued_main_thread_work(),
        "freshly installed proxy carries an empty queue"
    );

    let ran: Arc<Mutex<Vec<(usize, ThreadId)>>> = Arc::new(Mutex::new(Vec::new()));
    let worker_saw_pending = {
        let ran = ran.clone();
        thread::spawn(move || {
            for i in 0..POSTS {
                let ran = ran.clone();
                main_thread_post(move || {
                    ran.lock().unwrap().push((i, thread::current().id()));
                });
            }
            // The probe is the cross-thread wake hint: the POSTING worker
            // must observe its own enqueued work as pending.
            has_queued_main_thread_work()
        })
        .join()
        .expect("worker thread panicked")
    };
    assert!(
        worker_saw_pending,
        "a worker that just posted must observe has_queued_main_thread_work() \
         == true (enqueue is published before the probe reads it)"
    );
    assert!(
        has_queued_main_thread_work(),
        "the install thread must observe the worker's queued posts as pending \
         (this is the bit WidgetApp::about_to_wait turns into NextWake::Soon)"
    );
    assert!(
        ran.lock().unwrap().is_empty(),
        "post DEFERS: nothing may run before the drain (§13.3)"
    );

    // ── Phase 3: drain consumes the queue; probe resets. ───────────────
    assert!(
        try_drain_main_thread_queue(),
        "try_drain_main_thread_queue must return true once a proxy is installed"
    );
    let ran_now = ran.lock().unwrap().clone();
    let expected: Vec<usize> = (0..POSTS).collect();
    assert_eq!(
        ran_now.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        expected,
        "the drain must run every posted job exactly once, FIFO per posting \
         thread"
    );
    assert!(
        ran_now.iter().all(|(_, tid)| *tid == install_thread),
        "drained jobs run on the CALLING (install) thread — the worker→main \
         hop completes at the drain"
    );
    assert!(
        !has_queued_main_thread_work(),
        "after the drain consumed everything the probe must read false again \
         (an idle app schedules no frames)"
    );
}
