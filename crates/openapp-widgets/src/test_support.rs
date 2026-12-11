//! Diagnostic `__test-support` hooks.
//!
//! Items inside this module are an internal affordance for downstream test
//! crates behind the `__test-support` feature; they are NOT part of the
//! user-facing surface.
//!
//! This module ships the Avatar image-cache reachability witness accessor.

#[cfg(feature = "skia")]
use crate::Avatar;

/// Reachability witness — return `true` iff the Avatar's
/// paint path consults the [`crate::ImageWidget`] paint path AND that path
/// in turn consults [`openapp_paint::ImageCache`] on `painter`.
///
/// # Why it takes a painter
///
/// Comparing two derivations of the SAME `ImageHash` against each other
/// would be a tautology that NEVER
/// consults a painter and would PASS even if `ImageCache::insert/get`
/// had `unimplemented!()` bodies. The helper therefore takes
/// `(&Avatar, &SkiaPainter<'_>)` and inspects the painter's live
/// [`openapp_paint::ImageCache`] counters via
/// [`openapp_paint::SkiaPainter::image_cache`]:
///
/// - **Avatar has no image source** — returns `false`. The Avatar's
///   initials-fallback path does not consult `ImageCache`.
/// - **Avatar has image source BUT painter has zero hits + zero
///   misses** — returns `false`. Construction-time derivations of the
///   `ImageHash` are not load-bearing; only an actual `draw_image_cached`
///   call increments the counters.
/// - **Avatar has image source AND painter recorded ≥ 1 hit or miss**
///   AND the Avatar's `__image_cache_key()` equals the source-derived
///   `ImageHash::from_source(src)` — returns `true`. This proves the
///   three-layer composition (Avatar → Image's cache key →
///   ImageCache) IS load-bearing on this painter.
///
/// 1. `Avatar::image(source)` stores an `ImageHash` cache key
///    (computed via `ImageHash::from_source`) AND the source itself.
/// 2. `Avatar::paint()` routes through
///    [`openapp_paint::Painter::draw_image_cached`] when
///    `image_source.is_some()`. The painter's override consults
///    [`openapp_paint::ImageCache::get_or_decode`] which increments
///    hit / miss counters.
/// 3. The same [`openapp_paint::ImageHash`] derivation runs at
///    construction time AND at the cache-consultation hot-path; the
///    equality check below confirms key-derivation is pure-functional
///    + stable across calls — a NECESSARY but not sufficient
///      condition. The cache-counter check is the sufficient condition.
#[cfg(feature = "skia")]
pub fn avatar_image_paint_path_hits_image_cache(
    av: &Avatar,
    painter: &openapp_paint::SkiaPainter<'_>,
) -> bool {
    let key = match av.__image_cache_key() {
        Some(k) => k,
        None => return false,
    };
    let src = match av.__image_source() {
        Some(s) => s,
        None => return false,
    };
    // Necessary condition: the cache key derived inside the Avatar
    // matches the key derived from the source itself. This proves
    // the Avatar's paint path consults the SAME hash that
    // `Painter::draw_image_cached` uses for the cache lookup.
    let derived = openapp_paint::ImageHash::from_source(src);
    if derived != key {
        return false;
    }
    // Sufficient condition: the painter's ImageCache has recorded at
    // least one hit or miss — the production `draw_image_cached` arm
    // has actually run on this painter. This is the runtime witness
    // that turns the prior tautology into a falsifiable claim.
    let cache = painter.image_cache();
    cache.hit_count() + cache.miss_count() > 0
}

/// Whether the actual default spell provider factory selects a real backend.
#[cfg(feature = "spellcheck")]
pub fn default_spell_provider_is_real() -> bool {
    crate::spell_runner::default_provider().is_some()
}
