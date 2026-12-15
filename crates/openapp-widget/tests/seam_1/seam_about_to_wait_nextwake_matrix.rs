//! TIMER-0 — `WidgetApp::about_to_wait` NextWake matrix (de-risk lock).
//!
//! This is the **load-bearing de-risk lock for TIMER-3** (the riskiest
//! card — the `about_to_wait` restructure that replaces the animation
//! EARLY-RETURN with a deadline accumulator and adds the timer fold +
//! the race-12.4 `any_fired` arm). Before any production wiring touches
//! `about_to_wait`, this file pins the CURRENT (HEAD) wake semantics
//! to their EXACT returned `NextWake` variant — so a regression in the
//! restructure (a max-instead-of-min fold, an `At(now)` overdue
//! collapse, a leaked stale deadline, or an `At`-instead-of-`Soon`
//! race-12.4 mis-route) fails RED here with a precise pointer.
//!
//! **GREEN-vs-HEAD.** This file is authored to be GREEN against the
//! current tree (no production code changes accompany TIMER-0). It pins
//! the three baseline arms TIMER-3 must preserve:
//!
//!   | scenario                       | exact NextWake at HEAD          |
//!   |--------------------------------|---------------------------------|
//!   | quiescent (no work)            | `Idle`                          |
//!   | a pending signal write         | `Soon`                          |
//!   | an active animation            | `At(now + FRAME_BUDGET)`        |
//!
//! **Why BEHAVIORAL, not structural.** Each test asserts the EXACT
//! returned `NextWake` variant produced by the production
//! `WidgetApp::about_to_wait` (reached through the `App` trait). A
//! structural witness (grep the source for `min`, for `Soon`, …) would
//! false-green every bug class the restructure can introduce:
//!   - a `max`-instead-of-`min` deadline fold (still contains `min` in
//!     the OTHER arm),
//!   - an overdue deadline collapsing to `At(now)` instead of `Soon`
//!     (still contains both `At` and `Soon` tokens),
//!   - a leaked stale `At(old)` after a self-disabling tick,
//!   - the race-12.4 `At`-instead-of-`Soon` mis-route (the canonical
//!     `animate_to`-writes-no-Signal stall).
//! Only an assertion on the concrete returned variant catches them.
//!
//! **Precedent.** The animation→`At` arm extends
//! `tests/seam_about_to_wait_at_deadline_when_animating.rs`, which
//! already drives the full `WidgetApp::about_to_wait` via
//! `WidgetApp::new` + `runtime_mut(MAIN).scope_run(|| animated(..))`.
//! That precedent uses a LOOSE `Idle | Soon` match for the non-animating
//! arms (it only rejects a fabricated `At`); TIMER-0 TIGHTENS the
//! quiescent and pending-signal arms to their EXACT variant, which the
//! TIMER-3 min-fold restructure must continue to honour.
//!
//! **Seam used (no new __test-support accessor required).** All three
//! states are reachable through already-public surface:
//!   - `WidgetApp::new_once(Box<dyn Widget>)` — constructs the app + the MAIN
//!     `Runtime` (`app.rs:429`).
//!   - `<WidgetApp as App>::about_to_wait()` — the production wake-policy
//!     method whose returned `NextWake` is the assertion target
//!     (`app.rs:1588`). `use openapp_platform::App` brings it in scope.
//!   - `WidgetApp::runtime_mut(WindowId::MAIN)` (`app.rs:1154`) +
//!     `Runtime::scope_run` (`runtime.rs:1654`) + `animation::animated`
//!     — registers an `Animated` into the MAIN runtime so the animation
//!     fold drives `At(now + FRAME_BUDGET)`.
//!   - `Signal::set` → `SignalRuntime::has_pending()` true (the
//!     `dirty_signals` queue, `runtime.rs:237`) — the signal-dirty wake
//!     arm; `SignalRuntime::flush()` clears it for the quiescent
//!     precondition.
//!
//! **Thread pin.** Every body runs on a singleton main-thread worker
//! (`on_main`) wrapped around the runtime scope, so the
//! `openapp_signals::SignalRuntime` `assert_main_thread` guard passes
//! and the shared-thread flake (task_7cb0d392) is avoided.
//!
//! **AP#7 closure note.** This witness closes the TIMER-0 de-risk
//! obligation: it pins the HEAD `Idle`/`Soon`/`At` semantics that
//! TIMER-3's accumulator restructure must preserve. It is intentionally
//! authored GREEN-vs-HEAD (forward-looking-pin-GREEN, NOT AP#15
//! source-presence) and is extended in TIMER-4 with the timer arms +
//! the race-12.4 / off-reschedule / multi-window grafts + a
//! teardown-cancels witness (those new arms reference symbols that ship
//! in TIMER-1..3 and so are added only once those cards land).
//!
//! Cross-ref: this facility (and the J6 sync seam at the workspace-root
//! `tests/seam_wall_clock_sync_interval_pin.rs`) does NOT close J5 —
//! the workspace-root `tests/seam_wall_clock_async_timer_pin.rs` stays
//! byte-for-byte ignored; its prose is hard-wired to the deferred async
//! `openapp_async::Timer` + drive-the-executor surface, the WRONG
//! surface for this synchronous, Future-free interval facility.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use openapp_geo::Size;
use openapp_platform::{
    App, EventResult, Key, Modifiers, NextWake, UiEvent, WindowConfig, WindowId,
};
use openapp_platform_services::{MockPowerService, PowerState};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::animation::{animated, set_reduce_motion_for_test, Animated, Easing};
use openapp_widget::timer::{interval, IntervalHandle};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetApp, WidgetHandle};

// ---------------------------------------------------------------------------
// Singleton-worker thread pin (mirrors every Phase-3 about_to_wait test).
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

// ---------------------------------------------------------------------------
// Minimal inert body — every WidgetApp needs a Widget root. This body
// paints nothing, holds no signal subscriptions, and never marks itself
// dirty, so it contributes NOTHING to the wake decision: the wake state
// is determined entirely by what each test installs (a pending signal
// write, an active animation, or nothing).
// ---------------------------------------------------------------------------

struct InertBody;

impl Renderable for InertBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn fresh_app() -> WidgetApp {
    let body = || WidgetApp::root(InertBody);
    WidgetApp::new_once(body)
}

/// Drain the process-thread-local `SignalRuntime` dirty queue so a test
/// that asserts the QUIESCENT arm is not contaminated by a stray pending
/// write left on the shared singleton-worker thread by a prior test.
/// Mirrors the `be40071` / T6 precondition idiom
/// (`tests/ap15_repaint_trigger_production_path_audit.rs`).
fn quiesce_signals() {
    SignalRuntime::flush();
    assert!(
        !SignalRuntime::has_pending(),
        "precondition: SignalRuntime::flush() must leave has_pending() \
         false before a quiescent-arm assertion — a residual pending \
         write would mask the Idle arm. If this fires, a prior test \
         leaked a non-flushable pending state onto the shared worker."
    );
}

// ===========================================================================
// MATRIX ARM 1 — quiescent ⇒ exactly NextWake::Idle.
//
// No signal write, no animation, no async/AX work: about_to_wait must
// fall all the way through to `Idle`. This is the arm a max-instead-of-
// min fold, a spurious `any_fired`, or an `At(now)` overdue-collapse
// regression in TIMER-3 would break — it is the most discriminating of
// the three (the precedent test only rejected `At`, accepting `Soon`;
// here we demand EXACTLY `Idle`).
// ===========================================================================
#[test]
fn timer0_quiescent_returns_exactly_idle() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();

        // Neutralize any cross-test pending signal on the shared worker.
        quiesce_signals();

        let nw = app.about_to_wait();
        assert!(
            matches!(nw, NextWake::Idle),
            "[TIMER-0 arm 1] quiescent WidgetApp::about_to_wait must \
             return EXACTLY NextWake::Idle (no pending signal, no \
             animation, no queued async/AX work). Got {nw:?}. TIMER-3's \
             deadline-accumulator restructure must preserve this: \
             `earliest == None && !any_fired && !has_pending()` ⇒ Idle."
        );
    });
}

// ===========================================================================
// MATRIX ARM 2 — the ARCH §12.2 one-state wake, REFINED by the bug-#2
// orphan-drain fix (drain_orphan_signals in about_to_wait's None arm).
//
// Pre-fix contract: ANY `has_pending()` (including a bare `Signal::set`)
// ⇒ `Soon`. That OVER-woke: a subscriberless / paint-irrelevant write —
// canonically the per-window IME facade's idempotent `Idle → Idle`
// publish — has NO reactive consumer, yet returned `Soon` → `Poll`, and
// the only drain of `dirty_signals` (`flush()`) runs inside a paint,
// which is owed only when a widget is dirty. So it woke forever without
// ever draining (the ~90%-idle-CPU busy-spin; full symptom proof in
// `crates/openapp-widgets/tests/behav_40/behav_idle_wake_no_spin_on_subscriberless_signal.rs`).
//
// Post-fix contract: `about_to_wait`'s `None` arm calls
// `drain_orphan_signals()` (removes ONLY zero-subscriber dirty signals,
// runs NO computations, touches NO paint mark) before deciding:
//   - an INCONSEQUENTIAL write (a SUBSCRIBERLESS `dirty_signals` entry)
//     drains ⇒ `Idle`.
//   - an owed repaint (a `mark_pending_paint`; or a widget-/computation-
//     subscribed dirty write, which is NOT an orphan and is LEFT in the
//     queue) is untouched ⇒ `has_pending()` stays true ⇒ `Soon`.
// The TIMER-3 race-12.4 wake does NOT depend on this path: a just-fired
// timer returns `Soon` via the `any_fired` short-circuit (app.rs) BEFORE
// the match, independent of `has_pending()`.
// ===========================================================================

/// An owed repaint (`mark_pending_paint`, the pseudo-state / paint-dirty
/// one-state channel) SURVIVES the orphan drain and returns EXACTLY `Soon` —
/// the load-bearing invariant (a click / a fired timer's paintable state / a
/// caret repaint must schedule the next vsync). `drain_orphan_signals()` never
/// touches `pending_paint` (it only removes zero-subscriber `dirty_signals`
/// entries). This is the guard that the bug-#2 fix does not swallow owed
/// repaints. (The widget-/reactive-subscribed owed-repaint cases are pinned in
/// `openapp-widgets/tests/behav_orphan_drain_preserves_real_repaints.rs`.)
#[test]
fn timer0_owed_repaint_survives_settle_returns_exactly_soon() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();

        quiesce_signals();
        SignalRuntime::mark_pending_paint();
        assert!(
            SignalRuntime::has_pending(),
            "precondition: mark_pending_paint makes has_pending() true"
        );

        let nw = app.about_to_wait();
        assert!(
            matches!(nw, NextWake::Soon),
            "[TIMER-0 arm 2a] an owed repaint (no animation) must make \
             WidgetApp::about_to_wait return EXACTLY NextWake::Soon — the \
             ARCH §12.2 one-state wake. Got {nw:?}. It MUST survive the \
             bug-#2 orphan drain: `drain_orphan_signals` leaves `pending_paint` \
             armed (it only removes zero-subscriber dirty signals), so the owed \
             repaint is not swallowed."
        );

        SignalRuntime::flush();
    });
}

/// **Bug #2 correction.** An INCONSEQUENTIAL pending signal write (a
/// subscriberless `dirty_signals` entry — no widget owes a repaint, no
/// computation subscriber) is now DRAINED by `about_to_wait`'s orphan drain
/// and the loop settles to `Idle`, instead of returning `Soon` → `Poll`
/// forever (the idle busy-spin). This is the arm's contract change; the full
/// symptom-level proof lives in
/// `behav_idle_wake_no_spin_on_subscriberless_signal.rs`.
#[test]
fn timer0_inconsequential_signal_write_settles_to_idle() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();

        quiesce_signals();
        let s: Signal<i32> = Signal::new(0);
        s.set(1); // nothing reads `s` → subscriberless dirty_signals entry
        assert!(
            SignalRuntime::has_pending(),
            "precondition: Signal::set enqueues dirty_signals ⇒ has_pending() true"
        );

        let nw = app.about_to_wait();
        assert!(
            matches!(nw, NextWake::Idle),
            "[TIMER-0 arm 2b] a subscriberless signal write must be drained by \
             about_to_wait's orphan drain and settle to Idle (NOT spin on \
             Soon). Got {nw:?}."
        );
        assert!(
            !SignalRuntime::has_pending(),
            "the orphan drain removed the subscriberless dirty signal"
        );
    });
}

// ===========================================================================
// MATRIX ARM 3 — an active animation ⇒ exactly NextWake::At(now + FRAME_BUDGET).
//
// An `Animated` registered into the MAIN runtime + `animate_to` makes
// the animation fold report active, so about_to_wait returns
// `At(now + FRAME_BUDGET)` (~16.667ms out). TIMER-3 replaces the
// animation EARLY-RETURN with a candidate `Some(now + FRAME_BUDGET)`
// that feeds the min-fold; this pin locks the deadline the candidate
// must still produce when the animation is the EARLIEST wake.
//
// Bounds rationale (mirrors the precedent at
// `seam_about_to_wait_at_deadline_when_animating.rs`): the deadline is
// sampled inside about_to_wait between `t_before` and `t_after`, so it
// lands in `[t_before + ~FRAME_BUDGET, t_after + slop]`. We assert the
// EXACT `At` VARIANT (not `Idle`/`Soon`) and bound the instant.
// ===========================================================================
#[test]
fn timer0_active_animation_returns_at_frame_budget_deadline() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();

        // A clean signal slate so the wake is decided by the ANIMATION
        // arm, not a stray pending write that would route through `Soon`
        // first (the animation early-return precedes the signal arm at
        // HEAD, but quiescing makes the intent unambiguous + keeps the
        // worker clean for later tests).
        quiesce_signals();

        // Register an Animated<f32> into the MAIN runtime's scope and
        // start it — exactly the precedent's installation shape.
        let main_runtime = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime registered by WidgetApp::new");
        let _a = main_runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(10.0);
            a
        });

        let t_before = Instant::now();
        let nw = app.about_to_wait();
        let t_after = Instant::now();

        match nw {
            NextWake::At(deadline) => {
                // Lower bound: now + ~FRAME_BUDGET (16_667us), with a
                // little tolerance for the instant sampled before the
                // fold. Upper bound: t_after + ProMotion/CI slop.
                let lower_bound = t_before + Duration::from_micros(16_000);
                let upper_bound = t_after + Duration::from_millis(25);
                assert!(
                    deadline >= lower_bound,
                    "[TIMER-0 arm 3] animation deadline must be ≥ \
                     now + ~FRAME_BUDGET (~16ms); got a deadline earlier \
                     than {lower_bound:?}. TIMER-3's min-fold must keep \
                     the animation candidate at now + FRAME_BUDGET."
                );
                assert!(
                    deadline <= upper_bound,
                    "[TIMER-0 arm 3] animation deadline must be ≤ \
                     now + ~FRAME_BUDGET + slop ({upper_bound:?}); a much \
                     larger deadline means the FRAME_BUDGET candidate was \
                     not the chosen wake."
                );
            }
            other => panic!(
                "[TIMER-0 arm 3] an active animation must make \
                 WidgetApp::about_to_wait return EXACTLY \
                 NextWake::At(now + FRAME_BUDGET); got {other:?}. This is \
                 the deadline candidate TIMER-3's accumulator must still \
                 emit when the animation is the earliest wake."
            ),
        }
    });
}

// ===========================================================================
// ===========================================================================
// TIMER-3 — the 6 behavioral obligations of the deadline-accumulator
// restructure (the riskiest edit of the feature). Each asserts the EXACT
// returned `NextWake` variant produced by the production
// `WidgetApp::about_to_wait` after the early-return → accumulator rewrite +
// the race-12.4 `any_fired` → `Soon` arm. Authored RED-against-pre-TIMER-3,
// GREEN once this card's production edit lands.
//
// All bodies run on the same singleton-worker thread pin (`on_main`) and
// install timers via `runtime_mut(MAIN).scope_run(|| interval(..))` — the
// timer-scope push inside `scope_run` (runtime.rs) binds the interval to the
// MAIN runtime's `TimerRegistry`, exactly as `animated()` binds an animation.
// ===========================================================================
// ===========================================================================

// ---------------------------------------------------------------------------
// Shared helper — install an `interval()` into the MAIN runtime's registry.
//
// `scope_run` pushes BOTH the animation and timer TLS scopes, so an
// `interval()` built inside the closure registers with this runtime and is
// ticked by the production `advance_intervals` the restructured
// `about_to_wait` now calls. The returned `IntervalHandle` is kept alive by
// the caller (dropping it self-evicts the entry next tick).
// ---------------------------------------------------------------------------
fn install_interval<F: FnMut() + 'static>(
    app: &mut WidgetApp,
    period: Duration,
    action: F,
) -> IntervalHandle {
    let rt = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime registered by WidgetApp::new");
    rt.scope_run(|| interval(period, action))
}

// ---------------------------------------------------------------------------
// Shared helper — spin the LIVE `about_to_wait` until a tiny-period interval
// FIRES (its returned wake is `Soon`, the fired-timer route).
//
// `about_to_wait` samples `Instant::now()` internally — it does NOT take an
// injected instant — so a deterministic single `advance_intervals_at(now)`
// cannot drive the LIVE fold (that seam is for the J6 file on a bare
// `Runtime`). To make a timer fire here we install a small period and loop
// `about_to_wait()` (with a short real sleep between calls) until it returns
// `Soon`. Bounded with a panic-on-timeout so a never-firing regression fails
// RED, never hangs.
//
// Returns the iteration count it took to fire (for sanity only).
// ---------------------------------------------------------------------------
fn spin_until_fired(app: &mut WidgetApp) -> u32 {
    const MAX_ITERS: u32 = 200;
    for i in 0..MAX_ITERS {
        match app.about_to_wait() {
            NextWake::Soon => return i + 1,
            // `At`/`Idle` mean the interval has not reached its deadline yet
            // (its `next_fire` is still in the future). Sleep a hair past the
            // tiny period and re-poll.
            _ => thread::sleep(Duration::from_millis(2)),
        }
    }
    panic!(
        "[TIMER-3 spin] a tiny-period interval never drove \
         WidgetApp::about_to_wait to NextWake::Soon within {MAX_ITERS} \
         polls (~{}ms). Either the timer never fired (advance_intervals not \
         called from the restructured about_to_wait, or the entry not \
         registered) or the fire did not route through the `any_fired` → \
         Soon arm.",
        MAX_ITERS * 2
    );
}

// ===========================================================================
// TIMER-3 ARM 1 — animating + farther-out timer ⇒ At(min) (animation wins);
//                 and a nearer-than-FRAME_BUDGET armed timer ⇒ At(t < budget).
//
// Catches a `max`-instead-of-`min` fold: with the animation candidate at
// ~16.7ms and a 5s timer deadline, the MIN (animation) must win. The
// symmetric sub-case (a timer armed nearer than FRAME_BUDGET, no fire due)
// proves the timer candidate propagates and can BEAT the animation when it
// is the smaller of the two.
// ===========================================================================
#[test]
fn timer3_animating_and_timer_returns_at_min_deadline() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        // (a) animation (~16.7ms candidate) + FAR timer (5s) ⇒ animation min.
        let _far = install_interval(&mut app, Duration::from_secs(5), || {});
        let _a = {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered");
            rt.scope_run(|| {
                let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
                a.animate_to(10.0);
                a
            })
        };
        // `_a` (the live `Animated`) and `_far` (the 5s interval handle) are
        // held to the end of the scope so the animation stays active and the
        // timer stays registered across the about_to_wait call below.

        let t_before = Instant::now();
        let nw = app.about_to_wait();
        let t_after = Instant::now();
        match nw {
            NextWake::At(deadline) => {
                let lower = t_before + Duration::from_micros(16_000);
                let upper = t_after + Duration::from_millis(25);
                assert!(
                    deadline >= lower && deadline <= upper,
                    "[TIMER-3 arm 1a] with an active animation (~16.7ms) and a \
                     5s timer, about_to_wait must return the MIN deadline \
                     (the animation candidate, ~now+FRAME_BUDGET), NOT the 5s \
                     timer. Got At({deadline:?}); expected within [{lower:?}, \
                     {upper:?}]. A deadline near +5s means a `max` fold."
                );
            }
            other => panic!(
                "[TIMER-3 arm 1a] animation + far timer must yield \
                 At(now+FRAME_BUDGET) (the min). Got {other:?}."
            ),
        }

        // (b) NO animation + a timer armed NEARER than FRAME_BUDGET (no fire
        // due this pass) ⇒ At(t) with t < now + FRAME_BUDGET. Proves the timer
        // candidate propagates and can beat the animation candidate.
        let mut app2 = fresh_app();
        quiesce_signals();
        // Period 8ms < FRAME_BUDGET (~16.7ms): armed at construct-now+8ms,
        // which is < the +16.7ms the animation candidate would be (there is
        // no animation here, so the timer candidate is the sole candidate and
        // must surface as `At`, not `Idle`/`Soon`).
        let _near = install_interval(&mut app2, Duration::from_millis(8), || {});
        let t_before2 = Instant::now();
        let nw2 = app2.about_to_wait();
        match nw2 {
            NextWake::At(deadline) => {
                let upper = t_before2 + Duration::from_millis(8) + Duration::from_millis(6);
                assert!(
                    deadline <= upper,
                    "[TIMER-3 arm 1b] a timer armed at ~now+8ms (no fire due) \
                     must surface as At(t) with t ≈ now+8ms (< now+FRAME_BUDGET \
                     ~16.7ms), proving the timer candidate propagates. Got \
                     At({deadline:?}); expected ≤ {upper:?}."
                );
            }
            other => panic!(
                "[TIMER-3 arm 1b] a future armed timer (no animation) must \
                 yield At(t) ≈ now+period, NOT {other:?}. The timer candidate \
                 was dropped from the fold."
            ),
        }
    });
}

// ===========================================================================
// TIMER-3 ARM 2 — an overdue deadline collapses to Soon, NEVER At(now).
//
// Doctrine #6 / banner: the deadline arm matches `Some(t) if t <= now =>
// Soon`. An `At(now)` would be a 0ns `WaitUntil` busy-spin with no redraw
// fan-out. The LIVE `about_to_wait` reaches the past-deadline condition
// through a tiny-period interval whose `next_fire` has fallen to/under `now`
// — which (per TIMER-2's `advance_intervals`) FIRES and routes through the
// `any_fired` → Soon arm. Either way the user-observable contract is the
// same: **exactly `Soon`, NEVER any `At` (and absolutely never `At(now)`).**
// This is the band-aid-immune assertion against the `At(now)` 0ns busy-spin.
// (The standalone branch-(D) `Some(t) if t <= now` guard is defensive: with
// current TIMER-2 semantics an armed past deadline always fires rather than
// surfacing un-fired, so the reachable overdue path is the fire route — and
// it MUST also be `Soon`, never `At`.)
// ===========================================================================
#[test]
fn timer3_overdue_deadline_collapses_to_soon() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        // Tiny period so `next_fire` falls to/under `now` almost immediately.
        let _h = install_interval(&mut app, Duration::from_millis(1), || {});

        // Spin the LIVE about_to_wait until the overdue interval drives the
        // wake. The spin helper asserts it reaches `Soon`; here we ALSO prove
        // it is NEVER `At` (and never `At(now)`) on the firing/overdue pass.
        const MAX_ITERS: u32 = 200;
        let mut fired = false;
        for _ in 0..MAX_ITERS {
            let t_call = Instant::now();
            let nw = app.about_to_wait();
            if nw.is_soon() {
                fired = true;
                break;
            }
            if let Some(deadline) = nw.deadline() {
                // Pre-fire: the timer's deadline must be strictly in the
                // FUTURE (it has not yet come due). An `At(now)` (or any
                // `At(t <= t_call)`) is exactly the busy-spin bug.
                assert!(
                    deadline > t_call,
                    "[TIMER-3 arm 2] about_to_wait returned At({deadline:?}) \
                     with a deadline ≤ the call instant {t_call:?} — an \
                     overdue/At(now) 0ns busy-spin. Overdue MUST collapse \
                     to Soon, never At(now)."
                );
                thread::sleep(Duration::from_millis(2));
            } else {
                panic!(
                    "[TIMER-3 arm 2] an armed tiny-period interval must \
                     never yield Idle while alive; got {nw:?} (the timer \
                     candidate was dropped from the fold)."
                );
            }
        }
        assert!(
            fired,
            "[TIMER-3 arm 2] the tiny-period interval never reached its \
             deadline → Soon within {MAX_ITERS} polls; either it never fired \
             or the overdue/fire pass mis-routed away from Soon."
        );
    });
}

// ===========================================================================
// TIMER-3 ARM 3 — an OFF timer (set_period(None), handle alive) + quiescent
//                 ⇒ exactly Idle.
//
// An OFF entry must contribute NO candidate to the fold (advance_intervals'
// per-entry tick returns `(false, None)` for `period == None`). With no
// animation and quiescent signals, about_to_wait must fall all the way to
// Idle. Catches an OFF timer leaking a stale `At`.
// ===========================================================================
#[test]
fn timer3_off_timer_quiescent_returns_idle() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        let h = install_interval(&mut app, Duration::from_secs(1), || {});
        h.set_period(None); // OFF — handle stays alive + re-armable.

        // Flush any stray pending state the registration might have touched.
        quiesce_signals();

        let nw = app.about_to_wait();
        assert!(
            matches!(nw, NextWake::Idle),
            "[TIMER-3 arm 3] an OFF timer (set_period(None)) with no animation \
             and quiescent signals must make about_to_wait return EXACTLY \
             Idle (the OFF entry contributes `(false, None)` to the fold, so \
             `earliest == None`). Got {nw:?} — an OFF timer leaked a stale \
             candidate into the fold."
        );

        // Keep `h` alive past the assertion.
        drop(h);
    });
}

// ===========================================================================
// TIMER-3 ARM 4 — one armed future timer, no animation, quiescent
//                 ⇒ At(t) with t ≈ now + period.
//
// The plain deadline arm: a single armed timer whose `next_fire` is in the
// future and which does NOT fire this pass must surface as `At(now+period)`.
// Catches the deadline arm being shadowed or the candidate not propagating.
// ===========================================================================
#[test]
fn timer3_future_timer_quiescent_returns_at_deadline() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        let period = Duration::from_millis(500);
        let t_before = Instant::now();
        let _h = install_interval(&mut app, period, || {});
        let nw = app.about_to_wait();
        let t_after = Instant::now();

        match nw {
            NextWake::At(deadline) => {
                // Armed at construct-now + period; construct-now ∈ [t_before,
                // t_after]. Bound generously for scheduling slop.
                let lower = t_before + period - Duration::from_millis(20);
                let upper = t_after + period + Duration::from_millis(20);
                assert!(
                    deadline >= lower && deadline <= upper,
                    "[TIMER-3 arm 4] a single armed future timer (period \
                     {period:?}, no animation, quiescent) must yield \
                     At(now+period); got At({deadline:?}), expected within \
                     [{lower:?}, {upper:?}]."
                );
            }
            other => panic!(
                "[TIMER-3 arm 4] a single armed future timer must yield \
                 At(now+period), NOT {other:?}. The deadline arm was shadowed \
                 or the candidate did not propagate."
            ),
        }
    });
}

// ===========================================================================
// TIMER-3 ARM 5 — THE RACE-12.4 DEDICATED WITNESS (major-defect obligation).
//
// A timer whose action is `move || animated.animate_to(v)` writes NO Signal.
// When it FIRES:
//   (1) about_to_wait must return EXACTLY `Soon` (the `any_fired` arm routes
//       it through the synchronous redraw fan-out — NOT `At`, which would be
//       a `WaitUntil` with no redraw → the ARCH §12.4 stall / frozen anim).
//   (2) the FOLLOW-UP frame reports `any_animating == true` — asserted by a
//       second `about_to_wait()` returning `At(now2 + FRAME_BUDGET)`, proving
//       the no-Signal animation actually started and is being driven.
//
// `Animated<T>` is NOT `Clone`, so it is wrapped in `Rc<Animated<f32>>` and
// the action captures an `Rc::clone` (`animate_to` is `&self`). The single
// live `Animated` is held alive (in `_anim`) so its registry entry survives
// to the follow-up frame.
// ===========================================================================
#[test]
fn timer3_fire_animate_to_no_signal_returns_soon_then_animating() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        // Build the Animated INSIDE the MAIN runtime scope so its registry
        // entry lives on the MAIN runtime (so the follow-up frame's
        // advance_animations drives it). Wrap in Rc so the action can capture
        // a clone without `Animated: Clone`.
        let rt = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime registered");
        let anim: Rc<Animated<f32>> = rt.scope_run(|| {
            Rc::new(animated::<f32>(
                0.0,
                Duration::from_millis(300),
                Easing::Linear,
            ))
        });

        // Install a tiny-period interval whose action calls animate_to —
        // writes NO Signal. Capture an Rc::clone of the Animated.
        let anim_for_action = Rc::clone(&anim);
        let _h = install_interval(&mut app, Duration::from_millis(1), move || {
            anim_for_action.animate_to(10.0);
        });

        // (1) Spin the LIVE about_to_wait until the timer fires. The fire pass
        // MUST be exactly `Soon` (the `any_fired` route) — the spin helper
        // asserts `Soon` (and panics on a never-fire / mis-route). Critically
        // it must NOT be `At`: a deadline-only fold would freeze the anim.
        let iters = spin_until_fired(&mut app);
        assert!(
            iters >= 1,
            "[TIMER-3 arm 5] spin helper sanity: fired in {iters} polls"
        );

        // (2) The animation must now be ACTIVE. The follow-up about_to_wait
        // (advance_animations having run on the now-started, no-Signal
        // animation) must report it via At(now2 + FRAME_BUDGET). To isolate
        // the animation arm from another timer fire (the tiny interval keeps
        // firing), turn the timer OFF first, then quiesce, then assert.
        _h.set_period(None);
        quiesce_signals();

        let t_before = Instant::now();
        let nw2 = app.about_to_wait();
        let t_after = Instant::now();
        match nw2 {
            NextWake::At(deadline) => {
                let lower = t_before + Duration::from_micros(16_000);
                let upper = t_after + Duration::from_millis(25);
                assert!(
                    deadline >= lower && deadline <= upper,
                    "[TIMER-3 arm 5 part 2] after the no-Signal animate_to \
                     fire, the follow-up about_to_wait must report the \
                     animation active via At(now+FRAME_BUDGET) (~16.7ms); got \
                     At({deadline:?}), expected within [{lower:?}, {upper:?}]. \
                     The no-Signal animation did not start / is not driven."
                );
            }
            other => panic!(
                "[TIMER-3 arm 5 part 2] after the fire (timer now OFF), the \
                 no-Signal animation must be active → \
                 At(now+FRAME_BUDGET); got {other:?}. Either the animate_to \
                 action never ran (so the fire did not Soon-route the redraw) \
                 or the animation is not being driven — the ARCH §12.4 stall \
                 this `any_fired` fix prevents."
            ),
        }

        // Hold the Animated alive to here.
        drop(anim);
    });
}

// ===========================================================================
// TIMER-3 ARM 6 — a timer whose action DISABLES its OWN handle
//                 (set_period(None)) ⇒ after the fire, exactly Idle, NOT
//                 At(old_deadline).
//
// The off-reschedule MINOR defect: TimerEntry::tick re-reads the POST-action
// deadline. An action that disables itself must leave the entry reporting
// `(true, None)` — NOT a stale `At(old)`. After the firing pass (which is
// `Soon` via `any_fired`), the NEXT quiescent pass must be exactly `Idle`.
//
// The action disables its own handle via the standard
// `Rc<RefCell<Option<IntervalHandle>>>` back-patch (slot set AFTER `interval`
// returns).
// ===========================================================================
#[test]
fn timer3_action_disables_self_returns_idle_not_stale_at() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        // Back-patch slot: the action captures it and, on fire, reads the
        // handle out and turns the timer OFF on its own handle.
        let slot: Rc<RefCell<Option<IntervalHandle>>> = Rc::new(RefCell::new(None));
        let slot_for_action = Rc::clone(&slot);
        let handle = install_interval(&mut app, Duration::from_millis(1), move || {
            if let Some(h) = slot_for_action.borrow().as_ref() {
                h.set_period(None); // self-disable on fire.
            }
        });
        *slot.borrow_mut() = Some(handle);

        // Spin until the self-disabling action fires (the fire pass is Soon
        // via any_fired).
        let _iters = spin_until_fired(&mut app);

        // After the self-disable + a quiesce, the NEXT pass must be EXACTLY
        // Idle — the entry is OFF (post-action deadline re-read = None), so no
        // stale At(old_deadline) leaks.
        quiesce_signals();
        let nw = app.about_to_wait();
        assert!(
            matches!(nw, NextWake::Idle),
            "[TIMER-3 arm 6] a timer whose action calls set_period(None) on \
             its OWN handle must, after firing, leave about_to_wait returning \
             EXACTLY Idle — NOT At(old_deadline). Got {nw:?}: the off-reschedule \
             defect leaked a stale deadline (tick re-read the pre-action \
             local instead of the post-action None)."
        );

        // Keep the slot/handle alive to here.
        drop(slot);
    });
}

// ===========================================================================
// TIMER-4 — the 2 NEW matrix arms (TIMER-4 owns these; it does NOT re-author
// TIMER-3's future-timer / race-12.4 / off-reschedule arms above).
//
// Both arms assert on timers that are armed-but-not-due (future deadline) or
// dropped — neither requires a timer to FIRE inside the live `about_to_wait`,
// so neither needs the `spin_until_fired` live-fire helper. They read the
// concrete returned `NextWake` from production `WidgetApp::about_to_wait`.
// ===========================================================================

// --- NEW ARM A (MULTI-WINDOW min-fold): deadline = min across runtimes. ---
// Two runtimes (MAIN via WidgetApp::new + a second via create_window). Install
// a 30s timer in one and a 5s timer in the other. about_to_wait returns
// At(min) ≈ now + 5s (the earliest across runtimes), proving the fold is `min`
// not `max` and crosses runtimes. A max-fold bug would land ~30s out.
#[test]
fn timer4_multi_window_deadline_is_min_across_runtimes() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        let w2 = app.create_window(WindowConfig::default());
        let _h_main = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime registered by WidgetApp::new")
            .scope_run(|| interval(Duration::from_secs(30), || {}));
        let _h_w2 = app
            .runtime_mut(w2)
            .expect("second runtime registered by create_window")
            .scope_run(|| interval(Duration::from_secs(5), || {}));

        let t_before = Instant::now();
        let nw = app.about_to_wait();
        match nw {
            NextWake::At(d) => {
                // min(30s, 5s) == 5s. A max-fold bug would land ~30s out.
                assert!(
                    d <= t_before + Duration::from_secs(6),
                    "[TIMER-4 arm A] multi-window deadline must be the MIN (~5s), \
                     not the MAX (~30s); got a deadline {d:?} far past now+6s."
                );
                assert!(
                    d >= t_before + Duration::from_secs(4),
                    "[TIMER-4 arm A] the 5s deadline must be ≥ now+4s; got {d:?}."
                );
            }
            other => panic!(
                "[TIMER-4 arm A] two armed timers across runtimes must arm \
                 At(min); got {other:?}."
            ),
        }
    });
}

// --- NEW ARM B (TEARDOWN-CANCELS): dropping the handle self-evicts the entry. ---
// Install a 5s timer, then DROP its handle. about_to_wait must NOT arm an At for
// the dropped timer (the registry holds a Weak; the dropped Rc self-evicts on
// the next tick / fails upgrade). With no other wake ⇒ Idle.
#[test]
fn timer4_dropping_handle_cancels_timer() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();
        {
            let _h = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new")
                .scope_run(|| interval(Duration::from_secs(5), || {}));
            // _h dropped here at end of block.
        }
        let nw = app.about_to_wait();
        assert!(
            matches!(nw, NextWake::Idle),
            "[TIMER-4 arm B TEARDOWN] a dropped IntervalHandle must cancel + \
             deregister its timer (RAII Drop); about_to_wait must NOT arm an At \
             for it. With no other wake the frame is Idle. Got {nw:?}."
        );
    });
}

// ===========================================================================
// ===========================================================================
// COVERAGE GRAFT — two regression witnesses on `Runtime::advance_intervals_at`
// itself (the deterministic time-injection seam) for two gaps the matrix arms
// above do NOT cover. Both drive `advance_intervals_at(now)` directly (NO
// real-sleep, NO live `about_to_wait` spin) so they are fully deterministic.
//
//   GAP 2b — the POWER short-circuit axis of `advance_intervals_at`
//            (`if self.power_paused.get() { return (false, None); }`,
//            runtime.rs:1467) is INDEPENDENT of the occluded axis. The matrix
//            arms above only ever exercise the un-paused fold; nothing pins
//            that a `PowerState::WillSleep` notification suppresses an
//            otherwise-past-due interval while the window is NOT occluded,
//            and that a `DidWake` un-suppresses it.
//
//   GAP 4  — an `interval()` constructed INSIDE a real `Widget::handle`
//            (reached through the production `Runtime::dispatch_event` path,
//            whose `with_timer_scope(&self.intervals)` push is the binding
//            seam, runtime.rs:3631) must register against THAT runtime's
//            registry — NOT be orphaned (`current_timer_registry() == None`).
//            The matrix arms install intervals via `scope_run`; none proves
//            the SEPARATE `dispatch_event` timer-scope push binds.
// ===========================================================================
// ===========================================================================

// ---------------------------------------------------------------------------
// GAP 2b — power-paused short-circuit is independent of occlusion.
//
// Mirrors the power-service pattern in
// `tests/seam_p4_1b_power_notification_pause_regardless_of_occluded.rs`
// (`MockPowerService::new` + `install_power_service` + `trigger(WillSleep)` +
// `SignalRuntime::flush`). Here the suppressed subject is an INTERVAL fired
// through `advance_intervals_at`, not an `Animated`.
//
// The runtime is held NON-occluded throughout (asserted before AND after the
// WillSleep trigger), so the suppression can ONLY have come from the POWER
// axis — pinning the `power_paused` short-circuit as a sibling of, not a
// proxy for, the `occluded` short-circuit (D2 BINDING).
//
// Deterministic: a single PAST-DUE `advance_intervals_at(now + period + slack)`
// — no real sleep, no live `about_to_wait` spin.
// ---------------------------------------------------------------------------
#[test]
fn power_paused_suppresses_interval_independent_of_occlusion() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        // A fire counter the interval bumps each time it fires.
        let counter = Rc::new(Cell::new(0u32));
        let c_for_action = Rc::clone(&counter);

        let period = Duration::from_millis(50);

        // Arm the interval in the MAIN runtime's registry AND install the
        // mock power service onto the MAIN runtime, all while holding the
        // one `&mut Runtime` borrow.
        let power = MockPowerService::new();
        let t0 = Instant::now();
        let _h: IntervalHandle = {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            rt.install_power_service(&power);
            rt.scope_run(|| {
                interval(period, move || {
                    c_for_action.set(c_for_action.get() + 1);
                })
            })
        };

        // Precondition: NOT occluded, NOT power-paused — the only short-circuit
        // axis we are about to toggle is power.
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            assert!(
                !rt.is_occluded(),
                "precondition: the runtime must NOT be occluded — this test \
                 isolates the POWER short-circuit axis from the occluded axis."
            );
            assert!(
                !rt.is_power_paused(),
                "precondition: the runtime must NOT be power-paused before the \
                 WillSleep trigger."
            );
        }

        // ── WillSleep: pause the POWER axis (window stays un-occluded). The
        // effect installed by `install_power_service` flips `power_paused`
        // only on the next `SignalRuntime::flush()`.
        power.trigger(PowerState::WillSleep);
        SignalRuntime::flush();

        // A PAST-DUE tick (now > construct_now + period). With the power axis
        // paused, `advance_intervals_at` must short-circuit to EXACTLY
        // `(false, None)` WITHOUT firing — even though the deadline is overdue
        // and the window is NOT occluded.
        let past_due = t0 + period + Duration::from_millis(500);
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");

            // The pause came from POWER, not occlusion: assert occluded==false
            // is still true at the suppression instant.
            assert!(
                !rt.is_occluded(),
                "[GAP 2b] the runtime must STILL be un-occluded at the \
                 suppression instant — the pause must come from the POWER \
                 axis, not occlusion."
            );
            assert!(
                rt.is_power_paused(),
                "[GAP 2b] precondition: after trigger(WillSleep) + flush the \
                 runtime must be power-paused (the install_power_service effect \
                 must have fired)."
            );

            let r = rt.advance_intervals_at(past_due);
            assert!(
                matches!(r, (false, None)),
                "[GAP 2b] a power-paused runtime (NOT occluded) must make \
                 advance_intervals_at short-circuit to EXACTLY (false, None) \
                 for a past-due interval — no fire, no deadline. Got {r:?}. \
                 The power short-circuit (runtime.rs:1467) is independent of \
                 the occluded short-circuit (D2 BINDING)."
            );
        }
        assert_eq!(
            counter.get(),
            0,
            "[GAP 2b] the suppressed interval's action must NOT have run while \
             power-paused (counter stays 0)."
        );

        // ── DidWake: clear the POWER axis. Now the SAME past-due tick must
        // fire exactly once and report a re-armed deadline.
        power.trigger(PowerState::DidWake);
        SignalRuntime::flush();

        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            assert!(
                !rt.is_power_paused(),
                "[GAP 2b] after trigger(DidWake) + flush the runtime must no \
                 longer be power-paused."
            );
            assert!(
                !rt.is_occluded(),
                "[GAP 2b] occluded must remain false across the whole test."
            );

            let r = rt.advance_intervals_at(past_due);
            match r {
                (true, Some(_)) => {}
                other => panic!(
                    "[GAP 2b] after DidWake the un-paused, un-occluded runtime \
                     must fire the past-due interval → (true, Some(_)); got \
                     {other:?}. The power axis failed to UN-suppress the fold."
                ),
            }
        }
        assert_eq!(
            counter.get(),
            1,
            "[GAP 2b] after DidWake the interval must fire EXACTLY once for the \
             past-due tick (counter == 1)."
        );

        // Hold the interval handle + power service alive through the assertions.
        let _ = (&_h, &power);
    });
}

// ---------------------------------------------------------------------------
// GAP 4 — an `interval()` created inside `Widget::handle` binds to the
// runtime's registry via the `dispatch_event` timer-scope push (NOT orphaned).
//
// Mirrors the focused-widget / `Runtime::dispatch_event` idiom of
// `tests/seam_p4_11_red_interceptor_first_crack_runtime.rs`: a body is inserted
// into the arena, set as root + focused, and a non-spatial keyboard event is
// dispatched so the body's `Widget::handle` runs. Inside that handle the
// body calls `timer::interval(..)` (capturing a counter) and stashes the
// returned `IntervalHandle` into a test-owned slot so it survives past the
// dispatch (a dropped handle would self-evict, masking the binding).
//
// The binding seam under test is `Runtime::dispatch_event`'s
// `with_timer_scope(&self.intervals)` push (runtime.rs:3631): WITHOUT it,
// `current_timer_registry()` is `None` inside the handler and the interval is
// orphaned (handle controls state but the runtime never ticks it).
//
// NEGATIVE CONTROL: before dispatch, a past-due `advance_intervals_at` fires
// nothing (registry empty). After dispatch: the SAME past-due tick fires the
// interval and bumps the counter to 1 — proving it registered with THIS
// runtime, reached through the dispatch_event timer scope.
//
// Fully deterministic: time is driven only by `advance_intervals_at(now)`.
// ---------------------------------------------------------------------------

/// A focused body that, on its `Widget::handle`, creates an `interval()`
/// (binding to whatever timer scope `dispatch_event` pushed) and stashes the
/// handle into a shared slot so it outlives the dispatch.
struct TimerArmingBody {
    counter: Rc<Cell<u32>>,
    period: Duration,
    /// Where the created handle is parked so it survives past dispatch. Also
    /// guards against arming more than once (only arm while the slot is empty).
    slot: Rc<RefCell<Option<IntervalHandle>>>,
}

impl Renderable for TimerArmingBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for TimerArmingBody {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if self.slot.borrow().is_none() {
            let c = Rc::clone(&self.counter);
            // `interval()` reads `current_timer_registry()` — the top of the
            // TLS timer-scope stack. The ONLY thing that pushed a registry on
            // this path is `Runtime::dispatch_event`'s `with_timer_scope`. If
            // that push is missing, the registry is None and the interval is
            // orphaned (never ticked by this runtime).
            let handle = interval(self.period, move || {
                c.set(c.get() + 1);
            });
            *self.slot.borrow_mut() = Some(handle);
        }
        EventResult::Ignored
    }
}

#[test]
fn interval_created_in_dispatch_event_handler_binds_to_window_registry_not_orphaned() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        quiesce_signals();

        let mut runtime = Runtime::new(WindowId::MAIN);

        let counter = Rc::new(Cell::new(0u32));
        let slot: Rc<RefCell<Option<IntervalHandle>>> = Rc::new(RefCell::new(None));
        let period = Duration::from_millis(50);

        // Insert the timer-arming body and make it the root + focused widget
        // so a non-spatial keyboard event routes to its `handle`.
        let (body_id, _) = runtime.arena_mut().insert_dyn(Box::new(TimerArmingBody {
            counter: Rc::clone(&counter),
            period,
            slot: Rc::clone(&slot),
        }));
        runtime.set_root(body_id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(body_id));

        let key_event = || {
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("a".to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        };

        // NEGATIVE CONTROL: before any dispatch the registry is empty, so a
        // past-due tick fires NOTHING.
        let t0 = Instant::now();
        let past_due = t0 + period + Duration::from_millis(500);
        let pre = runtime.advance_intervals_at(past_due);
        assert!(
            matches!(pre, (false, None)),
            "[GAP 4 negative control] before dispatch the registry is empty — \
             advance_intervals_at must fire nothing → (false, None). Got {pre:?}."
        );
        assert_eq!(
            counter.get(),
            0,
            "[GAP 4 negative control] no interval exists yet; counter == 0."
        );

        // ── Dispatch the keyboard event. Its `Widget::handle` creates the
        // interval inside `dispatch_event`'s timer scope.
        let _ = runtime.dispatch_event(&key_event());

        // Precondition: the handler ran and parked a live handle (so it did not
        // self-evict on drop).
        assert!(
            slot.borrow().is_some(),
            "[GAP 4] precondition: the focused body's handle must have run \
             during dispatch and parked an IntervalHandle in the slot."
        );

        // The interval was created at handler-time (≈ now), anchored at
        // create_now + period. Re-derive a past-due instant from a fresh now so
        // it is unambiguously overdue regardless of dispatch timing.
        let past_due2 = Instant::now() + period + Duration::from_millis(500);
        let post = runtime.advance_intervals_at(past_due2);
        match post {
            (true, Some(_)) => {}
            other => panic!(
                "[GAP 4] an interval created inside Widget::handle must \
                 register with THIS runtime via dispatch_event's \
                 with_timer_scope push — so a past-due advance_intervals_at \
                 fires it → (true, Some(_)); got {other:?}. A None/(false, …) \
                 means the interval was ORPHANED \
                 (current_timer_registry() == None inside the handler)."
            ),
        }
        assert_eq!(
            counter.get(),
            1,
            "[GAP 4] the dispatch-created interval must fire EXACTLY once for \
             the past-due tick, proving it bound to MAIN's registry (not \
             orphaned). counter == 1."
        );

        // Hold the parked handle alive to here.
        drop(slot);
    });
}

/// A flushed signal can still owe widget paint after its last timer is gone.
/// The graph's computation queue and the window's paint obligation are distinct.
#[test]
fn already_flushed_widget_write_without_a_deadline_wakes_once() {
    on_main(|| {
        struct ReadBody {
            value: Signal<u8>,
            painted: Rc<Cell<u8>>,
        }
        impl Renderable for ReadBody {
            fn paint(
                &self,
                _: &mut PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
                self.painted.set(self.value.get());
            }
        }
        impl Widget for ReadBody {
            fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
        }
        let value = Signal::new(0u8);
        let painted = Rc::new(Cell::new(255));
        let input = value.clone();
        let output = painted.clone();
        let mut app = WidgetApp::new_once(move || {
            WidgetApp::root(ReadBody {
                value: input,
                painted: output,
            })
        });
        let size = Size {
            width: 80.0,
            height: 40.0,
        };
        let mut painter = openapp_paint::test_support::MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, size);
        assert_eq!(
            painted.get(),
            0,
            "initial paint must subscribe the real widget"
        );
        assert!(matches!(app.about_to_wait(), NextWake::Idle));
        value.set(1);
        SignalRuntime::flush_for(WindowId::MAIN.raw().get());
        assert!(
            !SignalRuntime::has_pending(),
            "the reactive computation queue is settled"
        );
        assert!(
            SignalRuntime::owner_has_pending_widget_dirty(WindowId::MAIN.raw().get()),
            "the real subscribed widget still owes its updated pixels"
        );
        let wake = app.about_to_wait();
        assert!(
            matches!(wake, NextWake::Soon),
            "an already-flushed widget write must wake without a remaining deadline: {wake:?}"
        );
        assert!(app.window_needs_redraw(WindowId::MAIN));
        app.draw(WindowId::MAIN, &mut painter, size);
        assert_eq!(painted.get(), 1);
        assert!(
            matches!(app.about_to_wait(), NextWake::Idle),
            "one owed paint must converge to idle"
        );
    });
}
