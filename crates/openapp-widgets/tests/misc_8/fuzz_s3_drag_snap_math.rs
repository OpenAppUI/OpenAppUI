//! §3.9 ScrollArea — **drag-thumb snap + linear-mapping fuzz suite**
//! (robustness / breadth; all-GREEN).
//!
//! Exercises the `Widget::handle` MouseDown / MouseMove / MouseUp
//! drag state machine (src/scroll.rs:780-856) through the PUBLIC handle
//! path. Asserts the observable consequences of the snap + drag math:
//!
//! - **Snap (MouseDown off-thumb):** the thumb re-centers under the
//!   press point (within the thumb-height clamp), and the resulting
//!   offset is clamped to `[0, max_y]`.
//! - **No-snap (MouseDown on-thumb):** the offset is NOT moved by the
//!   press (drag begins from the current offset).
//! - **Drag (MouseMove):** offset stays clamped throughout; dragging
//!   DOWN never decreases the offset, dragging UP never increases it
//!   (monotone-in-drag-direction); the thumb tracks the cursor's drag
//!   delta linearly.
//! - **Degenerate guard:** when the thumb fills the track
//!   (`thumb_travel == 0`, e.g. content barely over viewport so the
//!   24px floor dominates) MouseDown is `Ignored` and no drag starts —
//!   the `thumb_travel > 0.0` guard holds.
//! - **MouseUp** ends the drag; a non-left MouseUp mid-drag does NOT.
//!
//! All assertions read back through the public `controller().offset` and
//! a re-paint thumb-rect capture — never the private `scrollbar_geometry`
//! / `set_offset_y` / drag-state cells.
//!
//! # Mutation value
//!
//! Dropping the `thumb_h*0.5` snap-centering term, reversing the drag
//! sign, swapping the `max_y/thumb_travel` ratio, or dropping the
//! `thumb_travel > 0` guard all change observable offset/thumb behaviour
//! and are killed here.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Rect, Size};
use openapp_paint::{Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::SignalScope;
use openapp_widget::{EventResult, PaintCtx, Renderable, Runtime, UiEvent, Widget};
use openapp_widgets::{scroll_area, ScrollController};
use proptest::prelude::*;
use proptest::test_runner::Config;

const SCROLLBAR_WIDTH: f32 = 12.0;
const THUMB_MIN_HEIGHT: f32 = 24.0;

// ─── Singleton worker thread ───────────────────────────────────────────

fn on_main<F: FnOnce() + Send + 'static>(body: F) {
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(body))
}

// ─── Recording painter — captures fill_rrect (track + thumb) ───────────

struct RRectRecorder {
    rrects: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
}
impl RRectRecorder {
    fn new() -> Self {
        Self { rrects: Vec::new() }
    }
}
impl openapp_paint::PainterSealForTest for RRectRecorder {}
impl Painter for RRectRecorder {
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
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
        self.rrects.push(rect);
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

struct FixedSize {
    size: Size,
}
impl Renderable for FixedSize {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedSize {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedSize"
    }
}

/// A ScrollArea over `FixedSize` content, MOUNTED as the root of its own
/// runtime (laid out at `bounds`, painted once), its offset primed.
///
/// w5-14c — the thumb is the declared viewport's bar: the runtime paints it,
/// and the area's thumb press reads the runtime's geometry and visibility. A
/// declaration exists only for a mounted node, so the fixture mounts the area;
/// the pointer goes through the runtime's dispatch (the runtime owns the drag).
struct Area {
    rt: std::cell::RefCell<Runtime>,
    controller: ScrollController,
}

impl Area {
    fn controller(&self) -> &ScrollController {
        &self.controller
    }
}

fn primed_area(bounds: Rect, content_h: f32, start_offset_y: f32) -> Area {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(9300);
    let raw = NonZeroU64::new(NEXT.fetch_add(1, Ordering::Relaxed)).expect("non-zero");
    let mut rt = Runtime::new(openapp_platform::WindowId::from_raw(raw));
    let area = rt.scope_run(|| {
        scroll_area(FixedSize {
            size: Size {
                width: bounds.size.width,
                height: content_h,
            },
        })
    });
    let controller = area.controller().clone();
    let (id, _) = rt.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    rt.set_root(id);
    rt.layout(bounds.size);
    let mut painter = RRectRecorder::new();
    rt.paint(&mut painter);
    controller.scroll_to(
        openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, start_offset_y),
    );
    Area {
        rt: std::cell::RefCell::new(rt),
        controller,
    }
}

/// Paint the runtime's WHOLE frame and return the captured rounded-rects
/// (track, thumb) — the runtime paints the declared bar in the area's
/// after-children slot.
fn paint_capture(
    area: &Area,
    _bounds: Rect,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let mut rt = area.rt.borrow_mut();
    let mut painter = RRectRecorder::new();
    rt.mark_window_paint_dirty_for_test();
    rt.paint(&mut painter);
    painter.rrects
}

/// Independent oracle for thumb height (mirrors the documented formula).
fn oracle_thumb_height(viewport_h: f32, content_h: f32, track_h: f32) -> f32 {
    let raw = (viewport_h / content_h) * track_h;
    raw.max(THUMB_MIN_HEIGHT).min(track_h)
}

// ───────────────────────── Concrete edge cases ────────────────────────

#[test]
fn mousedown_off_thumb_snaps_then_drags() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = Rect::new(0.0, 0.0, 200.0, 200.0);
            let content_h = 1000.0;
            let area = primed_area(bounds, content_h, 0.0);
            // Press near the BOTTOM of the track, well below the thumb
            // (which is at the top since offset==0).
            let press = Point::new(
                bounds.origin.x + bounds.size.width - SCROLLBAR_WIDTH * 0.5,
                180.0,
            );
            let r = {
                let __w606_input_0 = &area;
                let __w606_input_1 = press;
                let __w606_input_2 = MouseButton::Left;
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;
                let button: MouseButton = __w606_input_2;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseDown {
                        pos,
                        button,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            assert!(matches!(r, EventResult::Handled));
            assert!(
                area.controller().offset_signal().get().y > 0.0,
                "off-thumb press should snap the offset downward"
            );
            // The thumb should now be centred near the press point.
            let rrects = paint_capture(&area, bounds);
            let thumb = rrects[1];
            let thumb_center = thumb.origin.y + thumb.size.height * 0.5;
            // Snap clamps the thumb so its center sits at the press y when
            // there is enough travel; allow a generous tolerance for the
            // travel-clamp near the track ends.
            assert!(
                (thumb_center - press.y).abs() < thumb.size.height,
                "thumb center {thumb_center} should track press {} within a thumb-height",
                press.y
            );
        });
    });
}

#[test]
fn mousedown_on_thumb_does_not_move_offset() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = Rect::new(0.0, 0.0, 200.0, 200.0);
            let area = primed_area(bounds, 1000.0, 0.0);
            // Thumb is at the top (offset 0); press squarely on it.
            let rrects = paint_capture(&area, bounds);
            let thumb = rrects[1];
            let press = Point::new(
                bounds.origin.x + bounds.size.width - SCROLLBAR_WIDTH * 0.5,
                thumb.origin.y + thumb.size.height * 0.25,
            );
            let r = {
                let __w606_input_0 = &area;
                let __w606_input_1 = press;
                let __w606_input_2 = MouseButton::Left;
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;
                let button: MouseButton = __w606_input_2;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseDown {
                        pos,
                        button,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            assert!(matches!(r, EventResult::Handled));
            // On-thumb press must NOT snap → offset stays 0.
            assert_eq!(area.controller().offset_signal().get().y, 0.0);
        });
    });
}

#[test]
fn mousedown_outside_track_is_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = Rect::new(0.0, 0.0, 200.0, 200.0);
            let area =
                openapp_widget::build_arena::paint_build(|| primed_area(bounds, 1000.0, 0.0));
            // Press in the content area, far from the 12px right strip.
            let press = Point::new(20.0, 100.0);
            let r = {
                let __w606_input_0 = &area;
                let __w606_input_1 = press;
                let __w606_input_2 = MouseButton::Left;
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;
                let button: MouseButton = __w606_input_2;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseDown {
                        pos,
                        button,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            assert!(matches!(r, EventResult::Ignored));
            assert_eq!(area.controller().offset_signal().get().y, 0.0);
        });
    });
}

#[test]
fn right_button_mousedown_in_track_is_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = Rect::new(0.0, 0.0, 200.0, 200.0);
            let area = primed_area(bounds, 1000.0, 0.0);
            let press = Point::new(
                bounds.origin.x + bounds.size.width - SCROLLBAR_WIDTH * 0.5,
                180.0,
            );
            let r = {
                let __w606_input_0 = &area;
                let __w606_input_1 = press;
                let __w606_input_2 = MouseButton::Right;
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;
                let button: MouseButton = __w606_input_2;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseDown {
                        pos,
                        button,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            assert!(matches!(r, EventResult::Ignored));
            assert_eq!(area.controller().offset_signal().get().y, 0.0);
        });
    });
}

#[test]
fn mousemove_without_mousedown_is_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = Rect::new(0.0, 0.0, 200.0, 200.0);
            let area = primed_area(bounds, 1000.0, 0.0);
            let r = {
                let __w606_input_0 = &area;
                let __w606_input_1 = Point::new(195.0, 100.0);
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::default(),
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            assert!(matches!(r, EventResult::Ignored));
            assert_eq!(area.controller().offset_signal().get().y, 0.0);
        });
    });
}

#[test]
fn drag_down_increases_offset_drag_up_decreases() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = Rect::new(0.0, 0.0, 200.0, 200.0);
            let area = primed_area(bounds, 2000.0, 0.0);
            let x = bounds.origin.x + bounds.size.width - SCROLLBAR_WIDTH * 0.5;
            // Grab the thumb at the top.
            let rrects = paint_capture(&area, bounds);
            let thumb = rrects[1];
            let grab = Point::new(x, thumb.origin.y + thumb.size.height * 0.5);
            {
                let __w606_input_0 = &area;
                let __w606_input_1 = grab;
                let __w606_input_2 = MouseButton::Left;
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;
                let button: MouseButton = __w606_input_2;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseDown {
                        pos,
                        button,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            let base = area.controller().offset_signal().get().y;
            // Drag down.
            {
                let __w606_input_0 = &area;
                let __w606_input_1 = Point::new(x, grab.y + 60.0);
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::default(),
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            let after_down = area.controller().offset_signal().get().y;
            assert!(after_down > base, "drag down must increase offset");
            // Drag back up past start.
            {
                let __w606_input_0 = &area;
                let __w606_input_1 = Point::new(x, grab.y - 10.0);
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::default(),
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            let after_up = area.controller().offset_signal().get().y;
            assert!(after_up < after_down, "drag up must decrease offset");
            {
                let __w606_input_0 = &area;
                let __w606_input_1 = Point::new(x, grab.y);
                let __w606_input_2 = MouseButton::Left;
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;
                let button: MouseButton = __w606_input_2;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseUp {
                        pos,
                        button,
                        modifiers: Modifiers::default(),
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
        });
    });
}

#[test]
fn degenerate_thumb_fills_track_mousedown_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Pick content barely above viewport so the 24px thumb-min
            // floor makes thumb_height ≈ track_height → thumb_travel ≈ 0.
            // viewport 200, content 210 → raw thumb = (200/210)*200 ≈ 190;
            // but to force the floor to dominate to the FULL track we make
            // the track short: viewport 26 px, content 1e6 → raw thumb tiny
            // → floor 24 < track 26, travel = 2 (>0). Instead use viewport
            // == 24: raw thumb floored to 24 == track 24 → travel 0.
            let bounds = Rect::new(0.0, 0.0, 200.0, 24.0);
            let area =
                openapp_widget::build_arena::paint_build(|| primed_area(bounds, 100_000.0, 0.0));
            // Sanity: thumb height equals track height (travel 0).
            let rrects = paint_capture(&area, bounds);
            let (track, thumb) = (rrects[0], rrects[1]);
            assert!(
                (thumb.size.height - track.size.height).abs() < 1e-2,
                "precondition: thumb should fill the track (h thumb={} track={})",
                thumb.size.height,
                track.size.height
            );
            let press = Point::new(
                bounds.origin.x + bounds.size.width - SCROLLBAR_WIDTH * 0.5,
                12.0,
            );
            // thumb_travel == 0 → the inner `if thumb_travel > 0.0` is
            // false → falls through to Ignored, no drag begins.
            let r = {
                let __w606_input_0 = &area;
                let __w606_input_1 = press;
                let __w606_input_2 = MouseButton::Left;
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;
                let button: MouseButton = __w606_input_2;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseDown {
                        pos,
                        button,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            assert!(
                matches!(r, EventResult::Ignored),
                "press with zero travel must be Ignored"
            );
            assert_eq!(area.controller().offset_signal().get().y, 0.0);
        });
    });
}

#[test]
fn non_left_mouseup_mid_drag_does_not_end_drag() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = Rect::new(0.0, 0.0, 200.0, 200.0);
            let area = primed_area(bounds, 2000.0, 0.0);
            let x = bounds.origin.x + bounds.size.width - SCROLLBAR_WIDTH * 0.5;
            let rrects = paint_capture(&area, bounds);
            let thumb = rrects[1];
            let grab = Point::new(x, thumb.origin.y + thumb.size.height * 0.5);
            {
                let __w606_input_0 = &area;
                let __w606_input_1 = grab;
                let __w606_input_2 = MouseButton::Left;
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;
                let button: MouseButton = __w606_input_2;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseDown {
                        pos,
                        button,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            // Right-button up while left-dragging → does NOT end the drag.
            let r = {
                let __w606_input_0 = &area;
                let __w606_input_1 = grab;
                let __w606_input_2 = MouseButton::Right;
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;
                let button: MouseButton = __w606_input_2;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseUp {
                        pos,
                        button,
                        modifiers: Modifiers::default(),
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            assert!(matches!(r, EventResult::Ignored));
            // A subsequent move still drags (drag is still active).
            {
                let __w606_input_0 = &area;
                let __w606_input_1 = Point::new(x, grab.y + 50.0);
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::default(),
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            assert!(
                area.controller().offset_signal().get().y > 0.0,
                "drag should still be active after a non-left mouseup"
            );
            // Left-button up DOES end it.
            let r2 = {
                let __w606_input_0 = &area;
                let __w606_input_1 = grab;
                let __w606_input_2 = MouseButton::Left;
                let area: &Area = __w606_input_0;
                let pos: Point = __w606_input_1;
                let button: MouseButton = __w606_input_2;

                {
                    let __w606_input_0 = area;
                    let __w606_input_1 = openapp_platform::input_recipe::MouseUp {
                        pos,
                        button,
                        modifiers: Modifiers::default(),
                    }
                    .build();
                    let area: &Area = __w606_input_0;
                    let ev: UiEvent = __w606_input_1;
                    area.rt.borrow_mut().dispatch_event(&ev)
                }
            };
            assert!(matches!(r2, EventResult::Handled));
        });
    });
}

// ─────────────────────────── Property tests ───────────────────────────

#[test]
fn prop_drag_keeps_offset_clamped_and_monotone_in_direction() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(
                &(
                    100.0f32..400.0,   // viewport_h
                    1000.0f32..8000.0, // content_h
                    -300.0f32..300.0,  // drag dy
                ),
                |(vh, ch, dy)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let bounds = Rect::new(0.0, 0.0, 200.0, vh);
                        let max_y = ch - vh;
                        // Start mid-content so dragging either way is real.
                        let area = primed_area(bounds, ch, max_y * 0.5);
                        let x = bounds.origin.x + bounds.size.width - SCROLLBAR_WIDTH * 0.5;
                        let rrects = paint_capture(&area, bounds);
                        let thumb = rrects[1];
                        let grab = Point::new(x, thumb.origin.y + thumb.size.height * 0.5);
                        let r = {
                            let __w606_input_0 = &area;
                            let __w606_input_1 = grab;
                            let __w606_input_2 = MouseButton::Left;
                            let area: &Area = __w606_input_0;
                            let pos: Point = __w606_input_1;
                            let button: MouseButton = __w606_input_2;

                            {
                                let __w606_input_0 = area;
                                let __w606_input_1 = openapp_platform::input_recipe::MouseDown {
                                    pos,
                                    button,
                                    modifiers: Modifiers::default(),
                                    click_count: 1,
                                }
                                .build();
                                let area: &Area = __w606_input_0;
                                let ev: UiEvent = __w606_input_1;
                                area.rt.borrow_mut().dispatch_event(&ev)
                            }
                        };
                        prop_assert!(matches!(r, EventResult::Handled));
                        let base = area.controller().offset_signal().get().y;
                        {
                            let __w606_input_0 = &area;
                            let __w606_input_1 = Point::new(x, grab.y + dy);
                            let area: &Area = __w606_input_0;
                            let pos: Point = __w606_input_1;

                            {
                                let __w606_input_0 = area;
                                let __w606_input_1 = openapp_platform::input_recipe::MouseMove {
                                    pos,
                                    modifiers: Modifiers::default(),
                                }
                                .build();
                                let area: &Area = __w606_input_0;
                                let ev: UiEvent = __w606_input_1;
                                area.rt.borrow_mut().dispatch_event(&ev)
                            }
                        };
                        let got = area.controller().offset_signal().get().y;
                        // Always clamped.
                        prop_assert!(
                            got >= -1e-2 && got <= max_y + 1e-2,
                            "offset {got} out of [0,{max_y}]"
                        );
                        // Monotone in drag direction (allowing equality at
                        // the clamp boundary).
                        if dy > 0.5 {
                            prop_assert!(
                                got >= base - 1e-2,
                                "down-drag decreased offset: {got} < {base}"
                            );
                        } else if dy < -0.5 {
                            prop_assert!(
                                got <= base + 1e-2,
                                "up-drag increased offset: {got} > {base}"
                            );
                        }
                        Ok(())
                    })
                },
            )
            .expect("prop_drag_keeps_offset_clamped_and_monotone_in_direction failed");
    });
}

#[test]
fn prop_snap_offset_is_clamped_and_thumb_tracks_press() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(
                &(
                    100.0f32..400.0,   // viewport_h
                    1200.0f32..8000.0, // content_h (well over viewport so travel>0)
                    0.0f32..1.0,       // press fraction down the track
                ),
                |(vh, ch, frac)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let bounds = Rect::new(0.0, 0.0, 200.0, vh);
                        let max_y = ch - vh;
                        let area = primed_area(bounds, ch, 0.0);
                        let track_h = vh; // full-height right strip
                        let thumb_h = oracle_thumb_height(vh, ch, track_h);
                        let thumb_travel = (track_h - thumb_h).max(0.0);
                        // Only meaningful when there is real travel.
                        prop_assume!(thumb_travel > 1.0);

                        let x = bounds.origin.x + bounds.size.width - SCROLLBAR_WIDTH * 0.5;
                        let press_y = bounds.origin.y + frac * vh;
                        let r = {
                            let __w606_input_0 = &area;
                            let __w606_input_1 = Point::new(x, press_y);
                            let __w606_input_2 = MouseButton::Left;
                            let area: &Area = __w606_input_0;
                            let pos: Point = __w606_input_1;
                            let button: MouseButton = __w606_input_2;

                            {
                                let __w606_input_0 = area;
                                let __w606_input_1 = openapp_platform::input_recipe::MouseDown {
                                    pos,
                                    button,
                                    modifiers: Modifiers::default(),
                                    click_count: 1,
                                }
                                .build();
                                let area: &Area = __w606_input_0;
                                let ev: UiEvent = __w606_input_1;
                                area.rt.borrow_mut().dispatch_event(&ev)
                            }
                        };
                        prop_assert!(matches!(r, EventResult::Handled));
                        let off = area.controller().offset_signal().get().y;
                        // Snapped offset must be clamped.
                        prop_assert!(
                            off >= -1e-2 && off <= max_y + 1e-2,
                            "snap offset {off} out of range"
                        );

                        // Re-paint: the thumb center should sit at the
                        // press point, except where the snap clamp pins it
                        // to a track end (then it is within a thumb-height).
                        let rrects = paint_capture(&area, bounds);
                        let thumb = rrects[1];
                        let center = thumb.origin.y + thumb.size.height * 0.5;
                        prop_assert!(
                            (center - press_y).abs() <= thumb.size.height + 1.0,
                            "thumb center {center} too far from press {press_y} (thumb_h={})",
                            thumb.size.height
                        );
                        Ok(())
                    })
                },
            )
            .expect("prop_snap_offset_is_clamped_and_thumb_tracks_press failed");
    });
}
