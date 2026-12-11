//! **P1.10.1 A2 — Scale-factor lifecycle temporal seam.**
//!
//! ## What this test asserts
//!
//! Across the FIRST 3 consecutive frames of a freshly-constructed
//! [`openapp_paint::WindowPainterState`] painted at a fixed retina-
//! scale factor, the canvas's `total_matrix()` MUST be byte-identical
//! at every frame's `begin_frame_into` exit point. There is NO
//! "scale=1.0 default, scale=2.0 corrected on frame 1+ε" transient.
//!
//! ## Why a single-frame test cannot catch this
//!
//! The single-frame test at `paint_cache_hit_ratio.rs` /
//! `seam_painter_parity.rs` constructs the painter ONCE, paints
//! ONCE, and asserts. It cannot witness a "frame 1 paints at scale
//! 1.0, frame 2 reads the actual DPI from winit, frame 2+ paints at
//! scale 2.0" lifecycle transient — exactly the SA34 hint shape
//! (which was a hint of this gap; SA34 closed the hit-test side, NOT
//! the paint side). Per the AP#12 BINDING wording: "single-frame
//! tests are insufficient for any persistent-state structure; they
//! witness the producer's output on frame 1 but cannot witness the
//! contract that frame N+1's `begin_frame` sees a clean slate."
//!
//! The SA48 cross-frame matrix test (already shipped at
//! `seam_painter_cross_frame_matrix_stability.rs`) covers a closely-
//! related invariant — matrix non-compounding under a persistent
//! canvas — but its assertion shape ("frame 2 matrix == frame 1
//! matrix") doesn't pin DOWN that frame 1 itself starts at the
//! requested scale. A scale-factor lifecycle bug ("frame 1 paints at
//! 1.0 because the platform hadn't reported the DPI yet, frame 2
//! corrects to 2.0") would PASS the cross-frame stability test (both
//! frames stable at 2.0 from frame 2 onward) while FAILING this
//! lifecycle assertion (frame 1 wasn't at 2.0).
//!
//! ## Cross-frame state structure exercised
//!
//! `WindowPainterState`'s persistent `RasterSurface` + canvas. The
//! canonical SA48 motivation describes the canvas matrix as cross-
//! frame state; this test pins the LIFECYCLE entry-point semantics
//! of that state on the first frame.
//!
//! ## SA48-pattern foreign-type discipline
//!
//! Driven via `__sa48_begin_frame_into_for_test` /
//! `__sa48_canvas_matrix_m9_for_test`, the same softbuffer-free
//! analogue used by SA48's seam regression test. No new __test-support
//! hook required for A2 (matrix readback is the load-bearing
//! observable; `__sa48_canvas_matrix_m9_for_test` already exposes
//! it).

#![forbid(unsafe_code)]

use openapp_paint::{SkiaPainter, WindowPainterState};

/// Retina logical→physical scale factor — the canonical motivating
/// scenario from SA34/SA48.
const RETINA_SCALE: f32 = 2.0;

/// Window size — 256x128 matches the SA48 canonical fixture so any
/// debugging cross-references between A2 and A4 is straightforward.
const SIZE_PX: (u32, u32) = (256, 128);

/// Expected matrix after `scale(2.0, 2.0)` on a freshly-reset canvas
/// matrix — same shape as SA48's `SCALE_2X_M9`.
const SCALE_2X_M9: [f32; 9] = [2.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0];

/// Run a single simulated frame at the given scale factor — drive
/// `__sa48_begin_frame_into_for_test`, capture the matrix, return
/// the state via `end_frame_back_into` so the next frame inherits
/// the persistent surface.
fn run_one_frame(state: WindowPainterState, scale: f32) -> ([f32; 9], WindowPainterState) {
    let lt_glyphs = state.glyph_count_lifetime();
    let lt_fills = state.fill_pixel_count_lifetime();
    let mut painter = SkiaPainter::__sa48_begin_frame_into_for_test(state, SIZE_PX, scale);
    let m = painter
        .__sa48_canvas_matrix_m9_for_test()
        .expect("non-zero-size raster surface produces a canvas matrix");
    painter.end_frame();
    let next_state = painter.end_frame_back_into(lt_glyphs, lt_fills);
    (m, next_state)
}

fn fmt_m9(m: &[f32; 9]) -> String {
    format!(
        "[scaleX={:.4}, skewX={:.4}, transX={:.4}, \
         skewY={:.4}, scaleY={:.4}, transY={:.4}, \
         persp0={:.4}, persp1={:.4}, persp2={:.4}]",
        m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8]
    )
}

/// **P1.10.1 A2 — scale-factor lifecycle.** First 3 consecutive
/// frames at scale=2.0 must produce IDENTICAL matrices, exactly
/// equal to `diag(2,2,1)`. There is no "frame 1 at scale=1.0
/// transient" — every frame from frame 1 is at the requested scale.
#[test]
fn seam_temporal_scale_factor_lifecycle_no_first_frame_transient() {
    let state0 = WindowPainterState::new();

    // Frame 1 — the load-bearing assertion. Pre-fix would be
    // identity (1x) if a "default 1.0 → real DPI" transition existed
    // (the SA34 hint shape applied to paint).
    let (m1, state1) = run_one_frame(state0, RETINA_SCALE);
    assert_eq!(
        m1,
        SCALE_2X_M9,
        "P1.10.1 A2 — frame 1 matrix MUST be exactly diag(2,2,1) \
         (no transient default-1.0 → real-DPI snap on frame 2).\n  \
         expected: {}\n  got:      {}\n\
         The SA34-hint shape applied to paint: a transient that \
         leaves frame 1 painted at scale 1.0 and only corrects on \
         frame 2 would visibly snap content into place — \
         user-perceptible as 'app loads at wrong size, then snaps to \
         correct size half-a-frame later.'",
        fmt_m9(&SCALE_2X_M9),
        fmt_m9(&m1)
    );

    // Frames 2 and 3 — extend the lifecycle invariant across ≥3
    // frames per AP#12 BINDING ("State persisted across frames ...
    // MUST be exercised across at least 3 consecutive frames").
    let (m2, state2) = run_one_frame(state1, RETINA_SCALE);
    let (m3, _state3) = run_one_frame(state2, RETINA_SCALE);

    assert_eq!(
        m1,
        m2,
        "P1.10.1 A2 — frame 1 vs frame 2 lifecycle:\n  \
         frame 1: {}\n  frame 2: {}",
        fmt_m9(&m1),
        fmt_m9(&m2)
    );
    assert_eq!(
        m2,
        m3,
        "P1.10.1 A2 — frame 2 vs frame 3 lifecycle:\n  \
         frame 2: {}\n  frame 3: {}",
        fmt_m9(&m2),
        fmt_m9(&m3)
    );
}

/// **P1.10.1 A2 strengthening — sub-frame frame-0 invariant.** A
/// freshly-constructed `WindowPainterState` (zero frames painted)
/// followed by a single `__sa48_begin_frame_into_for_test` MUST
/// produce the requested scale immediately. This pins the "no
/// pre-frame-1 default state" invariant.
#[test]
fn seam_temporal_scale_factor_first_frame_matches_request_immediately() {
    let state = WindowPainterState::new();
    let (m, _next) = run_one_frame(state, RETINA_SCALE);
    assert_eq!(
        m,
        SCALE_2X_M9,
        "P1.10.1 A2 — first-ever frame on a fresh state must paint \
         at the requested scale.\n  expected: {}\n  got:      {}",
        fmt_m9(&SCALE_2X_M9),
        fmt_m9(&m)
    );
}
