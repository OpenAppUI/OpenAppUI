//! **J6 — Synchronous main-thread interval facility wall-clock pin
//! (forward-looking, authored-GREEN; greens when TIMER-1..4 land).**
//!
//! ## What this file is
//!
//! The behavioral pin for the `timer::interval` SYNCHRONOUS interval
//! facility (`docs/build/timer-autorefresh/`): a per-runtime,
//! main-thread, NO-async / NO-tokio / NO-Future interval that arms
//! `NextWake::At` for an auto-refresh cadence by reusing the
//! already-built-and-tested `NextWake::At -> winit ControlFlow::WaitUntil`
//! deadline path. It mirrors `AnimationRegistry` structurally
//! (`Rc<RefCell<..>>`, RAII cancel-on-Drop, re-entrancy firing guard,
//! detach-iterate-reattach) and folds into the SAME
//! `self.runtimes.values_mut()` loop `WidgetApp::about_to_wait` already
//! runs.
//!
//! ## Forward-looking-pin-authored-GREEN (J4 / blink-sibling precedent)
//!
//! Authored to the intended FINAL shape — it references production
//! symbols that DO NOT EXIST at HEAD (`openapp_widget::timer::interval`,
//! `openapp_widget::timer::IntervalHandle`,
//! `Runtime::advance_intervals_at`), so at HEAD this file is an
//! EXPECTED **compile-gap RED** (planned-RED, NOT a regression). It
//! greens when cards TIMER-1 (the `timer.rs` module) + TIMER-2
//! (`Runtime` wiring incl. the `advance_intervals_at(now)` deterministic
//! seam) + TIMER-3 (`about_to_wait` restructure) + TIMER-4 (which
//! adds this seam to the suite) land.
//!
//! This is the SAME shape as the closed J4 sibling
//! (`tests/seam_wall_clock_blink_driver_pin.rs`): a wall-clock-cadence
//! seam authored as a GREEN-when-the-surface-lands pin (NOT an AP#15
//! source-presence RED — the symbols ship in the SAME change as the
//! un-gating, not "documented-but-absent-forever"). The un-ignore /
//! greening discipline is therefore the J4 form, not the J5 form.
//!
//! ## Why this file is NOT the J5 async pin (J6 != J5)
//!
//! `tests/seam_wall_clock_async_timer_pin.rs` (J5) is left BYTE-FOR-BYTE
//! INTACT and `#[ignore]`'d. J5 pins the DEFERRED **ASYNC** surface —
//! its prose is hard-wired to `openapp_async::Timer::new(...)` +
//! "drive the executor" + timer-FUTURES + a timer WHEEL (ARCH row 82's
//! reserved async-runtime slot). J6 is a SYNCHRONOUS, Future-free,
//! main-thread facility; it is the WRONG surface for those async pins,
//! so it does NOT close J5. J6 and J5 share the J1 (monotonic) and J3
//! (no-catch-up-storm) DISCIPLINES but live on orthogonal surfaces.
//! Cross-ref: J6 does NOT close J5 — see
//! `tests/seam_wall_clock_async_timer_pin.rs`, which remains
//! forward-looking + ignored for the Phase-5+ async runtime. (J6 = ARCH
//! row 153; J5 = ARCH row 82.)
//!
//! ## AP#7 closure note
//!
//! Per AP#7 (atomic spec amendment): the card that lands the
//! production surface (TIMER-4) lands these three GREEN tests in the
//! SAME change as the `interval` / `IntervalHandle` /
//! `advance_intervals_at` symbols — NOT "queued for next sweep". Until
//! that card lands, this file is a compile-gap RED and exec MUST NOT
//! run a full-workspace `--tests` sweep while it is RED (it would break
//! the whole workspace-tests crate's compile). Verify/council MUST
//! classify this file as planned-RED, never a regression.
//!
//! ## Behavioral, not structural
//!
//! Every assertion below inspects the EXACT fire COUNT and the EXACT
//! returned `NextWake`/deadline `Option<Instant>` value — never mere
//! symbol presence. A structural witness would false-green a
//! max-instead-of-min fold, an `At(now)` overdue collapse, a leaked
//! stale deadline, or an `At`-instead-of-`Soon` race-12.4 regression.
//! The companion `tests/seam_about_to_wait_nextwake_matrix.rs`
//! (TIMER-0) pins the `NextWake` variant arms directly; THIS file pins
//! the J1 / J3 / re-entrancy disciplines of the per-entry tick + the
//! `advance_intervals_at(now)` `(fired, Option<Instant>)` return.
//!
//! ## Determinism (3-of-3 release deterministic)
//!
//! Time is injected via the `advance_intervals_at(now: Instant)`
//! deterministic seam (the `ToastQueue::tick_at` / focus-gated-blink
//! interval pattern) — NO real sleeps, NO
//! wall-clock dependency in the test body. All bodies run pinned to a
//! singleton main-thread worker (`on_main`) + `runtime.scope_run(...)`
//! so the `openapp_signals::SignalRuntime` thread assertion passes
//! (dodges the task_7cb0d392 `assert_main_thread` flake).

#![forbid(unsafe_code)]

#[path = "../../crates/openapp-widget/tests/support/resource_fixture.rs"]
mod resource_fixture;
use resource_fixture::OwnedRead;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::num::NonZeroU64;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_platform::WindowId;
use openapp_signals::{guarded_effect, Signal};
use openapp_widget::timer::{interval, IntervalHandle};
use openapp_widget::{Loadable, Runtime};

// ---------------------------------------------------------------------------
// Singleton-worker thread pin (verbatim the blink-pin / animated-lifecycle
// idiom — pins every body to ONE main thread so the SignalRuntime
// `assert_main_thread` does not flake under cargo's per-test threads
// (task_7cb0d392)).
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

fn make_runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()))
}

// ---------------------------------------------------------------------------
// Capturing `Spawner` for the GAP-1 `OwnedRead::auto_refresh` tests (the
// behav_p5_2_resource_generation_token.rs idiom). `OwnedRead::new`'s eager kick
// AND every `auto_refresh` tick call `openapp_async::spawn_local`, which panics
// unless a `Spawner` is installed. This spawner CAPTURES each spawned future in
// a thread-local instead of driving it — so the test owns the completion clock.
//
// Capturing (not immediate-driving) is what makes the "fire stepped the backing
// `Loadable` to `Loading`" assertion observable: the action's `spawn_fetch_into`
// sets `Loading` then captures the new fetch future WITHOUT completing it, so
// the post-tick state is genuinely `Loading` (an immediate-drive spawner would
// resolve it back to `Ready` within the tick and hide the step).
// ---------------------------------------------------------------------------

thread_local! {
    static CAPTURED: RefCell<Vec<LocalBoxFuture<'static, ()>>> =
        const { RefCell::new(Vec::new()) };
}

struct CaptureSpawner;

impl Spawner for CaptureSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        CAPTURED.with(|c| c.borrow_mut().push(fut));
    }
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("the J6 auto_refresh seam never spawns a blocking closure");
    }
}

/// Number of futures captured so far (== number of fetches kicked off).
fn captured_count() -> usize {
    CAPTURED.with(|c| c.borrow().len())
}

/// Poll the captured future at index `i` to completion. The `Resource` fetch
/// futures resolve in a single poll (no real suspension), so one poll runs the
/// generation-guarded completion write on THIS (worker/main) thread. Returns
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

/// A fetcher that increments `count` SYNCHRONOUSLY each time it is invoked
/// (`spawn_fetch_into` calls `fetcher()` synchronously to build the future)
/// and resolves to `Ready(<ordinal>)`. The synchronous `count` bump is the
/// observable that proves a refetch was kicked off, independent of whether the
/// (captured) future is ever driven.
fn counting_fetcher(
    count: Rc<Cell<u32>>,
) -> impl Fn() -> LocalBoxFuture<'static, Loadable<u32, u32>> + 'static {
    move || {
        let ord = count.get();
        count.set(ord + 1);
        Box::pin(async move { Loadable::<u32, u32>::Ready(ord) })
            as Pin<Box<dyn Future<Output = Loadable<u32, u32>>>>
    }
}

// ===========================================================================
// J6.a — J1 monotonic + fire-vs-schedule separation.
//
// An `interval(5s)` fires ZERO times before its 5s deadline (the
// fire predicate is `now >= due`, saturating, never raw-sub, never
// `SystemTime`), and EXACTLY ONCE at/after the deadline. Critically,
// an INTERLEAVED 16ms animation-cadence wake (an earlier `now` that
// resamples between t0 and t0+5s) must NOT trigger a fire: the
// fire-decision and the wake-schedule decision are SEPARATE — an
// earlier (animation) wake resamples `now` and DECLINES to fire
// because its `now` is still < `due`.
//
// Behavioral: asserts the EXACT fire count (0 -> 0 -> 1) across the
// interleaved sub-deadline ticks and the at-deadline tick. A
// `SystemTime` deadline or a fire-on-every-wake regression flips the
// count.
// ===========================================================================

/// **J6.a — interval fires AT-OR-AFTER its deadline, never before; an
/// interleaved animation wake does NOT trigger a fire.**
///
/// Greens when TIMER-1..4 land. Pins J1: `interval(5s)` fires 0 times
/// across pre-deadline ticks (incl. a 16ms-cadence animation-wake
/// resample) and exactly once at/after 5s. The fire decision
/// (`now >= due`) is decoupled from the wake-schedule decision
/// (`min` with the animation FRAME_BUDGET candidate): an earlier
/// animation `now` resamples and declines to fire.
#[test]
fn seam_wall_clock_j6_a_interval_monotonic_fire_vs_schedule_separation() {
    on_main(|| {
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let count = Rc::new(Cell::new(0u32));
            let c = count.clone();
            // 5-second cadence. Holds the Rc; registry holds a Weak —
            // so dropping `_handle` self-evicts the entry next tick.
            let _handle: IntervalHandle =
                interval(Duration::from_secs(5), move || c.set(c.get() + 1));

            let t0 = Instant::now();

            // (1) BEFORE the deadline — a normal frame at t0 (no time
            // elapsed): must NOT fire.
            let (fired0, _d0) = runtime.advance_intervals_at(t0);
            assert!(!fired0, "J1: interval(5s) must NOT fire at t0 (now < due)");
            assert_eq!(count.get(), 0, "no fire before deadline (t0)");

            // (2) An INTERLEAVED 16ms animation-cadence wake well
            // before the 5s deadline. This is an EARLIER `now` than
            // `due`; the fire-vs-schedule separation means it
            // resamples and DECLINES to fire.
            let (fired_anim, _d_anim) =
                runtime.advance_intervals_at(t0 + Duration::from_millis(16));
            assert!(
                !fired_anim,
                "J1: a sub-deadline (16ms) animation-cadence wake must \
                 NOT trigger an interval fire — fire and schedule are \
                 SEPARATE decisions"
            );
            assert_eq!(count.get(), 0, "no fire on interleaved animation wake");

            // (3) One tick a hair BEFORE the deadline (4999ms): still
            // must NOT fire (strict `now >= due`).
            let (fired_near, _d_near) =
                runtime.advance_intervals_at(t0 + Duration::from_millis(4999));
            assert!(!fired_near, "J1: must NOT fire at 4999ms (now < due)");
            assert_eq!(count.get(), 0, "no fire just before the 5s deadline");

            // (4) AT-OR-AFTER the deadline: fires EXACTLY once.
            let (fired_at, _d_at) = runtime.advance_intervals_at(t0 + Duration::from_secs(5));
            assert!(
                fired_at,
                "J1: interval(5s) MUST fire at the 5s deadline \
                 (now >= due) and advance_intervals_at MUST report \
                 fired=true (race-12.4: the fire routes through Soon)"
            );
            assert_eq!(
                count.get(),
                1,
                "exactly ONE fire at the deadline (not zero, not many)"
            );
        });
    });
}

// ===========================================================================
// J6.b — J3 no catch-up storm (parked across many periods).
//
// An interval parked across MANY periods (a single resume tick whose
// `now` is 10+ periods past `due`) fires EXACTLY ONCE — the
// re-anchor is `next_fire = now + period` (re-anchored from `now`),
// NEVER a `while due += period` catch-up loop. This is the
// discrete-event analog of the animation delta-clamp / blink
// `accum = ZERO` realign.
//
// Behavioral: asserts the count increments by EXACTLY 1 per resume,
// and that the NEXT fire is one full period AFTER the resume instant
// (re-anchored from `now`, not from the missed `due`).
// ===========================================================================

/// **J6.b — long-idle resume fires exactly once, re-anchored from
/// `now` (no catch-up storm).**
///
/// Greens when TIMER-1..4 land. Pins J3: an `interval(1s)` parked
/// across ~10 periods (resume `now` = t0 + 10.5s) fires EXACTLY ONCE
/// on the single resume tick, and re-anchors `next_fire = now +
/// period` — so the FOLLOWING fire is one period after the RESUME
/// instant, not a replay of the 10 missed deadlines. A `while due +=
/// period` loop would burst ~10 fires; this asserts exactly 1.
#[test]
fn seam_wall_clock_j6_b_interval_no_catch_up_storm_on_long_idle_resume() {
    on_main(|| {
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let count = Rc::new(Cell::new(0u32));
            let c = count.clone();
            let _handle: IntervalHandle =
                interval(Duration::from_secs(1), move || c.set(c.get() + 1));

            let t0 = Instant::now();
            // Arm: first tick at t0 does not fire (now < due = t0+1s).
            let (fired0, _d0) = runtime.advance_intervals_at(t0);
            assert!(!fired0, "no fire on the arming tick");
            assert_eq!(count.get(), 0, "armed, not yet fired");

            // LONG IDLE: parked ~10.5 periods. A single resume tick.
            let resume = t0 + Duration::from_millis(10_500);
            let (fired_resume, _d_resume) = runtime.advance_intervals_at(resume);
            assert!(fired_resume, "J3: the resume tick must fire (now >> due)");
            assert_eq!(
                count.get(),
                1,
                "J3 no-catch-up-storm: a resume parked across ~10 periods \
                 fires EXACTLY ONCE, not ~10 times (re-anchor, not \
                 while-loop)"
            );

            // RE-ANCHOR proof: the next fire is one full period AFTER
            // the RESUME instant. A tick at resume+999ms must NOT fire
            // (re-anchored deadline is resume+1s, NOT a stale
            // t0+11s catch-up boundary that resume already passed).
            let (fired_mid, _d_mid) =
                runtime.advance_intervals_at(resume + Duration::from_millis(999));
            assert!(
                !fired_mid,
                "J3 re-anchor: next deadline is resume + period; a tick \
                 999ms after resume must NOT fire"
            );
            assert_eq!(count.get(), 1, "still exactly one fire (re-anchored)");

            // One full period after resume: fires the SECOND time.
            let (fired_next, _d_next) =
                runtime.advance_intervals_at(resume + Duration::from_secs(1));
            assert!(
                fired_next,
                "J3 re-anchor: fires again one period AFTER resume"
            );
            assert_eq!(
                count.get(),
                2,
                "second fire is re-anchored from the resume instant"
            );
        });
    });
}

// ===========================================================================
// J6.c — re-entrancy + deadline integrity.
//
// An interval whose action does `signal.set(..)` WITH a live
// subscriber (an `effect` reading the signal) proves:
//   (1) the borrow-release discipline does NOT panic — the action
//       runs AFTER the inner borrow is released (its own RefCell),
//       so a re-entrant subscriber that touches the SAME registry
//       (via period/next_fire `Cell`s) cannot double-borrow-panic;
//   (2) the re-entry does NOT corrupt the OUTER min-deadline fold —
//       `advance_intervals_at` reports `fired=true` and a coherent
//       post-action deadline (the firing-guard bail returns
//       `(false, None)`; the OUTER call is authoritative for the
//       min-fold).
//
// Behavioral: asserts the action ran (count == 1), the subscriber saw
// the new value (no panic, effect re-ran), AND the returned deadline
// `Option<Instant>` is `Some(_)` and strictly in the FUTURE relative
// to the fire `now` (a re-entrancy bug that left a stale `next_fire`
// would surface as a non-future / `None` deadline).
// ===========================================================================

/// **J6.c — re-entrant `signal.set` in the action does not panic and
/// does not corrupt the outer min-deadline.**
///
/// Greens when TIMER-1..4 land. Pins the Cell-split borrow-release +
/// re-entrancy firing-guard: an `interval(2s)` whose action calls
/// `signal.set(..)` (driving a live `effect` subscriber) fires once
/// without a `RefCell` double-borrow panic, and
/// `advance_intervals_at` returns `(true, Some(d))` where `d` is
/// strictly AFTER the fire instant (the post-action re-anchored
/// deadline — proving the re-entry did not leak a stale or `None`
/// deadline into the outer min-fold).
#[test]
fn seam_wall_clock_j6_c_reentrant_signal_set_no_panic_deadline_integrity() {
    on_main(|| {
        let runtime = make_runtime();
        runtime.scope_run(|| {
            // Live subscriber: an effect that reads `value`. The
            // interval action writes `value`, re-entering the signal
            // graph while the registry tick is in flight.
            let value = Signal::new(0u32);
            let observed = Rc::new(Cell::new(0u32));
            let obs = observed.clone();
            let v_for_effect = value.clone();
            let _eff = guarded_effect(move || {
                // Subscribes to `value`; re-runs on every set.
                obs.set(v_for_effect.get());
            });
            assert_eq!(observed.get(), 0, "effect ran once on install");

            let count = Rc::new(Cell::new(0u32));
            let c = count.clone();
            let v_for_action = value;
            let _handle: IntervalHandle = interval(Duration::from_secs(2), move || {
                c.set(c.get() + 1);
                // Re-entrant write WITH a live subscriber. Must
                // NOT double-borrow-panic the timer registry (the
                // action runs after the inner borrow is released;
                // the subscriber touches period/next_fire only via
                // Cell, never the action RefCell).
                v_for_action.set(c.get());
            });

            let t0 = Instant::now();
            let _ = runtime.advance_intervals_at(t0); // arm

            // Fire AT the 2s deadline. The fire instant is the
            // re-anchor base.
            let fire_now = t0 + Duration::from_secs(2);
            let (fired, deadline) = runtime.advance_intervals_at(fire_now);

            assert!(fired, "the interval fired at its 2s deadline");
            assert_eq!(count.get(), 1, "the action ran exactly once");
            assert_eq!(
                observed.get(),
                1,
                "the re-entrant signal.set drove the live subscriber \
                 (no borrow panic; the effect re-ran and observed the \
                 new value)"
            );

            // DEADLINE INTEGRITY: the outer min-fold must report a
            // coherent, FUTURE deadline (the post-action re-anchored
            // next_fire = fire_now + period). A re-entrancy /
            // off-reschedule bug would leak a stale (<= fire_now) or
            // `None` deadline here.
            let d = deadline.expect(
                "deadline integrity: advance_intervals_at must return \
                 Some(next_fire) for a still-armed interval, not None",
            );
            assert!(
                d > fire_now,
                "deadline integrity: the post-action deadline must be \
                 strictly in the FUTURE relative to the fire instant \
                 (re-anchored next_fire = fire_now + period), not a \
                 leaked stale boundary"
            );
        });
    });
}

// ===========================================================================
// GAP 1 — `OwnedRead::auto_refresh(Some(period))` arms an interval that
// SYNCHRONOUSLY refetches on its deadline.
//
// The J6.a/b/c seam pins the bare `interval` facility; this pins the
// `OwnedRead::auto_refresh` CONSUMER end-to-end through the SAME
// `advance_intervals_at(now)` driver. The action runs `spawn_fetch_into(..,
// bump = true)` — the same path a manual `refetch()` takes — so a fire bumps
// the generation, steps the backing `Loadable` to `Loading`, and kicks a fresh
// fetch (the fetcher runs synchronously, incrementing the count). The
// `IntervalHandle` returned by `auto_refresh` is bound for the whole test;
// dropping it would self-evict the entry.
//
// Behavioral: asserts the EXACT synchronous effect — pre-deadline tick does
// NOT fire and leaves the count untouched; the at-deadline tick fires, bumps
// the count by EXACTLY 1, and steps the state to `Loading` (proving the
// bump = true refetch ran, not merely that a timer ticked).
// ===========================================================================

/// **GAP 1 — `auto_refresh(Some(5s))` fires at its deadline and drives a real
/// synchronous refetch.**
///
/// A `Resource` whose fetcher increments a counter is auto-refreshed every 5s.
/// The eager kick is driven to completion first (state `Ready(0)`), so the
/// fire's step BACK to `Loading` is a genuine observable transition. The
/// at-deadline tick fires, increments the count by EXACTLY 1, and steps the
/// backing `Loadable` to `Loading` — the `bump = true` refetch path, not a
/// bare timer fire.
#[test]
fn auto_refresh_some_fires_drives_refetch() {
    on_main(|| {
        install_spawner(Arc::new(CaptureSpawner));
        CAPTURED.with(|c| c.borrow_mut().clear());

        let runtime = make_runtime();
        runtime.scope_run(|| {
            // The fetcher bumps `count` synchronously on every kick.
            let count = Rc::new(Cell::new(0u32));
            let res: OwnedRead<u32, u32> = OwnedRead::new(counting_fetcher(Rc::clone(&count)));

            // `OwnedRead::new`'s EAGER kick ran the fetcher once (count == 1)
            // and captured its future (state == Loading). Drive that eager
            // future to completion so the backing state becomes `Ready(0)` —
            // this is the non-`Loading` baseline that makes the later
            // step-to-`Loading` an observable transition (not a Loading→Loading
            // no-op).
            assert_eq!(captured_count(), 1, "the eager kick captured one fetch");
            assert!(drive_to_completion(0), "the eager fetch future completes");
            assert_eq!(count.get(), 1, "eager kick ran the fetcher exactly once");
            assert!(
                matches!(res.get(), Loadable::Ready(0)),
                "post-eager-drive baseline is Ready(0), not Loading"
            );

            // Arm auto-refresh every 5s. Keep `h` bound the whole test — its
            // Drop would deregister the interval.
            let h = res.auto_refresh(Some(Duration::from_secs(5)));

            // Post-construction baseline: exactly the eager kick happened; the
            // auto_refresh interval has NOT fired yet (it only registers).
            let base_count = count.get();
            assert_eq!(base_count, 1, "auto_refresh registration does not fetch");

            let t0 = Instant::now();

            // (1) A tick BEFORE the 5s deadline: must NOT fire, count unchanged,
            // state still the baseline `Ready(0)`.
            let (fired0, _d0) = runtime.advance_intervals_at(t0);
            assert!(
                !fired0,
                "auto_refresh(5s) must NOT fire before its deadline"
            );
            assert_eq!(count.get(), base_count, "no refetch before the deadline");
            assert!(
                matches!(res.get(), Loadable::Ready(0)),
                "state untouched before the deadline"
            );

            // (2) AT the 5s deadline: fires ONCE, bumps count by EXACTLY 1, and
            // the bump = true refetch path steps the backing Loadable to
            // `Reloading` with the prior value kept (the new fetch is captured,
            // NOT driven — so it stays Reloading). This is the band-aid-immune
            // proof that a REAL refetch ran (generation bumped + Reloading step
            // + fetcher invoked), not
            // merely that a timer fired.
            let (fired_at, _d_at) = runtime.advance_intervals_at(t0 + Duration::from_secs(5));
            assert!(fired_at, "auto_refresh(5s) MUST fire at its 5s deadline");
            assert_eq!(
                count.get(),
                base_count + 1,
                "the fire drove EXACTLY ONE refetch (the fetcher ran once more)"
            );
            assert!(
                matches!(res.get(), Loadable::Reloading(0)),
                "the fired refetch stepped the backing Loadable to Reloading with the prior \
                 value kept (auto-refresh keeps the prior value; proves the refetch path, \
                 not a bare timer fire)"
            );

            // Keep `h` alive to the end of the body.
            drop(h);
        });
    });
}

// ===========================================================================
// GAP 1 — `OwnedRead::auto_refresh(None)` is OFF (the 1s placeholder is
// disarmed and must NOT fire), and the returned handle is alive + re-armable.
//
// `auto_refresh(None)` registers the interval with a 1s placeholder period and
// immediately `set_period(None)`s it (reactive.rs:2118). A disarm bug (the
// placeholder leaking through) would surface as the 1s timer firing on a tick
// >= 1s. This pins that the disarmed handle NEVER fires, then proves it is
// alive by re-arming it via `set_period(Some(2s))` and observing a fire.
// ===========================================================================

/// **GAP 1 — `auto_refresh(None)` never fires (period.is_none() disarm), but
/// the handle stays alive + re-armable.**
///
/// `auto_refresh(None)` must NOT fetch on any tick — the 1s placeholder period
/// is disarmed before any `advance_intervals_at(now)` can reach it. Ticks at
/// `t0` and `t0 + 10s` both leave the count at the eager-kick baseline. Then
/// `set_period(Some(2s))` re-arms the SAME handle; a tick one period later DOES
/// fire (proving the handle was alive, just disarmed).
#[test]
fn auto_refresh_none_is_off_never_fires() {
    on_main(|| {
        install_spawner(Arc::new(CaptureSpawner));
        CAPTURED.with(|c| c.borrow_mut().clear());

        let runtime = make_runtime();
        runtime.scope_run(|| {
            let count = Rc::new(Cell::new(0u32));
            let res: OwnedRead<u32, u32> = OwnedRead::new(counting_fetcher(Rc::clone(&count)));

            // Eager kick ran the fetcher once. That is the baseline; OFF
            // auto-refresh must add nothing.
            let base_count = count.get();
            assert_eq!(base_count, 1, "eager kick ran exactly once");
            // Finish it: a tick leaves a fetch that is still running alone.
            assert!(drive_to_completion(0), "the eager fetch future completes");

            // OFF: the 1s placeholder is registered then disarmed.
            let _h = res.auto_refresh(None);

            let t0 = Instant::now();

            // (1) A tick at t0: the disarmed placeholder must NOT fire.
            let (fired0, _d0) = runtime.advance_intervals_at(t0);
            assert!(!fired0, "auto_refresh(None) must NOT fire at t0 (disarmed)");
            assert_eq!(count.get(), base_count, "OFF auto-refresh: no fetch at t0");

            // (2) A tick FAR past the 1s placeholder period (t0 + 10s): if the
            // placeholder leaked through the disarm, a 1s timer would fire here.
            // It must NOT — period.is_none() disarms it.
            let (fired_far, d_far) = runtime.advance_intervals_at(t0 + Duration::from_secs(10));
            assert!(
                !fired_far,
                "auto_refresh(None): the 1s placeholder must NOT fire at t0+10s \
                 (the period.is_none() disarm holds — no leak)"
            );
            assert_eq!(
                count.get(),
                base_count,
                "OFF auto-refresh: still no fetch at t0+10s"
            );
            assert_eq!(
                d_far, None,
                "a disarmed-only registry reports no armed deadline"
            );

            // RE-ARMABLE: set a real 2s period on the SAME handle — proving it
            // was alive, just OFF. `set_period(Some(p))` anchors next_fire to
            // Instant::now() + p, so sample a fresh now AFTER re-arming.
            _h.set_period(Some(Duration::from_secs(2)));
            let t_rearm = Instant::now();

            // A tick one full period after the re-arm anchor DOES fire +
            // refetch (next_fire == now_at_set_period + 2s <= t_rearm + 2s).
            let (fired_rearm, _d_rearm) =
                runtime.advance_intervals_at(t_rearm + Duration::from_secs(2));
            assert!(
                fired_rearm,
                "the re-armed handle (set_period(Some(2s))) fires one period later"
            );
            assert_eq!(
                count.get(),
                base_count + 1,
                "the re-armed fire drove EXACTLY ONE refetch (handle was alive)"
            );
        });
    });
}

// ===========================================================================
// GAP 2a — occlusion suppresses interval fires; on resume the entry fires
// ONCE and re-anchors FROM the resume instant (no catch-up storm across the
// occluded span).
//
// `Runtime::set_occluded(true)` makes `advance_intervals_at` short-circuit
// `(false, None)` WITHOUT touching any entry's `next_fire` (runtime.rs:1463).
// So while occluded the interval cannot fire and reports no deadline — a data
// refresh has no visual `t`, and firing invisible refetches wastes battery.
// On `set_occluded(false)` the entry's `next_fire` is still its pre-occlusion
// value, so the first post-resume tick that is >= it fires EXACTLY ONCE (the
// fire predicate is a single `now >= due`, never a `while due += period`
// catch-up loop) and `tick` re-anchors `next_fire = resume + period`.
//
// Behavioral: asserts the FULL `(fired, Option<Instant>)` tuple == `(false,
// None)` for BOTH occluded ticks (a structural witness would miss a stale
// deadline leaking out of the short-circuit), the counter stays 0 while
// occluded, then EXACTLY ONE fire on resume, and the re-anchor is FROM the
// resume instant (the next deadline is resume + period, NOT a stale t0-relative
// boundary).
// ===========================================================================

/// **GAP 2a — occluded runtime suppresses interval fires `(false, None)`; on
/// resume it fires ONCE and re-anchors from the resume instant.**
///
/// A bare `interval(5s)` with a counter. `set_occluded(true)`: ticks at t0+5s
/// and t0+20s each return EXACTLY `(false, None)` and the counter stays 0 (the
/// occluded short-circuit, no `next_fire` mutation). `set_occluded(false)`: a
/// tick at resume fires EXACTLY ONCE (counter == 1, not 4x — no catch-up
/// across the ~4 occluded periods). The re-anchor is FROM resume: a tick at
/// resume + 4999ms does NOT fire, but resume + 5s DOES (next_fire == resume +
/// period, not a stale t0-relative deadline).
#[test]
fn seam_wall_clock_j6_d_occluded_suppresses_interval_then_fires_once_on_resume() {
    on_main(|| {
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let count = Rc::new(Cell::new(0u32));
            let c = count.clone();
            // Anchored at construct_now + 5s.
            let _handle: IntervalHandle =
                interval(Duration::from_secs(5), move || c.set(c.get() + 1));

            let t0 = Instant::now();

            // OCCLUDE. While occluded, advance_intervals_at must short-circuit
            // `(false, None)` WITHOUT touching next_fire.
            runtime.set_occluded(true);

            // (1) A tick AT the would-be 5s deadline while occluded: the FULL
            // tuple is EXACTLY (false, None) — no fire, no leaked deadline.
            let r_5s = runtime.advance_intervals_at(t0 + Duration::from_secs(5));
            assert_eq!(
                r_5s,
                (false, None),
                "occluded: advance_intervals_at must return EXACTLY (false, None) \
                 at the would-be 5s deadline (short-circuit, no next_fire touch)"
            );
            assert_eq!(count.get(), 0, "occluded: the action did not run at t0+5s");

            // (2) A much later occluded tick (t0+20s, ~4 periods past): STILL
            // EXACTLY (false, None), STILL zero fires (no accumulation while
            // occluded).
            let r_20s = runtime.advance_intervals_at(t0 + Duration::from_secs(20));
            assert_eq!(
                r_20s,
                (false, None),
                "occluded: advance_intervals_at must STILL return EXACTLY \
                 (false, None) at t0+20s (no per-period accrual while occluded)"
            );
            assert_eq!(
                count.get(),
                0,
                "occluded: zero fires across the occluded span"
            );

            // RESUME at t0+21s. next_fire is STILL construct_now + 5s (untouched
            // by the occluded ticks), so this single resume tick is >= due and
            // fires EXACTLY ONCE — NOT once per missed period (no catch-up storm).
            runtime.set_occluded(false);
            let resume = t0 + Duration::from_secs(21);
            let (fired_resume, _d_resume) = runtime.advance_intervals_at(resume);
            assert!(
                fired_resume,
                "resume tick fires (next_fire untouched while occluded)"
            );
            assert_eq!(
                count.get(),
                1,
                "J3 + occlusion: the resume tick fires EXACTLY ONCE across the ~4 \
                 occluded periods, not 4x (single now >= due, no while-loop)"
            );

            // RE-ANCHOR-FROM-RESUME proof: `tick` set next_fire = resume +
            // period on the fire. A tick at resume + 4999ms must NOT fire (the
            // new deadline is resume + 5s, NOT a stale t0+10s/t0+25s boundary).
            let (fired_near, _d_near) =
                runtime.advance_intervals_at(resume + Duration::from_millis(4999));
            assert!(
                !fired_near,
                "re-anchor-from-resume: a tick 4999ms after resume must NOT fire \
                 (next_fire == resume + period)"
            );
            assert_eq!(
                count.get(),
                1,
                "still exactly one fire (re-anchored from resume)"
            );

            // One full period after resume: fires the SECOND time — confirming
            // the deadline was re-anchored from RESUME, not from t0+10s.
            let (fired_next, _d_next) =
                runtime.advance_intervals_at(resume + Duration::from_secs(5));
            assert!(
                fired_next,
                "re-anchor-from-resume: fires again one period AFTER resume"
            );
            assert_eq!(
                count.get(),
                2,
                "the second fire is re-anchored from the resume instant"
            );
        });
    });
}
