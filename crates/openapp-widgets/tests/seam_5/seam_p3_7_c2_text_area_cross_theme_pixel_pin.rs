//! **P3.7.6 — TextArea × Theme Matrix-1 closure (T2).**
//!
//! Direct cross-theme pixel pin for TextArea (not transitive via the
//! TextField cascade per audit footnote `[44]`). Matrix 1 row `TextArea
//! × Theme` was `◐ 1 [44]` pre-Phase-3.7 — the existing
//! `seam_d3_l5_per_widget_per_theme_pixel_color.rs` explicitly declined
//! to credit TextArea as ✓ via the module header note (lines 88-91):
//! *"TextArea — Uses the same TextFieldTheme::light() cascade as
//! TextField (a separate test would duplicate the TextField per-theme
//! pins with no additional coverage)."* P3.7.6 lifts this to `✓` by
//! pinning the TextArea-specific raster pixel.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! Production state (Phase 5.7 p57-11/D8): `TextArea` paints
//! `TextFieldTheme::light().base.background = NEUTRAL_SURFACE_WHITE` by
//! default and swaps in `TextFieldTheme::dark().base.background =
//! NEUTRAL_SURFACE_DARK` when the resolved theme's AUTHORITATIVE mode is
//! dark (`ctx.app_theme().is_dark()`) + `theme_default_styles == true`.
//! (Pre-p57-11 this discriminator was the eradicated luminance guess
//! `is_dark_cascade(ctx.theme)`; the harness now attaches the resolved
//! `Theme` to `PaintCtx` so the dark cell reads the fact — the sampled
//! pixels are byte-identical, NOT a re-bless.) Design intent matches
//! production exactly → GREEN-on-landing per the Phase 3.7 D1 BINDING for
//! Wave C coverage tests.
//!
//! # Wave A.A1 palette discipline
//!
//! Per the C2 maker brief: *"all pixel-pin assertions MUST reference
//! `palette::*` constants (no literal RGB)."* This file imports
//! `openapp_style::palette::{NEUTRAL_SURFACE_WHITE, NEUTRAL_SURFACE_DARK}`
//! per Wave A.A1's landed palette promotion.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `text_area.rs` paint body to ignore the
//!   `ctx.app_theme().is_dark()` swap → light + dark pixels would
//!   match → the dark test panics (expected NEUTRAL_SURFACE_DARK, got
//!   NEUTRAL_SURFACE_WHITE).
//! - Revert the base style cascade altogether → both tests panic
//!   (pixel stays at sentinel-clear).
//!
//! The two halves (light + dark) are individually load-bearing.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::SignalScope;
use openapp_style::palette::{NEUTRAL_SURFACE_DARK, NEUTRAL_SURFACE_WHITE};
use openapp_style::{ComputedStyle, Theme};
use openapp_text::EditHistory;
use openapp_widget::{PaintCtx, WidgetArena};
use openapp_widgets::text_area;
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

// ─── Surface dimensions + render harness (mirrors seam_d3_l5_*) ────────

const SURFACE_W: i32 = 400;
const SURFACE_H: i32 = 300;
const FULL_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// Cleared-background sentinel — uniformly not-equal to any widget's
/// painted color. Mirrors `seam_d3_l5_per_widget_per_theme_pixel_color.rs`
/// SENTINEL_CLEAR for visual parity in failure diagnostics.
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

fn render_and_sample<W: openapp_widget::Widget>(
    widget: &W,
    bounds: Rect,
    theme: &Theme,
    sample_x: i32,
    sample_y: i32,
) -> (u8, u8, u8, u8) {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

    let computed = ComputedStyle::from_theme(theme);
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            computed.clone(),
            1.0,
            widget_id,
            &arena,
        );
        // P5.7 p57-11 HARNESS ATTACH (D8b — NOT a golden re-bless): feed
        // the resolved `Theme` so the converted TextArea default-style
        // dark-swap discriminator (`ctx.app_theme().is_dark()`) reads the
        // AUTHORITATIVE mode (dark cell → NEUTRAL_SURFACE_DARK). Without
        // it, `app_theme()` falls back to the `LazyLock` LIGHT default and
        // the dark cell would flip to NEUTRAL_SURFACE_WHITE. The sampled
        // pixel values stay byte-identical (guess==fact on built-ins).
        ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
        let _geometry_owner = prepared_body_fixture::paint(
            widget,
            &mut ctx,
            bounds,
            Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        );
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

fn rgba_tuple(c: Color) -> (u8, u8, u8, u8) {
    (c.r(), c.g(), c.b(), c.a())
}

fn assert_pixel_eq(sampled: (u8, u8, u8, u8), expected: (u8, u8, u8, u8), context: &str) {
    let (sr, sg, sb, sa) = sampled;
    let (er, eg, eb, ea) = expected;
    // Tolerance ±2 per channel — same as seam_d3_l5_* to absorb Skia
    // premul-roundtrip rounding.
    let tol = 2_i32;
    let dr = (sr as i32 - er as i32).abs();
    let dg = (sg as i32 - eg as i32).abs();
    let db = (sb as i32 - eb as i32).abs();
    let da = (sa as i32 - ea as i32).abs();
    assert!(
        dr <= tol && dg <= tol && db <= tol && da <= tol,
        "{}: sampled (R,G,B,A) = ({}, {}, {}, {}) but expected ({}, {}, {}, {}) (tol ±{})",
        context,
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

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=TextArea Renderable::paint reads TextFieldTheme::light().base.background producing NEUTRAL_SURFACE_WHITE pixel under Theme::light() — direct offscreen-Skia sample mirrors seam_d3_l5_per_widget_per_theme_pixel_color.rs::text_field_paints_hardcoded_text_field_theme_light_under_light pattern but applied to TextArea (NOT transitive via TextField per audit footnote [44])
#[test]
fn text_area_paints_text_field_theme_under_light() {
    let expected = rgba_tuple(NEUTRAL_SURFACE_WHITE);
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
            let ta = text_area(EditHistory::new(openapp_text::GapBuffer::new())).build();
            let theme = Theme::light();
            render_and_sample(&ta, FULL_BOUNDS, &theme, 200, 150)
        })
    });
    assert_pixel_eq(
        sampled,
        expected,
        "TextArea under Theme::light() — paints TextFieldTheme::light().base.background \
         (palette::NEUTRAL_SURFACE_WHITE = 0xFFFFFFFF). \
         Direct TextArea pixel pin per P3.7.6 (NOT transitive via TextField cascade).",
    );
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=TextArea Renderable::paint honors the authoritative ctx.app_theme().is_dark() mode (Phase 5.7 p57-11/D8; harness-attached resolved Theme) swapping in TextFieldTheme::dark().base.background = NEUTRAL_SURFACE_DARK under Theme::dark() when theme_default_styles flag is set
#[test]
fn text_area_paints_text_field_theme_under_dark() {
    let expected = rgba_tuple(NEUTRAL_SURFACE_DARK);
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
            let ta = text_area(EditHistory::new(openapp_text::GapBuffer::new())).build();
            let theme = Theme::dark();
            render_and_sample(&ta, FULL_BOUNDS, &theme, 200, 150)
        })
    });
    assert_pixel_eq(
        sampled,
        expected,
        "TextArea under Theme::dark() — paints TextFieldTheme::dark().base.background \
         (palette::NEUTRAL_SURFACE_DARK = 0x2C2C2E) per-paint via the authoritative \
         ctx.app_theme().is_dark() mode read (Phase 5.7 p57-11/D8; harness-attached \
         resolved Theme). \
         Direct TextArea pixel pin per P3.7.6 (NOT transitive via TextField cascade).",
    );
}

#[path = "../style_support/prepared_body_fixture.rs"]
mod prepared_body_fixture;
