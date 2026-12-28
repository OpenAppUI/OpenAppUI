//! BUFFER-AGE / FULL-BUFFER-WRITE PRESENT CONTRACT GUARD
//! =====================================================
//!
//! **Verdict at HEAD: GREEN (characterization / regression-net).** This
//! file does NOT pin the live on-screen partial-repaint black bug as a
//! RED — that bug's root cause lives in the Skia *surface contents*
//! (never-fully-cleared transparent-black regions) plus the alpha-drop at
//! `blit::surface_to_u32_slice`, NOT in the present-time buffer write.
//! This guard pins the ADJACENT, equally load-bearing invariant that the
//! present path currently HONORS and must keep honoring: **the production
//! redraw writes the ENTIRE softbuffer buffer every frame and must never
//! assume the buffer retains prior-frame contents.** It is GREEN today
//! and goes RED the moment someone "optimizes" the present into a partial
//! / damage-region buffer write — which on macOS would reintroduce the
//! same opaque-black artifact this whole investigation is about.
//!
//! ## Why this contract exists (the mechanism)
//!
//! softbuffer 0.4.8 exposes a back-buffer *age* model
//! (`Buffer::age() -> u8`): `age() == 0` means "the buffer contents are
//! UNDEFINED — you must redraw the whole thing"; `age() == n` means "these
//! are the contents from `n` presents ago, you may reuse the untouched
//! regions." On the macOS CoreGraphics backend softbuffer allocates a
//! fresh `vec![0u32; width*height]` for every `buffer_mut()` call, so
//! `age()` is ALWAYS `0` and the buffer always arrives ZEROED. A `u32`
//! value of `0` decodes as `0x00000000` = `0x00RRGGBB` black, which the
//! no-alpha XRGB CALayer present shows as OPAQUE BLACK.
//!
//! Therefore the redraw MUST overwrite every pixel of the buffer each
//! frame. The production present closures do exactly that with a single
//! whole-buffer `copy_from_slice(src)` (gated only on a length match):
//!   - `crates/openapp-paint/src/skia/painter.rs:480-494`
//!     (`SkiaPainter::with_cache_config` present closure)
//!   - `crates/openapp-paint/src/skia/painter.rs:941-946`
//!     (`SkiaPainter::begin_frame_into` present closure)
//! Both feed from `self.swizzle_buf`, which the swizzle
//! (`blit::surface_to_u32_slice`) fills for the WHOLE surface — there is
//! no damage-keyed partial buffer write anywhere on the present path.
//! The partial-repaint optimization operates ENTIRELY inside the Skia
//! surface (the clear is restricted to the damage clip); the surface is
//! still swizzled and presented in full every frame.
//!
//! ## What a future regression would look like (the thing we guard)
//!
//! A tempting "present only the damage region to softbuffer" optimization
//! would (a) call `surface.buffer_mut()` and read `Buffer::age()`, and
//! (b) `copy_from_slice` only the changed sub-rows / call
//! `Buffer::present_with_damage(&[Rect])`, leaving the off-damage region
//! at whatever the buffer arrived holding. Because the macOS buffer
//! arrives ZEROED (`age()==0`), the untouched region would present OPAQUE
//! BLACK — the exact live-window symptom. This guard fails loudly if the
//! present path grows any of those shapes.
//!
//! ## Headless feasibility (no-false-green disclosure)
//!
//! The production `present` closure captures a real `softbuffer::Buffer`,
//! whose construction needs a winit window + platform handles. It is
//! `pub(crate)` and unreachable from this downstream test crate, and a
//! real buffer cannot be built in a headless agent (no GPU/window
//! session). So this guard pins the contract at the two HONESTLY headless
//! layers:
//!
//!   (1) **Source-presence** of the whole-buffer `copy_from_slice` shape
//!       at BOTH present-closure call sites, AND the ABSENCE of any
//!       damage-keyed partial-write / `present_with_damage` / `age()`-
//!       conditioned-skip shape on the present path. This is a structural
//!       regression net: it cannot reproduce the visual bug, it pins the
//!       code shape whose loss WOULD reproduce it.
//!
//!   (2) **A pure copy-semantics model** that demonstrates, on a real
//!       `Vec<u32>` standing in for the age-0 softbuffer buffer, that a
//!       FULL `copy_from_slice` overwrites the zeroed (=black) backing
//!       store while a hypothetical PARTIAL (damage-only) write leaves the
//!       off-damage region at `0x00000000` = opaque black. This pins the
//!       mechanism that makes contract (1) load-bearing, with zero skia /
//!       window dependency.
//!
//! NEITHER test reproduces the on-screen visual black. The genuinely
//! not-headless-testable layer — the live softbuffer CoreGraphics
//! CALayer-contents present on a real window, and whether the macOS
//! back-buffer truly returns a zeroed `age()==0` buffer on THIS host —
//! remains a manual / integration gate (the `#[ignore]`'d release-binary
//! e2e seam, which must read the PRESENTED buffer, not the
//! `OPENAPP_DUMP_FRAME` pre-blit image_snapshot). This file does not and
//! must not claim to cover it.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Source-presence helpers
// ---------------------------------------------------------------------------

/// Absolute path to the `SkiaPainter` backend source — the file that owns
/// both production `present` closures.
fn painter_src_path() -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("src/skia/painter.rs");
    p
}

fn painter_src() -> String {
    let path = painter_src_path();
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// Strip `//` line comments and `//!` doc comments so prose mentioning a
/// forbidden token (e.g. an explanatory comment that literally writes
/// `present_with_damage`) cannot false-trip the ABSENCE guards. We keep
/// it deliberately simple (line-comment stripping only) — the present
/// closures are plain code, not inside block comments.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Count non-overlapping occurrences of `needle` in `hay`.
fn count_occurrences(hay: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    let mut n = 0usize;
    let mut start = 0usize;
    while let Some(idx) = hay[start..].find(needle) {
        n += 1;
        start += idx + needle.len();
    }
    n
}

// ---------------------------------------------------------------------------
// (1) SOURCE-PRESENCE: the whole-buffer copy contract is PRESENT.
// ---------------------------------------------------------------------------

/// The present path must write the WHOLE buffer. Both production present
/// closures perform `buffer.copy_from_slice(src)` (the entire-buffer copy)
/// gated only on a length match. This guard binds that shape: it is GREEN
/// today and goes RED if either closure stops doing a full-buffer copy.
///
/// We assert on COMMENT-STRIPPED source so a doc rename can't satisfy it
/// vacuously, and we require BOTH the length-match gate and the
/// full-buffer `copy_from_slice` to co-occur, at least twice (the two
/// closures at painter.rs:480-494 and painter.rs:941-946).
#[test]
fn present_path_does_full_buffer_copy_from_slice() {
    let code = strip_line_comments(&painter_src());

    // The canonical full-buffer write. Both closures spell it identically.
    let full_copy = "buffer.copy_from_slice(src)";
    let copies = count_occurrences(&code, full_copy);
    assert!(
        copies >= 2,
        "expected the full-buffer write `{full_copy}` at BOTH production \
         present closures (painter.rs:480-494 `with_cache_config` and \
         painter.rs:941-946 `begin_frame_into`), found {copies}. If the \
         present path stopped writing the entire softbuffer buffer every \
         frame, the age-0 zeroed (= opaque-black on macOS) regions would \
         present as black. This is the core buffer-age contract."
    );

    // The write is conditioned on a *length* match (whole-buffer parity),
    // never on a damage rect. Both closures gate on `buffer.len() == ...`.
    let len_gate = "buffer.len() == src.len()";
    let gates = count_occurrences(&code, len_gate);
    assert!(
        gates >= 2,
        "expected the whole-buffer length-parity gate `{len_gate}` at both \
         present closures, found {gates}. The copy must be gated on \
         full-buffer size equality (skip-the-frame-on-mismatch), NOT on a \
         damage sub-region."
    );

    // And it presents the whole buffer (FnOnce-consuming present()).
    let present_call = "buffer.present()";
    assert!(
        count_occurrences(&code, present_call) >= 2,
        "expected `{present_call}` after the full copy at both present \
         closures; the swizzled whole-surface buffer is presented in full \
         every frame."
    );
}

// ---------------------------------------------------------------------------
// (1b) SOURCE-PRESENCE (negative): NO damage-keyed partial buffer write.
// ---------------------------------------------------------------------------

/// Regression net against a future "present only the damage region to
/// softbuffer" optimization. None of these shapes may appear on the
/// present path. They are asserted on COMMENT-STRIPPED source so this
/// file's OWN explanatory prose (which names them) cannot trip the guard.
///
/// GREEN at HEAD (no such shape exists). RED the instant someone adds a
/// `present_with_damage`, a `Buffer::age()` read used to skip writes, or a
/// sub-slice `copy_from_slice` keyed to damage — each of which would let
/// the macOS age-0 zeroed buffer's off-damage region show through as
/// opaque black.
#[test]
fn present_path_has_no_partial_or_age_conditioned_buffer_write() {
    let code = strip_line_comments(&painter_src());

    // softbuffer's damage-region present API. Using it would leave the
    // off-damage region at the buffer's arrival contents (zeroed on macOS).
    assert_eq!(
        count_occurrences(&code, "present_with_damage"),
        0,
        "FORBIDDEN: `present_with_damage` appears in painter.rs (comment-\
         stripped). Presenting only damage rects leaves the off-damage \
         region at softbuffer's age-0 zeroed (=opaque-black on macOS) \
         contents. The whole buffer must be presented every frame."
    );

    // Reading buffer age to decide whether to skip writing pixels would
    // be UNSOUND on macOS where age() is always 0 (fresh zeroed buffer).
    // No production code on the present path may consult age().
    assert_eq!(
        count_occurrences(&code, ".age()"),
        0,
        "FORBIDDEN: a `.age()` read appears in painter.rs (comment-\
         stripped). The macOS CoreGraphics backend returns age()==0 \
         (fresh zeroed buffer) every frame; any age-conditioned skip of \
         the buffer write would present opaque black. The redraw must be \
         age-agnostic and always rewrite the whole buffer."
    );

    // A partial / sub-range copy into the buffer keyed on damage. The only
    // legitimate copy is the whole-buffer `buffer.copy_from_slice(src)`
    // already pinned by the positive guard. Catch the common partial-write
    // spellings.
    for forbidden in [
        "buffer[",            // indexed sub-slice write target
        "buffer.copy_within", // intra-buffer partial shuffle
        "present_with_damage_rects",
    ] {
        assert_eq!(
            count_occurrences(&code, forbidden),
            0,
            "FORBIDDEN partial-buffer-write shape `{forbidden}` found in \
             painter.rs (comment-stripped). The present path must write \
             the ENTIRE softbuffer buffer; a damage-keyed partial write \
             reintroduces the macOS opaque-black artifact."
        );
    }
}

// ---------------------------------------------------------------------------
// (2) MECHANISM MODEL: full vs partial write over an age-0 zeroed buffer.
// ---------------------------------------------------------------------------

/// Pure copy-semantics model — no skia, no window. A `Vec<u32>` stands in
/// for the softbuffer back-buffer that arrives ZEROED (`age()==0`, the
/// macOS CoreGraphics contract). We show:
///
///   * the production whole-buffer `copy_from_slice` overwrites EVERY
///     pixel, so no zeroed (=black) pixel survives into the presented
///     buffer; and
///   * a hypothetical damage-only partial write leaves the off-damage
///     region at `0x00000000` = opaque black.
///
/// This pins the mechanism that makes the source-presence contract
/// load-bearing. It is intentionally a clear GREEN demonstration: the
/// `assert`s describe the *correct* (full-write) behavior and *expose*
/// the broken (partial-write) behavior side by side, so the file documents
/// exactly why a partial write is unsound.
#[test]
fn full_write_overwrites_age0_black_partial_write_leaves_black() {
    // A 4x4 presented buffer. `0` = the softbuffer arrival value on macOS
    // (age()==0 → fresh vec![0; w*h]); as a 0x00RRGGBB u32 that is opaque
    // black under the no-alpha XRGB CALayer present.
    const W: usize = 4;
    const H: usize = 4;
    const N: usize = W * H;
    const BLACK: u32 = 0x0000_0000;
    // A non-black "real frame" swizzle source (e.g. a light background
    // 0x00F5F5F7 like the production clear color). Every pixel non-zero.
    const BG: u32 = 0x00F5_F5F7;

    let src: Vec<u32> = vec![BG; N];

    // --- Production path: whole-buffer copy_from_slice over an age-0 buffer.
    {
        // softbuffer hands us a freshly ZEROED buffer (age()==0).
        let mut buffer = [BLACK; N];
        // The production present closure's single operation (lengths match).
        assert_eq!(buffer.len(), src.len(), "whole-buffer length parity");
        buffer.copy_from_slice(&src);

        // Contract: NOT ONE pixel of the presented buffer is the zeroed
        // black arrival value — the full copy obliterated it.
        let surviving_black = buffer.iter().filter(|&&px| px == BLACK).count();
        assert_eq!(
            surviving_black, 0,
            "full-buffer copy must overwrite every age-0 (black) pixel; \
             {surviving_black} black pixels survived — the present path is \
             not writing the whole buffer."
        );
        assert!(
            buffer.iter().all(|&px| px == BG),
            "every presented pixel must equal the real-frame source after a \
             whole-buffer copy"
        );
    }

    // --- Hypothetical regression: damage-only partial write over age-0.
    // Damage = the first row only (rows 1..H untouched). This is the shape
    // a `present_with_damage` / sub-slice optimization would produce.
    {
        let mut buffer = [BLACK; N]; // age()==0 arrival: zeroed.
        let damage_rows = 1usize; // only row 0 is "dirty"
        buffer[..(damage_rows * W)].copy_from_slice(&src[..(damage_rows * W)]);

        // The damaged region is correct...
        assert!(
            buffer[..(damage_rows * W)].iter().all(|&px| px == BG),
            "damaged region should carry the real frame"
        );
        // ...but the OFF-damage region is still the age-0 black arrival
        // value. THIS is the on-screen black: a partial buffer write over a
        // zeroed age-0 softbuffer buffer presents opaque black off-damage.
        let off_damage_black = buffer[(damage_rows * W)..]
            .iter()
            .filter(|&&px| px == BLACK)
            .count();
        assert_eq!(
            off_damage_black,
            N - (damage_rows * W),
            "the off-damage region of an age-0 buffer after a PARTIAL write \
             must remain opaque-black (0x00000000) — this is precisely the \
             artifact the whole-buffer-write contract prevents. Off-damage \
             black pixels: {off_damage_black} of {} expected.",
            N - (damage_rows * W)
        );
    }
}

// ---------------------------------------------------------------------------
// (2b) MECHANISM MODEL: the swizzle source MUST be whole-surface.
// ---------------------------------------------------------------------------

/// Sanity-pin the OTHER half of the contract: the production buffer write
/// feeds from `self.swizzle_buf`, which `blit::surface_to_u32_slice` fills
/// for the WHOLE surface (its `dst.len() != width*height` guard rejects any
/// non-full destination). We pin via source-presence that the present path
/// passes the full `swizzle_buf` (not a sub-slice) to the present closure,
/// so the whole-buffer copy is fed a whole-surface source. GREEN at HEAD.
#[test]
fn present_is_fed_the_whole_surface_swizzle_buffer() {
    let code = strip_line_comments(&painter_src());

    // end_frame presents the entire swizzle scratch (painter.rs:799-800):
    //   if blit::surface_to_u32_slice(surface, &mut self.swizzle_buf) {
    //       present(&self.swizzle_buf);
    //   }
    assert!(
        count_occurrences(&code, "present(&self.swizzle_buf)") >= 1,
        "expected `present(&self.swizzle_buf)` in end_frame — the present \
         closure must be handed the FULL whole-surface swizzle buffer, not \
         a damage sub-slice. (comment-stripped source)"
    );
    // The swizzle target is the whole buffer.
    assert!(
        count_occurrences(
            &code,
            "surface_to_u32_slice(surface, &mut self.swizzle_buf)"
        ) >= 1
            || count_occurrences(&code, "surface_to_u32_slice(") >= 1,
        "expected the whole-surface swizzle `surface_to_u32_slice(.., \
         &mut self.swizzle_buf)` feeding the present; the swizzle fills the \
         entire surface (its own `dst.len() != width*height` guard rejects \
         a partial destination)."
    );
}
