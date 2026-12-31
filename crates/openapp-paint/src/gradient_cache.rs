//! Thread-local shader cache keyed on gradient parameters with 0.5px
//! positional epsilon.
//!
//! A `GradientCache` is a shader cache keyed on gradient
//! parameters with a 0.5px epsilon on position, so a frame that repaints
//! the same gradient does not recompile its shader.
//!
//! ## 0.5px positional epsilon
//!
//! Keys quantize positional parameters
//! (gradient endpoints, focal points, radius) to 0.5px granularity —
//! multiply by 2, round to integer, hash as integer. Color stops + the
//! gradient kind (Linear / Radial) also participate in the key. The
//! [`GradientKey::quantize_pos`] helper is the canonical
//! quantization function; sub-pixel jitter within ±0.5px hits the
//! cache on the same key.

#[cfg(feature = "skia")]
use crate::cache::SoftCache;

use crate::paint::{LinearGradient, RadialGradient};
use crate::Color;

/// Default soft capacity: 64
/// entries (gradients are far less numerous than images in steady-state
/// UI). `pub` so the resource-budget checks can cite a single
/// constant rather than a magic number scattered across call sites.
pub const DEFAULT_CAPACITY: usize = 64;

/// Opaque cache key for `GradientCache::get_or_build`.
///
/// The internal representation quantizes positional parameters to 0.5px
/// granularity, and finer for a gradient under 16px long: that one is drawn
/// larger, on a canvas scaled to it, where half a pixel is a part of it one
/// can see. Color stops
/// and the gradient kind (Linear / Radial) also participate in the
/// key. Equality compares the full quantized inputs, so two
/// gradients whose endpoints differ by < 0.5px AND share identical
/// stops resolve to the same key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GradientKey {
    kind: u8,
    positions: Vec<i32>,
    stops: Vec<(i32, Color)>,
}

impl GradientKey {
    /// The buckets of `positions` for a gradient `extent` long, after the
    /// number of halvings under 0.5px they were made with. Mapping back to f32
    /// is not necessary for exact key comparison.
    fn quantize<const N: usize>(extent: f32, positions: [f32; N]) -> Vec<i32> {
        let finer = if extent > 0.0 && extent < 16.0 {
            (16.0 / extent).log2().ceil().min(24.0)
        } else {
            0.0
        };
        let per_px = 2.0 * finer.exp2();
        std::iter::once(finer as i32)
            .chain(positions.map(|p| (p * per_px).round() as i32))
            .collect()
    }

    /// Retain exact colors (R, G, B, A). Stop positions are
    /// quantized to milliprecision: `(pos * 1000.0).round() as i32`.
    fn build<I>(kind_tag: u8, positions: Vec<i32>, stops: I) -> Self
    where
        I: IntoIterator<Item = (f32, Color)>,
    {
        Self {
            kind: kind_tag,
            positions,
            stops: stops
                .into_iter()
                .map(|(pos, color)| ((pos * 1000.0).round() as i32, color))
                .collect(),
        }
    }

    /// Build a [`GradientKey`] from a [`LinearGradient`].
    ///
    /// Quantizes `(start.x, start.y, end.x, end.y)` to 0.5px buckets or less
    /// and folds the color stops into the
    /// exact key. Identical inputs → identical key; sub-0.5px positional
    /// drift hits the same key.
    pub fn from_linear(g: &LinearGradient) -> Self {
        let extent = (g.end.x - g.start.x).hypot(g.end.y - g.start.y);
        let buckets = Self::quantize(extent, [g.start.x, g.start.y, g.end.x, g.end.y]);
        Self::build(0u8, buckets, g.stops.iter().copied())
    }

    /// Build a [`GradientKey`] from a [`RadialGradient`].
    pub fn from_radial(g: &RadialGradient) -> Self {
        let buckets = Self::quantize(g.radius, [g.center.x, g.center.y, g.radius]);
        Self::build(1u8, buckets, g.stops.iter().copied())
    }
}

/// Per-window cache of compiled gradient shaders.
///
/// Owned by [`crate::WindowPainterState`] (per-window scope, NOT
/// global) and thread-local.
/// The body uses the shared `SoftCache<GradientKey,
/// skia_safe::Shader>` with whole-working-set eviction because the set is
/// small (steady-state UI carries well under the suggested 64-entry
/// soft capacity).
///
/// When the entry count reaches `capacity`, the cache is cleared
/// before the next insert (wholesale eviction, not LRU). `!Send + !Sync` by
/// construction (the entry `Shader` value carries Skia handles).
#[cfg(feature = "skia")]
pub struct GradientCache {
    shaders: SoftCache<GradientKey, skia_safe::Shader>,
    capacity: usize,
    policy: crate::build_policy::BuildPolicy<GradientKey>,
}

/// Stub non-skia body — same surface, no real cache. Builds without
/// the `skia` feature compile but produce no cache; the production
/// paint path requires `skia`.
#[cfg(not(feature = "skia"))]
pub struct GradientCache {
    capacity: usize,
}

impl GradientCache {
    /// Construct an empty gradient cache with the given soft capacity.
    ///
    /// Suggested default:
    /// 64 entries (gradients are far less numerous than images in
    /// steady-state UI). Use [`Self::DEFAULT_CAPACITY`].
    pub fn new(capacity: usize) -> Self {
        #[cfg(feature = "skia")]
        {
            Self {
                shaders: SoftCache::new(capacity),
                capacity,
                policy: Default::default(),
            }
        }
        #[cfg(not(feature = "skia"))]
        {
            Self { capacity }
        }
    }

    /// The compile-time default capacity recommended for production
    /// callers: 64 entries (gradients are far less numerous than
    /// images in steady-state UI).
    pub const DEFAULT_CAPACITY: usize = DEFAULT_CAPACITY;

    /// Cumulative cache-hit counter. Monotonically increases.
    pub fn hit_count(&self) -> u64 {
        #[cfg(feature = "skia")]
        {
            self.policy.hits
        }
        #[cfg(not(feature = "skia"))]
        {
            0
        }
    }

    /// Cumulative cache-miss counter. Monotonically increases.
    pub fn miss_count(&self) -> u64 {
        #[cfg(feature = "skia")]
        {
            self.policy.misses
        }
        #[cfg(not(feature = "skia"))]
        {
            0
        }
    }

    /// Return the current entry count.
    #[cfg(feature = "skia")]
    pub fn len(&self) -> usize {
        self.shaders.len()
    }

    /// Non-skia stub — always 0.
    #[cfg(not(feature = "skia"))]
    pub fn len(&self) -> usize {
        0
    }

    /// Return `true` iff the cache currently holds zero entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Return the cache's soft capacity (entry-count bound; constant
    /// after construction).
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Look up a shader by key; on miss, invoke `builder` and insert.
    ///
    /// The cache-or-build entry point. Production callers route through
    /// `SkiaPainter::draw_paint`'s `Paint::LinearGradient` /
    /// `Paint::RadialGradient` arm so the production paint path
    /// consults the cache before falling through to shader build.
    ///
    /// **Totality.** `builder` returns the
    /// raw `Option<skia_safe::Shader>` that
    /// `skia_safe::gradient::shaders::{linear,radial}_gradient` yields —
    /// Skia returns `None` for degenerate inputs reachable through the
    /// PUBLIC `Paint` surface (empty stops; a strictly-negative radial
    /// radius). When the builder yields `None` the entry is NOT cached
    /// and `None` is returned, so the caller passes it straight to
    /// `skia_safe::Paint::set_shader` (no shader → base-color fallback)
    /// instead of `.expect()`-panicking the process. A `Some` shader is
    /// cached + returned; a subsequent hit returns the cached `Some`.
    ///
    /// A `None` build additionally emits a
    /// [`crate::PaintError::ShaderCompilation`] diagnostic via
    /// `log::warn!` — once per distinct failing key (warn-dedup set),
    /// so a degenerate gradient painted every frame does not spam the
    /// log. The return contract above is unchanged.
    // The converter is the only production caller; tests use the
    // __test-support twin below.
    #[cfg(feature = "skia")]
    pub(crate) fn get_or_build<F>(
        &mut self,
        key: GradientKey,
        builder: F,
    ) -> Option<skia_safe::Shader>
    where
        F: FnOnce() -> Option<skia_safe::Shader>,
    {
        self.policy.get_or_build(&mut self.shaders, key, self.capacity, || builder().ok_or(()), |key, ()| {
            let err = crate::PaintError::ShaderCompilation(format!(
                "gradient shader build yielded no shader for {key:?} (degenerate input: empty stops or negative radial radius); painting base-color fallback"));
            log::warn!("{err}");
        })
    }

    /// Test-support twin of the crate-visible `get_or_build` (Q18): the
    /// hit / miss / eviction witnesses drive the cache with stub shaders.
    #[cfg(all(feature = "skia", any(test, feature = "__test-support")))]
    #[doc(hidden)]
    pub fn get_or_build_for_test<F>(
        &mut self,
        key: GradientKey,
        builder: F,
    ) -> Option<skia_safe::Shader>
    where
        F: FnOnce() -> Option<skia_safe::Shader>,
    {
        self.get_or_build(key, builder)
    }
}

impl std::fmt::Debug for GradientCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GradientCache")
            .field("len", &self.len())
            .field("capacity", &self.capacity)
            .field("hits", &self.hit_count())
            .field("misses", &self.miss_count())
            .finish()
    }
}

#[cfg(all(test, feature = "skia"))]
mod tests {
    use super::*;
    type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;

    fn lin(start: Point, end: Point) -> LinearGradient {
        LinearGradient {
            start,
            end,
            stops: vec![
                (0.0, Color::rgba(255, 0, 0, 255)),
                (1.0, Color::rgba(0, 0, 255, 255)),
            ],
        }
    }

    #[test]
    fn failed_build_warns_once_per_key_without_changing_the_none_contract() {
        // A degenerate (empty-stops) gradient key: the builder yields
        // `None` every time, mirroring Skia's behavior for inputs
        // reachable through the public `Paint` surface.
        let degenerate = LinearGradient {
            start: Point::new(0.0, 0.0),
            end: Point::new(10.0, 0.0),
            stops: vec![],
        };
        let key = GradientKey::from_linear(&degenerate);
        let mut cache = GradientCache::new(4);

        let mut invocations = 0u32;
        for _ in 0..3 {
            let got = cache.get_or_build(key.clone(), || {
                invocations += 1;
                None
            });
            assert!(got.is_none(), "a failed build must still return None");
        }
        // A-gradient totality contract preserved: None is never cached,
        // the builder re-runs on every call.
        assert_eq!(invocations, 3, "None must not be negatively cached");
        assert_eq!(cache.len(), 0, "a failed build must not populate the cache");
        assert_eq!(cache.miss_count(), 3);
        // The ShaderCompilation diagnostic dedups per key: one entry,
        // regardless of how many frames repainted the degenerate paint.
        assert_eq!(
            cache.policy.failed_warned.len(),
            1,
            "warn-dedup set must hold exactly the one failing key"
        );
    }

    /// A chart that draws in a space one unit wide, on a canvas scaled to it.
    #[test]
    fn small_gradients_are_told_apart() {
        let key = |to| GradientKey::from_linear(&lin(Point::new(0.0, 0.0), Point::new(to, 0.0)));
        assert_ne!(key(1.0), key(0.8));
        assert_ne!(key(0.02), key(0.01));
        assert_eq!(key(0.8), key(0.8));
        let round = |radius| {
            GradientKey::from_radial(&RadialGradient {
                center: Point::new(0.5, 0.5),
                radius,
                stops: vec![(0.0, Color::rgba(255, 0, 0, 255))],
            })
        };
        assert_ne!(round(0.5), round(0.3));
    }

    #[test]
    fn gradient_key_quantizes_to_half_pixel_buckets() {
        // 100.0 → bucket 200; 100.2 → bucket 200 (within 0.5px → same key).
        // 100.6 → bucket 201 (outside 0.5px → different key).
        let a = lin(Point::new(0.0, 0.0), Point::new(100.0, 0.0));
        let b = lin(Point::new(0.0, 0.0), Point::new(100.2, 0.0));
        let c = lin(Point::new(0.0, 0.0), Point::new(100.6, 0.0));
        let ka = GradientKey::from_linear(&a);
        let kb = GradientKey::from_linear(&b);
        let kc = GradientKey::from_linear(&c);
        assert_eq!(ka, kb, "sub-0.5px drift must hit same key");
        assert_ne!(ka, kc, "0.6px drift must hit different key");
    }
}
