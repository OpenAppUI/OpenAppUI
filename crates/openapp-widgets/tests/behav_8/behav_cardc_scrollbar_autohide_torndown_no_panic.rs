//! **CARD C / ZOMBIE-WIDGET (scrollbar autohide resource-lifetime) — the
//! overlay-scrollbar autohide interval must NOT fire `visible_until.set(None)`
//! against a torn-down `ScrollArea`'s already-disposed reactive scope.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE BUG THIS GATES (deferred-removal ZOMBIE crash family, resource-lifetime)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! A `ScrollArea`'s autohide state (`openapp_widget::ScrollbarAutohide`) carries
//! a `visible_until: Signal<Option<Instant>>` minted with a PLAIN `Signal::new`
//! at construction — so its backing cell is owned by whatever reactive scope was
//! active when the area was built. Built bare inside a `dynamic`/`show` child
//! scope, that cell is owned by the TRANSIENT per-build scope.
//!
//! On a key flip the `dynamic` node DISPOSES that child scope synchronously this
//! tick (`reactive.rs` step 5), but the old `ScrollArea` survives one more frame
//! in the arena (deferred removal — its `remove_widget_now` teardown runs at the
//! TOP of the NEXT frame). During that zombie frame the area still owns a LIVE
//! autohide `IntervalHandle` registered in the window's `TimerRegistry`. If the
//! wall-clock reaches the armed deadline in that window, the interval action
//! fires and calls `visible_until.set(None)` on the now-disposed scope:
//!
//! ```text
//! openapp-signals: Signal::set touched a signal whose owning reactive scope
//!   was already torn down …
//! ```
//!
//! The sibling `ScrollController` was already hardened (its cells are
//! `SharedDisposableSignal`, widget-owned) — but `autohide.visible_until` was
//! left plain, and its TIMER was left free to fire post-teardown.
//!
//! THE FIX (Card C): make the autohide interval SELF-CANCEL synchronously at the
//! owning scope's Drop (mirroring `debounce`'s scope-swept one-shot
//! cancellation), so on scope teardown the interval is unregistered and can
//! never fire against the dead `visible_until` cell.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS BATTERY ASSERTS (band-aid-immune: crash-or-not + a POSITIVE guard)
//!
//! 1. `torn_down_scrollarea_autohide_does_not_panic_and_swap_completes` — the
//!    exact repro. A BARE `scroll_area` inside a `dynamic`: scroll it (arms the
//!    autohide deadline in the transient-scope `visible_until`), flip the key
//!    (disposes that scope; the old area is a live zombie), then advance the
//!    synthetic clock PAST the deadline and pump the interval fold BEFORE the
//!    next frame drains the zombie. At HEAD the fire panics inside
//!    `advance_intervals`. Post-fix: no panic, AND the freshly-built arm's
//!    `ScrollArea` is live + its `scroll_offset()` readable (the positive
//!    post-condition — a fix that merely skipped the frame would fail this).
//!
//! 2. `live_scrollarea_autohide_still_hides_after_deadline` — the POSITIVE guard
//!    that the fix does NOT regress live autohide. A LIVE `scroll_area` (never
//!    torn down): scroll → overlay paints (≥1 rrect); a past-deadline
//!    `advance_intervals_at` FIRES the autohide (its `visible_until.set(None)`
//!    succeeds on the LIVE scope) → the overlay is GONE (0 rrects). A fix that
//!    "self-cancels" too eagerly (killing the timer on a live area) would fail
//!    THIS arm; test (1) fails a fix that does nothing. No single trivial change
//!    greens both.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  AP#18 revert-replay: reverting ONLY the production self-cancel restores the
//!  free-firing interval → test (1) re-panics inside `advance_intervals` for the
//!  disposed-scope `Signal::set`. Do NOT delete / `#[ignore]` / weaken either arm.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::{Color, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{dynamic, PaintCtx, Renderable, Runtime, UiEvent, Widget, WidgetApp};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const AUTOHIDE: Duration = Duration::from_secs(2);

// ── Recording painter — counts fill_rrect (overlay track/thumb) calls ──────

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

// Content 4000 > viewport ⇒ vertical overflow ⇒ the overlay shows + scroll
// re-arms the autohide timer.
const LEAF_SIZE: Size = Size {
    width: 200.0,
    height: 4000.0,
};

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
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "TallChild"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(LEAF_SIZE))
    }
}

fn scroll_event_at(pos: Point) -> UiEvent {
    UiEvent::Scroll {
        phase: openapp_platform::ScrollPhase::Moved,
        pos,
        delta_x: 0.0,
        delta_y: 40.0,
        modifiers: Default::default(),
    }
}

// ═════════════════════════════════════════════════════════════════════════════
//  (2) LIVE POSITIVE GUARD — detached area; autohide still fires + hides.
//      (Kept close to the fix61 W-2 mechanism so it exercises the REAL fire
//       path where `visible_until.set(None)` must SUCCEED on a live scope.)
// ═════════════════════════════════════════════════════════════════════════════

const VP: Size = Size {
    width: 200.0,
    height: 100.0,
};

/// w5-14c — the bar is the declared viewport's (the runtime paints it and
/// owns its autohide), and a declaration exists only for a mounted node: the
/// area is mounted — scoped, so its autohide interval lives in THIS runtime's
/// timer registry — as `rt`'s root, laid out at `VP` and painted once.
fn mount_in(rt: &mut Runtime) -> ScrollController {
    let controller = ScrollController::new();
    let area = rt.scope_run(|| scroll_area(TallChild).with_controller(controller.clone()));
    let (id, _) = rt.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    rt.set_root(id);
    rt.layout(VP);
    let mut painter = CountRecorder::new();
    rt.paint(&mut painter);
    controller
}

/// The fill_rrect count of `rt`'s WHOLE frame (the runtime paints the bar).
fn overlay_rrects(rt: &mut Runtime) -> usize {
    let mut painter = CountRecorder::new();
    rt.mark_window_paint_dirty_for_test();
    rt.paint(&mut painter);
    painter.rrects
}

/// **w5-14a — one user wheel over the area.** The wheel is the runtime's
/// declared-viewport step: it moves the controller and bumps its
/// `user_scroll` generation (`conf_w514a` pins that step on the real
/// dispatcher); the declared bar's user-scroll watch re-arms it. Run inside
/// `runtime`'s scope (as the dispatcher runs it), then flushed.
fn user_wheel_in_scope(runtime: &Runtime, controller: &ScrollController) {
    runtime.scope_run(|| {
        controller
            .scroll_by(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 40.0));
        controller.note_user_scroll();
    });
    openapp_signals::SignalRuntime::flush();
}

#[test]
fn live_scrollarea_autohide_still_hides_after_deadline() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        openapp_signals::SignalRuntime::flush();

        let area = mount_in(&mut runtime);

        // Precondition: within the autohide window the overlay paints.
        let before = overlay_rrects(&mut runtime);
        assert!(
            before >= 1,
            "[live] precondition: the overlay must be visible right after a fresh \
             build (content overflow). Saw {before} rrects."
        );

        let t0 = Instant::now();
        user_wheel_in_scope(&runtime, &area);

        // A PAST-deadline tick must FIRE the autohide — and the fire's
        // `visible_until.set(None)` must SUCCEED on this LIVE scope.
        let past = t0 + AUTOHIDE + Duration::from_millis(500);
        let fired = runtime.advance_intervals_at(past);
        openapp_signals::SignalRuntime::flush();
        assert!(
            matches!(fired, (true, _)),
            "[live] a tick PAST the autohide deadline must FIRE the autohide \
             timer → (true, _); got {fired:?}."
        );

        let after = overlay_rrects(&mut runtime);
        assert_eq!(
            after, 0,
            "[live] after the autohide deadline fires, a LIVE ScrollArea must \
             still hide its overlay — ZERO rrects. Saw {after}. (A fix that \
             cancels the timer on a live area would leave the overlay stuck \
             visible / never fire.)"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  (1) CORE FIX WITNESS — torn-down area's autohide must not panic.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn torn_down_scrollarea_autohide_does_not_panic_and_swap_completes() {
    let offset_after = on_main(|| {
        openapp_widget::build_arena::paint_build(|| {
            let key = Signal::new(0i32);
            let app = WidgetApp::new({
                let key = key.clone();
                move || {
                    WidgetApp::root(dynamic(
                        key.clone(),
                        (),
                        move |_k: &i32, _| -> Box<dyn Widget> {
                            // BARE scroll_area (default widget-owned controller) — its
                            // autohide `visible_until` cell is minted inside THIS
                            // transient dynamic child scope.
                            Box::new(scroll_area(TallChild))
                        },
                    ))
                }
            });
            let mut harness = {
                let __w606_mount_app = app;
                let __w606_mount_size = DEFAULT_SIZE;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };

            // Arm the autohide deadline in the (still-live) child scope: a real
            // wheel over the mounted area, through the dispatcher (w5-14a: the
            // runtime drives its declared viewport; its user-scroll watch
            // re-arms the bar).
            {
                let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
                let sa = rt
                    .find(openapp_platform::query::Query::type_name("ScrollArea"))
                    .into_iter()
                    .next()
                    .expect("a ScrollArea must be mounted under the dynamic");
                let r = harness.widget_bounds(sa).expect("the area's bounds");
                let centre = Point::new(
                    r.origin.x + r.size.width * 0.5,
                    r.origin.y + r.size.height * 0.5,
                );
                let _ = harness.dispatch_event(&scroll_event_at(centre));
            }

            // Flip the key → the dynamic disposes the OLD child scope (which
            // owns `visible_until`) THIS tick, and the old ScrollArea becomes a
            // zombie still holding its live autohide IntervalHandle. Exactly ONE
            // tick so the zombie is NOT yet drained (removal runs at the TOP of
            // the NEXT frame).
            key.set(1);
            harness.tick();

            // Advance the synthetic clock PAST the ~2s deadline and pump the
            // interval fold BEFORE the next frame's drain. At HEAD the zombie's
            // autohide interval fires `visible_until.set(None)` on the disposed
            // scope → PANIC inside `advance_intervals`. Post-fix: the interval
            // self-cancelled at scope Drop → nothing fires → no panic.
            let _ = harness.advance(AUTOHIDE + Duration::from_secs(1));

            // Positive post-condition: the new arm's ScrollArea is live and its
            // offset is readable (the swap completed; the frame progressed).
            {
                let __w606_frame_count: u64 = 2;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let sa = rt
                .find(openapp_platform::query::Query::type_name("ScrollArea"))
                .into_iter()
                .next()
                .expect("post-swap: the new arm's ScrollArea must be mounted");
            rt.published_child_scroll_for_test(sa)
        })
    });

    let off = offset_after.expect(
        "post-swap: the new arm's ScrollArea must be live in the arena and its \
         scroll_offset() readable (the fix keeps the autohide timer from firing \
         against the torn-down scope, and the swap completes cleanly).",
    );
    assert!(
        off.x.abs() < 0.01 && off.y.abs() < 0.01,
        "a freshly-built bare scroll_area starts at offset (0,0) after a dynamic \
         key flip (transient state is reset by design). Got {off:?}."
    );
}
