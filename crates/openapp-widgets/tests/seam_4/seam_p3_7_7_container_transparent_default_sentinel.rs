//! **P3.7.7 — Container × Theme Matrix-1 closure (T1).**
//!
//! Transparent-default sentinel — a Container with no `.background(...)`
//! call paints NOTHING over its bounds; the parent backdrop shows
//! through. This invariant holds under BOTH `Theme::light()` and
//! `Theme::dark()` because the Container constructor sets the
//! background to `MaybeSignal::value(Paint::TRANSPARENT)` (a fully-
//! transparent `Paint::Solid` per
//! `crates/openapp-widgets/src/container.rs:130`); the paint body's
//! `is_fully_transparent` short-circuit at `container.rs:312-314`
//! skips the `fill_rrect` call entirely.
//!
//! Matrix 1 row `Container × Theme` was `◐ 1 [12]` pre-Phase-3.7
//! (audit footnote [12] notes "no direct cross-theme pin — only
//! inherits from `seam_d3_l5_per_widget_per_theme_pixel_color.rs`
//! cascade backdrop, transparent default per ARCH §8.2"). P3.7.7
//! promotes the cell to `✓` via this direct cross-theme witness.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! GREEN-on-landing. The `Paint::TRANSPARENT` short-circuit lives in
//! `container.rs:312-314` since P3.5.3; this test makes the contract
//! explicit at the per-theme axis (the audit's gap was the lack of a
//! direct cross-theme pin, not a missing implementation).
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert the `Paint::TRANSPARENT` default at `container.rs:130` to
//!   `Paint::Solid(theme.background)` (or any non-transparent paint)
//!   → both tests panic on the pixel-equality assertion (the sampled
//!   pixel diverges from the sentinel backdrop).
//! - Revert the `is_fully_transparent` short-circuit at
//!   `container.rs:312-314` → the container's `fill_rrect` fires with
//!   `Paint::TRANSPARENT`, the rasterizer alpha-blends 0%-alpha
//!   overlay (no change) over the sentinel — same pass, but the
//!   short-circuit invariant is no longer load-bearing for the
//!   render-cost contract documented in `container.rs:90-103`. The
//!   pixel assertion still passes; the load-bearing surface for the
//!   short-circuit is `has_background_for_test` (see
//!   `container.rs:558` rustdoc) which is exercised by
//!   `seam_p3_5_3_container_background_reactive.rs`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::Theme;
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{container, Container};
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Surface + render harness ─────────────────────────────────────────────

const SURFACE_W: i32 = 80;
const SURFACE_H: i32 = 40;
const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// A known, distinctive sentinel fill applied to the surface BEFORE
/// the Container paints. If the Container's transparent-default
/// invariant holds, the sampled pixel inside the Container's bounds
/// equals this sentinel verbatim.
const SENTINEL_BACKDROP: Color = Color::rgba(0x44, 0xCC, 0x88, 0xFF);

/// Render `widget` over a sentinel-filled surface under `theme`,
/// sample a pixel inside the widget's bounds, return the RGBA tuple.
fn render_and_sample<W: Renderable + ?Sized>(
    widget: &W,
    theme: &Theme,
    sample_x: i32,
    sample_y: i32,
) -> (u8, u8, u8, u8) {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    // Step 1: fill the backdrop with the sentinel color (NOT the
    // theme's background — we want a distinctive sentinel that
    // diverges from ANY plausible theme-derived fill so a regression
    // is unambiguous).
    painter.fill_rect(BOUNDS, &Paint::Solid(SENTINEL_BACKDROP));

    // Step 2: paint the widget under the theme's cascade.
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
        widget.paint(&mut ctx, BOUNDS);
    }

    // Step 3: read the painted surface back as canonical RGBA8888.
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

/// ±2 per-channel tolerance for Skia premul-roundtrip rounding.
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

// ═══════════════════════════════════════════════════════════════════════
// T1 — light theme — transparent-default sentinel
// ═══════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=Container background paint preserves parent backdrop — transparent-default invariant under Theme::light() + Theme::dark()
#[test]
fn container_preserves_parent_backdrop_under_light_theme() {
    let c: Container = container();
    let sampled = render_and_sample(&c, &Theme::light(), SURFACE_W / 2, SURFACE_H / 2);
    let expected = (
        SENTINEL_BACKDROP.r(),
        SENTINEL_BACKDROP.g(),
        SENTINEL_BACKDROP.b(),
        SENTINEL_BACKDROP.a(),
    );
    assert_pixel_eq(
        sampled,
        expected,
        "P3.7.7 T1 — Container with no .background(...) call must paint \
         NOTHING over its bounds under Theme::light(). The constructor \
         default (Paint::TRANSPARENT) + the is_fully_transparent \
         short-circuit (container.rs:312-314) skip the fill_rrect call \
         entirely, so the sentinel backdrop shows through verbatim. \
         A delta means a regression introduced an unintended default \
         fill (or removed the short-circuit AND the Paint::TRANSPARENT \
         default — both are individually load-bearing for this \
         invariant per the AP#18 analysis at file-head).",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// T1b — dark theme — transparent-default sentinel
// ═══════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=Container background paint preserves parent backdrop under Theme::dark()
#[test]
fn container_preserves_parent_backdrop_under_dark_theme() {
    let c: Container = container();
    let sampled = render_and_sample(&c, &Theme::dark(), SURFACE_W / 2, SURFACE_H / 2);
    let expected = (
        SENTINEL_BACKDROP.r(),
        SENTINEL_BACKDROP.g(),
        SENTINEL_BACKDROP.b(),
        SENTINEL_BACKDROP.a(),
    );
    assert_pixel_eq(
        sampled,
        expected,
        "P3.7.7 T1 — Container with no .background(...) call must paint \
         NOTHING over its bounds under Theme::dark() (same invariant as \
         light, because the constructor default is Paint::TRANSPARENT \
         independent of theme cascade — the cascade root's background \
         is NOT auto-applied to Container's background field per ARCH \
         §8.2). The sentinel backdrop shows through verbatim under \
         both themes; cross-theme delta MUST be zero.",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// T1c — cross-theme byte-identical pin
// ═══════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=Container transparent-default sentinel pixel is BYTE-IDENTICAL across Theme::light() and Theme::dark() — the theme cascade does NOT auto-promote into the Container's default background field
#[test]
fn container_transparent_default_byte_identical_across_themes() {
    let c_light: Container = container();
    let light_px = render_and_sample(&c_light, &Theme::light(), SURFACE_W / 2, SURFACE_H / 2);
    let c_dark: Container = container();
    let dark_px = render_and_sample(&c_dark, &Theme::dark(), SURFACE_W / 2, SURFACE_H / 2);
    assert_eq!(
        light_px, dark_px,
        "P3.7.7 T1 cross-theme delta — light pixel {light_px:?} and dark \
         pixel {dark_px:?} MUST be byte-identical. A non-zero delta \
         means the Container's default background is theme-dependent \
         (a regression — the documented contract per container.rs:90-130 \
         is `MaybeSignal::value(Paint::TRANSPARENT)` regardless of \
         theme cascade)."
    );
}
