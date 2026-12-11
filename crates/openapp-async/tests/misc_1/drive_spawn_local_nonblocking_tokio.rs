//! ASYNC-AUDIT-FIX WITNESS (finding A1, docs/openapp-async-deficiency.md) —
//! the REAL `tokio_spawner()` `spawn_local` is a NON-BLOCKING ENQUEUE
//! (ARCHITECTURE.md §13.2 "Critical invariant": *awaits do not block the UI*),
//! and re-entrant `spawn_local` (from inside a spawned future) is legal.
//!
//! Unlike `tests/await_resumes_on_main_thread.rs` (which proves the invariant
//! over an in-test driving spawner), these witnesses pin the contract over the
//! SHIPPED `openapp_async::tokio_spawner()` — the gap A1 documents.
//!
//! Band-aid-immune observables (AP#15):
//!
//!   - WITNESS 1: two `Arc<AtomicBool>`s flipped from INSIDE the spawned
//!     future (`polled` at first poll, `completed` after a suspension). The
//!     facts are their values AT REAL INSTANTS: at `spawn_local`-return
//!     (must both be `false` — no inline poll, no inline drive), after an
//!     idle window with NO drain (still `false` — nothing but the drain
//!     resumes the future), and after a bounded drain loop (`true` — the
//!     future genuinely completes at drains). Not return values, not flags
//!     production code sets, not trace proxies.
//!   - WITNESS 2: `outer_ran`/`inner_ran` flipped from inside an outer future
//!     and an inner future the outer spawns RE-ENTRANTLY via `spawn_local`.
//!     Both must flip within a bounded drain loop. The pre-fix tokio spawner
//!     panicked here (nested `block_on` on the same `current_thread` runtime,
//!     "Cannot start a runtime from within a runtime"), which the panic-
//!     isolation wrapper swallows — so the immune observable is the REAL
//!     executed-work bits, which stay `false` on that path.
//!
//! VERIFIED RED against the pre-fix spawner (commit 4c661bb, `--release`, 2026-06-10):
//!   - WITNESS 1 failed `polled/completed must be false at spawn_local return`
//!     — the old `block_on(local_set.run_until(handle))` drove the future to
//!     completion INSIDE `spawn_local` (both bits already `true` at return).
//!   - WITNESS 2 failed `outer future never ran to completion` — the nested
//!     `block_on` panic aborted the outer task (caught by the panic wrapper)
//!     and stranded the inner task forever.
//! is_red = false after the drive fix (tick-at-drain via the main-thread
//! queue). DO NOT revert to asserting completion-inside-`spawn_local`.
//!
//! Thread discipline: `install_spawner` + every spawn + every drain run on a
//! SINGLETON worker thread via [`with_main_thread`], serialized by
//! [`shared_lock`] — the house seam-witness harness (release-safe: no debug
//! assertions needed).

use openapp_async::{drain_main_thread_queue, install_spawner, spawn_local};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll};
use std::thread;
use std::time::{Duration, Instant};

// ----- thread + serialization harness (mirrors the seam witnesses) ---------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

/// A future that returns `Pending` exactly once (waking itself immediately) —
/// one genuine on-runtime suspension + resume.
#[derive(Default)]
struct YieldOnce {
    yielded: bool,
}

impl Future for YieldOnce {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.yielded {
            Poll::Ready(())
        } else {
            self.yielded = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
}

// ----- WITNESS 1: spawn_local returns BEFORE the future is polled ----------

#[test]
fn tokio_spawn_local_is_a_nonblocking_enqueue_resumed_at_drains() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let outcome = with_main_thread(move || {
        install_spawner(openapp_async::tokio_spawner());

        let polled = Arc::new(AtomicBool::new(false));
        let completed = Arc::new(AtomicBool::new(false));

        let not_send = Rc::new(()); // make the future genuinely !Send
        let p = polled.clone();
        let c = completed.clone();
        drop(spawn_local(async move {
            let _ns = not_send;
            p.store(true, Ordering::SeqCst);
            YieldOnce::default().await; // one real suspension
            c.store(true, Ordering::SeqCst);
        }));

        // (a) NON-BLOCKING ENQUEUE: spawn_local returned without polling the
        //     future at all (let alone driving it to completion).
        let polled_at_return = polled.load(Ordering::SeqCst);
        let completed_at_return = completed.load(Ordering::SeqCst);

        // (b) NOTHING BUT THE DRAIN DRIVES IT: an idle window with no drain
        //     must not make progress (no hidden background drive thread).
        thread::sleep(Duration::from_millis(50));
        let polled_after_idle = polled.load(Ordering::SeqCst);

        // (c) LIVENESS: a bounded drain loop completes the future ON this
        //     (install) thread — awaits resume at drains.
        let deadline = Instant::now() + Duration::from_secs(20);
        while !completed.load(Ordering::SeqCst) && Instant::now() < deadline {
            drain_main_thread_queue();
            thread::sleep(Duration::from_millis(1));
        }

        (
            polled_at_return,
            completed_at_return,
            polled_after_idle,
            polled.load(Ordering::SeqCst),
            completed.load(Ordering::SeqCst),
        )
    });

    let (polled_at_return, completed_at_return, polled_after_idle, polled_final, completed_final) =
        outcome;

    assert!(
        !polled_at_return && !completed_at_return,
        "tokio_spawner spawn_local must be a NON-BLOCKING ENQUEUE: it returned \
         with polled={polled_at_return} completed={completed_at_return} — the \
         future was driven inside spawn_local (A1: blocks the UI thread)"
    );
    assert!(
        !polled_after_idle,
        "the future made progress with NO drain — something other than \
         drain_main_thread_queue() is driving spawn_local futures"
    );
    assert!(
        polled_final && completed_final,
        "the spawned future never completed within the deadline under a drain \
         loop (polled={polled_final} completed={completed_final}) — \
         spawn_local futures must resume and finish at drains"
    );
}

// ----- WITNESS 2: re-entrant spawn_local does not panic / strand -----------

#[test]
fn tokio_spawn_local_reentrant_from_inside_a_spawned_future_completes_both() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let outcome = with_main_thread(move || {
        install_spawner(openapp_async::tokio_spawner());

        let outer_ran = Arc::new(AtomicBool::new(false));
        let inner_ran = Arc::new(AtomicBool::new(false));

        let not_send = Rc::new(());
        let o = outer_ran.clone();
        let i = inner_ran.clone();
        drop(spawn_local(async move {
            let _ns = not_send;
            // RE-ENTRANT spawn (§13.2: "trivial inside any widget event
            // handler, effect, or initializer"). The pre-fix tokio spawner
            // panicked here with a nested block_on.
            let inner_not_send = Rc::new(());
            drop(spawn_local(async move {
                let _ns = inner_not_send;
                i.store(true, Ordering::SeqCst);
            }));
            o.store(true, Ordering::SeqCst);
        }));

        let deadline = Instant::now() + Duration::from_secs(20);
        while !(outer_ran.load(Ordering::SeqCst) && inner_ran.load(Ordering::SeqCst))
            && Instant::now() < deadline
        {
            drain_main_thread_queue();
            thread::sleep(Duration::from_millis(1));
        }

        (
            outer_ran.load(Ordering::SeqCst),
            inner_ran.load(Ordering::SeqCst),
        )
    });

    let (outer, inner) = outcome;
    assert!(
        outer,
        "outer future never ran to completion — re-entrant spawn_local \
         panicked or stranded the outer task (A1: nested block_on)"
    );
    assert!(
        inner,
        "re-entrantly spawned inner future never ran — it was stranded on the \
         executor with nothing driving it (A1)"
    );
}
