//! **C3 — `Shadow::spread` is honored at the Skia draw site (behavioral).**
//!
//! `Shadow::spread` is documented (`shadow.rs:16`) as an outward expansion
//! (negative = contraction) of the casting footprint applied *before* the
//! blur. Before the C3 fix the only production draw site
//! (`skia/painter.rs::draw_shadow`) dropped `spread` on the floor — its
//! inline comment read "Phase 0 maps directly to Skia's filter parameters
//! without spread" — so a positive or negative `spread` had ZERO visual
//! effect.
//!
//! This witness drives the REAL `Painter::draw_shadow` over a real
//! rectangle path (built via the `Path::rect_for_test` __test-support seam,
//! since `openapp-paint` ships no public path-builder at v0.1) into a
//! transparent raster surface, reads the pixels back, and counts the
//! NON-TRANSPARENT footprint (alpha > 0). It asserts:
//!
//!   * `spread > 0` casts a STRICTLY LARGER footprint than `spread == 0`;
//!   * `spread < 0` casts a STRICTLY SMALLER footprint than `spread == 0`.
//!
//! Both are behavioral assertions on real rasterized alpha — NOT on source
//! text, NOT on "a draw call happened." The geometry is chosen (offset
//! (0,0), blur 0) so the only thing that can move the footprint is the
//! spread morphology filter.
//!
//! # Load-bearing mutation (AP#18)
//!
//! Neuter the C3 fix (feed `None` as the `drop_shadow` input regardless of
//! spread) and the spread=12 footprint collapses back to the spread=0
//! footprint — the `>` assertion in `positive_spread_strictly_enlarges`
//! goes RED. This proves the test pins the spread WIRING, not a tautology.

#![forbid(unsafe_code)]

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Painter, Path, Shadow};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 160;
const H: i32 = 160;

/// The casting rectangle — a 40×40 square centered in the surface, well
/// clear of every edge so a positive spread (up to ~16px) cannot clip
/// against the surface bounds (which would defeat the "strictly larger"
/// comparison).
const RECT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(60.0, 60.0),
    size: openapp_geo::Size {
        width: 40.0,
        height: 40.0,
    },
};

/// Allocate a fresh raster surface pre-cleared to FULLY TRANSPARENT so the
/// only non-transparent pixels are the ones `draw_shadow` paints.
fn transparent_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0x00, 0x00, 0x00, 0x00));
    surface
}

/// Render one `draw_shadow` of `RECT` with the given `spread` and return
/// the count of non-transparent (alpha > 0) pixels in the result. Offset is
/// (0,0) and blur is 0.0 so the footprint is governed solely by `spread`.
fn shadow_footprint(spread: f32) -> u64 {
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    let path = Path::rect_for_test(RECT);
    painter.draw_shadow(
        &path,
        &Shadow::new(
            openapp_geo::space::Point::new(0.0, 0.0),
            0.0,
            // Fully-opaque so every covered pixel reads alpha == 0xFF.
            Color::rgba(0x00, 0x00, 0x00, 0xFF),
        )
        .with_spread(spread),
    );
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);
    rgba.chunks_exact(4).filter(|px| px[3] != 0).count() as u64
}

/// Read a surface back as canonical RGBA8 (`[R, G, B, A]` per pixel,
/// `W * 4`-byte rows), `Unpremul` so the alpha byte is the literal coverage
/// value (mirrors `icon::rasterize_to_rgba_for_test`).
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

// ── Sanity floor: the spread=0 shadow is non-blank ────────────────────
//
// Guards against a degenerate "0 vs 0" false-green: if the baseline shadow
// rasterized nothing, the strict-inequality arms below would be comparing
// emptiness against emptiness.

#[test]
fn baseline_shadow_is_non_blank() {
    let base = shadow_footprint(0.0);
    assert!(
        base > 0,
        "the spread=0 shadow rasterized ZERO non-transparent pixels — the \
         footprint comparisons would be vacuous (the rect path or draw_shadow \
         produced nothing)."
    );
    // The 40×40 path should cover on the order of 1600 px; assert a generous
    // floor so a "one stray pixel" baseline can't sneak a false-green past
    // the strict-inequality arms.
    assert!(
        base >= 1_000,
        "spread=0 footprint {base} px is implausibly small for a 40×40 casting \
         rect — expected ~1600 px."
    );
}

// ── The C3 behavioral gate: positive spread STRICTLY enlarges ─────────

#[test]
fn positive_spread_strictly_enlarges() {
    let base = shadow_footprint(0.0);
    let spread = shadow_footprint(12.0);
    assert!(
        spread > base,
        "Shadow::spread is being dropped: spread=12 footprint ({spread} px) is \
         NOT strictly larger than spread=0 ({base} px). Positive spread must \
         inflate the casting footprint (dilate) before the blur."
    );
}

// ── Negative spread STRICTLY contracts ────────────────────────────────

#[test]
fn negative_spread_strictly_contracts() {
    let base = shadow_footprint(0.0);
    let contracted = shadow_footprint(-12.0);
    assert!(
        contracted < base,
        "Shadow::spread is being dropped: spread=-12 footprint ({contracted} px) \
         is NOT strictly smaller than spread=0 ({base} px). Negative spread must \
         contract the casting footprint (erode) before the blur."
    );
    // It must still rasterize SOMETHING — a 40×40 rect eroded by 12 leaves a
    // ~16×16 core, so the erode must not annihilate the whole shadow.
    assert!(
        contracted > 0,
        "spread=-12 eroded the entire 40×40 shadow away ({contracted} px) — the \
         erode radius was applied as a too-large contraction."
    );
}

// ── Monotonicity: larger positive spread ⇒ larger footprint ───────────
//
// Strengthens the wiring proof — the footprint must track the spread
// MAGNITUDE, not merely flip on for any non-zero value.

#[test]
fn footprint_grows_monotonically_with_spread() {
    let s4 = shadow_footprint(4.0);
    let s12 = shadow_footprint(12.0);
    assert!(
        s12 > s4,
        "footprint did not grow with spread magnitude: spread=12 ({s12} px) was \
         not strictly larger than spread=4 ({s4} px)."
    );
}

// ── Finiteness-SSOT: a non-finite spread degrades to the spread=0 no-op ─
//
// A NaN / infinite spread must NOT panic and must NOT reach the morphology
// filter with a non-finite radius — it degrades to the zero-spread path.

#[test]
fn non_finite_spread_degrades_to_zero_no_panic() {
    let base = shadow_footprint(0.0);
    let nan = shadow_footprint(f32::NAN);
    let inf = shadow_footprint(f32::INFINITY);
    assert_eq!(
        nan, base,
        "NaN spread did not degrade to the spread=0 footprint (finiteness-SSOT \
         violated): NaN={nan} px vs base={base} px."
    );
    assert_eq!(
        inf, base,
        "+inf spread did not degrade to the spread=0 footprint (finiteness-SSOT \
         violated): inf={inf} px vs base={base} px."
    );
}

// ── Full-erosion boundary: |spread| ≥ half the rect extent ─────────────
//
// The 40×40 rect eroded by 20px-per-side annihilates to a 0-extent core. The
// erode must NOT panic and must yield a (near-)empty footprint — guards the
// erode-radius mapping against a future change that silently regrows a garbage
// footprint at the boundary the smaller `-12` case never reaches.

#[test]
fn full_erosion_does_not_panic_and_yields_near_empty_footprint() {
    let base = shadow_footprint(0.0);
    let annihilated = shadow_footprint(-20.0);
    assert!(
        annihilated < base,
        "spread=-20 (erode ≥ half-extent) must still be strictly smaller than \
         the spread=0 footprint: got {annihilated} px vs base {base} px."
    );
    // A 40×40 rect eroded by 20px each side collapses to ~0 area; allow a small
    // antialiasing fringe but assert it is a tiny fraction of the baseline.
    assert!(
        annihilated <= base / 8,
        "spread=-20 must annihilate the 40×40 rect to a near-empty footprint \
         (≤ 1/8 of baseline); got {annihilated} px vs base {base} px."
    );
}
