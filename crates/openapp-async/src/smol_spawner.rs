//! The `smol_spawner()` reference impl, behind the
//! `smol` feature.
//!
//! A DUMB 2-method `Arc<dyn Spawner>` adapter routing to REAL smol executors —
//! no panic-catching, no `Location`, no posting (those are the free-fn layer):
//!
//! - [`Spawner::spawn_local`] is a **non-blocking enqueue**: the `!Send`
//!   future is wrapped in the crate drive seam's [`DriveFuture`] (the
//!   "`Waker` → `post`" wrapper) and spawned onto a smol [`LocalExecutor`],
//!   whose task EXECUTION is handed to the executor (so it runs at drains),
//!   and a tick is scheduled through the main-thread queue. The future is
//!   polled at subsequent [`drain_main_thread_queue`](crate::drain_main_thread_queue)
//!   calls on the main thread — `spawn_local` itself never polls. Cancellation
//!   rides the cooperative `cancel::CancellableFuture` flag the free fn wires
//!   in, NOT dropping the smol `Task` (which would cancel a
//!   not-yet-polled task and break fire-and-forget callers). See
//!   [`crate::drive`] for the tick/wake mechanism.
//! - [`Spawner::spawn_blocking`] hands the `Send` closure to
//!   [`smol::unblock`], which runs it on the `blocking` crate's global thread
//!   pool — off the main thread (a real thread hop).
//!
//! The tick ([`LocalTick::tick`]) drives the `LocalExecutor` with a budgeted
//! `try_tick()` loop (non-blocking by construction): it stops when no ready
//! task remains, or re-arms a tick for the next drain when the budget expires
//! with ready work left.
//!
//! [`LocalExecutor`]: smol::LocalExecutor
//! [`LocalTick::tick`]: crate::drive::LocalTick::tick

use crate::drive::{self, DriveFuture, LocalTick};
use crate::{LocalBoxFuture, Spawner};
use smol::LocalExecutor;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::Arc;

/// Max ready tasks run per tick (`try_tick` runs one task per call). Bounds a
/// tick against an always-self-waking task monopolizing the drain; the
/// overflow re-arms a tick for the NEXT drain.
const TICK_BUDGET: usize = 1024;

/// The `!Send` drive state: the `LocalExecutor` owning the spawned tasks plus
/// the drive seam's shared flags. Registered as this thread's [`LocalTick`]
/// so the `Send` tick job can reach it at drain.
struct SmolDrive {
    /// `LocalExecutor` carrying the `!Send` tasks; ticked at drains.
    local_ex: LocalExecutor<'static>,
    /// Tick-dedup flag (see [`drive::schedule_tick`]).
    armed: Arc<AtomicBool>,
    /// Poll-progress counter incremented by every [`DriveFuture`] poll
    /// (shared drive-seam shape; the smol tick relies on `try_tick`'s return
    /// value instead, but the wrapper increments it uniformly).
    polls: Arc<AtomicUsize>,
}

impl LocalTick for SmolDrive {
    fn tick(&self) {
        for _ in 0..TICK_BUDGET {
            if !self.local_ex.try_tick() {
                // No ready task left — wakes (DriveWaker) re-arm as needed.
                return;
            }
        }
        // Budget expired with ready work remaining — next frame's tick.
        drive::schedule_tick(&self.armed);
    }
}

/// Routes spawns to real smol executors (see the module docs).
struct SmolSpawner {
    /// Shared drive state (`Rc`: also registered in the drive seam's
    /// thread-local ticker slot — both live on the main thread only).
    drive: Rc<SmolDrive>,
}

impl SmolSpawner {
    fn new() -> Self {
        SmolSpawner {
            drive: Rc::new(SmolDrive {
                local_ex: LocalExecutor::new(),
                armed: Arc::new(AtomicBool::new(false)),
                polls: Arc::new(AtomicUsize::new(0)),
            }),
        }
    }
}

impl Spawner for SmolSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        // NON-BLOCKING ENQUEUE (§13.2 Critical invariant). Wrap the future so
        // every poll runs under the drive seam's DriveWaker (wake from any
        // thread → executor wake + tick re-arm) and schedule a tick so the
        // first poll happens at the next drain.
        let wrapped = DriveFuture::new(
            fut,
            Arc::clone(&self.drive.armed),
            Arc::clone(&self.drive.polls),
        );
        // phase5.2 p5-2-2 (Card A): the LocalExecutor must keep running the task
        // independent of the (now `spawn_local`-returned) cancel handle — a smol
        // `Task` CANCELS on drop, so a handle dropped in statement form
        // (`spawn_local(fut);`) would kill a not-yet-polled task and break every
        // fire-and-forget caller. We therefore hand the task's EXECUTION to the
        // executor (UFCS `Task::detach`, NOT the orphaning `.detach()` idiom this
        // card removes) and route cancellation through the cooperative
        // `cancel::CancellableFuture` flag the free fn wired into the future
        // before it reached this DUMB impl. The flag implements "cancel at next
        // await" (statement-form-safe); the soak proves the executor reaps the
        // task on completion (no leak).
        smol::Task::detach(self.drive.local_ex.spawn(wrapped));
        let ticker: Rc<dyn LocalTick> = self.drive.clone();
        drive::register_ticker(ticker);
        drive::schedule_tick(&self.drive.armed);
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        // Hand the Send closure to smol's blocking thread pool so it runs OFF
        // the main thread (a real thread hop), per ARCH §13.2 (`Box<dyn
        // FnOnce()>` is itself `FnOnce()`, so it passes straight through). The
        // blocking Task's EXECUTION is detached onto the pool (UFCS `Task::detach`
        // — blocking cancellation is cooperative via the `CancelFlag`, never via
        // dropping this pool Task, the locked non-goal #1) so it runs to
        // completion without us awaiting it.
        smol::Task::detach(smol::unblock(work));
    }
}

/// A reference [`Spawner`] backed by smol (behind the `smol` feature).
///
/// `spawn_local` enqueues `!Send` futures onto a smol [`LocalExecutor`] and
/// drives them at [`drain_main_thread_queue`](crate::drain_main_thread_queue)
/// time via the crate's main-thread tick seam (non-blocking enqueue; awaits
/// resume on the main thread at drains). `spawn_blocking` uses
/// [`smol::unblock`]'s global blocking thread pool (run off the main thread).
///
/// Must be used through [`install_spawner`](crate::install_spawner) /
/// [`install_spawner_with_waker`](crate::install_spawner_with_waker): the
/// drive seam posts its ticks through the process-global main-thread queue
/// those installs wire up.
///
/// [`LocalExecutor`]: smol::LocalExecutor
pub fn smol_spawner() -> Arc<dyn Spawner> {
    Arc::new(SmolSpawner::new())
}
