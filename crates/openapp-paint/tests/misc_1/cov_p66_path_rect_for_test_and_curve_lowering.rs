//! **Phase 6.6 AIRTIGHT (Wave 3 — Coverage) — `openapp-paint/src/path.rs`
//! targeted coverage of the two genuinely-uncovered reachable arms.**
//!
//! ## What this file closes (file:line)
//!
//! The measurer flagged `src/path.rs` low (≈57% line) under the workspace
//! coverage run. Driving the existing path witnesses pins the gap to TWO
//! reachable-but-unexercised regions:
//!
//!   1. **`Path::rect_for_test` (`src/path.rs:204-214`)** — the __test-support
//!      seam that lowers a `Rect` directly onto `skia_safe::Path::rect`. It is
//!      `pub` only under `cfg(all(feature = "skia", any(test, feature =
//!      "__test-support")))`. The C3 shadow witness
//!      (`behav_shadow_spread_inflates_footprint.rs`) *constructs* a path via
//!      it, but feeds it to `draw_shadow` — it never asserts the rect's own
//!      filled geometry. Lines 204-214 are the EXACT 10 missed lines reported
//!      by `cargo llvm-cov --features skia,__test-support` over the existing path
//!      tests. This file fills + reads them back so the rect interior is proven
//!      to rasterize and the exterior proven transparent.
//!
//!   2. **The `build()` curve-lowering arms (`src/path.rs:159-164`:
//!      `QuadTo → quad_to`, `CubicTo → cubic_to`)** — the sibling
//!      `behav_p66_path_builder_fills_expected_pixels.rs` only uses
//!      `move_to`/`line_to`/`close`/`rect`, so while the curve arms *compile*
//!      under skia they are never proven to produce real CURVED geometry. A
//!      band-aid that silently dropped `quad_to`/`cubic_to` (lowering them to a
//!      straight `line_to`, say) would leave that witness green. This file
//!      drives a quadratic and a cubic bulge and asserts the rasterized
//!      coverage lands OUTSIDE the straight-line chord — an observable only a
//!      genuine curve produces.
//!
//! ## Band-aid immunity (AP#15)
//!
//! Every assertion reads back GENUINE rasterized alpha from a real
//! `SkiaPainter` surface (the same pixel-readback substrate as the C3 shadow
//! witness and the E1 triangle witness) — never a source string, never a
//! `PaintCall` proxy (the `MockPainter` records no path geometry). The
//! curve tests assert coverage at coordinates that a STRAIGHT chord between the
//! same endpoints could not cover, so they cannot be satisfied by a
//! line-only degenerate lowering.
//!
//! ## Honest equivalents (documented, NOT tested here)
//!
//!   - **The `#[cfg(not(feature = "skia"))]` arm of `build()`
//!     (`src/path.rs:174-178`)** is the no-skia degradation; it is covered by
//!     the default-feature run of
//!     `behav_p66_path_builder_segment_ir_totality.rs`. It does not exist in
//!     this (skia) build, so it is unreachable from here by construction —
//!     covered elsewhere, not a gap.
//!   - There are no defensive/`unreachable!` arms in `path.rs`: every `match`
//!     arm in `build()` is a real `PathSegment` variant and all five are
//!     exercised across the suite. Nothing in this module is a dead defensive
//!     branch.
//!
//! Run:
//! ```text
//! cargo test -p openapp-paint --no-default-features --features skia,__test-support \
//!     --test cov_p66_path_rect_for_test_and_curve_lowering
//! ```

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Path, PathBuilder};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 200;
const H: i32 = 200;

// ── Pixel-readback harness (mirrors the E1 / C3 witnesses) ─────────────────

/// A fresh raster surface pre-cleared to FULLY TRANSPARENT, so the only
/// non-transparent pixels are the ones a draw call paints.
fn transparent_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0x00, 0x00, 0x00, 0x00));
    surface
}

/// Read a surface back as canonical RGBA8 (`Unpremul` so the alpha byte is the
/// literal coverage value).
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

/// Alpha of the pixel at `(x, y)` in a canonical RGBA8 buffer.
fn alpha_at(rgba: &[u8], x: i32, y: i32) -> u8 {
    let idx = ((y as usize) * (W as usize) + (x as usize)) * 4 + 3;
    rgba[idx]
}

/// Count of non-transparent pixels across the whole surface.
fn filled_count(rgba: &[u8]) -> u64 {
    rgba.chunks_exact(4).filter(|px| px[3] != 0).count() as u64
}

/// Fill `path` opaque-black into a transparent surface; return the RGBA8 buffer.
fn fill(path: &Path) -> Vec<u8> {
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_path(path, &Paint::Solid(Color::rgba(0x00, 0x00, 0x00, 0xFF)));
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    read_rgba(&mut surface)
}

// ── (1) `Path::rect_for_test` lowers a real, fillable rectangle ────────────
//
// THE load-bearing target: lines 204-214. Build a 60×40 rect at (70,80)
// directly through the seam (NOT through PathBuilder::rect — a DISTINCT
// lowering path: `skia_safe::Path::rect`), fill it, and prove the interior
// rasterizes while the exterior stays transparent and the footprint is on the
// order of the rect area.

#[test]
fn rect_for_test_seam_lowers_a_fillable_rectangle() {
    // rect spans x∈[70,130], y∈[80,120].
    let rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(70.0, 80.0),
        size: Size {
            width: 60.0,
            height: 40.0,
        },
    };
    let path = Path::rect_for_test(rect);
    let rgba = fill(&path);

    // Center of the rect — must be opaque.
    assert_eq!(
        alpha_at(&rgba, 100, 100),
        0xFF,
        "rect_for_test center (100,100) is NOT opaque — the seam produced no \
         filled geometry (src/path.rs:204-214 did not lower the rect into \
         Path.skia)."
    );

    // A point well outside the rect — must be transparent.
    assert_eq!(
        alpha_at(&rgba, 10, 10),
        0,
        "point (10,10) outside the rect is NOT transparent — rect_for_test \
         geometry leaked beyond its bounds."
    );

    // 60×40 = 2400 px; allow an AA fringe but band it tightly so a full-flood
    // or a stray pixel both fail.
    let filled = filled_count(&rgba);
    assert!(
        (2_000..=3_000).contains(&filled),
        "rect_for_test filled footprint {filled} px is not on the order of the \
         2400 px (60×40) rectangle — the seam geometry is wrong."
    );
}

// ── (1b) `rect_for_test` honors its ORIGIN (not a flood, not at 0,0) ───────
//
// Two rects at different origins must paint DISJOINT footprints. This nails
// the seam's use of `rect.origin.x/y` + `size.width/height` (path.rs:206-209):
// a band-aid that ignored the origin and always emitted a 0,0-anchored rect
// would paint the SAME pixels for both and fail here.

#[test]
fn rect_for_test_respects_distinct_origins() {
    let left = Path::rect_for_test(openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(20.0, 20.0),
        size: Size {
            width: 30.0,
            height: 30.0,
        },
    });
    let right = Path::rect_for_test(openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(150.0, 150.0),
        size: Size {
            width: 30.0,
            height: 30.0,
        },
    });

    let left_rgba = fill(&left);
    let right_rgba = fill(&right);

    // Center of the LEFT rect (35,35) opaque in left, transparent in right.
    assert_eq!(
        alpha_at(&left_rgba, 35, 35),
        0xFF,
        "left rect center missing"
    );
    assert_eq!(
        alpha_at(&right_rgba, 35, 35),
        0,
        "left rect region painted by the right-origin rect — rect_for_test \
         ignored the origin."
    );

    // Center of the RIGHT rect (165,165) opaque in right, transparent in left.
    assert_eq!(
        alpha_at(&right_rgba, 165, 165),
        0xFF,
        "right rect center missing"
    );
    assert_eq!(
        alpha_at(&left_rgba, 165, 165),
        0,
        "right rect region painted by the left-origin rect — rect_for_test \
         ignored the origin."
    );
}

// ── (2) The QuadTo arm lowers a REAL quadratic bulge ───────────────────────
//
// Build a closed wedge: move_to a base-left, quad_to bulging FAR to the right
// of the straight chord, line_to base-right, close. A genuine quadratic places
// filled coverage well to the right of the chord between the two base points;
// a degenerate lowering that dropped the control point (straight line) would
// leave that region empty.
//
// Endpoints on a vertical line x=60: top (60,40) and bottom (60,160).
// The straight chord is the vertical segment x=60. The quad control pulls the
// curve out to x≈140, so the midpoint of the curve sits near x=100 (control is
// applied at t=0.5 → (start + 2*ctrl + end)/4 = (60 + 280 + 60)/4 = 100).
// We fill the closed region; the bulge interior at (90, 100) must be covered,
// while a point to the LEFT of the chord (x=40) must NOT be (the region is
// entirely right of x=60).

#[test]
fn quad_to_arm_produces_a_real_curve_bulge() {
    let top = openapp_geo::space::Point::new(60.0, 40.0);
    let bottom = openapp_geo::space::Point::new(60.0, 160.0);
    let ctrl = openapp_geo::space::Point::new(140.0, 100.0);

    let path = PathBuilder::new()
        .move_to(top)
        .quad_to(ctrl, bottom)
        // close() draws the chord back from bottom→top along x=60, enclosing
        // the lens between the chord and the curve.
        .close()
        .build();
    let rgba = fill(&path);

    // A point inside the bulge lens, RIGHT of the chord (x=60) and LEFT of the
    // control apex — only a real quadratic encloses this.
    assert_eq!(
        alpha_at(&rgba, 90, 100),
        0xFF,
        "(90,100) inside the quadratic bulge is NOT filled — the QuadTo arm \
         (src/path.rs:159-161) did not lower a real curve (a straight chord \
         would leave this region empty)."
    );

    // LEFT of the chord — the enclosed region is entirely right of x=60, so
    // this must be transparent. Proves the fill is curve-shaped, not a flood.
    assert_eq!(
        alpha_at(&rgba, 30, 100),
        0,
        "(30,100) left of the chord is filled — the quad fill flooded beyond \
         the curve geometry."
    );

    // Beyond the control apex (x>140) — also outside the lens.
    assert_eq!(
        alpha_at(&rgba, 175, 100),
        0,
        "(175,100) beyond the quad apex is filled — curve overshoot/flood."
    );
}

// ── (3) The CubicTo arm lowers a REAL cubic bulge ──────────────────────────
//
// Same shape of proof for the cubic arm (src/path.rs:162-164). Two control
// points both pulled right of the chord produce an even broader bulge. The
// interior at (95,100) must be covered; left-of-chord stays empty.

#[test]
fn cubic_to_arm_produces_a_real_curve_bulge() {
    let top = openapp_geo::space::Point::new(60.0, 40.0);
    let bottom = openapp_geo::space::Point::new(60.0, 160.0);
    let c1 = openapp_geo::space::Point::new(150.0, 70.0);
    let c2 = openapp_geo::space::Point::new(150.0, 130.0);

    let path = PathBuilder::new()
        .move_to(top)
        .cubic_to(c1, c2, bottom)
        .close()
        .build();
    let rgba = fill(&path);

    // Inside the cubic bulge, right of the chord.
    assert_eq!(
        alpha_at(&rgba, 95, 100),
        0xFF,
        "(95,100) inside the cubic bulge is NOT filled — the CubicTo arm \
         (src/path.rs:162-164) did not lower a real curve."
    );

    // Left of the chord — empty.
    assert_eq!(
        alpha_at(&rgba, 30, 100),
        0,
        "(30,100) left of the chord is filled — the cubic fill flooded beyond \
         the curve geometry."
    );
}

// ── (4) A built path also drives stroke_path (the second draw entry) ───────
//
// The fill-witnesses above all route through fill_path. stroke_path
// (skia/painter.rs:1734) is a DISTINCT match over `path.skia.as_ref()`. Stroke
// a built rectangle outline and prove the stroked EDGE rasterizes while the
// rect's INTERIOR stays transparent (a stroke is a hollow outline, unlike a
// fill). This proves the same built `Path.skia` geometry feeds both draw
// primitives.

#[test]
fn built_path_strokes_an_outline_not_a_fill() {
    // A 60×60 rect at (70,70): spans x,y ∈ [70,130].
    let rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(70.0, 70.0),
        size: Size {
            width: 60.0,
            height: 60.0,
        },
    };
    let path = PathBuilder::new().rect(rect).build();

    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    // Default stroke width is thin; stroke the outline opaque-black.
    painter.stroke_path(
        &path,
        &Paint::Solid(Color::rgba(0x00, 0x00, 0x00, 0xFF)),
        &openapp_paint::Stroke::default(),
    );
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);

    // A pixel ON the left edge (x≈70, mid-height) must be painted by the stroke.
    let edge_alpha = alpha_at(&rgba, 70, 100);
    assert!(
        edge_alpha > 0,
        "rect left edge (70,100) has zero alpha — stroke_path painted no \
         outline over the built path geometry."
    );

    // The CENTER of the rect must stay transparent: a stroke is hollow, NOT a
    // fill. (If stroke_path silently filled, this would be opaque.)
    assert_eq!(
        alpha_at(&rgba, 100, 100),
        0,
        "rect center (100,100) is painted — stroke_path filled the interior \
         instead of stroking the outline."
    );

    // The stroked outline footprint must be a thin frame — far smaller than the
    // 3600 px (60×60) the interior fill would cover.
    let filled = filled_count(&rgba);
    assert!(
        (1..2_000).contains(&filled),
        "stroke footprint {filled} px is implausible for a thin 60×60 outline \
         (a filled interior would be ~3600 px)."
    );
}
