//! **P3.7.7 — SelectableRow × Paint Matrix-1 closure (T4).**
//!
//! Standalone offscreen-Skia raster sample of the selected-row fill
//! when selected. Matrix 1 row `SelectableRow × Paint` was `◐ 1 [61]`
//! pre-Phase-3.7 (audit footnote [61] notes "covered only transitively
//! via `seam_p3_5_6_sidebar_selection_translucent.rs`"). P3.7.7
//! promotes the cell to `✓` via this STANDALONE witness — the
//! SelectableRow is constructed directly (not via Sidebar composition)
//! and the overlay paint is sampled independently.
//!
//! # Distinction from `seam_p3_5_6_sidebar_selection_translucent.rs`
//!
//! Audit footnote [61] credits the existing test, but it lives in the
//! P3.5.6 "Sidebar selection translucent" carrier file — the witness
//! shape pins the overlay paint via the Sidebar consumer's view, NOT
//! via SelectableRow's standalone surface area. This file pins the
//! same mechanism (the overlay paint when `selected.get() == true`)
//! through the SelectableRow surface directly. Both are load-bearing
//! for different audit cells.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! GREEN-on-landing. The `SelectableRow::paint` body's
//! the selected-row fill fill exists today
//! (`crates/openapp-widgets/src/selectable_row.rs:275-278`); P3.7.7
//! adds the standalone-axis pin.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `selectable_row.rs::paint`'s `if is_selected` guard
//!   → overlay paints unconditionally → the default (unselected)
//!   test panics because the pixel becomes the overlay composite.
//! - Revert the `fill_rect(bounds, &overlay)` call entirely
//!   → the selected test panics on the raw-sentinel-mismatch.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};
use openapp_widgets::{selectable_row, SelectableRow};
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Empty leaf for child slot — paints nothing so the overlay
//     dominates the sampled pixel.

struct EmptyLeaf;

impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

// ─── Main-thread worker (P1.1 thread-affinity pattern) ───────────────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

// ─── Surface + render harness ─────────────────────────────────────────────

const SURFACE_W: i32 = 100;
const SURFACE_H: i32 = 40;
const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

const SENTINEL_CLEAR: Color = Color::rgba(0xFF, 0xFF, 0xFF, 0xFF);

fn render_and_sample(
    widget: &dyn Widget,
    theme: &Theme,
    sample_x: i32,
    sample_y: i32,
) -> (u8, u8, u8, u8) {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    painter.fill_rect(BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

    let computed = (theme).clone();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &computed,
            1.0,
            widget_id,
            &arena,
        );
        openapp_widgets_testkit::paint_node(&mut ctx, widget, BOUNDS);
    }

    let mut painted_surface =
        drain_test_painter(painter).expect("test-mode painter must yield surface");
    let canonical = ImageInfo::new(
        (SURFACE_W, SURFACE_H),
        ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut bytes = vec![0u8; (SURFACE_W as usize) * (SURFACE_H as usize) * 4];
    let ok = painted_surface.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");

    let idx = ((sample_y as usize) * (SURFACE_W as usize) + (sample_x as usize)) * 4;
    (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
}

/// Compute the Skia source-over composite of the quiet selected-row fill
/// (card `w3-03`: the inactive selection under the fixture's `Theme::light()`;
/// the retired theme-blind grey constant) over
/// `SENTINEL_CLEAR`.
fn expected_overlay_over_sentinel() -> (u8, u8, u8, u8) {
    let overlay = {
        let t = Theme::light();
        t.derived_selection_inactive().resolve(&t)
    };
    let alpha_norm = (overlay.a() as f32) / 255.0;
    let inv = 1.0 - alpha_norm;
    let blend = |o: u8, b: u8| -> u8 {
        let v = (o as f32) * alpha_norm + (b as f32) * inv;
        v.round().clamp(0.0, 255.0) as u8
    };
    (
        blend(overlay.r(), SENTINEL_CLEAR.r()),
        blend(overlay.g(), SENTINEL_CLEAR.g()),
        blend(overlay.b(), SENTINEL_CLEAR.b()),
        0xFF,
    )
}

fn assert_pixel_eq(sampled: (u8, u8, u8, u8), expected: (u8, u8, u8, u8), ctx: &str) {
    let (sr, sg, sb, sa) = sampled;
    let (er, eg, eb, ea) = expected;
    let tol = 2_i32;
    let dr = (sr as i32 - er as i32).abs();
    let dg = (sg as i32 - eg as i32).abs();
    let db = (sb as i32 - eb as i32).abs();
    let da = (sa as i32 - ea as i32).abs();
    assert!(
        dr <= tol && dg <= tol && db <= tol && da <= tol,
        "{}: sampled ({}, {}, {}, {}) but expected ({}, {}, {}, {}) (tol ±{})",
        ctx,
        sr,
        sg,
        sb,
        sa,
        er,
        eg,
        eb,
        ea,
        tol,
    );
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=SelectableRow paints the quiet selected-row fill (the `secondary` role, card w3-03) when selected — standalone offscreen-Skia sample (not via Sidebar composition per audit footnote [61])
#[test]
fn selectable_row_paints_the_quiet_selection_fill_when_selected() {
    let sampled = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let selected = Signal::<bool>::new(true);
            let row: SelectableRow = openapp_widget::build_arena::paint_build(|| {
                selectable_row(EmptyLeaf).selected(selected)
            });
            render_and_sample(&row, &Theme::light(), 10, 10)
        })
    });
    let expected = expected_overlay_over_sentinel();
    assert_pixel_eq(
        sampled,
        expected,
        "P3.7.7 T4 — standalone SelectableRow with selected=true MUST \
         paint the quiet selected-row fill (the light theme's inactive selection \
         role, card w3-03) over the sentinel. Sampled directly \
         off the SelectableRow surface — NOT via Sidebar composition \
         (the audit footnote [61] gap).",
    );
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=SelectableRow paints NO overlay when selected=false — the `if is_selected` guard at selectable_row.rs:275 gates the fill_rect call
#[test]
fn selectable_row_paints_no_overlay_when_unselected() {
    let sampled = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let selected = Signal::<bool>::new(false);
            let row: SelectableRow = openapp_widget::build_arena::paint_build(|| {
                selectable_row(EmptyLeaf).selected(selected)
            });
            render_and_sample(&row, &Theme::light(), 10, 10)
        })
    });
    let expected = (
        SENTINEL_CLEAR.r(),
        SENTINEL_CLEAR.g(),
        SENTINEL_CLEAR.b(),
        SENTINEL_CLEAR.a(),
    );
    assert_pixel_eq(
        sampled,
        expected,
        "P3.7.7 T4 — standalone SelectableRow with selected=false MUST \
         paint NO overlay; sampled pixel equals the raw sentinel \
         backdrop verbatim. A regression that drops the `if is_selected` \
         guard at selectable_row.rs:275 would paint the overlay \
         unconditionally and produce the composite RGB instead.",
    );
}
