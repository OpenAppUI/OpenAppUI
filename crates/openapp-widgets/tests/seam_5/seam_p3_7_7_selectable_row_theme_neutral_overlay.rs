//! **P3.7.7 — SelectableRow × Theme Matrix-1 closure (T7).**
//!
//! Cross-theme overlay-color invariant pin. Matrix 1 row
//! `SelectableRow × Theme` was `◐ 1 [63]` pre-Phase-3.7 (audit
//! footnote [63] credits ◐ only transitively — "const is theme-
//! neutral (alpha overlay)"). P3.7.7 promotes the cell to `✓` via
//! this STANDALONE cross-theme witness.
//!
//! # The invariant — INVERTED by card `w3-03` (owner ruling)
//!
//! Pre-w3-03 this pinned that the selection overlay was THEME-BLIND (one
//! `const` grey `#8E8E93 @ 0x26` under every theme). The owner ruled the
//! opposite: a selection is a ROLE, so a brand recolours every selection
//! alike. A selected SelectableRow (never focused) now paints the quiet
//! selected-row fill, `defaults::selected_row(theme, false)` — the theme's
//! inactive selection (each theme's page ink at 0x18) — so the same row under
//! `Theme::light()` and `Theme::dark()` paints each theme's OWN tint, and the
//! two differ.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert the fill to a theme-blind constant → the per-theme witnesses and
//!   the "light ≠ dark" witness panic.
//! - Read the wrong role (e.g. `neutral_fill` of the other mode) → a
//!   per-theme witness panics.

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

// ─── EmptyLeaf — child for SelectableRow ──────────────────────────────────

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

// ─── Main-thread worker ────────────────────────────────────────────────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

const SURFACE_W: i32 = 100;
const SURFACE_H: i32 = 40;
const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};
const SENTINEL: Color = Color::rgba(0x33, 0x77, 0xBB, 0xFF);

fn render_and_sample(
    widget: &dyn Widget,
    theme: &Theme,
    sample_x: i32,
    sample_y: i32,
) -> (u8, u8, u8, u8) {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    painter.fill_rect(BOUNDS, &Paint::Solid(SENTINEL));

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

/// The stock selected-row fill under `theme` (card `w3-03`): the quiet
/// inactive selection — the page ink at the owner's 0x18, translucent —
/// composited over the sentinel.
fn expected_fill(theme: &Theme) -> (u8, u8, u8, u8) {
    let fill = theme.derived_selection_inactive().resolve(theme);
    let a = f32::from(fill.a()) / 255.0;
    let ch = |o: u8, b: u8| (f32::from(o) * a + f32::from(b) * (1.0 - a)).round() as u8;
    (
        ch(fill.r(), SENTINEL.r()),
        ch(fill.g(), SENTINEL.g()),
        ch(fill.b(), SENTINEL.b()),
        0xFF,
    )
}

// SEAM-TEST-TAXONOMY: cell=D3×L2; kind=mechanism-witness; mechanism=SelectableRow's selected fill is each theme's quiet inactive selection (card w3-03 inverted the theme-blind pin)
#[test]
fn selectable_row_selected_fill_is_each_themes_quiet_selection() {
    let (light_px, dark_px) = on_main(|| {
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

            let sel_light = Signal::<bool>::new(true);
            let row_light: SelectableRow = openapp_widget::build_arena::paint_build(|| {
                selectable_row(EmptyLeaf).selected(sel_light)
            });
            let light = render_and_sample(&row_light, &Theme::light(), 10, 10);

            let sel_dark = Signal::<bool>::new(true);
            let row_dark: SelectableRow = selectable_row(EmptyLeaf).selected(sel_dark);
            let dark = render_and_sample(&row_dark, &Theme::dark(), 10, 10);

            (light, dark)
        })
    });

    let tol = 2_i32;
    let close = |a: (u8, u8, u8, u8), b: (u8, u8, u8, u8)| {
        (a.0 as i32 - b.0 as i32).abs() <= tol
            && (a.1 as i32 - b.1 as i32).abs() <= tol
            && (a.2 as i32 - b.2 as i32).abs() <= tol
            && (a.3 as i32 - b.3 as i32).abs() <= tol
    };
    let (light_want, dark_want) = (
        expected_fill(&Theme::light()),
        expected_fill(&Theme::dark()),
    );
    assert!(
        close(light_px, light_want),
        "w3-03 — a selected row under Theme::light() paints its quiet inactive fill: \
         got {light_px:?}, want {light_want:?} (tol ±{tol})"
    );
    assert!(
        close(dark_px, dark_want),
        "w3-03 — a selected row under Theme::dark() paints its quiet inactive fill: \
         got {dark_px:?}, want {dark_want:?} (tol ±{tol})"
    );
    assert!(
        !close(light_px, dark_px),
        "w3-03 — the selection is a ROLE: light {light_px:?} and dark {dark_px:?} must \
         differ (a theme-blind constant would paint both alike)"
    );
}
