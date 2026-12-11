//! BEHAVIORAL witness — the per-[`openapp_paint::Icon`] raster cache is a
//! **bounded LRU**, not an unbounded map.
//!
//! `Icon` rasterizes its retained vector on demand per `(size, scale_factor,
//! tint)` and memoises the result. The memo is keyed on the device size, so a
//! single icon rasterized at a *stream* of distinct sizes — exactly what a live
//! drag-resize or a width / scale animation produces, one repaint per
//! intermediate size — mints a fresh full-device-sized raster per key. Before
//! the fix the cache was a `std::collections::HashMap` with no capacity and no
//! eviction (the only removal was `tint()`'s `clear()`), so that stream of
//! sizes accumulated forever: a per-`Icon` memory leak. The fix converts the
//! cache to a bounded `lru::LruCache` ([`RASTER_CACHE_CAPACITY`]), matching the
//! bounded-LRU discipline the sibling `ImageCache` / `PaintCache` already
//! enforce.
//!
//! # Why this is band-aid-immune
//!
//! Both observables read the REAL production cache through the REAL cached
//! rasterize path:
//!   * [`Icon::raster_cache_len_for_test`] reports the live entry count;
//!   * [`Icon::raster_cache_contains_for_test`] reports residency via an
//!     immutable `iter()` (no LRU promotion).
//! A stub that "returns a small number" cannot satisfy assertion (B): the
//! MOST-RECENT size must actually be resident AND an early size must actually
//! be gone — observed by re-deriving the production cache key. Both probes use
//! only `len()` / `iter()`, which exist on both the pre-fix `HashMap` and the
//! post-fix `LruCache`, so they cannot themselves mask a regression.
//!
//! # AP#18 revert-replay (the bound is load-bearing — verified by a scratch
//! revert + rerun before commit, then restored)
//!
//!   Revert the cache field type `lru::LruCache` → `std::collections::HashMap`
//!   (and its constructor + the `put` insert back to `insert`) — the probes
//!   still compile (they use `len()` / `iter()`), but the map is unbounded
//!   again:
//!     (A) `cache_is_bounded_under_many_distinct_size_rasters` re-REDs — the
//!         entry count equals the number of distinct sizes rasterized
//!         (`N`, far above the bound) instead of staying ≤ the capacity.
//!     (B) `lru_retains_hot_size_and_evicts_cold` re-REDs — nothing is ever
//!         evicted, so the long-cold first size is still resident.
//!
//! GREEN ⇔ the cache stays bounded under a stream of distinct sizes AND keeps
//! the hot (most-recent) size while shedding the cold (oldest) one.
//!
//! # Registry
//!
//! Sibling of `tests/behav_p61_icon_resource_raster.rs` (card p61-11). Runs
//! with `--features __test-support` (which pins `skia` and exposes the
//! `*_for_test` cache probes).

#![forbid(unsafe_code)]

use openapp_paint::Icon;

/// A single solid-green filled rectangle covering most of a 100×100 viewBox —
/// known renderable geometry so every `rasterize` call produces a real cached
/// raster (an empty SVG would be rejected at construction).
const GREEN_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="10" y="10" width="80" height="80" fill="#00C800"/>
</svg>"##;

/// Number of distinct device sizes to rasterize — chosen far above any
/// reasonable per-icon cache capacity so an unbounded map is unmistakable
/// (its entry count would equal this value).
const N_DISTINCT_SIZES: usize = 256;

/// A soft ceiling on the bounded cache's entry count. Comfortably above the
/// production `RASTER_CACHE_CAPACITY` (32) so a future capacity tweak has
/// head-room, yet far below `N_DISTINCT_SIZES` (256) so an unbounded cache
/// cannot slip under it.
const BOUND_CEILING: usize = 64;

/// Rasterize `Icon` at `N_DISTINCT_SIZES` distinct logical widths (each maps to
/// a distinct device width at scale 1.0), returning the icon so the caller can
/// inspect the cache. Heights/scale are fixed; only the width varies so each
/// call mints a distinct `(device_w, device_h, scale, tint)` key.
fn rasterize_distinct_sizes() -> Icon {
    let icon = Icon::template(GREEN_RECT_SVG).expect("known-good SVG parses");
    for i in 1..=N_DISTINCT_SIZES {
        // width = 16 + i → device_w = ceil((16 + i) * 1.0) = 16 + i, all distinct.
        let width = (16 + i) as f32;
        let out = icon.rasterize_to_rgba_for_test(width, 16.0, 1.0);
        assert!(
            out.is_some(),
            "rasterize must succeed for width {width} (else the cache never \
             populates and the bound assertion is vacuous)"
        );
    }
    icon
}

/// (A) The raster cache stays BOUNDED under a stream of distinct-size rasters.
///
/// The anti-leak assertion: an unbounded map reports one entry per distinct
/// size (`N_DISTINCT_SIZES`); the bounded LRU caps the count.
#[test]
fn cache_is_bounded_under_many_distinct_size_rasters() {
    let icon = rasterize_distinct_sizes();
    let len = icon.raster_cache_len_for_test();

    assert!(
        len < N_DISTINCT_SIZES,
        "Icon raster cache is UNBOUNDED: {len} entries after {N_DISTINCT_SIZES} \
         distinct-size rasters — a per-Icon memory leak under drag-resize / \
         scale animation (every intermediate size retained forever)"
    );
    assert!(
        len <= BOUND_CEILING,
        "Icon raster cache exceeded its expected bound: {len} entries \
         (ceiling {BOUND_CEILING}); the LRU is not capping growth"
    );
}

/// (B) The cache behaves as a real LRU: the HOT (most-recent) size is retained
/// and a COLD (oldest, long-evicted) size is gone.
///
/// Distinguishes a proper LRU from a degenerate bound (e.g. "clear when full"
/// or "reject new entries when full"), both of which would also keep the count
/// small but serve the wrong rasters.
#[test]
fn lru_retains_hot_size_and_evicts_cold() {
    let icon = rasterize_distinct_sizes();

    // The last size rasterized is the most-recently-used → must be resident.
    let hot_width = (16 + N_DISTINCT_SIZES) as f32;
    assert!(
        icon.raster_cache_contains_for_test(hot_width, 16.0, 1.0),
        "the most-recently-rasterized size (width {hot_width}) must stay \
         resident in the LRU"
    );

    // The first size rasterized is long past the LRU tail → must be evicted.
    let cold_width = 17.0; // i == 1 → width 17
    assert!(
        !icon.raster_cache_contains_for_test(cold_width, 16.0, 1.0),
        "the oldest size (width {cold_width}) must have been evicted once the \
         bound was exceeded — an unbounded cache would still hold it"
    );
}
