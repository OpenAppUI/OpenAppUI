//! **P1.10.1 A7 — Cross-frame paint-state stability temporal seam.**
//!
//! ## What this test asserts
//!
//! A canonical paint operation (a 4x4 red filled rectangle at
//! origin, rendered with `Paint::Solid(Color::rgb(255, 0, 0))`)
//! produces byte-identical pixel output across ≥3 consecutive
//! frames driven against the same persistent
//! [`openapp_paint::WindowPainterState`]. Drift between frames in
//! the rendered RGBA pixel value indicates a per-frame paint-state
//! leak — the load-bearing observable for A7.
//!
//! ## Documented degradation per the P1.10.1 spec
//!
//! Skia's `Canvas` does NOT have a persistent "current paint" — the
//! `SkPaint` struct is constructed fresh in
//! `paint_convert::build_fill_paint` for every `fill_*` /
//! `stroke_*` call (see
//! `crates/openapp-paint/src/skia/paint_convert.rs::build_fill_paint`).
//! There is no canvas-resident accessor like
//! `current_color()` / `current_alpha()`; the v0.1 Skia raster
//! backend simply doesn't admit "read the canvas's current paint
//! defaults" because no such state exists at the canvas level.
//!
//! The seam-leak shape A7 catches is a future refactor that
//! promotes a `SkPaint` field onto `WindowPainterState` /
//! `SkiaPainter` for amortization (e.g., reusing a single
//! `SkPaint` across draws to avoid allocation) and forgets to
//! reset its mutable fields per frame. Such a refactor is plausible
//! — a "paint cache" would naturally evolve into a "paint
//! amortization buffer" — and an unreset paint between frames
//! would surface as: frame 1 paints with default (red), frame 2
//! paints with whatever the LAST per-call mutation left in the
//! shared SkPaint (e.g., a stroke widget's stroke width survives
//! into frame 2's fill operations).
//!
//! Per the spec's degradation guidance: "If any of these hooks
//! become unwieldy ..., DEGRADE gracefully — assert via
//! behavioral observation (e.g., paint a known sequence and assert
//! pixel output matches expected for default state)." This test
//! does exactly that — it paints a known fixture and asserts the
//! pixel output is byte-equal across frames. A future global-
//! `SkPaint` refactor that broke this invariant would surface
//! here at the pixel boundary.
//!
//! ## Why a single-frame test cannot catch this
//!
//! A single-frame test paints the fixture ONCE; the paint state
//! is fresh on first construction so the rendered pixel matches
//! expected. The leak shape is "frame N+1 inherits frame N's
//! mutated paint state"; that needs ≥2 frames to surface. The AP#12
//! BINDING binds ≥3 frames; this test exercises 3.
//!
//! ## Cross-frame state structure exercised
//!
//! `WindowPainterState`'s persistent canvas + the per-frame
//! `SkiaPainter` paint conversion path. Today the path constructs
//! fresh `SkPaint`s per call; this test pins that contract
//! behaviorally so a future refactor cannot silently break it.
//!
//! ## SA48-pattern foreign-type discipline
//!
//! Driven via `__sa48_begin_frame_into_for_test` +
//! `__p1_10_1_paint_state_snapshot_for_test` — the latter is a new
//! __test-support hook returning a `[u8; 4]` RGBA pixel value (no
//! `skia_safe::*` leak) per anti-pattern #2.

#![forbid(unsafe_code)]

use openapp_paint::{SkiaPainter, WindowPainterState};

const RETINA_SCALE: f32 = 2.0;
const SIZE_PX: (u32, u32) = (256, 128);

/// Drive one frame; render a 4x4 red square fixture at origin,
/// capture pixel (1,1) RGBA, return the round-tripped state.
fn capture_frame_pixel(
    state: WindowPainterState,
    scale: f32,
) -> (Option<[u8; 4]>, WindowPainterState) {
    let lt_glyphs = state.glyph_count_lifetime();
    let lt_fills = state.fill_pixel_count_lifetime();
    let mut painter = SkiaPainter::__sa48_begin_frame_into_for_test(state, SIZE_PX, scale);
    let pixel = painter.__p1_10_1_paint_state_snapshot_for_test();
    painter.end_frame();
    let next_state = painter.end_frame_back_into(lt_glyphs, lt_fills);
    (pixel, next_state)
}

/// **P1.10.1 A7 — cross-frame paint-state stability.** Drive 3
/// consecutive frames; render the same fixture in each; assert
/// pixel output is byte-equal across frames.
///
/// **What "byte-equal" pins.** Any future refactor that promoted a
/// shared `SkPaint` onto `WindowPainterState` / `SkiaPainter` would
/// have to either (a) reset the paint per frame (this test passes)
/// or (b) leak per-frame mutations into the next frame (this test
/// fails). The pixel-level observation is sensitive enough to catch
/// alpha drift, color drift, AA toggle, or blend-mode drift —
/// every documented field of the AP#12 BINDING wording's "paint
/// state" enumeration ("color, alpha, blend mode, anti-aliasing,
/// color filter").
#[test]
fn seam_temporal_paint_state_stable_across_three_frames() {
    let state0 = WindowPainterState::new();

    let (px1, state1) = capture_frame_pixel(state0, RETINA_SCALE);
    let (px2, state2) = capture_frame_pixel(state1, RETINA_SCALE);
    let (px3, _state3) = capture_frame_pixel(state2, RETINA_SCALE);

    assert!(
        px1.is_some(),
        "P1.10.1 A7 — frame 1 paint-state snapshot returned None; \
         expected RGBA readback from a non-zero-size raster surface."
    );

    let p1 = px1.unwrap();
    let p2 = px2.expect("frame 2 RGBA readback");
    let p3 = px3.expect("frame 3 RGBA readback");

    // Witness: the fixture is a red square; the read pixel should
    // be approximately (255, 0, 0, 255) modulo any sRGB / blend
    // rounding. Don't pin the exact value — pin cross-frame equality.
    assert_eq!(
        p1, p2,
        "P1.10.1 A7 — frame 1 pixel ({:?}) != frame 2 pixel ({:?}). \
         Paint state is leaking across frames. The canonical fixture \
         (red filled rect at origin, AA off) MUST produce identical \
         pixel output every frame; drift signals a future refactor \
         introduced a shared `SkPaint` whose state is not being reset \
         per frame.",
        p1, p2
    );
    assert_eq!(
        p2, p3,
        "P1.10.1 A7 — frame 2 pixel ({:?}) != frame 3 pixel ({:?}). \
         Compounding signal — second-vs-third confirms the leak is \
         persistent across frames.",
        p2, p3
    );

    // Sanity check: the read pixel should at minimum have non-zero
    // red and zero green/blue (the fixture is `Color4f::new(1.0,
    // 0.0, 0.0, 1.0)` with AA off, drawing into a 256x128 canvas at
    // 2x scale). If the readback is `[0, 0, 0, 0]` something is
    // wrong with the readback path itself.
    assert!(
        p1[0] > 200,
        "P1.10.1 A7 — frame 1 red channel ({}) is too low; \
         expected ~255 from a Color4f::new(1.0, 0.0, 0.0, 1.0) fill. \
         Readback path may be broken.",
        p1[0]
    );
    assert!(
        p1[1] < 50 && p1[2] < 50,
        "P1.10.1 A7 — frame 1 green/blue channels ({}, {}) are too \
         high; expected ~0 from a pure-red fill.",
        p1[1],
        p1[2]
    );
}
