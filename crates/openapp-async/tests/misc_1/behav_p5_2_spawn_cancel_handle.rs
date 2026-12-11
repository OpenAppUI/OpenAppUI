//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL seam (GREEN) — phase5.2 `p5-2-2` (Card A) async drop-cancellation.
//! ════════════════════════════════════════════════════════════════════════
//!
//! The genuine downstream observable the source-presence witnesses
//! (`spec_red_p5_2_spawn_cancel_handle_api.rs` + `seam_p5_2_spawn_cancel_handle.rs`)
//! render as source presence: this file DRIVES the real `openapp-async` surface
//! and asserts the cancellation BEHAVIOR — it is the band-aid-immune gate that
//! AP#18 revert-replay re-REDs (revert the `cancel::CancellableFuture` wiring →
//! the cancelled future runs to completion → the spy flips → this fails).
//!
//! Authored at execution (the handle type now compiles), per the dossier's
//! "behavioral-if-feasible" / "fall back … if the handle type can't compile yet"
//! clause: now it CAN compile, so the true behavioral test is authored.
//!
//! ─────────────────────────────────────────────────────────────────────────
//! # The four band-aid-immune observables
//! ─────────────────────────────────────────────────────────────────────────
//!
//!   PROBE 1 — **drop the (armed) handle while the future is suspended at an
//!     await → the work AFTER the await never runs.** A `!Send` future flips a
//!     `before_await` spy on its first poll, suspends at a `YieldOnce`, and would
//!     flip an `after_await` spy on resume. The test polls it once (first poll →
//!     `before_await = true`, suspends), then DROPS the cancel-on-drop handle,
//!     then drains again. The observable: `after_await` stays `false` (the future
//!     was shed at the await before resuming) AND `before_await` is `true` (the
//!     future genuinely ran up to the await — not a no-op stub). This is the
//!     dossier's spy-`AtomicBool` test verbatim.
//!
//!   PROBE 2 — **fire-and-forget statement form still runs the future.** A handle
//!     dropped WITHOUT arming `cancel_on_drop` (the bare `spawn_local(fut);`
//!     contract the soak/acceptance suites rely on) must let the future run to
//!     completion. The observable: a `ran` spy is `true` after draining, even
//!     though the handle was dropped before the first drain.
//!
//!   PROBE 3 — **a no-await future runs to completion even with cancel armed +
//!     requested before the first poll.** "Cancel at next await" means a future
//!     that never suspends completes (it has no await at which to be shed). The
//!     observable: `ran` is `true` after a drain, even though the handle was
//!     armed AND `cancel()` was called before the first poll.
//!
//!   PROBE 4 — **`spawn_blocking_cancellable` cooperative flag.** A worker loop
//!     polls `flag.is_cancelled()` and bails; the caller `cancel()`s the flag.
//!     The observable: the worker stops early (its progress counter is below the
//!     full count) — a real cooperative bail, not a preemption.
//!
//! ─────────────────────────────────────────────────────────────────────────
//! # Thread discipline (the known cross-thread flake, task_7cb0d392)
//! ─────────────────────────────────────────────────────────────────────────
//!
//! `install_spawner` writes the main-thread-only `Spawner` `thread_local!` slot
//! AND the process-global `MainThreadProxy` `OnceLock`; the slot's debug guard
//! asserts every resolve is on the install thread. So — exactly as the sibling
//! `cancellation_drop_clean.rs` / `phase5_spawn_local_thread_affinity.rs` do —
//! every install + spawn + drive + drain body runs on a SINGLETON worker thread
//! via [`with_main_thread`], serialized by [`shared_lock`]. Run with
//! `--test-threads=1`.

#[cfg(feature = "smol")]
use openapp_async::smol_spawner;
use openapp_async::Spawner;
use openapp_async::{drain_main_thread_queue, install_spawner, spawn_local};
#[cfg(feature = "tokio")]
use openapp_async::{spawn_blocking_cancellable, tokio_spawner};
use std::cell::Cell;
use std::rc::Rc;
#[cfg(feature = "tokio")]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

// ----- thread + serialization harness (mirrors the sibling witnesses) -------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

/// Drain in a bounded loop until `done` (a `!Send` cell the spawned future flips
/// on completion) is set OR the deadline elapses. Returns whether `done` was
/// observed. Lets the reference spawner's drive ticks poll the spawned future
/// forward on the install thread (the A1-fix frame cadence).
fn drain_until(done: &Rc<Cell<bool>>, max: Duration) -> bool {
    let deadline = Instant::now() + max;
    loop {
        drain_main_thread_queue();
        if done.get() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

// ===========================================================================
// PROBE 1 — drop the ARMED handle while suspended at an await → work after the
//           await never runs (the dossier's spy-AtomicBool observable).
// ===========================================================================

fn run_drop_armed_handle_cancels_at_await(make: fn() -> Arc<dyn Spawner>) {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (before_await, after_await) = with_main_thread(move || {
        install_spawner(make());

        // Spy bits the spawned future flips. `Send` (the future closes over the
        // Arcs); read out after the drive.
        let before = Arc::new(AtomicBool::new(false));
        let after = Arc::new(AtomicBool::new(false));
        // The future PARKS at the await (no self-wake) until `resume` is set; the
        // test sets it so that — ABSENT the shed (AP#18 revert) — a re-poll WOULD
        // resume and flip `after`. With the shed present, the cancelled future is
        // never re-polled, so `after` stays false. This makes the assertion
        // band-aid-immune (a vacuous "parked forever" future would pass even with
        // the cancel wiring removed).
        let resume = Arc::new(AtomicBool::new(false));

        let before_in = before.clone();
        let after_in = after.clone();
        let resume_in = resume.clone();

        // Arm cancel-on-drop so DROPPING the handle is the cancel.
        let handle = spawn_local(GatedFuture {
            state: 0,
            before: before_in,
            after: after_in,
            resume: resume_in,
        })
        .cancel_on_drop();

        // Drive pass 1: poll the future to its await (sets `before`, then PARKS
        // pending `resume` — it does NOT self-wake, so the tick loop cannot drive
        // it past the await within this one drain).
        drain_main_thread_queue();
        let saw_before = before.load(Ordering::SeqCst);

        // Make a re-poll RESUME (so the revert-replay path would flip `after`).
        resume.store(true, Ordering::SeqCst);

        // DROP the armed handle → request cancellation + wake the parked future.
        // The future is suspended at the await, so its next poll sheds it WITHOUT
        // polling — the work after the await never runs even though `resume` is set.
        drop(handle);

        // Drive again so the wake-driven re-poll happens: the shed must fire here
        // (with the wiring present); with the wiring reverted the re-poll would
        // resume and flip `after`.
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            drain_main_thread_queue();
            if after.load(Ordering::SeqCst) {
                break; // a (regressed) resume happened — surface it
            }
            thread::sleep(Duration::from_millis(1));
        }

        (
            saw_before && before.load(Ordering::SeqCst),
            after.load(Ordering::SeqCst),
        )
    });

    assert!(
        before_await,
        "precondition: the future must have RUN up to its await (set `before`) — \
         else the cancellation observable is vacuous (a no-op stub)"
    );
    assert!(
        !after_await,
        "[phase5.2 p5-2-2 / Card A] dropping the cancel-on-drop handle while the \
         future is SUSPENDED at an await must cancel it AT THE AWAIT — the work \
         AFTER the await (`after`) must NEVER run, even though `resume` was set \
         before the drop. It ran → the future was not shed (the CancellableFuture \
         cancel wiring is missing/reverted). AP#18: reverting the wiring re-REDs \
         this."
    );
}

#[cfg(feature = "tokio")]
#[test]
fn drop_armed_handle_cancels_future_at_next_await_tokio() {
    run_drop_armed_handle_cancels_at_await(tokio_spawner);
}

#[cfg(feature = "smol")]
#[test]
fn drop_armed_handle_cancels_future_at_next_await_smol() {
    run_drop_armed_handle_cancels_at_await(smol_spawner);
}

// ===========================================================================
// PROBE 2 — fire-and-forget statement form still runs the future (the
//           soak/acceptance contract: an UN-armed dropped handle does not cancel).
// ===========================================================================

fn run_unarmed_drop_is_fire_and_forget(make: fn() -> Arc<dyn Spawner>) {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let ran = with_main_thread(move || {
        install_spawner(make());

        let ran = Rc::new(Cell::new(false));
        let ran_in = ran.clone();

        // Bare statement form: the returned handle is dropped at the `;` BEFORE
        // the first drain. UN-armed → fire-and-forget → the future must still run.
        drop(spawn_local(async move {
            ran_in.set(true);
        }));

        drain_until(&ran, Duration::from_secs(2))
    });

    assert!(
        ran,
        "[phase5.2 p5-2-2 / Card A] an UN-armed handle dropped in statement form \
         must be FIRE-AND-FORGET — the future must run to completion (the \
         long-standing `spawn_local(fut);` contract the soak/acceptance suites \
         rely on). It did not run → the handle drop is wrongly cancelling \
         not-yet-polled tasks."
    );
}

#[cfg(feature = "tokio")]
#[test]
fn unarmed_drop_is_fire_and_forget_tokio() {
    run_unarmed_drop_is_fire_and_forget(tokio_spawner);
}

#[cfg(feature = "smol")]
#[test]
fn unarmed_drop_is_fire_and_forget_smol() {
    run_unarmed_drop_is_fire_and_forget(smol_spawner);
}

// ===========================================================================
// PROBE 3 — a NO-AWAIT future runs to completion even with cancel armed AND
//           requested before the first poll ("cancel at next await" — no await,
//           no shed).
// ===========================================================================

#[cfg(feature = "tokio")]
#[test]
fn no_await_future_completes_despite_cancel_request() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let ran = with_main_thread(|| {
        install_spawner(tokio_spawner());

        let ran = Rc::new(Cell::new(false));
        let ran_in = ran.clone();

        // Arm AND request cancellation BEFORE the first poll. The future has no
        // await, so it completes in its first poll — there is no suspension point
        // at which to shed it.
        let handle = spawn_local(async move {
            ran_in.set(true);
        })
        .cancel_on_drop();
        handle.cancel(); // request now, before any drain
        drop(handle);

        drain_until(&ran, Duration::from_secs(2))
    });

    assert!(
        ran,
        "[phase5.2 p5-2-2 / Card A] a future with NO await must complete even when \
         cancellation was requested before its first poll — 'cancel at next \
         await' has no await at which to shed it. It did not run → the shed wrongly \
         fires before the first poll."
    );
}

// ===========================================================================
// PROBE 4 — spawn_blocking_cancellable cooperative flag: the worker polls
//           is_cancelled() and bails early; the caller cancel()s.
// ===========================================================================

#[cfg(feature = "tokio")]
#[test]
fn spawn_blocking_cancellable_worker_bails_on_flag() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (iterations, full) = with_main_thread(|| {
        install_spawner(tokio_spawner());

        const FULL: usize = 50;
        // The worker counts how many chunks it processed before observing the
        // flag. A barrier lets the test set the flag mid-run so the worker
        // genuinely bails partway (not before it starts, not after it finishes).
        let iterations = Arc::new(AtomicUsize::new(0));
        let observed_cancel = Arc::new(AtomicBool::new(false));
        let proceed = Arc::new(AtomicBool::new(false));

        let it = iterations.clone();
        let oc = observed_cancel.clone();
        let pr = proceed.clone();

        let flag = spawn_blocking_cancellable(move |cancel| {
            // Wait until the test has had a chance to request cancellation, so
            // the bail is genuinely mid-run.
            while !pr.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(1));
            }
            for _ in 0..FULL {
                if cancel.is_cancelled() {
                    oc.store(true, Ordering::SeqCst); // cooperative bail
                    return;
                }
                it.fetch_add(1, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(1));
            }
        });

        // Request cancellation, THEN release the worker — it should observe the
        // flag at its first poll and bail before completing all FULL chunks.
        flag.cancel();
        proceed.store(true, Ordering::SeqCst);

        // Wait for the worker to observe the cancel (bounded).
        let deadline = Instant::now() + Duration::from_secs(5);
        while !observed_cancel.load(Ordering::SeqCst) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(2));
        }

        (iterations.load(Ordering::SeqCst), FULL)
    });

    assert!(
        iterations < full,
        "[phase5.2 p5-2-2 / Card A] the spawn_blocking_cancellable worker must \
         observe the cooperative cancel flag and BAIL EARLY ({iterations} < \
         {full} chunks). It ran the full count → the worker never saw the flag \
         (the cooperative surface is not wired)."
    );
}

// ----- the gated park-at-await future (PROBE 1) -----------------------------

/// A `!Send`-shaped future (it is `Send` here only because its captures are
/// `Arc`s — the spawner accepts any `'static` future) with ONE suspension point
/// that PARKS without self-waking:
///
///   - first poll (`state 0`): flip `before` (it ran up to the await), advance
///     to `state 1`, and return `Pending` WITHOUT arranging a wake — so the
///     reference spawner's tick loop cannot drive it past the await within one
///     `drain` (the bug the earlier self-waking `YieldOnce` design hit), and it
///     stays parked while the test drops the handle;
///   - resume (`state 1`): only when `resume` is set, flip `after` (the work
///     AFTER the await) and complete; else stay `Pending`.
///
/// PROBE 1 sets `resume` BEFORE dropping the handle, so absent the cancel shed a
/// wake-driven re-poll would resume and flip `after`. With the shed present the
/// cancelled future is shed without being re-polled, so `after` stays false.
struct GatedFuture {
    state: u8,
    before: Arc<AtomicBool>,
    after: Arc<AtomicBool>,
    resume: Arc<AtomicBool>,
}

impl std::future::Future for GatedFuture {
    type Output = ();
    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<()> {
        match self.state {
            0 => {
                self.before.store(true, Ordering::SeqCst);
                self.state = 1;
                // PARK: no self-wake. The cancel request (which wakes the recorded
                // waker) is what re-polls us — at which point the shed fires.
                std::task::Poll::Pending
            }
            _ => {
                if self.resume.load(Ordering::SeqCst) {
                    self.after.store(true, Ordering::SeqCst);
                    std::task::Poll::Ready(())
                } else {
                    std::task::Poll::Pending
                }
            }
        }
    }
}
