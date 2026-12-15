//! §3.9 ScrollArea — CONFORMANCE: scrollbar overlay (macOS pattern).
//!
//! NORMATIVE SPEC: `docs/ARCHITECTURE.md` §3.9 lines 1145-1149:
//!
//!   "Scrollbar overlay (macOS pattern). 12px-wide right-edge strip;
//!    semi-transparent track (alpha ≈ 0.06); opaque thumb (alpha ≈ 0.4);
//!    thumb height = `(viewport / content) * track_height` clamped to 24px
//!    minimum; auto-hide after 2s of inactivity (timer re-arms on every
//!    scroll event)."
//!
//! The overlay is painted via two `fill_rrect` calls: the TRACK (full
//! viewport height, alpha ≈ 0.06) then the THUMB (proportional height).
//! We capture both and assert each doc number — except the thumb alpha:
//! rule-stragglers raised it to `stock_literals::SCROLL_THUMB_ALPHA` (0x78 ≈ 0.47,
//! the lowest alpha with margin that clears 3:1 over the track in every
//! stock theme; 0.4 measured 2.76:1 in light). The §3.9 "alpha ≈ 0.4"
//! sentence is listed for the ARCHITECTURE docs PR.
//!
//! All GREEN: code `crates/openapp-widgets/src/scroll.rs:208`
//! (`SCROLLBAR_WIDTH = 12.0`), `stock_literals::SCROLL_TRACK_ALPHA = 15 ≈
//! 0.06*255`, `stock_literals::SCROLL_THUMB_ALPHA = 0x78`, `:219`
//! (`THUMB_MIN_HEIGHT = 24.0`), `:661-668` (proportional thumb height
//! clamped to min), `:213` (`AUTOHIDE = 2s`), `:702-704`
//! (`rearm_scrollbar` on every scroll event).

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::{Color, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_widget::{PaintCtx, Renderable, Widget};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Recording painter — captures (rect, alpha) for fill_rrect ──────────

#[derive(Clone, Debug)]
struct RRect {
    rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    alpha: u8,
}

struct OpRecorder {
    rrects: Vec<RRect>,
}
impl OpRecorder {
    fn new() -> Self {
        Self { rrects: Vec::new() }
    }
}
impl openapp_paint::PainterSealForTest for OpRecorder {}
impl Painter for OpRecorder {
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
        paint: &Paint,
    ) {
        let alpha = match paint {
            Paint::Solid(c) => c.a(),
            _ => 0,
        };
        self.rrects.push(RRect { rect, alpha });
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

struct TallChild {
    height: f32,
}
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
        let height = self.height;
        Some(Box::new(move |input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height,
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

/// Mount a ScrollArea over a `content_height`-tall child in a `viewport`-sized
/// box and record the runtime's frame; return the captured fill_rrect overlay
/// calls. The overlay is freshly visible (ScrollArea's mount flash).
///
/// w5-14c — the bar is the declared viewport's, painted by the runtime in the
/// node's after-children slot (no widget `paint_over_children` paints it any
/// more), so the witness mounts the area and records the runtime's paint walk.
fn paint_overlay(content_height: f32, viewport: Size, offset_y: f32) -> Vec<RRect> {
    let external = ScrollController::new();
    let controller = external.clone();
    let mut h = openapp_widgets_testkit::mount_at(
        Size {
            width: viewport.width + 100.0,
            height: viewport.height + 100.0,
        },
        viewport,
        move || {
            scroll_area(TallChild {
                height: content_height,
            })
            .with_controller(controller)
        },
    );
    external
        .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, offset_y));
    h.tick();
    let mut painter = OpRecorder::new();
    openapp_widgets_testkit::paint_frame_into(&mut h, &mut painter);
    painter.rrects
}

/// §3.9 line 1145: "12px-wide right-edge strip." The track (the
/// full-viewport-height overlay rect) is 12px wide and flush against the
/// viewport's right edge.
#[test]
fn scrollbar_track_is_12px_wide_at_right_edge() {
    on_main(|| {
        let viewport = Size {
            width: 200.0,
            height: 100.0,
        };
        let rrects = paint_overlay(1000.0, viewport, 0.0);
        // The track is the full-viewport-height rrect.
        let track = rrects
            .iter()
            .find(|r| (r.rect.size.height - viewport.height).abs() < 0.5)
            .expect("§3.9: a full-height track rrect must be painted");
        assert_eq!(
            track.rect.size.width, 12.0,
            "§3.9: scrollbar strip must be 12px wide. Got {}.",
            track.rect.size.width
        );
        assert_eq!(
            track.rect.origin.x,
            viewport.width - 12.0,
            "§3.9: scrollbar strip must hug the right edge (x = width - 12 \
             = {}). Got {}.",
            viewport.width - 12.0,
            track.rect.origin.x
        );
    });
}

/// §3.9 line 1146: "semi-transparent track (alpha ≈ 0.06)." 0.06 * 255 ≈
/// 15. The track is the full-viewport-height rrect.
#[test]
fn scrollbar_track_alpha_is_about_six_percent() {
    on_main(|| {
        let viewport = Size {
            width: 200.0,
            height: 100.0,
        };
        let rrects = paint_overlay(1000.0, viewport, 0.0);
        let track = rrects
            .iter()
            .find(|r| (r.rect.size.height - viewport.height).abs() < 0.5)
            .expect("§3.9: a full-height track rrect must be painted");
        // 0.06 * 255 = 15.3 → const is 15.
        let expected = (0.06_f32 * 255.0).round() as i32;
        assert!(
            (track.alpha as i32 - expected).abs() <= 1,
            "§3.9: track alpha must be ≈ 0.06 (≈ {expected}/255). Got {}.",
            track.alpha
        );
    });
}

/// §3.9 line 1146 said "opaque thumb (alpha ≈ 0.4)"; the thumb is now
/// `defaults::scroll_thumb` at `SCROLL_THUMB_ALPHA` (0x78 ≈ 0.47 — 3:1 over
/// the track; the §3.9 edit is in the ARCHITECTURE docs-PR list). The thumb is
/// the proportional (shorter-than-viewport) overlay rrect, and it must be
/// MORE opaque than the track.
#[test]
fn scrollbar_thumb_alpha_is_the_scroll_thumb_alpha() {
    on_main(|| {
        let viewport = Size {
            width: 200.0,
            height: 100.0,
        };
        // content 5000 → thumb height = (100/5000)*100 = 2, clamped up to
        // 24 (< viewport 100), so the thumb is strictly shorter than the
        // track.
        let rrects =
            openapp_widget::build_arena::paint_build(|| paint_overlay(5000.0, viewport, 0.0));
        let thumb = rrects
            .iter()
            .find(|r| r.rect.size.height < viewport.height - 0.5)
            .expect(
                "§3.9: a proportional thumb rrect (shorter than the \
                     viewport) must be painted",
            );
        let expected = i32::from(openapp_style::stock_literals::SCROLL_THUMB_ALPHA);
        assert!(
            (thumb.alpha as i32 - expected).abs() <= 1,
            "§3.9: thumb alpha must be SCROLL_THUMB_ALPHA ({expected}/255). Got {}.",
            thumb.alpha
        );
        // And the thumb must read as more opaque than the track.
        let track = rrects
            .iter()
            .find(|r| (r.rect.size.height - viewport.height).abs() < 0.5)
            .expect("track rrect");
        assert!(
            thumb.alpha > track.alpha,
            "§3.9: the thumb (≈0.47) must be more opaque than the track \
             (≈0.06). thumb={} track={}.",
            thumb.alpha,
            track.alpha
        );
    });
}

/// §3.9 line 1147: "thumb height = `(viewport / content) * track_height`."
/// With viewport=100, content=400, track=viewport=100 → thumb height =
/// (100/400)*100 = 25 (above the 24px minimum, so the proportional value
/// is observable un-clamped).
#[test]
fn scrollbar_thumb_height_is_viewport_over_content_times_track() {
    on_main(|| {
        let viewport = Size {
            width: 200.0,
            height: 100.0,
        };
        let content = 400.0;
        let rrects = paint_overlay(content, viewport, 0.0);
        let thumb = rrects
            .iter()
            .find(|r| r.rect.size.height < viewport.height - 0.5)
            .expect("§3.9: a proportional thumb rrect must be painted");
        // track_height == viewport.height (full-height strip).
        let expected = (viewport.height / content) * viewport.height; // 25.0
        assert!(
            (thumb.rect.size.height - expected).abs() < 0.5,
            "§3.9: thumb height must be (viewport/content)*track_height = \
             ({}/{})*{} = {}. Got {}.",
            viewport.height,
            content,
            viewport.height,
            expected,
            thumb.rect.size.height
        );
    });
}

/// §3.9 line 1147: "... clamped to 24px minimum." With content so tall
/// that the raw proportional thumb would be << 24px (here content=5000 →
/// raw ≈ 2px), the painted thumb height clamps up to exactly 24.
#[test]
fn scrollbar_thumb_height_clamps_to_24px_minimum() {
    on_main(|| {
        let viewport = Size {
            width: 200.0,
            height: 100.0,
        };
        // raw thumb = (100/5000)*100 = 2px → clamps to 24.
        let rrects =
            openapp_widget::build_arena::paint_build(|| paint_overlay(5000.0, viewport, 0.0));
        let thumb = rrects
            .iter()
            .find(|r| r.rect.size.height < viewport.height - 0.5)
            .expect("§3.9: a proportional thumb rrect must be painted");
        assert!(
            (thumb.rect.size.height - 24.0).abs() < 0.5,
            "§3.9: a sub-24px proportional thumb must clamp UP to the 24px \
             minimum (always grabbable). Got {}.",
            thumb.rect.size.height
        );
    });
}
