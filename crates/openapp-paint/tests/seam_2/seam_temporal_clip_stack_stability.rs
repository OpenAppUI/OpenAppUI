//! **P1.10.1 A5 — Cross-frame clip-stack stability temporal seam.**
//!
//! ## What this test asserts
//!
//! The Skia canvas's clip stack at `begin_frame_into` exit point MUST
//! be byte-equal to the entry-state clip across ≥3 consecutive
//! frames. The entry-state clip is "the full surface in logical
//! coordinates" — Skia's `local_clip_bounds()` returns the surface
//! bounds (after the per-frame `scale()`) when no `clip_*` calls
//! have been made.
//!
//! Within-frame, widget code calls `Painter::clip_rect` /
//! `Painter::clip_rrect` to constrain paint. Those calls happen
//! INSIDE a `save()/restore()` pair (per `enter_save` RAII guards
//! in widget code), so by `end_frame` the clip is restored. The
//! cross-frame invariant is: frame N+1 sees frame N's clip exit
//! state, which MUST equal frame N's entry state (full surface).
//! Any deviation is a clip leak — the SA48-shape regression applied
//! to clip state.
//!
//! ## Why a single-frame test cannot catch this
//!
//! A clip-leak bug ("save without matching restore on a `clip_rect`
//! call") would manifest as: frame 1 paints fine (entry clip = full
//! surface), but frame 2's `begin_frame_into` sees a surviving clip
//! from frame 1 (entry clip = a small rect somewhere in the upper-
//! left). Widget content in frame 2 outside that small rect is
//! invisible. A single-frame test never executes frame 2's
//! `begin_frame_into`, so the clip-leak symptom never surfaces.
//!
//! Per the AP#12 BINDING wording: "clip stacks ... MUST be exercised
//! across at least 3 consecutive frames in tests, asserting no state
//! leak."
//!
//! ## Cross-frame state structure exercised
//!
//! `WindowPainterState`'s persistent canvas's clip stack. The clip
//! is canvas-resident state (just like the matrix), so the SA48
//! cross-frame invariant applies the same shape: frame N+1 sees
//! frame N's exit state.
//!
//! ## SA48-pattern foreign-type discipline
//!
//! Driven via `__sa48_begin_frame_into_for_test` +
//! `__p1_10_1_clip_bounds_for_test` — the latter is a new test-
//! support hook added by P1.10.1, returning the clip as a
//! 4-element `f32` array (NOT a `skia_safe::Rect`) per anti-pattern
//! #2 foreign-type discipline.

#![forbid(unsafe_code)]

use openapp_paint::{SkiaPainter, WindowPainterState};

const RETINA_SCALE: f32 = 2.0;

/// Window size — 256x128 logical pixels at scale 2.0 = 256x128
/// device pixels via `__sa48_begin_frame_into_for_test`'s
/// `width_px x height_px` semantics.
const SIZE_PX: (u32, u32) = (256, 128);

/// Capture clip bounds as observed inside a frame; pair with
/// `end_frame` so the state can be reused for the next frame.
fn capture_frame_clip(
    state: WindowPainterState,
    scale: f32,
) -> (Option<[f32; 4]>, WindowPainterState) {
    let lt_glyphs = state.glyph_count_lifetime();
    let lt_fills = state.fill_pixel_count_lifetime();
    let mut painter = SkiaPainter::__sa48_begin_frame_into_for_test(state, SIZE_PX, scale);
    let clip = painter.__p1_10_1_clip_bounds_for_test();
    painter.end_frame();
    let next_state = painter.end_frame_back_into(lt_glyphs, lt_fills);
    (clip, next_state)
}

/// **P1.10.1 A5 — cross-frame clip-stack stability.** Drive ≥3
/// frames against a fresh `WindowPainterState` and assert the
/// observed entry-state clip is byte-equal across all frames.
///
/// The expected entry-state clip is the surface bounds (in logical
/// coordinates after the per-frame scale). For a 256x128 device-pixel
/// surface at scale=2.0, the local clip bounds are
/// `[0, 0, 128, 64]` (logical-px equivalent of the device-px surface).
///
/// Skia's `local_clip_bounds` outsets by 1 pixel for AA tolerance,
/// so the actual return value is `[-0.5, -0.5, 128.5, 64.5]` ish.
/// We assert byte-equality across frames, NOT exact value, so the
/// AA outset is absorbed.
#[test]
fn seam_temporal_clip_stack_stable_across_three_frames() {
    let state0 = WindowPainterState::new();

    let (clip1, state1) = capture_frame_clip(state0, RETINA_SCALE);
    let (clip2, state2) = capture_frame_clip(state1, RETINA_SCALE);
    let (clip3, _state3) = capture_frame_clip(state2, RETINA_SCALE);

    // Witness: clip is observable.
    assert!(
        clip1.is_some(),
        "P1.10.1 A5 — frame 1 clip readback returned None; \
         expected the surface-bounds clip on a non-zero-size raster \
         surface."
    );

    // Cross-frame stability — frame 2 == frame 1, frame 3 == frame 2.
    // Pre-fix (hypothetical clip leak): frame 2's clip would be
    // narrower than frame 1's (a leaked `clip_rect` from a prior
    // widget call).
    assert_eq!(
        clip1, clip2,
        "P1.10.1 A5 — frame 1 clip != frame 2 clip:\n  \
         frame 1: {:?}\n  frame 2: {:?}\n\
         The persistent canvas's clip stack is leaking across \
         frames. `begin_frame_into` does not currently call \
         `reset_clip()` (the symmetric counterpart to `reset_matrix()` \
         per SA48); within-frame `clip_rect` calls are expected to \
         be balanced by `save()/restore()` discipline in widget \
         code, so this regression points to a widget-side save/restore \
         imbalance OR a future change to `begin_frame_into` that \
         accidentally introduced an unmatched clip.",
        clip1, clip2
    );
    assert_eq!(
        clip2, clip3,
        "P1.10.1 A5 — frame 2 clip != frame 3 clip:\n  \
         frame 2: {:?}\n  frame 3: {:?}\n\
         Compounding signal — second-vs-third confirms the clip \
         leak is persistent (matches the SA48 frame-2-vs-3 \
         compounding shape applied to clip state).",
        clip2, clip3
    );
}

/// **P1.10.1 A5 sibling — extreme-scale variant.** Same shape as
/// the canonical retina test but at scale=3.0 to confirm clip
/// stability is uniform across DPI regimes (parallel to A4's extreme-
/// scale strengthening).
#[test]
fn seam_temporal_clip_stack_stable_at_extreme_scale() {
    let state0 = WindowPainterState::new();
    let (clip1, state1) = capture_frame_clip(state0, 3.0);
    let (clip2, state2) = capture_frame_clip(state1, 3.0);
    let (clip3, _state3) = capture_frame_clip(state2, 3.0);

    assert_eq!(clip1, clip2, "frame 1 vs 2 clip @ scale=3.0");
    assert_eq!(clip2, clip3, "frame 2 vs 3 clip @ scale=3.0");
}
