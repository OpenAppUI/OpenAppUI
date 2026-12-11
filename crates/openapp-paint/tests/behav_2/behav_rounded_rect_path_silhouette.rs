//! **`Path::rounded_rect` lowers the container's real rounded-rect
//! silhouette (behavioral pixel witness).**
//!
//! `Path::rounded_rect(rect, radius)` is the public path-construction entry
//! point `Container::paint` uses to cast a drop shadow from its actual box —
//! the fix for the `.shadow()`-paints-nothing bug (the P0.9 stub handed the
//! Skia `draw_shadow` an empty `Path::new()`, which it no-ops on). It must
//! lower a GENUINE rounded rectangle through `skia_safe::RRect::new_rect_xy` —
//! the SAME silhouette `fill_rrect` / `stroke_rrect` rasterize — so a shadow
//! cast from it traces the painted box exactly.
//!
//! Each test fills the path opaque-black into a transparent surface and reads
//! the rasterized alpha back (never a source string, never a `PaintCall`
//! proxy — the `MockPainter` records no path geometry). The load-bearing
//! discriminator is the EXTREME corner: a real rounded rect rounds it AWAY
//! (transparent), while an empty path, a plain rect, or a square degenerate do
//! not.
//!
//! Run:
//! ```text
//! cargo test -p openapp-paint --no-default-features --features skia,__test-support \
//!     --test behav_rounded_rect_path_silhouette
//! ```

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Path};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 200;
const H: i32 = 200;

/// The casting box for every test — a 100×100 square at (50,50), spanning
/// x,y ∈ [50,150].
const BOX: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(50.0, 50.0),
    size: Size {
        width: 100.0,
        height: 100.0,
    },
};

// ── Pixel-readback harness (mirrors the C3 / path-coverage witnesses) ──────

fn transparent_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0x00, 0x00, 0x00, 0x00));
    surface
}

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

fn alpha_at(rgba: &[u8], x: i32, y: i32) -> u8 {
    let idx = ((y as usize) * (W as usize) + (x as usize)) * 4 + 3;
    rgba[idx]
}

/// Fill `path` opaque-black into a transparent surface; return the RGBA8 buffer.
fn fill(path: &Path) -> Vec<u8> {
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_path(path, &Paint::Solid(Color::rgba(0x00, 0x00, 0x00, 0xFF)));
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    read_rgba(&mut surface)
}

// ── Round vs. square: the corner is the discriminator ──────────────────────

#[test]
fn rounded_rect_fills_interior_and_edges_but_rounds_corners_away() {
    // radius 30 on the 100×100 box: the top-left corner arc is centered 30px
    // in, at (80,80), radius 30. The extreme corner pixel (52,52) is ~39.6px
    // from that center (> 30) → OUTSIDE the arc → rounded away → transparent.
    let rgba = fill(&Path::rounded_rect(BOX, 30.0));

    // Center — solidly inside.
    assert_eq!(
        alpha_at(&rgba, 100, 100),
        0xFF,
        "rounded_rect center (100,100) is not opaque — it produced no filled \
         geometry. An empty `Path` rasterizes nothing, which is exactly the \
         `.shadow()` no-op this constructor fixes."
    );

    // Mid top-edge — a straight edge, filled like a plain rect.
    assert_eq!(
        alpha_at(&rgba, 100, 52),
        0xFF,
        "rounded_rect mid top-edge (100,52) is not opaque — the straight edges \
         must fill like a rectangle; only the corners round."
    );

    // Extreme top-left corner — rounded AWAY. THE round-vs-square
    // discriminator: a plain rect / `PathBuilder::rect` would fill it.
    assert_eq!(
        alpha_at(&rgba, 52, 52),
        0,
        "rounded_rect extreme corner (52,52) is filled — the corner was NOT \
         rounded, so this is a square rect, not the rounded silhouette \
         `fill_rrect` paints."
    );
}

// ── radius 0 ⇒ a plain square rectangle ────────────────────────────────────

#[test]
fn rounded_rect_zero_radius_is_a_square_rect() {
    let rgba = fill(&Path::rounded_rect(BOX, 0.0));
    assert_eq!(
        alpha_at(&rgba, 52, 52),
        0xFF,
        "rounded_rect(_, 0.0) corner (52,52) is transparent — a zero radius \
         must degrade to a square rect (corner filled), matching \
         `fill_rrect(_, 0.0)`."
    );
    assert_eq!(
        alpha_at(&rgba, 100, 100),
        0xFF,
        "rounded_rect(_, 0.0) center not opaque."
    );
}

// ── Non-finite / negative radius degrades to a square, no panic ────────────

#[test]
fn rounded_rect_non_finite_or_negative_radius_degrades_to_square() {
    for r in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -25.0_f32] {
        let rgba = fill(&Path::rounded_rect(BOX, r));
        // Degrades to radius 0 → square → the corner IS filled.
        assert_eq!(
            alpha_at(&rgba, 52, 52),
            0xFF,
            "rounded_rect corner (52,52) not filled for radius {r:?} — a \
             non-finite/negative radius must clamp to 0 (a square box), never \
             reach Skia with a garbage radius."
        );
        assert_eq!(
            alpha_at(&rgba, 100, 100),
            0xFF,
            "rounded_rect center not opaque for radius {r:?}."
        );
    }
}

// ── Oversized radius is clamped to the half-extent, not garbage ────────────

#[test]
fn rounded_rect_oversized_radius_clamps_to_half_extent() {
    // radius 1000 on a 100×100 box: `new_rect_xy` scales the radii down to 50
    // (half the extent) → a circle inscribed in the box. Center opaque, the
    // extreme corner (67.9px from center (100,100), > 50) rounded away. No
    // panic, no flood.
    let rgba = fill(&Path::rounded_rect(BOX, 1000.0));
    assert_eq!(
        alpha_at(&rgba, 100, 100),
        0xFF,
        "oversized-radius rounded_rect center (100,100) not opaque."
    );
    assert_eq!(
        alpha_at(&rgba, 52, 52),
        0,
        "oversized-radius rounded_rect corner (52,52) is filled — the radius \
         was not clamped to the half-extent (an inscribed circle rounds this \
         corner away)."
    );
}
