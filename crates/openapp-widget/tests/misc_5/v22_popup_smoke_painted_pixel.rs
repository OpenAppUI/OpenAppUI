//! P4.3 V-22 painted-pixel ship-gate — Popup<W> primitive.
//!
//! Per `docs/build/phase4/INDEX.md` § D8 + the P4.3 card §"Sub-deliverable E":
//! the popup primitive's paint surface must produce non-uniform-color
//! pixels in the expected widget region in a user-binary smoke test.
//!
//! # V-22 contract
//!
//! `Popup<W>` is a transparent wrapper — its own paint body delegates
//! entirely to the content widget's paint. The V-22 assertion is
//! therefore: when [`Popup::paint`] is called with content = a widget
//! that paints a non-transparent backdrop (e.g. a [`Button`] with its
//! default theme background), the popup's bounds rect on the rendered
//! surface contains non-uniform pixels (i.e. the content's paint
//! reached the surface through the popup's delegation).
//!
//! This pins the Path A architectural decision (overlay z-layer
//! delegates to content) — if a future regression collapses the popup
//! paint body into a no-op stub (e.g. early-return when not on the
//! per-window popup stack), this test would surface uniform pixels and
//! fail RED.
//!
//! **Mutation target.** Replace the body of `Popup::<W>::paint` with a
//! no-op (`fn paint(...) { /* no-op */ }`); this test MUST fail because
//! the surface pixels at the popup's bounds would be uniform background.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, Popup, Renderable, WidgetArena};

const SURFACE_W: i32 = 200;
const SURFACE_H: i32 = 120;

/// Minimal in-tests widget that paints a known-non-transparent rect
/// across its bounds. Lives in the test file so the popup-content
/// painted-pixel contract is observable independently of
/// `openapp-widgets`' real widgets (V-22 is checked at the framework
/// layer per the P4.3 card; `openapp-widget` is the layer that ships
/// `Popup<W>`).
struct SolidPaintLeaf {
    color: Color,
}

impl openapp_widget::Renderable for SolidPaintLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}

impl openapp_widget::Widget for SolidPaintLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "SolidPaintLeaf"
    }
}

fn render_popup(
    popup_bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    content_color: Color,
) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    let mut painter = build_test_painter(surface);
    // Background: white.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );

    let theme = ComputedStyle::root_default();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = PaintCtx::new(&mut painter, theme.clone(), 1.0, widget_id, &arena);

    let popup: Popup = Popup::new(SolidPaintLeaf {
        color: content_color,
    });
    popup.paint(&mut ctx, popup_bounds);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    // Read via an explicit RGBA8888 ImageInfo so the byte layout is
    // deterministic across platforms. `n32_premul` is BGRA on macOS
    // little-endian but the in-memory layout for fields we care about
    // varies; specifying RGBA8888 pins it.
    let info = skia_safe::ImageInfo::new(
        skia_safe::ISize::new(1, 1),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({},{})", x, y);
    (buf[0], buf[1], buf[2], buf[3])
}

// SEAM-TEST-TAXONOMY: cell=D4 × L5; kind=ship-gate; mechanism=Popup<W>::paint delegates to content.paint reaching test surface — V-22 painted-pixel proof that the Path A overlay-paint delegation reaches the surface; non-uniform pixels in popup bounds vs. surface-corner-background
#[test]
fn popup_painted_pixel_v22_non_uniform_in_below_rect_under_trigger() {
    // Popup positioned below a notional trigger at (50, 20, 50, 20) —
    // popup occupies (50, 40, 100, 60). The trigger itself is NOT
    // painted in this test — V-22 verifies the popup's paint reaches
    // the surface; the trigger's paint is the trigger widget's own
    // V-22 obligation (Button widget already has its own).
    let popup_bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(50.0, 40.0),
        size: Size {
            width: 100.0,
            height: 60.0,
        },
    };
    let content_color = Color::rgba(60, 120, 200, 255); // medium-blue
    let mut surface = render_popup(popup_bounds, content_color);

    // Center pixel of the popup region — must show the content color
    // (NOT the white background).
    let cx = (popup_bounds.origin.x + popup_bounds.size.width / 2.0) as i32;
    let cy = (popup_bounds.origin.y + popup_bounds.size.height / 2.0) as i32;
    let center = read_pixel(&mut surface, cx, cy);
    let is_background = center.0 > 250 && center.1 > 250 && center.2 > 250;
    assert!(
        !is_background,
        "V-22 contract: popup bounds-center pixel must be the popup-content's paint, not the surface white background; got {:?}",
        center
    );
    // Approximate match against the requested color — the n32 premul
    // surface format may dither / tonemap, so accept any pixel whose
    // channels are within ±20 of the target.
    let dr = (center.0 as i32 - content_color.r() as i32).abs();
    let dg = (center.1 as i32 - content_color.g() as i32).abs();
    let db = (center.2 as i32 - content_color.b() as i32).abs();
    assert!(
        dr <= 20 && dg <= 20 && db <= 20,
        "V-22 contract: popup bounds-center pixel must approximate the content color; expected ~({},{},{}); got ({},{},{})",
        content_color.r(),
        content_color.g(),
        content_color.b(),
        center.0,
        center.1,
        center.2
    );

    // Corner of the surface (outside the popup) — must be the white
    // background (no paint bleed).
    let corner = read_pixel(&mut surface, 5, 5);
    let corner_is_background = corner.0 > 250 && corner.1 > 250 && corner.2 > 250;
    assert!(
        corner_is_background,
        "V-22 contract: surface corner outside popup bounds must remain the white background (no paint bleed); got {:?}",
        corner
    );
}
