//! **GAPS G73 — `ShadowCache` eviction is byte-bounded LRU + `None` builds
//! are not cached.**
//!
//! The per-window shadow cache retains a rasterized layer per distinct key.
//! A churn of ever-changing shadows (e.g. an animated `blur`) must not grow
//! the cache past its byte budget — it evicts the least recently used entries
//! until a new raster fits, so `bytes()` never exceeds `budget_bytes()` and a
//! raster touched since stays. And a builder that declines (`None` — a
//! degenerate geometry or an un-allocable offscreen) must NOT be negatively
//! cached: the caller falls back to a direct draw and the builder re-runs next
//! time.
//!
//! These are unit assertions on `ShadowCache::get_or_build` with a stub
//! builder (a plain counter + a minimal 1×1 `ShadowRaster`, 4 bytes),
//! independent of the Skia draw path — pinning the cache MECHANICS
//! (`GradientCache` sibling precedent `gradient_cache_behavioral_hit_miss.rs`).
//!
//! # Load-bearing mutations (AP#18)
//!
//! Drop the eviction loop and `churn_stays_bounded` goes RED (`bytes` grows to
//! the churn). Evict the most recently used entry instead and
//! `recently_used_entry_survives_churn` goes RED. Cache a `None` build (insert
//! a sentinel) and `none_build_is_not_cached` goes RED (the second call would
//! hit instead of re-invoking the builder).

#![forbid(unsafe_code)]

use openapp_geo::Point;
use openapp_paint::{Color, Shadow, ShadowCache, ShadowKey, ShadowRaster};
use skia_safe::{surfaces, ImageInfo};

/// A minimal valid `ShadowRaster` (1×1 transparent image) — the cache stores
/// it by handle; its pixels are irrelevant to the mechanics under test.
fn dummy_raster() -> ShadowRaster {
    let info = ImageInfo::new_n32_premul((1, 1), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc 1x1 raster");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0, 0, 0, 0));
    ShadowRaster::for_test(surface.image_snapshot(), 0.0, 0.0, 1.0, 1.0)
}

/// A distinct key per `i` (vary the blur so the geometry-free key differs).
fn key_for(i: usize) -> ShadowKey {
    let shadow = // distinct per i
    Shadow::new(Point::new (  0.0,  2.0 ), i as f32, Color::rgba(0, 0, 0, 0x80));
    // A trivial one-point "geometry" — the mechanics don't depend on it.
    ShadowKey::build(&shadow, 1.0, 1, [0.0f32, 0.0f32])
}

/// Bytes of one `dummy_raster` (1×1 N32).
const RASTER_BYTES: usize = 4;

#[test]
fn churn_stays_bounded() {
    let budget = 8 * RASTER_BYTES;
    let mut cache = ShadowCache::new(budget);
    assert_eq!(cache.budget_bytes(), budget);

    // Churn far more distinct keys than fit.
    for i in 0..200usize {
        let got = cache.get_or_build(key_for(i), || Some(dummy_raster()));
        assert!(got.is_some(), "a Some build must be returned");
        assert!(
            cache.bytes() <= budget,
            "cache grew past its budget: {} > {budget} bytes at i={i}",
            cache.bytes()
        );
        assert_eq!(
            cache.bytes(),
            cache.len() * RASTER_BYTES,
            "bytes track the retained entries"
        );
    }
    assert_eq!(
        cache.blur_build_count(),
        200,
        "every distinct key must have built (no false hit across the churn)"
    );
    assert_eq!(
        cache.len(),
        8,
        "a full budget holds exactly eight 4-byte rasters"
    );
}

#[test]
fn recently_used_entry_survives_churn() {
    let mut cache = ShadowCache::new(4 * RASTER_BYTES);
    let hot = key_for(1000);
    let mut hot_builds = 0u32;
    for i in 0..50usize {
        let _ = cache.get_or_build(hot.clone(), || {
            hot_builds += 1;
            Some(dummy_raster())
        });
        let _ = cache.get_or_build(key_for(i), || Some(dummy_raster()));
    }
    assert_eq!(
        hot_builds, 1,
        "the entry used every step must never be evicted"
    );
}

#[test]
fn raster_over_budget_is_drawn_but_not_retained() {
    let mut cache = ShadowCache::new(RASTER_BYTES - 1);
    let mut calls = 0u32;
    for _ in 0..2 {
        let got = cache.get_or_build(key_for(0), || {
            calls += 1;
            Some(dummy_raster())
        });
        assert!(
            got.is_some(),
            "an over-budget raster is still returned for this draw"
        );
    }
    assert_eq!((calls, cache.len(), cache.bytes()), (2, 0, 0));
}

#[test]
fn repeated_same_key_hits_and_builds_once() {
    let mut cache = ShadowCache::new(4);
    let key = key_for(0);
    let mut builder_calls = 0u32;
    for _ in 0..5 {
        let got = cache.get_or_build(key.clone(), || {
            builder_calls += 1;
            Some(dummy_raster())
        });
        assert!(got.is_some());
    }
    assert_eq!(
        builder_calls, 1,
        "the builder must run once across 5 lookups"
    );
    assert_eq!(cache.blur_build_count(), 1);
    assert_eq!(cache.hit_count(), 4);
    assert_eq!(cache.miss_count(), 1);
}

#[test]
fn none_build_is_not_cached() {
    let mut cache = ShadowCache::new(4);
    let key = key_for(0);

    let mut calls = 0u32;
    for _ in 0..3 {
        let got = cache.get_or_build(key.clone(), || {
            calls += 1;
            None // decline (degenerate geometry / no surface)
        });
        assert!(got.is_none(), "a declined build must return None");
    }
    // A None must NOT be negatively cached: the builder re-runs every call.
    assert_eq!(
        calls, 3,
        "None must not be cached — builder re-runs each call"
    );
    assert_eq!(
        cache.len(),
        0,
        "a declined build must not populate the cache"
    );
    assert_eq!(cache.blur_build_count(), 0, "a None build is not a blur");
    assert_eq!(cache.miss_count(), 3, "each declined lookup is a miss");
}
