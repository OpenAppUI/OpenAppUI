//! **P1.10.1 A6 — Cross-frame save-stack depth stability temporal seam.**
//!
//! ## What this test asserts
//!
//! The Skia canvas's `save_count()` at `begin_frame_into` exit point
//! MUST be byte-equal to the entry-state save count across ≥3
//! consecutive frames. The entry-state save count is "zero +
//! `begin_frame`'s implicit device-scale-save"; for the
//! `__sa48_begin_frame_into_for_test` analogue the entry save count
//! is the canvas's depth after `reset_matrix()` + conditional
//! `scale()`.
//!
//! Within-frame, widget code calls `Painter::save()` /
//! `enter_save()` to push save scopes; each `save()` MUST be matched
//! by a corresponding `restore()` (or the `SaveScope` RAII guard's
//! `Drop` impl). At `end_frame`, the painter's
//! `restore_to_count(entry_save_count)` defensively restores back to
//! the entry depth — that's the production safety net (and is
//! already debug-asserted in `end_frame`'s body, see
//! `crates/openapp-paint/src/skia/painter.rs::end_frame`).
//!
//! The cross-frame contract: frame N+1's `begin_frame_into` MUST see
//! the same save count it saw at frame N's entry. Any deviation is
//! a save-stack leak — a future widget that does `save()` without
//! matching `restore()` and somehow bypasses the defensive
//! `restore_to_count` would manifest as monotonically-growing save
//! depth (1, 2, 3, ... N). The save count would eventually overflow
//! Skia's internal limit; well before that, painted content goes
//! corrupt because every save snapshots the THEN-current canvas
//! state and restoration semantics break.
//!
//! ## Why a single-frame test cannot catch this
//!
//! A save-stack leak at scale-1 within ONE frame is harmless — the
//! frame ends, `end_frame`'s `restore_to_count` cleans up, all is
//! well. The leak is observable ONLY when the canvas SURVIVES
//! across frames (P1.9.3 QW2's RasterSurface promotion = persistent
//! canvas). On a persistent canvas, an unmatched save WITHIN a
//! frame produces stack growth ACROSS frames if `restore_to_count`
//! is bypassed.
//!
//! Per the AP#12 BINDING wording: "save depths ... MUST be
//! exercised across at least 3 consecutive frames in tests,
//! asserting no state leak."
//!
//! ## Cross-frame state structure exercised
//!
//! `WindowPainterState`'s persistent canvas's save stack. The save
//! stack is canvas-resident state; the SA48 cross-frame invariant
//! applies the same shape.
//!
//! ## SA48-pattern foreign-type discipline
//!
//! Driven via `__sa48_begin_frame_into_for_test` +
//! `__p1_10_1_save_count_for_test` — the latter is a new test-
//! support hook added by P1.10.1, returning the save count as a
//! plain `usize` (no `skia_safe::*` leak) per anti-pattern #2.

#![forbid(unsafe_code)]

use openapp_paint::{SkiaPainter, WindowPainterState};

const RETINA_SCALE: f32 = 2.0;
const SIZE_PX: (u32, u32) = (256, 128);

/// Drive a single frame; capture the in-frame save count post-
/// `begin_frame_into` (matches `entry_save_count` semantics).
fn capture_frame_save_count(state: WindowPainterState, scale: f32) -> (usize, WindowPainterState) {
    let lt_glyphs = state.glyph_count_lifetime();
    let lt_fills = state.fill_pixel_count_lifetime();
    let mut painter = SkiaPainter::__sa48_begin_frame_into_for_test(state, SIZE_PX, scale);
    let depth = painter.__p1_10_1_save_count_for_test();
    painter.end_frame();
    let next_state = painter.end_frame_back_into(lt_glyphs, lt_fills);
    (depth, next_state)
}

/// **P1.10.1 A6 — cross-frame save-stack depth stability.** Drive
/// 3 consecutive frames against a fresh `WindowPainterState` and
/// assert the `begin_frame_into`-time save count is identical
/// across all 3 frames.
///
/// The expected save count is `1` — Skia's fresh canvas has
/// save_count=1 (the implicit root frame); `__sa48_begin_frame_into_for_test`
/// doesn't push any saves (the `reset_matrix()` + `scale()` body is
/// a matrix mutation, NOT a save). So the entry-state save count
/// across all frames is the SAME canvas's persisted save_count,
/// which equals 1 if no widget code drives saves.
#[test]
fn seam_temporal_save_stack_depth_stable_across_three_frames() {
    let state0 = WindowPainterState::new();

    let (d1, state1) = capture_frame_save_count(state0, RETINA_SCALE);
    let (d2, state2) = capture_frame_save_count(state1, RETINA_SCALE);
    let (d3, _state3) = capture_frame_save_count(state2, RETINA_SCALE);

    // Cross-frame stability — frame 2's depth == frame 1's depth ==
    // frame 3's depth. Pre-leak: each frame's depth would be
    // monotonically larger (depth_n = depth_1 + (n-1) * leak_per_frame).
    assert_eq!(
        d1, d2,
        "P1.10.1 A6 — frame 1 save_count ({d1}) != frame 2 save_count \
         ({d2}). The persistent canvas's save stack is leaking across \
         frames. Either `begin_frame_into` is pushing a save without a \
         matching restore, OR widget code is leaking saves and \
         `end_frame`'s defensive `restore_to_count(entry_save_count)` \
         is being bypassed."
    );
    assert_eq!(
        d2, d3,
        "P1.10.1 A6 — frame 2 save_count ({d2}) != frame 3 save_count \
         ({d3}). Compounding signal across three frames."
    );
}

/// **P1.10.1 A6 sibling — extreme-scale variant.** Save-stack
/// depth stability at scale=3.0; parallel to the matrix / clip
/// extreme-scale strengthening pattern.
#[test]
fn seam_temporal_save_stack_depth_stable_at_extreme_scale() {
    let state0 = WindowPainterState::new();
    let (d1, state1) = capture_frame_save_count(state0, 3.0);
    let (d2, state2) = capture_frame_save_count(state1, 3.0);
    let (d3, _state3) = capture_frame_save_count(state2, 3.0);

    assert_eq!(d1, d2, "frame 1 vs 2 save_count @ scale=3.0");
    assert_eq!(d2, d3, "frame 2 vs 3 save_count @ scale=3.0");
}
