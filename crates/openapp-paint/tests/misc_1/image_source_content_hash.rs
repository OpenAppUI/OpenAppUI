//! Phase 7.4 · covD — behavioral + structural coverage for
//! [`ImageSource::content_hash`] (the v0.1 cache-key hash,
//! `crates/openapp-paint/src/image_source.rs`).
//!
//! `content_hash` mixes the variant discriminant + the variant's content under
//! `std::hash::DefaultHasher`, then WIDENS the resulting `u64` across a
//! `[u8; 32]` cache-key buffer (`out[0..8] == v.to_le_bytes()`; the remaining
//! three 8-byte lanes are `v.rotate_left(13/26/39)`). Four properties, all
//! reading REAL `content_hash` output (never a re-implementation of the hash):
//!
//!   1. DETERMINISM — same source → byte-identical `[u8; 32]` (the load-bearing
//!      cache-hit contract; a non-deterministic key would miss every re-lookup).
//!   2. NO-PANIC — arbitrary `Bytes` / `Path` / `Url` sources hash cleanly.
//!   3. 64-BIT EFFECTIVE ENTROPY (structural) — the key's last 24 bytes are a
//!      pure `rotate_left` function of its own first 8, so the whole 256-bit
//!      buffer carries exactly the 64 bits `DefaultHasher` produced. The widen
//!      is injective over `u64` (its first lane is `to_le_bytes`, a bijection),
//!      so packing adds NO collisions beyond the underlying `u64`.
//!   4. CROSS-VARIANT DISCRIMINATION — the discriminant is mixed FIRST, so
//!      distinct variants carrying equal inner bytes do NOT collide.
//!
//! The `Image(skia_safe::Image)` arm (`#[cfg(feature = "skia")]`) is out of
//! scope here — constructing a Skia image needs the `__test-support` raster-
//! surface harness; the covD region is `Bytes` / `Path` / `Url`.

#![forbid(unsafe_code)]

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

use openapp_paint::ImageSource;
use proptest::prelude::*;

/// Build a `Bytes` source from a byte slice (the `Arc<[u8]>` payload the
/// production cache shares by pointer).
fn bytes_source(data: &[u8]) -> ImageSource {
    ImageSource::Bytes(Arc::<[u8]>::from(data))
}

/// Build an always-valid `Url` source from arbitrary bytes (hex path segment),
/// so the no-panic property can fuzz the `Url` arm without proptest-generating
/// parseable URL strings.
fn url_source(seed: &[u8]) -> ImageSource {
    let mut path = String::with_capacity(seed.len() * 2);
    for b in seed {
        path.push_str(&format!("{b:02x}"));
    }
    ImageSource::url(&format!("https://host.invalid/{path}"))
        .expect("a hex-only path always yields a parseable https URL")
}

// ---------------------------------------------------------------------------
// 1. DETERMINISM — same source → identical key (proptest).
// ---------------------------------------------------------------------------

proptest! {
    /// Two independently-built `Bytes` sources over the SAME bytes hash to the
    /// SAME 32-byte key, and a single source is idempotent across repeat calls.
    #[test]
    fn bytes_source_hash_is_deterministic(data in prop::collection::vec(any::<u8>(), 0..512)) {
        let a = bytes_source(&data);
        let b = bytes_source(&data);
        prop_assert_eq!(a.content_hash(), b.content_hash(),
            "equal Bytes sources must produce byte-identical cache keys");
        prop_assert_eq!(a.content_hash(), a.content_hash(),
            "content_hash must be idempotent (no interior mutation / entropy)");
    }

    /// Path + Url variants are equally deterministic over the same inner value.
    #[test]
    fn path_and_url_hashes_are_deterministic(s in "[a-zA-Z0-9/._-]{0,64}") {
        let p1 = ImageSource::Path(PathBuf::from(&s));
        let p2 = ImageSource::Path(PathBuf::from(&s));
        prop_assert_eq!(p1.content_hash(), p2.content_hash(),
            "equal Path sources must produce identical keys");

        let u1 = url_source(s.as_bytes());
        let u2 = url_source(s.as_bytes());
        prop_assert_eq!(u1.content_hash(), u2.content_hash(),
            "equal Url sources must produce identical keys");
    }
}

// ---------------------------------------------------------------------------
// 2. NO-PANIC — every reachable non-skia arm hashes cleanly (proptest).
// ---------------------------------------------------------------------------

proptest! {
    #[test]
    fn hashing_never_panics_over_bytes_path_url(
        data in prop::collection::vec(any::<u8>(), 0..256),
        path in "[\\x20-\\x7e]{0,128}",
    ) {
        // Real observable: the call returns a 32-byte key (and does not unwind)
        // for each of the three non-skia variants over adversarial input.
        let _ = bytes_source(&data).content_hash();
        let _ = ImageSource::Path(PathBuf::from(&path)).content_hash();
        let _ = url_source(&data).content_hash();
    }
}

// ---------------------------------------------------------------------------
// 3. 64-BIT EFFECTIVE ENTROPY (structural documentation).
// ---------------------------------------------------------------------------

proptest! {
    /// The widen carries NO independent tail entropy: the last three 8-byte
    /// lanes are `rotate_left(13/26/39)` of the first lane, so the entire
    /// 256-bit key is a pure function of its own first 8 bytes. Documents the
    /// "packing adds no collisions" claim WITHOUT re-hashing: reading the real
    /// key back and checking its internal lane structure.
    #[test]
    fn key_tail_lanes_are_rotate_derived_from_the_head(
        data in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let out = bytes_source(&data).content_hash();
        let head = u64::from_le_bytes(out[0..8].try_into().unwrap());

        prop_assert_eq!(&out[8..16], &head.rotate_left(13).to_le_bytes(),
            "lane 1 must be rotate_left(head, 13) — no independent entropy");
        prop_assert_eq!(&out[16..24], &head.rotate_left(26).to_le_bytes(),
            "lane 2 must be rotate_left(head, 26)");
        prop_assert_eq!(&out[24..32], &head.rotate_left(39).to_le_bytes(),
            "lane 3 must be rotate_left(head, 39)");

        // Injectivity of the widen over `u64`: the head lane IS `to_le_bytes`
        // (a bijection), so distinct keys ⟺ distinct heads. Re-deriving the
        // full key from just the head reproduces it exactly.
        let mut rebuilt = [0u8; 32];
        for (i, lane) in rebuilt.chunks_mut(8).enumerate() {
            lane.copy_from_slice(&head.rotate_left(i as u32 * 13).to_le_bytes());
        }
        prop_assert_eq!(rebuilt, out,
            "the whole key is recoverable from its first 8 bytes (64-bit entropy)");
    }
}

/// Structural documentation pin: the head lane (`out[0..8]`) IS the raw
/// `DefaultHasher` `u64` for the `Bytes` arm — i.e. the effective entropy is
/// exactly the `DefaultHasher` output, not a re-hash of it. This white-box
/// cross-check recomputes the spec-quoted recipe (`0u8` discriminant + the byte
/// slice) so any change to WHERE the `u64` lands in the key reddens it. The
/// determinism / no-panic / cross-variant witnesses above are the primary
/// band-aid-immune observables; this one documents the entropy SOURCE.
#[test]
fn head_lane_is_the_defaulthasher_u64_for_bytes() {
    let data: &[u8] = b"openapp-content-hash-entropy-documentation-probe";
    let out = bytes_source(data).content_hash();

    let mut h = DefaultHasher::new();
    0u8.hash(&mut h); // the Bytes discriminant, mixed first
    data.hash(&mut h); // <[u8] as Hash> — the same impl the production arm uses
    let v = h.finish();

    assert_eq!(
        &out[0..8],
        &v.to_le_bytes(),
        "the first key lane must be the raw DefaultHasher u64 (the 64-bit \
         effective entropy) in little-endian"
    );
}

// ---------------------------------------------------------------------------
// 4. CROSS-VARIANT DISCRIMINATION — mixed discriminant prevents collisions.
// ---------------------------------------------------------------------------

/// A `Bytes` and a `Path` carrying byte-for-byte IDENTICAL inner content still
/// hash to different keys, because the discriminant (0 vs 1) is mixed first —
/// the property that lets one cache hold all four source kinds without a key
/// clash. `Url` is distinct from both as well.
#[test]
fn distinct_variants_with_equal_inner_bytes_do_not_collide() {
    let shared = "shared-identity-bytes";

    let as_bytes = bytes_source(shared.as_bytes()).content_hash();
    let as_path = ImageSource::Path(PathBuf::from(shared)).content_hash();
    let as_url = ImageSource::url(&format!("https://host.invalid/{shared}"))
        .expect("valid url")
        .content_hash();

    assert_ne!(
        as_bytes, as_path,
        "Bytes vs Path over the SAME inner bytes must not collide (discriminant \
         is mixed before the content)"
    );
    assert_ne!(as_bytes, as_url, "Bytes vs Url must not collide");
    assert_ne!(as_path, as_url, "Path vs Url must not collide");
}

/// Different content WITHIN a variant produces different keys (the cache-key
/// must actually discriminate distinct sources). Fixed, hand-verified-distinct
/// inputs — never a fuzzed distinctness claim (that would invite a rare 64-bit
/// hash collision to flake the suite).
#[test]
fn different_content_yields_different_keys() {
    assert_ne!(
        bytes_source(b"alpha").content_hash(),
        bytes_source(b"beta").content_hash(),
        "distinct Bytes content must hash to distinct keys"
    );
    assert_ne!(
        ImageSource::Path(PathBuf::from("/a/one.png")).content_hash(),
        ImageSource::Path(PathBuf::from("/a/two.png")).content_hash(),
        "distinct Path content must hash to distinct keys"
    );
    assert_ne!(
        ImageSource::url("https://host.invalid/one")
            .unwrap()
            .content_hash(),
        ImageSource::url("https://host.invalid/two")
            .unwrap()
            .content_hash(),
        "distinct Url content must hash to distinct keys"
    );
}
