//! **fix61 / SCROLLBAR-WAKE (bug #10) — the overlay scrollbar autohide
//! deadline must SCHEDULE A WAKE so the scrollbar actually hides after 2s
//! of inactivity, instead of lingering until the next unrelated repaint.**
//!
//! ## The bug
//!
//! `ScrollArea::rearm_scrollbar` (scroll.rs) sets
//! `scrollbar_visible_until = now + 2s` and the paint body's visibility gate
//! reads it (`deadline > Instant::now()`), so the overlay shows for 2s after
//! the last scroll input. But NOTHING registers a wall-clock wake at that 2s
//! deadline: `WidgetApp::about_to_wait` (app.rs) folds only the animation +
//! interval/timer deadlines into its `NextWake` accumulator. With no other
//! dirty work, the event loop parks `Idle` after the last scroll and never
//! wakes at the deadline — so the scrollbar stays painted indefinitely until
//! some other event happens to drive a repaint.
//!
//! ## What this pins (band-aid-immune, tested to the hilt)
//!
//! The fix arms a per-ScrollArea autohide timer (registered against the
//! window runtime's `TimerRegistry` through the dispatch/scope timer-scope
//! push) when `rearm_scrollbar` runs. The timer:
//!   - folds its `now + 2s` deadline into `about_to_wait` (so the loop wakes
//!     AT the deadline, not Idle), AND
//!   - on fire, definitively hides the overlay (sets the visibility signal to
//!     `None`) and self-disables (so it does not perpetually re-fire / wake).
//!
//! Arms:
//!   - **W-1 (wake scheduled at the deadline):** after a Scroll event
//!     dispatched in the MAIN runtime scope, `WidgetApp::about_to_wait`
//!     returns `NextWake::At(deadline)` with `deadline ≈ now + 2s` — NOT
//!     `Idle`/`Soon`. At HEAD it returns `Idle` (no fold) → RED.
//!   - **W-2 (the deadline fires and the overlay then hides):** a
//!     deterministic past-deadline `advance_intervals_at(now + 2s + slack)`
//!     FIRES (`(true, Some(_))`), and a subsequent paint shows ZERO overlay
//!     rrects — the scrollbar is gone. At HEAD nothing is armed so the tick
//!     fires nothing and the overlay keeps painting → RED.
//!   - **W-3 EDGE (re-scroll before the deadline RE-ARMS it):** a second
//!     Scroll pushes the wake deadline strictly LATER than the first, and a
//!     tick at the FIRST deadline does NOT yet hide the overlay (still
//!     visible) — the re-arm moved the deadline out.
//!   - **W-4 EDGE (multiple ScrollAreas — earliest deadline wins):** two
//!     scroll areas in two runtimes, re-armed a measurable interval apart;
//!     `about_to_wait` folds the EARLIER of the two deadlines (min-fold across
//!     runtimes), never the later one.
//!   - **W-5 EDGE (idempotent re-arm + no perpetual wake):** after the timer
//!     fires once (overlay hidden + self-disabled), a quiescent
//!     `about_to_wait` returns `Idle` (the autohide timer does NOT keep waking
//!     the loop every 2s), and a later scroll RE-ARMS cleanly (a fresh
//!     `At(deadline)`).
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `rearm_scrollbar` timer-arm leaves NO interval registered:
//! W-1 re-RED (`about_to_wait` falls to `Idle`), W-2 re-RED (the tick fires
//! nothing and the overlay keeps painting), W-3/W-4/W-5 re-RED (no deadline to
//! re-arm / fold / fire). Do NOT weaken, ignore, invert, or delete any
//! witness to pass.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp_geo::Size;
use openapp_paint::{Color, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::{App, NextWake, WindowConfig, WindowId};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget, WidgetApp};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const AUTOHIDE: Duration = Duration::from_secs(2);

// ─── Recording painter — counts fill_rrect (overlay) calls ──────────────

struct CountRecorder {
    rrects: usize,
}
impl CountRecorder {
    fn new() -> Self {
        Self { rrects: 0 }
    }
}
impl openapp_paint::PainterSealForTest for CountRecorder {}
impl Painter for CountRecorder {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
        self.rrects += 1;
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &openapp_paint::Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// Content 1000 > viewport 100 ⇒ vertical overflow ⇒ the overlay shows.
struct TallChild;
impl Renderable for TallChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}
impl Widget for TallChild {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height: 1000.0,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TallChild"
    }
}

// Inert root so the WidgetApp wake decision is determined ONLY by the
// scrollbar autohide timer we arm (no body dirty / animation).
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

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 100.0,
};

/// Mount a ScrollArea over `TallChild` (content 1000 > viewport 100, so the
/// bar's per-axis overflow gate passes) as `rt`'s root — SCOPED, so the
/// declared bar's autohide interval (its mount flash, re-anchored by every
/// re-arm) lives in `rt`'s timer registry, the one the wake assertions read,
/// exactly as a window mounts its content — then lay it out and paint it once
/// so the window owes no frame.
///
/// w5-14c — the bar is the declared viewport's (the runtime paints it and owns
/// its autohide), and a declaration exists only for a mounted node, so the
/// fixture mounts the area in the timer runtime.
fn mount_in(rt: &mut Runtime) -> ScrollController {
    let controller = ScrollController::new();
    let area = rt.scope_run(|| scroll_area(TallChild).with_controller(controller.clone()));
    let (id, _) = rt.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    rt.set_root(id);
    rt.layout(VIEWPORT);
    let mut painter = CountRecorder::new();
    rt.paint(&mut painter);
    controller
}

// Draw the frame `window` owes (the mounted area; a bar that just showed or
// hid repaints its strip) through the app, as the live loop does before it
// next waits.
// w6-06b5: the per-window paint stage is explicit at its consumers.

/// Record `rt`'s WHOLE frame and return the fill_rrect count. The bar's
/// visibility is gated by BOTH the per-axis overflow AND the autohide window.
/// This is the band-aid-immune observable for "the scrollbar is / isn't
/// showing."
fn overlay_rrects(rt: &mut Runtime) -> usize {
    let mut painter = CountRecorder::new();
    rt.mark_window_paint_dirty_for_test();
    rt.paint(&mut painter);
    painter.rrects
}

/// **w5-14a — one user wheel over the area.** The wheel is the runtime's
/// declared-viewport step, which bumps the controller's `user_scroll` and
/// (w5-81) `scroll_activity` generations (`conf_w514a` pins that step on the
/// real dispatcher); the declared bar's activity watch re-arms it. Here the step is a zero-delta
/// wheel (consumed, a user scroll, the content does not move), taken INSIDE
/// `runtime`'s timer scope as the dispatcher runs it, then flushed so the
/// watch runs.
fn user_wheel_in_scope(runtime: &Runtime, controller: &ScrollController) {
    runtime.scope_run(|| {
        controller.note_user_scroll();
    });
    openapp_signals::SignalRuntime::flush();
}

// ===========================================================================
// W-1 — after a scroll, about_to_wait schedules a wake AT the ~2s deadline.
//
// RED at HEAD: nothing registers a wake for the scrollbar deadline, so
// about_to_wait falls through to Idle. The fix arms an autohide timer in the
// MAIN runtime whose now+2s deadline folds into the NextWake accumulator.
// ===========================================================================
#[test]
fn w1_scroll_schedules_wake_at_autohide_deadline() {
    on_main(|| {
        let body = || WidgetApp::root(InertBody);
        let mut app = WidgetApp::new(body);
        openapp_signals::SignalRuntime::flush();

        // The area mounted (scoped) as MAIN's root; its mount flash's wake is
        // re-anchored by the scroll re-arm below (the same interval).
        let area = mount_in(app.runtime_mut(WindowId::MAIN).expect("MAIN runtime"));
        {
            let mut painter = CountRecorder::new();
            app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
        }

        // Dispatch the scroll inside the MAIN runtime scope so the autohide
        // timer registers against MAIN's TimerRegistry.
        let t_before = {
            let rt = app.runtime(WindowId::MAIN).expect("MAIN runtime");
            let t = Instant::now();
            user_wheel_in_scope(rt, &area);
            t
        };

        let nw = app.about_to_wait();
        let t_after = Instant::now();

        match nw {
            NextWake::At(deadline) => {
                let lower = t_before + AUTOHIDE - Duration::from_millis(50);
                let upper = t_after + AUTOHIDE + Duration::from_millis(50);
                assert!(
                    deadline >= lower && deadline <= upper,
                    "[W-1] after a scroll, about_to_wait must schedule a wake \
                     at the autohide deadline (~now+2s); got At({deadline:?}), \
                     expected within [{lower:?}, {upper:?}]."
                );
            }
            other => panic!(
                "[W-1] after a scroll the overlay autohide deadline must \
                 SCHEDULE A WAKE — about_to_wait must return \
                 NextWake::At(now+2s), NOT {other:?}. At HEAD nothing folds \
                 the scrollbar deadline, so the loop parks Idle and the \
                 scrollbar never hides until an unrelated repaint."
            ),
        }
    });
}

// ===========================================================================
// W-2 — the deadline FIRES (deterministic) and the overlay then HIDES.
//
// A scroll arms the timer; a past-deadline advance_intervals_at fires it
// (the action sets the visibility signal to None); the next paint shows ZERO
// overlay rrects. RED at HEAD: no timer ⇒ the tick fires nothing ⇒ the
// overlay keeps painting forever (gate still reads `deadline > now`).
// ===========================================================================
#[test]
fn w2_deadline_fires_and_overlay_hides() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        openapp_signals::SignalRuntime::flush();

        let area = mount_in(&mut runtime);

        // Precondition: within the autohide window the overlay paints.
        let before = overlay_rrects(&mut runtime);
        assert!(
            before >= 1,
            "[W-2] precondition: the overlay must be visible right after \
             build (content 1000 > viewport 100). Saw {before} rrects."
        );

        let t0 = Instant::now();
        user_wheel_in_scope(&runtime, &area);

        // The scroll armed a now+2s autohide timer. Negative-control: a tick
        // BEFORE the deadline must NOT fire it (deadline still in the future).
        let pre = runtime.advance_intervals_at(t0 + Duration::from_millis(10));
        assert!(
            matches!(pre, (false, None)) || matches!(pre, (false, Some(_))),
            "[W-2] a tick BEFORE the autohide deadline must NOT fire the \
             autohide timer; got {pre:?}."
        );
        let still_visible = overlay_rrects(&mut runtime);
        assert!(
            still_visible >= 1,
            "[W-2] before the deadline the overlay must still paint. Saw \
             {still_visible} rrects."
        );

        // A PAST-deadline tick must FIRE the autohide timer.
        let past = t0 + AUTOHIDE + Duration::from_millis(500);
        let fired = runtime.advance_intervals_at(past);
        openapp_signals::SignalRuntime::flush();
        match fired {
            (true, _) => {}
            other => panic!(
                "[W-2] a tick PAST the autohide deadline must FIRE the \
                 autohide timer → (true, _); got {other:?}. At HEAD no timer \
                 is armed so nothing fires and the scrollbar never hides."
            ),
        }

        // After firing, the overlay must be GONE — the autohide elapsed.
        let after = overlay_rrects(&mut runtime);
        assert_eq!(
            after, 0,
            "[W-2] after the autohide deadline fires the overlay must hide — \
             ZERO track/thumb rrects. Saw {after}. The fire must definitively \
             clear the visibility window."
        );

        let _ = &mut runtime;
    });
}

// ===========================================================================
// W-3 EDGE — a re-scroll BEFORE the deadline RE-ARMS the wake later.
//
// Scroll at t0 (deadline ~t0+2s). After a measurable gap, scroll again at t1
// (deadline ~t1+2s, strictly later). about_to_wait's deadline must move OUT
// to ~t1+2s, AND a tick at the FIRST deadline (t0+2s) must NOT yet fire / hide
// the overlay (the re-arm pushed it forward).
// ===========================================================================
#[test]
fn w3_rescroll_rearms_deadline_later() {
    on_main(|| {
        let body = || WidgetApp::root(InertBody);
        let mut app = WidgetApp::new(body);
        openapp_signals::SignalRuntime::flush();

        let area = mount_in(app.runtime_mut(WindowId::MAIN).expect("MAIN runtime"));

        {
            let mut painter = CountRecorder::new();
            app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
        }

        let rt = app.runtime(WindowId::MAIN).expect("MAIN runtime");

        let t0 = Instant::now();
        user_wheel_in_scope(rt, &area);
        let first = match app.about_to_wait() {
            NextWake::At(d) => d,
            other => panic!("[W-3] first scroll must arm a wake; got {other:?}"),
        };

        // A measurable gap so the second deadline is unambiguously later.
        std::thread::sleep(Duration::from_millis(30));

        let rt = app.runtime(WindowId::MAIN).expect("MAIN runtime");
        user_wheel_in_scope(rt, &area);
        let second = match app.about_to_wait() {
            NextWake::At(d) => d,
            other => panic!("[W-3] re-scroll must re-arm a wake; got {other:?}"),
        };

        assert!(
            second > first + Duration::from_millis(15),
            "[W-3] a re-scroll must RE-ARM the autohide deadline strictly \
             LATER. first={first:?} second={second:?} (the gap was ~30ms; the \
             second deadline must be measurably past the first)."
        );

        // A tick at the FIRST (now-stale) deadline must NOT hide the overlay:
        // the re-arm moved the live deadline out to `second`.
        let rt = app.runtime(WindowId::MAIN).expect("MAIN runtime");
        let _ = rt.advance_intervals_at(t0 + AUTOHIDE + Duration::from_millis(5));
        openapp_signals::SignalRuntime::flush();
        let visible = overlay_rrects(app.runtime_mut(WindowId::MAIN).expect("MAIN runtime"));
        assert!(
            visible >= 1,
            "[W-3] a tick at the FIRST (re-armed-away) deadline must NOT hide \
             the overlay — the re-scroll pushed the live deadline to {second:?}. \
             Saw {visible} rrects (expected ≥1, still visible)."
        );
    });
}

// ===========================================================================
// W-4 EDGE — two ScrollAreas (two runtimes): the EARLIEST deadline wins.
//
// Re-arm area A first, sleep, then area B. about_to_wait min-folds across
// runtimes: the wake must land at A's (earlier) deadline, not B's (later).
// ===========================================================================
#[test]
fn w4_multiple_scroll_areas_earliest_deadline_wins() {
    on_main(|| {
        let body = || WidgetApp::root(InertBody);
        let mut app = WidgetApp::new(body);
        openapp_signals::SignalRuntime::flush();

        let w2 = app.create_window(WindowConfig::default());

        let area_a = mount_in(app.runtime_mut(WindowId::MAIN).expect("MAIN runtime"));

        {
            let mut painter = CountRecorder::new();
            app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
        }
        let area_b = mount_in(app.runtime_mut(w2).expect("second runtime"));
        {
            let mut painter = CountRecorder::new();
            app.draw(w2, &mut painter, VIEWPORT);
        }

        // Re-arm A in MAIN first (earlier deadline).
        let t_a = Instant::now();
        {
            let rt = app.runtime(WindowId::MAIN).expect("MAIN runtime");
            user_wheel_in_scope(rt, &area_a);
        }

        // Gap, then re-arm B in the second window (later deadline).
        std::thread::sleep(Duration::from_millis(40));
        {
            let rt = app.runtime(w2).expect("second runtime");
            user_wheel_in_scope(rt, &area_b);
        }

        let nw = app.about_to_wait();
        match nw {
            NextWake::At(d) => {
                // A's deadline ≈ t_a + 2s; B's ≈ t_a + 40ms + 2s. The min-fold
                // must land within ~A's deadline, well before B's.
                let a_upper = t_a + AUTOHIDE + Duration::from_millis(25);
                assert!(
                    d <= a_upper,
                    "[W-4] with two scroll areas re-armed ~40ms apart, the wake \
                     must fold to the EARLIER (A's, ~t_a+2s) deadline, not B's \
                     (~t_a+40ms+2s). Got At({d:?}); expected ≤ {a_upper:?}."
                );
            }
            other => panic!(
                "[W-4] two re-armed scroll areas across runtimes must schedule \
                 a wake at the min deadline; got {other:?}."
            ),
        }
    });
}

// ===========================================================================
// W-5 EDGE — after firing once, the autohide timer does NOT perpetually wake;
//            a later scroll RE-ARMS cleanly.
//
// Arm, fire past the deadline (overlay hides + timer self-disables), then a
// QUIESCENT about_to_wait must return Idle (no perpetual 2s wake). A fresh
// scroll then re-arms a new At(deadline).
// ===========================================================================
#[test]
fn w5_fire_then_idle_then_rearm() {
    on_main(|| {
        let body = || WidgetApp::root(InertBody);
        let mut app = WidgetApp::new(body);
        openapp_signals::SignalRuntime::flush();

        let area = mount_in(app.runtime_mut(WindowId::MAIN).expect("MAIN runtime"));

        {
            let mut painter = CountRecorder::new();
            app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
        }

        let t0 = Instant::now();
        {
            let rt = app.runtime(WindowId::MAIN).expect("MAIN runtime");
            user_wheel_in_scope(rt, &area);
        }

        // Fire the autohide deterministically (past the deadline) so the timer
        // self-disables.
        {
            let rt = app.runtime(WindowId::MAIN).expect("MAIN runtime");
            let fired = rt.advance_intervals_at(t0 + AUTOHIDE + Duration::from_millis(500));
            assert!(
                matches!(fired, (true, _)),
                "[W-5] the autohide must fire past its deadline; got {fired:?}."
            );
        }
        openapp_signals::SignalRuntime::flush();

        // w5-14c — the hide owes exactly its strip's repaint (P3): the loop
        // answers Soon for that one frame and paints it.
        openapp_signals::SignalRuntime::flush();
        let owed = app.about_to_wait();
        assert!(
            matches!(owed, NextWake::Soon),
            "[W-5] the hide must owe its strip's repaint (Soon); got {owed:?}."
        );
        // Runtime::paint drains newly queued strip damage before its actual
        // frame; observing the hidden pixels consumes the owed work.
        // Overlay is now hidden.
        let hidden = overlay_rrects(app.runtime_mut(WindowId::MAIN).expect("MAIN runtime"));
        assert_eq!(
            hidden, 0,
            "[W-5] after firing the overlay must be hidden (0 rrects); saw {hidden}."
        );

        {
            let mut painter = CountRecorder::new();
            app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
        }

        // QUIESCENT: the disabled autohide timer must NOT keep waking the loop.
        openapp_signals::SignalRuntime::flush();
        let nw = app.about_to_wait();
        assert!(
            matches!(nw, NextWake::Idle),
            "[W-5] after the autohide fired+self-disabled, a quiescent \
             about_to_wait must be EXACTLY Idle — the autohide timer must NOT \
             perpetually re-fire/wake the loop every 2s. Got {nw:?}."
        );

        // A NEW scroll must RE-ARM a fresh wake.
        let t1 = Instant::now();
        {
            let rt = app.runtime(WindowId::MAIN).expect("MAIN runtime");
            user_wheel_in_scope(rt, &area);
        }
        // w5-14c — the re-arm SHOWED the hidden bar, which owes its strip's
        // repaint: the live loop paints that frame, then waits.
        let _ = app.about_to_wait();
        {
            let mut painter = CountRecorder::new();
            app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
        }
        let nw2 = app.about_to_wait();
        let t_after = Instant::now();
        match nw2 {
            NextWake::At(d) => {
                let lower = t1 + AUTOHIDE - Duration::from_millis(50);
                let upper = t_after + AUTOHIDE + Duration::from_millis(50);
                assert!(
                    d >= lower && d <= upper,
                    "[W-5] a scroll AFTER the autohide self-disabled must \
                     RE-ARM a fresh wake at ~now+2s; got At({d:?}), expected \
                     within [{lower:?}, {upper:?}]."
                );
            }
            other => panic!(
                "[W-5] a scroll after self-disable must re-arm the autohide \
                 wake; got {other:?}."
            ),
        }
    });
}
