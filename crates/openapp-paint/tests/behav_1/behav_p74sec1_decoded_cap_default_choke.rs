//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED (behavioral decode-cap witness — real decoded-dim reject) —
//! Phase 7.4 Security-Hardening, entry **SEC-1** (decoded-image size cap,
//! SECURITY.md §4.1).
//!
//! ┌──────────────────────────────────────────────────────────────────────────┐
//! │  The DEFAULT decoded-size cap must protect the LOADER CHOKE-POINT.        │
//! │  Crate `openapp-paint`. This witness drives the EXISTING zero-cap-arg     │
//! │  `Image::from_encoded_bytes(&[u8]) -> Result<Image, ImageDecodeError>`    │
//! │  — the single symbol that every remote/disk arrival funnels through —     │
//! │  and asserts it REJECTS an image whose DECLARED dimensions exceed the     │
//! │  256 MiB default. It caps nothing itself; it pins the *default*.          │
//! └──────────────────────────────────────────────────────────────────────────┘
//!
//! **EXPECTED TO FAIL until phase7.4-security SEC-1** re-points
//! `Image::from_encoded_bytes(bytes)` through the new
//! `Image::from_encoded_bytes_capped(bytes, DEFAULT_MAX_DECODED_BYTES)` so the
//! default path enforces the 256 MiB cap (BINDING owner ruling: raise §4.1
//! 32→256 MB, per-decode override upward). skia's `Image::from_encoded` yields
//! `width()`×`height()` from the IHDR *before* rasterization, so the cap is a
//! header-time `w*h*4 > cap` reject — no 268 MB allocation is needed to decide.
//!
//! **Gap (production, re-derived on the phase7.4-plan tree):**
//!   * `crates/openapp-paint/src/image.rs:62` — `from_encoded_bytes` decodes
//!     via `skia_safe::Image::from_encoded` with NO decoded-size guard and
//!     returns `Ok`. This is the choke-point every arrival path shares:
//!       - `crates/openapp-widgets/src/url_image_loader.rs:164` (`arrive`,
//!         the REMOTE-bytes route Phase 7.4 newly points at hostile input),
//!       - `crates/openapp-paint/src/image_source.rs:218` (`ImageSource::Bytes`
//!         decode) and `:221` (`ImageSource::Path` decode),
//!       - `crates/openapp-style/src/hot_reload.rs:459` (watched-image reload).
//!     SECURITY.md §4.1 (~L106/~L177) mandates "oversize images return error to
//!     caller, never decode into RAM"; the bypass is a §4.1 Medium DoS (~L426).
//!
//! **Why RED now:** the oversize image below is a well-formed, skia-decodable
//! PNG whose declared canvas is 8193×8193. With no default cap,
//! `from_encoded_bytes` returns `Ok` (the RED assertion below fails). The RED
//! status is self-validating: it proves skia currently ACCEPTS the image (so
//! this is "the cap is not enforced", not "the bytes are malformed").
//!
//! **Band-aid immunity:** the paired control decodes a tiny 3×7 image
//! (84 B decoded, far under the cap) to `Ok((3,7))`. A blanket "return Err"
//! band-aid that greens the oversize arm would RED the control. And because
//! this witness drives `from_encoded_bytes` (NOT `..._capped`), an exec that
//! adds only the `_capped` method but forgets to re-point the default path
//! stays RED — this file is exactly the tripwire the greenability-closer
//! `_capped`-only witness misses.
//!
//! **AP#18 revert-replay:** after SEC-1 greens this, reverting the
//! `from_encoded_bytes → from_encoded_bytes_capped(bytes, DEFAULT_MAX_DECODED_BYTES)`
//! re-point makes the oversize image `Ok` again, re-REDing this file. That
//! round-trip is the proof the GREEN came from the real default-cap wiring, not
//! from a test edit.
//!
//! ────────────────────────────────────────────────────────────────────────────
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. Its RED status is an executable acceptance gate for SEC-1, not a
//! CI failure to be "fixed" by editing the test — it flips GREEN only when the
//! production default-cap wiring lands. (Landing policy: WORKFLOW_PLANNING_GUIDE
//! "RED tests are the point — branch-housed reds gate the merge".)
//!
//! Registry / plan index:
//!   $WORKTREE/docs/build/phase7.4-security/INDEX.md
//! ════════════════════════════════════════════════════════════════════════
use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_paint::Image;

/// The BINDING default decoded-size cap (owner ruling: SECURITY.md §4.1
/// 32 MB → 256 MB). Documented here for the byte-math; the witness does NOT
/// reference the production `DEFAULT_MAX_DECODED_BYTES` symbol (it lands with
/// SEC-1), so this file compiles today against the existing surface.
const CAP_BYTES: u64 = 256 * 1024 * 1024; // 268,435,456

/// A square dimension whose decoded RGBA footprint just exceeds the cap:
/// 8193 × 8193 × 4 = 268,500,996 B  >  268,435,456 B (256 MiB).
/// (8192² × 4 = 268,435,456 B lands exactly on the cap — NOT over — so 8193 is
/// the smallest square that trips a `w*h*4 > cap` reject.)
const OVERSIZE_DIM: u32 = 8193;

/// Encode a `dim`×`dim` **1-bit grayscale** PNG in memory.
///
/// 1-bit depth keeps the SOURCE pixel buffer cheap — `((8193+7)/8) × 8193 ≈
/// 8.4 MB of zeros — while the IHDR still declares the full 8193×8193 canvas.
/// skia reads those dims lazily (`from_encoded` defers rasterization), so
/// building this fixture never materializes the 268 MB decoded surface. The
/// row-buffer length matches the `png` crate's expectation exactly
/// (`in_len = raw_row_length_from_width - 1 = ((dim+7)/8) * dim`).
fn oversize_1bit_grayscale_png(dim: u32) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, dim, dim);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::One);
        let mut writer = encoder
            .write_header()
            .expect("png header write into an in-memory buffer");
        let bytes_per_row = (dim as usize).div_ceil(8);
        let pixels = vec![0u8; bytes_per_row * (dim as usize)];
        writer
            .write_image_data(&pixels)
            .expect("png image-data write into an in-memory buffer");
    }
    out
}

/// THE RED: the shared default decode path must REJECT an oversize image.
///
/// Currently `from_encoded_bytes` has no default cap, so it returns `Ok` and
/// this assertion fails — the genuine, right-reason RED. Greened by re-pointing
/// the default path through `from_encoded_bytes_capped(bytes,
/// DEFAULT_MAX_DECODED_BYTES)` (SEC-1).
#[test]
fn oversize_declared_dims_exceed_default_cap_is_rejected() {
    let oversize = oversize_1bit_grayscale_png(OVERSIZE_DIM);

    // Sanity on the fixture: a tiny encoded file declaring a huge canvas.
    // (Cheap source bytes; the 268 MB is only ever the *declared* decoded size.)
    assert!(
        oversize.len() < 1_000_000,
        "fixture should be a cheap tiny-file huge-canvas PNG, got {} bytes",
        oversize.len()
    );

    let result = Image::from_encoded_bytes(&oversize);

    let decoded_bytes = OVERSIZE_DIM as u64 * OVERSIZE_DIM as u64 * 4;
    assert!(
        result.is_err(),
        "SEC-1: Image::from_encoded_bytes MUST reject an image whose declared \
         decoded size ({dim}×{dim}×4 = {decoded_bytes} B) exceeds the {cap} B \
         (256 MiB) default cap — the loader choke-point (url_image_loader \
         `arrive` / ImageSource::decode / hot_reload) currently decodes it into \
         RAM. Got Ok(width={got_w}). Green by re-pointing from_encoded_bytes → \
         from_encoded_bytes_capped(bytes, DEFAULT_MAX_DECODED_BYTES).",
        dim = OVERSIZE_DIM,
        decoded_bytes = decoded_bytes,
        cap = CAP_BYTES,
        got_w = result.as_ref().map(Image::width).unwrap_or(0),
    );
}

/// THE CONTROL (band-aid tripwire): a tiny image still decodes `Ok`.
///
/// Stays GREEN today AND after SEC-1 lands. A blanket "always Err" cap band-aid
/// that greened the oversize arm would break THIS — proving the fix must gate on
/// the real decoded-size predicate, not a constant rejection.
#[test]
fn tiny_image_decodes_ok_control() {
    let png = sample_png_bytes(3, 7, [255, 0, 0, 255]);

    // 3 × 7 × 4 = 84 B decoded — orders of magnitude under the 256 MiB cap.
    let tiny_decoded_bytes = 3u64 * 7 * 4;
    assert!(
        tiny_decoded_bytes < CAP_BYTES,
        "control fixture must be under the cap by construction"
    );

    let img = Image::from_encoded_bytes(&png).expect(
        "SEC-1 control: a 3×7 image (84 B decoded) is far under the cap and MUST \
         still decode — a blanket-Err cap would wrongly reject it",
    );
    assert!(
        img.is_decoded(),
        "control image must hold a decoded backing"
    );
    assert_eq!(
        (img.width(), img.height()),
        (3, 7),
        "control image must decode to its declared 3×7 dims (band-aid tripwire)"
    );
}
