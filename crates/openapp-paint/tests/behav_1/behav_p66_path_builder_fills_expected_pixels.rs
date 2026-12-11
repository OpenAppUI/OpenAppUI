//! **E-path-builder — `PathBuilder::build()` produces a fillable path whose
//! `Painter::fill_path` rasterizes genuine alpha at the shape coords
//! (behavioral).**
//!
//! ┌─────────────────────────────────────────────────────────────────────┐
//! │ ## INTENTIONAL RED — EXPECTED TO FAIL until phase6.6 E1 (E-path-builder) │
//! └─────────────────────────────────────────────────────────────────────┘
//!
//! **Gap (file:line).** `openapp-paint` ships NO public path-construction
//! API. `Path` (`crates/openapp-paint/src/path.rs:11`) exposes only
//! `Path::new()` (empty) and a test-only `rect_for_test`
//! (`crates/openapp-paint/src/path.rs:45`); its Skia-typed storage
//! `skia: Option<skia_safe::Path>` (`path.rs:18`) is `pub(crate)`, so no
//! downstream crate can build a NON-rect, non-empty path. The DRAW side is
//! already fully wired on the Skia backend — `Painter::fill_path` is declared
//! at `crates/openapp-paint/src/painter.rs:184` and implemented at
//! `crates/openapp-paint/src/skia/painter.rs:1513`, where it pattern-matches
//! `path.skia.as_ref()` and calls `surface.canvas().draw_path(...)`. The ONLY
//! missing piece is the public `PathBuilder` that lowers `move_to`/`line_to`/
//! `quad_to`/`cubic_to`/`close`/`rect` segments onto `skia_safe::PathBuilder`
//! (the internal lowering precedent is `crates/openapp-paint/src/icon.rs:521`
//! — MoveTo→move_to, LineTo→line_to, …, then `detach()`), populating
//! `Path.skia`.
//!
//! **Why RED today (reachable only post-E1).** This witness names
//! `openapp_paint::{PathBuilder, PathSegment}`, which DO NOT EXIST yet, so the
//! file does not even COMPILE on `main` — the RED today is the *absent API*.
//! The load-bearing RED-on-`main` gate for the missing API is the SOURCE-
//! PRESENCE witness registered in the INDEX; THIS behavioral file is authored
//! per the planning brief ("author behaviorally ONLY if reachable through the
//! chosen API; else note for execution") so that, the instant E1 lands the
//! `PathBuilder`, it confirms-RED *for the right reason*: E1 must lower the
//! segments into `Path.skia`, or `fill_path` no-ops and the triangle's
//! interior reads ZERO non-transparent pixels.
//!
//! **What it asserts (band-aid-immune, AP#15).** It drives the REAL public
//! API end-to-end on the Skia backend —
//! `PathBuilder::new().move_to(..).line_to(..).line_to(..).close().build()`
//! → `Painter::fill_path(&path, &Paint::Solid(opaque))` into a transparent
//! raster surface via `build_test_painter` — then reads the pixels back and
//! asserts BOTH:
//!   (1) the count of non-transparent pixels INSIDE the triangle's interior
//!       region is `> 0` and on the ORDER of the triangle's area (a genuine
//!       rasterized fill, not one stray pixel); AND
//!   (2) pixels well OUTSIDE the path bounds stay fully transparent (the fill
//!       is shaped by the path geometry, not a full-surface flood).
//! These are assertions on genuine rasterized alpha at expected coords — the
//! same substrate the C3 `behav_shadow_spread_inflates_footprint.rs` witness
//! uses — NOT a `PaintCall` proxy: `MockPainter::fill_path` records only
//! `PaintCall::Other` with NO geometry capture
//! (`crates/openapp-paint/src/test_support/mock.rs:286`), so a mock could
//! never observe path pixels. Hence the real SkiaPainter pixel-readback
//! harness is mandatory.
//!
//! **Greens on.** E1's `PathBuilder::build()` lowers the accumulated
//! `Vec<PathSegment>` onto `skia_safe::PathBuilder` exactly as the internal
//! precedent at `icon.rs:521`, populating `Path.skia`, which the already-wired
//! `SkiaPainter::fill_path` (`skia/painter.rs:1513`) rasterizes.
//!
//! **AP#18 revert-replay.** After E1 greens this, revert ONLY the icon-style
//! segment-lowering in `build()` (leave `Path.skia` as `None`) → `fill_path`
//! pattern-match `(Some(surface), Some(skia_path))` fails the second arm →
//! the draw no-ops → the interior pixel count drops to 0 → assertion (1) goes
//! RED. That proves this test pins the BUILDER-LOWERING WIRING, not a
//! tautology.
//!
//! **DO NOT** add `#[ignore]`, delete this file, comment it out, or
//! weaken/invert its assertions. Its RED status is the executable acceptance
//! gate for the E-path-builder stream — flip it GREEN only by landing the E1
//! production wiring.
//!
//! **Registry:** `docs/build/phase6.6/INDEX.md` (Stream E — Path builder).

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, PathBuilder};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 200;
const H: i32 = 200;

// The casting triangle — a large isoceles triangle well clear of every edge.
// Apex at the top-center, base spanning the bottom. Chosen so its interior
// has a comfortably-large sampling region AND so there are generous fully-
// exterior corners (the surface corners) that MUST stay transparent.
const APEX: Point = openapp_geo::space::Point::new(100.0, 40.0);
const BL: Point = openapp_geo::space::Point::new(40.0, 160.0); // bottom-left
const BR: Point = openapp_geo::space::Point::new(160.0, 160.0); // bottom-right

/// Allocate a fresh raster surface pre-cleared to FULLY TRANSPARENT so the
/// only non-transparent pixels are the ones `fill_path` paints.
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
/// value (mirrors `icon::rasterize_to_rgba_for_test` / the C3 witness).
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

/// Build the triangle via the PUBLIC `PathBuilder`, fill it opaque-black into
/// a transparent surface, and return the read-back RGBA8 buffer.
fn fill_triangle() -> Vec<u8> {
    let path = PathBuilder::new()
        .move_to(APEX)
        .line_to(BR)
        .line_to(BL)
        .close()
        .build();

    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    // Fully-opaque so every covered pixel reads alpha == 0xFF.
    painter.fill_path(&path, &Paint::Solid(Color::rgba(0x00, 0x00, 0x00, 0xFF)));
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    read_rgba(&mut surface)
}

// ── (1) Interior is genuinely filled, on the order of the triangle area ──
//
// The triangle has base 120 and height 120, so its area is ~7200 px. Sample
// the whole surface and count non-transparent pixels; assert it is a large
// fraction of that area (a genuine rasterized fill), not zero and not one
// stray pixel. The centroid pixel MUST be opaque.

#[test]
fn triangle_interior_is_filled_with_genuine_alpha() {
    let rgba = fill_triangle();

    // Centroid of the triangle — unambiguously interior.
    let cx = ((APEX.x + BL.x + BR.x) / 3.0).round() as i32;
    let cy = ((APEX.y + BL.y + BR.y) / 3.0).round() as i32;
    assert_eq!(
        alpha_at(&rgba, cx, cy),
        0xFF,
        "triangle centroid ({cx},{cy}) is NOT opaque — fill_path painted no \
         interior coverage. PathBuilder::build() did not lower the segments \
         into Path.skia, so fill_path's `(Some(surface), Some(skia_path))` \
         match no-ops."
    );

    // Count non-transparent pixels across the whole surface.
    let filled = rgba.chunks_exact(4).filter(|px| px[3] != 0).count() as u64;
    // Triangle area = 0.5 * base(120) * height(120) = 7200 px. Allow for
    // anti-aliased edges; assert a generous floor so a tiny stray fill can't
    // false-green.
    assert!(
        filled >= 5_000,
        "filled footprint {filled} px is implausibly small for a ~7200 px \
         triangle — the public PathBuilder did not produce a real filled path."
    );
    // And it must NOT have flooded the entire 200×200 = 40 000 px surface —
    // the fill is shaped by the path, so it stays well under the full area.
    assert!(
        filled <= 12_000,
        "filled footprint {filled} px is far larger than the ~7200 px \
         triangle — fill_path appears to have flooded beyond the path shape."
    );
}

// ── (2) Exterior corners stay fully transparent ──────────────────────────
//
// The four surface corners are all well outside the triangle; they MUST read
// alpha == 0. This is the band-aid-immune half: it proves the fill is shaped
// by the path geometry, not a full-surface flood that would also satisfy (1).

#[test]
fn exterior_corners_stay_transparent() {
    let rgba = fill_triangle();

    // Sampling points well outside the triangle, but inside the surface.
    let exterior: [(i32, i32); 5] = [
        (5, 5),         // top-left corner (above the apex / left of the slope)
        (W - 6, 5),     // top-right corner
        (5, H - 6),     // bottom-left corner (below+left of the base)
        (W - 6, H - 6), // bottom-right corner
        (100, 5),       // top-center, above the apex
    ];
    for (x, y) in exterior {
        assert_eq!(
            alpha_at(&rgba, x, y),
            0,
            "exterior point ({x},{y}) is NOT transparent (alpha \
             {a}) — the fill leaked outside the triangle path bounds.",
            a = alpha_at(&rgba, x, y)
        );
    }
}

// ── (3) The `rect` convenience builds a fillable rectangle too ────────────
//
// Exercises the second documented construction entry (`PathBuilder::rect`),
// proving the builder is not a one-shape special-case. A 50×50 rect at (75,75)
// = 2500 px; its center must be opaque and a point outside it transparent.

#[test]
fn rect_convenience_fills_its_interior_only() {
    let rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(75.0, 75.0),
        size: Size {
            width: 50.0,
            height: 50.0,
        },
    };
    let path = PathBuilder::new().rect(rect).build();

    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_path(&path, &Paint::Solid(Color::rgba(0x00, 0x00, 0x00, 0xFF)));
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);

    // Center of the rect — opaque.
    assert_eq!(
        alpha_at(&rgba, 100, 100),
        0xFF,
        "rect center (100,100) is NOT opaque — PathBuilder::rect produced no \
         filled geometry."
    );
    // Just outside the rect (rect spans x∈[75,125], y∈[75,125]) — transparent.
    assert_eq!(
        alpha_at(&rgba, 60, 60),
        0,
        "point (60,60) outside the 50×50 rect is NOT transparent — the rect \
         fill leaked beyond its bounds."
    );

    let filled = rgba.chunks_exact(4).filter(|px| px[3] != 0).count() as u64;
    // 50×50 = 2500 px; allow AA fringe, assert a tight band around the area.
    assert!(
        (2_000..=3_200).contains(&filled),
        "rect filled footprint {filled} px is not on the order of the 2500 px \
         (50×50) rectangle — the rect builder geometry is wrong."
    );
}
