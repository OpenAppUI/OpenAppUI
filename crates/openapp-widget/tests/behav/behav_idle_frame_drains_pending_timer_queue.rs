//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL witness — the IDLE-FRAME residual of card C1 + its twin
//! ════════════════════════════════════════════════════════════════════════
//!
//! Card C1 (`timer.rs`) and its twin (`animation.rs`) made a builder call made
//! while NO registry is on the thread QUEUE instead of silently no-op'ing. But
//! both queues were drained ONLY at scope ENTRY (`with_timer_scope` /
//! `with_animation_scope`). That leaves a MEASURED residual on the one path the
//! queue was introduced for:
//!
//! > `Runtime::tick` step-4 `flush_signals()` is wrapped only in
//! > `with_window_size_scope_self`. An effect body that RE-RUNS there sees
//! > `current_timer_registry() == None`, so an `interval()` / `timeout()` it
//! > mints is QUEUED — correct. But an IDLE frame (no platform events, so no
//! > `dispatch_event`, no `scope_run`, no rebuild) pushes NO timer scope at any
//! > point in the whole tick, so nothing ever drains that queue. The interval
//! > stays pending indefinitely and `advance_intervals` never ticks it.
//!
//! The two arms below pin the two halves of the answer, and they are
//! DELIBERATELY ASYMMETRIC because the code is:
//!
//! * **`interval_minted_by_an_effect_rerun_in_an_idle_frame_is_armed_and_fires`
//!   — the residual.** RED at `f48d23719`: the interval fires `0` times while
//!   the in-test control (minted under `scope_run`'s timer scope) fires under
//!   the SAME `App::advance_intervals` drive. GREEN with the tick-side drain.
//! * **`animation_minted_by_an_effect_rerun_in_an_idle_frame_is_armed` — the
//!   twin, ALREADY COVERED.** `tick` wraps its rebuild drain (and again its
//!   layout+paint passes) in `with_animation_scope`, and BOTH wraps run
//!   unconditionally on an idle frame, AFTER `flush_signals`. So the animation
//!   queue is already drained inside the same tick that queued it. This arm is
//!   GREEN at `f48d23719` and pins that coverage as an INVARIANT: it re-REDs if
//!   anyone makes those wraps conditional, moves them before `flush_signals`,
//!   or drops the drain from `with_animation_scope`.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Driven through the real stack
//! ────────────────────────────────────────────────────────────────────────
//!
//! The effect is installed via the MAIN runtime's `Runtime::scope_run`; the
//! flag flip is a real `Signal::set`; the frame that re-runs the effect is a
//! real `openapp_platform::App::draw` (→ `Runtime::tick` → `flush_signals`)
//! with NO events dispatched — a genuine idle frame; the timers are advanced
//! through the production `App::advance_intervals` seam. Nothing calls
//! `Widget::handle`, `with_timer_scope`, or `scope_run` between the mint and
//! the assertion, because a `scope_run` there is exactly the drain the residual
//! is missing — it would green the test vacuously.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Teeth
//! ────────────────────────────────────────────────────────────────────────
//!
//! * The timer arm carries an in-test GREEN control (a `scope_run`-minted
//!   interval firing under the same drive), so a zero on the orphan arm cannot
//!   be a dead spy or a dead advance seam.
//! * Both arms assert the effect actually RE-RAN and minted its handle
//!   (`holder.is_some()`) before asserting anything about arming, so neither
//!   assertion can pass vacuously on an effect that never ran.
//! * Both arms read REGISTRY STATE (`interval_registry_len_for_test` /
//!   `animation_registry_len_for_test`) on THIS window's runtime — a "fix" that
//!   armed against some process-global registry would leave these at their
//!   baseline. **Band-aid immunity:** the timer arm additionally requires a
//!   real FIRE through `advance_intervals`, so registering an entry that is not
//!   actually tickable does not green it.
//! * No timing is pinned: the advance uses an injected `Instant`, and the
//!   assertions are on counts and lengths, never on durations.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! Reverting the tick-side `drain_pending_timers_and_animations()` call in
//! `Runtime::tick` re-REDs the timer arm (fires 0). The animation arm stays
//! GREEN under that revert — by design: its invariant is owned by the
//! `with_animation_scope` wraps already in `tick`, not by the new drain.
//!
//! Runs pinned to a singleton worker thread (`on_main`), the standing idiom for
//! this crate's `openapp-signals`-touching integration tests.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_geo::Size;
use openapp_platform::{App, WindowId};
use openapp_signals::{guarded_effect, Signal};
use openapp_widget::animation::{animated, set_reduce_motion_for_test, Animated, Easing};
use openapp_widget::timer::{interval, IntervalHandle};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker thread pin (mirrors the sibling C1 / animation witnesses) ─

use openapp_test_worker::on_main;

// ── Inert widget body — contributes nothing to the frame's own work ───────────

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

fn make_painter() -> openapp_paint::test_support::mock::MockPainter {
    openapp_paint::test_support::mock::MockPainter::new()
}

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};

const PERIOD: Duration = Duration::from_millis(10);
const ANIM_DURATION: Duration = Duration::from_millis(200);

/// Build the app and burn one warm-up frame so the initial-build arena is
/// drained and the next `draw` is a genuinely IDLE frame.
fn app_after_warmup_frame() -> WidgetApp {
    let mut app = WidgetApp::new(|| WidgetApp::root(InertBody));
    let mut p = make_painter();
    app.draw(WindowId::MAIN, &mut p, VIEWPORT);
    app
}

// Drive ONE idle frame the way the platform does: `clear_color` then `draw`,
// with NO events. `Runtime::tick(&[], …)` is reached through `draw`; nothing
// here pushes a timer or animation scope of its own.
// w6-06b5: count the idle draw stage directly at the timer-scope witnesses.

/// THE RESIDUAL (timer). An `interval()` minted by an effect that re-runs
/// inside an IDLE frame's step-4 `flush_signals` must be armed against this
/// window's registry by the end of that tick, and must FIRE under the
/// production `App::advance_intervals` seam.
#[test]
fn interval_minted_by_an_effect_rerun_in_an_idle_frame_is_armed_and_fires() {
    on_main(|| {
        let mut app = app_after_warmup_frame();
        let a = WindowId::MAIN;

        // ── GREEN CONTROL: an interval minted under `scope_run`'s timer scope
        //    fires under `advance_intervals` — proves the spy + advance seam. ──
        let control_hits = Rc::new(Cell::new(0u32));
        let _control: IntervalHandle = {
            let rt = app.runtime_mut(a).expect("MAIN runtime");
            let c = Rc::clone(&control_hits);
            rt.scope_run(move || interval(PERIOD, move || c.set(c.get() + 1)))
        };
        app.advance_intervals(Instant::now() + PERIOD * 5);
        assert!(
            control_hits.get() > 0,
            "[idle-drain] control: a timer-scope-minted interval MUST fire under \
             App::advance_intervals (got {}). A 0 here means the spy or the advance seam \
             is dead and the residual arm below would be a FALSE red.",
            control_hits.get()
        );

        let baseline_len = app
            .runtime_mut(a)
            .expect("MAIN runtime")
            .interval_registry_len_for_test();

        // ── THE RESIDUAL ARM ──
        let flag: Signal<bool> = Signal::new(false);
        let hits = Rc::new(Cell::new(0u32));
        // Hold the handle for the whole test so a DROPPED handle can never be
        // the reason it does not fire — the only candidate reason must be the
        // undrained pending queue.
        let holder: Rc<RefCell<Option<IntervalHandle>>> = Rc::new(RefCell::new(None));
        // Hold the EffectHandle too: dropping it would dispose the effect so it
        // could never re-run (a harness bug, not the residual).
        let _effect_handle = {
            let rt = app.runtime_mut(a).expect("MAIN runtime");
            let flag2 = flag.clone();
            let hits2 = Rc::clone(&hits);
            let holder2 = Rc::clone(&holder);
            // The FIRST run happens here, inside `scope_run`'s timer scope,
            // with `flag == false` → nothing is minted yet.
            rt.scope_run(move || {
                guarded_effect(move || {
                    if flag2.get() {
                        let h = Rc::clone(&hits2);
                        *holder2.borrow_mut() = Some(interval(PERIOD, move || h.set(h.get() + 1)));
                    }
                })
            })
        };
        assert!(
            holder.borrow().is_none(),
            "[idle-drain] precondition: the effect's first run mints nothing"
        );

        // Flip the flag — the effect is now dirty. The RE-RUN happens inside
        // step-4 `flush_signals` of the next frame, which is IDLE (no events).
        flag.set(true);
        {
            let _clear = app.clear_color(WindowId::MAIN);
            let mut p = make_painter();
            app.draw(WindowId::MAIN, &mut p, VIEWPORT);
        }

        assert!(
            holder.borrow().is_some(),
            "[idle-drain] premise: the effect must have re-run during the idle frame and \
             minted its interval handle; if None, the effect never re-ran and the \
             assertions below would be vacuous"
        );

        let after_len = app
            .runtime_mut(a)
            .expect("MAIN runtime")
            .interval_registry_len_for_test();
        assert_eq!(
            after_len,
            baseline_len + 1,
            "[idle-drain] BINDING (registry state): an interval minted inside an effect body \
             that re-ran during an IDLE frame's step-4 flush_signals must be ARMED against \
             THIS window's interval registry by the end of that tick. flush_signals pushes no \
             timer scope, so the builder correctly QUEUES (card C1) — but an idle frame pushes \
             no timer scope ANYWHERE in the tick, so without a tick-side drain the queue is \
             never emptied and the registry stays at {baseline_len}."
        );

        // Behavioral half — registering an untickable entry must not green it.
        app.advance_intervals(Instant::now() + PERIOD * 5);
        assert!(
            hits.get() > 0,
            "[idle-drain] BINDING (behavior): the idle-frame-minted interval must FIRE under \
             the production App::advance_intervals seam. The control interval fired {} time(s) \
             under the same drive; this one fired {}.",
            control_hits.get(),
            hits.get()
        );
    })
}

/// THE TWIN, ALREADY COVERED. `tick` wraps its rebuild drain and its
/// layout+paint passes in `with_animation_scope`, unconditionally and AFTER
/// `flush_signals` — so an `animated()` minted by an effect re-running in an
/// IDLE frame's flush is drained and armed inside that SAME tick. GREEN at
/// `f48d23719`; this pins that coverage so it cannot silently regress.
#[test]
fn animation_minted_by_an_effect_rerun_in_an_idle_frame_is_armed() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = app_after_warmup_frame();
        let a = WindowId::MAIN;

        let baseline_len = app
            .runtime_mut(a)
            .expect("MAIN runtime")
            .animation_registry_len_for_test();

        let flag: Signal<bool> = Signal::new(false);
        let holder: Rc<RefCell<Option<Animated<f32>>>> = Rc::new(RefCell::new(None));
        let _effect_handle = {
            let rt = app.runtime_mut(a).expect("MAIN runtime");
            let flag2 = flag.clone();
            let holder2 = Rc::clone(&holder);
            rt.scope_run(move || {
                guarded_effect(move || {
                    if flag2.get() {
                        *holder2.borrow_mut() =
                            Some(animated::<f32>(0.0, ANIM_DURATION, Easing::Linear));
                    }
                })
            })
        };
        assert!(
            holder.borrow().is_none(),
            "[idle-drain] precondition: the effect's first run mints nothing"
        );

        flag.set(true);
        {
            let _clear = app.clear_color(WindowId::MAIN);
            let mut p = make_painter();
            app.draw(WindowId::MAIN, &mut p, VIEWPORT);
        }

        assert!(
            holder.borrow().is_some(),
            "[idle-drain] premise: the effect must have re-run during the idle frame and \
             minted its Animated; if None the assertion below would be vacuous"
        );

        let after_len = app
            .runtime_mut(a)
            .expect("MAIN runtime")
            .animation_registry_len_for_test();
        assert_eq!(
            after_len,
            baseline_len + 1,
            "[idle-drain] BINDING: an animated() minted inside an effect body that re-ran \
             during an IDLE frame's step-4 flush_signals must be ARMED against THIS window's \
             animation registry by the end of that tick. Runtime::tick already wraps its \
             rebuild drain AND its layout+paint passes in with_animation_scope — both \
             unconditional and both AFTER flush_signals — and with_animation_scope drains the \
             pending queue on entry, so the twin of the timer residual is already covered. \
             This re-REDs if any of those wraps becomes conditional, moves ahead of \
             flush_signals, or loses its drain."
        );

        // Behavioral half: an armed track actually advances through the
        // production per-window advance seam.
        holder
            .borrow()
            .as_ref()
            .expect("minted in the idle frame")
            .animate_to(10.0);
        app.advance_animations(ANIM_DURATION / 2);
        let v = holder
            .borrow()
            .as_ref()
            .expect("minted in the idle frame")
            .value_signal()
            .peek();
        assert!(
            v > 0.0,
            "[idle-drain] the idle-frame-minted animation must ADVANCE under \
             App::advance_animations (value is still {v})"
        );
    })
}
