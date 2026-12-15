//! ASYNC-AUDIT-FIX WITNESS (finding A1, docs/openapp-async-deficiency.md) —
//! the REAL `smol_spawner()` honors the §13.2 contract: `spawn_local` is a
//! NON-BLOCKING ENQUEUE (no inline poll), and a future that suspends is
//! RESUMED at subsequent `drain_main_thread_queue()` calls — the pre-fix smol
//! spawner drove a future to its FIRST suspension inside `spawn_local`
//! (`spawn(..).detach()` + `while try_tick() {}`) and then stranded it
//! forever (nothing ever ticked the `LocalExecutor` again).
//!
//! Band-aid-immune observables (AP#15): same shape as the tokio composition
//! witness — real `ThreadId`s captured inside the spawn_blocking closure and
//! inside the resumed future, the awaited value (42) carried through the
//! worker → `main_thread_post` → drain → wake → re-poll chain, and `polled`/
//! `completed` bits flipped from inside the future sampled at real instants.
//!
//! VERIFIED RED against the pre-fix spawner (commit 4c661bb, 2026-06-10, `--release
//! --features smol`):
//!   - WITNESS 1 failed `polled must be false at spawn_local return` — the
//!     old `while try_tick() {}` polled the future INSIDE `spawn_local`.
//!   - WITNESS 2 failed the liveness deadline — the worker's posted wake made
//!     the task ready on the `LocalExecutor`, but nothing ever ticked it
//!     again: the future was stranded after its first suspension (A1).
//! is_red = false after the drive fix (tick-at-drain via the main-thread
//! queue). DO NOT revert to ticking only inside `spawn_local`.
//!
//! Thread discipline: singleton worker thread + [`shared_lock`] (the house
//! seam-witness harness); neither witness can hang the worker even when red
//! (the drain loops are deadline-bounded).

use openapp_async::{
    drain_main_thread_queue, install_spawner, main_thread_post, spawn_blocking, spawn_local,
};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, Waker};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

// ----- thread + serialization harness (mirrors the seam witnesses) ---------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

// ----- WITNESS 1: spawn_local returns BEFORE the future is polled ----------

#[test]
fn smol_spawn_local_is_a_nonblocking_enqueue() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let outcome = with_main_thread(move || {
        install_spawner(openapp_async::smol_spawner());

        let polled = Arc::new(AtomicBool::new(false));
        let completed = Arc::new(AtomicBool::new(false));

        let not_send = Rc::new(());
        let p = polled.clone();
        let c = completed.clone();
        spawn_local(async move {
            let _ns = not_send;
            p.store(true, Ordering::SeqCst);
            c.store(true, Ordering::SeqCst);
        });

        // NON-BLOCKING ENQUEUE: no inline poll inside spawn_local (the
        // pre-fix smol spawner try_tick'ed the future here).
        let polled_at_return = polled.load(Ordering::SeqCst);

        // LIVENESS: the future runs at drains.
        let deadline = Instant::now() + Duration::from_secs(20);
        while !completed.load(Ordering::SeqCst) && Instant::now() < deadline {
            drain_main_thread_queue();
            thread::sleep(Duration::from_millis(1));
        }

        (polled_at_return, completed.load(Ordering::SeqCst))
    });

    let (polled_at_return, completed_final) = outcome;
    assert!(
        !polled_at_return,
        "smol_spawner spawn_local must be a NON-BLOCKING ENQUEUE: the future \
         was polled inside spawn_local (A1: inline drive on the UI thread)"
    );
    assert!(
        completed_final,
        "the spawned future never ran within the drain-loop deadline — \
         spawn_local futures must be driven at drains"
    );
}

// ----- WITNESS 2: resume-after-suspension liveness (canonical composition) --

/// Same `!Send` composition future as the tokio witness: first poll stashes
/// the waker and hops to a worker; the worker posts the result + wake home;
/// the resume captures `ThreadId` + value.
struct AwaitBlockingResult {
    started: bool,
    waker_slot: Arc<Mutex<Option<Waker>>>,
    result: Arc<Mutex<Option<u32>>>,
    worker_id: Arc<Mutex<Option<ThreadId>>>,
    resume_id: Arc<Mutex<Option<ThreadId>>>,
    got: Arc<Mutex<Option<u32>>>,
    done: Arc<AtomicBool>,
    _not_send: Rc<()>,
}

impl Future for AwaitBlockingResult {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        *self.waker_slot.lock().expect("waker slot poisoned") = Some(cx.waker().clone());
        if !self.started {
            self.started = true;
            let waker_slot = self.waker_slot.clone();
            let result = self.result.clone();
            let worker_id = self.worker_id.clone();
            spawn_blocking(move || {
                *worker_id.lock().expect("worker id poisoned") = Some(thread::current().id());
                let v: u32 = 6 * 7;
                main_thread_post(move || {
                    *result.lock().expect("result poisoned") = Some(v);
                    if let Some(w) = waker_slot.lock().expect("waker slot poisoned").take() {
                        w.wake();
                    }
                });
            });
            return Poll::Pending;
        }
        if let Some(v) = self.result.lock().expect("result poisoned").take() {
            *self.resume_id.lock().expect("resume id poisoned") = Some(thread::current().id());
            *self.got.lock().expect("got poisoned") = Some(v);
            self.done.store(true, Ordering::SeqCst);
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

#[test]
fn smol_future_resumes_after_suspension_at_drains() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let outcome = with_main_thread(move || {
        let install = thread::current().id();
        install_spawner(openapp_async::smol_spawner());

        let worker_id = Arc::new(Mutex::new(None::<ThreadId>));
        let resume_id = Arc::new(Mutex::new(None::<ThreadId>));
        let got = Arc::new(Mutex::new(None::<u32>));
        let done = Arc::new(AtomicBool::new(false));

        spawn_local(AwaitBlockingResult {
            started: false,
            waker_slot: Arc::new(Mutex::new(None)),
            result: Arc::new(Mutex::new(None)),
            worker_id: worker_id.clone(),
            resume_id: resume_id.clone(),
            got: got.clone(),
            done: done.clone(),
            _not_send: Rc::new(()),
        });

        let deadline = Instant::now() + Duration::from_secs(25);
        while !done.load(Ordering::SeqCst) && Instant::now() < deadline {
            drain_main_thread_queue();
            thread::sleep(Duration::from_millis(1));
        }

        let worker = *worker_id.lock().expect("worker id poisoned");
        let resume = *resume_id.lock().expect("resume id poisoned");
        let value = *got.lock().expect("got poisoned");
        let finished = done.load(Ordering::SeqCst);
        (install, worker, resume, value, finished)
    });

    let (install, worker_id, resume_id, got, done) = outcome;
    assert!(
        done,
        "STRANDED FUTURE (A1): the worker's posted wake made the task ready \
         but nothing ever ticked the LocalExecutor again — the future never \
         resumed after its first suspension"
    );
    let worker_id = worker_id.expect("spawn_blocking closure never ran (no off-thread hop)");
    assert_ne!(
        worker_id, install,
        "the spawn_blocking work must run OFF the install thread (a real hop)"
    );
    let resume_id = resume_id.expect("post-await code never ran (future never resumed)");
    assert_eq!(
        resume_id, install,
        "post-await code MUST resume on the install thread (the !Send invariant)"
    );
    assert_eq!(got, Some(42), "the awaited value must arrive intact");
}
