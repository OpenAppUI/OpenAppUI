//! Seam — PARTIAL-REPAINT FRESH-SURFACE FIRST-FRAME FULL-CLEAR CONTRACT.
//!
//! ## Banner: this test is RED-AT-HEAD (it pins the on-screen-black bug).
//!
//! With partial repaint engaged (the default; `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT`
//! unset), a frame painted into a **fresh, never-cleared** persistent
//! `WindowPainterState` surface must still leave the **entire presented buffer**
//! at the theme `clear_color`, NOT at the surface's zero-initialised
//! transparent-black, even when that frame's damage is a small sub-rect.
//!
//! At HEAD this FAILS: the off-damage region presents as `0x00000000`
//! (opaque black after the present swizzle drops alpha). After the
//! fresh-surface full-clear fix it PASSES (off-damage == `clear_color`).
//! This is the assertion that would have caught the live on-screen black.
//!
//! ## What the bug is (root cause, re-derived in code)
//!
//! Three production facts compose into the defect:
//!
//! 1. **The whole-canvas clear is suppressed under partial repaint.**
//!    `SkiaPainter::begin_frame_into` (`crates/openapp-paint/src/skia/painter.rs:898-916`)
//!    runs `if !partial_repaint { canvas.clear(...) }`. With the gate
//!    `openapp_paint::partial_repaint_engaged()` returning `true` by default
//!    (`crates/openapp-paint/src/damage.rs:84-88`, `unwrap_or(true)`), the
//!    fresh-surface clear is SKIPPED.
//!
//! 2. **The deferred clear honours the damage clip.** The clear is moved to
//!    `Runtime::paint`'s `clear_active_clip` call
//!    (`crates/openapp-widget/src/runtime.rs:6108-6118` ->
//!    `painter.rs:1605-1614`), invoked AFTER `clip_to_damage_rects`
//!    (`runtime.rs:6058-6066` -> `painter.rs:1647-1694`). So the clear fills
//!    ONLY the union of damage rects. On a *fresh* surface (first frame, or
//!    a just-reallocated surface after Resized) the off-damage region was
//!    NEVER cleared and stays `surfaces::raster`'s zero init
//!    (`surface.rs:90`) = `(0,0,0,0)` transparent black.
//!
//! 3. **The present swizzle drops alpha.** `blit::surface_to_u32_slice`
//!    (`blit.rs:113-118`) computes `dst = (r<<16)|(g<<8)|b` — alpha is
//!    discarded. A `(0,0,0,0)` surface pixel becomes the u32 `0x00000000`,
//!    which softbuffer's no-alpha XRGB CALayer present shows as OPAQUE
//!    BLACK. Opaque widget fills + debug-overlay outlines paint real pixels
//!    inside damage and survive; the background + antialiased text (blending
//!    toward an unwritten transparent backdrop) render black.
//!
//! The offscreen `OPENAPP_DUMP_FRAME` path masks this: it writes
//! `surface.image_snapshot()` (`painter.rs:762`), i.e. the PRE-swizzle Skia
//! surface, whose transparent backdrop a PNG records as transparent (and most
//! viewers composite over white) rather than the opaque black softbuffer
//! shows. `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0` masks it the other way: the
//! whole-canvas clear in `begin_frame_into` runs, so there is no unwritten
//! region. (architectural_debt Entry 19's "two-gate visual smoke" checked
//! the offscreen path; this on-screen divergence slipped through.)
//!
//! ## What this test exercises (HONEST headless mechanism, no faked repro)
//!
//! The genuinely-NOT-headless layer — softbuffer's CoreGraphics CALayer
//! showing `0x00000000` as opaque black on a live macOS window — needs a real
//! GPU/window session and is NOT reproduced here. See the bottom-of-file
//! "Remaining integration gate" note. This test pins the upstream MECHANISM
//! that *produces* the offending bytes, at the highest layer reachable
//! headlessly:
//!
//! * It drives the SAME persistent-surface path production uses
//!   (`WindowPainterState::new()` -> `__sa48_begin_frame_into_for_test`, the
//!   softbuffer-free analogue of `begin_frame_into` whose rustdoc binds it to
//!   mirror that constructor's fresh-surface clear decision step-for-step), so
//!   a fix landed in `begin_frame_into` greens this only if its sibling
//!   mirrors it — exactly the structural coupling the fix must preserve.
//! * It then replays the production deferred-clear-under-damage-clip sequence
//!   verbatim (`save()` -> `clip_to_damage_rects(&[damage])` ->
//!   `clear_active_clip(clear_color)` -> `restore()`), against the REAL
//!   never-cleared `WindowPainterState` surface (NOT a hand-cleared
//!   `surfaces::raster`).
//! * It then applies the production present swizzle
//!   (`(r<<16)|(g<<8)|b`, replicated inline because `blit::surface_to_u32_slice`
//!   is `pub(crate)` — the same v0.1 friction documented in
//!   `seam_skia_to_softbuffer.rs`) to obtain the presented `&[u32]` slice,
//!   the test PresentFn capture the brief asks for.
//! * It asserts every OFF-damage presented element equals the `clear_color`
//!   u32, NOT `0`.
//!
//! ## Why it cannot be band-aided green
//!
//! * `clear_color` is a NON-BLACK light background (`#F5F5F7`) whose u32 is
//!   `0x00F5F5F7` != `0x00000000`. A vacuous "assert off-damage == 0" would
//!   contradict the GREEN target; the assertion's expected value is the
//!   genuine clear color, which only a real full-surface clear can produce.
//! * The damage rect IS cleared at HEAD (proven by a positive in-damage
//!   assertion), so the test cannot be satisfied by simply not painting —
//!   the surface demonstrably received the clear, just clipped.
//! * Reverting/weakening the fresh-surface clear (or the `__sa48` sibling's
//!   mirror of it) re-RED-s the off-damage assertion.

#![forbid(unsafe_code)]

use openapp_geo::Rect;
use openapp_paint::{Color, Painter, SkiaPainter, WindowPainterState};
use skia_safe::{AlphaType, ColorType, ImageInfo};

/// Physical surface size (scale 1.0 -> logical == physical, so damage-rect
/// coordinates land on exact integer pixel boundaries and the off-damage
/// byte assertion is crisp — no AA seam ambiguity).
const W: u32 = 64;
const H: u32 = 48;

/// The theme-sourced background the production `clear_active_clip` would
/// receive (`Runtime.theme.background` for the light theme is `#F5F5F7`).
/// Deliberately NON-BLACK so "off-damage stayed 0x000000" is byte-distinct
/// from "off-damage == clear_color".
const CLEAR_R: u8 = 0xF5;
const CLEAR_G: u8 = 0xF5;
const CLEAR_B: u8 = 0xF7;

/// The damage sub-rect cleared this frame (a small region, integer-aligned,
/// strictly interior so there is a healthy off-damage margin on all sides).
const DMG_X: u32 = 20;
const DMG_Y: u32 = 16;
const DMG_W: u32 = 12;
const DMG_H: u32 = 10;

/// Production present swizzle (`blit::surface_to_u32_slice`,
/// `crates/openapp-paint/src/skia/blit.rs:113-118`): canonical RGBA8
/// `[R,G,B,A]` -> softbuffer `0x00RRGGBB`, alpha discarded. Replicated inline
/// because the production helper is `pub(crate)` (the documented v0.1 friction
/// in `seam_skia_to_softbuffer.rs`). This is the producer of the offending
/// bytes: a transparent-black `(0,0,0,0)` surface pixel maps to `0x00000000`.
fn present_swizzle(rgba_bytes: &[u8]) -> Vec<u32> {
    rgba_bytes
        .chunks_exact(4)
        .map(|c| {
            let r = c[0] as u32;
            let g = c[1] as u32;
            let b = c[2] as u32;
            (r << 16) | (g << 8) | b
        })
        .collect()
}

/// Read the whole surface back as canonical RGBA8 `[R,G,B,A]` — exactly the
/// `read_pixels(canonical_RGBA8888, ...)` conversion the production blit does,
/// so the bytes are platform-N32-independent.
fn read_canonical_rgba8(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let width = surface.width();
    let height = surface.height();
    let info = ImageInfo::new(
        (width, height),
        ColorType::RGBA8888,
        AlphaType::Premul,
        None,
    );
    let mut buf = vec![0u8; (width * height * 4) as usize];
    let ok = surface.read_pixels(&info, &mut buf, (width * 4) as usize, (0, 0));
    assert!(ok, "Skia canonical RGBA8 readback should succeed");
    buf
}

#[test]
fn fresh_surface_first_frame_full_clear_under_partial_repaint() {
    // The mechanism this test models occurs ONLY when partial repaint is
    // engaged (the production default). If the environment force-DISABLES it
    // (`OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0`), production `begin_frame_into`
    // would whole-canvas-clear the fresh surface and the bug cannot manifest;
    // asserting the partial-repaint contract would then be meaningless. Guard
    // explicitly so the test is honest about its precondition and never
    // false-passes under a forced-full-repaint CI env.
    assert!(
        openapp_paint::partial_repaint_engaged(),
        "precondition: partial repaint must be ENGAGED (do not set \
         OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0). This test pins the \
         fresh-surface clear contract that only applies on the partial path; \
         the disabled path clears in begin_frame_into and is exercised by the \
         golden/full-repaint suites instead."
    );

    // The clear color (light background) as the presented u32 it must become.
    let clear_color = Color::rgb(CLEAR_R, CLEAR_G, CLEAR_B);
    let clear_u32 = ((CLEAR_R as u32) << 16) | ((CLEAR_G as u32) << 8) | (CLEAR_B as u32);
    assert_ne!(
        clear_u32, 0x0000_0000,
        "test invariant: the clear color must be non-black so the off-damage \
         assertion distinguishes 'cleared' from 'never-written transparent black'"
    );

    // ---- Drive ONE frame against a FRESH WindowPainterState ----
    //
    // `WindowPainterState::new()` allocates no surface until the first
    // `ensure` inside `__sa48_begin_frame_into_for_test`. That ensure calls
    // `surfaces::raster(...)` (surface.rs:90) which zero-inits the pixels to
    // (0,0,0,0). `__sa48_begin_frame_into_for_test` mirrors production
    // `begin_frame_into`'s fresh-surface clear decision (its rustdoc binds the
    // two bodies to stay aligned): at HEAD it skips the whole-canvas clear;
    // the fix lands the fresh-surface full-clear in BOTH bodies.
    let state = WindowPainterState::new();
    let mut painter: SkiaPainter<'static> =
        SkiaPainter::__sa48_begin_frame_into_for_test(state, (W, H), 1.0);

    // ---- Replay the production deferred-clear-under-damage-clip sequence ----
    //
    // This is exactly what `Runtime::paint` does under partial repaint
    // (runtime.rs:6058-6118): save -> clip_to_damage_rects -> clear_active_clip
    // -> (walk widgets) -> restore. The clear is therefore restricted to the
    // damage union. We paint no widgets — the background IS the thing under
    // test (the live bug shows background+text black, opaque fills survive).
    let damage = Rect::new(DMG_X as f32, DMG_Y as f32, DMG_W as f32, DMG_H as f32);
    painter.save();
    painter.clip_to_damage_rects(&[damage]);
    painter.clear_active_clip(clear_color);
    painter.restore();

    // ---- Capture the PRESENTED slice (the test PresentFn) ----
    //
    // Drain the real WindowPainterState surface and run the production present
    // swizzle over it. This &[u32] is byte-identical to what
    // `end_frame` -> `surface_to_u32_slice` -> the softbuffer PresentFn would
    // hand to softbuffer for this frame.
    let mut surface = openapp_paint::test_support::drain_test_painter(painter)
        .expect("test-mode painter returns its surface for readback");
    let rgba = read_canonical_rgba8(&mut surface);
    let presented = present_swizzle(&rgba);
    assert_eq!(
        presented.len() as u32,
        W * H,
        "presented slice must be width * height"
    );

    // ---- POSITIVE control: the DAMAGE region WAS cleared ----
    //
    // Proves the clear actually executed (so the off-damage failure below is
    // "clear was clipped away", NOT "nothing painted at all" — the latter
    // would let a do-nothing band-aid pass).
    let center = ((DMG_Y + DMG_H / 2) * W + (DMG_X + DMG_W / 2)) as usize;
    assert_eq!(
        presented[center], clear_u32,
        "in-damage center pixel must be the clear color (0x{:06X}); got \
         0x{:08X}. If this fails the deferred clip-clear never ran.",
        clear_u32, presented[center]
    );

    // ---- THE BUG ASSERTION: every OFF-damage pixel must be clear_color ----
    //
    // Under partial repaint on a FRESH surface, the off-damage region was
    // never written, so at HEAD it is 0x00000000 (transparent black ->
    // opaque black on-screen). The contract: the FIRST frame on a fresh
    // surface must fully clear the whole surface to clear_color regardless of
    // the per-frame damage sub-rect. We use a 1px guard margin around the
    // damage rect so the clip's AA boundary pixels are excluded and the
    // assertion is exact.
    let mut black_off_damage = 0usize;
    let mut wrong_off_damage = 0usize;
    let mut first_bad: Option<(u32, u32, u32)> = None;
    for y in 0..H {
        for x in 0..W {
            // Skip the damage rect plus a 1px guard ring (clip AA seam).
            let near_damage =
                x + 1 >= DMG_X && x < DMG_X + DMG_W + 1 && y + 1 >= DMG_Y && y < DMG_Y + DMG_H + 1;
            if near_damage {
                continue;
            }
            let px = presented[(y * W + x) as usize];
            if px != clear_u32 {
                wrong_off_damage += 1;
                if px == 0x0000_0000 {
                    black_off_damage += 1;
                }
                if first_bad.is_none() {
                    first_bad = Some((x, y, px));
                }
            }
        }
    }

    assert_eq!(
        wrong_off_damage, 0,
        "FRESH-SURFACE FIRST-FRAME FULL-CLEAR CONTRACT VIOLATED: {wrong_off_damage} \
         off-damage pixels are not the clear color 0x{clear_u32:06X} ({black_off_damage} \
         of them are 0x00000000 opaque-black). First bad pixel: {first_bad:?}. \
         This is the on-screen-black bug: under partial repaint the whole-canvas \
         clear in begin_frame_into is suppressed and the deferred clear only fills \
         the damage rect, so the never-written fresh-surface backdrop presents as \
         opaque black after the alpha-dropping swizzle. The fix must full-clear a \
         fresh/just-reallocated surface even under partial repaint."
    );
}

// ============================================================================
// REMAINING INTEGRATION GATE (NOT headless-testable — honestly documented,
// NOT faked here).
//
// This file pins the SURFACE-CONTENTS + PRESENT-CONTRACT mechanism that
// produces the offending 0x00000000 bytes. It does NOT and CANNOT reproduce
// the final VISUAL symptom headlessly:
//
//   * softbuffer's macOS CoreGraphics CALayer presenting 0x00000000 as OPAQUE
//     black (no-alpha XRGB), on a real GPU/window session; and
//   * whether softbuffer's per-frame CG back-buffer (`vec![0; w*h]`, age()==0)
//     aliases or returns garbage on a size/scale-factor-mismatch frame where
//     `begin_frame_into`'s present closure SKIPS `copy_from_slice` because
//     `buffer.len() != src.len()` (painter.rs:941-946 — the secondary
//     on-screen-only amplifier).
//
// Those require a live window and are covered by the `#[ignore]`'d release-
// binary e2e seam (`seam_temporal_first_frame_matches_steady_state`), which
// must itself be UPGRADED to read the PRESENTED buffer rather than the
// OPENAPP_DUMP_FRAME `image_snapshot` (the snapshot reads the PRE-swizzle
// surface and therefore cannot observe the alpha-drop -> opaque-black step).
// That upgrade + a real-window manual VoiceOver-style visual confirmation is
// the residual gate the fix still needs beyond this headless witness.
// ============================================================================
