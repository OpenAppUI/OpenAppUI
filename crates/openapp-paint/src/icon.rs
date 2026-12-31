//! Vector-icon resource.
//!
//! `Icon` is the SVG-backed resource primitive: parse SVG bytes/text with
//! [`usvg`] (the ONE user-approved new dependency, parser-only — see
//! `crates/openapp-paint/Cargo.toml`'s `usvg` entry), retain the
//! resolution-INDEPENDENT [`usvg::Tree`], and render it through the EXISTING
//! `skia-safe` canvas — NO second rasterizer. It is the sibling of
//! [`crate::ImageSource`] (the raster asset); both live in `openapp-paint`
//! because the render walker MUST build a `skia_safe::Path` directly and the
//! crate's [`crate::Path`] type is opaque (its `skia` field is `pub(crate)`),
//! so an external crate cannot construct paths. Home crate is pinned by that
//! constraint (the crate layering rule: "`Icon` resource + SVG→Skia render →
//! `openapp-paint`").
//!
//! # Resolution-independence (the behavioral observable)
//!
//! [`Icon::template`] / [`Icon::original`] retain the parsed vector
//! tree; rasterization happens on demand per `(size, scale_factor)` into a
//! cached Skia image, NOT by baking a single bitmap at parse time. Asking for
//! the glyph at `scale_factor = 2.0` emits twice the device pixels of
//! `scale_factor = 1.0` — the canvas matrix is scaled, the same vector emits
//! more device pixels, and the cache only memoises the *result* per key. The
//! cache key includes the requested device size and the scale factor (and the
//! tint), mirroring [`crate::ImageCache`]'s content-keyed map shape.
//!
//! # Colour — one ladder
//!
//! Every icon states its colour intent — an [`IconRendering`] — when it is
//! built: [`Icon::template`] (a monochrome glyph, masked in its host's ink) or
//! [`Icon::original`] (artwork whose authored colours are the content);
//! [`Icon::tint`] turns either into a pre-tinted asset. There is no default and
//! no "forgot to say" path. The colour a glyph renders in is then resolved at
//! paint time by ONE precedence, documented on [`Icon`] ("Colour ladder") and
//! implemented once, against the [`IconInk`] the consumer hands in. Two render
//! entries:
//!
//! * [`Icon::rasterized_image_or_tinted`] — the LADDER entry. Every themed
//!   consumer uses it: the standalone icon widget and every icon-bearing
//!   control, so one resource renders the same way wherever it is hosted.
//! * [`Icon::rasterized_image`] — the AS-AUTHORED view: a `Tinted` icon masks
//!   in its tint, anything else renders its authored colours. No consumer ink
//!   enters here.
//!
//! Tint is an EXPLICIT channel (no auto-detect): the walker never inspects the
//! authored colours to decide. The EFFECTIVE tint — the colour the ladder
//! chose — participates in the raster cache key, so a re-tint, a reactive
//! consumer ink or a per-pseudo-state recolour produces a fresh raster in its
//! own bounded-LRU slot rather than returning a stale one. The rendering
//! intent itself does NOT enter the key: the effective tint it resolves to
//! already captures the pixel outcome.
//!
//! # Scope fence (BINDING)
//!
//! Resource + render + tint + cache ONLY. NO bundled icon set, NO icon font,
//! NO SF-Symbols binding, NO display widget (that lives in `openapp-widgets`), NO `Button::icon`
//! (likewise). The app brings SVG assets. This is what keeps `Icon` a
//! primitive, not a bolt-on.

use crate::color::Color;

/// Parse error for [`Icon::template`] / [`Icon::original`].
///
/// Sibling of [`crate::ImageDecodeError`] (the raster-decode error at
/// `image_source.rs`). Exhaustive (policy P5): a future variant is a compile
/// error in the caller's match.
#[derive(Debug)]
pub enum IconError {
    /// The SVG bytes/text could not be parsed by [`usvg`]. The `String`
    /// payload carries the usvg-derived diagnostic message (`usvg::Error`
    /// has no stable typed taxonomy this resource depends on).
    Parse(String),
    /// The parsed tree contained no renderable `Path` geometry — an empty
    /// `<svg/>`, a document that is only empty/nested-empty groups
    /// (`<svg><g></g></svg>`), or one whose only nodes are `Image`/`Text`
    /// (which the icon walker does not draw). Determined by a recursive
    /// descent for any `Path` node, so it catches the "parses but rasterizes
    /// fully transparent" cases, distinguishing "parsed but nothing to draw"
    /// from a hard parse failure.
    Empty,
}

impl std::fmt::Display for IconError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(msg) => write!(f, "SVG parse failure: {msg}"),
            Self::Empty => write!(f, "SVG parsed but contains no renderable geometry"),
        }
    }
}

impl std::error::Error for IconError {}

/// Whether `group` (recursively) contains at least one renderable `Path`
/// geometry node. Descends child groups; `Image`/`Text` nodes are NOT
/// renderable geometry for the icon primitive (the walker draws nothing for
/// them), so an Image/Text-only or only-empty-groups tree reports `false` and
/// is rejected as [`IconError::Empty`]. A `Path`'s `visibility` is irrelevant
/// here — a hidden path is still authored geometry, so a document that is only
/// a hidden path is "parsed but currently drawing nothing", not structurally
/// empty; it is accepted (and the render walker skips it per its visibility).
fn group_has_renderable_path(group: &usvg::Group) -> bool {
    group.children().iter().any(|node| match node {
        usvg::Node::Path(_) => true,
        usvg::Node::Group(child) => group_has_renderable_path(child),
        usvg::Node::Image(_) | usvg::Node::Text(_) => false,
    })
}

/// A parsed, resolution-independent vector icon.
///
/// Holds the retained [`usvg::Tree`] plus an optional monochrome [`Icon::tint`]
/// and an interior-mutable per-`(size, scale_factor, tint)` raster cache. The
/// vector is rasterized on demand through the existing Skia canvas (see the
/// module docs); the cache memoises the rendered Skia image per key so repeated
/// paints at the same `(size, scale_factor)` do not re-walk the tree.
///
/// Construct via [`Icon::template`] (a monochrome glyph) or [`Icon::original`]
/// (multi-colour artwork); pre-tint either via [`Icon::tint`].
///
/// # Colour ladder
///
/// The ONE precedence every consumer resolves a glyph's colour through,
/// strongest first:
///
/// 1. the consumer's OWN ink, [`IconInk::own`] — a standalone icon widget's
///    local `.color(..)`. It beats every resource-level intent, so an explicit
///    (possibly reactive) colour is never silently ignored;
/// 2. a [`IconRendering::Tinted`] resource's tint — a pre-tinted asset;
/// 3. an [`IconRendering::Original`] resource's authored colours. An INHERITED
///    ink never flattens declared artwork;
/// 4. the consumer's INHERITED ink, [`IconInk::inherited`], for an
///    [`IconRendering::Template`] glyph — it follows its host's foreground.
///
/// [`Icon::rasterized_image_or_tinted`] is the production entry of this
/// ladder. [`Icon::rasterized_image`] is the as-authored view: rung 2, else
/// authored colours, with no consumer ink.
///
/// # Clone — shared-handle semantics
///
/// `Icon` is `Clone` with SHARED-handle semantics (the `MapTreeModel: Clone`
/// precedent): clones share the parsed [`usvg::Tree`] and the raster cache
/// via `Rc`, so cloning is cheap and a raster produced through one handle is
/// hit by every other handle (the cache key already carries the effective
/// tint, so differently-tinted clones coexist in the shared cache). The
/// rendering intent ([`Icon::tint`]) and [`Icon::with_semantic_name`] are
/// per-clone VALUES: restyling a clone never mutates its siblings. This is what lets a per-cell template (e.g.
/// `ColumnView::cell_template`) capture pre-built icons and hand out a clone
/// per cell instead of re-parsing SVG on every paint.
#[derive(Clone, Debug)]
pub struct Icon {
    /// The retained, resolution-INDEPENDENT parsed vector, shared across
    /// clones. Rasterized on demand per `(size, scale_factor)`; never baked
    /// to a single bitmap.
    tree: std::rc::Rc<usvg::Tree>,
    /// The colour intent, chosen at construction ([`Icon::template`] /
    /// [`Icon::original`]) and changed only by [`Icon::tint`]. Read by the
    /// colour ladder (`effective_tint`); the effective tint it resolves to —
    /// not the intent — enters the raster cache key.
    rendering: IconRendering,
    /// **GAPS G14 — the glyph's accessible name.** `Some(name)` when this icon
    /// came from a first-party glyph registry (`openapp_icons::owned_icon`,
    /// which sets it from `OpenIcon::accessible_name`), carrying a known
    /// semantic identity (e.g. `"Bold"`). A widget with an icon-only surface
    /// uses this to name itself for assistive tech when no explicit
    /// `.accessibility_label(..)` and no visible text label is present — so an
    /// in-house icon control is named with no dev action. `None` for a raw
    /// user SVG (opaque, exactly like an `<svg>` on the web: the caller must
    /// supply `.accessibility_label(..)`). Does NOT participate in the raster
    /// cache key — it is metadata, not a pixel input. Set via
    /// [`Icon::with_semantic_name`].
    semantic_name: Option<String>,
    /// Per-`(size, scale_factor, tint)` rasterized-image cache. Interior-
    /// mutable so the `&self` render path can fill it. Keyed by the device
    /// width/height, the scale-factor bit pattern, and the tint packing —
    /// mirroring [`crate::ImageCache`]'s content-keyed map shape.
    ///
    /// **Bounded LRU** ([`RASTER_CACHE_CAPACITY`]). A plain unbounded map
    /// would grow without limit when a single icon is rasterized at a
    /// stream of distinct `(size, scale_factor)` keys — e.g. during a
    /// live drag-resize or a width/scale animation, where every
    /// intermediate device size mints a permanent full-device-sized
    /// raster. The LRU keeps the hot (current) size resident while
    /// evicting stale sizes that will never be hit again, matching the
    /// bounded-LRU discipline the sibling [`crate::ImageCache`] /
    /// `PaintCache` already enforce.
    /// Shared across clones (see the Clone section of the type docs) — a
    /// raster minted through any handle serves them all.
    #[cfg(feature = "skia")]
    cache: std::rc::Rc<std::cell::RefCell<lru::LruCache<IconRasterKey, skia_safe::Image>>>,
}

/// An icon's colour intent — chosen when the icon is built, never defaulted.
///
/// The three states are exclusive by construction: an icon cannot be both
/// pre-tinted and "keep my authored colours".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum IconRendering {
    /// A monochrome glyph: its shapes are a mask, painted in the ink of
    /// whatever hosts it (a control's label colour, the cascade's foreground).
    /// Built by [`Icon::template`]; every bundled `OpenIcon` is a template.
    Template,
    /// Artwork whose authored colours ARE the content (a logo, a flag, an
    /// illustration): no inherited ink ever touches it. Built by
    /// [`Icon::original`].
    Original,
    /// A pre-tinted asset: a mask in this colour, whatever hosts it. Made by
    /// [`Icon::tint`] from either of the other two.
    Tinted(Color),
}

/// The consumer's side of the [colour ladder](Icon#colour-ladder): the two
/// inks a consumer hands [`Icon::rasterized_image_or_tinted`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct IconInk {
    /// Rung 1 — the consumer's OWN explicit ink for this glyph (a standalone
    /// icon widget's local `.color(..)`). Beats every resource-level intent.
    /// `None` for a control hosting a glyph: its own colour belongs to its
    /// label and reaches the glyph as the inherited ink.
    pub own: Option<Color>,
    /// Rung 4 — the ink the consumer inherits (a control's resolved label
    /// colour, the cascade's foreground). Used only when neither the consumer
    /// nor the resource declares a colour.
    pub inherited: Color,
}

impl IconInk {
    /// Only an inherited ink — what a control hands for a glyph it hosts.
    pub const fn inherited(color: Color) -> Self {
        IconInk {
            own: None,
            inherited: color,
        }
    }

    /// The consumer's own explicit ink (rung 1), or `None` to defer to the
    /// resource and the inherited ink.
    pub fn with_own(mut self, own: impl Into<Option<Color>>) -> Self {
        self.own = own.into();
        self
    }
}

/// Bounded capacity of the per-[`Icon`] raster LRU.
///
/// Scope is **per-`Icon`** (every instance owns its own cache), not
/// per-window like [`crate::ImageCache`] (which holds 256 distinct image
/// *assets* shared across the whole window). A single icon realistically
/// needs only a handful of simultaneous `(size, scale_factor, tint)`
/// rasters — the current size, a couple of device scales for multi-DPI,
/// and a few recently-shown sizes — so a tighter bound than the
/// per-window 256 keeps the aggregate footprint small under apps holding
/// many icons while still never evicting in any realistic steady state.
/// The bound only bites the pathological case (a continuous resize / scale
/// animation streaming distinct sizes), which is exactly the unbounded
/// growth it exists to cap.
#[cfg(feature = "skia")]
const RASTER_CACHE_CAPACITY: usize = 32;

/// Cache key for a rasterized icon: device size, the scale-factor bit
/// pattern (so `1.0`/`2.0`/`1.5` each get a distinct entry), and the
/// effective ink the colour ladder resolved (`None` = authored colours) —
/// resolution-independence keyed on `scale_factor`.
#[cfg(feature = "skia")]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct IconRasterKey {
    /// Device-pixel width of the requested raster.
    device_w: u32,
    /// Device-pixel height of the requested raster.
    device_h: u32,
    /// `scale_factor.to_bits()` — keys distinct scales (1.0 vs 2.0) so the
    /// resolution-independent rasters never alias across scale factors.
    scale_bits: u32,
    /// The EFFECTIVE tint the colour ladder resolved (`None` = authored
    /// colours) — not the intent: a template rendered in two host inks, or as
    /// authored, keys to distinct slots.
    ink: Option<Color>,
}

impl Icon {
    /// Parse a MONOCHROME GLYPH: its shapes are a mask painted in the ink of
    /// whatever hosts it ([`IconRendering::Template`]). Use this for UI
    /// glyphs — `currentColor` or single-colour strokes and fills.
    ///
    /// `svg` is the document as text or bytes (`&str`, `String`, `&[u8]`,
    /// `Vec<u8>`; gzip-compressed `.svgz` bytes too), parsed by
    /// [`usvg::Tree::from_data`] with the default [`usvg::Options`] (the
    /// text/font stack is off at the dependency level, so no fontdb). The
    /// parsed tree is retained; rasterization is deferred to the per-`(size,
    /// scale_factor)` render path.
    ///
    /// # Errors
    ///
    /// [`IconError::Parse`] if usvg rejects the document, [`IconError::Empty`]
    /// if it parsed to a tree with no renderable geometry.
    pub fn template(svg: impl AsRef<[u8]>) -> Result<Icon, IconError> {
        Self::parse(svg.as_ref(), IconRendering::Template)
    }

    /// Parse ARTWORK whose authored colours are the content — a logo, a flag,
    /// an illustration ([`IconRendering::Original`]): no inherited ink ever
    /// recolours it. Input and errors as [`Icon::template`].
    pub fn original(svg: impl AsRef<[u8]>) -> Result<Icon, IconError> {
        Self::parse(svg.as_ref(), IconRendering::Original)
    }

    fn parse(bytes: &[u8], rendering: IconRendering) -> Result<Icon, IconError> {
        let opt = usvg::Options::default();
        let tree =
            usvg::Tree::from_data(bytes, &opt).map_err(|e| IconError::Parse(e.to_string()))?;
        Self::from_tree(tree, rendering)
    }

    /// Shared retain path for both constructors: reject a tree with no
    /// renderable geometry, store the vector with its intent and a fresh cache.
    fn from_tree(tree: usvg::Tree, rendering: IconRendering) -> Result<Icon, IconError> {
        // A shallow `children().is_empty()` check is NOT enough: usvg keeps a
        // bare `<g></g>`, nested empty groups, and Image/Text-only documents in
        // the tree as non-empty children that the walker draws nothing for. We
        // must descend and confirm there is at least one renderable `Path`
        // geometry node, else the icon rasterizes fully transparent —
        // contradicting the `IconError::Empty` contract ("nothing to draw").
        if !group_has_renderable_path(tree.root()) {
            return Err(IconError::Empty);
        }
        Ok(Icon {
            tree: std::rc::Rc::new(tree),
            rendering,
            // GAPS G14 — raw-SVG constructors leave the glyph unnamed (opaque);
            // `openapp_icons::owned_icon` attaches a name via `with_semantic_name`.
            semantic_name: None,
            #[cfg(feature = "skia")]
            cache: std::rc::Rc::new(std::cell::RefCell::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(RASTER_CACHE_CAPACITY)
                    .expect("RASTER_CACHE_CAPACITY is a nonzero literal"),
            ))),
        })
    }

    /// Pre-tint: make this a [`IconRendering::Tinted`] asset — every SVG
    /// fill/stroke paints in `color` (an alpha mask), whatever hosts it. The
    /// ONLY way to reach `Tinted`, from either intent.
    ///
    /// Tinting an [`Icon::original`] DISCARDS its authored colours: the
    /// artwork becomes a single-colour silhouette. That is a legitimate choice
    /// (a monochrome logo in a toolbar), but it is the whole point of the call —
    /// there is no way back to the authored colours on this value.
    ///
    /// The effective tint enters the raster cache key, so a re-tint mints a
    /// fresh raster beside the existing ones — nothing is evicted: the cache is
    /// SHARED with every clone of this icon, whose rasters stay valid, and the
    /// bounded LRU ages out whatever is no longer used. Consuming-self builder.
    pub fn tint(mut self, color: Color) -> Self {
        self.rendering = IconRendering::Tinted(color);
        self
    }

    /// **GAPS G14 — attach the glyph's accessible name.** Tags a first-party
    /// icon with a human name (e.g. `"Bold"`) so an icon-only control can derive
    /// its accessible name from the glyph itself, with no `.accessibility_label`
    /// call at the call site. `openapp_icons::owned_icon` sets this from
    /// `OpenIcon::accessible_name`; raw-SVG constructors leave
    /// it unset (see [`Icon::semantic_name`]). Pure metadata — it does NOT touch
    /// the raster cache. Consuming-self builder, mirroring [`Icon::tint`].
    pub fn with_semantic_name(mut self, name: impl Into<String>) -> Self {
        self.semantic_name = Some(name.into());
        self
    }

    /// The accessible name carried by an in-house glyph, or `None` for a raw
    /// user SVG. Consumed by the widgets' `Widget::accessibility()` name
    /// resolution as the fallback below an explicit `.accessibility_label(..)`
    /// and a visible text label. See [`Icon::with_semantic_name`].
    pub fn semantic_name(&self) -> Option<&str> {
        self.semantic_name.as_deref()
    }

    /// The retained vector's intrinsic (unscaled) size in SVG user units.
    ///
    /// Used by the display widget to compute a default device size
    /// when no explicit `.size(w, h)` is given. Resolution-independent: this
    /// is the vector's own coordinate extent, NOT a baked pixel count.
    pub fn intrinsic_size(&self) -> (f32, f32) {
        let size = self.tree.size();
        (size.width(), size.height())
    }

    /// This icon's colour intent (see [`IconRendering`]). Read-only: the
    /// intent is chosen by the constructor and changed only by [`Icon::tint`].
    pub fn rendering(&self) -> IconRendering {
        self.rendering
    }

    /// The as-authored view's tint: a `Tinted` icon's colour, else `None`
    /// (authored colours). No consumer ink is involved.
    #[cfg_attr(not(feature = "skia"), allow(dead_code))]
    fn authored_tint(&self) -> Option<Color> {
        match self.rendering {
            IconRendering::Tinted(color) => Some(color),
            IconRendering::Template | IconRendering::Original => None,
        }
    }
}

// ── Skia render path (the per-(size, scale_factor) rasterize-and-cache walker).
//
// Confined to `openapp-paint` because it builds `skia_safe::Path` directly
// (the crate's opaque `Path` field is `pub(crate)`). NO `resvg`, NO
// `tiny-skia` rasterizer — the parsed `tiny_skia_path` segments are re-emitted
// 1:1 onto `skia_safe::Path` and drawn through the existing Skia canvas.
#[cfg(feature = "skia")]
mod skia_render {
    use super::{Color, Icon, IconInk, IconRasterKey, IconRendering};

    /// Whole device pixels covering `logical` points at `scale`, at least one.
    /// A size that is a whole number of device pixels up to float rounding
    /// (`n / scale * scale` can land a hair above `n`) rasterizes at exactly
    /// `n`, so a caller that sizes an icon box in whole device pixels gets a
    /// raster that lands 1:1 in it.
    fn device_extent(logical: f32, scale: f32) -> u32 {
        const ROUNDING_NOISE: f32 = 1.0 / 1024.0;
        (logical * scale - ROUNDING_NOISE).ceil().max(1.0) as u32
    }

    impl Icon {
        /// Rasterize this icon at the requested LOGICAL `(width, height)` and
        /// `scale_factor`, returning the painter-facing [`crate::Image`] handle
        /// (foreign-type-clean) for the display widget to draw via the
        /// existing [`crate::Painter::draw_image`] — NO new Painter primitive.
        ///
        /// This is the PUBLIC consumption entry the icon widget calls: it reads
        /// `PaintCtx.scale_factor`, passes it here, and blits the returned
        /// `Image`. Resolution-independence + the cache are realised by the
        /// underlying `Icon::rasterize` (the per-`(size, scale_factor, tint)`
        /// keyed Skia raster); this wrapper only adapts the cached
        /// `skia_safe::Image` into the crate's painter handle.
        pub fn rasterized_image(
            &self,
            width: f32,
            height: f32,
            scale_factor: f32,
        ) -> Option<crate::Image> {
            // AS-AUTHORED entry: a `Tinted` icon renders masked, anything else
            // authored — no consumer ink is consulted.
            self.rasterize(width, height, scale_factor, self.authored_tint())
                .map(crate::Image::wrap_skia)
        }

        /// Rasterize with the colour the [colour ladder](Icon#colour-ladder)
        /// picks for `ink`: the consumer's own ink, else a `Tinted` icon's tint,
        /// else an `Original` icon's authored colours, else (a `Template`) a
        /// monochrome mask in the inherited ink.
        ///
        /// Same per-`(size, scale, tint)` cache as [`Icon::rasterized_image`],
        /// keyed on the EFFECTIVE tint, so a consumer that recolours (a
        /// pseudo-state, a reactive ink) re-rasters into distinct bounded-LRU
        /// slots rather than thrashing one slot.
        pub fn rasterized_image_or_tinted(
            &self,
            width: f32,
            height: f32,
            scale_factor: f32,
            ink: IconInk,
        ) -> Option<crate::Image> {
            self.rasterize(width, height, scale_factor, self.effective_tint(ink))
                .map(crate::Image::wrap_skia)
        }

        /// The [colour ladder](Icon#colour-ladder) — its ONLY implementation.
        /// `None` = render authored colours. Shared by the production entry and
        /// its __test-support readback so the two never drift.
        fn effective_tint(&self, ink: IconInk) -> Option<Color> {
            match (ink.own, self.rendering) {
                (Some(own), _) => Some(own),
                (None, IconRendering::Tinted(color)) => Some(color),
                (None, IconRendering::Original) => None,
                (None, IconRendering::Template) => Some(ink.inherited),
            }
        }

        /// Rasterize this icon at the requested device `(width, height)` and
        /// `scale_factor`, returning the cached `skia_safe::Image`.
        ///
        /// Resolution-independent: the device extent is `(width * scale_factor,
        /// height * scale_factor)` rounded to whole device pixels, so a request
        /// at `scale_factor = 2.0` produces a buffer with twice the linear
        /// device extent of `scale_factor = 1.0`. On a cache hit the stored
        /// image is cloned (Skia `RCHandle` clone is refcount-only); on a miss
        /// the tree is walked, rendered into a fresh raster surface, and cached
        /// under the `(size, scale_factor, tint)` key.
        ///
        /// `width`/`height` are the LOGICAL size in points; the device buffer
        /// is [`device_extent`] of each: `ceil(width * scale_factor)` ×
        /// `ceil(height * scale_factor)`, ignoring float rounding noise.
        pub(crate) fn rasterize(
            &self,
            width: f32,
            height: f32,
            scale_factor: f32,
            effective_tint: Option<Color>,
        ) -> Option<skia_safe::Image> {
            let key = self.raster_key_for(width, height, scale_factor, effective_tint);
            // `get` (not `peek`) promotes the hit to most-recently-used so a
            // size painted every frame stays resident; only stale sizes that
            // are never re-requested age out to the LRU tail and evict.
            if let Some(img) = self.cache.borrow_mut().get(&key).cloned() {
                return Some(img);
            }
            let image = self.render_to_image(width, height, scale_factor, effective_tint)?;
            // `put` inserts at MRU and evicts the LRU entry once the bound
            // ([`RASTER_CACHE_CAPACITY`]) is reached.
            self.cache.borrow_mut().put(key, image.clone());
            Some(image)
        }

        /// Compute the raster cache key for a `(width, height, scale_factor)`
        /// request under the EFFECTIVE tint (the resolved colour the raster will
        /// actually use, NOT the intent — a follow-foreground render and an
        /// authored render of the same template icon must key to distinct
        /// slots). Factored so the production hit/insert path and the
        /// __test-support cache probes derive the **same** key (no formula drift).
        fn raster_key_for(
            &self,
            width: f32,
            height: f32,
            scale_factor: f32,
            effective_tint: Option<Color>,
        ) -> IconRasterKey {
            let device_w = device_extent(width, scale_factor);
            let device_h = device_extent(height, scale_factor);
            IconRasterKey {
                device_w,
                device_h,
                scale_bits: scale_factor.to_bits(),
                ink: effective_tint,
            }
        }

        /// Render into a fresh raster surface and snapshot a `skia_safe::Image`.
        ///
        /// Allocates a device-sized N32 surface, scales the canvas by both the
        /// `scale_factor` (resolution-independence) and the vector→logical-size
        /// fit, walks the tree, and snapshots the result. The surface is
        /// pre-cleared transparent so the non-transparent pixel readback in the
        /// behavioral witness is unambiguous.
        fn render_to_image(
            &self,
            width: f32,
            height: f32,
            scale_factor: f32,
            effective_tint: Option<Color>,
        ) -> Option<skia_safe::Image> {
            let device_w = device_extent(width, scale_factor) as i32;
            let device_h = device_extent(height, scale_factor) as i32;
            let info = skia_safe::ImageInfo::new_n32_premul((device_w, device_h), None);
            let mut surface = skia_safe::surfaces::raster(&info, None, None)?;
            surface
                .canvas()
                .clear(skia_safe::Color::from_argb(0, 0, 0, 0));
            self.render_to_canvas(
                surface.canvas(),
                width,
                height,
                scale_factor,
                effective_tint,
            );
            Some(surface.image_snapshot())
        }

        /// The production walker: draw the retained vector into `canvas`.
        ///
        /// Applies (1) the device scale (`scale_factor` → resolution-
        /// independence) then (2) the vector→logical fit (the tree's intrinsic
        /// size mapped onto the requested logical `width`/`height`), then walks
        /// the tree, re-emitting each *visible* `Node::Path`'s `tiny_skia_path`
        /// segments onto a `skia_safe::Path` and filling/stroking it with the
        /// authored paint — solid colours, linear/radial gradients, and patterns
        /// (or the tint mask). Group transform/opacity/clip-path/mask apply via
        /// the canvas save/concat/clip/save-layer stack, and
        /// `visibility:hidden`/`collapse` paths are skipped.
        pub(crate) fn render_to_canvas(
            &self,
            canvas: &skia_safe::Canvas,
            width: f32,
            height: f32,
            scale_factor: f32,
            effective_tint: Option<Color>,
        ) {
            let (vw, vh) = self.intrinsic_size();
            if vw <= 0.0 || vh <= 0.0 {
                return;
            }
            let save = canvas.save();
            // (1) device scale — the resolution-independence lever.
            canvas.scale((scale_factor, scale_factor));
            // (2) fit the vector's intrinsic extent onto the logical size.
            canvas.scale((width / vw, height / vh));
            self.walk_group(canvas, self.tree.root(), effective_tint);
            canvas.restore_to_count(save);
        }

        /// Recursively walk a `usvg::Group`, drawing *visible* paths and
        /// descending into child groups; group transform/opacity/clip-path/mask
        /// apply via the canvas save/concat/clip/save-layer stack.
        fn walk_group(
            &self,
            canvas: &skia_safe::Canvas,
            group: &usvg::Group,
            effective_tint: Option<Color>,
        ) {
            for node in group.children() {
                match node {
                    usvg::Node::Group(child) => {
                        let save = canvas.save();
                        apply_transform(canvas, child.transform());
                        // Clip-path: intersect the canvas clip with the group's
                        // clip geometry so every descendant draw is confined to
                        // it. Applied in the group's local space (after its own
                        // transform); restored by `restore_to_count(save)`.
                        if let Some(clip) = child.clip_path() {
                            apply_clip_path(canvas, clip);
                        }
                        // A layer isolates the group for compositing when it has
                        // a sub-unity opacity (composited as one unit, so nested
                        // fills don't each blend independently) OR a mask (which
                        // multiplies the isolated result's alpha via a DstIn
                        // composite). Both are balanced by `restore_to_count`.
                        let op = child.opacity().get();
                        let mask = child.mask();
                        if op < 1.0 {
                            canvas.save_layer_alpha_f(None, op);
                        } else if mask.is_some() {
                            canvas.save_layer(&skia_safe::canvas::SaveLayerRec::default());
                        }
                        self.walk_group(canvas, child, effective_tint);
                        // The mask composites AFTER the content is drawn into the
                        // layer: its luminance/alpha multiplies the content alpha.
                        if let Some(mask) = mask {
                            self.apply_mask(canvas, mask, effective_tint);
                        }
                        canvas.restore_to_count(save);
                    }
                    // Honour `visibility:hidden`/`collapse`: usvg keeps such a
                    // path in the tree WITH its fill/stroke but reports
                    // `is_visible() == false` (it also flattens a hidden parent
                    // group down to its child paths, so this path-level gate
                    // covers the inherited-visibility case too).
                    usvg::Node::Path(path) if path.is_visible() => {
                        self.draw_path(canvas, path, effective_tint)
                    }
                    usvg::Node::Path(_) => {}
                    // Text is disabled at the dependency level (no `text`
                    // feature); raster `Image` nodes in an SVG are out of the
                    // icon-primitive scope (the app brings vector assets).
                    usvg::Node::Image(_) | usvg::Node::Text(_) => {}
                }
            }
        }

        /// Re-emit a `usvg::Path` as a `skia_safe::Path` and fill/stroke it.
        fn draw_path(
            &self,
            canvas: &skia_safe::Canvas,
            path: &usvg::Path,
            effective_tint: Option<Color>,
        ) {
            match path.paint_order() {
                usvg::PaintOrder::FillAndStroke => {
                    self.draw_fill(canvas, path, effective_tint);
                    self.draw_stroke(canvas, path, effective_tint);
                }
                usvg::PaintOrder::StrokeAndFill => {
                    self.draw_stroke(canvas, path, effective_tint);
                    self.draw_fill(canvas, path, effective_tint);
                }
            }
        }

        fn draw_fill(
            &self,
            canvas: &skia_safe::Canvas,
            path: &usvg::Path,
            effective_tint: Option<Color>,
        ) {
            if let Some(fill) = path.fill() {
                let mut skia_path = build_skia_path(path.data());
                // Honour the fill-rule: a self-overlapping/hole geometry fills
                // differently under even-odd vs non-zero winding.
                skia_path.set_fill_type(match fill.rule() {
                    usvg::FillRule::EvenOdd => skia_safe::PathFillType::EvenOdd,
                    usvg::FillRule::NonZero => skia_safe::PathFillType::Winding,
                });
                let mut paint = base_paint();
                paint.set_style(skia_safe::paint::Style::Fill);
                if self.apply_svg_paint(
                    &mut paint,
                    fill.paint(),
                    fill.opacity().get(),
                    effective_tint,
                ) {
                    canvas.draw_path(&skia_path, &paint);
                }
            }
        }

        fn draw_stroke(
            &self,
            canvas: &skia_safe::Canvas,
            path: &usvg::Path,
            effective_tint: Option<Color>,
        ) {
            if let Some(stroke) = path.stroke() {
                let skia_path = build_skia_path(path.data());
                let mut paint = base_paint();
                paint.set_style(skia_safe::paint::Style::Stroke);
                paint.set_stroke_width(stroke.width().get());
                if self.apply_svg_paint(
                    &mut paint,
                    stroke.paint(),
                    stroke.opacity().get(),
                    effective_tint,
                ) {
                    canvas.draw_path(&skia_path, &paint);
                }
            }
        }

        /// Configure `paint`'s colour or shader from a `usvg::Paint`, returning
        /// `true` iff the paint should be drawn (a degenerate gradient/pattern
        /// that yields no shader returns `false`, skipping the draw).
        ///
        /// When an EFFECTIVE tint is present, ALL paints collapse to it (the SVG
        /// renders as an alpha mask in that colour) — the effective tint is the
        /// colour resolved by the caller's render entry (the as-authored tint
        /// for [`Icon::rasterized_image`]; the colour ladder for
        /// [`Icon::rasterized_image_or_tinted`]). With no effective tint, each
        /// SVG paint server is re-emitted onto Skia: solid colours as a flat
        /// colour, linear/radial gradients as the matching gradient shader
        /// (honouring `gradientTransform` + `spreadMethod`), and patterns as a
        /// tiled image shader (see [`Icon::pattern_shader`]).
        fn apply_svg_paint(
            &self,
            paint: &mut skia_safe::Paint,
            svg_paint: &usvg::Paint,
            opacity: f32,
            effective_tint: Option<Color>,
        ) -> bool {
            if let Some(tint) = effective_tint {
                // Mask: take the tint's RGB, modulate alpha by the paint's own
                // opacity so semi-transparent regions stay semi-transparent.
                let a = (f32::from(tint.a()) * opacity).round().clamp(0.0, 255.0) as u8;
                set_solid(paint, Color::rgba(tint.r(), tint.g(), tint.b(), a));
                return true;
            }
            match svg_paint {
                usvg::Paint::Color(c) => {
                    let a = (opacity * 255.0).round().clamp(0.0, 255.0) as u8;
                    set_solid(paint, Color::rgba(c.red, c.green, c.blue, a));
                    true
                }
                usvg::Paint::LinearGradient(g) => {
                    let (colors, positions) = gradient_stops(g.stops(), opacity);
                    if colors.len() < 2 {
                        return solid_from_first_stop(paint, g.stops(), opacity);
                    }
                    let grad = gradient_from(&colors, &positions, g.spread_method());
                    let local = usvg_matrix(g.transform());
                    let shader = skia_safe::gradient::shaders::linear_gradient(
                        (
                            skia_safe::Point::new(g.x1(), g.y1()),
                            skia_safe::Point::new(g.x2(), g.y2()),
                        ),
                        &grad,
                        Some(&local),
                    );
                    set_shader_or_skip(paint, shader)
                }
                usvg::Paint::RadialGradient(g) => {
                    let (colors, positions) = gradient_stops(g.stops(), opacity);
                    if colors.len() < 2 {
                        return solid_from_first_stop(paint, g.stops(), opacity);
                    }
                    let grad = gradient_from(&colors, &positions, g.spread_method());
                    let local = usvg_matrix(g.transform());
                    let center = skia_safe::Point::new(g.cx(), g.cy());
                    let radius = g.r().get();
                    // A focal point at the centre is a plain radial gradient;
                    // an off-centre focus needs the two-point conical form.
                    let shader = if (g.fx() - g.cx()).abs() < f32::EPSILON
                        && (g.fy() - g.cy()).abs() < f32::EPSILON
                    {
                        skia_safe::gradient::shaders::radial_gradient(
                            (center, radius),
                            &grad,
                            Some(&local),
                        )
                    } else {
                        skia_safe::gradient::shaders::two_point_conical_gradient(
                            (skia_safe::Point::new(g.fx(), g.fy()), 0.0),
                            (center, radius),
                            &grad,
                            Some(&local),
                        )
                    };
                    set_shader_or_skip(paint, shader)
                }
                usvg::Paint::Pattern(p) => match self.pattern_shader(p, effective_tint) {
                    Some(shader) => {
                        paint.set_shader(Some(shader));
                        true
                    }
                    None => false,
                },
            }
        }

        /// Build a tiled image shader for an SVG `pattern` paint server.
        ///
        /// Records ONE tile of the pattern's content and repeats the recording
        /// over the pattern's (user-space) rect, carrying the
        /// `patternTransform`. The tile is drawn at the size the shape is, and
        /// repeats at the rect's exact size, whole or not. Returns `None` for a
        /// degenerate (empty / non-finite) rect: the caller then skips the
        /// paint rather than drawing junk.
        ///
        /// Known hole: a pattern `viewBox` is ignored — `usvg::Pattern`'s
        /// `view_box` field is `pub(crate)` in usvg 0.45 with no public getter,
        /// so viewBox-carrying pattern content renders in its raw coordinates
        /// instead of being fitted to the tile rect.
        fn pattern_shader(
            &self,
            pattern: &usvg::Pattern,
            effective_tint: Option<Color>,
        ) -> Option<skia_safe::Shader> {
            let rect = pattern.rect();
            let (width, height) = (rect.width(), rect.height());
            if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
                return None;
            }
            let tile = skia_safe::Rect::from_wh(width, height);
            let mut recorder = skia_safe::PictureRecorder::new();
            // Pattern CONTENT coordinates are relative to the tile origin (SVG
            // semantics: the rect's `(x, y)` positions the tile in user space,
            // it does NOT offset the content), so the content draws at the
            // tile's own (0, 0) with no extra translation.
            self.walk_group(
                recorder.begin_recording(tile, false),
                pattern.root(),
                effective_tint,
            );
            let picture = recorder.finish_recording_as_picture(Some(&tile))?;
            // Place the tile at the rect origin in user space and carry the
            // `patternTransform`; `Repeat` tiling fills the whole shape.
            let mut local = usvg_matrix(pattern.transform());
            local.pre_concat(&skia_safe::Matrix::translate((rect.x(), rect.y())));
            Some(picture.to_shader(
                (skia_safe::TileMode::Repeat, skia_safe::TileMode::Repeat),
                skia_safe::FilterMode::Linear,
                &local,
                &tile,
            ))
        }

        /// Composite a `usvg::Mask` over the group content already drawn into the
        /// current save-layer.
        ///
        /// Opens a `DstIn` layer (so the mask's coverage multiplies the content's
        /// alpha) — for a `Luminance` mask a luma colour filter converts the
        /// mask's luminance into that alpha; an `Alpha` mask uses its own alpha
        /// directly. The mask content is clipped to the mask's region rect and
        /// drawn through the same walker. A nested mask-on-mask recurses.
        fn apply_mask(
            &self,
            canvas: &skia_safe::Canvas,
            mask: &usvg::Mask,
            effective_tint: Option<Color>,
        ) {
            let mut paint = skia_safe::Paint::default();
            paint.set_blend_mode(skia_safe::BlendMode::DstIn);
            if mask.kind() == usvg::MaskType::Luminance {
                paint.set_color_filter(skia_safe::ColorFilter::luma());
            }
            let rec = skia_safe::canvas::SaveLayerRec::default().paint(&paint);
            let count = canvas.save_layer(&rec);
            let r = mask.rect();
            canvas.clip_rect(
                skia_safe::Rect::new(r.left(), r.top(), r.right(), r.bottom()),
                None,
                true,
            );
            self.walk_group(canvas, mask.root(), effective_tint);
            // A mask can itself be masked; the inner mask multiplies this layer.
            if let Some(inner) = mask.mask() {
                self.apply_mask(canvas, inner, effective_tint);
            }
            canvas.restore_to_count(count);
        }
    }

    /// Map SVG `spreadMethod` onto a Skia `TileMode`.
    fn tile_mode(spread: usvg::SpreadMethod) -> skia_safe::TileMode {
        match spread {
            usvg::SpreadMethod::Pad => skia_safe::TileMode::Clamp,
            usvg::SpreadMethod::Reflect => skia_safe::TileMode::Mirror,
            usvg::SpreadMethod::Repeat => skia_safe::TileMode::Repeat,
        }
    }

    /// Convert a gradient's stops into parallel Skia colour/offset arrays, with
    /// each stop's alpha pre-multiplied by the fill/stroke `opacity`. Colours are
    /// `Color4f` in the crate's linear-sRGB convention (channel / 255.0), the
    /// same mapping `paint_convert::to_color4f` uses.
    fn gradient_stops(stops: &[usvg::Stop], opacity: f32) -> (Vec<skia_safe::Color4f>, Vec<f32>) {
        let colors = stops
            .iter()
            .map(|s| {
                let c = s.color();
                let a = (s.opacity().get() * opacity).clamp(0.0, 1.0);
                skia_safe::Color4f::new(
                    f32::from(c.red) / 255.0,
                    f32::from(c.green) / 255.0,
                    f32::from(c.blue) / 255.0,
                    a,
                )
            })
            .collect();
        let positions = stops.iter().map(|s| s.offset().get()).collect();
        (colors, positions)
    }

    /// Assemble a `skia_safe::gradient::Gradient` from stop colours/positions and
    /// an SVG `spreadMethod` (the tile mode). Mirrors the construction in
    /// `paint_convert::apply_paint_source`.
    fn gradient_from<'a>(
        colors: &'a [skia_safe::Color4f],
        positions: &'a [f32],
        spread: usvg::SpreadMethod,
    ) -> skia_safe::gradient::Gradient<'a> {
        let grad_colors =
            skia_safe::gradient::Colors::new(colors, Some(positions), tile_mode(spread), None);
        skia_safe::gradient::Gradient::new(
            grad_colors,
            skia_safe::gradient::Interpolation::default(),
        )
    }

    /// Degenerate-gradient fallback: a gradient with fewer than two usable stops
    /// is not a ramp. Paint it with its single stop's colour (SVG's rule) if one
    /// exists, else skip.
    fn solid_from_first_stop(
        paint: &mut skia_safe::Paint,
        stops: &[usvg::Stop],
        opacity: f32,
    ) -> bool {
        match stops.first() {
            Some(s) => {
                let c = s.color();
                let a = (s.opacity().get() * opacity * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                set_solid(paint, Color::rgba(c.red, c.green, c.blue, a));
                true
            }
            None => false,
        }
    }

    /// Set `paint`'s shader (drawing enabled) or, if Skia rejected it as
    /// degenerate (`None`), report the paint as un-drawable.
    fn set_shader_or_skip(paint: &mut skia_safe::Paint, shader: Option<skia_safe::Shader>) -> bool {
        match shader {
            Some(s) => {
                paint.set_shader(Some(s));
                true
            }
            None => false,
        }
    }

    /// A skia `Matrix` from a `usvg::Transform` (row-major 2×3 affine).
    fn usvg_matrix(t: usvg::Transform) -> skia_safe::Matrix {
        skia_safe::Matrix::new_all(
            t.sx, t.kx, t.tx, // row 0
            t.ky, t.sy, t.ty, // row 1
            0.0, 0.0, 1.0,
        )
    }

    /// Intersect the canvas clip with a `usvg::ClipPath`'s geometry.
    ///
    /// The SVG clip region is the UNION of the clipPath's child shapes; they are
    /// accumulated (each as a fresh subpath) into a single non-zero-winding Skia
    /// path — transformed by the clipPath's own transform plus any nested group
    /// transforms — and intersected with the current clip. A nested `clip-path`
    /// on the clipPath itself intersects further (SVG intersection semantics).
    fn apply_clip_path(canvas: &skia_safe::Canvas, clip: &usvg::ClipPath) {
        let mut builder = skia_safe::PathBuilder::new();
        collect_clip_geometry(clip.root(), clip.transform(), &mut builder);
        let path = builder.detach();
        canvas.clip_path(&path, skia_safe::ClipOp::Intersect, true);
        if let Some(nested) = clip.clip_path() {
            apply_clip_path(canvas, nested);
        }
    }

    /// Accumulate every `Path` under a clipPath group into `builder` (one
    /// subpath each → union), transforming each point by the running transform
    /// (`base` pre-concatenated with descended group transforms).
    fn collect_clip_geometry(
        group: &usvg::Group,
        base: usvg::Transform,
        builder: &mut skia_safe::PathBuilder,
    ) {
        for node in group.children() {
            match node {
                usvg::Node::Path(p) => append_transformed_segments(builder, p.data(), base),
                usvg::Node::Group(g) => {
                    collect_clip_geometry(g, base.pre_concat(g.transform()), builder);
                }
                usvg::Node::Image(_) | usvg::Node::Text(_) => {}
            }
        }
    }

    /// Append `data`'s segments to `builder`, mapping each point through the
    /// affine `t` (so clip geometry lands in the clipped element's space).
    fn append_transformed_segments(
        builder: &mut skia_safe::PathBuilder,
        data: &usvg::tiny_skia_path::Path,
        t: usvg::Transform,
    ) {
        let map = |x: f32, y: f32| (t.sx * x + t.kx * y + t.tx, t.ky * x + t.sy * y + t.ty);
        for seg in data.segments() {
            match seg {
                usvg::tiny_skia_path::PathSegment::MoveTo(p) => {
                    builder.move_to(map(p.x, p.y));
                }
                usvg::tiny_skia_path::PathSegment::LineTo(p) => {
                    builder.line_to(map(p.x, p.y));
                }
                usvg::tiny_skia_path::PathSegment::QuadTo(p0, p1) => {
                    builder.quad_to(map(p0.x, p0.y), map(p1.x, p1.y));
                }
                usvg::tiny_skia_path::PathSegment::CubicTo(p0, p1, p2) => {
                    builder.cubic_to(map(p0.x, p0.y), map(p1.x, p1.y), map(p2.x, p2.y));
                }
                usvg::tiny_skia_path::PathSegment::Close => {
                    builder.close();
                }
            }
        }
    }

    /// Apply a `usvg::Transform` to the Skia canvas matrix.
    fn apply_transform(canvas: &skia_safe::Canvas, t: usvg::Transform) {
        let m = skia_safe::Matrix::new_all(
            t.sx, t.kx, t.tx, // row 0
            t.ky, t.sy, t.ty, // row 1
            0.0, 0.0, 1.0,
        );
        canvas.concat(&m);
    }

    /// Build a `skia_safe::Path` from a `tiny_skia_path::Path`, mapping each
    /// `PathSegment` 1:1 onto the Skia path builder. `PathBuilder` (not
    /// `Path::new`) is skia-safe's geometry entry point — the building methods
    /// live on the builder; it is finalized into a `Path` via `detach()`
    /// (mirrors the `SkiaPainter` clip-path builder precedent).
    fn build_skia_path(data: &usvg::tiny_skia_path::Path) -> skia_safe::Path {
        let mut builder = skia_safe::PathBuilder::new();
        for seg in data.segments() {
            match seg {
                usvg::tiny_skia_path::PathSegment::MoveTo(p) => {
                    builder.move_to((p.x, p.y));
                }
                usvg::tiny_skia_path::PathSegment::LineTo(p) => {
                    builder.line_to((p.x, p.y));
                }
                usvg::tiny_skia_path::PathSegment::QuadTo(p0, p1) => {
                    builder.quad_to((p0.x, p0.y), (p1.x, p1.y));
                }
                usvg::tiny_skia_path::PathSegment::CubicTo(p0, p1, p2) => {
                    builder.cubic_to((p0.x, p0.y), (p1.x, p1.y), (p2.x, p2.y));
                }
                usvg::tiny_skia_path::PathSegment::Close => {
                    builder.close();
                }
            }
        }
        builder.detach()
    }

    /// A fresh anti-aliased `skia_safe::Paint` with no colour/shader set yet —
    /// the base every fill/stroke starts from before [`set_solid`] or a shader
    /// is applied.
    fn base_paint() -> skia_safe::Paint {
        let mut paint = skia_safe::Paint::default();
        paint.set_anti_alias(true);
        paint
    }

    /// Set `paint`'s colour to an `openapp_paint::Color` (0xRRGGBBAA → `Color4f`
    /// per the crate's linear-sRGB convention, `paint_convert::to_color4f`) and
    /// clear any previously-set shader so a solid colour actually shows.
    fn set_solid(paint: &mut skia_safe::Paint, c: Color) {
        let c4f = skia_safe::Color4f::new(
            f32::from(c.r()) / 255.0,
            f32::from(c.g()) / 255.0,
            f32::from(c.b()) / 255.0,
            f32::from(c.a()) / 255.0,
        );
        paint.set_shader(None);
        paint.set_color4f(c4f, None);
    }

    impl Icon {
        /// Test-support render entry: rasterize at `(width, height,
        /// scale_factor)` THROUGH the per-`(size, scale_factor, tint)` cache
        /// (`Icon::rasterize`) and read the cached image back as canonical
        /// RGBA8 bytes (`[R, G, B, A]` per pixel, row-major,
        /// `device_w * 4`-byte rows).
        ///
        /// Returns `(device_w, device_h, rgba)`. Goes through the REAL cached
        /// rasterize path (so a cache hit on the second call returns the same
        /// image) which itself drives the REAL `render_to_canvas` walker — NOT
        /// a flag and NOT a bypass. Reads back via `Image::read_pixels` with an
        /// explicit `RGBA8888 / Unpremul` destination so the bytes are
        /// platform-independent (kN32 differs by arch), mirroring the golden
        /// harness's `surface_to_rgba` canonicalisation
        /// (`test_support/golden.rs`). This is the band-aid-immune observable
        /// the behavioral witness reads.
        ///
        /// Visibility: `pub` under `cfg(any(test, feature = "__test-support"))`
        /// per the crate's `*_for_test` precedent (`skia/painter.rs`); NOT part
        /// of the stable surface.
        #[cfg(any(test, feature = "__test-support"))]
        pub fn rasterize_to_rgba_for_test(
            &self,
            width: f32,
            height: f32,
            scale_factor: f32,
        ) -> Option<(u32, u32, Vec<u8>)> {
            // AS-AUTHORED entry (mirrors `rasterized_image`).
            let image = self.rasterize(width, height, scale_factor, self.authored_tint())?;
            self.read_image_rgba(image)
        }

        /// Test-support readback for the LADDER render entry: drive
        /// the SAME resolution + cache path as [`Icon::rasterized_image_or_tinted`]
        /// (via the shared `effective_tint` SSOT — NOT a reimplementation) and
        /// read the cached image back as canonical RGBA8. Same `(device_w,
        /// device_h, rgba)` shape and canonicalisation as
        /// [`Icon::rasterize_to_rgba_for_test`]. This is the band-aid-immune
        /// observable the fallback-tint behavioral witness reads.
        #[cfg(any(test, feature = "__test-support"))]
        pub fn rasterize_or_tinted_to_rgba_for_test(
            &self,
            width: f32,
            height: f32,
            scale_factor: f32,
            ink: IconInk,
        ) -> Option<(u32, u32, Vec<u8>)> {
            let image = self.rasterize(width, height, scale_factor, self.effective_tint(ink))?;
            self.read_image_rgba(image)
        }

        /// Read a rasterized `skia_safe::Image` back as canonical RGBA8 bytes
        /// (`[R, G, B, A]` per pixel, row-major, `device_w * 4`-byte rows).
        ///
        /// Shared readback tail for both __test-support entries. Reads via
        /// `Image::read_pixels` with an explicit `RGBA8888 / Unpremul`
        /// destination so the bytes are platform-independent (kN32 differs by
        /// arch), mirroring the golden harness's `surface_to_rgba`
        /// canonicalisation (`test_support/golden.rs`).
        #[cfg(any(test, feature = "__test-support"))]
        fn read_image_rgba(&self, image: skia_safe::Image) -> Option<(u32, u32, Vec<u8>)> {
            let device_w = image.width();
            let device_h = image.height();
            if device_w <= 0 || device_h <= 0 {
                return None;
            }
            let row_bytes = (device_w as usize) * 4;
            let mut rgba = vec![0u8; (device_h as usize) * row_bytes];
            let canonical = skia_safe::ImageInfo::new(
                (device_w, device_h),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Unpremul,
                None,
            );
            let read_ok = image.read_pixels(
                &canonical,
                &mut rgba,
                row_bytes,
                (0, 0),
                skia_safe::image::CachingHint::Disallow,
            );
            if !read_ok {
                return None;
            }
            Some((device_w as u32, device_h as u32, rgba))
        }

        /// **TEST-ONLY** — current number of cached `(size, scale_factor,
        /// tint)` rasters. The band-aid-immune observable for the bounded-LRU
        /// witness: after rasterizing far more distinct sizes than
        /// `RASTER_CACHE_CAPACITY`, an unbounded cache would report one entry
        /// per distinct size (the per-`Icon` leak), while the bounded LRU caps
        /// at the capacity. `len()` exists on both the pre-fix `HashMap` and
        /// the post-fix `LruCache`, so this probe is stable across a
        /// revert-replay of the conversion.
        ///
        /// Visibility mirrors [`Icon::rasterize_to_rgba_for_test`].
        #[cfg(any(test, feature = "__test-support"))]
        pub fn raster_cache_len_for_test(&self) -> usize {
            self.cache.borrow().len()
        }

        /// **TEST-ONLY** — whether a `(width, height, scale_factor)` raster is
        /// currently resident under the active tint. Used by the bounded-LRU
        /// witness to prove proper LRU semantics (the most-recent size is
        /// retained; an early, long-evicted size is gone) rather than a
        /// degenerate bound. Uses `iter()` (immutable — no LRU promotion, and
        /// present on both the pre-fix `HashMap` and post-fix `LruCache`), so
        /// the probe is likewise stable across a revert.
        #[cfg(any(test, feature = "__test-support"))]
        pub fn raster_cache_contains_for_test(
            &self,
            width: f32,
            height: f32,
            scale_factor: f32,
        ) -> bool {
            // Probe under the AS-AUTHORED effective tint — the bounded-LRU
            // witness rasterizes via `rasterize_to_rgba_for_test`, which keys on
            // exactly this.
            let key = self.raster_key_for(width, height, scale_factor, self.authored_tint());
            self.cache.borrow().iter().any(|(k, _)| *k == key)
        }
    }
}

// ── `not(skia)` compile-parity stubs (wasm compile-parity sweep).
//
// The rasterize entries exist with the SAME signatures as the Skia render
// path above and yield no image — downstream widget paint code (breadcrumb /
// button / toolbar / chip / tree …) compiles unmodified; icons simply do not
// blit without a raster backend. Mirrors the `Image` struct's own
// `not(skia)` arm. **Compile ≠ run:** behavior is "total, panic-free,
// degenerate" — do not pin tests to it.
#[cfg(not(feature = "skia"))]
impl Icon {
    /// Compile-parity stub of the Skia rasterize entry — there is no raster
    /// backend, so no image is produced.
    pub fn rasterized_image(
        &self,
        _width: f32,
        _height: f32,
        _scale_factor: f32,
    ) -> Option<crate::Image> {
        None
    }

    /// Compile-parity stub of the ladder rasterize entry — there is no raster
    /// backend, so no image is produced (the colour ladder is moot).
    pub fn rasterized_image_or_tinted(
        &self,
        _width: f32,
        _height: f32,
        _scale_factor: f32,
        _ink: IconInk,
    ) -> Option<crate::Image> {
        None
    }
}
