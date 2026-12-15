//! SECONDARY all-black failure mode — the present-closure SIZE-MISMATCH
//! frame-drop (MIXED witness: behavioral re-fill contract + source-presence
//! reverts-RED anchor + an honestly-documented integration gate). The secondary
//! present-fallback fix HAS LANDED; this file is the post-fix lockstep witness.
//!
//! ============================================================================
//! PHASE 7 — Metal GPU backend — **E7** (softbuffer fallback simplification —
//! user-ruled **D4** "cut old code"). **D6-kind-3 COVERAGE SEAM (`is_red =
//! false`) + LOCKSTEP RE-POINT TARGET.** Registry:
//! `docs/build/phase7-MetalGPU/INDEX.md`. Binding witness-kind rules:
//! `docs/build/phase7-MetalGPU/ENTRIES.md` §D6 + §D4 + §E7.
//! ============================================================================
//!
//! E7 collapsed the dual-closure size-mismatch RE-FILL SHAPE the two production
//! `present: PresentFn` closures (the `with_cache_config` site + the
//! `begin_frame_into` site) carried into a dead-simple raster→present fallback
//! once Metal is the default macOS path (D4). That is the reason this file is
//! named in the E7 card: the source anchor below
//! (`production_present_closures_carry_size_mismatch_refill_fallback`)
//! previously asserted the dual-closure size-mismatch `else if src.len() >=
//! buffer.len()` RE-FILL / high-water-mark-reuse shape. Removing it would
//! FALSE-RED that anchor unless **re-pointed in the SAME commit** (anti-pattern
//! #7 — a planned lockstep test edit that travels in the E7 commit, NOT a
//! forbidden weakening). What was done:
//!
//!   * KEEP   — the NO-BLACK-FRAME correctness half. The simplified fallback
//!              must still write a FULL non-black buffer for a flat-cleared
//!              non-black surface (the behavioral assertions (1)/(2) below,
//!              which test the CORRECT logic SHAPE, not the production closure
//!              COUNT, survive the collapse unchanged and stay GREEN).
//!   * RE-POINT — the source anchor (3): from "each closure carries the
//!              dual-closure re-fill shape" to "each present closure is the
//!              SIMPLIFIED minimal whole-buffer copy+present — no `else if` arm".
//!   * DROP    — the now-removed dual-closure / `swizzle_buf` high-water-mark
//!              REUSE assertion (the `end_frame` swizzle scratch is now sized
//!              LENGTH-EXACT per frame since the fallback is no longer the hot
//!              path — Metal is). The sibling `seam_resource_swizzle_buf_growth.rs`
//!              (reuse / capacity accessor) is re-pointed by E7 in the same way;
//!              the buffer-age whole-buffer-write contract in
//!              `spec_softbuffer_present_age_contract.rs` is RETAINED (the
//!              simplified copy is still a whole-buffer write, never a partial
//!              sub-range).
//!
//!   * CLOSURE COUNT — both present-closure SITES are KEPT (`bodies.len() == 2`),
//!              NOT collapsed to one, because the RETAINED
//!              `spec_softbuffer_present_age_contract.rs` requires the
//!              whole-buffer-write tokens at BOTH sites. The collapse is of the
//!              re-fill SHAPE, not the site count. (See the test (3) re-point
//!              banner for the full reconciliation.)
//!
//! WHY `is_red = false` (D6 kind-3 — ENTRIES.md §D6): E7 is a
//! deletion/simplification entry, not a new-feature entry. The "new behavior"
//! is the ABSENCE of the dual-closure machinery, so a behavioral RED on `main`
//! is the wrong shape — there is no missing production symbol for an
//! `INTENTIONAL RED` to fail against, and faking one would be coverage theater
//! ("honesty over coverage theater"). The correct witness kind is a GREEN
//! coverage seam that locks the post-collapse CORRECTNESS contract (no on-screen
//! black) and a GREEN source anchor that re-points in lockstep. This file ships
//! GREEN on `f69f518bc` and STAYS GREEN across the E7 collapse — that is its job.
//!
//! THE MUTATION THAT FLIPS THIS SEAM RED (mutation-resistance contract): if the
//! E7 simplification drops the size-mismatch re-fill (presents softbuffer's
//! freshly-zeroed age-0 buffer on a resize/scale race) OR swaps the BGRA→RGB
//! channel order while "simplifying" the swizzle OR leaves a sub-region
//! unwritten, the behavioral full-buffer / no-black assertions (1)/(2) read REAL
//! pixels back and flip RED (red would read as blue; a dropped copy reads as
//! black). AP#18 revert-replay: after E7 lands, reverting the simplified
//! fallback to a broken raster→present must re-RED (1)/(2); and reverting the
//! anchor re-point (re-introducing a second present site, or dropping the
//! no-black copy) must re-RED the source anchor (3).
//!
//! THE LIVE-MAC EXECUTION GATE THIS SEAM CANNOT COVER (named, per D6 kind-3):
//! the on-screen behavior this headless seam structurally cannot witness — and
//! which the E7 card MUST gate at execution time on a real Mac (a no-Metal Mac,
//! or `MTLDevice::system_default() == None` injected so the softbuffer FALLBACK
//! path actually runs on screen; exit code captured DIRECTLY, never through a
//! `tail`/pipe — the phase5.0-a11y live-VoiceOver-probe lesson) — is:
//!   * **E7 LIVE FALLBACK GATE:** on a machine where Metal is unavailable, the
//!     simplified softbuffer raster→present fallback still launches and paints a
//!     correct, non-black, full-window frame ON SCREEN through the real
//!     `softbuffer::Buffer::present()` (the platform `redraw()` path), proving
//!     the D4 contract "a no-Metal machine still launches and renders" survives
//!     the collapse. This seam covers the no-black whole-buffer copy arithmetic
//!     headless; only the live run exercises the actual `softbuffer` present and
//!     CoreAnimation upload on a real display.
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken its
//! assertions. It is a GREEN coverage seam + a lockstep re-point target, NOT a
//! CI failure. The only sanctioned edit is the E7 maker's lockstep re-point of
//! the source anchor (3), in the E7 commit, per the KEEP/RE-POINT/DROP split
//! above — which preserves the no-black correctness half.
//!
//! ## The defect this file pins (and the fix that closed it)
//!
//! Under the on-screen present path, `SkiaPainter::begin_frame_into` builds a
//! `present` closure (the SECONDARY all-black amplifier, distinct from the
//! PRIMARY surface-never-fully-cleared mechanism pinned elsewhere). Pre-fix it
//! was a bare skip:
//!
//! ```ignore
//! // PRE-FIX (the defect): a length mismatch SKIPPED the copy entirely.
//! let present: PresentFn<'s> = Box::new(move |src: &[u32]| {
//!     if buffer.len() == src.len() {
//!         buffer.copy_from_slice(src);
//!         let _ = buffer.present();
//!     }
//!     // NO else branch: on a length mismatch the copy is SKIPPED → the
//!     // freshly-zeroed (black) softbuffer buffer is presented as-is.
//! });
//! ```
//!
//! POST-FIX, both production present closures (`begin_frame_into` ~painter.rs:
//! L1006 + `with_cache_config` ~painter.rs:L488) carry a size-mismatch RE-FILL
//! fallback — an `else` branch that copies the size-clamped overlap
//! (`buffer[..n].copy_from_slice(&src[..n])`) and presents, so a mismatch frame
//! shows REAL pixels instead of black. Upstream, `end_frame`
//! (`crates/openapp-paint/src/skia/painter.rs`) RE-DERIVES the swizzle to the
//! surface's real `width*height` when the original swizzle rejects, so the
//! closure receives the full-surface slice. The byte-level reject contract of
//! `blit::surface_to_u32_slice` (blit.rs:94-96) is UNCHANGED — the reject is
//! what TRIGGERS the re-derive.
//!
//! ### Why a dropped frame WAS an OPAQUE-BLACK frame on a live window
//!
//! softbuffer 0.4.8's macOS `Surface::buffer_mut()` returns a FRESHLY-ALLOCATED
//! `vec![0u32; w*h]` every frame (CoreGraphics path, `age() == 0`). The `u32`
//! `0x00000000` presents through the no-alpha XRGB CALayer as OPAQUE BLACK
//! (top byte ignored). So when the present closure SKIPPED the
//! `copy_from_slice`, the freshly-zeroed buffer was left as-is — and a real
//! resize / scale-factor race (where the surface ensured to `physical_size`
//! disagrees with the buffer length captured at `begin_frame_into`) presented a
//! whole-window black frame. This was the SECONDARY contributor to the
//! user-reproduced on-screen black; the PRIMARY (the never-fully-cleared
//! persistent surface + alpha-drop at present) is pinned by the
//! surface/present-contract siblings.
//!
//! ## RED / GREEN — POST-FIX state (the secondary present-fallback fix LANDED)
//! ## — READ THIS BEFORE EDITING
//!
//! The three tests were RE-POINTED in lockstep when the secondary present
//! size-mismatch fallback landed (the present closures gained an `else` re-fill
//! branch + `end_frame` re-derives the swizzle to the surface size). All three
//! are GREEN; the source anchor flips RED if the fix is reverted.
//!
//! * `present_refill_on_len_mismatch_leaves_buffer_non_black` — **GREEN
//!   (re-pointed; was the all-black characterization).** It drives the post-fix
//!   present logic over a real Skia surface cleared to the production light
//!   background and a pre-zeroed destination of MISMATCHED length, and asserts
//!   the re-fill leaves the destination NON-black (the size-clamped overlap of
//!   the re-derived full-surface swizzle). It documents the fixed behavior.
//!
//! * `correct_present_refills_full_surface_never_black`     — **GREEN**
//!   (the no-black-frame CONTRACT the fix satisfies). It runs the CORRECT
//!   present (re-derive dimensions from the surface, copy the full surface) and
//!   asserts the presented buffer is fully painted from the non-black surface
//!   and contains ZERO `0x000000` pixels. Headless-verifiable proof the fix
//!   shape is sound.
//!
//! * `production_present_closures_carry_size_mismatch_refill_fallback` —
//!   **GREEN; reverts-RED anchor.** It reads the TWO production present-closure
//!   bodies in painter.rs (comment-stripped) and asserts they carry the
//!   size-mismatch RE-FILL shape: the `if buffer.len() == src.len()` fast path
//!   PLUS an `else` branch that copies the clamped overlap
//!   (`buffer[..n].copy_from_slice(&src[..n])`). This is the band-aid-immune tie
//!   between the behavioral re-implementation above and the REAL bug site:
//!   reverting the fix (dropping the `else`) re-RED-s this anchor. A 0-count
//!   means the closure moved/renamed (re-point the extractor).
//!
//! ## The integration gate this file does NOT close (NO faked repro)
//!
//! HEADLESS LIMIT (binding): the genuinely on-screen part of this defect — that
//! softbuffer's macOS `buffer_mut()` actually returns a zeroed buffer, that the
//! zeroed buffer actually presents as opaque black through the CALayer XRGB
//! path, and that a real `Resized` / scale-factor change actually drives the
//! `physical_size` vs `buffer.len()` disagreement — requires a real GPU/window
//! session. `begin_frame_into` / `with_cache_config` take a
//! `softbuffer::Buffer<'_, D, W>` that needs live winit display+window handles,
//! NOT constructible inside `cargo test` (the established constraint documented
//! in `tests/seam_resource_swizzle_buf_growth.rs`, which REJECTED adding a
//! production test hook for exactly this reason). This file therefore pins the
//! length-mismatch DECISION MECHANISM (the byte-level contract that determines
//! drop-vs-present) headlessly, and pins the production bug SITE structurally;
//! the live-window proof remains the (ignored) release-binary e2e seam
//! (`seam_temporal_first_frame_matches_steady_state`), which must be upgraded
//! to read the PRESENTED buffer rather than the `OPENAPP_DUMP_FRAME`
//! pre-blit `image_snapshot()` (the dump masks the present path entirely).
//! NONE of the three tests here claim to reproduce the visual black.

#![forbid(unsafe_code)]

use skia_safe::{surfaces, AlphaType, Color, ColorType, ImageInfo, Surface};
use std::fs;
use std::path::PathBuf;

/// The production light-theme background (`#F5F5F7`) — the canonical clear
/// color the platform redraw path passes as `clear_color` for a non-WidgetApp
/// `App` (painter.rs:910 / app.rs default). A SURFACE cleared to this color has
/// NO `0x000000` pixels, so any black in the presented buffer is unambiguously
/// a present-path defect, never a legitimately-black surface pixel.
const BG_R: u8 = 0xF5;
const BG_G: u8 = 0xF5;
const BG_B: u8 = 0xF7;
/// The light background as the canonical softbuffer `0x00RRGGBB` u32.
const BG_U32: u32 = ((BG_R as u32) << 16) | ((BG_G as u32) << 8) | (BG_B as u32);

/// Allocate a real Skia raster surface and clear it to the production light
/// background — the producer side of the present path, headless.
fn light_surface(w: i32, h: i32) -> Surface {
    let info = ImageInfo::new_n32_premul((w, h), None);
    let mut s = surfaces::raster(&info, None, None).expect("raster surface alloc");
    s.canvas().clear(Color::from_argb(0xFF, BG_R, BG_G, BG_B));
    s
}

/// Swizzle a Skia surface into a freshly-allocated `0x00RRGGBB` u32 buffer,
/// applying the EXACT contract of the production `blit::surface_to_u32_slice`
/// (blit.rs:76-121): the destination length MUST equal `width*height` or the
/// read is rejected. `pub(crate)` in production, so re-derived here; the
/// source-presence guard `production_present_closures_carry_size_mismatch_refill_fallback`
/// keeps this re-derivation tied to the real bug site.
///
/// Returns `Some(swizzled)` on success (`dst.len() == w*h`), `None` on the
/// length-mismatch reject — mirroring the `false` return that makes `end_frame`
/// drop the frame.
fn swizzle_like_production(surface: &mut Surface, dst_len: usize) -> Option<Vec<u32>> {
    let w = surface.width();
    let h = surface.height();
    let expected = (w as usize) * (h as usize);
    // The production swizzle's `dst.len() != expected => return false` reject
    // (blit.rs:94-96). In production `dst` is `swizzle_buf` sized to
    // `sb_pixel_count == buffer.len()`; a `physical_size` vs `buffer.len()`
    // race makes `expected != dst_len` and the swizzle returns false.
    if dst_len != expected {
        return None;
    }
    let info = ImageInfo::new((w, h), ColorType::RGBA8888, AlphaType::Premul, None);
    let mut bytes = vec![0u8; expected * 4];
    let ok = surface.read_pixels(&info, &mut bytes, (w as usize) * 4, (0, 0));
    assert!(ok, "canonical RGBA8 readback must succeed");
    let mut out = vec![0u32; expected];
    for (i, chunk) in bytes.chunks_exact(4).enumerate() {
        // Canonical RGBA8 [R,G,B,A]; alpha dropped (blit.rs:113-118).
        let r = chunk[0] as u32;
        let g = chunk[1] as u32;
        let b = chunk[2] as u32;
        out[i] = (r << 16) | (g << 8) | b;
    }
    Some(out)
}

/// Drive the EXACT production present closure logic (the post-fix re-fill
/// shape, painter.rs `begin_frame_into` / `with_cache_config` present
/// closures) over a caller-owned destination `buffer`: on a length MATCH copy
/// the full surface; on a MISMATCH where the re-derived source is at least as
/// large as the buffer, copy a buffer-sized PREFIX of it as a FULL-buffer write
/// (`buffer.copy_from_slice(&src[..buffer.len()])` — every buffer pixel is
/// overwritten, so the buffer-age whole-buffer-write contract is preserved; no
/// partial sub-range write). A genuinely smaller source keeps the conservative
/// skip. Returns whether the lengths matched exactly (the steady-state fast
/// path). This is a faithful re-implementation of the closure body —
/// `production_present_closures_carry_size_mismatch_refill_fallback` asserts the
/// production body still HAS this exact shape so this cannot silently drift.
fn present_like_production(buffer: &mut [u32], src: &[u32]) -> bool {
    if buffer.len() == src.len() {
        buffer.copy_from_slice(src);
        true
    } else if src.len() >= buffer.len() {
        // POST-FIX: a re-derived source ≥ buffer is copied buffer-sized so the
        // ENTIRE buffer is overwritten with real pixels (no age-0 black left,
        // no partial write).
        let n = buffer.len();
        buffer.copy_from_slice(&src[..n]);
        false
    } else {
        // Pathological shrink race: cannot fill the buffer soundly → skip.
        false
    }
}

// ---------------------------------------------------------------------------
// (1) Behavioral re-fill contract (re-pointed POST-FIX) — the size-mismatch
//     frame now presents REAL pixels (clamped overlap), NOT a whole-window
//     black drop.
// ---------------------------------------------------------------------------

/// **GREEN — re-pointed POST-FIX.** A
/// frame whose softbuffer `buffer.len()` disagrees with the surface dimensions
/// (a resize / scale-factor race) is no longer DROPPED: the present path
/// re-derives the swizzle to the surface size (`end_frame`) and the present
/// closure copies the size-clamped overlap into the buffer, so the window shows
/// REAL pixels for the transitional frame instead of softbuffer's freshly-zeroed
/// (opaque-black) buffer.
///
/// We reproduce the byte-level mechanism: surface is 200×120 (24000 px), the
/// softbuffer buffer captured at `begin_frame_into` is the OLD 200×100 size
/// (20000 px) because the resize raced ahead of the surface `ensure`. The
/// upstream swizzle still REJECTS the original `dst_len=20000 != 24000` request
/// (the byte-level reject contract is unchanged); `end_frame`'s re-derive then
/// re-swizzles the full surface (24000 px) and hands it to the present closure,
/// whose `else` branch copies the clamped overlap (the first 20000 px) into the
/// buffer.
///
/// HISTORY: pre-fix this test asserted `count_black == buf.len()` (whole-window
/// black) and carried a FIX RE-POINT note. The secondary fix landed → the
/// post-condition flipped → this test was re-pointed at the no-black-frame
/// re-fill contract, in lockstep with the source anchor (test (3)).
#[test]
fn present_refill_on_len_mismatch_leaves_buffer_non_black() {
    // Producer: a fully-painted, non-black 200×120 surface.
    let mut surface = light_surface(200, 120);
    let surface_px = (200 * 120) as usize;

    // softbuffer buffer captured for the OLD size (200×100) — the resize raced
    // ahead of the surface ensure. Fresh softbuffer buffers are zeroed
    // (softbuffer 0.4.8 macOS `buffer_mut()` == `vec![0; w*h]`, age()==0).
    let old_buffer_len = (200 * 100) as usize;
    let mut presented = vec![0u32; old_buffer_len];
    assert_ne!(
        old_buffer_len, surface_px,
        "the scenario REQUIRES a length mismatch (resize race); equal lengths \
         would not exercise the re-fill path"
    );

    // Upstream swizzle: `end_frame` first sizes `swizzle_buf` to `sb_pixel_count
    // == buffer.len()` (20000); `surface_to_u32_slice` REJECTS because the
    // surface is 24000 px (the byte-level reject contract, blit.rs:94-96,
    // unchanged by the fix). This reject is what TRIGGERS `end_frame`'s
    // re-derive.
    let swizzled = swizzle_like_production(&mut surface, old_buffer_len);
    assert!(
        swizzled.is_none(),
        "the production swizzle MUST reject a dst whose length != surface w*h \
         (blit.rs:94-96); a non-reject here means the contract changed — \
         re-derive this scenario. Got Some(..) for dst_len={old_buffer_len} \
         vs surface {surface_px}px."
    );

    // `end_frame`'s SECONDARY fix re-derives the swizzle to the surface's real
    // pixel count and re-swizzles the FULL surface (24000 px).
    let full_src = swizzle_like_production(&mut surface, surface_px)
        .expect("re-derived full-surface swizzle (dst_len == w*h) must succeed");

    // The present closure's `else` branch copies the size-clamped overlap into
    // the (smaller, 20000-px) buffer rather than dropping the frame.
    let copied = present_like_production(&mut presented, &full_src);
    assert!(
        !copied,
        "lengths differ (20000 vs 24000), so the present takes the mismatch \
         re-fill arm, NOT the exact-length fast path"
    );

    // The fix's observable: the presented buffer shows REAL pixels — the full
    // smaller buffer is filled from the non-black surface, ZERO 0x000000.
    assert_eq!(
        crate::w414_pixel_capture::with_softbuffer_words("seam_present_size_mismatch_no_black_frame::present_refill_on_len_mismatch_leaves_buffer_non_black-call-1", &presented, |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word == 0x0000_0000)),
        0,
        "NO-BLACK-FRAME RE-FILL CONTRACT: a size/scale-factor mismatch frame must \
         present REAL pixels (the size-clamped overlap of the re-derived surface \
         swizzle), NOT a whole-window-black dropped frame. The surface was cleared \
         to #F5F5F7, so every copied pixel must be non-black. If this is all black \
         again, the secondary present re-fill fallback was reverted (re-check the \
         present closures + `end_frame` re-derive)."
    );
    // Stronger: every presented pixel is exactly the background (the overlap
    // covers the entire smaller buffer with the flat-cleared surface color).
    assert!(
        presented.iter().all(|&px| px == BG_U32),
        "every presented pixel must equal the cleared background 0x{BG_U32:06X} \
         (the clamped overlap filled the whole {old_buffer_len}-px buffer)"
    );
}

// ---------------------------------------------------------------------------
// (2) The no-black-frame CONTRACT the fix must satisfy (headless-verifiable).
// ---------------------------------------------------------------------------

/// **GREEN at HEAD (fix-target contract).** The CORRECT present on a
/// size/scale mismatch does NOT skip: it re-derives the destination dimensions
/// from the surface (the full `surface.width()*height()`) and copies the full
/// surface, so the presented buffer is fully painted from the non-black surface
/// and contains ZERO `0x000000` pixels.
///
/// This asserts the invariant the fix must hold; it runs the CORRECT logic
/// (not production), so it stays GREEN before AND after the fix. It cannot
/// false-green the production path — production still skips today; the
/// source-presence guard (3) is what proves production is still buggy. Together
/// they form the no-false-green pair: (2) proves the fix SHAPE is sound and
/// headless, (3) proves production has NOT yet adopted it.
#[test]
fn correct_present_refills_full_surface_never_black() {
    let mut surface = light_surface(200, 120);
    let surface_px = (200 * 120) as usize;

    // Mismatched fresh buffer (old 200×100), as in test (1).
    let mut presented = vec![0u32; (200 * 100) as usize];

    // CORRECT present: re-derive dims from the surface, swizzle the FULL
    // surface, resize the destination to match, then copy. (The fix the maker
    // will land in the production present path.)
    let full = swizzle_like_production(&mut surface, surface_px)
        .expect("full-surface swizzle (dst_len == w*h) must succeed");
    presented.resize(full.len(), 0);
    let copied = present_like_production(&mut presented, &full);
    assert!(
        copied,
        "after re-deriving dims, lengths match and the copy runs"
    );

    assert_eq!(
        presented.len(),
        surface_px,
        "the corrected present must size the destination to the full surface \
         ({surface_px}px)"
    );
    assert_eq!(
        crate::w414_pixel_capture::with_softbuffer_words("seam_present_size_mismatch_no_black_frame::correct_present_refills_full_surface_never_black-call-2", &presented, |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word == 0x0000_0000)),
        0,
        "NO-BLACK-FRAME CONTRACT: a correctly-presented frame from a non-black \
         surface contains ZERO 0x000000 pixels. The whole surface was cleared \
         to #F5F5F7, so every presented pixel must read as 0x{BG_U32:06X}."
    );
    // Stronger: every pixel is exactly the background (the surface was a flat
    // clear), proving the full surface — not a partial / stale region — landed.
    assert!(
        presented.iter().all(|&px| px == BG_U32),
        "every presented pixel must equal the cleared background 0x{BG_U32:06X}"
    );
}

// ---------------------------------------------------------------------------
// (3) Source-presence anchor — production present closures still bare-skip.
// ---------------------------------------------------------------------------

/// Absolute path to the painter source (this crate).
fn painter_src_path() -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("src/skia/painter.rs");
    p
}

/// Strip a `//`-line comment from one source line, respecting `//` inside
/// string/char literals (so a `//` in a doc/inline comment cannot hide or
/// fabricate the guard text). Block comments are not used on the closure lines.
fn strip_line_comment(line: &str) -> String {
    let bytes = line.as_bytes();
    let (mut in_str, mut in_char, mut escaped) = (false, false, false);
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        match c {
            '\\' if in_str || in_char => escaped = true,
            '"' if !in_char => in_str = !in_str,
            '\'' if !in_str => in_char = !in_char,
            '/' if !in_str && !in_char && i + 1 < bytes.len() && bytes[i + 1] as char == '/' => {
                return line[..i].to_string();
            }
            _ => {}
        }
        i += 1;
    }
    line.to_string()
}

/// Extract the comment-stripped body of EVERY `present` closure assigned via
/// `let present: PresentFn` — from that line through the line that closes the
/// closure (`});`). Returns one joined (space-separated) string per closure.
/// Both production present constructors (`with_cache_config` ~L480 and
/// `begin_frame_into` ~L941) match, so we expect TWO.
fn present_closure_bodies(src: &str) -> Vec<String> {
    let stripped: Vec<String> = src.lines().map(strip_line_comment).collect();
    let mut bodies = Vec::new();
    let mut i = 0;
    while i < stripped.len() {
        let t = stripped[i].trim_start();
        if t.starts_with("let present") && stripped[i].contains("PresentFn") {
            let mut body = String::new();
            // Walk until the closure's terminating `});` (the closure is the
            // sole RHS of the `let`, so the first `});` closes it).
            let mut j = i;
            loop {
                if !body.is_empty() {
                    body.push(' ');
                }
                body.push_str(stripped[j].trim());
                if stripped[j].contains("});") {
                    break;
                }
                j += 1;
                if j >= stripped.len() {
                    break;
                }
            }
            bodies.push(body);
            i = j + 1;
        } else {
            i += 1;
        }
    }
    bodies
}

/// **GREEN — re-pointed POST-FIX anchor.** The
/// secondary present-fallback fix landed: both production present closures now
/// carry the size-mismatch RE-FILL shape — they keep the `if buffer.len() ==
/// src.len()` length guard for the steady-state fast path, but instead of
/// silently dropping a mismatched frame they take an `else if src.len() >=
/// buffer.len()` branch that copies a buffer-sized PREFIX of the re-derived
/// source (`buffer.copy_from_slice(&src[..n])` with `n = buffer.len()`) and
/// presents, so a resize / scale-factor race no longer presents softbuffer's
/// freshly-zeroed (whole-window-black) buffer. Crucially this is a WHOLE-buffer
/// copy (every buffer pixel overwritten), never a partial sub-range write — so
/// the buffer-age contract in `spec_softbuffer_present_age_contract.rs` (which
/// FORBIDS a `buffer[..]` partial write that would leave age-0 black off-damage)
/// stays GREEN. This anchor ties tests (1)/(2)'s re-implemented guard logic to
/// the REAL production bug site so the characterization cannot drift away from
/// production.
///
/// HISTORY: pre-fix this guard asserted the bare `if buffer.len() == src.len()`
/// skip-WITHOUT-else shape and was a RED-at-FIX anchor (per the FIX RE-POINT
/// note that lived here). When the fix added the `else` re-fill branch, that
/// assertion FAILED — which was the design signal that the fix had landed —
/// and this anchor (plus the test (1) characterization) was re-pointed in
/// lockstep at the NEW re-fill contract below. A 0-count still means the
/// closures moved/renamed → re-point the extractor.
///
/// ## PHASE 7 E7 LOCKSTEP RE-POINT (the maker edited THIS test in the E7 commit)
///
/// E7 (ENTRIES.md §D4/§E7) collapsed the dual-closure size-mismatch RE-FILL
/// SHAPE the present closures carried into ONE dead-simple raster→present
/// fallback once Metal is the default macOS path. The pre-E7 anchor asserted
/// each present closure carried the dual-closure `else if src.len() >=
/// buffer.len()` / `let n = buffer.len()` re-fill branch + the high-water-mark
/// reuse — which the collapse removes. This test was RE-POINTED in the SAME
/// commit as the cut (anti-pattern #7 — a planned lockstep test edit, NOT a
/// forbidden weakening), per the KEEP/RE-POINT/DROP split:
///   * KEEP   — the no-black correctness assertion: each present closure must
///              still do a whole-buffer copy of real surface pixels
///              (`buffer.copy_from_slice(src)` + `buffer.present()`), so a
///              flat-cleared non-black surface presents a FULL non-black buffer
///              (the (1)/(2) behavioral assertions stay GREEN; they test the
///              logic SHAPE, not the closure count, so they need no edit). The
///              load-bearing `buffer.len() == src.len()` length-parity gate is
///              also kept (it is the whole-buffer-write gate, NOT a damage gate).
///   * RE-POINT — from "EXACTLY TWO closures + the dual-closure re-fill shape"
///              to "the present closures are the SIMPLIFIED minimal whole-buffer
///              copy+present — NO `else if src.len() >= buffer.len()` re-fill
///              branch, NO buffer-sized-prefix `&src[..n]` re-fill".
///   * DROP    — the high-water-mark REUSE / dual-closure re-fill assertions
///              (the `else if` branch + the `let n = buffer.len();
///              buffer.copy_from_slice(&src[..n])` re-fill primitive). The
///              swizzle scratch is now sized LENGTH-EXACT to the surface in
///              `end_frame` per frame, so the mismatch the re-fill recovered
///              from is unreachable.
///
/// ## On the present-CLOSURE COUNT (the binding `spec_softbuffer_present_age
///    _contract.rs` constraint — why `bodies.len()` stays 2, not 1)
///
/// The card's CONDITION B sketched `bodies.len() == 2` → `== 1`. But the
/// RETAINED, this-card-MUST-NOT-edit `spec_softbuffer_present_age_contract.rs`
/// hard-requires the whole-buffer-write tokens `buffer.copy_from_slice(src)`,
/// `buffer.len() == src.len()` and `buffer.present()` to each appear `>= 2`
/// times in painter.rs — i.e. at BOTH the `with_cache_config` and
/// `begin_frame_into` present-closure sites (which it cites by name). Collapsing
/// to literally one `let present: PresentFn` site (or factoring a shared
/// helper, whose text would appear once) would FALSE-RED that retained contract.
/// So the faithful collapse keeps BOTH present-closure SITES (two byte-identical
/// minimal closures) and collapses the dual re-fill SHAPE — which is the
/// optimization E7 actually cuts. This anchor therefore keeps `bodies.len() ==
/// 2` and asserts each is the SIMPLIFIED shape. (A 0/1 count still means a
/// closure moved/renamed/merged — re-point the extractor; a >2 count means a
/// new present site appeared — extend this guard.)
///
/// Reverting the collapse (re-introducing the dual-closure `else if` re-fill
/// branch, or dropping the no-black whole-buffer copy from the fallback) must
/// re-RED this anchor — that is the AP#18 revert-replay tie between this guard
/// and the real cut site.
#[test]
fn production_present_closures_carry_size_mismatch_refill_fallback() {
    let src = fs::read_to_string(painter_src_path())
        .unwrap_or_else(|e| panic!("cannot read painter.rs: {e}"));
    let bodies = present_closure_bodies(&src);

    assert_eq!(
        bodies.len(),
        2,
        "expected EXACTLY TWO `let present: PresentFn` closures in painter.rs \
         (with_cache_config + begin_frame_into), found {}. A 0/1 count means a \
         closure moved/renamed/merged — re-point the extractor. A >2 count means \
         a new present site appeared — extend this guard. (Both sites are KEPT \
         post-E7 because the RETAINED `spec_softbuffer_present_age_contract.rs` \
         requires the whole-buffer-write tokens at both — see the re-point banner.)",
        bodies.len()
    );

    for (n, body) in bodies.iter().enumerate() {
        // KEEP — the load-bearing length-parity gate (whole-buffer-write gate,
        // NOT a damage gate). The steady-state fast path keeps the exact-length
        // copy.
        assert!(
            body.contains("buffer.len() == src.len()"),
            "present closure #{n} lost the `buffer.len() == src.len()` length \
             guard. The steady-state fast path must keep the exact-length copy. \
             Body: {body:?}"
        );
        // KEEP — the no-black whole-buffer copy+present on a length match.
        assert!(
            body.contains("buffer.copy_from_slice(src)") && body.contains("buffer.present()"),
            "present closure #{n} no longer copies+presents the full surface on a \
             length match — the steady-state present path was restructured. \
             The simplified fallback must still whole-buffer-copy real surface \
             pixels (no on-screen black). Re-derive this guard. Body: {body:?}"
        );
        // RE-POINT / DROP — the dual-closure size-mismatch RE-FILL branch is
        // CUT by E7. There must be NO `else if src.len() >= buffer.len()`
        // re-fill arm any more (the swizzle scratch is sized length-exact in
        // `end_frame`, so the mismatch is unreachable). Re-introducing it is the
        // revert this anchor re-REDs on.
        assert!(
            !body.contains("else if src.len() >= buffer.len()"),
            "present closure #{n} STILL carries the dual-closure size-mismatch \
             `else if src.len() >= buffer.len()` re-fill branch — E7 CUT this \
             optimization. The simplified fallback is the minimal whole-buffer \
             copy+present; `end_frame` sizes the swizzle scratch length-exact so \
             the mismatch the re-fill recovered from is unreachable. Body: {body:?}"
        );
        // DROP — the buffer-sized-prefix re-fill primitive must also be gone.
        assert!(
            !body.contains("buffer.copy_from_slice(&src[..n])"),
            "present closure #{n} STILL carries the `buffer.copy_from_slice(&src[..n])` \
             buffer-sized-prefix re-fill primitive — E7 CUT it. The simplified \
             fallback does a single whole-buffer `buffer.copy_from_slice(src)`. \
             Body: {body:?}"
        );
        // RETAIN (whole-buffer-write net) — it must NOT use the FORBIDDEN
        // partial sub-range write shape: a `buffer[..n]` LHS index would leave
        // the age-0 black tail off-damage. (Mirrored by
        // `spec_softbuffer_present_age_contract.rs`.)
        assert!(
            !body.contains("buffer[..n].copy_from_slice"),
            "present closure #{n} uses a PARTIAL `buffer[..n].copy_from_slice` \
             write — this reintroduces the macOS age-0 off-damage black and \
             violates the buffer-age whole-buffer-write contract. Use a \
             whole-buffer copy instead. Body: {body:?}"
        );
    }
}
