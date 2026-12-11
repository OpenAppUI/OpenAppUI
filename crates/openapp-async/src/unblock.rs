//! `unblock` — the awaitable worker-offload bridge.
//!
//! [`unblock`] hands a `Send` closure to the [`spawn_blocking`](crate::spawn_blocking)
//! pool EAGERLY (at the call, not at first poll) and returns a future that
//! resolves on the main thread when the worker finishes. It is a thin
//! composition over two primitives this crate already ships — `spawn_blocking`
//! for the offload, plus a single shared cell woken across the worker→main hop —
//! so it adds no new dependency edge and no new global state.
//!
//! # The shared cell (one lock, no lost wakeup)
//!
//! The worker closure and the returned future share ONE `Arc<Mutex<Inner<T>>>`.
//! `Inner` holds BOTH the worker's outcome and the awaiting task's waker under
//! the SAME lock, so a poll either observes an already-published outcome or
//! installs its waker BEFORE the worker can take it — the enqueue-before-observe
//! discipline the main-thread queue uses ([`crate::main_thread`]), restated for
//! a single-shot cell. Two separate cells (slot + waker) would open a lost
//! wakeup: a poll that reads an empty slot and *then* installs its waker could be
//! overtaken by a worker that publishes the slot and fires the absent waker in
//! between, stranding the task. `Inner<T>: Send` for `T: Send`, so the handle
//! legally crosses to the worker — `Send`-on-the-payload, never on the handle,
//! exactly as [`Spawner::spawn_blocking`](crate::Spawner::spawn_blocking).
//!
//! # Panic path
//!
//! The worker catches its OWN panic (a panic payload cannot otherwise cross a
//! thread boundary) and stores it in the cell. The returned future RE-RAISES it
//! (`resume_unwind`) at the await site on the main thread, where `spawn_local`'s
//! panic isolation ([`crate::panic`]) catches it and emits `async::panic`
//! attributed to the awaiting task — the runtime survives. The worker's
//! inner catch means the outer `spawn_blocking` wrapper sees a normal return, so
//! the re-raise (not the offload site) is what emits.
//!
//! # Degradations
//!
//! Under [`noop_spawner`](crate::noop_spawner), `spawn_blocking` is synchronous,
//! so the cell is already filled before the future is first polled — the first
//! poll is `Ready` with no wake and no drain (no deadlock). Dropping the future
//! abandons the await: the worker still runs to completion (worker threads cannot
//! be preempted — the [`CancelFlag`](crate::CancelFlag) cooperative bound) and
//! its never-observed result is dropped exactly once when the last `Arc` clone
//! drops.
//!
//! # Cooperative cancel (`unblock_cancellable`)
//!
//! [`unblock_cancellable`] is the cancellable sibling:
//! its worker RECEIVES a [`CancelFlag`](crate::CancelFlag) it polls, and its
//! returned future fires that flag on `Drop`, so a disposed transfer stops leaking
//! the worker for the full timeout (the worker bails at its next cooperative poll).
//! [`unblock`] itself is unchanged — the drop-abandons-await behavior above is its
//! contract; the cooperative-cancel behavior is the new sibling.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// The single-shot shared cell between the worker closure and the returned
/// future. Both fields live under one `Mutex` so publish-then-wake cannot race a
/// poll's park-then-observe (lost-wakeup free — see the module docs).
struct Inner<T> {
    /// The worker's outcome: `None` until it finishes, then `Some(Ok(v))` on
    /// success or `Some(Err(payload))` for a caught panic.
    slot: Option<std::thread::Result<T>>,
    /// The awaiting task's most-recent waker, refreshed each poll and taken by
    /// the worker on completion.
    waker: Option<Waker>,
}

/// Offload a `Send` closure to the [`spawn_blocking`](crate::spawn_blocking) pool
/// and await its result on the main thread.
///
/// `work` is dispatched EAGERLY — at THIS call, not at first poll. Under
/// [`noop_spawner`](crate::noop_spawner) (synchronous `spawn_blocking`) it runs
/// inline here, so the returned future is `Ready` on its first poll — no
/// deadlock. Worker completion wakes the awaiting task through the standard
/// cross-thread waker path (the drive seam). A panic in `work` is caught on
/// the worker and re-raised (`resume_unwind`) in the awaiting task on the main
/// thread, where `spawn_local`'s isolation emits `async::panic` and the runtime
/// survives. Dropping the returned future abandons the await; the worker runs to
/// completion and its result is dropped.
///
/// This is the future-returning half of the channel-bridge carve-out: it needs
/// no `openapp-signals` edge. First consumer: `openapp-net::fetch` (Crate 23).
/// For a worker that can be cooperatively cancelled by dropping the returned
/// future, use the sibling [`unblock_cancellable`].
///
/// Each example owns its runtime thread.
/// ```standalone_crate
/// # use openapp_async::{install_spawner, noop_spawner, unblock};
/// # install_spawner(noop_spawner());
/// // Under noop_spawner the offload runs synchronously, so the future is ready
/// // immediately — no runtime needed to observe the value in a doctest.
/// let fut = unblock(|| 6 * 7);
/// # let _ = fut; // in a real app: `let answer = unblock(|| 6 * 7).await;`
/// ```
#[track_caller]
pub fn unblock<T, F>(work: F) -> impl Future<Output = T> + 'static
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    dispatch(work)
}

/// The single eager dispatch and panic-publication path for both entry points.
#[track_caller]
fn dispatch<T, F>(work: F) -> Unblock<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let shared = Arc::new(Mutex::new(Inner {
        slot: None,
        waker: None,
    }));
    let worker = Arc::clone(&shared);
    // EAGER dispatch: hand `work` to the blocking pool NOW (at the call, not at
    // first poll). Under noop_spawner this runs synchronously here, filling the
    // cell before the returned future is ever polled.
    crate::spawn_blocking(move || {
        // Catch the worker's panic so its payload can marshal to the await site
        // (a panic cannot otherwise cross the thread boundary). This inner catch
        // means the outer spawn_blocking wrapper sees a normal return, so the
        // re-raise at the await site — not this worker — is what emits
        // async::panic, attributed to the awaiting task rather than the offload.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        // Publish the outcome under the lock, THEN take + wake: readiness is
        // visible before the wake schedules the poll that reads it.
        let waker = {
            let mut inner = worker.lock().expect("unblock cell poisoned");
            inner.slot = Some(outcome);
            inner.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    });
    Unblock { shared }
}

/// The future returned by [`unblock`]. Private — callers see only
/// `impl Future<Output = T>`. Holds only the shared cell, so it is `Unpin`.
struct Unblock<T> {
    shared: Arc<Mutex<Inner<T>>>,
}

impl<T> Future for Unblock<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let mut inner = self.shared.lock().expect("unblock cell poisoned");
        match inner.slot.take() {
            Some(Ok(v)) => Poll::Ready(v),
            Some(Err(panic)) => {
                // Drop the guard BEFORE unwinding so the re-raise never unwinds
                // through the held lock. The awaiting task's spawn_local
                // isolation catches this and emits async::panic (§13.3).
                drop(inner);
                std::panic::resume_unwind(panic)
            }
            None => {
                // Refresh the waker under the SAME lock the worker publishes
                // under → no lost wakeup. Park.
                if !matches!(&inner.waker, Some(w) if w.will_wake(cx.waker())) {
                    inner.waker = Some(cx.waker().clone());
                }
                Poll::Pending
            }
        }
    }
}

/// Cooperatively-cancellable sibling of [`unblock`].
///
/// The worker RECEIVES a [`CancelFlag`](crate::CancelFlag) it polls
/// ([`is_cancelled`](crate::CancelFlag::is_cancelled)) to bail early, and
/// DROPPING the returned future fires that flag — so a disposed fetch stops
/// leaking its [`spawn_blocking`](crate::spawn_blocking) worker for the full
/// timeout: the worker observes the flag at its next cooperative poll (the
/// `openapp-net` chunked-read loop) and returns. A worker that never polls the
/// flag still runs to completion (worker threads cannot be preempted — the
/// cooperative bound, same as [`spawn_blocking_cancellable`](crate::spawn_blocking_cancellable)).
///
/// This shares [`unblock`]'s eager dispatch and delegates polling to its future,
/// preserving the same single-lock cell and re-raise-at-await panic path — so the worker's panic is attributed to the
/// awaiting task exactly as [`unblock`]. It deliberately does NOT compose over
/// [`spawn_blocking_cancellable`](crate::spawn_blocking_cancellable): that helper
/// emits `async::panic` on the worker and returns normally, which would strand
/// this cell (the future would never resolve). It reuses only the [`CancelFlag`](crate::CancelFlag)
/// TYPE, not that fn.
///
/// The returned future's `Drop` fires `cancel()` UNCONDITIONALLY (best-effort,
/// idempotent, a no-op if the worker already resolved), unlike
/// [`CancelHandle::cancel_on_drop`](crate::CancelHandle::cancel_on_drop)'s
/// armed-only drop — a disposed transfer is always cancellable and there is no
/// fire-and-forget arming to preserve.
///
/// The async layer stays generic on the
/// worker output `T`; `openapp-net::fetch` instantiates `T = Result<Response,
/// NetError>` and returns `Err(NetError::Cancelled)` when it observes the flag.
/// First consumer: `openapp-net::fetch`.
#[track_caller]
pub fn unblock_cancellable<T, F>(work: F) -> impl Future<Output = T> + 'static
where
    T: Send + 'static,
    F: FnOnce(crate::CancelFlag) -> T + Send + 'static,
{
    let flag = crate::CancelFlag::new();
    let worker_flag = flag.clone();
    let inner = dispatch(move || work(worker_flag));
    UnblockCancellable { inner, flag }
}

/// The future returned by [`unblock_cancellable`]. Private — callers see only
/// `impl Future<Output = T>`. Holds the shared cell (so it is `Unpin`) plus the
/// [`CancelFlag`](crate::CancelFlag) clone its `Drop` fires.
#[must_use = "Dropping this future cancels the worker; await it or retain it until completion"]
struct UnblockCancellable<T> {
    inner: Unblock<T>,
    flag: crate::CancelFlag,
}

impl<T> Future for UnblockCancellable<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        Pin::new(&mut self.get_mut().inner).poll(cx)
    }
}

impl<T> Drop for UnblockCancellable<T> {
    fn drop(&mut self) {
        // Best-effort cooperative cancel: fire the flag so a still-running worker
        // observes `is_cancelled()` at its next between-chunk poll (the 05b read
        // loop) and bails, instead of leaking the worker for the full timeout.
        // Unconditional (unlike `CancelHandle::cancel_on_drop`) — a disposed
        // transfer is always cancellable. Idempotent + a no-op if the worker
        // already resolved; never a double-drop, never a panic.
        self.flag.cancel();
    }
}
