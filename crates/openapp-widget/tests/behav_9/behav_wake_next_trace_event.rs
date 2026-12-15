//! §15.3 (audit finding 15B-5) — `wake::next` trace event behavioral
//! witness (AP#18 revert-replay).
//!
//! `WidgetApp::about_to_wait` computes the process-global next-wake decision
//! once per event-loop quiescence (all windows folded). Since w5-78 the
//! `wake::next` Event is emitted once per WAKING window, inside that window's
//! trace origin — in this single-window harness that is exactly ONE Event —
//! carrying the HONEST `reason` recovered from the source that won the
//! `earliest` min-fold:
//!   - an active animation (no timer)            ⇒ reason="animation", delay_ms ≈ FRAME_BUDGET,
//!   - a fired interval                           ⇒ reason="timer",     delay_ms = 0 (Soon),
//!   - a genuinely idle decision                  ⇒ NO wake::next (no window armed a wake),
//!   - a timer deadline nearer than the animation ⇒ reason="timer"      (the provenance the
//!                                                   old min-fold heuristic would mislabel
//!                                                   "animation").
//!
//! The last arm is the point of the whole change: the wake decision MIN-folds
//! the animation candidate (`now + FRAME_BUDGET`) and every timer deadline
//! into one `earliest`, which USED to destroy the animation-vs-timer
//! provenance. Threading a `WakeSource` through the fold recovers it, so a
//! timer that beats the animation candidate is labeled `timer`, not
//! `animation`.
//!
//! # AP#18 revert-replay
//!
//! RED before Changes 1-4 (no `wake::next` emit exists → zero such Events →
//! the `== 1` / non-empty assertions fail). GREEN after. Reverting the
//! `emit_wake_next(...)` calls in `WidgetApp::about_to_wait` returns this to
//! RED.
//!
//! All work runs pinned to a singleton main-thread worker so the
//! `openapp_signals::SignalRuntime` + trace-subscriber thread assertions pass
//! (the subscriber install/emit/read/drop all land on one thread). The seam
//! (`WidgetApp::new` + `runtime_mut(MAIN).scope_run(..)` + the LIVE
//! `about_to_wait`) mirrors `tests/seam_about_to_wait_nextwake_matrix.rs`.

#![forbid(unsafe_code)]

use std::thread;
use std::time::Duration;

use openapp_platform::{App, NextWake, WindowId};
use openapp_signals::SignalRuntime;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use openapp_widget::animation::{animated, set_reduce_motion_for_test, Easing};
use openapp_widget::timer::{interval, IntervalHandle};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ---------------------------------------------------------------------------
// Singleton-worker thread pin (mirrors seam_about_to_wait_nextwake_matrix.rs).
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

// ---------------------------------------------------------------------------
// Inert widget root — contributes NOTHING to the wake decision. The wake
// state is determined entirely by what each test installs (an animation, a
// timer, or nothing).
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
    WidgetApp::new(body)
}

/// Drain the process-thread-local `SignalRuntime` dirty queue so a test that
/// asserts a QUIESCENT arm is not contaminated by a stray pending write left
/// on the shared singleton-worker thread by a prior test.
fn quiesce_signals() {
    SignalRuntime::flush();
    assert!(
        !SignalRuntime::has_pending(),
        "precondition: SignalRuntime::flush() must leave has_pending() false \
         before a quiescent-arm assertion — a residual pending write would \
         mask both the Idle arm and the animation/timer reason arms."
    );
}

/// Install an `interval()` into the MAIN runtime's registry (via the
/// `scope_run` timer-scope push). The returned handle is kept alive by the
/// caller (dropping it self-evicts the entry next tick).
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
// Field extractors + the `wake::next` projection.
// ---------------------------------------------------------------------------

fn field_str(rec: &TraceRecord, key: &str) -> Option<String> {
    rec.fields.iter().find_map(|(k, v)| match v {
        OwnedFieldValue::Str(s) if k == key => Some(s.clone()),
        _ => None,
    })
}

fn field_u64(rec: &TraceRecord, key: &str) -> Option<u64> {
    rec.fields.iter().find_map(|(k, v)| match v {
        OwnedFieldValue::U64(n) if k == key => Some(*n),
        _ => None,
    })
}

/// Project every captured `wake::next` Event to `(reason, delay_ms)`. A
/// missing `reason` is a hard failure (the doc row promises it on every
/// path); a missing `delay_ms` maps to `None` (legal on the idle path).
fn wake_next_events(records: &[TraceRecord]) -> Vec<(String, Option<u64>)> {
    records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "wake::next")
        .map(|r| {
            let reason = field_str(r, "reason")
                .unwrap_or_else(|| panic!("[15B-5] wake::next must carry a str `reason`: {r:#?}"));
            (reason, field_u64(r, "delay_ms"))
        })
        .collect()
}

// ===========================================================================
// ARM 1 — an active animation (no timer) ⇒ reason="animation", delay ≈ budget.
//
// An `Animated` registered into the MAIN runtime makes the fold report the
// needs_redraw animation-leg pin — the by-hand mutation killer for
// `Runtime::needs_redraw`'s `|| self.has_active_animations()` leg. The pixel
// witnesses (e.g. behav_toast_slide_in_animates) SELF-TICK through the
// harness, so they cannot observe a dropped wake leg — this pins the DECISION
// itself: a live tween must make the window owe a redraw.
// ===========================================================================
#[test]
fn needs_redraw_is_true_while_an_animation_is_live() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();
        {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            // One real frame drains the initial-build arena dirt so the
            // baseline below is honestly quiescent.
            rt.layout(openapp_geo::Size {
                width: 200.0,
                height: 200.0,
            });
            let mut painter = openapp_paint::test_support::mock::MockPainter::new();
            rt.paint(&mut painter as &mut dyn openapp_paint::Painter);
            assert!(
                !rt.needs_redraw(),
                "baseline: a quiesced window with no tween owes no redraw \
                 (a dirty arena here would let this test pass vacuously)"
            );
        }
        let _a = {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            rt.scope_run(|| {
                let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
                a.animate_to(10.0);
                a
            })
        };
        let rt = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime registered by WidgetApp::new");
        assert!(
            rt.needs_redraw(),
            "a live Animated tween must make needs_redraw() true — the \
             has_active_animations leg is what keeps an otherwise-idle \
             window's animation frames coming"
        );
    });
}

// ===========================================================================
// animation candidate `now + FRAME_BUDGET` with source Animation. The decision
// returns `At(t)` and traces reason="animation" with delay_ms ≈ 16ms (the
// FRAME_BUDGET the candidate carries), NOT 0 and NOT absent.
// ===========================================================================
#[test]
fn wake_next_active_animation_is_reason_animation_with_frame_budget_delay() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        // Register + start an Animated<f32> into MAIN's scope.
        let _a = {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            rt.scope_run(|| {
                let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
                a.animate_to(10.0);
                a
            })
        };

        // Subscriber installed AFTER setup so only the decision's emit is
        // captured.
        let trace = TestSubscriber::install();
        let nw = app.about_to_wait();
        let events = wake_next_events(&trace.subscriber().records());

        assert!(
            matches!(nw, NextWake::At(_)),
            "[15B-5 arm 1] an active animation must return At(now+FRAME_BUDGET); got {nw:?}"
        );
        assert_eq!(
            events.len(),
            1,
            "[15B-5 arm 1] exactly one wake::next per decision; got {events:#?}"
        );
        let (reason, delay) = &events[0];
        assert_eq!(
            reason, "animation",
            "[15B-5 arm 1] an active animation (no timer) must carry \
             reason=animation; got {reason:?}"
        );
        let delay = delay.expect("[15B-5 arm 1] the animation wake must carry delay_ms");
        assert!(
            (14..=18).contains(&delay),
            "[15B-5 arm 1] delay_ms must be ≈ FRAME_BUDGET (~16ms); got {delay}. A \
             0 would mean it mis-routed through Soon; a much larger value means \
             the FRAME_BUDGET candidate was not the chosen wake."
        );

        drop(_a);
    });
}

// ===========================================================================
// ARM 2 — a fired interval ⇒ reason="timer", delay_ms = 0 (the Soon route).
//
// A just-fired timer routes through the `any_fired` → Soon arm. That path
// traces reason="timer" with delay_ms=0 (an imminent Soon). `about_to_wait`
// samples `Instant::now()` internally, so we spin the LIVE decision (draining
// the subscriber before each call) until it fires, then inspect ONLY the
// firing call's events.
// ===========================================================================
#[test]
fn wake_next_fired_timer_is_reason_timer_delay_zero() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        // Tiny period so it comes due within a couple of spin iterations.
        let _h = install_interval(&mut app, Duration::from_millis(1), || {});
        quiesce_signals();

        let mut trace = TestSubscriber::install();

        const MAX_ITERS: u32 = 200;
        let mut fire_events: Option<Vec<(String, Option<u64>)>> = None;
        for _ in 0..MAX_ITERS {
            // Drain setup/pre-fire events so, on the firing pass, `records()`
            // holds only that one decision's emit.
            let _ = trace.subscriber_mut().drain();
            let nw = app.about_to_wait();
            if matches!(nw, NextWake::Soon) {
                fire_events = Some(wake_next_events(&trace.subscriber().records()));
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }

        let events = fire_events.expect(
            "[15B-5 arm 2] a tiny-period interval never drove about_to_wait to \
             Soon within 200 polls (~400ms) — it never fired, or the fire did \
             not route through the any_fired → Soon arm.",
        );
        assert_eq!(
            events.len(),
            1,
            "[15B-5 arm 2] the firing decision emits exactly one wake::next; got {events:#?}"
        );
        let (reason, delay) = &events[0];
        assert_eq!(
            reason, "timer",
            "[15B-5 arm 2] a fired interval must carry reason=timer; got {reason:?}"
        );
        assert_eq!(
            *delay,
            Some(0),
            "[15B-5 arm 2] a fired interval routes through Soon → delay_ms=0 \
             (imminent), NOT absent and NOT a future delay; got {delay:?}"
        );

        drop(_h);
    });
}

// ===========================================================================
// ARM 3 — a genuinely idle decision ⇒ NO wake::next.
//
// No animation, no timer, nothing pending: about_to_wait falls all the way to
// Idle. RE-POINTED (w5-78, ruled): `wake::next` records that a WINDOW's need
// armed a wake, emitted once per waking window in that window's trace origin;
// an idle decision armed nothing, so it emits nothing — every wake record has
// a window origin. (In a two-window app an idle record per decision was the
// inspector's own activity leaking into the inspected ring.)
// ===========================================================================
#[test]
fn wake_next_idle_is_reason_idle_with_no_delay() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        let trace = TestSubscriber::install();
        let nw = app.about_to_wait();
        let events = wake_next_events(&trace.subscriber().records());

        assert!(
            matches!(nw, NextWake::Idle),
            "[15B-5 arm 3] a quiescent app (no animation/timer/pending) must \
             return Idle; got {nw:?}"
        );
        assert!(
            events.is_empty(),
            "[15B-5 arm 3 / w5-78] a genuinely idle decision armed no window's wake, \
             so it emits NO wake::next (a wake record always has a window origin); \
             got {events:#?}"
        );
    });
}

// ===========================================================================
// ARM 4 (the provenance witness) — a timer deadline SOONER than the animation
// candidate ⇒ reason="timer", NOT "animation".
//
// This is the exact case the OLD `Option<Instant>` min-fold destroyed: with an
// active animation (~16.7ms candidate) AND a timer armed at ~8ms, the fold
// picks 8ms — but the source of that winning deadline is the TIMER. Threading
// `WakeSource` through the fold recovers it. A heuristic that labeled the
// reason from "is anything animating?" would mislabel this "animation".
//
// Robust to the tiny chance the 8ms timer comes due on this pass: whether it
// surfaces as `At(future)` (reason=timer, delay≈8) or fires to `Soon`
// (reason=timer, delay=0), the SOURCE is Timer either way — so we assert on
// reason + a sub-budget delay, not on the return variant.
// ===========================================================================
#[test]
fn wake_next_timer_sooner_than_animation_is_labeled_timer_not_animation() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut app = fresh_app();
        quiesce_signals();

        // Animation candidate ~16.7ms.
        let _a = {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            rt.scope_run(|| {
                let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
                a.animate_to(10.0);
                a
            })
        };
        // Timer armed NEARER than FRAME_BUDGET (8ms < ~16.7ms) — installed last
        // to minimize elapsed time before the decision.
        let _near = install_interval(&mut app, Duration::from_millis(8), || {});

        let trace = TestSubscriber::install();
        let nw = app.about_to_wait();
        let events = wake_next_events(&trace.subscriber().records());

        assert_eq!(
            events.len(),
            1,
            "[15B-5 arm 4] exactly one wake::next per decision; got {events:#?}"
        );
        let (reason, delay) = &events[0];
        assert_eq!(
            reason, "timer",
            "[15B-5 arm 4] a timer deadline SOONER than the animation candidate \
             must carry reason=timer — the provenance the old Option<Instant> \
             min-fold destroyed (it would have mislabeled this 'animation'). \
             nw={nw:?}, got {reason:?}"
        );
        let delay = delay.expect("[15B-5 arm 4] the timer wake must carry delay_ms");
        assert!(
            delay <= 10,
            "[15B-5 arm 4] the ~8ms timer delay must be < FRAME_BUDGET (~16ms), \
             proving the timer candidate (not the animation) won the fold; got {delay}"
        );

        drop((_a, _near));
    });
}
