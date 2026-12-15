//! §3.9 ScrollArea — CONFORMANCE: scrollbar auto-hide + re-arm.
//!
//! NORMATIVE SPEC: `docs/ARCHITECTURE.md` §3.9 lines 1148-1149:
//!   "... auto-hide after 2s of inactivity (timer re-arms on every scroll
//!    event)."
//!
//! Two observable halves:
//!  1. The overlay is VISIBLE within the auto-hide window (immediately
//!     after a scroll event re-arms it). Pinned by painting after a wheel
//!     event and observing the track/thumb fill_rrect calls.
//!  2. The timer RE-ARMS on a scroll event — a wheel/keyboard/drag event
//!     pushes the visibility window forward, so the overlay paints after
//!     the event regardless of when it was last shown.
//!
//! The exact 2s expiry edge (a wall-clock-dependent fade-out) is asserted
//! only as "the window is in the future right after a scroll event" — we
//! do not sleep 2s in a unit test. The 2s magic number itself is a code
//! constant (`SCROLLBAR_AUTOHIDE`) verified by the inline unit module; the
//! doc-observable contract is the re-arm-then-visible behavior.
//!
//! All GREEN: code `crates/openapp-widgets/src/scroll.rs:213`
//! (`AUTOHIDE = 2s`), `:446` (initial `now + 2s`), `:599-604` (paint
//! visibility gate reads the window), `:702-704` (`rearm_scrollbar`),
//! `:749/:774/:821/:841/:852` (re-arm on every scroll-input arm).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::Key;
use openapp_widget::{PaintCtx, Renderable, Widget};
use openapp_widgets::scroll_area;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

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

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 100.0,
};

/// w5-14c — the bar is the declared viewport's, painted by the runtime (no
/// widget `paint_over_children` paints it), so the witnesses mount the area at
/// `VIEWPORT` and count the overlay rrects of the runtime's whole frame.
fn mounted_area() -> openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp> {
    openapp_widgets_testkit::mount_at(
        Size {
            width: 400.0,
            height: 300.0,
        },
        VIEWPORT,
        || scroll_area(TallChild),
    )
}

/// The overlay (fill_rrect) count of the mounted window's whole frame.
fn overlay_rrects(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) -> usize {
    let mut painter = CountRecorder::new();
    openapp_widgets_testkit::paint_frame_into(h, &mut painter);
    painter.rrects
}

/// §3.9 lines 1148-1149: a freshly built ScrollArea shows the overlay
/// (initial visibility window = now + 2s). Pinned by painting right after
/// build (within the window): the track + thumb overlay rrects appear.
#[test]
fn overlay_visible_within_initial_autohide_window() {
    on_main(|| {
        let mut h = mounted_area();
        let rrects = overlay_rrects(&mut h);
        assert!(
            rrects >= 1,
            "§3.9: a freshly built ScrollArea (content 1000 > viewport \
             100) must show the overlay within the initial 2s window — \
             at least one track/thumb fill_rrect. Saw {rrects}."
        );
    });
}

/// §3.9 line 1149: "timer re-arms on every scroll event." After a wheel
/// event the overlay is visible again (the re-arm pushed the window to
/// now + 2s). w5-14a: the wheel is the runtime's declared-viewport step, so
/// the area is MOUNTED and the wheel dispatched; the build flash is first let
/// expire (the overlay hidden — the precondition that makes the re-arm
/// observable), then one wheel must bring the overlay back.
#[test]
fn wheel_event_rearms_autohide_window() {
    on_main(|| {
        let mut h = mounted_area();
        // Let the build flash expire: the overlay hides.
        let _ = h.advance(std::time::Duration::from_secs(3));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            overlay_rrects(&mut h),
            0,
            "precondition: after the autohide window the overlay is hidden"
        );
        // One wheel over the area re-arms the window.
        let _ = openapp_widgets_testkit::wheel(&mut h, Point::new(50.0, 50.0), 0.0, 50.0);
        let rrects = overlay_rrects(&mut h);
        assert!(
            rrects >= 1,
            "§3.9: a wheel scroll event must RE-ARM the auto-hide window — \
             the overlay must be visible on the next paint. Saw {rrects} \
             overlay rrects."
        );
    });
}

/// §3.9 line 1149 (keyboard arm of "every scroll event"): a PageDown nav
/// event also re-arms the auto-hide window — the overlay is visible after.
#[test]
fn keyboard_scroll_event_rearms_autohide_window() {
    on_main(|| {
        // w7-15b — the viewport keys are the engine's: the area is mounted over
        // a focused leaf and PageDown goes through the real dispatcher.
        let (mut h, _) = openapp_widgets_testkit::mount_keyed_scroll_area(
            VIEWPORT,
            Size {
                width: VIEWPORT.width,
                height: 1000.0,
            },
        );
        // Let the build flash expire first, so the re-arm is what shows it.
        let _ = h.advance(std::time::Duration::from_secs(3));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            overlay_rrects(&mut h),
            0,
            "precondition: after the autohide window the overlay is hidden"
        );
        let _ = openapp_widgets_testkit::key_down(&mut h, Key::PageDown);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let rrects = overlay_rrects(&mut h);
        assert!(
            rrects >= 1,
            "§3.9: a keyboard scroll (PageDown) must RE-ARM the auto-hide \
             window — the overlay must be visible on the next paint. Saw \
             {rrects} overlay rrects."
        );
    });
}
