//! Phase 4.13 probe T8 — scale is applied EXACTLY ONCE at the Skia
//! raster, per frame, on the persistent painter (intended GREEN).
//!
//! ## Seam
//!
//! SA48: every frame begins at the identity matrix and applies
//! `canvas.scale(scale_factor, scale_factor)` exactly once for Hi-DPI.
//! The persistent `WindowPainterState` owns the Skia `Canvas` across
//! frames (P1.9.3 QW2), so the per-frame `scale()` call is at risk of
//! COMPOUNDING — frame 0 lands at 2x, frame 1 at 4x, frame N at
//! 2^(N+1) — unless `begin_frame_into` resets the matrix to identity
//! before scaling. SA48's `reset_matrix()` fix guards exactly that.
//!
//! ## What T8 pins (distinct from the SA48 cross-frame seam test)
//!
//! `seam_painter_cross_frame_matrix_stability.rs` asserts cross-frame
//! EQUALITY (frame N == frame N+1) and the full 9-element matrix.
//! T8 is the narrower, complementary witness the Phase-4.13 pipeline
//! map calls for: render TWO frames at scale_factor 2.0 on a SINGLE
//! persistent painter state and assert the absolute canvas scale is
//! exactly 2.0 on BOTH frames — i.e. the scale factor was applied
//! ONCE, never compounded to 4.0 (frame 1) or 8.0 (a hypothetical
//! frame 2). The observable is the measured canvas-matrix scaleX /
//! scaleY entry read through `__sa48_canvas_matrix_m9_for_test` — a
//! band-aid-immune downstream value (the real local-to-device
//! transform the canvas would hand to widget paint code), NOT a
//! return value or a source-grep proxy.
//!
//! ## Status
//!
//! Intended GREEN: today the SA48 `reset_matrix()` fix keeps the scale
//! single-application, so both frames read scaleX==scaleY==2.0. This
//! probe is the regression guard / coverage witness for that property.
//! Were the `reset_matrix()` call ever dropped, frame 2 here would
//! read 4.0 and the probe would go RED.

#![forbid(unsafe_code)]

use openapp_paint::{SkiaPainter, WindowPainterState};

/// macOS retina logical→physical scale factor — the canonical
/// user-impact scenario for the compounding bug.
const RETINA_SCALE: f32 = 2.0;

/// Representative window size; the scale factor is the load-bearing
/// lever, the size is incidental (kept small to bound raster alloc).
const SIZE_PX: (u32, u32) = (200, 100);

/// Skia row-major 3x3 layout: index 0 is scaleX, index 4 is scaleY.
const SCALE_X: usize = 0;
const SCALE_Y: usize = 4;

/// Drive one simulated frame against the persistent state: call the
/// SA48 softbuffer-free `begin_frame_into` analogue (the production
/// canvas-state init mirrored step-for-step), read the canvas matrix,
/// end the frame, and round-trip the state back out so the NEXT frame
/// reuses the SAME persistent `Canvas` (mirrors the production
/// `OwnedWindow.painter` lifecycle — the persistence is what exposes
/// compounding).
///
/// Returns `(scaleX, scaleY, returned_state)`.
fn run_one_frame(state: WindowPainterState, scale_factor: f32) -> (f32, f32, WindowPainterState) {
    let lt_glyphs = state.glyph_count_lifetime();
    let lt_fills = state.fill_pixel_count_lifetime();
    let mut painter = SkiaPainter::__sa48_begin_frame_into_for_test(state, SIZE_PX, scale_factor);
    let m = painter
        .__sa48_canvas_matrix_m9_for_test()
        .expect("non-zero-size raster surface produces a canvas matrix");
    painter.end_frame();
    let next_state = painter.end_frame_back_into(lt_glyphs, lt_fills);
    (m[SCALE_X], m[SCALE_Y], next_state)
}

/// **T8 (intended GREEN).** Two frames at scale_factor 2.0 on the
/// SAME persistent painter state. The canvas scale must read exactly
/// 2.0 on BOTH frames — single application, never compounding to 4.0.
///
/// Downstream observable: the canvas local-to-device matrix's scaleX /
/// scaleY entries (the transform widget paint actually receives), read
/// via `__sa48_canvas_matrix_m9_for_test`. If the SA48 `reset_matrix()`
/// fix regressed, frame 2 would read 4.0 here and trip the assertion
/// at the genuine downstream value — not at setup.
#[test]
fn probe_scale_applied_exactly_once_across_two_persistent_frames() {
    let state0 = WindowPainterState::new();

    // Frame 1: fresh-from-identity canvas, scale(2,2) applied once.
    let (f1_x, f1_y, state1) = run_one_frame(state0, RETINA_SCALE);

    // Frame 2: SAME persistent canvas reused. If `begin_frame_into`
    // failed to reset the matrix to identity, the prior 2x would still
    // live on the canvas and a SECOND scale(2,2) would compound it to
    // 4x. The single-application contract requires this stays 2.0.
    let (f2_x, f2_y, _state2) = run_one_frame(state1, RETINA_SCALE);

    assert_eq!(
        f1_x, RETINA_SCALE,
        "T8: frame 1 canvas scaleX must be exactly {RETINA_SCALE} \
         (single scale application on a fresh-identity canvas).\n  \
         got scaleX = {f1_x}"
    );
    assert_eq!(
        f1_y, RETINA_SCALE,
        "T8: frame 1 canvas scaleY must be exactly {RETINA_SCALE}.\n  \
         got scaleY = {f1_y}"
    );

    // The load-bearing single-application assertion: frame 2 on the
    // persistent canvas must STILL be 2.0, NOT 4.0. A regression that
    // dropped `reset_matrix()` lands here at 4.0 (2x compounded by a
    // second scale(2,2)).
    assert_eq!(
        f2_x,
        RETINA_SCALE,
        "T8: frame 2 canvas scaleX must be exactly {RETINA_SCALE} — \
         the scale must be applied ONCE per frame, not compounded \
         across the persistent canvas (a regressed `reset_matrix()` \
         would read {compound} here).\n  got scaleX = {f2_x}",
        compound = RETINA_SCALE * RETINA_SCALE
    );
    assert_eq!(
        f2_y, RETINA_SCALE,
        "T8: frame 2 canvas scaleY must be exactly {RETINA_SCALE} — \
         single application, not compounded.\n  got scaleY = {f2_y}",
    );
}
