//! Async runtime seam for OpenApp.
//!
//! Two complementary primitives:
//!
//! - the [`Spawner`] trait — the runtime-HANDLE seam (*"given this
//!   future/closure, where does it run?"*), resolved **only on the main
//!   thread** via a `thread_local!` slot, so it carries **no `Send + Sync`**
//!   bound; and
//! - the concrete [`MainThreadProxy`] — the `Send + Sync` event-loop primitive
//!   that brings worker results home, stored in a process-global `OnceLock`.
//!
//! The free functions [`spawn_local`], [`spawn_blocking`], [`main_thread_post`]
//! and [`drain_main_thread_queue`] are the public ergonomic surface; `unblock`
//! awaits a worker closure from main-thread async code.
//!
//! # Cancellation
//!
//! [`spawn_local`] returns a droppable [`CancelHandle`] whose `cancel` (also
//! invoked on a deliberate drop — see its docs) cancels the spawned `!Send`
//! future **at its next await** (the future is run up to its next suspension
//! point, then shed, so the work after the await never runs).
//! [`spawn_blocking_cancellable`] offers cooperative cancellation for worker
//! closures: a [`CancelFlag`] the worker body polls (`is_cancelled`) and the
//! caller sets (`cancel`) — worker threads cannot be preempted, so blocking
//! cancellation is cooperative only. The plain [`spawn_blocking`] keeps its
//! `()`-returning fire-and-forget shape.
//!
//! # In an app: scoped work, not a bare spawn
//!
//! [`spawn_local`] and its [`CancelHandle`] are the executor seam: nothing
//! owns the future but the handle the caller keeps. An app built on the
//! `openapp` umbrella does not keep cancel handles. It registers the work
//! with a scope and lets the scope own the run:
//!
//! - `scoped_task`: cancellable, progressive work. `replace(input)` cancels
//!   the run in flight and starts the next (a search, a scan); `cancel()`
//!   stops it; the end of the scope retires it.
//! - `scoped_resource`: a read that re-runs when its source changes; an
//!   older request is cancelled at its next await.
//! - `scoped_mutation`: a write that is never replaced and has no cancel.
//!
//! Each is built on [`spawn_local`] and cancels through a [`CancelHandle`];
//! the umbrella keeps the bare functions under `openapp::executor` for code
//! that integrates an executor.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg_attr(docsrs, feature(doc_cfg))]

// The main-thread DRIVE seam (tick-at-drain + the `Waker` → `post` wrapper)
// the reference spawners ride so `spawn_local` is a non-blocking enqueue and
// awaits resume at drains. Only the feature-gated reference spawners consume it.
// The cooperative cancel-at-next-await substrate
// (`CancelState` + `CancellableFuture`) the free fn `spawn_local` inserts
// between the panic wrapper and the reference spawner's drive wrapper. The
// *public* `CancelHandle`/`CancelFlag` types live in this module (`lib.rs`)
// beside the free fns.
mod cancel;

#[cfg(feature = "hot-reload")]
pub mod hot_reload;

// Hot reload tier 3: Rust code patching. The event queue and status are
// always here (the widget runtime folds them); the dev-server client is
// behind `hot-patch`.
pub mod hot_patch;

#[cfg(any(feature = "tokio", feature = "smol"))]
mod drive;
mod main_thread;

// The free-fn `catch_unwind` wrappers + payload classify + the
// `async::panic` emit on the main thread + the monotonic task id. Consumed by
// the `spawn_local`/`spawn_blocking` free-fn bodies below.
mod panic;

mod spawner;

// net-spec 2026-07-11 (CRATES.md Crate 16 amendment): the awaitable worker
// offload bridge `unblock` — a thin composition over `spawn_blocking` + a
// woken shared cell. Additive free fn; no new dependency edge (ARCH §13.3).
mod unblock;

// P5.0.3: the three reference Spawner impls (factory free fns). `noop` is always
// compiled; `tokio`/`smol` are feature-gated. The free-fn `catch_unwind` +
// `async::panic` emit body is P5.0.5 (now landed, see `panic` above).
mod noop_spawner;

#[cfg(feature = "smol")]
mod smol_spawner;

// J5 (ARCH §13.2 row 82): the monotonic `Timer` future + its self-driving
// wheel thread. Feature-independent (cross-thread wakes ride the drive seam
// under every reference spawner, and plain wakers work bare).
mod timer;

#[cfg(feature = "tokio")]
mod tokio_spawner;

pub use main_thread::MainThreadProxy;

// The one hot-reload engine's reload call (`hot_reload` module).
#[cfg(feature = "hot-reload")]
pub use hot_reload::pump_pending_reloads;

pub use spawner::Spawner;
pub use timer::Timer;
pub use unblock::{unblock, unblock_cancellable};

pub use noop_spawner::noop_spawner;
#[cfg(feature = "smol")]
pub use smol_spawner::smol_spawner;
#[cfg(feature = "tokio")]
pub use tokio_spawner::tokio_spawner;

/// A droppable handle to a spawned `!Send` future,
/// returned by [`spawn_local`].
///
/// Requesting cancellation — via [`cancel`](CancelHandle::cancel), or by dropping
/// a handle armed with [`cancel_on_drop`](CancelHandle::cancel_on_drop) — cancels
/// the future **at its next await**: the future is run up to its next suspension
/// point and then SHED (it is never polled past that suspended await, so the work
/// after the await never runs; the future is dropped, running its captured
/// `Drop`s exactly once, cleanly). A no-await future that completes in a single
/// poll runs to completion regardless of a pending cancel request — so a handle
/// dropped in the bare statement form `spawn_local(fut);` (without
/// `cancel_on_drop`) is fire-and-forget and the future still runs (the executor
/// owns the task).
///
/// The handle wraps only an `openapp-async`-owned cancel cell — no tokio/smol
/// type leaks across the public surface. The scope-owned work of the widget
/// layer (`scoped_task`, `scoped_resource`, `scoped_mutation`) holds one per
/// run and cancels it when the run is replaced, cancelled or its scope ends;
/// that is the form an app uses (see the crate docs).
#[must_use = "Dropping an armed cancel_on_drop handle cancels its task; retain the handle for the task lifetime (unarmed handles detach)"]
pub struct CancelHandle {
    /// Shared with the spawned task's `cancel::CancellableFuture`.
    state: std::sync::Arc<cancel::CancelState>,
    /// When true, `Drop` requests cancellation (abort-on-dispose); when false
    /// (the default), dropping the handle is fire-and-forget and the executor
    /// runs the task to completion.
    cancel_on_drop: bool,
}

impl CancelHandle {
    /// Request cancellation of the spawned future at its next await (see the
    /// type docs). Cheap + idempotent; safe to call more than once. Has no effect
    /// on a future that has already completed.
    pub fn cancel(&self) {
        self.state.request_cancel();
    }

    /// True once cancellation has been requested for this future.
    pub fn is_cancelled(&self) -> bool {
        self.state.is_cancelled()
    }

    /// Arm the handle so its `Drop` requests cancellation (consuming + returning
    /// the handle for `let h = spawn_local(fut).cancel_on_drop();`). This is the
    /// opt-in that makes dropping the handle abort the in-flight future; the
    /// default (un-armed) drop is fire-and-forget. It ties the future to the
    /// handle's owner by hand: app work that should end with a view or be
    /// replaced by a newer run is a `scoped_task` instead (see the crate docs).
    // The returned CancelHandle now carries the lifetime diagnostic.
    pub fn cancel_on_drop(mut self) -> Self {
        self.cancel_on_drop = true;
        self
    }
}

impl Drop for CancelHandle {
    fn drop(&mut self) {
        // The cancel mechanism on drop: only an armed handle requests
        // cancellation (so fire-and-forget statement-form callers are
        // unaffected). Requesting cancellation sheds the future at its next
        // await; it never double-drops or marshals a spurious panic.
        if self.cancel_on_drop {
            self.state.request_cancel();
        }
    }
}

/// The cooperative cancel flag for [`spawn_blocking_cancellable`].
///
/// A `Send + Sync` shared bit: the worker closure polls it via
/// [`is_cancelled`](CancelFlag::is_cancelled) and bails early, and the caller's
/// returned handle sets it via [`cancel`](CancelFlag::cancel). Worker threads
/// cannot be preempted, so this is cooperative — setting the flag requests a bail
/// the worker observes at its next poll; it never aborts a worker mid-statement.
#[derive(Clone)]
pub struct CancelFlag {
    flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl CancelFlag {
    /// Mint a fresh, un-cancelled flag. The single `CancelFlag` constructor
    /// (`flag` is private), shared by [`spawn_blocking_cancellable`] and
    /// [`unblock_cancellable`](crate::unblock_cancellable) so both mint the bit
    /// identically.
    pub(crate) fn new() -> Self {
        CancelFlag {
            flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// The worker polls this to bail early — true once [`cancel`](CancelFlag::cancel)
    /// has been called.
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Request cancellation — SETS the shared flag. The worker observes it via
    /// [`is_cancelled`](CancelFlag::is_cancelled) at its next poll and bails;
    /// idempotent.
    pub fn cancel(&self) {
        self.flag.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// Non-Send boxed future — the `!Send` future that runs on the main thread.
///
/// A std-only alias, deliberately not the futures ecosystem's `BoxFuture`
/// (which carries a `Send` bound): the spawned future runs on the main
/// thread and need not be `Send`.
pub type LocalBoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + 'a>>;

/// Installs the [`Spawner`] (main-thread-only `thread_local!` slot) AND wires
/// the `Send + Sync` [`MainThreadProxy`] into its process-global `OnceLock` —
/// both in one call.
///
/// The first installation binds the process runtime thread. Both installation
/// variants and every spawner resolve assert that identity in all profiles.
///
/// This variant installs the proxy with **no** main-thread waker — the
/// test/headless shape, where the drain is driven directly. A real runtime
/// (the `openapp-widget` frame loop) should use
/// [`install_spawner_with_waker`] so an idle event loop is woken when a
/// worker posts.
///
/// Installing a waker-less proxy here does NOT permanently pin the
/// process wake-less. Because the proxy's waker slot is filled independently of
/// its construction, a later [`install_spawner_with_waker`] UPGRADES this same
/// proxy in place (first waker wins) — so a stray `install_spawner` before
/// `WidgetApp::new` cannot strand worker completions on an idle event loop.
pub fn install_spawner(spawner: std::sync::Arc<dyn Spawner>) {
    spawner::install_spawner_slot(spawner);
    main_thread::install_proxy();
}

/// Like [`install_spawner`], but additionally supplies the **runtime's
/// main-thread waker**: [`MainThreadProxy::post`] calls `waker` (from the
/// posting thread, AFTER enqueuing — enqueue-before-wake) on every post, so
/// the runtime can schedule a frame whose [`drain_main_thread_queue`] runs
/// the queued work. This is the public seam the `openapp-widget` frame loop
/// wires its event-loop wake-up (e.g. a winit `EventLoopProxy` ping) through.
///
/// `waker` must be cheap, `Send + Sync`, and re-entrancy-safe: it runs inline
/// in `post`, on whatever thread posted (including the main thread itself).
/// It should only *signal* (wake the event loop) — never drain.
///
/// The proxy slot is a first-install-wins `OnceLock`, but its WAKER is filled
/// independently: the runtime must still pick ONE spawner at startup, yet a
/// waker installed here is wired onto whichever proxy already occupies the slot
/// (including a waker-less one a prior [`install_spawner`] pinned), so
/// the real runtime wake is never dropped. The first WAKER wins; a second
/// `install_spawner_with_waker` keeps the first waker and only re-records the
/// thread-local [`Spawner`] slot.
pub fn install_spawner_with_waker(
    spawner: std::sync::Arc<dyn Spawner>,
    waker: impl Fn() + Send + Sync + 'static,
) {
    spawner::install_spawner_slot(spawner);
    main_thread::install_proxy_with_waker(Box::new(waker));
}

/// Spawn a `!Send` future on the main thread, returning a droppable
/// [`CancelHandle`]. A **non-blocking enqueue**: the reference spawners schedule
/// the future and return — it is first polled (and every await resumes) at
/// subsequent [`drain_main_thread_queue`] calls on the main thread (the
/// invariant: awaits do not block the UI).
///
/// # Cancellation
///
/// The returned [`CancelHandle`] cancels the future **at its next await**: the
/// future runs up to its next suspension point and is then SHED — it is never
/// polled past that suspended await, so the work after the await never runs (the
/// future is dropped, running its captured `Drop`s exactly once, cleanly — not a
/// panic). Cancellation is requested by [`CancelHandle::cancel`], or by dropping
/// a handle that has been armed with [`CancelHandle::cancel_on_drop`].
///
/// A handle dropped WITHOUT arming cancel-on-drop is fire-and-forget: the
/// executor owns the task and runs it to completion (so the bare statement form
/// `spawn_local(fut);` keeps running its future, the long-standing contract the
/// soak/acceptance suites rely on). The widget layer's scope-owned work
/// (`scoped_task`, `scoped_resource`, `scoped_mutation`) calls `cancel` on the
/// handle it keeps to stop a run that was replaced, cancelled or retired.
///
/// **Panic-isolated**:
/// a panic *during any poll* of `fut` does NOT abort the process — it is caught,
/// marshaled home, and emitted as an `async::panic` trace event on the main
/// thread; the task is dropped and the runtime survives.
///
/// > **Tokio timer bound:** under the default tokio reference spawner,
/// > futures awaiting tokio timers (`tokio::time::sleep`/`timeout`/
/// > `interval`) never complete — see the "Tokio timers never fire" section
/// > on `tokio_spawner`'s rustdoc. Cross-thread
/// > wakes resume normally; for a delay, await [`Timer`], which works under
/// > every spawner.
///
/// The `#[track_caller]` spawn-site [`Location::caller`] is captured **here,
/// before** dispatch into `dyn Spawner` — `#[track_caller]` does not propagate
/// through virtual dispatch, so the capture cannot live in the
/// impl (guard (a)). The wrapper (`panic::wrap_future`) runs the user future
/// inside `catch_unwind`; the cancel-at-next-await wrapper
/// (`cancel::CancellableFuture`) sits between it and the spawner. On a panic
/// `Err` the payload + this `Copy` / `&'static` `Location` + the monotonic task
/// id marshal home via [`main_thread_post`], where the emit runs on the main
/// thread at drain. The `Spawner` impl stays DUMB — it receives an
/// already-wrapped, already-located, already-cancellable future.
///
/// [`Location::caller`]: std::panic::Location::caller
#[track_caller]
pub fn spawn_local<F: std::future::Future<Output = ()> + 'static>(fut: F) -> CancelHandle {
    let caller = std::panic::Location::caller(); // CAPTURE BEFORE dispatch — guard (a)
    let task = panic::next_task_id();
    let located = panic::wrap_future(fut, caller, task); // catch_unwind INSIDE poll
    let state = std::sync::Arc::new(cancel::CancelState::new());
    let cancellable =
        cancel::CancellableFuture::new(Box::pin(located), std::sync::Arc::clone(&state));
    spawner::with_spawner(|sp| sp.spawn_local(Box::pin(cancellable)));
    CancelHandle {
        state,
        cancel_on_drop: false,
    }
}

/// Spawn a `Send` closure on a worker thread (fire-and-forget). **Panic-isolated**
///:
/// as with [`spawn_local`], a panic in `work` is caught, marshaled home, and
/// emitted as an `async::panic` on the main thread; the worker survives.
///
/// This is the un-cancellable ergonomic form — for the cooperative cancel
/// surface (a worker thread cannot be preempted, so cancellation is a flag the
/// worker body polls) use [`spawn_blocking_cancellable`].
///
/// # Requires a real executor — the [`noop_spawner`] runs `work` INLINE
///
/// Whether this actually offloads depends on the **installed [`Spawner`]**.
/// Under `tokio_spawner` / `smol_spawner` the closure runs on a worker
/// thread, off the caller. Under [`noop_spawner`] — the fallback installed by
/// `openapp::WidgetApp::new` when both `async-tokio` and `async-smol` are OFF —
/// `spawn_blocking` runs `work` **synchronously, inline on the calling thread**:
/// there is no thread hop, no concurrency, no panic, and no other signal. Long-
/// running work therefore blocks the caller for its full duration, and on the UI
/// thread that freezes the window until it returns. The noop path warns once on
/// stderr (see the `noop_spawner` module), but the fix is to install a real
/// executor: enable the `openapp` umbrella's `async-tokio` feature (or
/// `openapp-async`'s `tokio`/`smol` feature), or install one via
/// `openapp::WidgetApp::with_spawner` / [`install_spawner`]. Probe with
/// [`spawner_installed`] if a caller wants to degrade gracefully rather than run
/// inline.
///
/// The `#[track_caller]` location is captured before dispatch (guard (a)); the
/// wrapper (`panic::wrap_closure`) runs `work` inside `catch_unwind` and
/// marshals on `Err` via [`main_thread_post`]. The `Spawner` impl stays DUMB.
#[track_caller]
pub fn spawn_blocking<F: FnOnce() + Send + 'static>(work: F) {
    let caller = std::panic::Location::caller(); // CAPTURE BEFORE dispatch — guard (a)
    let task = panic::next_task_id();
    let located = panic::wrap_closure(work, caller, task); // catch_unwind INSIDE
    spawner::with_spawner(|sp| sp.spawn_blocking(Box::new(located)));
}

/// Spawn a `Send` closure on a worker thread with a **cooperative cancel flag**
///.
///
/// A worker thread **cannot be preempted** (the locked non-goal #1 — the dossier's
/// "deepest honest caveat"), so blocking cancellation is COOPERATIVE: the worker
/// body receives a [`CancelFlag`] it polls via [`CancelFlag::is_cancelled`] and
/// bails out early when set, and the returned [`CancelFlag`] is the requester's
/// handle — [`CancelFlag::cancel`] SETS the shared flag. Calling `cancel` does
/// NOT abort a worker mid-statement; a worker that never polls the flag runs to
/// completion regardless (the honest cooperative contract, not true preemption).
///
/// Panic-isolated exactly as [`spawn_blocking`] (the body runs inside
/// `catch_unwind`; a cooperative early-bail is a normal return, NOT a panic, so
/// it marshals no `async::panic` home).
///
/// Each example owns its runtime thread.
/// ```standalone_crate
/// # use openapp_async::{install_spawner, noop_spawner, spawn_blocking_cancellable};
/// # install_spawner(noop_spawner());
/// let flag = spawn_blocking_cancellable(|cancel| {
///     for _ in 0..10 {
///         if cancel.is_cancelled() {
///             return; // cooperative early-bail
///         }
///         // … a chunk of blocking work …
///     }
/// });
/// flag.cancel(); // request cancellation (the worker observes it at its next poll)
/// ```
#[track_caller]
pub fn spawn_blocking_cancellable<F: FnOnce(CancelFlag) + Send + 'static>(work: F) -> CancelFlag {
    let caller = std::panic::Location::caller(); // CAPTURE BEFORE dispatch — guard (a)
    let task = panic::next_task_id();
    let flag = CancelFlag::new();
    let worker_flag = flag.clone();
    // The worker receives its own clone of the flag (the closure is the
    // cooperative poll site); `panic::wrap_closure` keeps the catch_unwind +
    // marshal-home discipline around the user body.
    let located = panic::wrap_closure(move || work(worker_flag), caller, task);
    spawner::with_spawner(|sp| sp.spawn_blocking(Box::new(located)));
    flag
}

/// Post a closure to the main thread from **any** thread (free fn over
/// [`MainThreadProxy::post`]).
///
/// Resolves the process-global [`MainThreadProxy`] (installed by
/// [`install_spawner`]) and `post`s `work` onto its FIFO queue — legal from any
/// thread because `MainThreadProxy` is `Send + Sync`. `work` is **deferred**:
/// it runs on the main thread inside [`drain_main_thread_queue`], FIFO per
/// posting thread.
///
/// # Consumer pattern: `!Send` completions without a hand-rolled trampoline
///
/// `main_thread_post`'s `work: Send` bound is the RIGHT floor for a raw
/// cross-thread marshal, but a consumer whose completion captures `!Send` state
/// (an `Rc`, a UI handle, a `&mut` view) should NOT hand-roll a main-thread
/// registry trampoline to satisfy it. Compose [`spawn_local`] with
/// [`unblock_cancellable`] instead — the completion
/// after the `await` resumes on the main thread, so `!Send` captures are legal:
///
/// ```ignore
/// let handle = spawn_local(async move {
///     let response = unblock_cancellable(move |cancel| blocking_work(&cancel)).await;
///     on_done(response); // !Send captures are legal — resumes on the main thread
/// })
/// .cancel_on_drop();
/// // Stop button: handle.cancel() → the task is shed AT the await → the dropped
/// // unblock_cancellable future fires the worker's CancelFlag (the worker bails
/// // at its next cooperative poll) → the completion never runs (no late delivery).
/// ```
///
/// **Scope (honest):** this pattern REQUIRES a DRIVING spawner — a real app
/// runtime, or a driveable test spawner. Under [`noop_spawner`]
/// (or any bare runtime with no executor), `spawn_local` of a `!Send` future
/// PANICS by design, so a degraded consumer branches on
/// [`local_tasks_supported`] (or installs a driveable test
/// spawner) and runs the blocking form
/// (`unblock_cancellable(..)` / [`spawn_blocking`]) inline instead. See the
/// composed end-to-end witness
/// `tests/consumer_shape_local_completion_pattern.rs`.
#[track_caller]
pub fn main_thread_post<F: FnOnce() + Send + 'static>(work: F) {
    // A5-13: capture the POST site so a panic in `work` is no longer swallowed
    // with no diagnostic. The drain's per-job `catch_unwind` (main_thread.rs
    // `drain`) is the ISOLATOR and stays the sole isolator; this wrapper only
    // LOGS the panic (naming where the job was posted, via `#[track_caller]`)
    // and RE-RAISES, so the drain still catches and isolates it exactly as
    // before — `seam_panic_in_drained_closure_isolated` and its AP#18
    // revert-replay over the drain's `catch_unwind` are preserved.
    let posted_at = std::panic::Location::caller();
    main_thread::proxy().post(Box::new(move || {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
            Ok(()) => {}
            Err(payload) => {
                log::error!(
                    "openapp-async: a main-thread job posted at {posted_at} panicked: {}",
                    panic::panic_payload_str(&*payload)
                );
                // Re-raise into the drain's per-job `catch_unwind`, which
                // isolates it (the remaining batch still runs, the queue is not
                // poisoned). The log above makes the swallow LOUD, not silent.
                std::panic::resume_unwind(payload);
            }
        }
    }));
}

/// The installed [`MainThreadProxy`], or `None` before any `install_spawner*`
/// variant has run (the umbrella's `WidgetApp::new` installs one).
///
/// The proxy is `Send + Sync`: a background thread keeps a clone and
/// [`post`](MainThreadProxy::post)s closures home. Each closure runs on the main
/// thread at the next drain, in post order per posting thread, which is where a
/// worker's result may set a `Signal` (signals live on the main thread). Every
/// call returns a handle to the same proxy; [`main_thread_post`] is the
/// shorthand for a caller already holding none.
///
/// Each example owns its runtime thread.
/// ```standalone_crate
/// # use openapp_async::{drain_main_thread_queue, install_spawner, main_thread_proxy, noop_spawner};
/// install_spawner(noop_spawner());
/// let proxy = main_thread_proxy().expect("a spawner is installed");
/// let (tx, rx) = std::sync::mpsc::channel();
/// std::thread::spawn(move || proxy.post(Box::new(move || tx.send(7).unwrap())))
///     .join()
///     .unwrap();
/// drain_main_thread_queue(); // the posted closure runs here, on this thread
/// assert_eq!(rx.recv().unwrap(), 7);
/// ```
pub fn main_thread_proxy() -> Option<MainThreadProxy> {
    main_thread::installed_proxy()
}

/// Wake the installed runtime without posting a job or changing its pending count.
/// Callable from any thread after publishing work to a channel-poll drain.
/// Returns true when the proxy's native waker fired; false when no proxy or
/// no native waker is installed. Standalone/manual-pump use does not panic.
pub fn try_wake_main_thread() -> bool {
    main_thread::try_wake()
}

/// True iff `install_spawner*` has run on THIS (main/runtime) thread.
///
/// A non-panicking capability probe: a `false` return means
/// [`spawn_local`] / [`spawn_blocking`] / [`main_thread_post`] would panic
/// (their slot/proxy is absent), so a caller that wants to *degrade* rather
/// than panic — e.g. a widget constructed under a bare test runtime that never
/// called `install_spawner*` — probes this FIRST and skips the offload,
/// showing its synchronous fallback. Reads the thread-local [`Spawner`] slot
/// (which `install_spawner`/`install_spawner_with_waker` set together with the
/// process-global [`MainThreadProxy`], so a `true` here also guarantees
/// `main_thread_post` will not hit its absent-proxy panic); off the runtime
/// thread it reads that thread's own (empty) slot and returns `false`.
///
/// This is the R8 probe of the phase7.4 URL image loader: it does NOT make the
/// forbidden path (`noop_spawner`'s panicking `spawn_local`) safe — it only
/// gates the *bare-runtime* arm; the loader additionally routes its kick through
/// `spawn_blocking` (synchronous, not panicking, under `noop_spawner`).
pub fn spawner_installed() -> bool {
    spawner::is_installed()
}

/// Drained by the `openapp-widget` frame loop at the top of each frame: runs
/// every queued [`main_thread_post`] closure FIFO on the main thread.
///
/// MUST be called on the main (runtime) thread — that is where the worker→main
/// hop completes, and it is where the reference spawners' drive ticks poll
/// `spawn_local` futures forward (awaits resume HERE; see the `tokio`/`smol`
/// spawner module docs). Must NOT be called from inside a `spawn_local`-ed
/// future (the tick that is polling it lives in this very drain). The
/// app runtime (the umbrella `WidgetApp`) calls the drain;
/// this crate owns the queue + post + drain + tick BODIES.
pub fn drain_main_thread_queue() {
    main_thread::drain();
}

/// Non-panicking variant of [`drain_main_thread_queue`] for the frame-loop
/// call site: the
/// `openapp-widget` runtime calls this at the top of EVERY frame of EVERY
/// app, spawner installed or not, so a missing proxy must be a quiet no-op
/// rather than the `drain_main_thread_queue` panic.
///
/// Returns `true` once a proxy is installed (the drain ran — possibly over
/// an empty queue); `false` when no `install_spawner*` variant has run yet.
/// The same main-thread contract as [`drain_main_thread_queue`] applies
/// whenever it actually drains.
pub fn try_drain_main_thread_queue() -> bool {
    main_thread::try_drain()
}

/// Cheap pending-work probe: is at least one [`main_thread_post`] closure
/// (including the reference spawners' drive ticks, which ride the same
/// queue) enqueued and not yet drained? `false` when no `install_spawner*`
/// variant has run. Callable from any thread (one atomic load).
///
/// This is the wake hint the `openapp-widget` runtime's `about_to_wait`
/// ORs into its `NextWake` decision (the one-state wake path):
/// a worker-thread post wakes the event loop via the installed waker, the
/// woken loop sees this probe `true` and schedules a frame, and that
/// frame's [`try_drain_main_thread_queue`] runs the work. May transiently over-report (a
/// post counts itself just before publishing its job — at most one spurious
/// frame); never under-reports a published job.
pub fn has_queued_main_thread_work() -> bool {
    main_thread::has_queued_work()
}

/// The process-global **settle notifier** a blocking settle loop parks
/// on.
///
/// Returns a shared `(Mutex<bool>, Condvar)`; first caller creates it, every
/// caller gets the same `Arc`. Every [`main_thread_post`] (and every reference
/// spawner drive tick — both ride the one `MainThreadProxy::post` choke point)
/// sets the `bool` `true` under the lock and notifies the condvar. A settle
/// loop — the `openapp_platform` `HeadlessHarness::run_until`, reached through
/// its `App::main_thread_notifier` seam — drains a frame, then parks the REAL
/// thread up to a couple of milliseconds on this condvar: a worker completion
/// wakes it AT ONCE, and the CPU stays idle in between (never a fixed sleep in
/// the loop body). The `bool` is a "work arrived since you last checked" latch;
/// a parker consumes it back to `false` after each wake.
///
/// This is the settle sibling of [`try_drain_main_thread_queue`] /
/// [`has_queued_main_thread_work`]: a production-reachable frame-loop primitive
/// (the `WidgetApp` App override wires it in), NOT a `#[cfg(test)]` hook. Its
/// cost until a settle loop asks for it is one `OnceLock::get` per `post`
/// (returns `None`, so `post` signals nothing).
pub fn main_thread_notifier() -> std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)> {
    main_thread::settle_notifier()
}

/// Headless-harness seam: hold (`true`) or release (`false`) the main-thread
/// drain. While held, [`drain_main_thread_queue`] / [`try_drain_main_thread_queue`]
/// leave posted work queued, so a test can observe the frames BEFORE an async
/// completion lands (`HeadlessHarness::faults().delay_async(d)` holds for `d`
/// of synthetic time and releases on the harness clock). Production never
/// calls this; it is process-global like the proxy it guards.
pub fn set_main_thread_drain_hold(held: bool) {
    main_thread::set_drain_hold(held)
}

/// Whether the current runtime's installed executor can drive local futures.
/// Unlike spawner_installed, this is false for the synchronous noop adapter.
pub fn local_tasks_supported() -> bool {
    spawner::supports_local_tasks()
}
