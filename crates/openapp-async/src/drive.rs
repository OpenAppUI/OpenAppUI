//! The main-thread DRIVE seam for the reference spawners.
//!
//! `spawn_local` is a **non-blocking enqueue**: the reference spawner pushes
//! the (already panic-wrapped) `!Send` future onto its thread-local executor
//! and schedules a **tick** through the existing main-thread queue
//! ([`crate::main_thread_post`]). The tick runs at the next
//! [`crate::drain_main_thread_queue`] on the main thread and polls the
//! executor forward with a bounded, non-parking budget. So awaits resume **at
//! drains, on the main thread** — `spawn_local` itself never drives, never
//! parks, never nests a `block_on`.
//!
//! Three pieces, all crate-internal:
//!
//! - [`schedule_tick`] — the wake → `post` edge. Deduplicated by a per-spawner
//!   `armed` flag (CAS) so wakes never storm the queue: at most ONE tick job
//!   is in flight at a time, and an idle app (no wakes) posts nothing. The
//!   posted job disarms the flag, then runs the thread-registered ticker; a
//!   wake landing after the disarm re-arms a fresh tick that — by the drain's
//!   snapshot-at-entry semantics — lands in the NEXT drain (the "top of the
//!   next frame" cadence).
//! - [`LocalTick`] + the `TICKER` thread-local registry — the `Send` tick job
//!   cannot capture the `!Send` executor, so the spawner registers itself
//!   (an `Rc<dyn LocalTick>`) on the main thread at each `spawn_local`, and
//!   the job resolves it back out of the thread-local at drain time (drains
//!   run on the install thread by contract, where the registration lives).
//! - [`DriveFuture`] / [`DriveWaker`] — the per-task `Waker` wrapper (the
//!   "`Waker` → `post`" seam). Every poll hands the inner future a waker
//!   that, on wake **from any thread**, first wakes the executor's own task
//!   waker (publishing readiness) and then `schedule_tick`s. Order matters:
//!   readiness must be published before the tick job that will poll for it is
//!   visible to a drain (enqueue-after-readiness ⇒ the tick cannot observe
//!   the post without observing the readiness).
//!
//! Re-arm discipline (no busy loops): a tick is scheduled ONLY by
//! `spawn_local` (a new task) or by a wake (a ready task) — plus a
//! budget-exhaustion re-arm inside the spawner's own `tick` when it provably
//! left ready work behind. A pending-but-unwoken task schedules nothing.
//!
//! Known bounds, by design: drains (and therefore ticks) MUST run on the
//! install thread — `drain_main_thread_queue` must not be called from inside
//! a spawned future (the tokio tick `block_on` would nest). Executor-internal
//! wake sources that need a parked driver thread (tokio `current_thread`
//! timers) do not fire between ticks; cross-thread wakes — the
//! composition this seam exists for, and smol's reactor-thread timers — do.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};

/// One bounded, non-parking poll round of a spawner's local executor. Run on
/// the main thread at drain time by the tick job [`schedule_tick`] posts.
pub(crate) trait LocalTick {
    /// Poll the local executor forward, budgeted; re-arm via [`schedule_tick`]
    /// if the budget expired with ready work provably remaining.
    fn tick(&self);
}

thread_local! {
    /// The CURRENT spawner's ticker on this (the install/main) thread. `Rc`
    /// (not the `Send` job) carries the `!Send` executor handle; the `Send`
    /// tick job resolves it back out HERE, at drain time, on this thread.
    /// Re-registered by every `spawn_local`, so installing a new spawner
    /// (tests) naturally supersedes the old registration.
    static TICKER: RefCell<Option<Rc<dyn LocalTick>>> = const { RefCell::new(None) };
}

/// Record `ticker` as this thread's drive target (idempotent per spawner).
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn register_ticker(ticker: Rc<dyn LocalTick>) {
    TICKER.with(|slot| {
        let mut s = slot.borrow_mut();
        let same = s.as_ref().is_some_and(|cur| Rc::ptr_eq(cur, &ticker));
        if !same {
            *s = Some(ticker);
        }
    });
}

/// Run the registered ticker, if any (called by the posted tick job, on the
/// drain thread). A missing registration is a no-op: the job outlived its
/// spawner (test teardown) and there is nothing left to drive.
#[cfg_attr(debug_assertions, inline(never))]
fn run_registered_tick() {
    let ticker = TICKER.with(|slot| slot.borrow().clone());
    if let Some(t) = ticker {
        t.tick();
    }
}

/// Schedule ONE tick through the main-thread queue, deduplicated by `armed`.
///
/// Invariant: `armed == true` ⇔ a tick job is enqueued and has not yet begun.
/// The CAS makes concurrent wakes coalesce into that single in-flight job;
/// the job disarms FIRST, so any wake during/after its poll round re-arms a
/// fresh tick for the next drain — wake-driven, never a self-posting loop.
///
/// Callable from any thread (it is the `Waker` → `post` edge); requires the
/// process-global proxy, i.e. one of the `install_spawner*` variants ran —
/// the only sanctioned way to use the reference spawners.
pub(crate) fn schedule_tick(armed: &Arc<AtomicBool>) {
    if armed
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        let armed = Arc::clone(armed);
        crate::main_thread_post(move || {
            // Disarm BEFORE polling: a wake that lands once polling has begun
            // must be able to arm the NEXT tick (its readiness might be
            // missed by the round already in progress).
            armed.store(false, Ordering::Release);
            run_registered_tick();
        });
    }
}

/// The per-task waker wrapper: wakes the executor's own task waker (so the
/// task is runnable at the next poll round) and then [`schedule_tick`]s so a
/// poll round actually happens at the next drain.
pub(crate) struct DriveWaker {
    /// The executor's task waker from the most recent poll (kept fresh by
    /// [`DriveFuture::poll`]). Behind a `Mutex`: `Waker` is `Send + Sync` and
    /// this wrapper may be woken from any thread.
    inner: Mutex<Waker>,
    /// The owning spawner's tick-dedup flag.
    armed: Arc<AtomicBool>,
}

impl Wake for DriveWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        // ORDER IS LOAD-BEARING: publish task readiness to the executor
        // FIRST, then schedule the tick. The tick job is observed by a drain
        // strictly after the post (mpsc release/acquire), which is strictly
        // after this wake — so the poll round it triggers sees the task
        // ready. The reverse order can strand a task: tick drains, finds
        // nothing ready, and the readiness lands with no tick armed.
        self.inner
            .lock()
            .expect("DriveWaker inner waker poisoned")
            .wake_by_ref();
        schedule_tick(&self.armed);
    }
}

/// Wraps the (already panic-wrapped, already located) `!Send` future so every
/// poll runs under a [`DriveWaker`]. `Unpin` (the inner future is
/// `Pin<Box<_>>`), so `poll` needs no `unsafe` projection.
pub(crate) struct DriveFuture {
    inner: crate::LocalBoxFuture<'static, ()>,
    armed: Arc<AtomicBool>,
    /// Poll counter, shared with the spawner: lets a tick detect "this round
    /// made progress" without any executor introspection (used by the tokio
    /// tick's bounded round loop).
    polls: Arc<AtomicUsize>,
    /// Cached wrapper waker (one allocation per task, refreshed per poll).
    waker: Option<Arc<DriveWaker>>,
}

impl DriveFuture {
    pub(crate) fn new(
        inner: crate::LocalBoxFuture<'static, ()>,
        armed: Arc<AtomicBool>,
        polls: Arc<AtomicUsize>,
    ) -> Self {
        DriveFuture {
            inner,
            armed,
            polls,
            waker: None,
        }
    }
}

impl Future for DriveFuture {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        // Progress signal for the tick's round loop (read on the same — main —
        // thread that runs polls; Relaxed suffices).
        this.polls.fetch_add(1, Ordering::Relaxed);

        // (Re)build the wrapper waker over the executor's CURRENT task waker.
        let drive_waker = match &this.waker {
            Some(w) => {
                let mut inner = w.inner.lock().expect("DriveWaker inner waker poisoned");
                if !inner.will_wake(cx.waker()) {
                    *inner = cx.waker().clone();
                }
                drop(inner); // release BEFORE polling — the future may wake inline
                Arc::clone(w)
            }
            None => {
                let w = Arc::new(DriveWaker {
                    inner: Mutex::new(cx.waker().clone()),
                    armed: Arc::clone(&this.armed),
                });
                this.waker = Some(Arc::clone(&w));
                w
            }
        };
        let waker = Waker::from(drive_waker);
        let mut wrapped_cx = Context::from_waker(&waker);
        this.inner.as_mut().poll(&mut wrapped_cx)
    }
}
