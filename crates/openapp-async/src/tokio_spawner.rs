//! The `tokio_spawner()` reference impl, behind the
//! `tokio` feature (default-on).
//!
//! A DUMB 2-method `Arc<dyn Spawner>` adapter routing to REAL tokio executors —
//! no panic-catching, no `Location`, no posting (those are the free-fn layer):
//!
//! - [`Spawner::spawn_local`] is a **non-blocking enqueue**: the `!Send`
//!   future is wrapped in the crate drive seam's [`DriveFuture`] (the
//!   "`Waker` → `post`" wrapper), pushed onto a tokio [`LocalSet`], and a
//!   tick is scheduled through the main-thread queue. The future is polled
//!   at subsequent [`drain_main_thread_queue`](crate::drain_main_thread_queue)
//!   calls on the main thread — `spawn_local` itself never blocks and never
//!   `block_on`s (so re-entrant `spawn_local` from inside a spawned future is
//!   legal). See [`crate::drive`] for the tick/wake mechanism.
//! - [`Spawner::spawn_blocking`] hands the `Send` closure to a multi-thread
//!   runtime's blocking pool (`Runtime::spawn_blocking`) so it runs off the
//!   main thread.
//!
//! The tick ([`LocalTick::tick`]) drives the `LocalSet` with bounded,
//! non-parking `block_on(run_until(yield-once))` rounds: each round lets the
//! `LocalSet` run its currently-ready tasks, and the round loop stops as soon
//! as a round makes no poll progress (idle) or the round budget expires (in
//! which case it re-arms a tick for the next drain). The yield-once main
//! future self-wakes, so `block_on` never parks waiting on external wakes.
//!
//! [`LocalSet`]: tokio::task::LocalSet
//! [`LocalTick::tick`]: crate::drive::LocalTick::tick

use crate::drive::{self, DriveFuture, LocalTick};
use crate::{LocalBoxFuture, Spawner};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::runtime::Runtime;
use tokio::task::LocalSet;

/// Max `run_until(yield-once)` rounds per tick. Each round runs the
/// `LocalSet`'s ready-task batch; the cap bounds a tick against an
/// always-self-waking task monopolizing the drain (the overflow re-arms a
/// tick for the NEXT drain — frame-cadence backpressure, not starvation).
const MAX_TICK_ROUNDS: usize = 64;

/// Runtime owned by a main-thread TLS spawner. Windows TLS destructors run
/// under the loader lock: joining workers there deadlocks their thread-detach
/// callbacks. Signal shutdown without joining on Windows; running blocking
/// closures retain their resources until they return, per Tokio's contract.
/// Other hosts keep Runtime's normal waiting destructor.
struct ThreadRuntime(Option<Runtime>);

impl ThreadRuntime {
    fn runtime(&self) -> &Runtime {
        self.0.as_ref().expect("runtime retained until owner drop")
    }
}

impl Drop for ThreadRuntime {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

/// The `!Send` drive state: the `current_thread` runtime + `LocalSet` that
/// own the spawned tasks, plus the drive seam's shared flags. Registered as
/// this thread's [`LocalTick`] so the `Send` tick job can reach it at drain.
struct TokioDrive {
    /// `current_thread` runtime entered for each tick's poll rounds (provides
    /// the reactor/timer context the spawned futures poll under).
    local_rt: ThreadRuntime,
    /// The `LocalSet` carrying the `!Send` tasks.
    local_set: LocalSet,
    /// Tick-dedup flag (see [`drive::schedule_tick`]).
    armed: Arc<AtomicBool>,
    /// Poll-progress counter incremented by every [`DriveFuture`] poll.
    polls: Arc<AtomicUsize>,
}

impl LocalTick for TokioDrive {
    fn tick(&self) {
        let mut rounds = 0;
        loop {
            let before = self.polls.load(Ordering::Relaxed);
            // One bounded, NON-PARKING round: the yield-once main future
            // self-wakes, so block_on never parks; run_until runs the
            // LocalSet's ready tasks between the two yield polls.
            self.local_rt
                .runtime()
                .block_on(self.local_set.run_until(YieldOnce::default()));
            if self.polls.load(Ordering::Relaxed) == before {
                // No task polled this round — nothing was ready; any task
                // that becomes ready later re-arms via its DriveWaker.
                break;
            }
            rounds += 1;
            if rounds >= MAX_TICK_ROUNDS {
                // Budget expired with progress still happening — leave the
                // rest for the next frame.
                drive::schedule_tick(&self.armed);
                break;
            }
        }
    }
}

/// Routes spawns to real tokio executors (see the module docs).
struct TokioSpawner {
    /// Shared drive state (`Rc`: also registered in the drive seam's
    /// thread-local ticker slot — both live on the main thread only).
    drive: Rc<TokioDrive>,
    /// Multi-thread runtime; its blocking pool runs `spawn_blocking` closures.
    blocking_rt: ThreadRuntime,
}

impl TokioSpawner {
    fn new() -> Self {
        let local_rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio_spawner: failed to build current_thread runtime for spawn_local");
        let blocking_rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio_spawner: failed to build multi_thread runtime for spawn_blocking");
        TokioSpawner {
            drive: Rc::new(TokioDrive {
                local_rt: ThreadRuntime(Some(local_rt)),
                local_set: LocalSet::new(),
                armed: Arc::new(AtomicBool::new(false)),
                polls: Arc::new(AtomicUsize::new(0)),
            }),
            blocking_rt: ThreadRuntime(Some(blocking_rt)),
        }
    }
}

impl Spawner for TokioSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        // NON-BLOCKING ENQUEUE (§13.2 Critical invariant). Wrap the future so
        // every poll runs under the drive seam's DriveWaker (wake from any
        // thread → executor wake + tick re-arm), push it onto the LocalSet
        // (legal without an active runtime context, and legal re-entrantly
        // from inside a task this LocalSet is running), and schedule a tick
        // so the first poll happens at the next drain.
        let wrapped = DriveFuture::new(
            fut,
            Arc::clone(&self.drive.armed),
            Arc::clone(&self.drive.polls),
        );
        // phase5.2 p5-2-2 (Card A): the LocalSet OWNS the spawned task and runs
        // it at drains regardless of the returned join handle; we no longer
        // orphan the task with an explicit `drop(handle)`. The join handle is
        // bound to a `_`-prefixed local and detaches at the end of this scope
        // (dropping a tokio `JoinHandle` lets its task keep running) — the soak
        // proves the task is reaped on completion, not leaked. Cancellation does
        // NOT ride this join handle (tokio's `abort()` would kill a not-yet-polled
        // task, breaking statement-form fire-and-forget callers); it is the
        // cooperative `cancel::CancellableFuture` flag the free fn wired into the
        // future before it reached this DUMB impl.
        let _join = self.drive.local_set.spawn_local(wrapped);
        let ticker: Rc<dyn LocalTick> = self.drive.clone();
        drive::register_ticker(ticker);
        drive::schedule_tick(&self.drive.armed);
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        // Hand the Send closure to the multi-thread runtime's blocking pool so
        // it runs OFF the main thread (a real thread hop), per ARCH §13.2.
        self.blocking_rt.runtime().spawn_blocking(work);
    }
}

/// A future that returns `Pending` exactly once, waking itself immediately —
/// the non-parking "main future" each tick round drives the `LocalSet` with.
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

/// A reference [`Spawner`] backed by tokio (behind the `tokio` feature,
/// default-on).
///
/// `spawn_local` enqueues `!Send` futures onto a tokio [`LocalSet`] and
/// drives them at [`drain_main_thread_queue`](crate::drain_main_thread_queue)
/// time via the crate's main-thread tick seam (non-blocking enqueue; awaits
/// resume on the main thread at drains). `spawn_blocking` uses a multi-thread
/// runtime's blocking pool (run off the main thread).
///
/// Must be used through [`install_spawner`](crate::install_spawner) /
/// [`install_spawner_with_waker`](crate::install_spawner_with_waker): the
/// drive seam posts its ticks through the process-global main-thread queue
/// those installs wire up.
///
/// # Tokio timers never fire (known bound)
///
/// The drive seam polls this spawner's [`LocalSet`] in short, NON-PARKING
/// rounds at drain time. Tokio's `current_thread` timer driver only fires
/// while the runtime is parked inside `block_on` — which the non-parking
/// tick never does — so **`tokio::time::sleep` (and any tokio-timer-backed
/// future, e.g. `timeout`/`interval`) awaited inside `spawn_local` never
/// completes: the task hangs silently.** Cross-thread wakes — channels,
/// `spawn_blocking` + [`main_thread_post`](crate::main_thread_post), IO
/// completed on other threads — resume normally; they are the seam's whole
/// purpose. For a delay, await [`Timer`](crate::Timer) (`Timer::after`),
/// which drives itself from its own thread and works under every spawner.
///
/// [`LocalSet`]: tokio::task::LocalSet
pub fn tokio_spawner() -> Arc<dyn Spawner> {
    Arc::new(TokioSpawner::new())
}
