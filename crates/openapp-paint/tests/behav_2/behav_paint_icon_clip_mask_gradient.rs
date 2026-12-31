//! BEHAVIORAL witness — SVG render-fidelity gaps in the `Icon` walker
//! (`crates/openapp-paint/src/icon.rs`). Closes two shipped-icon correctness
//! bugs that a deferral audit had parked under a bogus "v0.2":
//!
//!   1. **Group `clip-path` / `mask` not applied** — clipped/masked geometry
//!      rendered UNCLIPPED (the walker ignored `Group::clip_path()` /
//!      `Group::mask()`).
//!   2. **Gradient / pattern fills dropped** — `resolved_color` returned `None`
//!      for a `LinearGradient` / `RadialGradient` / `Pattern` paint, so the
//!      geometry rendered fully transparent instead of gradient-filled.
//!
//! # Why this is band-aid-immune (a flag-only "fix" still FAILS)
//!
//! Every assertion reads raw canonical RGBA8 bytes back from the REAL cached
//! rasterize path ([`openapp_paint::Icon::rasterize_to_rgba_for_test`] → the
//! per-`(size, scale_factor, tint)` cache → the REAL `usvg::Tree` →
//! `skia_safe` walker → `Image::read_pixels`). A change that merely *reads*
//! the clip/mask attribute or *flags* "gradient present" without actually
//! intersecting the canvas clip / emitting a real shader cannot pass:
//!
//!   * The clip witness asserts a pixel OUTSIDE the clip region is fully
//!     transparent AND a pixel inside is covered — a walker that draws the
//!     geometry unclipped leaves the outside pixel opaque → RED.
//!   * The gradient witnesses assert the fill's channel values actually VARY
//!     across the gradient axis (red→blue, bright→dark) — a dropped gradient
//!     leaves the whole shape transparent, and a single-solid-colour band-aid
//!     leaves it flat → RED.
//!   * The mask witness asserts the masked-out half is transparent while the
//!     unmasked half is covered — an un-applied mask leaves both halves
//!     opaque → RED.
//!
//! # AP#18 revert-replay (the wiring is load-bearing)
//!
//!   (a) Revert the clip application (drop the `apply_clip_path` call in
//!       `walk_group`) → [`group_clip_path_clips_child_geometry`] re-REDs
//!       (the right half is no longer transparent).
//!   (b) Revert the gradient re-emission (`resolved`/paint-source returns
//!       `None` for gradients) → both gradient witnesses re-RED (the shape
//!       renders transparent).
//!   (c) Revert the mask application → [`group_luminance_mask_masks_out`]
//!       re-REDs (the masked-out half is no longer transparent).
//!
//! GREEN ⇔ the clip actually clips AND gradients actually vary AND the mask
//! actually masks.

#![forbid(unsafe_code)]

use openapp_paint::Icon;

/// Fetch the canonical RGBA8 pixel `[R, G, B, A]` at `(x, y)` in a
/// `width`-wide buffer (row-major, Unpremul — the readback from
/// `rasterize_to_rgba_for_test`).
fn px(rgba: &[u8], width: u32, x: u32, y: u32) -> (u8, u8, u8, u8) {
    let i = ((y * width + x) as usize) * 4;
    (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3])
}

/// A full-viewBox rect filled with a horizontal linear gradient (red at x=0 →
/// blue at x=100), wrapped in a group clipped to the LEFT HALF only. After the
/// fix: the left half shows the gradient (red→blue), the right half is clipped
/// away (fully transparent).
const CLIPPED_GRADIENT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="100" y2="0" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#FF0000"/>
      <stop offset="1" stop-color="#0000FF"/>
    </linearGradient>
    <clipPath id="c">
      <rect x="0" y="0" width="50" height="100"/>
    </clipPath>
  </defs>
  <g clip-path="url(#c)">
    <rect x="0" y="0" width="100" height="100" fill="url(#g)"/>
  </g>
</svg>"##;

/// (1) Group `clip-path` genuinely clips the child geometry AND the linear
/// gradient genuinely varies across its axis. Rendered at 100×100 device px.
#[test]
fn group_clip_path_clips_child_geometry() {
    let icon = Icon::original(CLIPPED_GRADIENT_SVG).expect("parse clipped-gradient SVG");
    let (w, h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize clipped gradient");
    assert_eq!((w, h), (100, 100), "device buffer = 100×100");

    // --- The clip: a pixel deep in the RIGHT half is fully transparent. ---
    let (_, _, _, a_right) = px(&rgba, w, 75, 50);
    assert_eq!(
        a_right, 0,
        "clip-path must clip out the right half (x=75 lies outside the \
         left-half clipPath) — got alpha={a_right}; an un-applied clip leaves \
         it opaque"
    );

    // --- The gradient: the left half is covered and its colour VARIES. ---
    let (r_lo, _g_lo, b_lo, a_lo) = px(&rgba, w, 5, 50); // near x=0 → red end
    let (r_hi, _g_hi, b_hi, a_hi) = px(&rgba, w, 45, 50); // near x=50 → toward blue
    assert!(a_lo > 0, "left-half near x=0 must be covered (a={a_lo})");
    assert!(a_hi > 0, "left-half near x=50 must be covered (a={a_hi})");
    assert!(
        r_lo > 150 && b_lo < 100,
        "gradient start must be RED-dominant near x=0 — rgba0=({r_lo},{_g_lo},{b_lo},{a_lo})"
    );
    assert!(
        b_hi > b_lo + 30,
        "gradient must actually VARY across x (blue channel rises toward x=50) \
         — b@x5={b_lo}, b@x45={b_hi}; a dropped or flat-colour gradient fails this"
    );
    assert!(
        r_hi < r_lo,
        "gradient must actually VARY across x (red channel falls toward x=50) \
         — r@x5={r_lo}, r@x45={r_hi}"
    );
}

/// A radial gradient: white at the centre → black at the rim, filling the whole
/// viewBox. After the fix the centre pixel is bright and the corner is dark.
const RADIAL_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <defs>
    <radialGradient id="r" cx="50" cy="50" r="50" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#FFFFFF"/>
      <stop offset="1" stop-color="#000000"/>
    </radialGradient>
  </defs>
  <rect x="0" y="0" width="100" height="100" fill="url(#r)"/>
</svg>"##;

/// (2) Radial gradient re-emission: centre is markedly brighter than a point
/// near the rim (the radial ramp is real, not a flat fill).
#[test]
fn radial_gradient_varies_center_to_rim() {
    let icon = Icon::original(RADIAL_SVG).expect("parse radial SVG");
    let (w, _h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize radial");

    let (cr, cg, cb, ca) = px(&rgba, w, 50, 50); // centre → white
    let (er, eg, eb, _ea) = px(&rgba, w, 50, 4); // near top rim → dark
    assert!(ca > 0, "radial centre must be covered (a={ca})");
    assert!(
        cr > 180 && cg > 180 && cb > 180,
        "radial centre must be near-WHITE — rgba=({cr},{cg},{cb},{ca})"
    );
    assert!(
        (cr as i32 - er as i32) > 60,
        "radial gradient must VARY centre→rim (centre r={cr} must far exceed rim r={er}) \
         — a flat fill or dropped gradient fails this. rim=({er},{eg},{eb})"
    );
}

/// A red square masked by a LUMINANCE mask whose white content covers only the
/// left half → the left half is visible (white luminance = full alpha), the
/// right half is masked out (no mask content = zero luminance = zero alpha).
const MASKED_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <defs>
    <mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="100" height="100">
      <rect x="0" y="0" width="50" height="100" fill="#FFFFFF"/>
    </mask>
  </defs>
  <g mask="url(#m)">
    <rect x="0" y="0" width="100" height="100" fill="#FF0000"/>
  </g>
</svg>"##;

/// A rect filled with a `pattern` whose 10×10 tile is a solid green square →
/// the whole shape reads green. After the fix the pattern paint is re-emitted
/// (as a tiled image shader) instead of being dropped to transparent.
const PATTERN_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <defs>
    <pattern id="p" x="0" y="0" width="10" height="10" patternUnits="userSpaceOnUse">
      <rect x="0" y="0" width="10" height="10" fill="#00C800"/>
    </pattern>
  </defs>
  <rect x="0" y="0" width="100" height="100" fill="url(#p)"/>
</svg>"##;

/// (4) Pattern fill re-emission: the tiled green pattern actually paints (the
/// centre is opaque green), rather than being dropped to fully transparent.
#[test]
fn pattern_fill_is_reemitted() {
    let icon = Icon::template(PATTERN_SVG).expect("parse pattern SVG");
    let (w, _h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize pattern");

    let (pr, pg, pb, pa) = px(&rgba, w, 50, 50);
    assert!(pa > 0, "pattern fill must cover the centre (a={pa})");
    assert!(
        pg > 120 && pr < 100,
        "pattern tile is solid green → centre must read GREEN — rgba=({pr},{pg},{pb},{pa}); \
         a dropped pattern paint leaves it transparent"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Pattern tiling PLACEMENT geometry (the "best-effort" surface, pinned)
//
// The tests above prove a pattern paints at all; these pin WHERE the tiles
// land: multi-tile repetition period, the pattern rect's (x, y) phase, the
// `patternTransform` offset, the scale_factor interaction, tint-wins, and
// degenerate-input totality. Known hole (untestable, documented on
// `Icon::pattern_shader`): a pattern `viewBox` is `pub(crate)` in usvg 0.45
// with no public getter, so viewBox-carrying pattern content renders in its
// raw coordinates.
// ─────────────────────────────────────────────────────────────────────────

/// A 20×20 user-space tile whose ONLY content is a green 10×10 cell in its
/// top-left quadrant → a diagonal checkerboard-like field with period 20.
const TILED_CELL_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <defs>
    <pattern id="p" x="0" y="0" width="20" height="20" patternUnits="userSpaceOnUse">
      <rect x="0" y="0" width="10" height="10" fill="#00C800"/>
    </pattern>
  </defs>
  <rect x="0" y="0" width="100" height="100" fill="url(#p)"/>
</svg>"##;

/// Alpha at `(x, y)` must be opaque-ish (inside a green cell).
fn assert_covered(rgba: &[u8], w: u32, x: u32, y: u32, ctx: &str) {
    let (r, g, _b, a) = px(rgba, w, x, y);
    assert!(
        a > 200 && g > 120 && r < 100,
        "{ctx}: ({x},{y}) must be inside a GREEN pattern cell — rgba=({r},{g},_,{a})"
    );
}

/// Alpha at `(x, y)` must be (near-)transparent (inside a tile's empty region).
fn assert_empty_cell(rgba: &[u8], w: u32, x: u32, y: u32, ctx: &str) {
    let (_r, _g, _b, a) = px(rgba, w, x, y);
    assert!(
        a < 30,
        "{ctx}: ({x},{y}) must be in the tile's EMPTY region — alpha={a}"
    );
}

/// (5) Multi-tile repetition: the 10×10 cell repeats with period 20 in both
/// axes across the whole 100×100 fill — cells cover `(x mod 20, y mod 20)` in
/// `[0,10)²`, and the complementary quadrants stay empty, on EVERY tile (not
/// just the first).
#[test]
fn pattern_tiles_repeat_at_expected_device_positions() {
    let icon = Icon::template(TILED_CELL_SVG).expect("parse tiled-cell SVG");
    let (w, _h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize tiled cell");

    // Cell interiors, sampled across FOUR distinct tiles (period 20).
    for (x, y) in [(5, 5), (25, 25), (45, 5), (85, 85)] {
        assert_covered(&rgba, w, x, y, "repetition");
    }
    // Empty-quadrant interiors, likewise across distinct tiles.
    for (x, y) in [(15, 15), (35, 35), (55, 15), (95, 95)] {
        assert_empty_cell(&rgba, w, x, y, "repetition");
    }
}

/// `paint-order="stroke"` puts the fill over the inner half of the outline, as
/// the halo around a label does.
#[test]
fn a_stroke_painted_first_stays_under_the_fill() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
      <rect x="30" y="30" width="40" height="40" fill="#00C800" stroke="#FF0000" stroke-width="20" paint-order="stroke"/>
    </svg>"##;
    let icon = Icon::template(svg).expect("parse outlined square");
    let (w, _h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize outlined square");
    assert_eq!(px(&rgba, w, 25, 50), (255, 0, 0, 255), "outside");
    assert_eq!(px(&rgba, w, 35, 50), (0, 200, 0, 255), "inside");
}

/// A tile whose size is not a whole number repeats at that size: the 12.5-unit
/// tile starts again at 87.5, not at 91 (seven tiles of 13).
#[test]
fn pattern_tile_of_a_fractional_size_repeats_at_that_size() {
    let svg = TILED_CELL_SVG
        .replace(r#"width="20" height="20""#, r#"width="12.5" height="12.5""#)
        .replace(r#"width="10" height="10""#, r#"width="6" height="6""#);
    let icon = Icon::template(&svg).expect("parse fractional tile");
    let (w, _h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize fractional tile");
    assert_covered(&rgba, w, 2, 2, "first tile");
    assert_covered(&rgba, w, 89, 89, "eighth tile");
    assert_empty_cell(&rgba, w, 96, 96, "eighth tile");
}

/// A pattern in an icon drawn on a small grid: its tile is smaller than one
/// unit and still many pixels.
#[test]
fn pattern_tile_smaller_than_a_unit_is_drawn() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 1 1">
      <defs>
        <pattern id="p" x="0" y="0" width="0.2" height="0.2" patternUnits="userSpaceOnUse">
          <rect x="0" y="0" width="0.1" height="0.1" fill="#00C800"/>
        </pattern>
      </defs>
      <rect x="0" y="0" width="1" height="1" fill="url(#p)"/>
    </svg>"##;
    let icon = Icon::template(svg).expect("parse small-grid pattern");
    let (w, _h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize small-grid pattern");
    assert_covered(&rgba, w, 45, 5, "small grid");
    assert_empty_cell(&rgba, w, 55, 15, "small grid");
}

/// (6) The pattern rect's `(x, y)` origin phases the tiling: with
/// `x="5" y="5"` the cell interiors shift by (5, 5) — a cell now covers
/// `((x-5) mod 20, (y-5) mod 20)` in `[0,10)²`.
#[test]
fn pattern_rect_origin_phases_tiling() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
      <defs>
        <pattern id="p" x="5" y="5" width="20" height="20" patternUnits="userSpaceOnUse">
          <rect x="0" y="0" width="10" height="10" fill="#00C800"/>
        </pattern>
      </defs>
      <rect x="0" y="0" width="100" height="100" fill="url(#p)"/>
    </svg>"##;
    let icon = Icon::template(svg).expect("parse phased-pattern SVG");
    let (w, _h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize phased pattern");

    // (10,10) → phase-local (5,5) → inside a cell; two tiles over too.
    assert_covered(&rgba, w, 10, 10, "rect-origin phase");
    assert_covered(&rgba, w, 30, 30, "rect-origin phase");
    // (20,20) → phase-local (15,15) → empty quadrant; and the point that WOULD
    // be a cell under zero phase, (5+0..) origin-tile corner check: (2,2) →
    // phase-local (17,17) wraps into the empty quadrant of the previous tile.
    assert_empty_cell(&rgba, w, 20, 20, "rect-origin phase");
    assert_empty_cell(&rgba, w, 2, 2, "rect-origin phase");
}

/// (7) `patternTransform` translates the tiling: `translate(10 0)` shifts the
/// cell interiors 10 units right — a cell covers `((x-10) mod 20, y mod 20)`
/// in `[0,10)²`.
#[test]
fn pattern_transform_translates_tiling() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
      <defs>
        <pattern id="p" x="0" y="0" width="20" height="20" patternUnits="userSpaceOnUse" patternTransform="translate(10 0)">
          <rect x="0" y="0" width="10" height="10" fill="#00C800"/>
        </pattern>
      </defs>
      <rect x="0" y="0" width="100" height="100" fill="url(#p)"/>
    </svg>"##;
    let icon = Icon::template(svg).expect("parse transformed-pattern SVG");
    let (w, _h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize transformed pattern");

    // Shifted cell interiors: x in [10,20) (mod 20), y in [0,10) (mod 20).
    assert_covered(&rgba, w, 15, 5, "patternTransform");
    assert_covered(&rgba, w, 35, 5, "patternTransform");
    // The UN-shifted cell position must now be empty (the transform moved it).
    assert_empty_cell(&rgba, w, 5, 5, "patternTransform");
    assert_empty_cell(&rgba, w, 25, 25, "patternTransform");
}

/// (8) Resolution-independence composes with pattern tiling: at
/// `scale_factor = 2.0` the SAME logical tiling doubles in device pixels —
/// cell interiors land at 2× the device coordinates of the 1.0 render.
#[test]
fn pattern_tiling_scales_with_scale_factor() {
    let icon = Icon::template(TILED_CELL_SVG).expect("parse tiled-cell SVG");
    let (w, h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 2.0)
        .expect("rasterize tiled cell @2.0");
    assert_eq!((w, h), (200, 200), "device buffer doubles @2.0");

    // Logical (5,5)/(25,25) cell interiors → device (10,10)/(50,50); logical
    // (15,15)/(35,35) empty quadrants → device (30,30)/(70,70).
    assert_covered(&rgba, w, 10, 10, "scale 2.0");
    assert_covered(&rgba, w, 50, 50, "scale 2.0");
    assert_empty_cell(&rgba, w, 30, 30, "scale 2.0");
    assert_empty_cell(&rgba, w, 70, 70, "scale 2.0");
}

/// (9) Tint wins over a pattern paint: a tinted icon collapses the pattern to
/// the flat tint mask — the whole rect (INCLUDING a would-be-empty tile
/// quadrant) renders in the tint colour.
#[test]
fn tinted_pattern_collapses_to_tint_mask() {
    let icon = Icon::template(TILED_CELL_SVG)
        .expect("parse tiled-cell SVG (tinted)")
        .tint(openapp_paint::Color::rgb(0xFF, 0x00, 0x00));
    let (w, _h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize tinted pattern");

    // (15,15) is an EMPTY quadrant untinted; under the tint mask the paint is
    // a solid fill of the whole path geometry → opaque RED there too.
    let (r, g, _b, a) = px(&rgba, w, 15, 15);
    assert!(
        a > 200 && r > 200 && g < 60,
        "tint must collapse the pattern to a flat RED mask over the whole rect \
         — rgba at (15,15)=({r},{g},_,{a})"
    );
}

/// (10) Totality: a sub-pixel pattern rect (0.4×0.4 — valid `NonZeroRect`,
/// ceils to a 1×1 device tile) must rasterize without panicking and return a
/// buffer. Pins the degenerate-input path through `pattern_shader`.
#[test]
fn subpixel_pattern_rect_rasterizes_without_panic() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
      <defs>
        <pattern id="p" x="0" y="0" width="0.4" height="0.4" patternUnits="userSpaceOnUse">
          <rect x="0" y="0" width="0.4" height="0.4" fill="#00C800"/>
        </pattern>
      </defs>
      <rect x="0" y="0" width="100" height="100" fill="url(#p)"/>
    </svg>"##;
    let icon = Icon::template(svg).expect("parse sub-pixel pattern SVG");
    let out = icon.rasterize_to_rgba_for_test(100.0, 100.0, 1.0);
    let (w, h, rgba) = out.expect("sub-pixel pattern must still rasterize (no panic, no None)");
    assert_eq!((w, h), (100, 100));
    assert_eq!(rgba.len(), 100 * 100 * 4);
}

/// (3) Group `mask` (luminance) genuinely masks out the uncovered half. This
/// paint is a SOLID colour, so — unlike the gradient witnesses — it renders
/// even pre-fix; the RED comes purely from the un-applied mask leaving the
/// right half opaque.
#[test]
fn group_luminance_mask_masks_out() {
    let icon = Icon::original(MASKED_SVG).expect("parse masked SVG");
    let (w, _h, rgba) = icon
        .rasterize_to_rgba_for_test(100.0, 100.0, 1.0)
        .expect("rasterize masked");

    // Left half (under the white mask content) stays visible & red.
    let (lr, _lg, _lb, la) = px(&rgba, w, 25, 50);
    assert!(
        la > 0 && lr > 150,
        "left half (white mask region) must remain visible RED — rgba=({lr},..,{la})"
    );

    // Right half (no mask content → luminance 0) is masked OUT → transparent.
    let (_rr, _rg, _rb, ra) = px(&rgba, w, 75, 50);
    assert_eq!(
        ra, 0,
        "mask must clip out the right half (no mask luminance there) — got alpha={ra}; \
         an un-applied mask leaves it opaque"
    );
}
