//! SA48 — Per-frame canvas-state-stability seam regression test.
//!
//! **Producer:** [`openapp_paint::SkiaPainter::begin_frame_into`] —
//! the production redraw constructor wired in by P1.9.3 QW2 at
//! `crates/openapp-platform/src/app.rs:redraw`.
//! **Consumer:** the per-frame canvas matrix that widget paint code
//! reads through `Painter::scale` / `Painter::translate` /
//! `Painter::clip_rect` etc.
//!
//! ## The seam contract (BINDING per anti-pattern #9)
//!
//! Every frame begins with the canvas matrix at identity, then applies
//! `scale(scale_factor, scale_factor)` ONCE for Hi-DPI. The cross-frame
//! handshake invariant: frame N+1's matrix MUST be byte-equal to frame
//! N's matrix when `(scale_factor, size_px)` are unchanged. Any
//! deviation is the SA48-shape regression.
//!
//! ## SA48 motivation
//!
//! P1.9.3 QW2 promoted the cached `RasterSurface` (the owner of the
//! Skia `Canvas`) onto a persistent `WindowPainterState` so the
//! per-window paint cache + raster allocation amortize across frames.
//! The pre-P1.9.3 implicit per-frame matrix reset (a fresh
//! `RasterSurface::new()` per frame meant a fresh identity-matrix
//! canvas every frame) disappeared with that promotion — but the
//! `canvas.scale(scale_factor, scale_factor)` call survived. Result on
//! a 2.0-scale retina display: frame 0's matrix is 2x, frame 1
//! compounds to 4x, frame N reaches 2^(N+1). After ~5 frames the
//! widget content has zoomed into the top-left far enough to be
//! unreadable; after ~10 frames it's a single corner pixel.
//!
//! Production user impact: `widget-showcase` and `text-playground`
//! were unusable on retina hardware (the canonical post-`phase-1.9-
//! shipped` smoke regression).
//!
//! Pre-fix this test FAILS with frame 1's matrix = 2x but frame 2's
//! matrix = 4x and frame 3's matrix = 8x (cross-frame inequality).
//! Post-fix all three frames produce the same 2x matrix because
//! `begin_frame_into`'s body now calls `canvas.reset_matrix()` before
//! the `scale()` call, making the per-frame identity-matrix invariant
//! explicit.
//!
//! ## v0.1 friction (anti-pattern #9 carrier)
//!
//! `SkiaPainter::begin_frame_into` requires a real `softbuffer::
//! Buffer<'_, D, W>` which v0.1 cannot construct in-process without
//! booting winit (the same SA40-tracked friction that motivated the
//! existing seam tests at `seam_painter_parity.rs` /
//! `seam_skia_to_softbuffer.rs`). The seam test drives the matrix-init
//! body via the __test-support analogue
//! [`openapp_paint::SkiaPainter::__sa48_begin_frame_into_for_test`],
//! which mirrors the production constructor's canvas-state init step
//! -for-step (raster ensure → clear → `reset_matrix` → conditional
//! `scale`) sans softbuffer. The structural alignment between the
//! production constructor and the __test-support analogue is load
//! -bearing — when the production body changes shape (Phase-3 GPU
//! paint), this seam test's coverage stops mirroring production
//! unless the analogue is updated in lockstep. See the rustdoc on
//! `__sa48_begin_frame_into_for_test`.

#![forbid(unsafe_code)]

use openapp_paint::{SkiaPainter, WindowPainterState};

/// Retina logical→physical scale factor — the canonical user-impact
/// scenario. macOS reports 2.0 on every Retina device; widget content
/// must paint in logical-px so we apply `scale(2, 2)` at the canvas.
const RETINA_SCALE: f32 = 2.0;

/// Window size big enough to be representative without bloating Skia
/// raster allocation. The scale factor is the load-bearing lever
/// here — the size is incidental.
const SIZE_PX: (u32, u32) = (256, 128);

/// Identity 3x3 matrix (Skia's row-major layout: scaleX, skewX,
/// transX, skewY, scaleY, transY, persp0, persp1, persp2).
const IDENTITY_M9: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// Expected matrix after `scale(2, 2)` on a fresh identity canvas:
/// scaleX=2, scaleY=2, all other entries unchanged from identity.
const SCALE_2X_M9: [f32; 9] = [2.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0];

/// Run a single simulated frame — drive `__sa48_begin_frame_into_for_test`,
/// capture the canvas matrix, then return the state via
/// `end_frame_back_into` so the next frame reuses it (mirrors
/// production `OwnedWindow.painter` round-trip).
///
/// Returns `(matrix_m9, returned_state)`.
fn run_one_frame(state: WindowPainterState, scale_factor: f32) -> ([f32; 9], WindowPainterState) {
    let lt_glyphs = state.glyph_count_lifetime();
    let lt_fills = state.fill_pixel_count_lifetime();
    let mut painter = SkiaPainter::__sa48_begin_frame_into_for_test(state, SIZE_PX, scale_factor);
    let m = painter
        .__sa48_canvas_matrix_m9_for_test()
        .expect("non-zero-size raster surface produces a canvas matrix");
    painter.end_frame();
    let next_state = painter.end_frame_back_into(lt_glyphs, lt_fills);
    (m, next_state)
}

/// Format the M9 matrix for assertion error messages. Skia's row-major
/// layout: `[scaleX, skewX, transX, skewY, scaleY, transY, persp0,
/// persp1, persp2]`.
fn fmt_m9(m: &[f32; 9]) -> String {
    format!(
        "[scaleX={:.4}, skewX={:.4}, transX={:.4}, \
         skewY={:.4}, scaleY={:.4}, transY={:.4}, \
         persp0={:.4}, persp1={:.4}, persp2={:.4}]",
        m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8]
    )
}

/// **SA48 SEAM REGRESSION TEST (CRITICAL).** Drive
/// `begin_frame_into` + `end_frame_back_into` for 3 frames at retina
/// scale (2.0) against a single persistent `WindowPainterState`.
/// Assert: every frame's matrix == 2x scale (NOT identity, NOT 4x,
/// NOT 8x — exactly 2x). Pre-SA48 fix: frames 1/2/3 produce 2x/4x/8x
/// (compounding). Post-fix: all three frames produce 2x.
#[test]
fn seam_painter_cross_frame_matrix_is_stable_under_retina_scale() {
    let state0 = WindowPainterState::new();

    let (m1, state1) = run_one_frame(state0, RETINA_SCALE);
    let (m2, state2) = run_one_frame(state1, RETINA_SCALE);
    let (m3, _state3) = run_one_frame(state2, RETINA_SCALE);

    // Cross-frame stability: frame N's matrix == frame N+1's matrix.
    // The load-bearing SA48 regression assertion. Pre-fix this trips
    // because `canvas.scale()` compounds across persistent-Canvas
    // frames; m2 = 2 * m1, m3 = 4 * m1.
    assert_eq!(
        m1,
        m2,
        "SA48 cross-frame matrix stability — frame 1 != frame 2.\n  \
         frame 1: {}\n  frame 2: {}\n\
         The persistent `WindowPainterState`'s canvas matrix is \
         compounding across frames; `begin_frame_into` must call \
         `canvas.reset_matrix()` before `canvas.scale()` so every \
         frame starts at identity.",
        fmt_m9(&m1),
        fmt_m9(&m2)
    );
    assert_eq!(
        m2,
        m3,
        "SA48 cross-frame matrix stability — frame 2 != frame 3.\n  \
         frame 2: {}\n  frame 3: {}\n\
         Compounding signal — second-vs-third confirms the bug is \
         persistent across the persistent state, not a one-off \
         construction quirk.",
        fmt_m9(&m2),
        fmt_m9(&m3)
    );

    // Steady-state value: all three frames must equal exactly 2x
    // scale (the Hi-DPI logical→physical transform). Pre-fix only
    // frame 1 satisfies this; frames 2/3 land at 4x/8x. The check
    // distinguishes "matrix didn't change at all" (would pass cross-
    // frame stability vacuously if `scale()` were a no-op) from
    // "matrix is exactly the documented contract".
    assert_eq!(
        m1,
        SCALE_2X_M9,
        "SA48 frame 1 matrix mismatch.\n  expected: {}\n  got:      {}\n\
         Frame 1's matrix must be exactly the 2x Hi-DPI scale \
         transform (scaleX=2, scaleY=2, all other entries = identity \
         row).",
        fmt_m9(&SCALE_2X_M9),
        fmt_m9(&m1)
    );
}

/// **SA48 sibling.** At `scale_factor = 1.0` (non-retina), the
/// `canvas.scale()` call is skipped, so the only canvas-state effect
/// is `canvas.reset_matrix()` itself. Every frame's matrix must equal
/// identity. This pins the "no scale, no compounding" path.
#[test]
fn seam_painter_cross_frame_matrix_is_identity_at_scale_one() {
    let state0 = WindowPainterState::new();

    let (m1, state1) = run_one_frame(state0, 1.0);
    let (m2, state2) = run_one_frame(state1, 1.0);
    let (m3, _state3) = run_one_frame(state2, 1.0);

    assert_eq!(
        m1, m2,
        "SA48 cross-frame stability at scale=1.0 — frame 1 != frame 2"
    );
    assert_eq!(
        m2, m3,
        "SA48 cross-frame stability at scale=1.0 — frame 2 != frame 3"
    );
    assert_eq!(
        m1,
        IDENTITY_M9,
        "SA48 frame 1 matrix at scale=1.0 must be identity.\n  \
         expected: {}\n  got:      {}",
        fmt_m9(&IDENTITY_M9),
        fmt_m9(&m1)
    );
}

/// **SA48 sibling.** Mixed scale factors across frames (e.g. user
/// drags the window between a retina display and a non-retina display)
/// must produce the requested per-frame scale exactly — frame 1 at
/// scale=2.0 must NOT bleed into frame 2 at scale=1.0. Without the
/// `reset_matrix()` fix, frame 2 would carry the 2x scale from frame
/// 1 (matrix at frame 2 = 2x not 1x). With the fix, frame 2 = identity
/// (no scale applied).
#[test]
fn seam_painter_cross_frame_matrix_does_not_leak_prior_scale() {
    let state0 = WindowPainterState::new();

    // Frame 1 at retina scale.
    let (m1, state1) = run_one_frame(state0, RETINA_SCALE);
    assert_eq!(m1, SCALE_2X_M9, "frame 1 (retina): expected 2x scale");

    // Frame 2 at scale=1.0 — matrix must drop back to identity. Pre-
    // SA48 fix this fails because the prior 2x scale still lives on
    // the persistent canvas; `(scale - 1.0).abs() <= EPSILON` skips
    // the conditional `scale()` call but does NOT reset, so the
    // matrix stays at 2x.
    let (m2, _state2) = run_one_frame(state1, 1.0);
    assert_eq!(
        m2,
        IDENTITY_M9,
        "SA48 frame 2 matrix at scale=1.0 after a frame at scale=2.0:\n  \
         expected: {}\n  got:      {}\n\
         Prior frame's scale leaked into the persistent canvas.",
        fmt_m9(&IDENTITY_M9),
        fmt_m9(&m2)
    );
}

/// **P1.10.1 A4 strengthening — extreme-scale-factor cross-frame
/// stability.** SA48's original test surface covered scale ∈ {1.0,
/// 2.0} (the canonical retina dichotomy) plus the leak-prior-scale
/// shape. P1.10.1 strengthens A4 by sweeping extreme scale factors
/// (3.0 — Pro Display XDR @ 3x, 0.5 — sub-pixel-density external
/// monitor, 1.5 — fractional Windows DPI) across ≥3 consecutive
/// frames. The compounding-bug shape is identical at every scale
/// factor — pre-SA48 fix, scale=3.0 compounds to 9x at frame 2 and
/// 27x at frame 3 (3^N), scale=0.5 compounds to 0.25x at frame 2
/// (0.5^N), scale=1.5 compounds to 2.25x at frame 2 — all visible
/// regressions.
///
/// This test is the broader temporal-seam coverage that P1.10.1
/// (AP#12 BINDING) requires for every NEW persistent-state
/// structure. The fix in `begin_frame_into`'s body (`reset_matrix()`
/// before conditional `scale()`) is uniform across scale factors;
/// a regression that broke any one scale would surface here.
#[test]
fn seam_painter_cross_frame_matrix_stable_under_extreme_scale_factors() {
    // Scale sweep — covers high-DPI (3.0), low-DPI (0.5), and
    // fractional (1.5) regimes. Each is tested independently against
    // a fresh state so failures attribute cleanly to one scale.
    for scale in [3.0_f32, 0.5, 1.5] {
        let state0 = WindowPainterState::new();
        let (m1, state1) = run_one_frame(state0, scale);
        let (m2, state2) = run_one_frame(state1, scale);
        let (m3, _state3) = run_one_frame(state2, scale);

        // Cross-frame stability — three consecutive frames produce
        // the SAME matrix.
        assert_eq!(
            m1,
            m2,
            "SA48/A4 extreme-scale cross-frame stability — \
             scale={scale}, frame 1 != frame 2.\n  \
             frame 1: {}\n  frame 2: {}",
            fmt_m9(&m1),
            fmt_m9(&m2)
        );
        assert_eq!(
            m2,
            m3,
            "SA48/A4 extreme-scale cross-frame stability — \
             scale={scale}, frame 2 != frame 3.\n  \
             frame 2: {}\n  frame 3: {}",
            fmt_m9(&m2),
            fmt_m9(&m3)
        );

        // Steady-state value: matrix must be exactly diag(scale,
        // scale, 1). Catches a regression where matrix changed
        // (cross-frame stable in #1 vs #2 but not the documented
        // contract at frame N).
        let expected = [scale, 0.0, 0.0, 0.0, scale, 0.0, 0.0, 0.0, 1.0];
        assert_eq!(
            m1,
            expected,
            "SA48/A4 extreme-scale frame-1 matrix mismatch — \
             scale={scale}.\n  expected: {}\n  got:      {}",
            fmt_m9(&expected),
            fmt_m9(&m1)
        );
    }
}
