//! **The rendered-pixel contrast APPLICATION PATTERN.**
//!
//! This is the single home for the *capture → region → assert-per-theme*
//! contrast shape. It does **NOT** re-implement
//! the WCAG math — that lives once at
//! `openapp_paint::test_support::contrast::region_contrast_ratio`
//! (`contrast.rs:194`). This shim codifies the CALL SHAPE so the
//! contrast checks (text, focus ring, tint accents) all sample real
//! composited paint output identically:
//!
//! 1. Render the target to a real surface (test painter for widget-level;
//!    `HeadlessHarness` framebuffer for production-shape chrome).
//! 2. Encode to PNG bytes ([`surface_to_png_bytes`] /
//!    [`framebuffer_to_png_bytes`]) — mirrors the canonical golden-test
//!    `surface_to_png_bytes` shim so the same harness composes uniformly across in-process Skia
//!    surfaces and through-runtime framebuffers.
//! 3. Define the sub-region rectangle for the fg/bg pair under test.
//! 4. Call `region_contrast_ratio(&png, region)`; on `Ok(ratio)` assert
//!    `ratio >= 4.5`; on `Err(SingleClusterRegion { .. })` FAIL (a uniform
//!    region means no text rendered — pair with
//!    `assert_pixels_present_in_region` to distinguish "no glyphs" from
//!    "no contrast").
//! 5. Run the assertion in **each** theme separately (`Theme::light()` AND
//!    `Theme::dark()`) — the per-theme floor is the whole point; a
//!    per-theme pass is NOT implied by "the two themes differ".
//!
//! # Shared, not re-derived
//!
//! The focus-ring legibility and tint-accent checks use THIS
//! pattern; they do NOT re-derive a contrast helper. The two public entry points are
//! [`assert_region_contrast_at_least`] (the contrast + text-presence
//! pair) and the two PNG-capture legs above.
//!
//! # No false-green
//!
//! Every caller of [`assert_region_contrast_at_least`] gets a uniform-
//! region rejection for free — a `SingleClusterRegion` (no text rendered
//! at all) cannot masquerade as a pass; it panics with the "no text"
//! diagnostic. "pixels differ" / `d > 0` is never accepted as a contrast
//! claim anywhere this pattern is used.

#![allow(dead_code)] // some helpers are exercised only by a subset of the contrast tests

use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::contrast::{region_contrast_ratio, ContrastError};
use openapp_paint::test_support::text_visibility::assert_pixels_present_in_region;

/// WCAG 2.1 AA contrast floor for normal text. The whole point of the
/// contrast magnet (the helper was built to kill the "pixels differ →
/// contrast holds" overclaim after a user found dark-on-dark DevTools
/// text on macOS, `contrast.rs:5-22`).
pub const WCAG_AA_NORMAL_TEXT: f64 = 4.5;

/// Encode a rendered Skia raster surface as RGBA8 PNG bytes for the
/// contrast + text-visibility helpers (which operate on PNG bytes, not
/// raw RGBA). Mirrors the capture shim of the DevTools golden tests — kept
/// local rather than re-exported to avoid widening the __test-support API.
pub fn surface_to_png_bytes(surface: &mut skia_safe::Surface) -> Vec<u8> {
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
    rgba_to_png_bytes(width, height, &rgba)
}

/// Encode a raw RGBA8 framebuffer (e.g. from
/// `HeadlessHarness::framebuffer_rgba`) as PNG bytes. The
/// production-shape capture leg: the contrast/text-visibility helpers
/// decode the PNG and cluster the fg/bg pair, so the framebuffer must
/// reach them in the same PNG shape the surface leg produces.
pub fn framebuffer_to_png_bytes(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    rgba_to_png_bytes(width, height, rgba)
}

fn rgba_to_png_bytes(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(rgba).expect("png write");
    }
    buf
}

/// Build a [`Rect`] from `(x, y, w, h)` f32 corners — convenience for the
/// per-call sub-region definitions.
pub fn region(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        origin: Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// **The application-pattern assertion.**
///
/// Sample `region` of `png_bytes` and assert its rendered fg/bg
/// cluster-mean WCAG contrast ratio is `>= WCAG_AA_NORMAL_TEXT`,
/// PAIRED with a text-presence assertion so a uniform region (no text
/// rendered at all) fails loudly as "no text" instead of silently
/// passing.
///
/// - `expected_fg_is_dark` — `true` when the foreground glyphs are the
///   dark side of the luminance midpoint (dark-on-light, e.g. light
///   theme), `false` when light-on-dark (e.g. dark theme). Used by the
///   `assert_pixels_present_in_region` companion to reject the
///   `SingleClusterRegion` false-pass.
/// - `min_fg_pixels` — the conservative "text rendered at all" floor for
///   the region (calibrate per region size; the helper forces an explicit
///   decision rather than buried-defaulting it).
/// - `ctx` — a label woven into every panic so a failure names the exact
///   widget × theme × sub-region.
///
/// # Panics
///
/// - On `Err(SingleClusterRegion)` — the region is uniform; either no
///   text rendered there or fg == bg (contrast 1.0:1). This is the
///   user-found defect class (dark-on-dark), made catchable.
/// - On a sub-floor ratio — the rendered text/background pair is below
///   WCAG AA. If THIS is a genuine current legibility shortfall the
///   arm must be left honestly-RED with a label naming the follow-up
///   fix, NOT lowered-threshold green.
pub fn assert_region_contrast_at_least(
    png_bytes: &[u8],
    region: Rect,
    expected_fg_is_dark: bool,
    min_fg_pixels: usize,
    floor: f64,
    ctx: &str,
) {
    // Companion text-presence check FIRST — a misplaced region or a
    // "no glyphs rendered" body fails as "no text", not a silent
    // single-cluster pass (the SingleClusterRegion defense from the
    // existing DevTools tests, `seam_d9_devtools_root_png_goldens.rs:356`).
    if let Err(e) =
        assert_pixels_present_in_region(png_bytes, region, expected_fg_is_dark, min_fg_pixels)
    {
        panic!(
            "[P4.9.8 contrast-probe] {ctx}: text NOT structurally present in \
             the sampled region — {e}. Either the glyphs did not render at the \
             expected position OR the rendered text blends into its background \
             (contrast below the count-on-fg-side threshold). A misplaced \
             region fails here rather than passing as a single-cluster region."
        );
    }

    match region_contrast_ratio(png_bytes, region) {
        Ok(ratio) => {
            assert!(
                ratio >= floor,
                "[P4.9.8 contrast-probe] {ctx}: rendered fg/bg contrast must be \
                 >= {floor}:1 (WCAG AA for normal text); got {ratio:.2}:1. This \
                 is a rendered-pixel legibility floor, NOT a 'pixels differ' \
                 proxy. Per INDEX D8 truth-bomb: if this is a genuine current \
                 shortfall, leave the arm honestly-RED with the literal \
                 `[Phase 4.9 → follow-on UX-fix card]` label — do NOT lower the \
                 threshold."
            );
        }
        Err(ContrastError::SingleClusterRegion { mean_luminance }) => {
            panic!(
                "[P4.9.8 contrast-probe] {ctx}: region is a SINGLE luminance \
                 cluster (mean L={mean_luminance:.3}). Either no text rendered \
                 there, OR fg and bg are identical (contrast 1.0:1) — the \
                 user-found dark-on-dark defect class. A single-cluster region \
                 is a FAIL, never a pass."
            );
        }
        Err(e) => panic!("[P4.9.8 contrast-probe] {ctx}: contrast helper failed unexpectedly: {e}"),
    }
}

/// **Documented-shortfall pin (deferral, GREEN regression guard).**
///
/// Use ONLY where rendered-pixel sampling surfaces a *genuine current*
/// normal-text legibility shortfall that THIS check cannot fix (it ships
/// no product code) — e.g. the default `Badge::count` white
/// glyph on the saturated destructive pill (~3.07:1 light / ~2.93:1
/// dark, `badge.rs:539` "slight contrast sacrifice"). The per-theme
/// ≥4.5:1 ship-gate is DEFERRED to a follow-up fix; this pin is
/// the GREEN, load-bearing stand-in that keeps the rendered fg/bg pair
/// witnessed in the meantime.
///
/// It asserts the rendered ratio sits in the **half-open documented band
/// `[floor_lo, WCAG_AA_NORMAL_TEXT)`** — i.e. genuinely BELOW the WCAG AA
/// normal-text floor (so it does NOT certify the pair "legible") yet
/// above a collapse sentinel (so a glyph-on-fill collapse mutation, which
/// drives the ratio to a single cluster / ~1.0, RE-REDs it). It is
/// load-bearing on the RENDERED pair, never a source grep.
///
/// # The upgrade contract (NOT a permanent green)
///
/// This is a tracked, visible shortfall, not a hidden pass. When a
/// follow-up fix darkens the pill / outlines the glyph so the
/// rendered pair clears ≥4.5:1, this pin's upper bound RE-REDs — that
/// RE-RED is the SIGNAL to delete this documented-shortfall pin and
/// replace it with the real [`assert_region_legible`] ship-gate. A
/// future regression that DROPS the contrast further (toward collapse)
/// trips `floor_lo`. Either direction is caught.
///
/// # Panics
///
/// - On `Err(SingleClusterRegion)` — no glyph rendered / fg == bg (the
///   collapse a glyph-delete mutation drives). A documented shortfall is still
///   a real 2-cluster region; a single cluster is a FAIL.
/// - On `ratio >= WCAG_AA_NORMAL_TEXT` — the shortfall was FIXED; upgrade
///   the test to the ship-gate (see the upgrade contract above).
/// - On `ratio < floor_lo` — a further regression past the documented
///   shortfall (toward illegible collapse).
pub fn assert_region_documented_shortfall(
    png_bytes: &[u8],
    region: Rect,
    expected_fg_is_dark: bool,
    min_fg_pixels: usize,
    floor_lo: f64,
    ctx: &str,
) {
    // Same single-cluster / text-presence defense as the ship-gate path:
    // a misplaced region or a collapsed (AP#18-mutated) pair fails as "no
    // text", never a silent pass.
    if let Err(e) =
        assert_pixels_present_in_region(png_bytes, region, expected_fg_is_dark, min_fg_pixels)
    {
        panic!(
            "[P4.9.8 contrast-probe / documented-shortfall] {ctx}: text NOT \
             structurally present in the sampled region — {e}. Either the \
             glyphs did not render at the expected position OR the rendered \
             text collapsed onto its background (the AP#18 glyph-on-fill \
             collapse). A documented shortfall is still a real 2-cluster \
             region; a single cluster is a FAIL."
        );
    }

    match region_contrast_ratio(png_bytes, region) {
        Ok(ratio) => {
            assert!(
                ratio >= floor_lo,
                "[P4.9.8 contrast-probe / documented-shortfall] {ctx}: rendered \
                 fg/bg contrast {ratio:.2}:1 dropped BELOW the documented \
                 shortfall floor ({floor_lo}:1) — a further regression toward \
                 illegible collapse beyond the known shortfall. Investigate; do \
                 NOT relax this floor."
            );
            assert!(
                ratio < WCAG_AA_NORMAL_TEXT,
                "[P4.9.8 contrast-probe / documented-shortfall] {ctx}: rendered \
                 fg/bg contrast is now {ratio:.2}:1 — at/above the WCAG AA \
                 normal-text floor ({WCAG_AA_NORMAL_TEXT}:1). The documented \
                 shortfall appears FIXED. Per the upgrade contract: DELETE this \
                 documented-shortfall pin and replace it with the \
                 `assert_region_legible` ship-gate (this RE-RED is the signal to \
                 upgrade, not to widen the band)."
            );
        }
        Err(ContrastError::SingleClusterRegion { mean_luminance }) => {
            panic!(
                "[P4.9.8 contrast-probe / documented-shortfall] {ctx}: region is \
                 a SINGLE luminance cluster (mean L={mean_luminance:.3}) — the \
                 AP#18 glyph-on-fill collapse, no text rendered, or fg == bg. A \
                 single cluster is a FAIL, never a pass."
            );
        }
        Err(e) => panic!(
            "[P4.9.8 contrast-probe / documented-shortfall] {ctx}: contrast helper \
             failed unexpectedly: {e}"
        ),
    }
}

/// Convenience: assert `>= WCAG_AA_NORMAL_TEXT:1` (the common floor).
pub fn assert_region_legible(
    png_bytes: &[u8],
    region: Rect,
    expected_fg_is_dark: bool,
    min_fg_pixels: usize,
    ctx: &str,
) {
    assert_region_contrast_at_least(
        png_bytes,
        region,
        expected_fg_is_dark,
        min_fg_pixels,
        WCAG_AA_NORMAL_TEXT,
        ctx,
    );
}
