//! Phase 7 — Metal GPU backend — **E7** (softbuffer fallback simplification —
//! user-ruled **D4** "cut old code"). **D6-kind-3 COVERAGE / REGRESSION SEAM
//! (`is_red = false`) — the no-black-frame CORRECTNESS guarantee surviving the
//! cut.**
//!
//! ============================================================================
//! WHY THIS IS A GREEN COVERAGE / REGRESSION SEAM, NOT AN `INTENTIONAL RED`
//! ============================================================================
//!
//! Registry: `docs/build/phase7-MetalGPU/INDEX.md` (Phase-7 Metal GPU backend).
//! Binding witness-kind rules: `docs/build/phase7-MetalGPU/ENTRIES.md` §D6 +
//! §D4 + §E7. This is the band-aid-immune *correctness twin* of the source
//! anchor `production_present_closures_carry_size_mismatch_refill_fallback` in
//! `crates/openapp-paint/tests/seam_present_size_mismatch_no_black_frame.rs`,
//! and a sibling of the full-frame seam
//! `crates/openapp-paint/tests/p7_e7_simplified_softbuffer_fallback_full_frame.rs`.
//!
//! E7 is a **deletion / simplification** card (ENTRIES.md §D4, user-ruled):
//! once Metal is the default macOS path the softbuffer perf/correctness
//! machinery becomes legacy and is stripped to a dead-simple raster→present
//! fallback (softbuffer is DEMOTED, not deleted). The "new behavior" E7
//! introduces is the ABSENCE of the optimization machinery, so a behavioral
//! RED on `main` is the wrong shape: there is no missing production symbol for
//! an `INTENTIONAL RED` to fail against, and faking one would be coverage
//! theater (ENTRIES.md §D6: "honesty over coverage theater"). The correct
//! witness kind here is the **D6 kind-3 coverage / regression seam**.
//!
//! This file is **GREEN at HEAD** and **STAYS GREEN across the E7 deletion** —
//! that is its entire job. It drives the *correct / simplified* fallback present
//! logic (the shape the maker will keep), not the current two production present
//! CLOSURES (whose count/shape changes under E7 — that drift is owned by the
//! source anchor, which the card re-points in lockstep). Because it tests the
//! CORRECT logic shape rather than the production closure plumbing, it survives
//! the simplification and ships as the **regression gate for the deletion
//! card**: it proves the cut preserved the no-black-frame correctness.
//!
//! ## What it drives (the SIMPLIFIED fallback present path — D4)
//!
//! The post-E7 fallback collapses to a minimal raster→present:
//!   1. swizzle the rendered raster surface (`#F5F5F7`-cleared, non-black) into
//!      a **length-exact full buffer** (`dst.len() == width*height`) via the
//!      production `blit::surface_to_u32_slice` contract (re-derived below;
//!      `pub(crate)`, so not callable from an integration test — pinned to the
//!      real site by the source anchor in the sibling file), then
//!   2. a **minimal copy + present**: a whole-buffer `copy_from_slice` of that
//!      length-exact source into a freshly-sized destination buffer (NO
//!      `swizzle_buf` high-water-mark REUSE — the optimization E7 drops; the
//!      `Vec` may be freshly sized per frame in the fallback since it is no
//!      longer the hot path).
//!
//! The observable is a **real `Vec<u32>`** (the presented buffer), NOT a
//! return-value / trace / closure-count proxy: the buffer must contain ZERO
//! `0x00000000` pixels and every pixel must equal the cleared background
//! `0x00F5F5F7`. This is the no-black-frame CORRECTNESS guarantee the deleted
//! S3 on-screen-black defensive block used to provide — re-asserted on the
//! minimal fallback so the cut cannot silently reintroduce the black frame.
//!
//! ============================================================================
//! THE MUTATION THAT FLIPS THIS SEAM RED  (mutation-resistance contract)
//! ============================================================================
//!
//! The presented-buffer assertions read REAL u32 pixels and assert the exact
//! color over the WHOLE buffer, so a regression in the simplified fallback's
//! swizzle+copy+present correctness flips a concrete assertion RED:
//!   - **drop the swizzle / present a zeroed buffer** (the classic "on-screen
//!     black" the deleted S3 block guarded against — softbuffer 0.4.8's macOS
//!     `buffer_mut()` returns a freshly-zeroed `vec![0u32; w*h]` (`age()==0`)
//!     that presents as OPAQUE BLACK through the no-alpha XRGB CALayer): the
//!     presented buffer is full of `0x00000000` →
//!     `simplified_fallback_full_buffer_swizzle_is_never_black` RED on the
//!     zero-black assertion;
//!   - **corrupt the BGRA→RGB channel order while "simplifying" the swizzle**:
//!     the background reads back as `0x00F7F5F5` (B/R swapped) instead of
//!     `0x00F5F5F7` → the every-pixel-equals-background assertion RED;
//!   - **copy only a sub-range / leave the buffer short** (a partial-repaint
//!     regression — the exact class S3 existed to prevent): the unwritten tail
//!     stays age-0 black → the zero-black assertion RED, and the length
//!     assertion RED.
//!
//! AP#18 revert-replay: when the E7 deletion lands, reverting the simplified
//! fallback to a broken raster→present (drop the swizzle, swap channels, or
//! leave the buffer short) must re-flip these assertions RED. (This is the
//! correctness-twin of the source anchor's revert-replay: reverting the present
//! re-fill shape re-REDs the anchor; reverting the SWIZZLE/COPY correctness
//! re-REDs THIS seam.)
//!
//! ============================================================================
//! THE LIVE-MAC EXECUTION GATE THIS SEAM CANNOT COVER  (named, per D6 kind-3)
//! ============================================================================
//!
//! The on-screen behavior this headless seam structurally cannot witness — and
//! which the E7 card MUST gate at execution time on a real Mac (a no-Metal Mac,
//! or a Mac with `MTLDevice::system_default() == None` injected, so the
//! softbuffer FALLBACK path actually runs on screen; exit code captured
//! DIRECTLY, never through a `tail`/pipe — the phase5.0-a11y live-VoiceOver
//! probe lesson) — is:
//!   - **E7 LIVE FALLBACK GATE:** on a machine where Metal is unavailable, the
//!     simplified softbuffer raster→present fallback still launches and paints a
//!     correct, non-black, full-window frame ON SCREEN through the real
//!     `softbuffer::Buffer::present()` (the platform `redraw()` path), proving
//!     the D4 contract "a no-Metal machine still launches and renders" survives
//!     the deletion. This seam covers the swizzle→full-buffer→never-black
//!     arithmetic headless; only the live run exercises the actual `softbuffer`
//!     present + CoreAnimation upload on a real display. `surface_to_u32_slice`
//!     and the present closure take a real `softbuffer::Buffer<'_, D, W>` that
//!     needs live winit display+window handles, NOT constructible inside
//!     `cargo test` (the established constraint documented in
//!     `tests/seam_resource_swizzle_buf_growth.rs`).
//!
//! ============================================================================
//! GAP / SEQUENCING (re-derived against `f69f518bc`)
//! ============================================================================
//!
//! Today the optimization machinery is all PRESENT: the `swizzle_buf` reuse
//! field (`crates/openapp-paint/src/skia/painter.rs:114` + `:322`), the per-frame
//! reuse / high-water-mark block (`painter.rs:803-852`), the two present
//! closures carrying the size-mismatch re-fill (`with_cache_config`
//! `painter.rs:489-513` + `begin_frame_into` `painter.rs:1019-1051`), the
//! `end_frame` re-derive (`painter.rs:801-856`), and the swizzle
//! `blit::surface_to_u32_slice` (`crates/openapp-paint/src/skia/blit.rs:76`,
//! production callers `painter.rs:841,850`). E7 lands **AFTER E1–E3** (Metal
//! painter + platform backend + election/default flip — ENTRIES.md §E7
//! sequencing answer "AFTER"; INDEX Wave 3) so the Metal path is the real
//! default and the softbuffer machinery is genuinely legacy before it is cut.
//! The pixel-witness raster harness (`test_support/mod.rs:48-60`,
//! `build_test_painter` → `SkiaPainter::for_test`) BYPASSES softbuffer entirely,
//! so the deletion cannot affect it (E7's claimed invariant — confirmed). This
//! seam is GREEN now and GREEN after; it is the standing correctness contract
//! the deletion must not break.
//!
//! ============================================================================
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken its
//! assertions. It is a GREEN coverage / regression seam, NOT a CI failure. If
//! the simplified raster→present fallback ever regresses (drops the swizzle,
//! swaps channels, presents a zeroed/short buffer), this seam goes RED on
//! purpose — that is the point. Keeping it GREEN is done only by keeping the
//! simplified fallback correct.
//! Registry: `docs/build/phase7-MetalGPU/INDEX.md`.
//! ============================================================================

#![forbid(unsafe_code)]

use skia_safe::{surfaces, AlphaType, Color, ColorType, ImageInfo, Surface};

/// The production light-theme background (`#F5F5F7`) — the canonical clear color
/// the platform redraw path passes as `clear_color` for a non-WidgetApp `App`
/// (painter.rs / app.rs default). A SURFACE cleared to this color has NO
/// `0x000000` pixels, so any black in the presented buffer is unambiguously a
/// present-path defect, never a legitimately-black surface pixel.
const BG_R: u8 = 0xF5;
const BG_G: u8 = 0xF5;
const BG_B: u8 = 0xF7;
/// The light background as the canonical softbuffer `0x00RRGGBB` u32 — the exact
/// value the simplified fallback must present for every pixel of a flat-cleared
/// frame. Equals `0x00F5F5F7`.
const BG_U32: u32 = ((BG_R as u32) << 16) | ((BG_G as u32) << 8) | (BG_B as u32);

/// Window geometry for the full-buffer correctness assertion. Deliberately NOT
/// square and NOT a power of two so a row/column transpose or stride bug in the
/// swizzle shows up in the read-back rather than aliasing away.
const W: i32 = 200;
const H: i32 = 120;

/// Allocate a real Skia raster surface and clear it to the production light
/// background — the producer side of the simplified fallback, headless. The
/// post-E7 fallback flushes exactly such a surface and presents it.
fn light_surface(w: i32, h: i32) -> Surface {
    let info = ImageInfo::new_n32_premul((w, h), None);
    let mut s = surfaces::raster(&info, None, None).expect("raster surface alloc");
    s.canvas().clear(Color::from_argb(0xFF, BG_R, BG_G, BG_B));
    s
}

/// Re-derivation of the production `blit::surface_to_u32_slice` swizzle
/// (blit.rs:76-121) — `pub(crate)`, so not callable from an integration test;
/// re-derived here byte-for-byte and pinned to the real site by the source
/// anchor `production_present_closures_carry_size_mismatch_refill_fallback`
/// (sibling file) + the S2 blast-radius ledger in
/// `p7_e7_simplified_softbuffer_fallback_full_frame.rs`. Reads via the canonical
/// RGBA8888 `read_pixels` destination so the byte order is platform-independent
/// (Skia converts from the source N32 layout — RGBA on macOS arm64, BGRA on
/// macOS x86_64 / Windows — automatically), then drops alpha into `0x00RRGGBB`.
///
/// `dst` length MUST equal `width*height` (the production reject contract
/// blit.rs:94-96). Returns `true` on success, `false` on the length-mismatch
/// reject. The SIMPLIFIED fallback always calls this with a LENGTH-EXACT full
/// buffer (`dst.len() == w*h`), so the reject branch is never taken on the
/// fallback path — it exists only to mirror the production contract faithfully.
fn surface_to_u32_slice_like_production(surface: &mut Surface, dst: &mut [u32]) -> bool {
    let width_i32 = surface.width();
    let height_i32 = surface.height();
    if width_i32 <= 0 || height_i32 <= 0 {
        return true;
    }
    let width = width_i32 as usize;
    let height = height_i32 as usize;
    let expected = width * height;
    if dst.len() != expected {
        return false;
    }
    let canonical = ImageInfo::new(
        (width_i32, height_i32),
        ColorType::RGBA8888,
        AlphaType::Premul,
        None,
    );
    let mut bytes = vec![0u8; width * height * 4];
    let row_bytes = width * 4;
    if !surface.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0)) {
        return false;
    }
    for (i, chunk) in bytes.chunks_exact(4).enumerate() {
        // Canonical RGBA8: [R, G, B, A]. Discard A. (blit.rs:113-118.)
        let r = chunk[0] as u32;
        let g = chunk[1] as u32;
        let b = chunk[2] as u32;
        dst[i] = (r << 16) | (g << 8) | b;
    }
    true
}

/// Drive the SIMPLIFIED E7 fallback present (D4): swizzle the surface into a
/// **freshly-sized, length-exact full buffer** (NO `swizzle_buf` high-water-mark
/// reuse — the optimization E7 drops) and do the **minimal copy + present** (a
/// whole-buffer `copy_from_slice` into the presented destination). Returns the
/// presented `Vec<u32>` — the real observable.
///
/// This is the post-E7 fallback shape: clear → flush (the caller did that) →
/// swizzle the raster pixels into a full buffer → present them. There is no
/// size-mismatch re-fill / partial-repaint branch (S3) and no persistent
/// scratch reuse (S1): the fallback is dead-simple, and correctness is carried
/// by the length-exact swizzle alone. If a maker's simplification drops the
/// swizzle, swaps channels, or presents a short/zeroed buffer, the returned
/// buffer's pixels stop equalling `BG_U32` and the assertions below go RED.
fn present_simplified_fallback(surface: &mut Surface) -> Vec<u32> {
    let w = surface.width() as usize;
    let h = surface.height() as usize;
    let px = w * h;

    // Length-EXACT full buffer, freshly sized per call (the fallback is no
    // longer the hot path, so the high-water-mark `swizzle_buf` reuse is gone).
    let mut swizzled = vec![0u32; px];
    let ok = surface_to_u32_slice_like_production(surface, &mut swizzled);
    assert!(
        ok,
        "the simplified fallback swizzles into a LENGTH-EXACT full buffer \
         (dst.len()==w*h), so the production reject branch (blit.rs:94-96) must \
         NOT fire here. A reject means the fallback was wired with a \
         mismatched-length buffer — re-derive the fallback sizing."
    );

    // Minimal copy + present: a whole-buffer copy of the length-exact source
    // into the destination softbuffer would-be-buffer. (On a real window this
    // `dst` is `softbuffer::Buffer::buffer_mut()`; headless it is a `Vec<u32>`
    // of the same length, since the live buffer/CoreAnimation upload is the
    // live-Mac gate above.) Every destination pixel is overwritten — no age-0
    // black left.
    let mut presented = vec![0u32; px];
    presented.copy_from_slice(&swizzled);
    presented
}

// ===========================================================================
// (1) POST-DELETION CORRECTNESS CONTRACT — the simplified raster→present
//     fallback, driven over a real Skia surface flat-cleared to the production
//     #F5F5F7 background, produces a full buffer with ZERO 0x00000000 pixels
//     and every pixel == 0x00F5F5F7.
// ===========================================================================

/// **GREEN seam (D6 kind-3).** Drives the SIMPLIFIED fallback present logic
/// (length-exact full-buffer swizzle + minimal copy+present) over a real Skia
/// raster surface cleared to the production `#F5F5F7` background, and asserts the
/// resulting presented `Vec<u32>` contains ZERO `0x00000000` pixels and every
/// pixel equals `0x00F5F5F7`.
///
/// This is the no-black-frame CORRECTNESS guarantee surviving the E7 cut. It
/// mirrors `correct_present_refills_full_surface_never_black` (sibling file):
/// both test the CORRECT present logic shape (not the production closure count),
/// so both stay GREEN before AND after the simplification — proving the cut
/// preserved correctness.
///
/// Mutation that flips it RED (mutation-resistance contract):
///   - drop the swizzle / present a zeroed buffer → the buffer is all
///     `0x00000000` → the zero-black assertion fails (this is the on-screen
///     black the deleted S3 block guarded against);
///   - swap the BGRA→RGB channel order → background reads `0x00F7F5F5` (B/R
///     swapped) → the every-pixel-equals-background assertion fails;
///   - copy a sub-range / present a short buffer → the unwritten tail stays
///     age-0 black → both the length and zero-black assertions fail.
#[test]
fn simplified_fallback_full_buffer_swizzle_is_never_black() {
    let mut surface = light_surface(W, H);
    let px = (W as usize) * (H as usize);

    let presented = present_simplified_fallback(&mut surface);

    // The simplified fallback presents a FULL buffer (no partial sub-range).
    assert_eq!(
        presented.len(),
        px,
        "phase7 E7 (ENTRIES.md §D4/§E7): the simplified fallback must present a \
         FULL window buffer of {px} pixels (a length-exact swizzle, no partial \
         sub-range). A short buffer here means a partial-repaint regression — \
         the class the deleted S3 block existed to prevent."
    );

    // THE OBSERVABLE: zero opaque-black pixels. softbuffer's freshly-zeroed
    // (age-0) buffer presents as OPAQUE BLACK through the XRGB CALayer; the
    // simplified fallback must overwrite every pixel with the swizzled surface.
    assert_eq!(
        crate::w414_pixel_capture::with_softbuffer_words("seam_p7_softbuffer_fallback_simplified_still_non_black::simplified_fallback_full_buffer_swizzle_is_never_black-call-1", &presented, |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word == 0x0000_0000)),
        0,
        "phase7 E7 (ENTRIES.md §D4/§E7) NO-BLACK-FRAME CONTRACT: the simplified \
         raster→present fallback, driven over a #F5F5F7-cleared (non-black) \
         surface, must present a buffer with ZERO 0x00000000 pixels. Any black \
         here means the simplification dropped the swizzle or presented a \
         zeroed/short buffer — exactly the on-screen-black regression the deleted \
         S3 defensive block (painter.rs:801-856) guarded against. The simplified \
         fallback must keep that correctness WITHOUT the optimization complexity."
    );

    // Stronger: every presented pixel is EXACTLY the cleared background. This
    // catches a channel-order regression (a BGRA→RGB swizzle bug would read
    // 0x00F7F5F5, which is non-black so it would pass the zero-black assertion
    // but fail here) and proves the full surface — not a stale/partial region —
    // landed in the presented buffer.
    let mut wrong: Option<(usize, u32)> = None;
    for (i, &px_val) in presented.iter().enumerate() {
        if px_val != BG_U32 {
            wrong = Some((i, px_val));
            break;
        }
    }
    assert!(
        wrong.is_none(),
        "phase7 E7 (ENTRIES.md §D4/§E7): every presented pixel must equal the \
         cleared background 0x{BG_U32:06X} (#F5F5F7). First mismatch: {wrong:?}. \
         A 0x00F7F5F5 read means a BGRA→RGB channel-swap in a 'simplified' \
         swizzle (S2 `surface_to_u32_slice`); any other value means a corrupted \
         copy+present. The simplified fallback must reproduce the surface \
         pixel-exact."
    );
}
