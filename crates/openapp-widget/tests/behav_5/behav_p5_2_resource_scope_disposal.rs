//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL seam — Phase 5.2 (E / p5-2-6) `Resource` scope-tied disposal +
//! cancellation: a completion landing AFTER scope disposal does NOT panic and
//! is DROPPED.
//! ════════════════════════════════════════════════════════════════════════
//!
//! This is the EXECUTION-TIME behavioral seam Card E (`p5-2-6`) obligates beyond
//! the source-presence guards (`seam_p5_2_resource_scope_disposal.rs`): the
//! genuine downstream observable the design dossier names — *"a completion
//! landing AFTER the owning `SignalScope` is disposed does NOT panic and is
//! dropped"* (ASYNC_RESOURCE_SCOPING.md §"The dead-scope panic (Card E
//! motivation)"). It reproduces the post-disposal arrival routed THROUGH the
//! `Resource` boundary (`new_in_scope` + `Drop for Resource`), the band-aid-immune
//! cousin of the source-presence witness. (The dossier's "dead-scope panic"
//! framing is V1 history — see the V1 → V2 section below for what the guard
//! prevents at HEAD.)
//!
//! ## The race this drives (band-aid-immune)
//!
//! The fast-Back press: the owning subtree's `SignalScope` is disposed WHILE a
//! `Resource`'s fetch is still in flight; the worker fetch then finishes and the
//! main-thread drain resumes the completion future.
//!
//! Card E closes it at the `Resource` boundary: `new_in_scope` registers a
//! scope-owned disposal guard; `SignalScope::drop` sweeps it (flipping the
//! liveness flag + cancelling the in-flight handle) BEFORE the completion drains;
//! the completion reads the liveness flag AT DRAIN TIME (inside the future body)
//! and DROPS its resolved result without ever calling `Signal::set`.
//!
//! ## V1 → V2: what the guard prevents CHANGED, so what this test measures did
//!
//! Under the V1 signal lifetimes the late `Signal::set` indexed the SlotMap cell
//! `SignalScope::drop` had already removed and PANICKED (D2 fail-loud), so the
//! whole observable could be "was a panic caught and marshaled?". Under V2
//! (ARCH §4.3) a `Signal<T>` is an OWNING handle, the `Resource` owns its backing
//! signals, the completion future holds its own clones, and no scope sweeps any
//! of them — so an unguarded late write would SUCCEED. The panic-marshal
//! observable therefore no longer discriminates guard from no-guard on its own,
//! and this file's assertions are correspondingly re-based: the load-bearing
//! observable is now **the backing state itself**, and the panic-marshal check is
//! retained as the weaker end-to-end "the drain stayed clean" arm.
//!
//! What the guard prevents at HEAD is a STALE PUBLISH (and the flush + repaint
//! that publishing wakes) into a resource whose subtree is gone — see
//! `reactive.rs`'s `OwnedRead::alive` rustdoc for the full accounting.
//!
//! ## What this drives (the test owns the completion clock)
//!
//! A test `CaptureSpawner` STORES each spawned (already-framework-wrapped) future
//! in a thread-local slot instead of driving it — so the test can hold the fetch
//! in flight, DISPOSE the owning scope, and THEN drain the completion (the
//! out-of-lifetime arrival). Mirrors the sibling
//! `behav_p5_2_resource_generation_token.rs` / `behav_p5_2_resource_source_tracking.rs`
//! harness.
//!
//! Sequence:
//!   1. `inner_scope = SignalScope::new()`. INSIDE it,
//!      `OwnedRead::new_in_scope(&inner_scope, fetcher)` — the disposal-guard
//!      EFFECT is owned by `inner_scope`; the backing `Signal<Loadable>` is owned
//!      by the `Resource` itself (V2, ARCH §4.3). The eager fetch is CAPTURED
//!      (NOT driven): one future sits in flight.
//!   2. `drop(inner_scope)` — disposes the scope: sweeps the disposal-guard
//!      effect (flips `alive` → `false`, cancels the handle). Under V2 it does
//!      NOT remove the backing `Signal` cells — the `Resource` owns those.
//!   3. Drive the captured completion future LATE — AFTER disposal. The completion
//!      resolves `fut.await`, reads `alive == false`, and RETURNS without
//!      `Signal::set`.
//!
//! ## The observables (REAL recorded facts, not return-value/trace proxies)
//!
//! The band-aid-immune observable is **the `Resource`'s own published state**:
//! the three cells the completion would have written, read back through the
//! public surface a consumer uses. It is not the drive's return value — the
//! §13.2 panic-isolation guard (`openapp-async` `panic.rs`, `catch_unwind`
//! INSIDE `poll`) makes the drive report `Ready(())` whatever happens, so a
//! caught panic surfaces only as an `async::panic` marshal on the main-thread
//! queue. That queue is checked too, as the weaker companion arm.
//!
//!   (A) **THE LOAD-BEARING ARM.** AFTER the late drive, the `Resource`'s own
//!       published state is UNTOUCHED: `res.get()` is still `Loading`, `latest()`
//!       is still `None`, and `loading()` is still `true`. The fetcher resolves
//!       to the distinct `Ready(99)`, so if the completion had written, all three
//!       would have moved (`state.set(resolved)`, `latest.set(Some(99))`,
//!       `loading.set(false)` are the three writes the guard skips). There is no
//!       return value to tweak and no counter to fudge — either the write landed
//!       in the cells or it did not.
//!   (A2) the main-thread post queue is EMPTY
//!       (`has_queued_main_thread_work() == false`) — the completion returned
//!       cleanly with no caught panic to marshal. Under V1 this arm carried the
//!       whole test; under V2 it is the weaker end-to-end companion to (A), kept
//!       because a drain that starts marshaling panics is a regression whatever
//!       caused it.
//!   (B) a CONTROL raw `Signal::set` on a *separately captured* scope-owned signal
//!       AFTER the same disposal SUCCEEDS — the held handle co-owns its cell, so
//!       scope disposal does not retire it. That is the V2 self-check: it proves
//!       the cells really do outlive the scope, which is exactly why (A) has to
//!       measure the VALUE rather than a panic.
//!
//! ## AP#18 revert-replay (the genuine downstream proof)
//!
//! Remove the drain-time liveness guard from `spawn_fetch_into`'s completion
//! (`if !alive_for_completion.get() { return; }`) → the late completion reaches
//! `latest.set(Some(99))` / `loading.set(false)` / `state.set(Ready(99))` on the
//! retired `Resource`'s still-live cells → observable (A) re-REDs on all three
//! values. MEASURED, not asserted: with the guard deleted this file fails with
//! "the retired completion PUBLISHED into the `Resource`: state = Ready(99)".
//!
//! Note what that replay would NOT do under V2, and why (A) had to be re-based on
//! the values: it would not panic, so the (A2) queue arm stays green through the
//! revert. A witness whose only observable is (A2) would have gone vacuous the
//! day `Signal<T>` became an owning handle, and said nothing about it.
//!
//! ## Thread-affinity
//!
//! `openapp-signals` is main-thread-pinned (`effect`/`Signal`/`SignalScope` assert
//! main thread). The whole `Resource` + `Signal` + scope lifecycle + the manual
//! future drive funnel through ONE singleton worker thread via `on_main` (the
//! `task_7cb0d392` cross-thread flake otherwise).

#![forbid(unsafe_code)]

use crate::resource_fixture;
use resource_fixture::OwnedRead;
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, Waker};

use openapp_async::{
    drain_main_thread_queue, has_queued_main_thread_work, install_spawner, LocalBoxFuture, Spawner,
};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Loadable;

// ── Singleton worker + serialization (mirrors the sibling resource seams) ──────

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main;

// ── A test Spawner that CAPTURES spawned futures for manual, deferred drive ─────
//
// Stored in a thread-local on the (singleton) worker thread so the test can pull
// the framework-wrapped futures out and drive them AFTER scope disposal. `Spawner`
// is `!Send + !Sync` (resolved on the main thread), so the captured futures (also
// `!Send`) live in a thread-local `RefCell`, not a shared Mutex.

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
/// suspension), so one poll completes; the guarded completion body runs during
/// this poll on THIS (main/worker) thread. Returns whether it completed.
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

/// Run `f` with the default panic hook silenced, returning whether it panicked.
/// Used to OBSERVE the dead-scope panic (the control) and its ABSENCE (the
/// Card-E observable) without polluting the test output with the backtrace.
fn panicked(f: impl FnOnce()) -> bool {
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    std::panic::set_hook(prev_hook);
    result.is_err()
}

#[test]
fn completion_after_scope_disposal_does_not_panic_and_is_dropped() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    #[allow(clippy::type_complexity)]
    let (panic_marshaled_after_late_drive, control_panicked, published): (
        bool,
        bool,
        (Loadable<u32, u32>, Option<u32>, bool),
    ) = on_main(|| {
        // Install the capturing spawner (+ the MainThreadProxy) on this worker.
        // The CaptureSpawner holds the fetch future for our deferred drive; the
        // proxy queue is where a CAUGHT panic's `async::panic` marshal would land.
        install_spawner(Arc::new(CaptureSpawner));
        CAPTURED.with(|c| c.borrow_mut().clear());
        // Start from a clean queue so the post-drive probe measures ONLY this
        // drive's effect (a sibling test on this singleton worker could have left
        // a residual marshal).
        drain_main_thread_queue();

        // The owning scope. Everything below is constructed INSIDE it so the
        // backing `Signal` (and the disposal-guard effect) is OWNED by it.
        let inner_scope = SignalScope::new();

        // A CONTROL signal created INSIDE the same scope: a separate signal we
        // will raw-`Signal::set` AFTER disposal. Under V2 it must SUCCEED — the
        // held handle owns the cell and scopes sweep computations only — which is
        // the self-check that the cells outlive the scope, and therefore that (A)
        // has to measure the published VALUE rather than a panic.
        let control: Signal<u32> = inner_scope.run(|| Signal::new(0));

        // The `Resource`, scope-bound to `inner_scope`. The eager fetch is kicked
        // (one future captured) but NOT driven — it stays IN FLIGHT. The fetcher
        // resolves to a DISTINCT `Ready(99)`, chosen so that a post-disposal
        // write is unmistakable in the published state: the completion would set
        // `state = Ready(99)`, `latest = Some(99)` and `loading = false`, none of
        // which any other path in this test produces.
        //
        // We return the `Resource` OUT of `inner_scope.run(..)` so it OUTLIVES the
        // scope — mirroring the realistic widget-tree-teardown shape where the
        // per-widget `Resource` value is held by the app but its owning scope is
        // disposed. The disposal-guard effect (homed in `inner_scope`) is what
        // fires the abort on the scope sweep.
        let res: OwnedRead<u32, u32> = OwnedRead::new_in_scope(&inner_scope, || {
            Box::pin(async { Loadable::<u32, u32>::Ready(99) })
                as LocalBoxFuture<'static, Loadable<u32, u32>>
        });
        assert_eq!(
            captured_count(),
            1,
            "new_in_scope must kick exactly ONE eager fetch (spawn_local) — got {}",
            captured_count()
        );

        // ── DISPOSE the owning scope WHILE the fetch is still in flight. ──
        // `SignalScope::drop` (V2): sweeps the scope-owned COMPUTATIONS —
        // here the disposal-guard effect → flips the `Resource`'s liveness
        // flag to `false` + cancels the in-flight handle. (V2 SEMANTIC
        // CHANGE: the backing `Signal<Loadable>` CELL survives as long as
        // any handle does — scope drop no longer retires cells.)
        drop(inner_scope);

        // Sanity: the disposal sweep must not itself have queued anything.
        assert!(
            !has_queued_main_thread_work(),
            "the scope disposal must not enqueue any main-thread work on its own"
        );

        // ── (A) LATE COMPLETION DRIVE — AFTER disposal (the fast-Back race). ──
        // The completion resolves `fut.await`, reads the liveness flag (now
        // `false`), and DROPS the result without touching ANY of the three
        // backing signals.
        //
        // AP#18 revert (remove the liveness guard) ⇒ the completion reaches
        // `latest.set(Some(99))` / `loading.set(false)` / `state.set(Ready(99))`
        // on cells the `Resource` still owns ⇒ all three published values move ⇒
        // arm (A) re-REDs. It does NOT panic under V2, which is precisely why the
        // published state — not the panic queue — is the load-bearing observable.
        assert!(
            drive_to_completion(0),
            "the captured fetch future must complete (the isolation guard makes \
             even a caught-panic poll return Ready) in a single poll"
        );
        let panic_marshaled_after_late_drive = has_queued_main_thread_work();
        // The published state, read through the PUBLIC surface the app would use.
        // `res` deliberately outlives the scope, so these reads are legal and are
        // exactly what a still-mounted consumer would see.
        let published = (
            res.get(),
            res.latest_signal().peek(),
            res.loading_signal().peek(),
        );

        // ── (B) CONTROL — V2 SEMANTIC CHANGE (signals-v2): the `control`
        // HANDLE co-owns its cell past the scope drop (scopes sweep
        // computations only), so a raw post-disposal `Signal::set` now
        // SUCCEEDS silently — the v1 D2 dead-scope fail-loud premise is
        // retired. The control now proves the inverse contract: the write
        // neither panics nor is dropped (the value lands in the handle's own
        // cell). Note (A)'s guard-vs-no-guard discrimination is weaker under
        // V2 (an unguarded completion write would also no longer panic); (A)
        // still pins the end-to-end no-marshaled-panic drain contract.
        let control_panicked = panicked(|| {
            control.set(1);
        });

        // Keep `res` alive until here so its own `Drop` does not race the scope
        // sweep we measured; drop it explicitly now (idempotent — the scope sweep
        // already aborted, so this is a clean no-op). Drain any residual so we
        // leave the singleton worker's queue clean for the next test.
        drop(res);
        drain_main_thread_queue();

        (
            panic_marshaled_after_late_drive,
            control_panicked,
            published,
        )
    });

    // (A) THE LOAD-BEARING Card-E observable: the post-disposal completion
    // drained without publishing ANYTHING into the `Resource`'s own cells. Under
    // V2 those cells outlive the scope (the `Resource` owns them), so a missing
    // guard shows up here as a stale PUBLISH, not as a panic — see arm (B).
    assert_eq!(
        published,
        (Loadable::Loading, None, false),
        "retirement clears pending but must not publish the late value"
    );

    // (A2) The weaker end-to-end companion: the drain stayed clean, so no panic
    // was caught by the §13.2 isolation guard and marshaled home. Under V1 this
    // arm carried the whole test; under V2 an unguarded write would not panic, so
    // it no longer discriminates guard from no-guard on its own — it is kept
    // because a drain that starts marshaling panics is a regression regardless of
    // what caused it.
    assert!(
        !panic_marshaled_after_late_drive,
        "THE LATE DRAIN DID NOT STAY CLEAN: driving a `Resource` completion after \
         its owning `SignalScope` was disposed caused a panic that the §13.2 \
         isolation guard caught and `main_thread_post`-marshaled home. Arm (A) \
         above already checks the published state, so this arm firing means \
         something in the completion path PANICKED — not merely that a write \
         landed. Under V2 (ARCH §4.3) a post-retirement `Signal::set` does not \
         panic (the `Resource` owns its backing cells and the completion holds \
         its own clones), so the panic is coming from somewhere else in the \
         drain and wants finding rather than guarding."
    );

    // (B) V2 SEMANTIC CHANGE (signals-v2): the raw post-disposal write must
    // now SUCCEED silently — the held handle co-owns the cell, so scope
    // disposal no longer makes a raw write panic (v1's D2 dead-scope
    // fail-loud is retired). A panic here would mean the write path
    // regressed to keying cell liveness off the scope.
    assert!(
        !control_panicked,
        "V2 SELF-CHECK FAILED: a raw `Signal::set` through a still-held handle \
         after its `SignalScope` dropped must SUCCEED under the token model \
         (the handle owns the cell; scopes sweep computations only) — it \
         panicked instead."
    );
}
