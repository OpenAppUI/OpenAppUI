//! P4.5 § Sub-deliverable G — ImageCache LRU eviction + hit/miss
//! counter monotonicity.
//!
//! Asserts the contract: at capacity, the least-recently-inserted
//! entry is evicted on the next miss; the `hit_count` / `miss_count`
//! counters increase monotonically with each consultation; identical
//! cache keys hit-rather-than-miss on the second call.

use openapp_paint::{Image, ImageCache, ImageHash};

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=lru-eviction-bound
#[test]
fn lru_evicts_least_recently_used_at_capacity() {
    let mut cache = ImageCache::new(8);
    let a = ImageHash::from_source(&openapp_paint::ImageSource::Bytes(std::sync::Arc::from(
        &[0u8][..],
    )));
    let b = ImageHash::from_source(&openapp_paint::ImageSource::Bytes(std::sync::Arc::from(
        &[1u8][..],
    )));
    let c = ImageHash::from_source(&openapp_paint::ImageSource::Bytes(std::sync::Arc::from(
        &[2u8][..],
    )));
    let _ = cache.get_or_decode(a, || Ok(pixel())).expect("decode ok");
    let _ = cache.get_or_decode(b, || Ok(pixel())).expect("decode ok");
    // Inserting `c` evicts `a` (the LRU).
    let _ = cache.get_or_decode(c, || Ok(pixel())).expect("decode ok");
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.miss_count(), 3);
    assert_eq!(cache.hit_count(), 0);
    // Now `b` and `c` should hit; `a` should miss again.
    let _ = cache
        .get_or_decode(b, || panic!("b should hit, not miss"))
        .expect("b hit");
    let _ = cache
        .get_or_decode(c, || panic!("c should hit, not miss"))
        .expect("c hit");
    assert_eq!(cache.hit_count(), 2);
    let _ = cache.get_or_decode(a, || Ok(pixel())).expect("a miss");
    assert_eq!(cache.miss_count(), 4);
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=lru-eviction-bound
#[test]
fn counter_pair_is_monotonically_increasing() {
    let mut cache = ImageCache::new(16);
    let h = ImageHash::from_source(&openapp_paint::ImageSource::Bytes(std::sync::Arc::from(
        &[42u8][..],
    )));
    let mut prev_hits = 0u64;
    let mut prev_misses = 0u64;
    for _ in 0..10 {
        let _ = cache.get_or_decode(h, || Ok(pixel())).expect("decode ok");
        assert!(cache.hit_count() >= prev_hits);
        assert!(cache.miss_count() >= prev_misses);
        prev_hits = cache.hit_count();
        prev_misses = cache.miss_count();
    }
    // 1 miss (first insert) + 9 hits.
    assert_eq!(cache.miss_count(), 1);
    assert_eq!(cache.hit_count(), 9);
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=lru-eviction-bound
#[test]
fn capacity_constant_and_default_constant_present() {
    let cap = 64;
    let cache = ImageCache::new(cap);
    assert_eq!(cache.budget_bytes(), cap);
    assert_eq!(
        openapp_paint::DEFAULT_IMAGE_CACHE_BUDGET_BYTES,
        256 * 1024 * 1024
    );
    assert!(cache.is_empty());
    assert_eq!(cache.len(), 0);
}

fn pixel() -> Image {
    let mut surface = skia_safe::surfaces::raster_n32_premul((1, 1)).unwrap();
    surface.canvas().clear(skia_safe::Color::BLACK);
    let encoded = surface
        .image_snapshot()
        .encode(None, skia_safe::EncodedImageFormat::PNG, None)
        .unwrap();
    Image::from_encoded_bytes(encoded.as_bytes()).unwrap()
}
