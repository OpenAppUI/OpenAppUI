//! Cooperative cancellation substrate for the spawner free fns (the
//! foundation the `AsyncResource` add-on builds on).
//!
//! Two pieces, both crate-internal here (the *public* handle/flag types live in
//! [`crate::lib`] beside the free fns so the `#![deny(missing_docs)]` surface is
//! discoverable there):
//!
//! - [`CancelState`] — the shared cancel cell a [`crate::CancelHandle`] and the
//!   spawned task's [`CancellableFuture`] both hold an `Arc` of. It carries the
//!   `cancelled` request bit (`AtomicBool`, `Send + Sync` — it is set from the
//!   handle and read on the drive thread) plus the task's most-recent `Waker`,
//!   so requesting cancellation can WAKE the suspended task to re-poll and shed
//!   it.
//! - [`CancellableFuture`] — the wrapper inserted by the free fn `spawn_local`
//!   BETWEEN the user future (already wrapped by [`crate::panic::wrap_future`])
//!   and the reference spawner's drive wrapper. It implements the dossier's
//!   exact **"cancel at next await"** semantics:
//!
//!     * the inner future is polled normally; if it COMPLETES in a poll it
//!       completes regardless of any cancel request (a future with no await —
//!       e.g. the 100k-soak's `async { counter += 1 }` — runs to completion even
//!       if its handle was already dropped, because it never suspends), and
//!     * a future that has SUSPENDED at an await at least once and then has its
//!       cancel requested is, on its next poll, **shed without being polled
//!       again** — the inner future is dropped (running its captured `Drop`s)
//!       and the work after the suspended await never runs.
//!
//! # Why a cooperative flag and NOT tokio `abort()` / dropping the smol `Task`
//!
//! The reference executors' native cancellation (`tokio::task::JoinHandle::abort`
//! / dropping a `smol::Task`) cancels a task **even before its first poll** — so
//! a handle dropped in statement form (`spawn_local(fut);`, the temporary handle
//! dropped at the `;` BEFORE the first drain) would kill a not-yet-polled task,
//! and every existing fire-and-forget caller (the soak, the acceptance suite,
//! the thread-affinity suite) would stop running its futures. The cooperative
//! flag instead lets a task run **up to its next suspension point** after a
//! cancel request, which is the precise contract the dossier specifies ("cancel
//! at next await") AND is statement-form-safe (a no-await future completes in one
//! poll, before any suspension, so the request never bites). The spawned task's
//! execution is owned by the executor (the JoinHandle/Task is detached into it),
//! so the soak's tasks complete and there is no per-task leak; the handle owns
//! only the small `Arc<CancelState>`.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};

/// The shared cancel cell. A [`crate::CancelHandle`] and the spawned task's
/// [`CancellableFuture`] both hold an `Arc<CancelState>`; the handle SETS
/// `cancelled` (and wakes the task) and the future READS it (and refreshes the
/// stored waker each poll).
pub(crate) struct CancelState {
    /// The cancel REQUEST bit. Set by the handle (`cancel`/drop), read by the
    /// task's [`CancellableFuture::poll`]. `Send + Sync` because the set and the
    /// read may be on different threads in principle (the handle is dropped on
    /// the main thread, as is the drive — but the bit is an `AtomicBool` so the
    /// contract is robust regardless).
    cancelled: AtomicBool,
    /// The task's most-recent `Waker`, refreshed by [`CancellableFuture::poll`].
    /// Requesting cancellation wakes this so the suspended task is re-polled and
    /// shed at the next drain tick (the wake rides the existing drive-seam
    /// `DriveWaker`, which also re-arms a tick).
    waker: Mutex<Option<Waker>>,
}

impl CancelState {
    /// A fresh, not-yet-cancelled state with no waker recorded.
    pub(crate) fn new() -> Self {
        CancelState {
            cancelled: AtomicBool::new(false),
            waker: Mutex::new(None),
        }
    }

    /// True once cancellation has been requested.
    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// Request cancellation: set the bit, then wake the suspended task (if it has
    /// recorded a waker) so the drive re-polls and sheds it at the next tick.
    /// Idempotent — a second request is a cheap re-store + re-wake.
    pub(crate) fn request_cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        // Wake the task so the drive re-polls it and the shed (below) runs. The
        // recorded waker is the drive-seam `DriveWaker`-wrapped waker, so waking
        // it also re-arms a drain tick — no separate `schedule_tick` needed.
        let waker = self
            .waker
            .lock()
            .expect("CancelState waker poisoned")
            .clone();
        if let Some(w) = waker {
            w.wake();
        }
    }

    /// Record the task's current waker (called on every [`CancellableFuture`]
    /// poll) so a later cancel request can wake it.
    fn record_waker(&self, w: &Waker) {
        let mut slot = self.waker.lock().expect("CancelState waker poisoned");
        match slot.as_ref() {
            Some(existing) if existing.will_wake(w) => {}
            _ => *slot = Some(w.clone()),
        }
    }
}

/// Wraps the (already panic-wrapped, already located) `!Send` user future and
/// implements **cancel-at-next-await** against a shared [`CancelState`].
///
/// `Unpin` (the inner future is held boxed as a [`crate::LocalBoxFuture`]), so
/// `poll` needs no `unsafe` pin-projection. Dropping a `CancellableFuture` drops
/// `inner` → the user future → its captured `Drop`s (exactly once), so a shed is
/// a clean cancellation, never a double-drop or a leak.
pub(crate) struct CancellableFuture {
    inner: Option<crate::LocalBoxFuture<'static, ()>>,
    state: std::sync::Arc<CancelState>,
    /// Set once the inner future has SUSPENDED (returned `Pending`) at least
    /// once. The shed only fires for a task that has actually reached an await —
    /// a future that completes in its first poll is never shed (statement-form
    /// fire-and-forget safety).
    suspended_once: bool,
}

impl CancellableFuture {
    /// Build the wrapper over `inner`, sharing `state` with the handle.
    pub(crate) fn new(
        inner: crate::LocalBoxFuture<'static, ()>,
        state: std::sync::Arc<CancelState>,
    ) -> Self {
        CancellableFuture {
            inner: Some(inner),
            state,
            suspended_once: false,
        }
    }
}

impl Future for CancellableFuture {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();

        // Cancel-at-next-await: if the task has already suspended at an await and
        // cancellation has since been requested, SHED it WITHOUT polling — drop
        // the inner future so the work after the suspended await never runs (its
        // captured `Drop`s run here, exactly once). A never-suspended future is
        // NOT shed here, so a no-await future still completes in its first poll.
        if this.suspended_once && this.state.is_cancelled() {
            this.inner = None; // drop the inner future → cancel cleanly
            return Poll::Ready(());
        }

        // Record the current waker so a cancel request can wake us to re-poll
        // (and so the shed above runs at the next drain tick).
        this.state.record_waker(cx.waker());

        let inner = match this.inner.as_mut() {
            Some(f) => f,
            // Already shed/completed — terminal.
            None => return Poll::Ready(()),
        };

        match inner.as_mut().poll(cx) {
            Poll::Ready(()) => {
                // Completed normally (possibly before any suspension) — drop the
                // inner and finish regardless of any cancel request.
                this.inner = None;
                Poll::Ready(())
            }
            Poll::Pending => {
                this.suspended_once = true;
                // Shed-on-suspend for an already-requested cancel. This closes
                // the cancel-BEFORE-first-poll hole: `request_cancel` may have set
                // the bit while no waker was yet recorded (nothing to wake), and
                // the shed branch at the top of `poll` was skipped because
                // `suspended_once` was still `false`. Now that the future has
                // actually suspended, if cancellation is already pending we shed
                // it HERE — drop the inner future (running its captured `Drop`s
                // exactly once) and finish — rather than parking forever waiting
                // for a wake that will never come.
                //
                // This only fires for a future that just suspended, so a no-await
                // future (which returns `Ready` above) is never affected — the
                // documented statement-form fire-and-forget safety is preserved.
                if this.state.is_cancelled() {
                    this.inner = None; // drop the inner future → cancel cleanly
                    return Poll::Ready(());
                }
                Poll::Pending
            }
        }
    }
}
