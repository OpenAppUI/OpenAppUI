//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL seam — Phase 5.2 (D / p5-2-5) `OwnedRead::new_tracked` reactive
//! source-tracking auto-refetch
//! ════════════════════════════════════════════════════════════════════════
//!
//! This is the EXECUTION-TIME behavioral seam Card D (`p5-2-5`) obligates beyond
//! the source-presence guards (`seam_p5_2_resource_source_tracking.rs` +
//! `spec_red_p5_2_loadable_resource_api.rs`): the genuine downstream observable
//! the dossier names — *changing a `Signal` that the fetch closure READ triggers
//! an AUTOMATIC re-fetch* (`Loadable::Loading → Ready(new)`) with NO manual
//! `.refetch()`. This is the novel reactive unit of the whole add-on: the fetch
//! closure's read-set IS its dependency set, tracked through the reactive
//! `effect()` primitive (openapp-signals `effect.rs:84`).
//!
//! ## `-a` vs `-b` (the split this file carries end-to-end)
//!
//! `p5-2-5-a` landed the `effect.rs`-read-tracking wiring + the FIRST auto-refetch
//! and authored the clean 3-state demo
//! (`tracked_signal_write_auto_refetches_loading_then_ready_new`). `p5-2-5-b`
//! LAYERS the correctness the dossier mandates on top, as THREE further behavioral
//! cases in THIS file (no new source-presence guard — the gate is the strengthened
//! seam + neighbors):
//!
//!   1. **Full 3-state transition** — `Ready(old) → Loading → Ready(new)`, the
//!      MIDDLE `Loading` step asserted (NOT just a terminal write). (the `-a` demo,
//!      kept verbatim.)
//!   2. **Re-entrancy / latest-tracked-FETCH-wins**
//!      (`tracked_reentrant_write_supersedes_in_flight_via_generation`): a tracked
//!      write fires a re-run while the PRIOR tracked fetch is still in flight
//!      (un-driven). Driving the two completions OUT OF ORDER — the LATEST first,
//!      the superseded one LATE — must leave the state at the LATEST tracked
//!      fetch's value; the stale in-flight completion is DROPPED by the SAME
//!      Card-C generation token (no second, drifting mechanism), and the prior
//!      Card-A handle was dropped on the re-run.
//!   3. **Scope-disposal sweep**
//!      (`tracking_effect_is_swept_on_scope_disposal`): the tracking effect is
//!      **scope-owned** (`effect()`, NOT `root_effect`), so dropping the owning
//!      `SignalScope` SWEEPS it — a subsequent tracked-source write + flush must
//!      kick NO further fetch. This is the seam Card E (`p5-2-6`) relies on; a
//!      `root_effect`-driven (leaked-past-disposal) tracking ctor fails here.
//!
//! ## What this drives (band-aid-immune)
//!
//! A test `CaptureSpawner` is installed whose `spawn_local` STORES each spawned
//! (already-framework-wrapped) future in a thread-local slot instead of driving
//! it — so the test owns the completion clock and resumes each fetch's future
//! deterministically. The fetcher READS a tracked `Signal<u32>` (`symbol`) and
//! resolves to `Loadable::Ready(<the symbol it READ>)`, so the value the backing
//! `Signal` ends at identifies WHICH source value won.
//!
//! Sequence (the dossier's 3-state-transition acceptance demo):
//!   1. `OwnedRead::new_tracked(fetcher)` — the INITIAL effect run reads
//!      `symbol == 10` (subscribing the effect) and kicks fetch #0. State is
//!      `Loading`. Drive fetch #0 → state becomes `Ready(10)`.
//!   2. `symbol.set(20)` — a write to the TRACKED source. The tracking effect
//!      RE-RUNS automatically (no `.refetch()`): it steps the state back to
//!      `Loading` and kicks fetch #1 (which reads `symbol == 20`). Drive fetch
//!      #1 → state becomes `Ready(20)`.
//!
//! ## The observable (a REAL recorded history, not a return-value/trace proxy)
//!
//! A `Vec<i64>` records `OwnedRead::get()` at each step (the `Ready` ordinal, or a
//! sentinel for `Loading`/`Idle`/`Failed`). The asserted transition is exactly:
//!
//!   [ Ready(10), LOADING, Ready(20) ]
//!     └ step 1     └ step 2a  └ step 2b
//!
//! The load-bearing observables a non-tracking band-aid CANNOT produce:
//!   (a) after `symbol.set(20)` (BEFORE any manual refetch and BEFORE draining the
//!       new fetch) the state has AUTOMATICALLY returned to `Loading` — proving
//!       the write re-ran the effect; an eager non-tracking `OwnedRead::new` would
//!       still read `Ready(10)` here.
//!   (b) after draining the auto-kicked fetch the state is `Ready(20)` — the NEW
//!       source value; an eager non-tracking resource would never have re-fetched,
//!       so it would still read `Ready(10)`.
//!   (c) the auto-kick happened with NO `.refetch()` call anywhere in the test.
//!
//! ## AP#18 revert-replay
//!
//! Revert `new_tracked`'s `effect(move || { … })` wrapper back to an eager
//! non-tracking body (the Card-C `new` shape, no tracking edge) → the
//! `symbol.set(20)` write subscribes nothing, the fetcher never re-runs, the state
//! stays `Ready(10)` → test 1's observables (a) and (b) re-RED AND test 2's
//! re-entrant re-run never fires (only one fetch is ever captured) → it re-REDs at
//! the `captured_count() == 2` assertion. Reverting it to `root_effect` (the
//! never-swept escape hatch) re-REDs test 3 — the effect survives scope disposal
//! and the post-disposal write still kicks a fetch. The behavioral observable is
//! the recorded transition history + captured-fetch count, NOT a code flag / trace
//! / return value.
//!
//! ## Thread-affinity
//!
//! `openapp-signals` is main-thread-pinned (`effect`/`Signal` assert main thread).
//! The whole `Resource` + `Signal` lifecycle + the manual future drives funnel
//! through ONE singleton worker thread via `on_main` (the `task_7cb0d392`
//! cross-thread flake otherwise). Mirrors the sibling
//! `behav_p5_2_resource_generation_token.rs` harness.

#![forbid(unsafe_code)]

use crate::resource_fixture;
use resource_fixture::OwnedRead;
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, Waker};

use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::Loadable;

// ── Singleton worker + serialization (mirrors the sibling resource seam) ───────

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main;

// ── A test Spawner that CAPTURES spawned futures for manual, deterministic drive ─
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
const LOADING: i64 = -1;
const IDLE: i64 = -2;
const FAILED: i64 = -3;
// (phase6.1 p61-03) Authorized blast: the 5th `Reloading(T)` SWR variant forces
// an arm onto this exhaustive (no-wildcard) match. This suite tests source
// tracking, which the new variant does not alter — a distinct sentinel that
// never appears in these tests' histories.
const RELOADING: i64 = -4;

fn ready_ordinal(res: &OwnedRead<u32, u32>) -> i64 {
    match res.get() {
        Loadable::Ready(v) => v as i64,
        Loadable::Loading => LOADING,
        Loadable::Idle => IDLE,
        Loadable::Failed(_) => FAILED,
        Loadable::Reloading(_) => RELOADING,
    }
}

#[test]
fn tracked_signal_write_auto_refetches_loading_then_ready_new() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let history: Vec<i64> = on_main(|| {
        // Install the capturing spawner (+ the MainThreadProxy) on this worker.
        // First-install-wins on the process-global proxy is fine: we never drain
        // the proxy queue here (we drive the captured futures directly).
        install_spawner(Arc::new(CaptureSpawner));
        CAPTURED.with(|c| c.borrow_mut().clear());

        let scope = SignalScope::new();
        scope.run(|| {
            // The TRACKED source. The fetcher READS it synchronously inside the
            // tracking `effect`, so a later `symbol.set(..)` write auto-refetches.
            let symbol: Signal<u32> = Signal::new(10);

            // The fetcher resolves to `Ready(<the symbol value it READ>)` so the
            // backing state's value identifies which source value the fetch saw.
            // The synchronous `symbol.get()` is the tracked subscription edge.
            let symbol_for_fetcher = symbol.clone();
            let fetcher = move || {
                let s = symbol_for_fetcher.get(); // ← TRACKED read (subscribes the effect)
                Box::pin(async move { Loadable::<u32, u32>::Ready(s) })
                    as LocalBoxFuture<'static, Loadable<u32, u32>>
            };

            // `new_tracked` installs the tracking effect; the INITIAL run kicks
            // fetch #0 (reads symbol == 10). State is `Loading`, one captured fut.
            let res: OwnedRead<u32, u32> = OwnedRead::new_tracked(fetcher);
            assert_eq!(
                captured_count(),
                1,
                "new_tracked's initial effect run must kick exactly ONE fetch — \
                 got {} captured futures",
                captured_count()
            );

            let mut hist: Vec<i64> = Vec::new();

            // ── Step 1: drive fetch #0 → state becomes Ready(10). ──
            assert!(drive_to_completion(0), "fetch #0 future must complete");
            hist.push(ready_ordinal(&res)); // expect Ready(10) == 10

            // ── Step 2a: WRITE the tracked source. NO `.refetch()` call. ──
            // The tracking effect must AUTOMATICALLY re-run: step the state back
            // to `Loading` and kick a fresh fetch (reading symbol == 20).
            //
            // `Signal::set` ENQUEUES dirty subscribers; they re-run on the next
            // `SignalRuntime::flush()` (signal.rs:485 — "Subscribers run on the
            // next flush, not [immediately]") — the per-frame drain the
            // production runtime calls every frame. We pump it MANUALLY here
            // (the test owns the frame clock), exactly as `effect.rs`'s own
            // rustdoc example does. This is a HARNESS step, not a band-aid: the
            // re-run is driven by the genuine tracked-dependency edge
            // `new_tracked`'s `effect` recorded — reverting the `effect`-wrap
            // (the AP#18 arm) leaves the effect unsubscribed, so this flush
            // re-runs nothing and the state stays Ready(10).
            symbol.set(20);
            SignalRuntime::flush();
            hist.push(ready_ordinal(&res)); // expect LOADING (auto re-run, pre-drain)
            assert_eq!(
                captured_count(),
                2,
                "writing the tracked `symbol` must AUTO-kick a second fetch with \
                 NO manual refetch — got {} captured futures",
                captured_count()
            );

            // ── Step 2b: drive the AUTO-kicked fetch #1 → state becomes Ready(20). ──
            assert!(
                drive_to_completion(1),
                "auto-kicked fetch #1 future must complete"
            );
            hist.push(ready_ordinal(&res)); // expect Ready(20) == 20

            hist
        })
    });

    // The full transition the dossier acceptance demo names:
    //   Ready(10) → (tracked write) → Loading → (drive) → Ready(20).
    assert_eq!(
        history.len(),
        3,
        "expected exactly three recorded steps; recorded history = {history:?}"
    );

    // (1) After the first fetch drained, the state holds the ORIGINAL source value.
    assert_eq!(
        history[0], 10,
        "after the initial tracked fetch (symbol == 10) completes, the backing \
         Signal must hold Ready(10); recorded history = {history:?}"
    );

    // (2a) The tracked write AUTOMATICALLY returned the state to Loading — proof
    // the `symbol.set(20)` write re-ran the tracking effect WITH NO manual
    // refetch. A non-tracking eager `OwnedRead::new` would still read Ready(10).
    assert_eq!(
        history[1], LOADING,
        "AUTO-REFETCH VIOLATED: writing the tracked source `symbol` did NOT return \
         the state to Loading — the tracking effect did not re-run on the write. A \
         non-tracking eager `Resource` (no `effect`-wrapped fetch) fails here \
         (would stay Ready(10)). recorded history = {history:?}"
    );

    // (2b) After draining the auto-kicked fetch, the state holds the NEW source
    // value — the re-run fetcher read `symbol == 20`. A non-tracking resource
    // would never have re-fetched and would still read Ready(10).
    assert_eq!(
        history[2], 20,
        "AUTO-REFETCH VIOLATED: after the auto-kicked fetch drained, the backing \
         Signal does not hold the NEW source value Ready(20) — the tracked write \
         did not drive a fresh fetch. recorded history = {history:?}"
    );
}

// ════════════════════════════════════════════════════════════════════════
// `-b` test 2 — RE-ENTRANCY: a tracked write fires a re-run while the PRIOR
// tracked fetch is still IN FLIGHT; the SAME Card-C generation token leaves the
// state at the LATEST tracked fetch's value (latest-tracked-FETCH-wins) and the
// superseded in-flight completion is DROPPED.
// ════════════════════════════════════════════════════════════════════════
//
// This is the source-tracking analogue of the Card-C
// `out_of_order_completions_keep_latest_fetch_value` seam, driven through the
// AUTOMATIC re-run path (NO manual `refetch`): the second fetch is kicked by a
// tracked-`Signal` write while the first is still un-driven (genuinely
// re-entrant), and the two completions arrive OUT OF ORDER (latest first).
//
// Sequence:
//   * `new_tracked` reads `symbol == 10`, kicks fetch #0 under generation 0 —
//     LEFT in flight (NOT driven).
//   * `symbol.set(20)` + flush → the tracking effect RE-RUNS while fetch #0 is
//     still in flight: it bumps the generation to 1, DROPS fetch #0's `CancelHandle`
//     (Card-A cooperative cancel of the abandoned fetch), steps the state to
//     `Loading`, reads `symbol == 20`, and kicks fetch #1 under generation 1.
//   * Drive fetch #1 (the LATEST) FIRST → captured generation 1 == current 1 →
//     writes `Ready(20)`.
//   * Drive fetch #0 (the SUPERSEDED in-flight one) LATE → captured generation 0
//     != current 1 → the generation guard DROPS it; the stale `Ready(10)` is NEVER
//     written.
//
// The load-bearing observable a band-aid CANNOT produce: after the late stale
// completion drains the state is STILL `Ready(20)` — the value `10` (the
// superseded in-flight fetch's source value) NEVER appears. A `new_tracked` that
// re-used a SECOND, drifting generation mechanism (instead of Card C's token), or
// that did NOT bump the generation on the re-run, would let the late `Ready(10)`
// clobber `Ready(20)` and FAIL here.
#[test]
fn tracked_reentrant_write_supersedes_in_flight_via_generation() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let history: Vec<i64> = on_main(|| {
        install_spawner(Arc::new(CaptureSpawner));
        CAPTURED.with(|c| c.borrow_mut().clear());

        let scope = SignalScope::new();
        scope.run(|| {
            let symbol: Signal<u32> = Signal::new(10);
            // The fetcher resolves to `Ready(<the symbol it READ>)`, so the value
            // the backing `Signal` ends at identifies WHICH source value's fetch
            // won. The synchronous `symbol.get()` is the tracked edge.
            let symbol_for_fetcher = symbol.clone();
            let fetcher = move || {
                let s = symbol_for_fetcher.get(); // ← TRACKED read (subscribes the effect)
                Box::pin(async move { Loadable::<u32, u32>::Ready(s) })
                    as LocalBoxFuture<'static, Loadable<u32, u32>>
            };

            // `new_tracked` kicks fetch #0 (reads symbol == 10, generation 0).
            // We DO NOT drive it — it stays in flight.
            let res: OwnedRead<u32, u32> = OwnedRead::new_tracked(fetcher);
            assert_eq!(
                captured_count(),
                1,
                "new_tracked's initial run must kick exactly ONE fetch; got {}",
                captured_count()
            );

            // RE-ENTRANT tracked write WHILE fetch #0 is in flight. NO `.refetch()`.
            // The tracking effect re-runs (auto), bumps the generation, drops fetch
            // #0's handle, and kicks fetch #1 (reads symbol == 20, generation 1).
            symbol.set(20);
            SignalRuntime::flush();
            assert_eq!(
                captured_count(),
                2,
                "the re-entrant tracked write must AUTO-kick a SECOND fetch while \
                 the first is still in flight (no manual refetch); got {}",
                captured_count()
            );

            let mut hist: Vec<i64> = Vec::new();

            // Drive the LATEST tracked fetch (#1, generation 1) FIRST → writes
            // Ready(20) (captured generation 1 == current 1).
            assert!(drive_to_completion(1), "latest fetch #1 must complete");
            hist.push(ready_ordinal(&res)); // expect Ready(20) == 20

            // Drive the SUPERSEDED in-flight fetch (#0, generation 0) LATE — the
            // out-of-order arrival. Captured generation 0 != current 1 → the
            // generation guard DROPS it; the stale Ready(10) is NEVER written.
            assert!(drive_to_completion(0), "superseded fetch #0 must complete");
            hist.push(ready_ordinal(&res)); // expect STILL Ready(20) (not clobbered to 10)

            hist
        })
    });

    assert_eq!(
        history.len(),
        2,
        "expected two recorded steps; recorded history = {history:?}"
    );

    // (1) After the LATEST tracked fetch (#1) drained, the state holds the NEW
    // source value Ready(20).
    assert_eq!(
        history[0], 20,
        "after the LATEST tracked fetch (#1, source == 20, generation 1) completes, \
         the backing Signal must hold Ready(20); recorded history = {history:?}"
    );

    // (2) The SUPERSEDED in-flight completion (#0, source == 10, generation 0)
    // arriving LATE is DROPPED — the state STAYS at the latest tracked fetch value;
    // the stale source value 10 NEVER appears. A second drifting generation
    // mechanism, or no generation bump on the re-run, would clobber Ready(20) here.
    assert_eq!(
        history[1], 20,
        "RE-ENTRANT LATEST-WINS VIOLATED: a SUPERSEDED in-flight tracked fetch (#0, \
         source == 10) arriving out of order clobbered the newer Ready(20). The \
         re-run must bump the SAME Card-C generation token so the stale completion \
         is dropped. recorded history = {history:?}"
    );
    assert!(
        !history.contains(&10),
        "the SUPERSEDED in-flight tracked fetch's value Ready(10) must NEVER have \
         been written — it is dropped by the generation token. recorded history = \
         {history:?}"
    );
}

// ════════════════════════════════════════════════════════════════════════
// `-b` test 3 — SCOPE-DISPOSAL SWEEP: the tracking effect is scope-owned, so
// dropping the owning `SignalScope` SWEEPS it; a subsequent tracked-source write
// kicks NO further fetch.
// ════════════════════════════════════════════════════════════════════════
//
// This pins the seam Card E (`p5-2-6`) relies on: `new_tracked` installs the
// tracking effect via the SCOPE-OWNED `effect()` (NOT `root_effect`), so the
// effect homes in the currently-active `SignalScope` and the scope's disposal
// sweeps it (`SignalScope::drop`, scope.rs:170-187 disposes the scope's `Effect`
// computations). After the scope drops, a write to a still-live tracked source
// must NOT re-run the (now-swept) effect — NO further fetch is kicked.
//
// CRUCIAL setup detail: the tracked `symbol` lives in the DEFAULT (never-disposed)
// scope — created OUTSIDE the inner `inner_scope.run(..)` — so the post-disposal
// `symbol.set(..)` is a LEGAL write (the D2 dead-scope-panic contract is NOT
// engaged: `symbol`'s cell is still alive). Only the `Resource`'s TRACKING EFFECT
// is homed in (and swept with) `inner_scope`. This mirrors the realistic Card-E
// shape: source signals in a longer-lived scope, the per-widget `Resource` + its
// tracking effect in a per-widget scope that gets disposed.
//
// The load-bearing observable: AFTER `drop(inner_scope)` the tracked write +
// flush kicks NO new fetch (`captured_count()` stays at its pre-disposal value).
// A `root_effect`-driven (never-swept) tracking ctor would survive disposal and
// kick a fetch here — this test re-REDs under that revert (AP#18).
#[test]
fn tracking_effect_is_swept_on_scope_disposal() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (count_after_init, count_after_post_disposal_write): (usize, usize) = on_main(|| {
        install_spawner(Arc::new(CaptureSpawner));
        CAPTURED.with(|c| c.borrow_mut().clear());

        // The tracked source lives in the DEFAULT scope (no active explicit scope
        // here), so it OUTLIVES `inner_scope` and the post-disposal write below is
        // a legal write (not a D2 dead-scope panic).
        let symbol: Signal<u32> = Signal::new(10);
        let symbol_for_fetcher = symbol.clone();

        // The `Resource` (and thus its tracking effect, homed in the active scope)
        // is constructed INSIDE `inner_scope`. We return the `Resource` OUT of
        // `inner_scope.run(..)` so it OUTLIVES the scope — only the tracking effect
        // is swept on disposal, not the `Resource` value itself.
        let inner_scope = SignalScope::new();
        let res: OwnedRead<u32, u32> = inner_scope.run(|| {
            let fetcher = move || {
                let s = symbol_for_fetcher.get(); // ← TRACKED read (subscribes the effect)
                Box::pin(async move { Loadable::<u32, u32>::Ready(s) })
                    as LocalBoxFuture<'static, Loadable<u32, u32>>
            };
            // The initial effect run (inside `inner_scope`) kicks fetch #0 and
            // subscribes the tracking effect to `symbol`.
            OwnedRead::new_tracked(fetcher)
        });

        let count_after_init = captured_count();

        // Sanity: while the scope is ALIVE, a tracked write DOES re-run the effect
        // (proving the tracking edge is real before we sweep it). Drive that fetch
        // so the state settles, then re-establish the captured-count baseline.
        symbol.set(20);
        SignalRuntime::flush();
        assert_eq!(
            captured_count(),
            count_after_init + 1,
            "pre-disposal sanity: while `inner_scope` is alive a tracked write must \
             re-run the effect and kick a fetch; got {} (expected {})",
            captured_count(),
            count_after_init + 1
        );
        // Drive every outstanding fetch so nothing is left dangling.
        for i in 0..captured_count() {
            let _ = drive_to_completion(i);
        }
        let count_before_disposal = captured_count();

        // ── DISPOSE the scope that owns the tracking effect. ──
        // `SignalScope::drop` sweeps the scope's `Effect` computations — the
        // `new_tracked` tracking effect among them — UNSUBSCRIBING it from
        // `symbol`. The `Resource` value itself stays alive (`res` below); only its
        // tracking edge is gone. (The retained `EffectHandle` on `res` becomes an
        // idempotent no-op on its eventual drop — the key was already removed.)
        drop(inner_scope);

        // ── Post-disposal tracked write. ──
        // `symbol` is still alive (default scope), so this `set` is legal. The
        // tracking effect was SWEPT, so the flush must re-run NOTHING — NO new
        // fetch is kicked.
        symbol.set(30);
        SignalRuntime::flush();
        let count_after_post_disposal_write = captured_count();

        // Keep `res` alive across the whole sequence so its `Drop` does not race
        // the scope sweep we are measuring; drop it explicitly now (idempotent).
        drop(res);

        (count_before_disposal, count_after_post_disposal_write)
    });

    // The disposal sweep MUST have stopped the auto-refetch: the post-disposal
    // tracked write kicked NO further fetch. A `root_effect`-driven (never-swept)
    // tracking ctor would survive disposal and increment the count here.
    assert_eq!(
        count_after_post_disposal_write, count_after_init,
        "SCOPE-DISPOSAL SWEEP VIOLATED: after dropping the `SignalScope` that owns \
         the tracking effect, a write to the still-live tracked source kicked a \
         FURTHER fetch (captured count {count_after_post_disposal_write}, expected \
         {count_after_init}) — the tracking effect was NOT swept. `new_tracked` \
         must use the SCOPE-OWNED `effect()` (not the never-swept `root_effect`) so \
         Card E's scope disposal can abort the tracking edge."
    );
}
