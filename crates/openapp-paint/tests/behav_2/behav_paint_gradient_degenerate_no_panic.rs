//! **openapp-paint airtight — card A-gradient: degenerate-gradient panic fix.**
//!
//! The cached gradient paint path (`apply_paint_source_with_cache` →
//! `GradientCache::get_or_build`) used to `.expect()` the `Option<Shader>`
//! that `skia_safe::gradient::shaders::{linear,radial}_gradient` returns.
//! Skia returns `None` for two *reachable* degenerate inputs handed in
//! through the PUBLIC `Paint::{LinearGradient,RadialGradient}` surface:
//!
//!   - **P1 — empty stops.** A zero-stop gradient (`stops: vec![]`) makes
//!     Skia return `None`; the old `.expect()` panicked the whole process.
//!   - **P2 — strictly-negative radial radius.** `radius < 0.0` makes Skia
//!     return `None` (radius `0.0` / `NaN` / `+Inf` are ACCEPTED by Skia and
//!     do NOT panic — verified; only `< 0.0` is degenerate here).
//!
//! Both reach production via `SkiaPainter::fill_rect` / `fill_rrect` /
//! `fill_path` / `fill_circle` → `build_fill_paint_with_cache` →
//! `apply_paint_source_with_cache`. A framework consumer handing
//! `fill_rect` a zero-stop (or negative-radius) gradient must NOT crash the
//! app: the safe behavior (mirroring the non-cached `apply_paint_source`
//! sibling) is to pass the raw `Option` straight to `set_shader` — `None`
//! → no shader → the paint's BASE color (opaque black, the
//! `build_fill_paint_with_cache` constructor default) fills the region.
//!
//! # Doctrine — band-aid-immune BEHAVIORAL assertions
//!
//! These tests drive the REAL `Painter::fill_*` entry points and read the
//! rasterized pixels back (`surface.read_pixels`, `Unpremul` so the alpha
//! byte is literal coverage) — they assert observable pixels, never a
//! source string. The degenerate arms are RED on the pre-fix code (the
//! `.expect()` PANICS the test) and GREEN after (no panic + base-color
//! fill). The two non-degenerate arms pin the happy path (the gradient
//! actually renders a color sweep through the cache) so the fix cannot
//! regress real gradients into a flat fallback.

#![forbid(unsafe_code)]

type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, LinearGradient, Paint, Painter, RadialGradient};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 64;
const H: i32 = 64;

/// Fill region, well clear of the surface edges.
const RECT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(8.0, 8.0),
    size: openapp_geo::Size {
        width: 48.0,
        height: 48.0,
    },
};

/// Allocate a fresh raster surface pre-cleared to FULLY TRANSPARENT so the
/// only non-transparent pixels are the ones the `Painter` call paints. The
/// test-mode painter does NOT clear, so the backdrop stays transparent.
fn transparent_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0x00, 0x00, 0x00, 0x00));
    surface
}

/// Read a surface back as canonical RGBA8 (`[R, G, B, A]` per pixel,
/// `W * 4`-byte rows), `Unpremul` so the alpha byte is the literal coverage
/// value (mirrors `behav_shadow_spread_inflates_footprint::read_rgba` /
/// `icon::rasterize_to_rgba_for_test`).
fn read_rgba(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (W, H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "read_pixels failed for {W}x{H}");
    rgba
}

/// RGBA at the CENTER pixel of `RECT` (surface coords (32, 32)).
fn center_rgba(rgba: &[u8]) -> [u8; 4] {
    let (cx, cy) = (W / 2, H / 2);
    let idx = ((cy * W + cx) as usize) * 4;
    [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
}

/// `fill_rect(RECT, paint)` into a fresh transparent surface, return the
/// readback RGBA buffer. This is the LIVE public crash path — a panic in
/// `apply_paint_source_with_cache` aborts the test here (RED on pre-fix).
fn fill_rect_rgba(paint: &Paint) -> Vec<u8> {
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_rect(RECT, paint);
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    read_rgba(&mut surface)
}

/// `fill_circle(center, radius, paint)` into a fresh transparent surface.
fn fill_circle_rgba(center: Point, radius: f32, paint: &Paint) -> Vec<u8> {
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_circle(center, radius, paint);
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    read_rgba(&mut surface)
}

// ── P1: empty-stops LINEAR through the cached fill_rect path ───────────
//
// Pre-fix: `apply_paint_source_with_cache`'s LinearGradient arm
// `.expect()`s the `None` Skia returns for zero stops → PANIC (RED).
// Post-fix: no panic; `set_shader(None)` falls back to the paint's base
// color (opaque black), so the rect center reads opaque black.
#[test]
fn empty_stops_linear_fill_rect_no_panic_base_color_fallback() {
    let paint = Paint::LinearGradient(
        // P1 degenerate input.
        LinearGradient::new(
            openapp_geo::space::Point::new(8.0, 8.0),
            openapp_geo::space::Point::new(56.0, 56.0),
            vec![],
        ),
    );
    let rgba = fill_rect_rgba(&paint);
    let [r, g, b, a] = center_rgba(&rgba);
    // Base color is `Color4f::new(0.0, 0.0, 0.0, 1.0)` (opaque black) per
    // `build_fill_paint_with_cache`. A `None` shader leaves that color, so
    // the covered center is opaque (a != 0) and black (r==g==b==0). The
    // load-bearing assertion is that we GOT here at all (no panic) AND the
    // region is filled opaque (the fallback actually drew).
    assert_eq!(
        a, 0xFF,
        "empty-stops linear must fall back to the OPAQUE base color (the \
         covered pixel must be fully opaque, not transparent). got rgba=\
         [{r:#04x},{g:#04x},{b:#04x},{a:#04x}]"
    );
    assert!(
        r == 0 && g == 0 && b == 0,
        "empty-stops linear fallback must be the BLACK base color (a None \
         shader leaves the SkPaint's constructor color). got rgba=\
         [{r:#04x},{g:#04x},{b:#04x},{a:#04x}]"
    );
}

// ── P1: empty-stops RADIAL through the cached fill_circle path ─────────
#[test]
fn empty_stops_radial_fill_circle_no_panic_base_color_fallback() {
    let paint = Paint::RadialGradient(
        // P1 degenerate input.
        RadialGradient::new(openapp_geo::space::Point::new(32.0, 32.0), 24.0, vec![]),
    );
    let rgba = fill_circle_rgba(openapp_geo::space::Point::new(32.0, 32.0), 24.0, &paint);
    let [r, g, b, a] = center_rgba(&rgba);
    assert_eq!(
        a, 0xFF,
        "empty-stops radial must fall back to the OPAQUE base color. got \
         rgba=[{r:#04x},{g:#04x},{b:#04x},{a:#04x}]"
    );
    assert!(
        r == 0 && g == 0 && b == 0,
        "empty-stops radial fallback must be the BLACK base color. got \
         rgba=[{r:#04x},{g:#04x},{b:#04x},{a:#04x}]"
    );
}

// ── P2: strictly-NEGATIVE radius RADIAL through fill_rect ──────────────
//
// Pre-fix: Skia returns `None` for `radius < 0.0` → `.expect()` PANIC (RED).
// Post-fix: no panic; base-color fallback. The stops are VALID here (two
// opaque stops) — it is the negative radius alone that is degenerate, so
// this arm isolates the P2 bug from the P1 empty-stops bug.
#[test]
fn negative_radius_radial_fill_rect_no_panic() {
    let paint = Paint::RadialGradient(RadialGradient::new(
        openapp_geo::space::Point::new(32.0, 32.0),
        -5.0,
        // P2 degenerate input.
        vec![
            (0.0, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
    ));
    // The assertion of record is "no panic" — reaching this line at all is
    // the GREEN signal. We additionally confirm the opaque base-color
    // fallback drew (the None shader still paints the base color).
    let rgba = fill_rect_rgba(&paint);
    let [r, g, b, a] = center_rgba(&rgba);
    assert_eq!(
        a, 0xFF,
        "negative-radius radial must not panic and must fall back to the \
         opaque base color. got rgba=[{r:#04x},{g:#04x},{b:#04x},{a:#04x}]"
    );
}

// ── Happy-path floor: a real 2-stop LINEAR renders a color SWEEP ───────
//
// Guards the fix against regressing valid gradients into a flat fallback.
// A red→blue horizontal sweep must show DISTINCT colors at the left vs the
// right of the fill region (not a single flat color). Runs through the
// SAME cached `fill_rect` path, so it also closes the cached-gradient-arm
// coverage gap on the non-degenerate branch.
#[test]
fn two_stop_linear_renders_color_sweep_through_cache() {
    let paint = Paint::LinearGradient(LinearGradient::new(
        openapp_geo::space::Point::new(8.0, 32.0),
        openapp_geo::space::Point::new(56.0, 32.0),
        vec![
            (0.0, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
    ));
    let rgba = fill_rect_rgba(&paint);
    // Sample a left pixel (near the red end) and a right pixel (near blue).
    let left_idx = ((32 * W + 12) as usize) * 4;
    let right_idx = ((32 * W + 52) as usize) * 4;
    let left = [rgba[left_idx], rgba[left_idx + 1], rgba[left_idx + 2]];
    let right = [rgba[right_idx], rgba[right_idx + 1], rgba[right_idx + 2]];
    // Left must be redder than blue; right must be bluer than red.
    assert!(
        left[0] > left[2],
        "2-stop linear sweep: left edge must be red-dominant (R>B); got rgb=\
         [{:#04x},{:#04x},{:#04x}] — a flat fallback would NOT vary by x",
        left[0],
        left[1],
        left[2]
    );
    assert!(
        right[2] > right[0],
        "2-stop linear sweep: right edge must be blue-dominant (B>R); got \
         rgb=[{:#04x},{:#04x},{:#04x}]",
        right[0],
        right[1],
        right[2]
    );
    assert!(
        left != right,
        "2-stop linear must render a SWEEP (distinct colors L vs R), not a \
         flat fallback. left={left:?} right={right:?}"
    );
}

// ── Happy-path floor: a real 2-stop RADIAL renders a color GRADIENT ────
#[test]
fn two_stop_radial_renders_gradient_through_cache() {
    let paint = Paint::RadialGradient(RadialGradient::new(
        openapp_geo::space::Point::new(32.0, 32.0),
        24.0,
        vec![
            (0.0, Color::rgba(255, 255, 0, 255)), // yellow core
            (1.0, Color::rgba(0, 64, 255, 255)),  // blue rim
        ],
    ));
    let rgba = fill_circle_rgba(openapp_geo::space::Point::new(32.0, 32.0), 24.0, &paint);
    let center = center_rgba(&rgba);
    // A near-rim pixel along +x (within the radius, away from center).
    let rim_idx = ((32 * W + 52) as usize) * 4;
    let rim = [rgba[rim_idx], rgba[rim_idx + 1], rgba[rim_idx + 2]];
    // Center is near the yellow core (R+G high, B low); rim is bluer.
    assert!(
        center[0] > 128 && center[1] > 128,
        "2-stop radial center must be near the yellow core (R,G high); got \
         rgb=[{:#04x},{:#04x},{:#04x}]",
        center[0],
        center[1],
        center[2]
    );
    assert!(
        rim[2] > center[2],
        "2-stop radial rim must be bluer than the center (a real gradient, \
         not a flat fallback). center_b={:#04x} rim_b={:#04x}",
        center[2],
        rim[2]
    );
}
