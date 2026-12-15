//! p7h-02 — E7 size-mismatch black-frame recovery (P2 latent defect, FIXED).
//!
//! ============================================================================
//! PHASE 7 HARDENING — Metal GPU backend airtight pass. Band-aid-immune
//! regression witness for the CONFIRMED latent defect p7h-02: the E7 softbuffer
//! fallback simplification (card `p7-08`) CUT the size-mismatch black-frame
//! recovery, so a resize/scale-factor RACE frame presented OPAQUE BLACK.
//! ============================================================================
//!
//! ## The defect (root cause)
//!
//! `SkiaPainter::end_frame` sizes the swizzle scratch to the surface's real
//! `width*height` (`surface_px`), so the slice handed to the present closure has
//! `src.len() == surface_px`. Both production present closures
//! (`with_cache_config` + `begin_frame_into`) write the softbuffer destination
//! ONLY on the whole-buffer-write gate `if buffer.len() == src.len()` — with NO
//! else. The captured `buffer.len()` equals `self.sb_pixel_count`, the length
//! taken from the LAST `surface.resize()`. On a resize / scale-factor RACE frame
//! the redraw reads the NEW `inner_size` (surface ensured to the new px) BEFORE
//! the matching `Resized` arm has run `surface.resize()`, so
//! `buffer.len() (old) != surface_px (new)` → the copy is SKIPPED → softbuffer's
//! freshly-zeroed (age-0) buffer presents as `0x00000000` = OPAQUE BLACK through
//! the no-alpha XRGB CALayer.
//!
//! ## The fix (this card)
//!
//! `end_frame` now routes the present source through the single decision site
//! `SkiaPainter::present_source_for_buffer(swizzled, sb_pixel_count)`, which
//! returns a source LENGTH-EXACT to the captured softbuffer buffer
//! (`sb_pixel_count`) — the real swizzle overlap padded (when the buffer is
//! larger than the surface) with a REAL non-black surface pixel. So the present
//! closure's `buffer.len() == src.len()` gate always fires and the WHOLE buffer
//! is overwritten with real, non-black pixels. No `else if` re-fill harness is
//! reintroduced (E7's cut stands) and the whole-buffer-write contract
//! (`spec_softbuffer_present_age_contract.rs`) is preserved (a single whole-`Vec`
//! copy, never a partial sub-range write into the destination).
//!
//! ## Why this witness is band-aid-immune (PRODUCTION SYMBOL, not a local copy)
//!
//! It drives the REAL production decision fn
//! `SkiaPainter::present_source_for_buffer` (via the thin, NON-reimplementing
//! `__p7h_02_present_source_for_buffer_for_test` forwarder — ONE expression,
//! no math of its own) — the SAME fn `end_frame` calls. It does NOT reimplement
//! the recovery logic, so a mutation of the production fn (drop the swizzle,
//! BGRA→RGB channel swap, wrong return length, age-0 tail left) is killed. (The
//! sibling `seam_present_size_mismatch_no_black_frame.rs` drives a LOCAL
//! `present_like_production` reimplementation — that is coverage theater for THIS
//! defect; this file closes that gap by exercising the real symbol.)
//!
//! It asserts REAL presented-pixel observables — not a closure-count / source
//! string proxy:
//!   * the recovered source is LENGTH-EXACT to the captured softbuffer buffer
//!     (so the production closure's `buffer.len() == src.len()` gate FIRES rather
//!     than skipping to black); and
//!   * the source has ZERO `0x00000000` pixels for a non-black surface; and
//!   * modelling the production closure's whole-buffer write into a fresh age-0
//!     (zeroed) softbuffer buffer of the captured length leaves ZERO surviving
//!     black pixels.
//!
//! ## RED-first / AP#18
//!
//! On the pre-fix tree the present source was the raw `surface_px`-length swizzle:
//! its length disagreed with `sb_pixel_count`, the closure gate would NOT fire,
//! and the age-0 buffer presented black. This witness was confirmed RED there.
//! Reverting the fix (returning the raw swizzle from `present_source_for_buffer`)
//! re-flips it RED.
//!
//! ## Live-Mac execution gate (D6 kind-3 — named; exit code captured DIRECTLY)
//!
//! The actual `softbuffer::Buffer::present()` + CoreAnimation upload of the
//! recovered frame on a real resize/scale-factor race CANNOT be witnessed
//! headless (the present closure captures a real `softbuffer::Buffer<'_, D, W>`
//! that needs live winit display+window handles). Named gate, run on a real Mac
//! (a no-Metal Mac, or `MTLDevice::system_default() == None` injected so the
//! softbuffer FALLBACK runs on screen; exit code captured DIRECTLY, never through
//! a `tail`/pipe — the phase5.0-a11y live-VoiceOver-probe lesson):
//!
//!   * **p7h-02 LIVE RESIZE-RACE FALLBACK GATE:** drive the running app through a
//!     window resize / scale-factor change while on the softbuffer fallback and
//!     read the PRESENTED buffer (NOT the `OPENAPP_DUMP_FRAME` pre-blit
//!     `image_snapshot()` — the dump masks the present path entirely); the
//!     transitional race frame must be a correct, non-black, full-window frame.

#![forbid(unsafe_code)]

use openapp_paint::SkiaPainter;

/// The production light-theme background (`#F5F5F7`) as the canonical softbuffer
/// `0x00RRGGBB` u32 — every pixel non-black, so any `0x00000000` in the output
/// is unambiguously a present-path defect, never a legitimately-black pixel.
const BG_U32: u32 = 0x00F5_F5F7;
const BLACK: u32 = 0x0000_0000;

/// Drive the REAL production decision symbol.
fn present_source(swizzled: &[u32], buffer_len: usize) -> Vec<u32> {
    SkiaPainter::__p7h_02_present_source_for_buffer_for_test(swizzled, buffer_len)
}

/// Model the production present closure's whole-buffer write into a FRESH age-0
/// (zeroed) softbuffer buffer of length `buffer_len`. The closure gates on
/// `buffer.len() == src.len()`: on a match it `copy_from_slice`s and the buffer
/// is fully overwritten; on a MISMATCH it SKIPS and the age-0 zeroed buffer is
/// presented as-is (= opaque black). Returns what the screen would show.
fn presented_buffer(src: &[u32], buffer_len: usize) -> Vec<u32> {
    let mut buffer = vec![BLACK; buffer_len]; // softbuffer macOS age-0 arrival = zeroed.
    if buffer.len() == src.len() {
        buffer.copy_from_slice(src);
    }
    // else: the production closure SKIPS — the age-0 black buffer presents as-is.
    buffer
}

// ---------------------------------------------------------------------------
// (1) THE DEFECT: a resize race (surface GREW; buffer still OLD/smaller).
// ---------------------------------------------------------------------------

/// **GREEN (fix-target).** On a resize race the surface is ensured to the NEW
/// size (200×120 = 24000 px) and swizzled in full, but the softbuffer buffer is
/// still the OLD size (200×100 = 20000 px). Pre-fix the present closure got the
/// 24000-px swizzle, its `buffer.len() (20000) == src.len() (24000)` gate FAILED,
/// the copy was skipped, and the age-0 buffer presented BLACK. Post-fix the
/// decision site returns a 20000-px (== buffer) source whose every pixel is the
/// real (non-black) surface color, so the gate fires and the screen is non-black.
#[test]
fn resize_grow_race_present_source_is_buffer_len_and_non_black() {
    let surface_px = 200 * 120; // NEW surface size, swizzled in full.
    let sb_pixel_count = 200 * 100; // OLD softbuffer buffer length (race).
    assert_ne!(
        surface_px, sb_pixel_count,
        "the scenario REQUIRES a size mismatch (resize race)"
    );

    let swizzled = vec![BG_U32; surface_px]; // whole-surface real pixels.
    let src = present_source(&swizzled, sb_pixel_count);

    // The production closure's gate is `buffer.len() == src.len()`. The source
    // MUST be length-exact to the captured buffer or the closure skips to black.
    assert_eq!(
        src.len(),
        sb_pixel_count,
        "present source must be LENGTH-EXACT to the captured softbuffer buffer \
         ({sb_pixel_count}) so the closure's `buffer.len() == src.len()` gate \
         fires; pre-fix it was the surface-length swizzle ({surface_px}) and the \
         gate skipped to age-0 black."
    );
    assert_eq!(
        crate::w414_pixel_capture::with_softbuffer_words("seam_p7h_02_present_size_mismatch_no_age0_black::resize_grow_race_present_source_is_buffer_len_and_non_black-call-1", &src, |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word == BLACK)),
        0,
        "the recovered source must contain ZERO 0x00000000 pixels for a non-black \
         surface (it was cleared to #F5F5F7)"
    );

    // The observable: what the screen actually shows after the real closure runs.
    let presented = presented_buffer(&src, sb_pixel_count);
    assert_eq!(
        crate::w414_pixel_capture::with_softbuffer_words("seam_p7h_02_present_size_mismatch_no_age0_black::resize_grow_race_present_source_is_buffer_len_and_non_black-call-2", &presented, |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word == BLACK)),
        0,
        "NO-AGE-0-BLACK: a resize-race frame must present REAL pixels, NOT a \
         whole-window black drop. {} black pixels survived — the E7 \
         size-mismatch recovery regressed.",
        crate::w414_pixel_capture::with_softbuffer_words("seam_p7h_02_present_size_mismatch_no_age0_black::resize_grow_race_present_source_is_buffer_len_and_non_black-call-3", &presented, |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word == BLACK))
    );
    assert!(
        presented.iter().all(|&px| px == BG_U32),
        "every presented pixel must equal the cleared background 0x{BG_U32:06X}"
    );
}

// ---------------------------------------------------------------------------
// (2) THE OTHER RACE DIRECTION: surface SHRANK; buffer still OLD/larger.
// ---------------------------------------------------------------------------

/// **GREEN.** The opposite race: the surface shrank (160×90 = 14400 px) but the
/// softbuffer buffer is still the OLD larger size (200×120 = 24000 px). A naive
/// clamp to the surface length would hand the closure a 14400-px source — its
/// gate fails, black. The decision site pads the tail with a REAL surface pixel
/// up to the buffer length so the whole 24000-px buffer is written non-black.
#[test]
fn resize_shrink_race_pads_tail_with_real_pixel_never_black() {
    let surface_px = 160 * 90; // NEW (smaller) surface size.
    let sb_pixel_count = 200 * 120; // OLD (larger) softbuffer buffer length.
    assert!(surface_px < sb_pixel_count);

    let swizzled = vec![BG_U32; surface_px];
    let src = present_source(&swizzled, sb_pixel_count);

    assert_eq!(
        src.len(),
        sb_pixel_count,
        "present source must be padded to the captured buffer length so the \
         closure gate fires"
    );
    assert_eq!(
        crate::w414_pixel_capture::with_softbuffer_words("seam_p7h_02_present_size_mismatch_no_age0_black::resize_shrink_race_pads_tail_with_real_pixel_never_black-call-4", &src, |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word == BLACK)),
        0,
        "the padded tail must use a REAL (non-black) surface pixel, never age-0 \
         black"
    );

    let presented = presented_buffer(&src, sb_pixel_count);
    assert_eq!(
        crate::w414_pixel_capture::with_softbuffer_words("seam_p7h_02_present_size_mismatch_no_age0_black::resize_shrink_race_pads_tail_with_real_pixel_never_black-call-5", &presented, |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word == BLACK)),
        0,
        "a shrink-race frame must not be black"
    );
    assert!(presented.iter().all(|&px| px == BG_U32));
}

// ---------------------------------------------------------------------------
// (3) STEADY STATE: no race — the source is the swizzle verbatim (identity).
// ---------------------------------------------------------------------------

/// **GREEN.** On the common non-race frame the swizzle is already length-exact;
/// the decision site returns it verbatim (a zero-overhead identity copy) and the
/// presented buffer is fully non-black.
#[test]
fn steady_state_present_source_is_identity_and_non_black() {
    let px = 320 * 240;
    let swizzled = vec![BG_U32; px];
    let src = present_source(&swizzled, px);

    assert_eq!(src.len(), px, "steady-state source is length-exact");
    assert_eq!(src, swizzled, "steady-state source is the swizzle verbatim");
    let presented = presented_buffer(&src, px);
    assert_eq!(crate::w414_pixel_capture::with_softbuffer_words("seam_p7h_02_present_size_mismatch_no_age0_black::steady_state_present_source_is_identity_and_non_black-call-6", &presented, |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word == BLACK)), 0);
}

// ---------------------------------------------------------------------------
// (4) BAND-AID IMMUNITY: a non-uniform surface — channel swap / wrong region
//     is caught (not just a flat-color shortcut).
// ---------------------------------------------------------------------------

/// **GREEN.** A non-uniform surface (a vertical gradient of distinct non-black
/// colors). The recovered source must carry the REAL overlap pixels in order
/// (not a flat fill, not a channel swap, not a stale region). For the resize-grow
/// race the first `sb_pixel_count` pixels of the swizzle must appear verbatim.
#[test]
fn non_uniform_surface_recovered_source_carries_real_overlap_in_order() {
    let surface_px = 100 * 50; // 5000
    let sb_pixel_count = 100 * 40; // 4000 (grow race: surface bigger than buffer)
    assert!(sb_pixel_count < surface_px);

    // Distinct non-black colors per pixel (i + 1 keeps the top bits clear and the
    // value non-zero); confirms no flat-fill / channel-swap shortcut.
    let swizzled: Vec<u32> = (0..surface_px)
        .map(|i| (i as u32 + 1) & 0x00FF_FFFF)
        .collect();
    let src = present_source(&swizzled, sb_pixel_count);

    assert_eq!(src.len(), sb_pixel_count);
    assert_eq!(crate::w414_pixel_capture::with_softbuffer_words("seam_p7h_02_present_size_mismatch_no_age0_black::non_uniform_surface_recovered_source_carries_real_overlap_in_order-call-7", &src, |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word == BLACK)), 0, "no pixel may be 0x00000000");
    // The overlap must be the real swizzle pixels, IN ORDER, not stale/flat.
    assert_eq!(
        &src[..],
        &swizzled[..sb_pixel_count],
        "the recovered source must carry the real surface pixels in order (a \
         flat fill or a channel swap would diverge here)"
    );
}

#[test]
fn w414_black_words_keep_numeric_values_and_empty_zero_one_all_counts() {
    assert_eq!(
        crate::w414_pixel_capture::with_softbuffer_words("w414-words-empty", &[], |words| {
            openapp_paint::test_support::pixels::count_words_matching(words, |word| word == BLACK)
        },),
        0
    );
    assert_eq!(
        crate::w414_pixel_capture::with_softbuffer_words(
            "w414-words-one",
            &[0x0000_0000, 0xFF00_0000, 0x0000_00FF, 0x1122_3344],
            |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word
                == BLACK),
        ),
        1,
        "count numeric zero, not an RGBA interpretation or RGB mask"
    );
    assert_eq!(
        crate::w414_pixel_capture::with_softbuffer_words(
            "w414-words-none",
            &[0xFF00_0000, 0x0000_00FF],
            |words| openapp_paint::test_support::pixels::count_words_matching(words, |word| word
                == BLACK),
        ),
        0
    );
    assert_eq!(
        crate::w414_pixel_capture::with_softbuffer_words("w414-words-all", &[0, 0, 0], |words| {
            openapp_paint::test_support::pixels::count_words_matching(words, |word| word == BLACK)
        },),
        3
    );
}
