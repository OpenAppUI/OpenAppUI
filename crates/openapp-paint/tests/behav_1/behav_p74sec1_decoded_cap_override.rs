//! INTENTIONAL RED (phase7.4-security, greenfield API — behavioral witness).
//!
//! **EXPECTED TO FAIL until phase7.4-security card SEC-1 lands the decoded-image
//! size cap:** a new `pub fn Image::from_encoded_bytes_capped(bytes: &[u8],
//! max_decoded_bytes: u64) -> Result<Self, ImageDecodeError>` decode entry point
//! plus a new `ImageDecodeError::DecodedSizeExceedsCap { bytes, cap }` variant,
//! rejecting a decode whose pre-rasterization dimensions imply
//! `(w as u64) * (h as u64) * 4 > cap`.**
//!
//! # Gap (file:line — re-derived on the current tree, base-agnostic)
//!
//! - `crates/openapp-paint/src/image.rs:62` — `Image::from_encoded_bytes` reads
//!   `skia_safe::Image::from_encoded(data)` and returns `Ok` for ANY dimensions
//!   with **no decoded-size guard**. skia's `from_encoded` yields `width()` /
//!   `height()` *before* rasterization, so the cap decision is a pure
//!   `w * h * 4 > cap` check — but no such check exists.
//! - `crates/openapp-paint/src/image_source.rs:95` — the `ImageDecodeError` enum
//!   carries `Io` / `Decode` / `UnsupportedFormat` / `PendingAsync` only; it has
//!   **no `DecodedSizeExceedsCap` variant** (a workspace
//!   `grep -rn "DecodedSizeExceedsCap\|from_encoded_bytes_capped" crates/`
//!   returns nothing on either the plan tree or the sibling airtight tree).
//! - `docs/SECURITY.md` §4.1 (prose line 106, table row line 177) mandates a hard
//!   decoded-size cap — "oversize images return error to caller, never decode into
//!   RAM" — whose bypass is a §4.1 Medium DoS (line 426). Phase 7.4 newly routes
//!   REMOTE bytes into `from_encoded_bytes` (the URL image loader's `arrive`),
//!   turning the missing cap into a hostile-input DoS surface. (The doc's stale
//!   32 MB default is raised to 256 MB by the SEC-1 / SEC-7 doc-foldback — an
//!   OWNER RULING — but this witness pins only the OVERRIDE + reject mechanism,
//!   which is default-independent.)
//!
//! # Why this is RED (right reason)
//!
//! GREENFIELD-API behavioral witness. `Image::from_encoded_bytes_capped` and the
//! `ImageDecodeError::DecodedSizeExceedsCap` variant are ABSENT FROM BOTH TREES
//! (the plan tree and the sibling `phase7.4-airtight` fix tree), so on today's
//! tree this file is RED as an **absent-symbol compile failure** naming exactly
//! those two new items — the "witness targets NEW API absent from both trees"
//! shape (WORKFLOW_PLANNING_GUIDE §"RED tests are the point"; compile-gap RED is
//! the sanctioned house form for genuinely-new API per AP#15). Everything else in
//! this file — `Image` / `ImageDecodeError` / the default `from_encoded_bytes`
//! entry / `test_support::fixtures::sample_png_bytes` — resolves today, so the
//! ONLY compile errors are the two intended absent symbols. Once SEC-1 lands, the
//! file compiles and the assertions below run as a genuine, band-aid-immune
//! BEHAVIORAL pass.
//!
//! Band-aid-immune: the observable is the REAL decode path returning the REAL
//! error variant with the EXACT byte/cap payload on a tiny, deterministic image —
//! never a return-code / trace / source-string proxy.
//!   - `sample_png_bytes(3, 7, …)` decodes to a 3×7 RGBA raster → `3*7*4 = 84`
//!     decoded bytes. With `cap = 10` the reject MUST fire with the exact payload
//!     `DecodedSizeExceedsCap { bytes: 84, cap: 10 }`.
//!   - The SAME tiny bytes with a generous cap (`1 << 20`) MUST decode `Ok` to
//!     `width() == 3`, `height() == 7` — this control forbids a lazy all-`Err`
//!     green (the cap must be a real, cap-VALUE-dependent decision, not a blanket
//!     rejection).
//!   - The unchanged `from_encoded_bytes(&small)` (default 256 MB cap) MUST still
//!     decode `Ok` — this control forbids collateral regression of the existing
//!     entry point.
//!   - A cap EQUAL to the decoded size (`84`) admits; `84 - 1` rejects — pinning
//!     the STRICT `>` boundary so a `>=`-for-`>` mutation is killed.
//! Together the low-cap `Err` and the generous/default/boundary `Ok` controls make
//! a constant-`Ok` OR constant-`Err` implementation impossible.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **SEC-1** greens this by landing, in `crates/openapp-paint/src/image.rs`
//! + `crates/openapp-paint/src/image_source.rs`:
//!   - `pub enum ImageDecodeError { …, DecodedSizeExceedsCap { bytes: u64, cap:
//!     u64 } }` (a new `#[non_exhaustive]` arm) with its `Display` line; and
//!   - `pub fn from_encoded_bytes_capped(bytes: &[u8], max_decoded_bytes: u64) ->
//!     Result<Self, ImageDecodeError>` that decodes via `skia_safe::Image::
//!     from_encoded`, reads `width()`/`height()`, and returns
//!     `Err(DecodedSizeExceedsCap { bytes: (w as u64)*(h as u64)*4, cap:
//!     max_decoded_bytes })` when `(w as u64)*(h as u64)*4 > max_decoded_bytes`,
//!     else `Ok`. (The existing `from_encoded_bytes` becomes the 256 MB-default
//!     wrapper.)
//! AP#18 revert-replay (both granularities re-RED):
//!   - Revert the whole API (drop the fn + variant) → this file returns to an
//!     absent-symbol COMPILE RED.
//!   - Keep the fn + variant but delete the `> cap` reject (return `Ok` always) →
//!     the low-cap and boundary assertions FAIL as a genuine BEHAVIORAL RED. This
//!     second granularity is why the witness is behavioral, not source-presence:
//!     a source-presence guard would false-green on a cap-check-deleted body.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//! This witness is a falsifiable, executable acceptance gate for SEC-1. It stays
//! RED on the phase7.4-security branch until the production wiring above lands;
//! greening it by execution is part of the merge gate to `main`. Its RED status
//! is BY DESIGN — do not "fix" it by editing the test.
//!
//! Registry: docs/build/phase7.4-security/INDEX.md (card SEC-1).
//!
//! Requires `--features __test-support` (pulls in `skia`) for
//! `test_support::fixtures::sample_png_bytes` + the real Skia decode backend.

use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_paint::{Image, ImageDecodeError};

/// A tiny, deterministic 3×7 opaque-red RGBA PNG. Its DECODED footprint is
/// `3 * 7 * 4 = 84` bytes — small enough to build in-memory with zero large
/// allocation, yet with a fully-determined decoded-size the cap arithmetic can
/// assert against exactly.
fn tiny_3x7_png() -> Vec<u8> {
    sample_png_bytes(3, 7, [255, 0, 0, 255])
}

/// The decoded byte footprint of [`tiny_3x7_png`]: `w * h * 4` for 8-bit RGBA.
const TINY_DECODED_BYTES: u64 = 3 * 7 * 4; // = 84

// --------------------------------------------------------------------------
// SEC-1 core: a cap BELOW the decoded footprint rejects with the exact payload.
// --------------------------------------------------------------------------

#[test]
fn low_cap_rejects_with_exact_byte_and_cap_payload() {
    let bytes = tiny_3x7_png();

    // matches! on the REAL variant (band-aid-immune: the real error type, not a
    // proxy). `10 < 84`, so the reject MUST fire.
    assert!(
        matches!(
            Image::from_encoded_bytes_capped(&bytes, 10),
            Err(ImageDecodeError::DecodedSizeExceedsCap { bytes: 84, cap: 10 })
        ),
        "a 3x7 image (84 decoded bytes) under a cap of 10 must reject as \
         DecodedSizeExceedsCap {{ bytes: 84, cap: 10 }}"
    );

    // Destructure the payload explicitly for a precise diagnostic on failure.
    match Image::from_encoded_bytes_capped(&bytes, 10) {
        Err(ImageDecodeError::DecodedSizeExceedsCap {
            bytes: reported,
            cap,
        }) => {
            assert_eq!(
                reported, TINY_DECODED_BYTES,
                "reported decoded-byte count must be w*h*4 = 84"
            );
            assert_eq!(
                cap, 10,
                "reported cap must echo the passed max_decoded_bytes"
            );
        }
        other => {
            panic!("expected Err(DecodedSizeExceedsCap {{ bytes: 84, cap: 10 }}), got {other:?}")
        }
    }
}

// --------------------------------------------------------------------------
// Control: the SAME tiny bytes under a generous cap decode Ok to 3x7.
// Forbids a constant-Err "green".
// --------------------------------------------------------------------------

#[test]
fn generous_cap_admits_the_same_tiny_image_to_3x7() {
    let bytes = tiny_3x7_png();

    let img = Image::from_encoded_bytes_capped(&bytes, 1 << 20)
        .expect("a 3x7 image (84 decoded bytes) is far under a 1 MiB cap and must decode Ok");
    assert!(
        img.is_decoded(),
        "generous-cap decode must yield a decoded backing"
    );
    assert_eq!(
        (img.width(), img.height()),
        (3, 7),
        "the generous-cap path must decode to the fixture's real 3x7 dimensions"
    );
}

// --------------------------------------------------------------------------
// Control: the unchanged default entry point (256 MB default cap) still
// decodes a small image Ok. Forbids collateral regression of from_encoded_bytes.
// --------------------------------------------------------------------------

#[test]
fn default_uncapped_entry_point_still_admits_small_image() {
    let bytes = tiny_3x7_png();

    let img = Image::from_encoded_bytes(&bytes)
        .expect("the default (256 MB) entry point must still decode a tiny image Ok");
    assert!(img.is_decoded());
    assert_eq!((img.width(), img.height()), (3, 7));
}

// --------------------------------------------------------------------------
// Boundary: cap == decoded size admits; cap == decoded size - 1 rejects.
// Pins the STRICT `>` semantics (kills a `>=`-for-`>` mutation).
// --------------------------------------------------------------------------

#[test]
fn cap_equal_to_decoded_size_admits_strictly_greater_rejects() {
    let bytes = tiny_3x7_png();

    // cap == 84: `84 > 84` is false → NOT rejected → decodes Ok.
    let at_boundary = Image::from_encoded_bytes_capped(&bytes, TINY_DECODED_BYTES)
        .expect("cap exactly equal to the 84-byte decoded footprint must admit (strict >)");
    assert!(at_boundary.is_decoded());
    assert_eq!((at_boundary.width(), at_boundary.height()), (3, 7));

    // cap == 83: `84 > 83` is true → rejected with the exact payload.
    match Image::from_encoded_bytes_capped(&bytes, TINY_DECODED_BYTES - 1) {
        Err(ImageDecodeError::DecodedSizeExceedsCap {
            bytes: reported,
            cap,
        }) => {
            assert_eq!(reported, TINY_DECODED_BYTES, "still w*h*4 = 84");
            assert_eq!(cap, TINY_DECODED_BYTES - 1, "cap echoes 83");
        }
        other => panic!("cap one below the decoded footprint must reject; got {other:?}"),
    }
}
