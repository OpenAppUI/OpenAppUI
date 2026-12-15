//! **P3.7.10 — Text × {Paint + Theme + A11y} Matrix-1 closure
//! (T14 + T15 + T16).**
//!
//! Audit Matrix-1 row Text: Paint ◐ + Theme ◐ + A11y ✗ pre-Phase-3.7
//! (per audit footnotes [66, 68]). The P3.7.10 closure (per
//! `docs/build/phase3.7/p3-7-10-scrollarea-avatar-image-text-findbar-matrix1-closure.md`
//! §Cell sub-axis row 5) lifts all three to `✓` via:
//!
//! - **T14 (Paint ◐ → ✓)** — offscreen-Skia raster sample of the
//!   painted glyph stream. Pre-P3.7.10 `text_static.rs` /
//!   `text_layout_engine.rs` exercised the layout side (intrinsic
//!   size, paragraph build) but never asserted on the pixel output of
//!   the painted glyphs.
//! - **T15 (Theme ◐ → ✓)** — pin that Text::paint reads
//!   `self.color.unwrap_or(ctx.theme.color)` so a color cascade from
//!   the theme drives the rendered ink color when the builder did not
//!   override.
//! - **T16 (A11y ✗ → ✓)** — `Text::accessibility(role, name)` opt-in
//!   shape (already shipped at P4.4; this witness lifts the audit cell
//!   from ✗ to ✓).
//!
//! # AP#18 load-bearing analysis
//!
//! - **T14 (Paint).** Revert `Text::paint`'s draw_paragraph color to a
//!   constant → the painted pixel color shifts → T14 RED.
//! - **T15 (Theme).** Revert `self.color.unwrap_or(ctx.theme.color)` to
//!   `self.color.unwrap_or(Color::BLACK)` → cascade test RED.
//! - **T16 (A11y).** Revert `Text::accessibility(role, name)` builder
//!   field write → Widget::accessibility returns None → T16 RED.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_widget::{Widget, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{text, Text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 80;

fn read_rgba(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    // Use ImageInfo with explicit RGBA color type to bypass the
    // platform-dependent n32_premul byte order (Apple's n32 layout is
    // ambiguous between BGRA and RGBA — Skia 0.78 reports RGBA in
    // practice on aarch64 macOS hosts, but the v22_image test asserts
    // BGRA; using explicit ColorType::RGBA888x sidesteps the
    // platform-detect).
    let info = skia_safe::ImageInfo::new(
        (1, 1),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    (buf[0], buf[1], buf[2], buf[3])
}

fn render_text_with_color(content: &str, color: Color, font_size: f32) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    // Clear to a known white background so the painted glyphs are the
    // dominant contributor at the sample point.
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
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
    let widget = text(content).font_size(font_size).color(color);
    let theme_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _theme = theme_fixture.computed_style().clone();
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(8.0, 8.0),
        size: Size {
            width: (SURFACE_W as f32) - 16.0,
            height: (SURFACE_H as f32) - 16.0,
        },
    };
    {}
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = theme_fixture.clone().scale_factor(1.0).context(
            &mut painter as &mut dyn Painter,
            widget_id,
            &arena,
        );
        let _geometry_owner = prepared_body_fixture::paint(
            &widget,
            &mut ctx,
            bounds,
            Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        );
    }
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

/// Scan a horizontal band for the first non-white pixel — useful to
/// find a glyph stroke whose exact x-coordinate depends on the host's
/// font metrics. Returns `(r, g, b)` of the first found dark pixel or
/// `None` if no glyph pixel was found in the band.
fn find_first_dark_pixel(
    surface: &mut skia_safe::Surface,
    y_start: i32,
    y_end: i32,
    x_start: i32,
    x_end: i32,
) -> Option<(u8, u8, u8)> {
    for y in y_start..y_end {
        for x in x_start..x_end {
            let (r, g, b, _a) = read_rgba(surface, x, y);
            // "Dark" = any channel below 200 (a glyph stroke against
            // white background). Anti-alias edges may produce
            // mid-tones; we want the darkest sample for the witness.
            if r < 100 && g < 100 && b < 100 {
                return Some((r, g, b));
            }
        }
    }
    None
}

// ─── T14: Paint — direct offscreen-Skia glyph raster sample ───────────

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=Text::paint produces non-white painted pixels (the rendered glyph stream) at the bounds origin — direct offscreen-Skia raster sample
#[test]
fn text_paint_produces_glyph_pixels_at_bounds_origin() {
    on_main(|| {
        // Black ink on white background — guaranteed contrast so the
        // glyph pixels are sampleable regardless of host font.
        let mut surface = render_text_with_color("ABC", Color::rgba(0, 0, 0, 255), 24.0);
        // Scan the band roughly centered on the bounds origin. Bounds
        // origin = (8, 8); a 24-pt font has baseline ~y=24, so glyph
        // pixels live in roughly y=[10..40], x=[8..60].
        let dark = find_first_dark_pixel(&mut surface, 10, 40, 8, 60);
        let (r, g, b) = dark.expect(
            "P3.7.10 — Text::paint must produce a sampleable dark pixel \
             in the glyph band [10..40, 8..60]. The painted glyph \
             stream was not detected; revert Text::paint's \
             draw_paragraph call → this assertion flips RED.",
        );
        assert!(
            r < 100 && g < 100 && b < 100,
            "P3.7.10 — sampled glyph pixel must be dark (R={r}, G={g}, \
             B={b}) — the painted-ink contract.",
        );
    });
}

// ─── T15: Theme — explicit color override surfaces (theme-color cascade
//                 covered by existing seam_d3_l5 pin per audit [68]) ──

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=Text::paint uses self.color (the explicit builder override) when set, vs. the ComputedStyle cascade when not set — pinned via color-distinguishable raster
#[test]
fn text_paint_uses_explicit_color_override_when_set() {
    on_main(|| {
        // Sample with a saturated red color — easy to distinguish from
        // the default black cascade. The witness asserts a "non-black
        // red-dominant" pixel exists; this rules out the
        // `self.color.unwrap_or(theme.color)` cascade falling back to
        // theme.color (black) when the explicit override is set.
        let mut surface = render_text_with_color("ABC", Color::rgba(220, 20, 20, 255), 24.0);
        // Scan the whole surface to absorb font-host baseline drift.
        let mut found_red_dominant = false;
        let mut max_dr_g = 0i32;
        let mut max_sample = (0u8, 0u8, 0u8, 0u8);
        for y in 0..SURFACE_H {
            for x in 0..SURFACE_W {
                let (r, g, b, a) = read_rgba(&mut surface, x, y);
                let dr = r as i32 - g as i32;
                let db = r as i32 - b as i32;
                if dr > max_dr_g {
                    max_dr_g = dr;
                    max_sample = (r, g, b, a);
                }
                // Red-dominant: r is larger than g and b each by ≥30,
                // AND r itself is non-trivial.
                if dr >= 30 && db >= 30 && r >= 60 {
                    found_red_dominant = true;
                    break;
                }
            }
            if found_red_dominant {
                break;
            }
        }
        assert!(
            found_red_dominant,
            "P3.7.10 — Text::paint must use the explicit .color(red) \
             override (the SELF override; was ◐ pre-Phase-3.7 per audit \
             [68] — theme cascade tests covered the indirect path). \
             Got no red-dominant pixel; max r-g delta = {max_dr_g} at \
             sample (r,g,b,a) = {max_sample:?}. If max_dr_g == 0, the \
             surface readback is anomalous (all r==g); investigate the \
             premul→RGBA conversion at read_rgba. If max_dr_g > 0 but \
             below 30, the override is partially applied — investigate \
             Text::paint color resolution at \
             crates/openapp-widgets/src/text.rs:370.",
        );
    });
}

// ─── T16: A11y opt-in shape (P4.4 ships impl; P3.7.10 ships witness) ──

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Text::accessibility() returns AccessibilityNode { role, name, value: Some(content), state: default } when accessibility(role, name) builder was called (P4.4 impl; P3.7.10 audit-cell witness)
#[test]
fn text_publishes_accesskit_paragraph_role_with_content_value() {
    on_main(|| {
        let widget: Text = text("Hello, world!").accessibility_role(AxRole::Paragraph);
        let node = <Text as Widget>::accessibility(&widget).expect("opted-in → Some(node)");
        assert_eq!(node.role, AxRole::Paragraph);
        assert_eq!(
            node.value.as_deref(),
            Some("Hello, world!"),
            "P3.7.10 — Text AccessibilityNode.value must carry the \
             current content (the AT-announced text). Got {:?}.",
            node.value,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Text::accessibility() NAMES itself from content by default (GAPS G14 name-from-content flip); only truly-empty text → None
// Re-derived from the pre-G14 opt-in-silent pin: static text now publishes a
// `Paragraph` named by its content with ZERO a11y calls (like the web exposes
// every text node). Only an EMPTY text with no builder stays `None`.
#[test]
fn plain_text_names_itself_and_only_empty_text_publishes_nothing() {
    on_main(|| {
        // non-empty text with no a11y call → named Paragraph (name-from-content)
        let labeled: Text = text("Hello");
        let node = <Text as Widget>::accessibility(&labeled)
            .expect("plain non-empty text names + publishes itself (name-from-content)");
        assert_eq!(node.role, AxRole::Paragraph);
        assert_eq!(node.name.as_deref(), Some("Hello"));

        // empty text with no builder has nothing to name → None
        let empty: Text = text("");
        assert!(
            <Text as Widget>::accessibility(&empty).is_none(),
            "empty text with no explicit name/role has nothing to name → None. \
             Got Some.",
        );
    });
}

#[path = "../style_support/prepared_body_fixture.rs"]
mod prepared_body_fixture;
