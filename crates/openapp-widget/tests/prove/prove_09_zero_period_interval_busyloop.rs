//! ════════════════════════════════════════════════════════════════════════
//! PROVE-IT RED WITNESS — BUG #09 [P3]: zero-period interval re-fires every
//! frame (next_fire == now) → ControlFlow::Poll busy-loop
//! ════════════════════════════════════════════════════════════════════════
//!
//! ## The defect (crates/openapp-widget/src/timer.rs:165)
//!
//! `TimerEntry::tick` re-anchors a repeating interval with
//!   `inner.next_fire.set(now.checked_add(period).unwrap_or(now));`
//! When `period == Duration::ZERO`, `now + ZERO == now`, so the new
//! `next_fire == now`. The fire predicate is `if now < due { …no-fire… }`;
//! on EVERY later tick `now >= due` (because `due` collapsed onto the
//! previous tick's instant), so the action FIRES on every single tick. The
//! `tick_all` OR-fold then reports `any_fired == true` forever, which on the
//! production path drives `ControlFlow::Poll` — a CPU busy-loop that never
//! parks.
//!
//! ## Realistic trigger (NOT a private-internal shortcut)
//!
//! `interval(Duration::ZERO, action)` is the public, documented builder — a
//! caller passing a degenerate period (e.g. a mis-derived `Resource::
//! auto_refresh(Some(Duration::ZERO))` interval, or a `Duration::from_secs(0)`
//! computed from config) hits this directly. We register the interval through
//! the GENUINE production path: build it inside the MAIN `Runtime`'s timer
//! scope (`rt.scope_run(|| interval(ZERO, …))`, exactly how a widget arms an
//! interval) and tick the subsystem with `Runtime::advance_intervals_at(now)`
//! — the same injected-`Instant` seam every J6 / p61-05 timer witness uses
//! (NO live event loop, NO real sleep, NO direct call to the panic line).
//!
//! ## What this asserts (Style-A: assert the CORRECT post-fix behavior)
//!
//! A real spy `Rc<Cell<u32>>` counts ACTION RUNS (never a `tick_all` /
//! `advance_intervals_at` return value, never a `NextWake`/deadline proxy —
//! AP#15 T7). We tick the subsystem across MANY distinct, strictly-increasing
//! `Instant`s packed into a tiny window. The correctness invariant a sane
//! zero/sub-min period MUST satisfy: it does NOT fire on EVERY tick. We assert
//!     fired_count < number_of_ticks
//! i.e. a zero-period interval clamped to some minimum period fires far fewer
//! times than the number of ticks across a sub-millisecond span.
//!
//! ## Predicted origin/main outcome — RED (assertion FAILS)
//!
//! On buggy origin/main the zero re-anchor collapses `next_fire` onto each
//! tick instant, so the action fires on ALL `TICKS` ticks → `fired_count ==
//! TICKS` → `fired_count < TICKS` is FALSE → the assertion fails. Post-fix
//! (min-period clamp) the count is strictly below `TICKS` and the test passes.
//!
//! ## Why this is NOT a tautology
//!
//! The spy counts genuine user-action invocations driven through the real
//! runtime tick, not a re-derivation of `next_fire`. A correctly-clamped
//! implementation passes the SAME assertion with the SAME harness; only the
//! buggy fire-every-tick behavior makes `fired_count == TICKS`. The assertion
//! is the precise busy-loop signature (fires on every tick), not a restatement
//! of the fix.
//!
//! ## AP#18 revert-replay
//!
//! Apply any min-period clamp at the `ZERO`-period re-anchor / construction
//! (so a zero period behaves like a small positive period) → the span of
//! tightly-packed ticks no longer crosses a fresh deadline every tick →
//! `fired_count` drops below `TICKS` → GREEN. Revert the clamp → fires every
//! tick again → RED. The behavior, not the implementation, is pinned.
//!
//! Touches the `openapp-signals` main-thread runtime through the MAIN
//! `Runtime`, so it runs on the singleton-worker thread pin (`on_main`) to
//! dodge the `task_7cb0d392` cross-thread `assert_main_thread` flake — exactly
//! as the sibling p61-05 timer witnesses do.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_platform::WindowId;
use openapp_widget::interval;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker thread pin (mirrors the p61-05 timer witnesses) ──────────

use openapp_test_worker::on_main;

// ── Inert widget body — contributes nothing to the wake / tick decision ───────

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
    WidgetApp::new(|| WidgetApp::root(InertBody))
}

#[test]
fn zero_period_interval_does_not_fire_on_every_tick() {
    on_main(|| {
        // Number of distinct, strictly-increasing tick instants we drive the
        // subsystem across, packed into a sub-millisecond window. A zero-period
        // interval on buggy origin/main fires on ALL of them; a sane min-period
        // clamp fires far fewer.
        const TICKS: u32 = 24;
        // Spacing between successive tick instants. Total window =
        // (TICKS-1) * STEP ≈ 1.15ms — tighter than any reasonable min-period
        // floor (a sub-ms / frame-scale clamp), so a clamped interval fires
        // only a handful of times while the buggy one fires every tick.
        const STEP: Duration = Duration::from_micros(50);

        let mut app = fresh_app();

        // Spy counts genuine ACTION RUNS (the band-aid-immune observable).
        let spy = Rc::new(Cell::new(0u32));

        // GENUINE TRIGGER: build a zero-period interval inside the MAIN
        // runtime's timer scope, exactly how a widget arms an interval. This
        // anchors `next_fire = Instant::now() + ZERO == now()` at construction.
        let _handle = {
            let spy_for_action = Rc::clone(&spy);
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            rt.scope_run(move || {
                interval(Duration::ZERO, move || {
                    spy_for_action.set(spy_for_action.get() + 1);
                })
            })
        };

        // Anchor the tick schedule AFTER construction so every tick instant is
        // >= the interval's internal anchor (`now()` sampled inside `interval`,
        // which is <= this `t0`). The first tick (offset 0) therefore satisfies
        // `now >= next_fire` and fires; the question the bug answers is whether
        // EVERY subsequent tick also fires.
        let t0 = Instant::now();

        for k in 0..TICKS {
            let now = t0 + STEP * k;
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime present for each tick");
            // The genuine production drive path (occlusion/power/firing-guard
            // checks all pass for a bare MAIN runtime → straight to tick_all).
            let _ = rt.advance_intervals_at(now);
        }

        let fired = spy.get();

        // ── Style-A assertion: the CORRECT post-fix invariant ──
        // A zero/sub-min-period interval must NOT fire on every single tick.
        // Buggy origin/main: `next_fire` collapses onto each tick instant, so
        // `fired == TICKS` and this FAILS (RED). A min-period clamp keeps
        // `fired` well below `TICKS` and this PASSES (GREEN).
        assert!(
            fired < TICKS,
            "[bug #09] a zero-period interval(Duration::ZERO, …) fired on \
             {fired} of {TICKS} sub-millisecond-spaced ticks — it re-fires on \
             EVERY tick (next_fire re-anchors to `now + ZERO == now`), the \
             ControlFlow::Poll busy-loop signature. A clamped min-period \
             implementation fires far fewer than {TICKS} times across this \
             ~{:?} window.",
            STEP * (TICKS - 1),
        );
    });
}
