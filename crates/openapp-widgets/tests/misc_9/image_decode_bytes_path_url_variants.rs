//! P4.5 § Sub-deliverable G — Image decode honors `Bytes` / `Path` /
//! `Url-placeholder` / `Image` variants.
//!
//! Per the card spec § Sub-deliverable A, [`ImageSource::decode`]
//! routes through the per-variant decode helper:
//! - `Bytes(b)` → `Image::from_encoded_bytes(b)`
//! - `Path(p)` → `std::fs::read(p)` + the Bytes decode path
//! - `Url(u)` → `ImageDecodeError::PendingAsync` + one-shot warn (a direct,
//!   synchronous decode of a network source; widgets load `Url` sources
//!   asynchronously via the openapp-widgets URL image loader — re-derived for
//!   phase7.4 C6, R5)
//! - `Image(i)` → zero-cost wrap
//!
//! This test exercises each variant.

use std::path::PathBuf;
use std::sync::Arc;

use openapp_paint::{ImageDecodeError, ImageSource};

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=image-source-variant-decode-routing
#[test]
fn bytes_variant_routes_to_skia_decode_and_fails_on_invalid_bytes() {
    // Arbitrary non-PNG/non-JPEG bytes — skia decode returns None.
    let bytes: Arc<[u8]> = Arc::from(&[0u8, 1, 2, 3, 4][..]);
    let src = ImageSource::Bytes(bytes);
    match src.decode() {
        Ok(_) => panic!("expected Decode error for non-image bytes"),
        Err(ImageDecodeError::Decode(_)) => {}
        Err(other) => panic!("expected ImageDecodeError::Decode, got {:?}", other),
    }
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=image-source-variant-decode-routing
#[test]
fn path_variant_routes_through_fs_read_and_returns_io_on_missing_file() {
    let src = ImageSource::Path(PathBuf::from(
        "/nonexistent/path/that/cannot/exist/p4_5_test.png",
    ));
    match src.decode() {
        Ok(_) => panic!("expected Io error for nonexistent file"),
        Err(ImageDecodeError::Io(_)) => {}
        Err(other) => panic!("expected ImageDecodeError::Io, got {:?}", other),
    }
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=image-source-variant-decode-routing
#[test]
fn url_variant_direct_decode_returns_pending_async() {
    let url = url::Url::parse("https://example.com/avatar.png").expect("valid url");
    let src = ImageSource::Url(url);
    match src.decode() {
        Ok(_) => panic!("a synchronous decode() on a Url cannot fetch it; expected PendingAsync"),
        Err(ImageDecodeError::PendingAsync) => {}
        Err(other) => panic!("expected ImageDecodeError::PendingAsync, got {:?}", other),
    }
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=image-source-variant-decode-routing
#[test]
fn content_hash_is_stable_across_calls() {
    let bytes: Arc<[u8]> = Arc::from(&[1u8, 2, 3, 4, 5][..]);
    let src1 = ImageSource::Bytes(bytes.clone());
    let src2 = ImageSource::Bytes(bytes);
    assert_eq!(src1.content_hash(), src2.content_hash());
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=image-source-variant-decode-routing
#[test]
fn content_hash_differs_across_variants_with_same_inner_text() {
    // A Path("foo") and a Url("foo") must hash differently because
    // their semantic identities differ — the discriminant byte
    // participates in the hash.
    let p = ImageSource::Path(PathBuf::from("foo"));
    let u = ImageSource::Url(url::Url::parse("https://foo/").expect("valid url"));
    assert_ne!(p.content_hash(), u.content_hash());
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=image-source-content-hash-path-string-keyed
// ARCHITECTURE.md §3.2 L299 + image_source.rs:207-209: "Path hashes the
// path STRING (NOT the file contents — the path IS the identity)". The
// existing tests never read a real file, so a regression to content-key
// the Path (std::fs::read) would pass them. This pins the path-string
// keying: the SAME path string with DIFFERENT file contents between two
// calls must yield the SAME hash; two DIFFERENT path strings must differ.
#[test]
fn path_hash_is_path_string_not_file_contents() {
    // Unique path string for this test process to avoid clobbering by
    // parallel tests.
    let mut p = std::env::temp_dir();
    p.push(format!(
        "openapp_p4_5_path_hash_{}_{:?}.png",
        std::process::id(),
        std::thread::current().id()
    ));

    // (i) Same path STRING, different file CONTENTS → unchanged hash.
    std::fs::write(&p, b"AAAA").expect("write file contents A");
    let h1 = ImageSource::Path(p.clone()).content_hash();
    std::fs::write(&p, b"BBBBBBBBBBBB").expect("write file contents B");
    let h2 = ImageSource::Path(p.clone()).content_hash();
    let _ = std::fs::remove_file(&p);
    assert_eq!(
        h1, h2,
        "Path hashes the path STRING, not file contents — changing the \
         file's bytes must NOT change the content_hash (FAILS if Path \
         switches to std::fs::read keying)"
    );

    // (ii) Two DIFFERENT path strings → different hash.
    let a = ImageSource::Path(PathBuf::from("/some/path/a.png")).content_hash();
    let b = ImageSource::Path(PathBuf::from("/some/path/b.png")).content_hash();
    assert_ne!(
        a, b,
        "distinct path strings must hash differently — the path IS the identity"
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=image-source-content-hash-full-buffer-packing
// image_source.rs:240-244: the single u64 DefaultHasher output is packed
// across all 32 bytes via per-chunk rotate_left(i*13) so the full key
// buffer stays distinguishing. The existing tests only decide on bytes
// 0..8 (same→same, Path≠Url), so zero-filling bytes 8..32 would pass
// them. This pins the upper-24-byte packing: a non-trivial input must
// carry distinguishing information beyond byte 8.
#[test]
fn content_hash_packs_distinguishing_bytes_across_full_buffer() {
    let key = ImageSource::Bytes(Arc::from(&[7u8, 7, 7][..])).content_hash();
    assert!(
        key[8..].iter().any(|&x| x != 0),
        "content_hash must pack the rotated hash across the upper 24 bytes \
         (bytes 8..32 must not be zero-filled for a non-trivial input); got {:?}",
        key
    );
}
