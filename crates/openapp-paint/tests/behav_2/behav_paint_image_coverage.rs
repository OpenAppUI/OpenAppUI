//! Behavioral coverage for the image-source / image / image-cache cluster
//! (Wave 3 of the openapp-paint airtight campaign).
//!
//! These tests close the lowest-coverage gaps the hunt surfaced:
//!
//!   * `ImageSource::Path` DECODE SUCCESS — only the missing-file `Io`
//!     error arm was pinned before; here we write a real PNG to disk,
//!     point a `Path` source at it, and assert `decode()` yields a
//!     decoded `Image` (the `std::fs::read` → `from_encoded_bytes`
//!     success branch).
//!   * `ImageDecodeError` `Display` + `Error::source()` for every arm.
//!   * `Image::from_encoded_bytes(&[])` → `Err(Decode)` (no panic);
//!     `Image::error_placeholder()` is NOT decoded; `Image::from_skia_image`
//!     IS decoded.
//!   * `ImageSource::Image` variant: `decode()` succeeds AND `content_hash`
//!     identity (same handle → equal, different handles → differ).
//!   * `ImageCache` LRU **promotion-on-hit** (kills a non-promoting-`get`
//!     mutation), the `new(0)` panic, and the `Debug` impl surfacing
//!     len/capacity/hits/misses.
//!
//! Requires `--features __test-support` (pulls in `skia`) because real
//! `skia_safe::Image` construction needs the raster backend.

use std::sync::Arc;

use openapp_paint::{Image, ImageCache, ImageDecodeError, ImageHash, ImageSource};

/// Encode a tiny opaque-red `w`×`h` raster as a real PNG byte buffer via
/// Skia's own encoder. Using Skia (rather than a hand-rolled PNG literal)
/// guarantees `skia_safe::Image::from_encoded` round-trips it, so the
/// decode-SUCCESS assertions are exercising the genuine codec path.
fn encode_test_png(w: i32, h: i32) -> Vec<u8> {
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 200, 30, 30));
    let snap = surface.image_snapshot();
    let data = snap
        .encode(
            None::<&mut skia_safe::gpu::DirectContext>,
            skia_safe::EncodedImageFormat::PNG,
            None,
        )
        .expect("PNG encode");
    data.as_bytes().to_vec()
}

/// Decode the test PNG into a real `skia_safe::Image` handle.
fn decode_test_image(w: i32, h: i32) -> skia_safe::Image {
    let bytes = encode_test_png(w, h);
    let data = skia_safe::Data::new_copy(&bytes);
    skia_safe::Image::from_encoded(data).expect("from_encoded")
}

// --------------------------------------------------------------------------
// ImageSource::Path — decode SUCCESS (the fs::read → from_encoded_bytes arm)
// --------------------------------------------------------------------------

#[test]
fn image_source_path_decode_success_reads_and_decodes() {
    let bytes = encode_test_png(4, 3);

    // A unique path under the one dump policy (U5-15 S1: a PNG file a test
    // writes lands in `OPENAPP_DUMP_DIR/paint`).
    let mut dir = openapp_env::dump_dir("paint");
    std::fs::create_dir_all(&dir).expect("create the dump dir");
    dir.push(format!(
        "openapp_paint_img_cov_{}_{}.png",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&dir, &bytes).expect("write temp PNG");

    let src = ImageSource::Path(dir.clone());
    let decoded = src
        .decode()
        .expect("Path decode should succeed for a valid PNG");
    assert!(
        decoded.is_decoded(),
        "Path → fs::read → from_encoded_bytes must yield a decoded Skia backing"
    );

    let _ = std::fs::remove_file(&dir);
}

#[test]
fn image_source_path_decode_missing_file_is_io_error() {
    let mut dir = std::env::temp_dir();
    dir.push(format!(
        "openapp_paint_img_cov_missing_{}.png",
        std::process::id()
    ));
    // Ensure it does NOT exist.
    let _ = std::fs::remove_file(&dir);

    let src = ImageSource::Path(dir);
    match src.decode() {
        Err(ImageDecodeError::Io(e)) => {
            assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
        }
        other => panic!("expected Io(NotFound) for a missing path, got {other:?}"),
    }
}

// --------------------------------------------------------------------------
// ImageDecodeError — Display arms + Error::source()
// --------------------------------------------------------------------------

#[test]
fn image_decode_error_display_arms_are_distinct_and_descriptive() {
    use std::error::Error as _;

    let io = ImageDecodeError::Io(std::io::Error::new(std::io::ErrorKind::NotFound, "gone"));
    let decode = ImageDecodeError::Decode("bad header".into());
    let unsupported = ImageDecodeError::UnsupportedFormat("avif".into());
    let pending = ImageDecodeError::PendingAsync;

    let io_s = io.to_string();
    let decode_s = decode.to_string();
    let unsupported_s = unsupported.to_string();
    let pending_s = pending.to_string();

    assert!(io_s.contains("I/O") && io_s.contains("gone"), "{io_s}");
    assert!(
        decode_s.contains("decode failure") && decode_s.contains("bad header"),
        "{decode_s}"
    );
    assert!(
        unsupported_s.contains("unsupported") && unsupported_s.contains("avif"),
        "{unsupported_s}"
    );
    // Re-derived (phase7.4 C6, R5): the Display names the async URL image
    // loader path, not the retired "Phase 5" framing.
    assert!(
        pending_s.contains("asynchronously") && pending_s.contains("URL image loader"),
        "{pending_s}"
    );

    // All four Display outputs are distinct.
    let all = [&io_s, &decode_s, &unsupported_s, &pending_s];
    for i in 0..all.len() {
        for j in (i + 1)..all.len() {
            assert_ne!(all[i], all[j], "Display arms must differ ({i} vs {j})");
        }
    }

    // source(): Some for Io (the wrapped std::io::Error), None for the rest.
    assert!(
        io.source().is_some(),
        "Io must expose the wrapped std::io::Error as its source"
    );
    let io_src = io.source().unwrap().to_string();
    assert!(io_src.contains("gone"), "wrapped source = {io_src}");
    assert!(decode.source().is_none(), "Decode has no inner source");
    assert!(
        unsupported.source().is_none(),
        "UnsupportedFormat has no inner source"
    );
    assert!(
        pending.source().is_none(),
        "PendingAsync has no inner source"
    );
}

// --------------------------------------------------------------------------
// Image — constructors + is_decoded() observability
// --------------------------------------------------------------------------

#[test]
fn image_from_empty_bytes_is_decode_err_not_panic() {
    match Image::from_encoded_bytes(&[]) {
        Err(ImageDecodeError::Decode(msg)) => {
            // The diagnostic string reports the (zero) input length.
            assert!(msg.contains("0 bytes"), "empty-input message = {msg}");
        }
        other => panic!("expected Err(Decode) for empty input, got {other:?}"),
    }
}

#[test]
fn image_from_garbage_bytes_is_decode_err() {
    // Readable-but-not-an-image bytes funnel through Decode (Skia returns None).
    let garbage = [0xDEu8, 0xAD, 0xBE, 0xEF, 0x00, 0x11, 0x22, 0x33];
    match Image::from_encoded_bytes(&garbage) {
        Err(ImageDecodeError::Decode(_)) => {}
        other => panic!("expected Err(Decode) for garbage input, got {other:?}"),
    }
}

#[test]
fn image_error_placeholder_is_not_decoded_and_from_skia_image_is() {
    let placeholder = Image::error_placeholder();
    assert!(
        !placeholder.is_decoded(),
        "error_placeholder must have no Skia backing"
    );

    let empty = Image::new_empty();
    assert!(!empty.is_decoded(), "new_empty must have no Skia backing");

    let real = Image::from_skia_image(decode_test_image(2, 2));
    assert!(
        real.is_decoded(),
        "from_skia_image must report a decoded backing"
    );

    // from_encoded_bytes on a valid PNG is likewise decoded.
    let from_bytes = Image::from_encoded_bytes(&encode_test_png(2, 2)).expect("decode ok");
    assert!(from_bytes.is_decoded());
}

// --------------------------------------------------------------------------
// ImageSource::Image variant — decode + content_hash identity
// --------------------------------------------------------------------------

#[test]
fn image_source_image_variant_decodes_and_hashes_by_handle() {
    let handle = decode_test_image(5, 5);

    // decode() of the pre-decoded Image variant yields a decoded Image.
    let src = ImageSource::Image(Image::from_skia_image(handle.clone()));
    let decoded = src.decode().expect("Image variant decode is infallible");
    assert!(
        decoded.is_decoded(),
        "Image variant → from_skia_image is decoded"
    );

    // SAME handle (cloned RCHandle, same unique_id) → EQUAL content hashes.
    let a = ImageSource::Image(Image::from_skia_image(handle.clone()));
    let b = ImageSource::Image(Image::from_skia_image(handle.clone()));
    assert_eq!(
        a.content_hash(),
        b.content_hash(),
        "two ImageSource::Image over the same Skia handle must hash equal"
    );

    // A DIFFERENT, independently-decoded handle → DIFFERENT content hash
    // (distinct unique_id).
    let other_handle = decode_test_image(5, 5);
    let c = ImageSource::Image(Image::from_skia_image(other_handle));
    assert_ne!(
        a.content_hash(),
        c.content_hash(),
        "distinct Skia handles must hash distinctly (unique_id keyed)"
    );
}

#[test]
fn image_source_bytes_content_hash_is_content_keyed() {
    let same1 = ImageSource::Bytes(Arc::from(&[1u8, 2, 3, 4][..]));
    let same2 = ImageSource::Bytes(Arc::from(&[1u8, 2, 3, 4][..]));
    let diff = ImageSource::Bytes(Arc::from(&[9u8, 9, 9, 9][..]));
    assert_eq!(
        same1.content_hash(),
        same2.content_hash(),
        "identical bytes → identical content hash"
    );
    assert_ne!(
        same1.content_hash(),
        diff.content_hash(),
        "differing bytes → differing content hash"
    );

    // Variant discriminant participates: Bytes vs Path of the "same"
    // payload must not collide.
    let path = ImageSource::Path(std::path::PathBuf::from("1234"));
    assert_ne!(
        same1.content_hash(),
        path.content_hash(),
        "the variant discriminant must disambiguate hashes across variants"
    );
}

// --------------------------------------------------------------------------
// ImageCache — LRU promotion-on-hit, new(0) panic, Debug surface
// --------------------------------------------------------------------------

fn hash(n: u8) -> ImageHash {
    ImageHash::from_source(&ImageSource::Bytes(Arc::from(&[n][..])))
}

#[test]
fn image_cache_hit_promotes_entry_so_a_different_one_is_evicted() {
    // Capacity 2. Insert a, then b. `a` is now the LRU.
    let mut cache = ImageCache::new(8);
    let a = hash(0);
    let b = hash(1);
    let c = hash(2);

    cache
        .get_or_decode(a, || Image::from_encoded_bytes(&encode_test_png(1, 1)))
        .expect("insert a");
    cache
        .get_or_decode(b, || Image::from_encoded_bytes(&encode_test_png(1, 1)))
        .expect("insert b");

    // HIT `a` — this MUST promote `a` to most-recently-used. If the hit
    // arm fails to promote (the mutation this test kills), `a` stays LRU
    // and the wrong entry gets evicted below.
    cache
        .get_or_decode(a, || panic!("a must hit, not decode"))
        .expect("a hit");
    assert_eq!(cache.hit_count(), 1);

    // Insert `c`. With `a` promoted, `b` is now the LRU and must be the one
    // evicted; `a` must survive.
    cache
        .get_or_decode(c, || Image::from_encoded_bytes(&encode_test_png(1, 1)))
        .expect("insert c");
    assert_eq!(cache.len(), 2);

    // `a` survived → it HITS (decoder must not run).
    cache
        .get_or_decode(a, || panic!("a should still be cached after promotion"))
        .expect("a still present");
    assert_eq!(cache.hit_count(), 2, "a hit twice total");

    // `b` was evicted → it MISSES (decoder runs, miss counter ticks).
    let misses_before = cache.miss_count();
    cache
        .get_or_decode(b, || Image::from_encoded_bytes(&encode_test_png(1, 1)))
        .expect("b re-decoded");
    assert_eq!(
        cache.miss_count(),
        misses_before + 1,
        "b should have been the evicted (non-promoted) entry"
    );
}

#[test]
fn image_cache_new_zero_budget_retains_nothing() {
    let mut cache = ImageCache::new(0);
    cache
        .get_or_decode(hash(0), || {
            Image::from_encoded_bytes(&encode_test_png(1, 1))
        })
        .unwrap();
    assert!(cache.is_empty());
}

#[test]
fn image_cache_debug_surfaces_len_capacity_hits_misses() {
    let mut cache = ImageCache::new(8);
    let k = hash(7);

    // One miss (insert) + one hit.
    cache
        .get_or_decode(k, || Image::from_encoded_bytes(&encode_test_png(1, 1)))
        .expect("insert");
    cache
        .get_or_decode(k, || panic!("should hit"))
        .expect("hit");

    let dbg = format!("{cache:?}");
    assert!(dbg.contains("ImageCache"), "{dbg}");
    assert!(dbg.contains("len: 1"), "Debug must surface len: {dbg}");
    assert!(
        dbg.contains("budget_bytes: 8"),
        "Debug must surface capacity: {dbg}"
    );
    assert!(dbg.contains("hits: 1"), "Debug must surface hits: {dbg}");
    assert!(
        dbg.contains("misses: 1"),
        "Debug must surface misses: {dbg}"
    );
}
