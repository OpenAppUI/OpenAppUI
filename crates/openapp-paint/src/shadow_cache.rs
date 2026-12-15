//! Per-window cache of rasterized drop-shadow layers for CPU canvases
//! (GAPS G73).
//!
//! `Painter::draw_shadow` renders a Gaussian drop shadow through Skia's
//! `SkBlurImageFilter`, whose CPU `ThreeBoxApproxPass::blurSegment` re-runs
//! from scratch on every paint. For a STATIC chrome decoration — a header
//! band's `Shadow { blur: 8, offset: (0,2) }` on a 1400×108 container whose
//! geometry never changes — a whole-window repaint on a CPU (softbuffer /
//! headless) canvas pays that blur every frame (the consumer measured
//! 4.15 ms of pure blur at 299 pages, 47% of the frame; G73).
//!
//! A GPU canvas (Metal, Vulkan) never reaches this cache: Ganesh blurs a
//! rounded rect analytically and runs the image-filter blur on the GPU, so a
//! CPU raster there only cost a heap bitmap plus a second copy as a texture
//! (`Painter::draw_shadow` in `skia/painter.rs`).
//!
//! On a CPU canvas the shadow is rasterized ONCE into an offscreen raster
//! image and BLITTED on later paints (no blur). Two entry shapes:
//!
//! * **Nine-slice template** — the casting path is a rect or rounded rect.
//!   The template is the shadow of a box just large enough to hold the
//!   corners plus one pixel of straight edge per axis (sized by blur, corner
//!   radius, spread and offset at device scale); the blit copies the corners
//!   1:1 and replicates the one-pixel edge column / row across the rest of
//!   the box. Every operator involved (anti-aliased straight edge,
//!   morphology, box/Gaussian blur, colour filter) is shift-invariant along a
//!   straight edge, so the composition is byte-identical to the direct draw,
//!   and the entry's bytes do not grow with the box. The template is CUT from
//!   the box's own full render (transient), never rendered from a shorter
//!   box: Skia anti-aliases a rounded rect's right-hand corners differently
//!   for different widths (the same right edge with another left edge moves a
//!   few corner pixels by up to 4 levels), so the key keeps the box's size —
//!   a template is exact for its own box, at any position.
//! * **Full raster** — any other path: the whole filter output.
//!
//! The cache is bounded by BYTES ([`DEFAULT_BUDGET_BYTES`] per window), with
//! least-recently-used eviction — a resize sweep can neither push the window
//! past the budget nor flush the shadows painted every frame.
//!
//! ## Scale-factor correctness
//!
//! The raster is built at DEVICE resolution (`logical × scale`) and the key
//! includes the scale, so a 2× (Retina) frame caches a distinct, crisp
//! raster from a 1× frame. The blit lands on whole device pixels, so the
//! cached pixels are byte-identical to a fresh `draw_shadow` at that scale
//! (`tests/behav_2/behav_shadow_cache_pixel_identity.rs`).
//!
//! ## Per-window scope
//!
//! Owned by [`crate::WindowPainterState`] and moved in/out of the per-frame
//! [`crate::SkiaPainter`] alongside [`crate::ImageCache`] /
//! [`crate::GradientCache`] — the same thread-local, `!Send` per-window
//! lifetime (the entry `Image` payload carries
//! Skia handles).

use crate::cache::SoftCache;
use crate::{Color, Shadow};

/// Default per-window byte budget: 16 MiB of retained shadow pixels. A
/// rounded-rect template costs tens of KiB whatever the box size, so the
/// budget only binds for many distinct general-path shadows. `pub` so the
/// resource-budget checks can cite one constant.
pub const DEFAULT_BUDGET_BYTES: usize = 16 * 1024 * 1024;

/// Opaque cache key for [`ShadowCache::get_or_build`].
///
/// Carries the shadow appearance (`color` RGBA + `blur` / `spread` /
/// `offset` quantized to 0.25px), the device scale (quantized to 1/256) and
/// the geometry: for a general path every point coordinate + the verb count
/// (so a corner-radius or size change re-keys); for a nine-slice template
/// the corner radii, the box's device size and its sub-pixel phase (1/64
/// device px), never its position — the same box anywhere shares one entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ShadowKey {
    color: Color,
    appearance: [i64; 4],
    scale: i64,
    geometry: KeyGeometry,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum KeyGeometry {
    Path {
        verbs: usize,
        coordinates: Vec<i64>,
    },
    Template {
        radii: [i64; 8],
        size: [i64; 2],
        phase: [i64; 2],
        rect: bool,
    },
}

impl ShadowKey {
    /// Quantize a logical-pixel scalar to 0.25px buckets.
    fn q_px(v: f32) -> i64 {
        // `f32 -> i64` saturates a non-finite / huge coordinate rather than
        // producing UB; a degenerate path still yields a stable key.
        (v as f64 * 4.0).round() as i64
    }

    /// Quantize a device-pixel scalar to 1/64 px — the sub-pixel grid the
    /// shadow raster is drawn at.
    fn q_device(v: f32) -> i64 {
        (v as f64 * 64.0).round() as i64
    }

    /// Quantize the device scale to 1/256 buckets — fine enough that 1.0 /
    /// 1.25 / 1.5 / 2.0 (and any real HiDPI factor) land in distinct
    /// buckets, coarse enough to absorb float jitter in a constant
    /// per-window scale.
    fn q_scale(v: f32) -> i64 {
        (v as f64 * 256.0).round() as i64
    }

    fn appearance(shadow: &Shadow) -> [i64; 4] {
        [
            Self::q_px(shadow.blur),
            Self::q_px(shadow.spread),
            Self::q_px(shadow.offset.x),
            Self::q_px(shadow.offset.y),
        ]
    }

    /// Build a full-raster key from the shadow appearance, the device
    /// `scale`, the path's `verbs` count, and an iterator over the path's raw
    /// point coordinates (`x0, y0, x1, y1, …`). The quantized coordinates are
    /// retained for exact key equality.
    pub fn build<I>(shadow: &Shadow, scale: f32, verbs: usize, coords: I) -> Self
    where
        I: IntoIterator<Item = f32>,
    {
        Self {
            color: shadow.color,
            appearance: Self::appearance(shadow),
            scale: Self::q_scale(scale),
            geometry: KeyGeometry::Path {
                verbs,
                coordinates: coords.into_iter().map(Self::q_px).collect(),
            },
        }
    }

    /// Build a nine-slice template key: the corner radii (logical), the box's
    /// DEVICE size and the sub-pixel `phase` it is drawn at; `rect` tells a
    /// plain-rect path from a rounded one.
    pub(crate) fn template(
        shadow: &Shadow,
        scale: f32,
        radii: [f32; 8],
        size: (f32, f32),
        phase: (f32, f32),
        rect: bool,
    ) -> Self {
        Self {
            color: shadow.color,
            appearance: Self::appearance(shadow),
            scale: Self::q_scale(scale),
            geometry: KeyGeometry::Template {
                radii: radii.map(Self::q_px),
                size: [Self::q_device(size.0), Self::q_device(size.1)],
                phase: [Self::q_device(phase.0), Self::q_device(phase.1)],
                rect,
            },
        }
    }
}

/// A rasterized shadow layer plus the geometry needed to blit it back.
///
/// `image` is a device-resolution raster (`logical × scale` px), drawn with
/// the casting box at a sub-pixel device phase (part of the cache key) so the
/// blit lands on whole device pixels. `(off_x, off_y)` is the LOGICAL offset
/// from the box's top-left, floored to a device pixel, to the raster's
/// top-left (negative — the blurred halo extends up/left of the box).
/// `(width, height)` is the raster's LOGICAL size (`device_px / scale`) — for
/// a nine-slice template, the size before stretching.
#[derive(Clone)]
pub struct ShadowRaster {
    /// Device-resolution rasterized shadow (box fill + blurred halo).
    pub(crate) image: skia_safe::Image,
    /// Logical x offset from the casting box's pixel-floored top-left to the
    /// raster's.
    pub off_x: f32,
    /// Logical y offset from the casting box's pixel-floored top-left to the
    /// raster's.
    pub off_y: f32,
    /// Logical width of the (unstretched) raster.
    pub width: f32,
    /// Logical height of the (unstretched) raster.
    pub height: f32,
    /// Device-pixel offset from the casting box's pixel-floored top-left to
    /// the raster's (the integer the logical `off_x` / `off_y` came from).
    pub(crate) origin_px: (i32, i32),
    /// Nine-slice template: the raster column / row (device px) the blit
    /// replicates to stretch the template to a wider / taller box. `None` on
    /// an axis the raster is drawn 1:1.
    pub(crate) stretch: (Option<i32>, Option<i32>),
    /// Nine-slice template: the stretch column / row repeated
    /// [`SHADOW_TILE`] times, so the blit covers the stretched part with
    /// whole-image 1:1 copies.
    pub(crate) tiles: ShadowTiles,
}

/// Side (device px) of the repeat tiles of a nine-slice template.
pub(crate) const SHADOW_TILE: i32 = 64;

/// The repeated parts of a nine-slice template ([`ShadowRaster::tiles`]).
/// A tile is present exactly when its axis (both axes for `centre`) has a
/// stretch position.
#[derive(Clone, Default)]
pub(crate) struct ShadowTiles {
    /// The stretch column, [`SHADOW_TILE`] wide and as tall as the template.
    pub(crate) across: Option<skia_safe::Image>,
    /// The stretch row, as wide as the template and [`SHADOW_TILE`] tall.
    pub(crate) down: Option<skia_safe::Image>,
    /// The pixel where the stretch column and row cross, as a square tile.
    pub(crate) centre: Option<skia_safe::Image>,
}

impl ShadowRaster {
    /// Test-support constructor (Q18): the eviction / budget witnesses stub
    /// rasters from a small surface snapshot. Not app API.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn for_test(
        image: skia_safe::Image,
        off_x: f32,
        off_y: f32,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            image,
            off_x,
            off_y,
            width,
            height,
            origin_px: (0, 0),
            stretch: (None, None),
            tiles: ShadowTiles::default(),
        }
    }

    /// Pixel bytes the raster retains.
    fn bytes(&self) -> usize {
        [
            Some(&self.image),
            self.tiles.across.as_ref(),
            self.tiles.down.as_ref(),
            self.tiles.centre.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(|image| image.image_info().compute_min_byte_size())
        .sum()
    }
}

/// Per-window cache of rasterized drop-shadow layers (CPU canvases only).
///
/// A least-recently-used map bounded by the bytes of the retained rasters
/// ([`Self::budget_bytes`]); a lookup refreshes its entry, an insert evicts
/// the least recently used entries until the new one fits, and a raster
/// larger than the whole budget is returned for this draw but not retained.
/// `!Send + !Sync` by construction (the entry `Image` carries Skia handles).
pub struct ShadowCache {
    /// Weighted by [`ShadowRaster::bytes`] against the byte budget.
    entries: SoftCache<ShadowKey, ShadowRaster>,
    /// Cumulative cache hits (a blit that reused a stored raster).
    pub(crate) hits: u64,
    /// Cumulative cache misses (a key not present when looked up).
    pub(crate) misses: u64,
    /// Cumulative rasterizations — how many times a shadow was actually
    /// blurred into an offscreen surface. The load-bearing counter for
    /// G73: it must stay at 1 across N repeated paints of an unchanged
    /// shadow.
    pub(crate) blur_builds: u64,
}

impl ShadowCache {
    /// Construct an empty shadow cache bounded by `budget_bytes` of retained
    /// raster pixels. A zero budget retains nothing.
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            entries: SoftCache::weighted(budget_bytes, ShadowRaster::bytes),
            hits: 0,
            misses: 0,
            blur_builds: 0,
        }
    }

    /// The per-window byte budget for production callers (16 MiB).
    pub const DEFAULT_BUDGET_BYTES: usize = DEFAULT_BUDGET_BYTES;

    /// Cumulative cache-hit count. Monotonically increases.
    pub fn hit_count(&self) -> u64 {
        self.hits
    }

    /// Cumulative cache-miss count. Monotonically increases.
    pub fn miss_count(&self) -> u64 {
        self.misses
    }

    /// Cumulative rasterization ("blur executed") count. The G73 witness:
    /// repeated paints of an unchanged shadow must leave this at 1.
    pub fn blur_build_count(&self) -> u64 {
        self.blur_builds
    }

    /// Current entry count.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` iff the cache holds zero entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Pixel bytes held by the retained rasters right now; never above
    /// [`Self::budget_bytes`].
    pub fn bytes(&self) -> usize {
        self.entries.held()
    }

    /// The byte budget (constant after construction).
    pub fn budget_bytes(&self) -> usize {
        self.entries.capacity()
    }

    /// Look up the shadow raster for `key`; on miss, invoke `builder` and
    /// retain its result within the byte budget.
    ///
    /// On a HIT the stored [`ShadowRaster`] becomes the most recently used
    /// entry and is cloned (a cheap `Arc` bump on the `Image` handle — no
    /// pixel copy); `builder` is NOT invoked, so the blur does not run.
    ///
    /// On a MISS `builder` runs. It returns `Option<ShadowRaster>` — `None`
    /// when the offscreen rasterization could not proceed (no allocable
    /// surface, degenerate geometry). A `None` is NOT cached (totality: the
    /// caller falls back to a direct draw and the builder re-runs next
    /// time); a `Some` increments [`Self::blur_build_count`], evicts least
    /// recently used entries until it fits, is inserted, and is returned. A
    /// raster larger than the whole budget evicts nothing and is not
    /// retained.
    pub fn get_or_build<F>(&mut self, key: ShadowKey, builder: F) -> Option<ShadowRaster>
    where
        F: FnOnce() -> Option<ShadowRaster>,
    {
        if let Some(raster) = self.entries.get(&key) {
            self.hits = self.hits.saturating_add(1);
            return Some(raster.clone());
        }
        self.misses = self.misses.saturating_add(1);
        // Build BEFORE evicting: a `None` build must not evict valid entries
        // and must not be cached.
        let raster = builder()?;
        self.blur_builds = self.blur_builds.saturating_add(1);
        self.entries.insert(key, raster.clone());
        Some(raster)
    }
}

impl std::fmt::Debug for ShadowCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShadowCache")
            .field("len", &self.len())
            .field("bytes", &self.entries.held())
            .field("budget", &self.entries.capacity())
            .field("hits", &self.hits)
            .field("misses", &self.misses)
            .field("blur_builds", &self.blur_builds)
            .finish()
    }
}
