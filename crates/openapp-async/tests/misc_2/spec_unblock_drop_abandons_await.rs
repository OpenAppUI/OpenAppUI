//! Phase 7.4 · C1 WITNESS W5 — dropping the `unblock` future abandons the
//! await: the worker RUNS TO COMPLETION and its never-observed result is dropped
//! EXACTLY once, with no panic (ARCHITECTURE.md §13.3; worker threads cannot be
//! preempted — the `CancelFlag` cooperative bound).
//!
//! A `DropSpy` result whose `Drop` bumps a per-test counter is produced by
//! `work`; the future is dropped BEFORE any poll. Under BOTH `noop_spawner`
//! (synchronous) and a real off-thread hop, the worker still runs (`RAN`) and
//! the result drops exactly once (`DROP_COUNT == 1`) — no leak, no double-drop.
//! A separate sub-case drops a future whose `work` PANICS and asserts NO
//! `async::panic` (an abandoned panic outcome is dropped, never re-raised — only
//! the await-site re-raise emits, and there is no await here).
//!
//! Band-aid-immune observables (AP#15): a real `RAN` effect + a real drop count
//! of a real value + the absence of a trace record.
//!
//!   - Leaking the result (`DROP_COUNT == 0`), double-dropping (`== 2`), or
//!     re-raising an abandoned panic (an `async::panic` appears) → RED.
//!
//! is_red = false after the fix. Singleton worker + `shared_lock`
//! (`--test-threads=1`).

use openapp_async::{
    drain_main_thread_queue, install_spawner, noop_spawner, unblock, LocalBoxFuture, Spawner,
};
use openapp_trace::{TestSubscriber, TraceKind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

// ----- thread + serialization harness (mirrors the seam witnesses) ---------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

// ----- a spawner whose spawn_blocking is a real (unjoined) off-thread hop ----

struct RealHopSpawner;

impl Spawner for RealHopSpawner {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        panic!("RealHopSpawner: spawn_local unused by this witness");
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        // Fire-and-forget real hop: the worker keeps running after the future is
        // dropped on the main thread.
        thread::spawn(work);
    }
}

// ----- the DropSpy result ---------------------------------------------------

/// A `Send` result whose `Drop` bumps a per-test counter — the real
/// exactly-once observable.
struct DropSpy {
    counter: Arc<AtomicUsize>,
}

impl Drop for DropSpy {
    fn drop(&mut self) {
        self.counter.fetch_add(1, Ordering::SeqCst);
    }
}

// ----- arm 1: noop (synchronous) --------------------------------------------

#[test]
fn drop_before_poll_worker_completes_result_dropped_once_noop() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (ran, drop_count) = with_main_thread(|| {
        install_spawner(noop_spawner());
        let ran = Arc::new(AtomicBool::new(false));
        let counter = Arc::new(AtomicUsize::new(0));
        let r = ran.clone();
        let c = counter.clone();

        let fut = unblock(move || {
            r.store(true, Ordering::SeqCst);
            DropSpy { counter: c }
        });
        // Under noop the worker already ran synchronously; drop UNPOLLED.
        drop(fut);

        (ran.load(Ordering::SeqCst), counter.load(Ordering::SeqCst))
    });

    assert!(
        ran,
        "the worker runs to completion even though the future is dropped unpolled"
    );
    assert_eq!(
        drop_count, 1,
        "the never-observed result is dropped EXACTLY once (no leak, no double-drop)"
    );
}

// ----- arm 2: real off-thread hop -------------------------------------------

#[test]
fn drop_before_poll_worker_completes_result_dropped_once_real_hop() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (ran, drop_count) = with_main_thread(|| {
        install_spawner(Arc::new(RealHopSpawner));
        let ran = Arc::new(AtomicBool::new(false));
        let counter = Arc::new(AtomicUsize::new(0));
        let r = ran.clone();
        let c = counter.clone();

        let fut = unblock(move || {
            r.store(true, Ordering::SeqCst);
            DropSpy { counter: c }
        });
        // Drop the future BEFORE polling while the worker (a real off-thread hop)
        // is still running — it must run to completion and drop its result once.
        drop(fut);

        // Wait (bounded) for the worker to finish + the result to drop.
        let deadline = Instant::now() + Duration::from_secs(10);
        while counter.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }

        (ran.load(Ordering::SeqCst), counter.load(Ordering::SeqCst))
    });

    assert!(
        ran,
        "the worker runs to completion even though the future was dropped mid-flight"
    );
    assert_eq!(
        drop_count, 1,
        "the never-observed result is dropped EXACTLY once (no leak, no double-drop, \
         and drop did not deadlock on the worker)"
    );
}

// ----- arm 3: abandoned PANIC outcome emits no async::panic ------------------

#[test]
fn drop_abandons_panicking_worker_emits_no_async_panic() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let count = with_main_thread(|| {
        install_spawner(noop_spawner());
        let sub = TestSubscriber::install();

        // The worker panics; its outcome is stored as `Err` in the cell. Drop the
        // future WITHOUT polling → the payload is dropped, NEVER `resume_unwind`d.
        let fut = unblock(|| -> () { panic!("boom") });
        drop(fut);
        drain_main_thread_queue(); // nothing should have been posted

        sub.subscriber()
            .records()
            .into_iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "async::panic")
            .count()
    });

    assert_eq!(
        count, 0,
        "an ABANDONED panic outcome is dropped, never re-raised — no async::panic \
         (only the await-site re-raise emits, and there is no await here)"
    );
}
