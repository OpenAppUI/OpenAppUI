//! **Partial-repaint on-screen-black witness — RESIZE/REALLOC EXPOSURE arm.**
//!
//! ┌─────────────────────────────────────────────────────────────────────┐
//! │ STATUS AT HEAD: **RED for the right reason** (pins a LIVE bug).        │
//! │ This is a MECHANISM witness, NOT a visual repro. It does NOT render   │
//! │ a window and does NOT claim to reproduce the on-screen black. It      │
//! │ pins the exact surface-state + present-contract mechanism that        │
//! │ PRODUCES the black: a freshly-reallocated zero-init Skia surface,     │
//! │ under engaged partial-repaint (clear suppressed in begin_frame_into), │
//! │ whose newly-exposed region is never fully cleared that frame, presents│
//! │ as OPAQUE BLACK (0x000000) through the alpha-dropping present swizzle. │
//! └─────────────────────────────────────────────────────────────────────┘
//!
//! ## The bug being pinned (root cause, confirmed)
//!
//! Partial repaint is ON by default (gate:
//! `openapp_paint::partial_repaint_engaged()`, `src/damage.rs:84-88`,
//! `unwrap_or(true)`). Under that gate the whole-canvas clear in
//! `SkiaPainter::begin_frame_into` is SUPPRESSED (`src/skia/painter.rs:898-916`,
//! `if !partial_repaint { canvas.clear(..) }`). The clear is DEFERRED to
//! `Runtime::paint`'s `clear_active_clip` (`runtime.rs:6108-6118` →
//! `painter.rs:1605-1614`), which is invoked AFTER `clip_to_damage_rects`
//! (`runtime.rs:6058-6066`) installs the damage clip — so the clear fills
//! ONLY the union of damage rects.
//!
//! The persistent surface is a `surfaces::raster` allocation
//! (`src/skia/surface.rs:90`) which is ZERO-INITIALISED = transparent
//! black `(0,0,0,0)`. `RasterSurface::ensure` (`src/skia/surface.rs:67-95`)
//! REALLOCATES a brand-new zero-init surface on any size change (a Resized
//! event, or the very first frame). On a realloc frame whose damage_set is
//! a sub-full partial set (NOT a ≥80% full-repaint collapse), the
//! newly-exposed region OUTSIDE the damage clip is NEVER cleared and stays
//! `(0,0,0,0)`.
//!
//! At present, `blit::surface_to_u32_slice` (`src/skia/blit.rs:113-118`)
//! computes `dst = (r<<16)|(g<<8)|b` — **ALPHA IS DROPPED** — so a
//! `(0,0,0,0)` surface pixel becomes the u32 `0x000000` = OPAQUE BLACK
//! under softbuffer's no-alpha XRGB present. That is the on-screen black.
//!
//! ## Why this models a REALLOC, faithfully (the honest scope statement)
//!
//! `RasterSurface` and `RasterSurface::ensure` are `pub(crate)` and
//! therefore UNREACHABLE from a `tests/` integration crate (same constraint
//! the sibling `seam_resource_skia_extreme_dimensions.rs` documents at its
//! head). But a realloc is not magic: `ensure` on a size change does
//! exactly `self.surface = surfaces::raster(&ImageInfo::new_n32_premul(..))`
//! — a FRESH, ZERO-INITIALISED raster surface at the new size. So the
//! BYTE-FAITHFUL stand-in for "the surface immediately after an
//! `ensure(w1,h1)` → `ensure(w2,h2)` realloc" is a fresh `surfaces::raster`
//! at `(w2,h2)`. This test allocates that fresh surface (the realloc
//! product) and then drives the EXACT production per-frame sequence over
//! it:
//!
//!   1. **suppressed clear** — `build_test_painter(surface)` wraps the
//!      surface WITHOUT clearing (its `for_test` ctor does no `canvas.clear`),
//!      byte-identical to `begin_frame_into` taking the
//!      `if !partial_repaint { .. }` = skip branch under engaged repaint.
//!   2. **clipped clear** — through the REAL `Painter` trait we call
//!      `clip_to_damage_rects(&[damage])` then `clear_active_clip(bg)` —
//!      the same two production calls `Runtime::paint` makes, in the same
//!      order, so the clear lands only inside the sub-full damage rect.
//!   3. **present swizzle** — we read the surface back through the
//!      canonical RGBA8888 `read_pixels` path the production blit uses and
//!      apply the production swizzle `(r<<16)|(g<<8)|b` verbatim (the
//!      `surface_to_u32_slice` helper is `pub(crate)`; replicated inline
//!      exactly as the sibling `seam_skia_to_softbuffer.rs` does).
//!
//! We then assert the NEWLY-EXPOSED region (the realloc'd area OUTSIDE the
//! damage rect) presents as the clear color — not `0x000000`.
//!
//! ## RED-for-the-right-reason / band-aid immunity
//!
//! At HEAD there is no `needs_full_clear`-style flag, so the realloc'd
//! off-damage pixels are never cleared and present as `0x000000`. The
//! assertion below fails ONLY because of that — it reads the off-damage
//! presented u32 and requires it to equal the clear color. The test cannot
//! be satisfied vacuously:
//!   - the IN-damage region is independently asserted to be the clear color
//!     (proves the clipped clear genuinely ran and the swizzle works for a
//!     real cleared pixel — so a degenerate "everything is black" pass is
//!     impossible);
//!   - the clear color is deliberately a NON-BLACK, NON-zero-luminance
//!     color (`#F5F5F7`, the v0.1 light background) whose swizzled u32
//!     (`0x00F5F5F7`) differs from the bug value `0x000000` in every
//!     channel, so the off-damage assertion distinguishes "cleared" from
//!     "stale transparent-black" with no ambiguity;
//!   - the production swizzle is applied verbatim, so a fix that clears the
//!     full surface on a realloc frame (the `needs_full_clear` fix) flips
//!     this GREEN, while a fix that merely papers over the swizzle (e.g.
//!     forcing alpha opaque) would NOT — the off-damage pixels would still
//!     be `0x000000` because they were never given the background color.
//!
//! ## What this test is NOT (the remaining real-window integration gate)
//!
//! NO-FALSE-GREEN: this test does NOT reproduce the VISUAL black on a live
//! window. It pins the surface-state + present-contract MECHANISM only. The
//! genuinely-not-headless layer — the softbuffer CoreGraphics CALayer
//! presenting `0x000000` as opaque black on a real GPU/window session, and
//! whether softbuffer's macOS back-buffer aliases/returns garbage — still
//! requires a real-window integration gate (the `#[ignore]`'d
//! `seam_temporal_first_frame_matches_steady_state` release-binary e2e,
//! which must itself be upgraded to read the PRESENTED buffer, not the
//! `OPENAPP_DUMP_FRAME` `image_snapshot()` — the offscreen snapshot is
//! taken PRE-swizzle and so never exercises the alpha-drop). That gate is
//! out of scope here and is NOT faked.

#![forbid(unsafe_code)]

use openapp_geo::Rect;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Painter};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

/// The v0.1 light-theme background (`Theme::light().background` ==
/// `#F5F5F7`). Used as the clear color so the "cleared" pixel value
/// differs from the bug's `0x000000` in every channel.
const CLEAR_COLOR: Color = Color::rgb(0xF5, 0xF5, 0xF7);

/// The swizzled u32 a correctly-cleared `#F5F5F7` pixel presents as
/// (`0x00RRGGBB`, alpha dropped — the production layout).
const CLEAR_U32: u32 = 0x00F5_F5F7;

/// The u32 a STALE zero-init (`0,0,0,0`) surface pixel presents as after
/// the alpha-dropping production swizzle — opaque black. This is the
/// on-screen bug value.
const STALE_BLACK_U32: u32 = 0x0000_0000;

/// Allocate a FRESH zero-initialised N32-premul raster surface — the
/// byte-faithful product of a `RasterSurface::ensure(w,h)` reallocation
/// (`src/skia/surface.rs:90` does exactly `surfaces::raster(&info, ..)`).
fn realloc_fresh_surface(width: u32, height: u32) -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((width as i32, height as i32), None);
    surfaces::raster(&info, None, None).expect("raster surface allocation (realloc product)")
}

/// Read every pixel of a Skia surface as canonical `[R,G,B,A]` bytes via
/// the SAME `read_pixels(RGBA8888, ..)` path the production blit uses, then
/// apply the production swizzle `(r<<16)|(g<<8)|b` (alpha dropped) — i.e.
/// the exact bytes `blit::surface_to_u32_slice` would hand to
/// `softbuffer::Buffer::present`. `surface_to_u32_slice` is `pub(crate)`,
/// so the swizzle is replicated inline exactly as in the sibling
/// `seam_skia_to_softbuffer.rs`.
fn present_swizzle(surface: &mut skia_safe::Surface) -> Vec<u32> {
    let width = surface.width();
    let height = surface.height();
    let info = ImageInfo::new(
        (width, height),
        ColorType::RGBA8888,
        AlphaType::Premul,
        None,
    );
    let mut bytes = vec![0u8; (width * height * 4) as usize];
    let ok = surface.read_pixels(&info, &mut bytes, (width * 4) as usize, (0, 0));
    assert!(ok, "canonical RGBA8 readback should succeed");
    bytes
        .chunks_exact(4)
        .map(|c| {
            let r = c[0] as u32;
            let g = c[1] as u32;
            let b = c[2] as u32;
            (r << 16) | (g << 8) | b
        })
        .collect()
}

/// Index into a row-major presented buffer of the given width.
fn at(buf: &[u32], width: u32, x: u32, y: u32) -> u32 {
    buf[(y * width + x) as usize]
}

/// **REALLOC EXPOSURE.** A surface realloc'd to a new size (fresh zero-init)
/// and painted under engaged partial-repaint with a SUB-FULL damage rect
/// must present the newly-exposed (off-damage) region as the clear color,
/// not as stale transparent-black `0x000000`.
///
/// RED at HEAD: the realloc frame never fully clears, so the off-damage
/// region presents as `0x000000`. GREEN after a `needs_full_clear`-style
/// fix forces a whole-surface clear on the realloc frame.
#[test]
fn realloc_exposed_region_must_be_cleared_not_stale_black_under_partial_repaint() {
    // ── Frame 1 at (w1,h1): establishes the "previous size". We don't
    //    even need to paint it — the realloc on the size change throws its
    //    contents away. We allocate it to make the realloc explicit and to
    //    mirror the `ensure(w1,h1)` → `ensure(w2,h2)` sequence the brief
    //    pins. ───────────────────────────────────────────────────────────
    let (w1, h1) = (32u32, 32u32);
    let _prev_size_surface = realloc_fresh_surface(w1, h1);

    // ── Frame 2 at (w2,h2) ≠ (w1,h1): the REALLOC. `ensure` discards the
    //    old surface and hands back a FRESH zero-init `surfaces::raster` at
    //    the new size. This fresh surface is our painter target. ──────────
    let (w2, h2) = (64u32, 64u32);
    assert_ne!((w1, h1), (w2, h2), "size MUST change to force a realloc");
    let surface = realloc_fresh_surface(w2, h2);

    // Sanity: the fresh realloc product is uniformly transparent-black
    // BEFORE any paint — this is the precondition the bug exploits. If a
    // future skia-safe ever changed raster init semantics, this guard
    // surfaces it loudly instead of silently invalidating the witness.
    {
        let mut probe = surface;
        let pre = present_swizzle(&mut probe);
        assert!(
            pre.iter().all(|&px| px == STALE_BLACK_U32),
            "precondition: a fresh realloc'd raster surface must be \
             zero-init (every presented pixel == 0x000000) before any \
             paint; got non-uniform {pre:?}"
        );
        // Re-wrap below.
        let painter = build_test_painter(probe);
        run_partial_repaint_frame_and_assert(painter, w2, h2);
    }
}

/// Drive the EXACT production per-frame sequence for an engaged
/// partial-repaint frame over the (already-wrapped, NOT-cleared) painter,
/// then present-swizzle and assert both regions.
///
/// Split into a helper so the precondition probe above can re-wrap the same
/// surface without re-allocating.
fn run_partial_repaint_frame_and_assert(
    mut painter: openapp_paint::SkiaPainter<'static>,
    w: u32,
    h: u32,
) {
    // A SUB-FULL damage rect: a small interior region well under the 80%
    // full-repaint fall-through (here ~6% of the surface), so the
    // production path does NOT collapse to a full-window clear. This is the
    // regime the bug lives in.
    let damage = Rect::new(8.0, 8.0, 16.0, 16.0);
    let damage_area_frac = (damage.size.width * damage.size.height) / (w as f32 * h as f32);
    assert!(
        damage_area_frac < 0.8,
        "damage must be SUB-FULL (< 80%) so the production path stays in \
         the partial-repaint regime; got {damage_area_frac}"
    );

    // Mirror `Runtime::paint`'s engaged-partial-repaint sequence verbatim:
    //   ctx.painter.save();                       (runtime.rs:6060)
    //   ctx.painter.clip_to_damage_rects(&rects); (runtime.rs:6062)
    //   ...
    //   ctx.painter.clear_active_clip(bg);        (runtime.rs:6117)
    //   ctx.painter.restore();  (paired around the widget walk)
    //
    // The painter was wrapped via `build_test_painter`, which does NOT
    // clear — byte-identical to `begin_frame_into` taking the
    // `if !partial_repaint { .. }` = SKIP branch under engaged repaint.
    painter.save();
    painter.clip_to_damage_rects(&[damage]);
    painter.clear_active_clip(CLEAR_COLOR);
    painter.restore();

    let mut surface = drain_test_painter(painter).expect("test-mode painter returns its surface");
    let presented = present_swizzle(&mut surface);
    assert_eq!(
        presented.len() as u32,
        w * h,
        "presented buffer is w*h u32s"
    );

    // ── ANCHOR assertion (proves the test is NOT vacuously black): the
    //    IN-damage region genuinely received the clipped clear and presents
    //    as the clear color through the production swizzle. If this fails,
    //    the clear/clip/swizzle machinery itself is broken and the
    //    off-damage assertion below would be meaningless. ─────────────────
    let in_damage = at(&presented, w, 16, 16); // interior of the 8,8,16,16 rect
    assert_eq!(
        in_damage, CLEAR_U32,
        "ANCHOR: the in-damage pixel must present as the clear color \
         0x{CLEAR_U32:08X} (proves the clipped clear + production swizzle \
         genuinely work); got 0x{in_damage:08X}. If this fails the witness \
         is mis-wired, not the production bug."
    );

    // ── BUG assertion (RED at HEAD): the NEWLY-EXPOSED region OUTSIDE the
    //    damage rect — the area the realloc just created and the clipped
    //    clear never touched — must present as the clear color, NOT as
    //    stale transparent-black 0x000000. ────────────────────────────────
    //
    // Sample several off-damage points spread across the realloc'd surface
    // (corners + edges + a far-interior point) so a fix that only clears a
    // larger-but-still-partial band cannot sneak through.
    let off_damage_samples: [(u32, u32); 6] = [
        (0, 0),         // top-left corner
        (w - 1, 0),     // top-right corner
        (0, h - 1),     // bottom-left corner
        (w - 1, h - 1), // bottom-right corner
        (w / 2, h / 2), // center (just outside the 8..24 damage box)
        (w - 4, h / 2), // far-right interior
    ];
    for (x, y) in off_damage_samples {
        // Each sample must be genuinely OUTSIDE the damage rect, else it'd
        // be covered by the anchor clear and the assertion would be vacuous.
        let inside_damage = (8.0..24.0).contains(&(x as f32)) && (8.0..24.0).contains(&(y as f32));
        assert!(
            !inside_damage,
            "off-damage sample ({x},{y}) must lie outside the damage rect"
        );
        let px = at(&presented, w, x, y);
        assert_eq!(
            px, CLEAR_U32,
            "REALLOC EXPOSURE: newly-exposed off-damage pixel ({x},{y}) \
             must present as the clear color 0x{CLEAR_U32:08X} after a \
             realloc frame under engaged partial-repaint, NOT stale \
             transparent-black. Got 0x{px:08X} \
             (0x{STALE_BLACK_U32:08X} == the on-screen-black bug: the \
             zero-init realloc'd surface was never fully cleared, and the \
             alpha-dropping present swizzle turns (0,0,0,0) into opaque \
             black). RED at HEAD; GREEN after the needs_full_clear fix \
             forces a whole-surface clear on the realloc frame."
        );
    }
}
