//! ASYNC-AUDIT-FIX WITNESS (finding A1, docs/openapp-async-deficiency.md) —
//! the §13.2/§13.3 CANONICAL COMPOSITION completes over the REAL
//! `tokio_spawner()`: a `!Send` `spawn_local` future performs work via
//! `spawn_blocking` (a REAL off-thread hop), the worker marshals the result
//! home via `main_thread_post`, and the future RESUMES ON THE INSTALL THREAD
//! at a subsequent `drain_main_thread_queue()` — no deadlock.
//!
//! This is exactly the composition A1 proves deadlocks under the pre-fix
//! spawner: `spawn_local` parked the main thread inside
//! `block_on(local_set.run_until(handle))`, so the drain that would deliver
//! the worker's wake could never run.
//!
//! Band-aid-immune observables (AP#15):
//!   - the WORKER `ThreadId` captured inside the `spawn_blocking` closure
//!     must differ from the install thread (the hop is genuine, not staged);
//!   - the RESUME `ThreadId` captured from INSIDE the future, after the
//!     await-equivalent suspension, must equal the install thread (the
//!     load-bearing `!Send` invariant);
//!   - the awaited VALUE (42) delivered through the worker → post → drain →
//!     wake → re-poll chain must arrive intact (real data flow, not a flag);
//!   - the whole test runs under a WATCHDOG (`with_main_thread_deadline`):
//!     a deadlock fails the test instead of hanging CI.
//!
//! VERIFIED RED against the pre-fix spawner (commit 4c661bb, `--release`, 2026-06-10):
//! the watchdog fired — `spawn_local` never returned (main thread parked in
//! `block_on` while the wake sat undrained in the main-thread queue; the
//! §13.2/§13.3 deadlock A1 describes).
//! is_red = false after the drive fix. DO NOT remove the watchdog.
//!
//! SINGLE TEST PER PROCESS: a red-state deadlock permanently hangs this
//! file's runtime thread, so no other test may share the process/harness.

use openapp_async::{
    drain_main_thread_queue, install_spawner, main_thread_post, spawn_blocking, spawn_local,
};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

/// Run `f` on a fresh runtime thread; fail (return `None`) if it does not
/// finish within `deadline` — the anti-hang watchdog that turns the pre-fix
/// deadlock into a red assertion instead of a stuck CI job.
fn with_main_thread_deadline<R, F>(f: F, deadline: Duration) -> Option<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let (done_tx, done_rx) = mpsc::channel::<thread::Result<R>>();
    thread::Builder::new()
        .name("openapp-async-a1-composition-main".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            let _ = done_tx.send(result);
        })
        .expect("spawn composition test main thread");
    match done_rx.recv_timeout(deadline) {
        Ok(Ok(v)) => Some(v),
        Ok(Err(panic)) => std::panic::resume_unwind(panic),
        Err(_) => None,
    }
}

/// The `!Send` future under test (holds an `Rc` — exactly what `spawn_local`
/// exists for). First poll: stash the task `Waker`, hop to a worker via
/// `spawn_blocking`; the worker computes 42 and `main_thread_post`s a closure
/// that delivers the result and wakes the task. On resume it captures the
/// resume `ThreadId` + the value and completes.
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
        // Keep the stashed waker fresh on every poll (the executor may hand a
        // different waker between polls).
        *self.waker_slot.lock().expect("waker slot poisoned") = Some(cx.waker().clone());
        if !self.started {
            self.started = true;
            let waker_slot = self.waker_slot.clone();
            let result = self.result.clone();
            let worker_id = self.worker_id.clone();
            // REAL off-thread hop (the installed tokio blocking pool).
            spawn_blocking(move || {
                *worker_id.lock().expect("worker id poisoned") = Some(thread::current().id());
                let v: u32 = 6 * 7;
                // Marshal the result home: §13.3 — runs on the main thread at
                // drain, then wakes the awaiting task.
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
            // POST-AWAIT: runs wherever the future is RESUMED.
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
fn canonical_spawn_blocking_post_drain_composition_completes_on_install_thread() {
    let outcome = with_main_thread_deadline(
        move || {
            let install = thread::current().id();
            install_spawner(openapp_async::tokio_spawner());

            let worker_id = Arc::new(Mutex::new(None::<ThreadId>));
            let resume_id = Arc::new(Mutex::new(None::<ThreadId>));
            let got = Arc::new(Mutex::new(None::<u32>));
            let done = Arc::new(AtomicBool::new(false));

            drop(spawn_local(AwaitBlockingResult {
                started: false,
                waker_slot: Arc::new(Mutex::new(None)),
                result: Arc::new(Mutex::new(None)),
                worker_id: worker_id.clone(),
                resume_id: resume_id.clone(),
                got: got.clone(),
                done: done.clone(),
                _not_send: Rc::new(()),
            }));

            // spawn_local returned (non-blocking enqueue) — now play the frame
            // loop: drain until the composition completes, bounded.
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
        },
        Duration::from_secs(40),
    );

    let Some((install, worker_id, resume_id, got, done)) = outcome else {
        panic!(
            "DEADLOCK (A1): the §13.2/§13.3 canonical composition never finished — \
             spawn_local blocked the runtime thread (or the drain loop starved) \
             while the spawn_blocking → main_thread_post wake sat undrained"
        );
    };

    assert!(
        done,
        "the future never resumed within the drain-loop deadline — the worker's \
         posted wake did not drive a re-poll at a subsequent drain"
    );
    let worker_id = worker_id.expect("spawn_blocking closure never ran (no off-thread hop)");
    assert_ne!(
        worker_id, install,
        "the spawn_blocking work must run OFF the install thread (a real hop)"
    );
    let resume_id = resume_id.expect("post-await code never ran (future never resumed)");
    assert_eq!(
        resume_id, install,
        "post-await code MUST resume on the install thread (the !Send invariant, \
         §13.2 Critical invariant)"
    );
    assert_eq!(
        got,
        Some(42),
        "the awaited value must arrive intact through the worker → post → drain \
         → wake → re-poll chain"
    );
}
