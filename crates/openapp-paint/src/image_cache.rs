//! LRU cache of decoded images keyed on the source content hash.
//!
//! The cache follows the
//! [`crate::cache::PaintCache`] precedent at `crate::cache`.
//!
//! ## Architectural placement
//!
//! The design:
//! "ImageCache — LRU cache of decoded `skia_safe::Image`
//! objects keyed on image hash. Used by `Image` widget." and "All four
//! caches are thread-local because `skia_safe::Canvas` is not `Send`."
//! The cache is owned by [`crate::WindowPainterState`] (per-window, NOT
//! global) mirroring [`crate::PaintCacheConfig`]'s per-Painter scope
//! (per-window).
//!
//! The production caller seam is [`crate::Painter::draw_image_cached`];
//! the
//! [`crate::test_support::painter_has_draw_image_cached`] accessor
//! reports `true` once that wiring has run.
//!
//! ## Hit/miss observability
//!
//! `pub(crate)` `hits` / `misses` counters feed the
//! [`Self::hit_count`] / [`Self::miss_count`] readback surfaces.
//! Consumed by `crates/openapp-paint/tests/misc_2/image_cache_lru_eviction.rs`
//! to verify monotonic counter behavior + LRU
//! eviction at capacity. `Painter::draw_image_cached` increments these
//! counters on every consultation.

use crate::image::Image;
use crate::image_source::ImageDecodeError;

/// Default decoded-image budget per window: 256 MiB.
pub const DEFAULT_IMAGE_CACHE_BUDGET_BYTES: usize = 256 * 1024 * 1024;
/// Maximum app-selected decoded-image budget per window: 1024 MiB.
pub const MAX_IMAGE_CACHE_BUDGET_BYTES: usize = 1024 * 1024 * 1024;
static APP_IMAGE_BUDGET: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(DEFAULT_IMAGE_CACHE_BUDGET_BYTES);

/// Set the app's budget for subsequently constructed window image caches.
/// Zero retains nothing. Values above 1024 MiB clamp to that maximum; returns
/// the effective byte budget. Existing windows keep their construction budget.
pub fn set_image_cache_budget_bytes(bytes: usize) -> usize {
    let effective = bytes.min(MAX_IMAGE_CACHE_BUDGET_BYTES);
    APP_IMAGE_BUDGET.store(effective, std::sync::atomic::Ordering::Relaxed);
    effective
}

/// Opaque content hash for an [`crate::ImageSource`].
///
/// Built via [`crate::ImageSource::content_hash`] (the canonical
/// derivation site). 32 bytes wide; the inner representation is
/// implementation-defined — downstream code cannot construct an
/// `ImageHash` directly. The hash function is `std::hash::DefaultHasher`
/// and its toolchain-version
/// caveat is documented on [`crate::ImageSource::content_hash`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageHash(pub(crate) [u8; 32]);

impl ImageHash {
    /// Construct an [`ImageHash`] from a source.
    ///
    /// Delegates to [`crate::ImageSource::content_hash`]; bundled here as
    /// a convenience entry point for production callers that hold an
    /// `ImageSource` reference (the Image widget paint body is the
    /// canonical consumer).
    pub fn from_source(src: &crate::ImageSource) -> Self {
        Self(src.content_hash())
    }
}

/// Per-window LRU of decoded images.
///
/// Owned by `WindowPainterState` (the `skia` feature; per-window scope, NOT
/// global). Shared weighted storage preserves LRU eviction and weighs each
/// decoded handle by width × height × 4 bytes. The app's selected budget is
/// captured at construction, so existing windows retain their current budget.
///
/// `!Send + !Sync` by construction (the entry `Image` value carries an
/// `Option<skia_safe::Image>` under the `skia` feature; `skia_safe`
/// handles are not Send), matching the single-threaded render model
/// and the thread-local cache rule.
pub struct ImageCache {
    /// Bounded LRU body. Capacity is set at construction time and stays
    /// constant for the cache's lifetime. The value type is [`Image`]
    /// (the painter-facing decoded handle).
    decoded: crate::cache::SoftCache<ImageHash, Image>,
    /// Cumulative cache-hit counter. Surfaced via [`Self::hit_count`];
    /// monotonically increases on every cache consultation that finds
    /// the requested key.
    pub(crate) hits: u64,
    /// Cumulative cache-miss counter. Surfaced via [`Self::miss_count`];
    /// monotonically increases on every cache consultation that does
    /// NOT find the requested key (the decoder closure ran).
    pub(crate) misses: u64,
}

impl ImageCache {
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn peek_for_test(&self, key: ImageHash) -> Option<Image> {
        self.decoded.peek(&key).cloned()
    }

    /// Construct an LRU bounded by width × height × 4 decoded pixel bytes.
    /// Zero retains nothing; budgets above 1024 MiB clamp to that maximum.
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            decoded: crate::cache::SoftCache::weighted(
                budget_bytes.min(MAX_IMAGE_CACHE_BUDGET_BYTES),
                |image| {
                    (image.width() as usize)
                        .saturating_mul(image.height() as usize)
                        .saturating_mul(4)
                },
            ),
            hits: 0,
            misses: 0,
        }
    }
    /// Retention budget in decoded RGBA bytes.
    pub fn budget_bytes(&self) -> usize {
        self.decoded.capacity()
    }
    /// Retained decoded RGBA bytes.
    pub fn held_bytes(&self) -> usize {
        self.decoded.held()
    }

    /// Return the current number of retained images.
    pub fn len(&self) -> usize {
        self.decoded.len()
    }

    /// Return `true` iff the cache currently holds zero entries.
    ///
    /// Sibling of [`Self::len`] per the `len-without-is-empty` clippy
    /// convention.
    pub fn is_empty(&self) -> bool {
        self.decoded.is_empty()
    }

    /// Cumulative cache-hit counter. Monotonically increases.
    ///
    /// Surfaced for the `tests/image_cache_lru_eviction.rs` ship-gate;
    /// production callers can
    /// sample this to compute steady-state hit ratios.
    pub fn hit_count(&self) -> u64 {
        self.hits
    }

    /// Cumulative cache-miss counter. Monotonically increases.
    pub fn miss_count(&self) -> u64 {
        self.misses
    }

    /// Look up an image by hash; on miss, invoke `decoder` and insert.
    ///
    /// The cache-or-decode entry point per `docs/CRATES.md:775`. The
    /// production paint path consults this via
    /// [`crate::Painter::draw_image_cached`] before falling through to
    /// decode-and-insert. On hit, increments the hit counter
    /// (readable via [`Self::hit_count`]) and returns the cached entry;
    /// on miss, increments the miss counter
    /// (readable via [`Self::miss_count`]), invokes `decoder`, and
    /// either inserts-and-returns the decoded entry or propagates the
    /// decode error verbatim.
    ///
    /// Returns a cheap cloned handle, allowing an overweight or zero-budget
    /// decode to be used for this draw without retaining it in the cache.
    pub fn get_or_decode<F>(
        &mut self,
        key: ImageHash,
        decoder: F,
    ) -> Result<Image, ImageDecodeError>
    where
        F: FnOnce() -> Result<Image, ImageDecodeError>,
    {
        if let Some(image) = self.decoded.get(&key) {
            self.hits = self.hits.saturating_add(1);
            return Ok(image.clone());
        }
        self.misses = self.misses.saturating_add(1);
        let image = decoder()?;
        self.decoded.insert(key, image.clone());
        Ok(image)
    }
}

impl Default for ImageCache {
    fn default() -> Self {
        Self::new(APP_IMAGE_BUDGET.load(std::sync::atomic::Ordering::Relaxed))
    }
}

impl std::fmt::Debug for ImageCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageCache")
            .field("len", &self.decoded.len())
            .field("budget_bytes", &self.decoded.capacity())
            .field("hits", &self.hits)
            .field("misses", &self.misses)
            .finish()
    }
}

#[cfg(all(test, feature = "skia"))]
mod tests {
    use super::*;

    /// Construct an ImageCache that holds at most 2 entries; verifies
    /// LRU eviction order. Insert keys [a, b, c]; the cache must drop
    /// `a` (the LRU at insert-c time) and retain `b` + `c`.
    #[test]
    fn image_cache_lru_evicts_least_recently_used() {
        let mut cache = ImageCache::new(8);
        let a = ImageHash([0u8; 32]);
        let b = ImageHash([1u8; 32]);
        let c = ImageHash([2u8; 32]);
        let _ =
            cache
                .get_or_decode(a, || {
                    Ok(
                        Image::from_encoded_bytes(
                            &crate::test_support::fixtures::sample_png_bytes(1, 1, [0, 0, 0, 255]),
                        )
                        .unwrap(),
                    )
                })
                .expect("decode ok");
        let _ =
            cache
                .get_or_decode(b, || {
                    Ok(
                        Image::from_encoded_bytes(
                            &crate::test_support::fixtures::sample_png_bytes(1, 1, [0, 0, 0, 255]),
                        )
                        .unwrap(),
                    )
                })
                .expect("decode ok");
        let _ =
            cache
                .get_or_decode(c, || {
                    Ok(
                        Image::from_encoded_bytes(
                            &crate::test_support::fixtures::sample_png_bytes(1, 1, [0, 0, 0, 255]),
                        )
                        .unwrap(),
                    )
                })
                .expect("decode ok");
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.miss_count(), 3);
        assert_eq!(cache.hit_count(), 0);
        // Hit b and c — `a` is gone, decoder runs again for it.
        let _ = cache
            .get_or_decode(b, || panic!("b should hit"))
            .expect("b hit");
        let _ = cache
            .get_or_decode(c, || panic!("c should hit"))
            .expect("c hit");
        assert_eq!(cache.hit_count(), 2);
    }
}
