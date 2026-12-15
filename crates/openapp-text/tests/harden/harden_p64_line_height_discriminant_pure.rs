//! **phase6.4-airtight [TEXT] bug #18 — pure-compute discriminant / finitize
//! SSOT.** RED-first, MIRI-safe (no skia FFI, no threads, no FS).
//!
//! These exercise the PURE helpers the finitize-SSOT fix introduces in
//! `openapp_text::layout`:
//!   * `finite_positive_line_height(Option<f32>) -> Option<f32>` — rejects a
//!     non-finite OR non-positive multiplier to `None` (the engine guard SSOT
//!     consumed by `build_skia_paragraph` set_height + the cache key encoder);
//!   * `line_height_discriminant(Option<f32>) -> Option<u32>` — folds the
//!     ALREADY-rejected finite-positive multiplier's full `f32` bit pattern
//!     (`to_bits`) into the `PaintCacheKey` discriminant (B0: the earlier
//!     `× 100` round-to-centi ghost-collided materially different multipliers,
//!     since `line_height` is a font-size-amplified MULTIPLIER, not an
//!     absolute pixel quantity).
//!
//! The headline bug: NaN and 0.0 collided to the SAME discriminant
//! (`((m.max(0.0))*100.0).round() as u32` maps both → 0), so a NaN-line-height
//! paragraph cross-served a 0.0 cached Arc. After the reject, NaN never
//! reaches the encoder (it is `None`), so the collision is structurally
//! impossible.
//!
//! Run under miri: `cargo +nightly miri test -p openapp-text --test
//! harden_p64_line_height_discriminant_pure`. Pure integer/float arithmetic
//! only — no Skia, no FS, no threads.
//!
//! DO NOT delete, #[ignore], or weaken this test.

use openapp_text::{finite_positive_line_height, line_height_discriminant};

/// Non-finite / non-positive multipliers are rejected to `None` (no override).
#[test]
fn rejects_non_finite_and_non_positive() {
    for &lh in &[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0, -1e30] {
        assert_eq!(
            finite_positive_line_height(Some(lh)),
            None,
            "line_height={lh} must be rejected to None"
        );
        assert_eq!(
            line_height_discriminant(Some(lh)),
            None,
            "line_height={lh} must encode to a None discriminant (never 0, \
             which would collide with the no-override path)"
        );
    }
    assert_eq!(finite_positive_line_height(None), None);
    assert_eq!(line_height_discriminant(None), None);
}

/// A finite-positive multiplier passes through and encodes to a non-`None`
/// discriminant that DISTINGUISHES it from the no-override / rejected path.
#[test]
fn finite_positive_passes_through() {
    for &lh in &[0.5_f32, 1.0, 1.5, 2.0, 3.25] {
        assert_eq!(finite_positive_line_height(Some(lh)), Some(lh));
        let d = line_height_discriminant(Some(lh));
        // B0: full-precision fold via `to_bits`.
        assert_eq!(d, Some(lh.to_bits()));
        assert!(
            d.is_some(),
            "a finite-positive line_height={lh} must encode to Some(_), \
             distinct from the None no-override discriminant"
        );
    }
}

/// **The non-collision law**: NaN and 0.0 (both rejected) map to the SAME
/// `None` discriminant — but that None is the NO-OVERRIDE discriminant, which
/// is distinct from EVERY finite-positive multiplier's discriminant. So a
/// non-finite/zero line-height can NEVER cross-serve a finite-positive one,
/// and a finite-positive one can never serve the no-override default.
#[test]
fn rejected_values_never_collide_with_finite_overrides() {
    let nan_disc = line_height_discriminant(Some(f32::NAN));
    let zero_disc = line_height_discriminant(Some(0.0));
    let none_disc = line_height_discriminant(None);
    // All rejected → all the SAME no-override discriminant.
    assert_eq!(nan_disc, none_disc);
    assert_eq!(zero_disc, none_disc);
    // But that no-override discriminant differs from every finite override.
    for &lh in &[0.5_f32, 1.0, 1.5, 2.0] {
        let over = line_height_discriminant(Some(lh));
        assert_ne!(
            over, none_disc,
            "a finite-positive line_height={lh} must NOT map to the \
             no-override discriminant"
        );
    }
}

/// Distinct finite multipliers (>= 0.01 apart) get DISTINCT discriminants —
/// the injectivity the cache coherence relies on (two materially different
/// re-spacings must not ghost-collide at the same (text, width)).
#[test]
fn distinct_finite_multipliers_get_distinct_discriminants() {
    let probes = [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
    for i in 0..probes.len() {
        for j in (i + 1)..probes.len() {
            assert_ne!(
                line_height_discriminant(Some(probes[i])),
                line_height_discriminant(Some(probes[j])),
                "line_height {} vs {} must get distinct discriminants",
                probes[i],
                probes[j]
            );
        }
    }
}
