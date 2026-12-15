//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL witness — Phase 6.1 (App Primitives) §D-B1 / p61-03
//! stale-while-revalidate: `refetch_keep_prior()` keeps the prior good value
//! ════════════════════════════════════════════════════════════════════════
//!
//! This is the EXECUTION-TIME behavioral observable card p61-03 obligates beyond
//! the source-presence guards (`spec_red_p61_b1_swr_api.rs`): the genuine
//! downstream observable the card names — *a `Resource` driven to `Ready(v1)`,
//! then `refetch_keep_prior()`'d, transitions `Ready(v1) → Reloading(v1) →
//! Ready(v2)` WITHOUT ever blanking the prior value*: the OLD value `v1` stays
//! observable as a real `Reloading(v1)` payload while the refresh runs, the
//! `loading()` flag is `true` during the reload, and the sticky `latest()` Signal
//! is `Some(_)` at EVERY observation after the first `Ready` (never `None`).
//!
//! This is the SWR contract: unlike the through-`Loading` `refetch` (which blanks
//! `Ready(T) → Loading`, discarding the prior good value), `refetch_keep_prior`
//! keeps the last-good content visible while revalidating.
//!
//! ## How the completion is driven (band-aid-immune)
//!
//! A test `CaptureSpawner` is installed whose `spawn_local` STORES each spawned
//! (already-framework-wrapped) future in a shared thread-local slot instead of
//! driving it — so the test owns the completion clock and resumes each fetch's
//! future deterministically (mirrors `behav_p5_2_resource_generation_token.rs`).
//! Each `Resource` fetch resolves to a DISTINCT `Loadable::Ready(n)` ordinal, so
//! the value the backing state lands at identifies WHICH fetch's completion won.
//!
//! ## The observable (REAL recorded state, not a return-value/trace proxy)
//!
//!   (1) After draining the FIRST fetch: `res.get() == Ready(v1)` AND
//!       `res.latest_signal().get() == Some(v1)`.
//!   (2) After `refetch_keep_prior()` (BEFORE the new fetch resolves):
//!       `res.get() == Reloading(v1)` — the OLD value `v1` is STILL observable as
//!       a real payload, NOT a flag — AND `res.loading().get() == true`.
//!   (3) After draining the SECOND fetch: `res.get() == Ready(v2)` AND
//!       `res.loading().get() == false`.
//!   (4) A `Vec<Option<u32>>` records `res.latest_signal().get()` at every observation
//!       after the first `Ready`; NO element is `None` (the sticky last-good value
//!       SURVIVES the reload — the SWR "last good value always readable" contract).
//!
//! A band-aid that set `Loading` instead of `Reloading(v1)` in
//! `refetch_keep_prior` would FAIL assertion (2): the state would blank and the
//! old value `v1` would no longer be observable. A band-aid that reset `latest`
//! to `None` mid-reload (or never set it) would FAIL assertion (4).
//!
//! ## AP#18 revert-replay
//!
//! Change the keep-prior arm in `refetch_keep_prior` from
//! `self.state.set(Loadable::Reloading(v))` to `self.state.set(Loadable::Loading)`
//! (the `refetch` behaviour) → assertion (2)'s `Reloading(v1)` re-REDs (state
//! blanks to `Loading`, the last-good value no longer observable mid-reload).
//! Separately, revert the `latest.set(Some(v.clone()))` in the completion arm of
//! `spawn_fetch_into` → assertion (1)/(4)'s `latest()` never-`None` re-REDs.
//!
//! ## Thread-affinity
//!
//! `openapp-signals` is main-thread-pinned (`effect`/`Signal` assert main
//! thread). Every body funnels through ONE singleton worker thread via `on_main`
//! (the `task_7cb0d392` cross-thread flake otherwise). The whole `Resource`
//! lifecycle + the manual future drives run on that one worker.

#![forbid(unsafe_code)]

#[path = "../support/resource_fixture.rs"]
mod resource_fixture;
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

// ── Singleton worker + serialization (mirrors the sibling resource seams) ──────

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main;

// ── A test Spawner that CAPTURES spawned futures for manual, deterministic drive ─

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

/// Drive the captured future at index `i` to completion (poll until `Ready`). The
/// `Resource` fetch futures resolve in a single poll (no real await suspension),
/// so one poll completes; the guarded write runs during this poll. Returns
/// whether it completed.
fn drive_to_completion(i: usize) -> bool {
    let mut fut = CAPTURED.with(|c| {
        let mut v = c.borrow_mut();
        std::mem::replace(&mut v[i], Box::pin(async {}))
    });
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    matches!(fut.as_mut().poll(&mut cx), Poll::Ready(()))
}

#[test]
fn refetch_keep_prior_keeps_prior_value_visible_and_latest_never_none() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // The whole assertion sequence is returned out of `on_main` as a tuple so the
    // worker thread does the asserting AND we re-assert here (panics propagate via
    // `resume_unwind` regardless, but returning the recorded data makes the
    // band-aid-immune observable explicit).
    let observed_latest: Vec<Option<u32>> = on_main(|| {
        install_spawner(Arc::new(CaptureSpawner));
        CAPTURED.with(|c| c.borrow_mut().clear());

        // Records `latest().get()` at every observation AFTER the first Ready —
        // the SWR "last good value always readable" contract must keep every entry
        // `Some(_)`.
        let mut latest_history: Vec<Option<u32>> = Vec::new();

        let scope = SignalScope::new();
        scope.run(|| {
            // Every fetch the `Resource` kicks resolves to a DISTINCT `Ready(n)`
            // ordinal: fetch #0 → Ready(0) (= v1), fetch #1 → Ready(1) (= v2).
            let next: Rc<AtomicU32> = Rc::new(AtomicU32::new(0));
            let next_for_fetcher = Rc::clone(&next);
            let fetcher = move || {
                let ord = next_for_fetcher.fetch_add(1, Ordering::SeqCst);
                Box::pin(async move { Loadable::<u32, u32>::Ready(ord) })
                    as LocalBoxFuture<'static, Loadable<u32, u32>>
            };

            // `new` kicks fetch #0 eagerly (generation 0). Before any drive the
            // backing state is `Loading` and `latest` is still `None` (no value
            // resolved yet) — this is the ONLY legitimate `None` observation, so it
            // is asserted directly and NOT pushed into the post-first-Ready history.
            let res: OwnedRead<u32, u32> = OwnedRead::new(fetcher);
            assert_eq!(
                res.get(),
                Loadable::Loading,
                "fresh Resource starts Loading"
            );
            assert_eq!(
                res.latest_signal().get(),
                None,
                "latest() is None ONLY before the first Ready resolves"
            );
            assert!(
                res.loading_signal().get(),
                "loading() is true while the first fetch is in flight"
            );
            assert_eq!(
                captured_count(),
                1,
                "OwnedRead::new kicks exactly one fetch"
            );

            // ── (1) Drive fetch #0 → Ready(0). v1 = 0. ──────────────────────────
            assert!(drive_to_completion(0), "fetch #0 future must complete");
            let v1: u32 = 0;
            assert_eq!(
                res.get(),
                Loadable::Ready(v1),
                "after the first fetch resolves, state is Ready(v1)"
            );
            assert_eq!(
                res.latest_signal().get(),
                Some(v1),
                "latest() holds the first resolved value v1"
            );
            assert!(
                !res.loading_signal().get(),
                "loading() is false once the first fetch resolved"
            );
            latest_history.push(res.latest_signal().get()); // expect Some(0)

            // ── (2) refetch_keep_prior — the OLD value v1 must STAY observable. ──
            res.refetch_keep_prior();
            // BEFORE draining the new fetch, the state must be Reloading(v1) — the
            // prior good value carried as a REAL payload, NOT blanked to Loading.
            assert_eq!(
                res.get(),
                Loadable::Reloading(v1),
                "refetch_keep_prior must transition Ready(v1) -> Reloading(v1) \
                 (the OLD value v1 stays observable as a real payload — NOT blanked \
                 to Loading like through-`Loading` refetch)"
            );
            assert!(
                res.loading_signal().get(),
                "loading() is true during the in-flight Reloading refresh"
            );
            assert_eq!(
                res.latest_signal().get(),
                Some(v1),
                "latest() still holds v1 mid-reload (never reset to None on reload)"
            );
            latest_history.push(res.latest_signal().get()); // expect Some(0)
            assert_eq!(
                captured_count(),
                2,
                "refetch_keep_prior kicks exactly one more fetch"
            );

            // ── (3) Drive fetch #1 → Ready(1). v2 = 1. ──────────────────────────
            assert!(drive_to_completion(1), "fetch #1 future must complete");
            let v2: u32 = 1;
            assert_eq!(
                res.get(),
                Loadable::Ready(v2),
                "after the keep-prior refresh resolves, state is Ready(v2)"
            );
            assert!(
                !res.loading_signal().get(),
                "loading() is false once the keep-prior refresh resolved"
            );
            assert_eq!(
                res.latest_signal().get(),
                Some(v2),
                "latest() now holds the freshest resolved value v2"
            );
            latest_history.push(res.latest_signal().get()); // expect Some(1)
        });

        latest_history
    });

    // ── (4) The sticky last-good value SURVIVED the whole sequence ─────────────
    // Every observation AFTER the first Ready is Some(_); NONE is None — the SWR
    // "last good value always readable" contract.
    assert!(
        !observed_latest.is_empty(),
        "the sequence must record at least the three post-first-Ready latest() reads"
    );
    assert!(
        observed_latest.iter().all(|o| o.is_some()),
        "latest() must be Some(_) at EVERY observation after the first Ready — it \
         must NEVER reset to None across the keep-prior reload. Observed history: {:?}",
        observed_latest
    );
    // And the recorded values trace the keep-prior progression exactly.
    assert_eq!(
        observed_latest,
        vec![Some(0u32), Some(0u32), Some(1u32)],
        "latest() trace: Some(v1) after first Ready, STILL Some(v1) mid-reload \
         (Reloading kept it), Some(v2) after the refresh resolved"
    );
}
