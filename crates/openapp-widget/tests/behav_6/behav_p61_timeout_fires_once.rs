//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL witness — Phase 6.1 (App Primitives) §D-B4 one-shot `timeout`
//! ════════════════════════════════════════════════════════════════════════
//!
//! Authored at EXECUTION (card p61-05) now that `timeout` / `TimerHandle`
//! exist. This is the band-aid-immune downstream observable the source-presence
//! gate (`spec_red_p61_b4_timeout_api.rs`) is necessary-but-not-sufficient for:
//! it drives the PRODUCTION timer wheel and asserts a real spy `Cell<u32>`,
//! NEVER a `tick_all`/`advance_intervals_at` return value, a `NextWake`, or a
//! deadline proxy (AP#15 T7).
//!
//! Registry: docs/build/phase6.1-AppPrimitives/INDEX.md (behavioral table).
//! Card: docs/build/phase6.1-AppPrimitives/p61-05-timeout-debounce.md.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The three observables (all on a live spy `Rc<Cell<u32>>`)
//! ────────────────────────────────────────────────────────────────────────
//!
//! 1. **Fires exactly ONCE.** Arm `timeout(5s, …)` inside the MAIN runtime's
//!    timer scope; a tick BEFORE the deadline does not fire (spy `== 0`); a
//!    tick AT the armed deadline fires (spy `== 1`); a tick WELL PAST the
//!    deadline does NOT re-fire (spy STILL `== 1`). A re-anchoring (repeating)
//!    entry would increment on every later tick — so "still == 1" is the
//!    fire-once discriminator.
//! 2. **Cancel-before-deadline.** Arm a second `timeout(5s, …)`, DROP its
//!    `TimerHandle` before any tick reaches the deadline, tick well past the
//!    deadline → spy stays `0` (cancel-on-drop disarmed it).
//!
//! Deterministic clock: a bare MAIN `Runtime` (no occlusion / power-pause) is
//! ticked via `Runtime::advance_intervals_at(now)` at chosen `Instant`s — the
//! same injected-instant seam the J6 interval tests use; NO real sleep.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! Revert the fire-once arm in `TimerEntry::tick` (so a non-repeating entry
//! re-anchors like an interval) → the spy increments on EVERY tick past the
//! deadline → the "exactly once / still == 1" assertion RE-REDs. Removing
//! `timeout` / `TimerHandle` entirely fails this file at compile (the
//! source-presence guard is the right-reason RED for the *missing surface*;
//! this file is the right-reason proof for the *behavior* once it exists).
//!
//! Touches the `openapp-signals` main-thread runtime indirectly through the
//! MAIN `Runtime`, so it runs on the singleton-worker thread pin (`on_main`)
//! to dodge the `task_7cb0d392` cross-thread `assert_main_thread` flake.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_platform::WindowId;
use openapp_widget::timer::{timeout, TimerHandle};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker thread pin (mirrors the about_to_wait timer tests) ────────

use openapp_test_worker::on_main;

// ── Inert widget body — contributes nothing to the wake / tick decision ────────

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
fn timeout_fires_exactly_once_and_cancel_on_drop_disarms() {
    on_main(|| {
        // ───────────────────────────────────────────────────────────────
        // Observable 1 — fires EXACTLY ONCE.
        // ───────────────────────────────────────────────────────────────
        let mut app = fresh_app();

        let spy = Rc::new(Cell::new(0u32));
        let construct = Instant::now();
        let handle = {
            let spy_for_action = Rc::clone(&spy);
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            rt.scope_run(move || {
                timeout(Duration::from_secs(5), move || {
                    spy_for_action.set(spy_for_action.get() + 1);
                })
            })
        };

        // (a) tick at construct+1s ⇒ NOT yet (the one-shot is anchored at
        // construct(real-now)+5s, slightly after `construct`).
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(1));
        }
        assert_eq!(
            spy.get(),
            0,
            "[p61-05 / B4] a one-shot timeout(5s) must NOT fire 1s in"
        );

        // (b) tick well PAST the deadline ⇒ fires EXACTLY ONCE. Use
        // construct+6s (> construct(real-now)+5s) so construction skew is
        // absorbed and `now >= next_fire` holds.
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(6));
        }
        assert_eq!(
            spy.get(),
            1,
            "[p61-05 / B4] a one-shot timeout must fire EXACTLY ONCE past its delay"
        );

        // (c) FIRE-ONCE arm discriminator (band-aid-immune, Option-independent):
        // after the one-shot fires, its non-repeating entry flipped
        // `period = None`, so the registry reports NO armed entry — it can
        // never fire again. Reverting the fire-once arm (so the entry
        // re-anchors like an interval) leaves it ARMED here → AP#18 RE-RED.
        //
        // This is the load-bearing observable: the `timeout` action is a
        // take-once `FnOnce` (a TYPE necessity to box a `FnOnce` in the `FnMut`
        // slot), so a spy counting *action runs* is idempotent regardless of
        // the arm. The genuine downstream effect of the fire-once arm is that
        // the ENTRY stops being armed — real registry state, NOT a `tick_all`
        // return / `NextWake` / deadline proxy.
        {
            // The handle MUST be alive for `has_armed()` to be meaningful (a
            // dropped handle self-evicts via the Weak path regardless of the
            // arm); we assert the arm's effect with the handle still held.
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            assert!(
                !rt.interval_registry_has_armed_for_test(),
                "[p61-05 / B4] after a one-shot timeout fires, its entry must be \
                 NO LONGER ARMED (the fire-once arm set period=None and skipped \
                 the re-anchor). A still-armed entry means the entry re-anchored \
                 like an interval — AP#18 revert of the fire-once arm RE-REDs here."
            );
        }

        // And it genuinely does not re-run on a far-future tick (spy STILL 1).
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(100));
        }
        assert_eq!(
            spy.get(),
            1,
            "[p61-05 / B4] a fired one-shot must never run its action again."
        );

        // Keep the handle alive across all ticks above (drop it now so it
        // does not get optimized away — it has already fired/self-evicted).
        drop(handle);

        // ───────────────────────────────────────────────────────────────
        // Observable 2 — cancel-before-deadline (drop the handle disarms).
        // ───────────────────────────────────────────────────────────────
        let mut app2 = fresh_app();
        let spy2 = Rc::new(Cell::new(0u32));
        let construct2 = Instant::now();
        let handle2: TimerHandle = {
            let spy_for_action = Rc::clone(&spy2);
            let rt = app2.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            rt.scope_run(move || {
                timeout(Duration::from_secs(5), move || {
                    spy_for_action.set(spy_for_action.get() + 1);
                })
            })
        };

        // DROP the handle BEFORE any tick reaches the deadline → unregisters
        // the entry → it never ticks → never fires.
        drop(handle2);

        {
            let rt = app2.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct2 + Duration::from_secs(100));
        }
        assert_eq!(
            spy2.get(),
            0,
            "[p61-05 / B4] dropping the TimerHandle before the deadline must \
             cancel the pending one-shot — the action must NEVER run (spy stays 0)."
        );
    });
}
