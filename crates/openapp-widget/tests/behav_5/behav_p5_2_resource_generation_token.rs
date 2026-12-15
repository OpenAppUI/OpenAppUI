//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL seam — Phase 5.2 (C / p5-2-4) `Resource` generation-token
//! latest-FETCH-wins drop (out-of-order completion)
//! ════════════════════════════════════════════════════════════════════════
//!
//! This is the EXECUTION-TIME behavioral seam Card C (`p5-2-4`) obligates beyond
//! the source-presence guards (`seam_p5_2_resource_generation_token.rs` +
//! `spec_red_p5_2_loadable_resource_api.rs`): the genuine downstream observable
//! the dossier names — *two refetches whose results arrive OUT OF ORDER leave the
//! backing `Signal` at the LATEST fetch value; the earlier, superseded result is
//! DROPPED, never written* (latest-FETCH-wins, NOT last-COMPLETION-wins).
//!
//! ## How the out-of-order arrival is driven (band-aid-immune)
//!
//! A test `CaptureSpawner` is installed whose `spawn_local` STORES each spawned
//! (already-framework-wrapped) future in a shared slot instead of driving it —
//! so the test owns the completion clock and can resume each fetch's future in a
//! CHOSEN order. Each `Resource` fetch resolves to a DISTINCT `Loadable::Ready`
//! value (its fetch ordinal), so the value the backing `Signal` ends at
//! identifies WHICH fetch's completion won.
//!
//! Sequence: `OwnedRead::new` kicks fetch #0 (generation 0). Two `refetch()`es
//! kick fetch #1 (generation 1) and fetch #2 (generation 2). We then drain the
//! completions OUT OF ORDER — fetch #2 (the LATEST) FIRST, then fetch #1 (the
//! superseded one) LATE. The generation guard MUST:
//!   * write fetch #2's value (its captured generation 2 == the current 2), and
//!   * DROP fetch #1's late completion (its captured generation 1 != current 2)
//!     — so the stale value NEVER clobbers the newer one.
//!
//! ## The observable (a REAL recorded history, not a return-value/trace proxy)
//!
//! A `Vec<u32>` records the `OwnedRead::get()` ordinal AFTER each completion
//! drain. The assertions:
//!   (1) after draining the LATEST (fetch #2) the state is `Ready(2)`;
//!   (2) after the LATE superseded (fetch #1) drains, the state is STILL
//!       `Ready(2)` — fetch #1's value `1` NEVER appears in the recorded history
//!       (the superseded completion was DROPPED, never written).
//! A last-COMPLETION-wins band-aid (unconditional `Signal::set` on completion)
//! would write `Ready(1)` at step (2) and FAIL assertion (2) — the value `1`
//! would clobber `2`. That is the latest-FETCH-wins drop this card ships.
//!
//! ## AP#18 revert-replay
//!
//! Collapse the `RESOURCE-TOKEN:` guarded write into an unconditional
//! `state.set(resolved)` (remove the `if born == generation.get()` test) → the
//! late fetch-#1 completion writes `Ready(1)` → assertion (2) re-REDs. The
//! behavioral observable is the recorded value history, NOT a code flag / trace.
//!
//! ## Thread-affinity
//!
//! `openapp-signals` is main-thread-pinned (`effect`/`Signal` assert main
//! thread). Every body funnels through ONE singleton worker thread via
//! `on_main` (the `task_7cb0d392` cross-thread flake otherwise). The whole
//! `Resource` lifecycle + the manual future drives run on that one worker.

#![forbid(unsafe_code)]

use crate::resource_fixture;
use resource_fixture::OwnedRead;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, Waker};

use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_signals::SignalScope;
use openapp_widget::Loadable;

// ── Singleton worker + serialization (mirrors the sibling loadable seam) ───────

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main;

// ── A test Spawner that CAPTURES spawned futures for manual, out-of-order drive ─
//
// Stored in a thread-local on the (singleton) worker thread so the test can pull
// the framework-wrapped futures out and poll them in a chosen order. `Spawner`
// is `!Send + !Sync` (resolved on the main thread), so the captured futures
// (also `!Send`) live in a thread-local `RefCell`, not a shared Mutex.

thread_local! {
    static CAPTURED: RefCell<Vec<LocalBoxFuture<'static, ()>>> = const { RefCell::new(Vec::new()) };
}

struct CaptureSpawner;

impl Spawner for CaptureSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        CAPTURED.with(|c| c.borrow_mut().push(fut));
    }
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("this seam never spawns a blocking closure");
    }
}

/// Number of futures captured (== number of fetches kicked off so far).
fn captured_count() -> usize {
    CAPTURED.with(|c| c.borrow().len())
}

/// Drive the captured future at index `i` to completion (poll until `Ready`).
/// The `Resource` fetch futures resolve in a single poll (no real await
/// suspension), so one poll completes; the guarded write runs during this poll
/// on THIS (main/worker) thread. Returns whether it completed.
fn drive_to_completion(i: usize) -> bool {
    // Take the future OUT of the captured slot so we own it for the drive (and a
    // completed future is dropped here, not left dangling in the slot).
    let mut fut = CAPTURED.with(|c| {
        let mut v = c.borrow_mut();
        std::mem::replace(&mut v[i], Box::pin(async {}))
    });
    // The std no-op waker (stable since 1.85) — `forbid(unsafe_code)`-clean. The
    // `Resource` fetch futures resolve in a single poll (no real suspension), so
    // the waker is never actually invoked; it only satisfies `Context`.
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    matches!(fut.as_mut().poll(&mut cx), Poll::Ready(()))
}

/// Read the `Resource`'s current `Ready` ordinal, or a sentinel for non-`Ready`
/// states (so the recorded history captures the exact transitions).
fn ready_ordinal(res: &OwnedRead<u32, u32>) -> i64 {
    match res.get() {
        Loadable::Ready(v) => v as i64,
        Loadable::Loading => -1,
        Loadable::Idle => -2,
        Loadable::Failed(_) => -3,
        // (phase6.1 p61-03) Authorized blast: the 5th `Reloading(T)` SWR variant
        // forces an arm onto this exhaustive (no-wildcard) match. This suite tests
        // the generation token, which the new variant does not alter — so the arm
        // is a distinct sentinel that never appears in these tests' histories.
        Loadable::Reloading(_) => -4,
    }
}

#[test]
fn out_of_order_completions_keep_latest_fetch_value() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let history: Vec<i64> = on_main(|| {
        // Install the capturing spawner (+ the MainThreadProxy) on this worker.
        // First-install-wins on the process-global proxy is fine: we never drain
        // the proxy queue here (we drive the captured futures directly).
        install_spawner(Arc::new(CaptureSpawner));
        CAPTURED.with(|c| c.borrow_mut().clear());

        let scope = SignalScope::new();
        scope.run(|| {
            // A per-call ordinal: every fetch the `Resource` kicks off resolves to
            // a DISTINCT `Ready(n)` (its fetch ordinal). The fetcher captures a
            // shared counter so fetch #k resolves to `Ready(k)`.
            let next: Rc<AtomicU32> = Rc::new(AtomicU32::new(0));
            let next_for_fetcher = Rc::clone(&next);
            let fetcher = move || {
                let ord = next_for_fetcher.fetch_add(1, Ordering::SeqCst);
                Box::pin(async move { Loadable::<u32, u32>::Ready(ord) })
                    as LocalBoxFuture<'static, Loadable<u32, u32>>
            };

            // `new` kicks fetch #0 (generation 0); two `refetch`es kick fetch #1
            // (generation 1) and fetch #2 (generation 2). At this point the
            // CaptureSpawner holds three NOT-yet-driven futures.
            let res: OwnedRead<u32, u32> = OwnedRead::new(fetcher);
            res.refetch();
            res.refetch();
            assert_eq!(
                captured_count(),
                3,
                "OwnedRead::new + 2 refetch must each kick exactly one fetch \
                 (spawn_local) — got {} captured futures",
                captured_count()
            );

            let mut hist: Vec<i64> = Vec::new();

            // Drive the LATEST fetch (#2, generation 2) FIRST. Its captured
            // generation 2 == the current generation 2 → it WRITES Ready(2).
            assert!(drive_to_completion(2), "fetch #2 future must complete");
            hist.push(ready_ordinal(&res)); // expect 2

            // Now drive the SUPERSEDED fetch (#1, generation 1) LATE — the
            // out-of-order arrival. Its captured generation 1 != the current 2 →
            // the generation guard DROPS it; it must NOT write Ready(1).
            assert!(drive_to_completion(1), "fetch #1 future must complete");
            hist.push(ready_ordinal(&res)); // expect STILL 2 (not clobbered to 1)

            // Belt-and-suspenders: drive the oldest fetch (#0, generation 0) LATE
            // too — also superseded, also dropped.
            assert!(drive_to_completion(0), "fetch #0 future must complete");
            hist.push(ready_ordinal(&res)); // expect STILL 2

            hist
        })
    });

    // (1) After the LATEST fetch (#2) drained, the state is its value Ready(2).
    assert_eq!(
        history[0], 2,
        "after the LATEST fetch (#2, generation 2) completes, the backing Signal \
         must hold its value Ready(2); recorded history = {history:?}"
    );

    // (2) The superseded out-of-order completions (#1 then #0) are DROPPED — the
    // state STAYS at the latest fetch's value; the stale ordinals 1 and 0 NEVER
    // appear. A last-COMPLETION-wins band-aid would write Ready(1) at step 2.
    assert_eq!(
        history[1], 2,
        "LATEST-WINS DROP VIOLATED: a SUPERSEDED out-of-order completion (fetch \
         #1, generation 1) clobbered the newer Ready(2) — the backing Signal must \
         STAY at the latest fetch value, dropping the stale write. A \
         last-COMPLETION-wins `Resource` (unconditional Signal::set on completion) \
         fails here. recorded history = {history:?}"
    );
    assert_eq!(
        history[2], 2,
        "LATEST-WINS DROP VIOLATED: an even-older superseded completion (fetch #0, \
         generation 0) clobbered Ready(2). recorded history = {history:?}"
    );
    assert!(
        !history.contains(&1) && !history.contains(&0),
        "the SUPERSEDED fetch values (Ready(0) / Ready(1)) must NEVER have been \
         written — they are dropped by the generation token. recorded history = \
         {history:?}"
    );
}
