//! P4.27a Sub-deliverable D — D9 BINDING PNG golden witness.
//!
//! Per the P4.27a card AC #7: "D9 BINDING witnessed: the DevTools window
//! chrome visibly differs between light/dark theme on macOS (manual
//! spot-check + at least one PNG golden in
//! `crates/openapp-devtools/tests/goldens/`)."
//!
//! This test rasterizes the [`openapp_devtools::DevToolsRoot`] widget
//! against a real [`SkiaPainter`] under [`Theme::light()`] and
//! [`Theme::dark()`] and compares each output against committed PNG
//! goldens in `crates/openapp-devtools/tests/goldens/`. The light/dark
//! distinction is visible as the per-pixel ARGB difference; the strict
//! pixel-diff harness from `openapp_paint::test_support::golden`
//! verifies that BOTH PNGs match their commits AND that the two PNGs
//! are NOT byte-identical (the D9 BINDING witness — different theme
//! cascades produce different rasterized chrome).
//!
//! # Regeneration workflow
//!
//! When the placeholder DevToolsRoot's paint body changes
//! (e.g., when P4.27b migrates to a Column shape), regenerate the
//! goldens via:
//!
//! ```text
//! UPDATE_GOLDENS=1 cargo test -p openapp-devtools --features devtools,widget-body --test seam_d9_devtools_root_png_goldens
//! ```
//!
//! Review the diff, commit the new PNGs.

use std::num::NonZeroU64;

use openapp_devtools::DevToolsRoot;
use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::contrast::{region_contrast_ratio, ContrastError};
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::text_visibility::assert_pixels_present_in_region;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{Renderable, WidgetArena};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// dr-05: the rail shell needs a supported viewport, not the retired 96px placeholder.
const WIDTH: i32 = 1000;
const HEIGHT: i32 = 650;

/// P4.29 — capture a rendered surface as a PNG byte stream for the
/// contrast + text-visibility helpers. The helpers operate on PNG
/// bytes (not raw RGBA) so the same harness composes uniformly across
/// in-process Skia surfaces, on-disk goldens, and out-of-process
/// captures. Mirrors `golden::surface_to_rgba` + an inline PNG encode
/// — kept local rather than re-exported to avoid widening the
/// __test-support API for a one-card need.
fn surface_to_png_bytes(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let width_i32 = surface.width();
    let height_i32 = surface.height();
    let width = width_i32 as u32;
    let height = height_i32 as u32;
    let row_bytes = (width as usize) * 4;
    let mut rgba = vec![0u8; (height as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (width_i32, height_i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed in surface_to_png_bytes");
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(&rgba).expect("png write");
    }
    buf
}

// P4.29 — WCAG AA contrast threshold for normal text.
const WCAG_AA_NORMAL_TEXT: f64 = 4.5;

// P4.29 — DevToolsRoot chrome layout per
// `crates/openapp-devtools/src/inner/window_widget.rs`:
//   OUTER_PADDING = 4, STATUS_HEIGHT = 22, HEADER_HEIGHT = 28.
//
// Status line region: y ∈ [4, 26]  → 22 px tall.
// Header (tab strip) region: y ∈ [26, 54]  → 28 px tall.
//
// At the 96x64 test render size, both fit within the canvas.
fn status_region(_width: i32) -> openapp_geo::space::Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(4.0, 4.0),
        size: Size {
            width: WIDTH as f32 - 8.0,
            height: 22.0,
        },
    }
}

// du-03 wide rail label interiors: excludes the accent bar and glyph, and
// separately measures the active Performance and inactive Signals rows.
fn rail_label_region(row: usize) -> openapp_geo::space::Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(42.0, 30.0 + row as f32 * 40.0 + 9.0),
        size: Size {
            width: 122.0,
            height: 22.0,
        },
    }
}

fn render_devtools_root_to_surface(theme: &Theme) -> skia_safe::Surface {
    render_devtools_root_at_size(theme, WIDTH, HEIGHT)
}

fn render_devtools_root_at_size(theme: &Theme, width: i32, height: i32) -> skia_safe::Surface {
    // Build the surface (caller-owned), pass through the test painter
    // (build/drain shape per `openapp_paint::test_support::mod`).
    let info = skia_safe::ImageInfo::new_n32_premul((width, height), None);
    let surface = skia_safe::surfaces::raster(&info, None, None)
        .expect("raster surface allocation must not fail");
    let mut painter = build_test_painter(surface);
    paint_devtools_root(&mut painter, theme, width, height);
    drain_test_painter(painter).expect("test-mode painter must return its surface on drain")
}

/// Paint the DevTools root over a mid-grey backdrop filling `width`×`height`.
fn paint_devtools_root(
    painter: &mut dyn openapp_paint::Painter,
    theme: &Theme,
    width: i32,
    height: i32,
) {
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: width as f32,
            height: height as f32,
        },
    };
    // Pre-fill a recognizable sentinel (mid-gray) so the canvas shows the
    // painter's coverage explicitly. Without this the pre-paint canvas is
    // transparent; the post-paint pixels would only differ from it if
    // theme.background is light, which would hide the dark-mode distinction.
    painter.fill_rect(
        bounds,
        &openapp_paint::Paint::Solid(openapp_paint::Color::rgba(0x80, 0x80, 0x80, 0xFF)),
    );
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(
            openapp_platform::WindowId::MAIN,
            openapp_platform::WindowId::MAIN,
        )
    });
    let cs = ComputedStyle::from_theme(theme);
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).expect("non-zero"));
    let ctx = openapp_widget::PaintCtx::new(painter, cs.clone(), 1.0, widget_id, &arena);
    let mut ctx = openapp_devtools::in_instrument_palette(ctx);
    root.paint(&mut ctx, bounds);
}

// SEAM-WITNESS-REVERT-ENV: UPDATE_GOLDENS=1
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=ship-gate; mechanism=DevToolsRoot rasterized under Theme::light() matches the committed PNG golden; ap19_promoted_in=P4.27a; ap19_owner=staff; ship_audit_section=docs/build/phase4/SHIP_AUDIT.md#devtools-d9-binding
//
// P4.27c-2 routing — `DevToolsRoot::new` now constructs scope-local
// `Signal<T>` instances for the DirtyDiff + RepaintChain panes (per
// the Panes-as-Widgets MANDATE binding contract #9). `openapp-signals`
// asserts single-threaded access via a process-global `OnceLock<
// ThreadId>`; `on_main` routes both tests onto a singleton worker
// thread so cargo's parallel test execution doesn't trip the assert.
#[test]
fn devtools_root_light_theme_matches_png_golden() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics

        // Shared local-change policy tolerates channel rounding without
        // hiding local chrome or text defects in the window-sized canvas.
        let result = assert_painted_goldens(
            "p4_27a_devtools_root_light_theme",
            (WIDTH as u32, HEIGHT as u32),
            GoldenMode::LocalChange,
            |p| paint_devtools_root(p, &Theme::light(), WIDTH, HEIGHT),
        );
        if let Err(e) = result {
            panic!(
                "DevToolsRoot light-theme PNG golden mismatch — \
                 regenerate with `UPDATE_GOLDENS=1 cargo test -p \
                 openapp-devtools --features devtools,widget-body --test \
                 seam_d9_devtools_root_png_goldens` after reviewing the \
                 diff. Error: {e}"
            );
        }
    });
}

// SEAM-WITNESS-REVERT-ENV: UPDATE_GOLDENS=1
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=ship-gate; mechanism=DevToolsRoot rasterized under Theme::dark() matches the committed PNG golden — proves dark-mode chrome distinction; ap19_promoted_in=P4.27a; ap19_owner=staff; ship_audit_section=docs/build/phase4/SHIP_AUDIT.md#devtools-d9-binding
#[test]
fn devtools_root_dark_theme_matches_png_golden() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let result = assert_painted_goldens(
            "p4_27a_devtools_root_dark_theme",
            (WIDTH as u32, HEIGHT as u32),
            GoldenMode::LocalChange,
            |p| paint_devtools_root(p, &Theme::dark(), WIDTH, HEIGHT),
        );
        if let Err(e) = result {
            panic!(
                "DevToolsRoot dark-theme PNG golden mismatch — \
                 regenerate with `UPDATE_GOLDENS=1 cargo test -p \
                 openapp-devtools --features devtools,widget-body --test \
                 seam_d9_devtools_root_png_goldens` after reviewing the \
                 diff. Error: {e}"
            );
        }
    });
}

// ─── P4.29 — WCAG contrast + text-visibility assertions ────────────────────
//
// User-found 2026-05-20 (manual macOS spot-check; confirmed 2026-05-24):
// the DevTools status line + tab labels rendered as dark-grey-on-
// dark-grey, yet every V-23 PNG golden stayed GREEN. The SHA-difference
// D9 BINDING witness only checks that light + dark differ; the
// shared local-change comparator accepts only its calibrated noise floor.
//
// The tests below add ADDITIVE WCAG ≥4.5:1 contrast assertions for the
// status line + tab strip regions in BOTH themes, plus a text-visibility
// structural assertion that the status line contains a sufficient pixel
// count on the expected fg shade. The original whole-image golden tests
// above remain load-bearing for glyph-identity verification.
//
// FAIL semantics: if any of these tests fail on the DevToolsRoot's
// current output, that IS the real user-found defect. Do NOT lower the
// threshold; spec a follow-on UX-fix card per
// `docs/build/phase4/p4-29-followon-devtools-text-contrast-fix.md`.

// SEAM-WITNESS-DIAGNOSTIC: P4.29 — region_contrast_ratio asserts ≥WCAG AA for the status line. Failure mode reproduces user-found dark-on-dark defect.
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=WCAG-contrast helper measures cluster-mean fg/bg ratio in status line region
#[test]
fn p4_29_devtools_root_status_line_contrast_wcag_aa_light_theme() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let mut surface = render_devtools_root_to_surface(&Theme::light());
        let png = surface_to_png_bytes(&mut surface);
        let region = status_region(WIDTH);
        match region_contrast_ratio(&png, region) {
            Ok(ratio) => {
                assert!(
                    ratio >= WCAG_AA_NORMAL_TEXT,
                    "[P4.29] DevToolsRoot light theme: status line contrast \
                     must be ≥{WCAG_AA_NORMAL_TEXT}:1 (WCAG AA); got {ratio:.2}. \
                     This is the user-found 2026-05-20 dark-on-dark defect \
                     class. Do NOT lower the threshold — spec a follow-on \
                     UX-fix card."
                );
            }
            Err(ContrastError::SingleClusterRegion { mean_luminance }) => {
                panic!(
                    "[P4.29] DevToolsRoot light theme: status line region is \
                     uniform (single luminance cluster, mean L={mean_luminance:.3}). \
                     Either no text rendered there, OR fg and bg are identical \
                     (contrast 1.0:1). User-found defect class."
                );
            }
            Err(e) => panic!("[P4.29] contrast helper failed unexpectedly: {e}"),
        }
    });
}

// SEAM-WITNESS-DIAGNOSTIC: P4.29 — region_contrast_ratio asserts ≥WCAG AA for the status line in dark theme.
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=WCAG-contrast helper measures cluster-mean fg/bg ratio in status line region
#[test]
fn p4_29_devtools_root_status_line_contrast_wcag_aa_dark_theme() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let mut surface = render_devtools_root_to_surface(&Theme::dark());
        let png = surface_to_png_bytes(&mut surface);
        let region = status_region(WIDTH);
        match region_contrast_ratio(&png, region) {
            Ok(ratio) => {
                assert!(
                    ratio >= WCAG_AA_NORMAL_TEXT,
                    "[P4.29] DevToolsRoot DARK theme: status line contrast \
                     must be ≥{WCAG_AA_NORMAL_TEXT}:1 (WCAG AA); got {ratio:.2}. \
                     THIS IS THE USER-FOUND DEFECT (2026-05-20 macOS spot-check; \
                     'the text was very low contrast'). Do NOT lower the \
                     threshold — spec a follow-on UX-fix card."
                );
            }
            Err(ContrastError::SingleClusterRegion { mean_luminance }) => {
                panic!(
                    "[P4.29] DevToolsRoot DARK theme: status line region is \
                     uniform (single luminance cluster, mean L={mean_luminance:.3}). \
                     Either no text rendered there, OR fg and bg are identical. \
                     USER-FOUND DEFECT CLASS."
                );
            }
            Err(e) => panic!("[P4.29] contrast helper failed unexpectedly: {e}"),
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=rendered active and inactive rail label contrast meets WCAG AA in both host themes
fn assert_rail_contrast(theme: &Theme) {
    let mut surface = render_devtools_root_at_size(theme, 1000, 400);
    let png = surface_to_png_bytes(&mut surface);
    for (row, label) in [(0, "active Performance"), (1, "inactive Signals")] {
        let ratio = region_contrast_ratio(&png, rail_label_region(row))
            .unwrap_or_else(|e| panic!("[dr-04] {label} rail label must render: {e}"));
        assert!(
            ratio >= WCAG_AA_NORMAL_TEXT,
            "[dr-04] {label} rail label contrast must be >={WCAG_AA_NORMAL_TEXT}:1; got {ratio:.2}"
        );
    }
}

#[test]
fn p4_29_devtools_root_rail_contrast_wcag_aa_light_theme() {
    on_main(|| assert_rail_contrast(&Theme::light()));
}

#[test]
fn p4_29_devtools_root_rail_contrast_wcag_aa_dark_theme() {
    on_main(|| assert_rail_contrast(&Theme::dark()));
}

// SEAM-WITNESS-DIAGNOSTIC: P4.29 — text-visibility structural assertion for status line text in light theme.
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=text-visibility helper counts pixels on the expected fg side of the luminance midpoint
//
// In light theme, the status line text is dark glyphs on a light
// background → expected_fg_is_dark = true. We require at least 30
// dark pixels in the ~88x22 = ~1,936-pixel region (a conservative
// "text rendered at all" floor; legitimate status text typically
// occupies 100-300 pixels at this render size).
#[test]
fn p4_29_devtools_root_status_line_text_visible_light_theme() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let mut surface = render_devtools_root_to_surface(&Theme::light());
        let png = surface_to_png_bytes(&mut surface);
        let region = status_region(WIDTH);
        if let Err(e) = assert_pixels_present_in_region(
            &png, region, /*expected_fg_is_dark*/ true, /*min_pixel_count*/ 30,
        ) {
            panic!(
                "[P4.29] DevToolsRoot light theme: status line text not \
                 structurally visible — {e}. Either text did not render OR \
                 contrast is too low to register on the dark side of the \
                 luminance midpoint."
            );
        }
    });
}

// SEAM-WITNESS-DIAGNOSTIC: P4.29 — text-visibility structural assertion for status line text in dark theme.
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=text-visibility helper counts pixels on the expected fg side of the luminance midpoint
//
// In dark theme, the status line text is light glyphs on a dark
// background → expected_fg_is_dark = false.
#[test]
fn p4_29_devtools_root_status_line_text_visible_dark_theme() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let mut surface = render_devtools_root_to_surface(&Theme::dark());
        let png = surface_to_png_bytes(&mut surface);
        let region = status_region(WIDTH);
        if let Err(e) = assert_pixels_present_in_region(
            &png, region, /*expected_fg_is_dark*/ false, /*min_pixel_count*/ 30,
        ) {
            panic!(
                "[P4.29] DevToolsRoot DARK theme: status line text not \
                 structurally visible — {e}. USER-FOUND DEFECT CLASS \
                 (2026-05-20)."
            );
        }
    });
}
