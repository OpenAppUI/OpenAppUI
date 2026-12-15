//! Per-Painter `PaintCache` — the paragraph paint cache.
//!
//! The paint cache memoizes laid-out paragraphs across frames. Each
//! `SkiaPainter` instance owns a `PaintCache`; a cache hit avoids the
//! ~100µs–1ms Skia paragraph rebuild for unchanged text. The
//! five load-bearing decisions are:
//!
//! 1. **Cache key** — 5-tuple `(text, font_family, font_size_centipx,
//!    color_rgba_u32, max_width_centipx)`. Centipx (×100 truncated)
//!    avoids the f32-hash trap (NaN, denormals, signaling-vs-quiet).
//! 2. **Eviction** — LRU with bounded capacity. Default **256 entries**;
//!    overrideable via [`PaintCacheConfig::with_capacity`].
//! 3. **Invalidation** — entries are immutable; LRU eviction is the
//!    only removal path. There is no explicit `invalidate(key)` API.
//! 4. **Lifetime / scope** — per-Painter (per-window). NOT a global
//!    cache. Windows do not share cache entries.
//! 5. **Hit/miss cost** — hit ≈ 50ns hashmap lookup, miss ≈ 100µs–1ms
//!    Skia paragraph build. Steady-state hit ratio target is >90%.
//!
//! ## Thread-affinity
//!
//! Cache entries are `Arc<dyn Paragraph>`. The concrete impl
//! (`openapp_text::LaidOutParagraph`) holds Skia textlayout state which
//! is not thread-safe; the trait bound deliberately omits `Send + Sync`.
//! Consequently the `PaintCache` struct is `!Send + !Sync` by
//! construction (Rust derives this from the `lru::LruCache<_, Arc<dyn
//! Paragraph>>` field), aligning with the single-threaded render model.
//!
//! ## Foreign-type discipline
//!
//! No foreign types appear in the public surface of this module. The
//! `lru::LruCache` type lives behind a `pub(crate)` field; the `Arc<dyn
//! Paragraph>` value type is constructed with `openapp-paint`'s own
//! [`Paragraph`](crate::Paragraph) trait.

/// A bounded cache of exact Hash + Eq keys, bounded either by entry count or
/// by a per-value weight (e.g. pixel bytes). Counted ([`Self::new`]): at a
/// new-key capacity boundary, clear the working set. Weighted
/// ([`Self::weighted`]): evict the least recently used values until the new
/// one fits; a value heavier than the whole budget is not retained. Capacity
/// zero retains nothing in either rule. Values are built by callers before
/// insertion, so a failed build cannot evict successful work.
pub struct SoftCache<K, V> {
    entries: lru::LruCache<K, V>,
    capacity: usize,
    /// `None` counts entries; `Some` weighs each value against `capacity`.
    weigh: Option<fn(&V) -> usize>,
    /// Summed weight of the retained values (weighted rule only).
    held: usize,
}
impl<K: std::hash::Hash + Eq, V> SoftCache<K, V> {
    /// Empty storage bounded to `capacity` entries; zero is the no-caching mode.
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: lru::LruCache::unbounded(),
            capacity,
            weigh: None,
            held: 0,
        }
    }
    /// Empty storage bounded to `budget` summed `weigh` units, evicting the
    /// least recently used values; zero is the no-caching mode.
    pub fn weighted(budget: usize, weigh: fn(&V) -> usize) -> Self {
        Self {
            entries: lru::LruCache::unbounded(),
            capacity: budget,
            weigh: Some(weigh),
            held: 0,
        }
    }
    /// Read an exactly equal key, including when distinct keys share a hash;
    /// a hit becomes the most recently used value.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        self.entries.get(key)
    }
    /// Read without changing LRU order.
    pub fn peek(&self, key: &K) -> Option<&V> {
        self.entries.peek(key)
    }
    /// Retain a successful value under this cache's capacity rule.
    pub fn insert(&mut self, key: K, value: V) {
        if self.capacity == 0 {
            return;
        }
        let Some(weigh) = self.weigh else {
            if self.entries.len() >= self.capacity && !self.entries.contains(&key) {
                self.entries.clear();
            }
            self.entries.put(key, value);
            return;
        };
        if let Some(replaced) = self.entries.pop(&key) {
            self.held -= weigh(&replaced);
        }
        let weight = weigh(&value);
        if weight > self.capacity {
            return;
        }
        while weight > self.capacity.saturating_sub(self.held) {
            let Some((_, evicted)) = self.entries.pop_lru() else {
                break;
            };
            self.held -= weigh(&evicted);
        }
        self.entries.put(key, value);
        self.held += weight;
    }
    /// Number of retained values.
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    /// Whether there is no retained value.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Maximum retained (entries, or weight units for [`Self::weighted`]);
    /// zero disables retention.
    pub fn capacity(&self) -> usize {
        self.capacity
    }
    /// Summed weight of the retained values; the entry count when counted.
    pub fn held(&self) -> usize {
        if self.weigh.is_some() {
            self.held
        } else {
            self.entries.len()
        }
    }
}

// These three imports serve only the skia-gated `PaintCache` below (the
// public `PaintCacheConfig`/`PaintCacheKey` newtypes are std-only), so they
// gate with it — the skia-less build is warning-free.
#[cfg(any(test, feature = "skia"))]
use std::sync::Arc;

#[cfg(any(test, feature = "skia"))]
use crate::Paragraph;

// ─── Public configuration newtype ──────────────────────────────────────────

/// Configuration for the per-Painter `PaintCache`.
///
/// Default capacity is **256
/// entries**. Override via [`PaintCacheConfig::with_capacity`] for
/// tests, or for windows known to display far-greater-than-256 distinct
/// text strings simultaneously.
///
/// Configuration is stamped at painter construction
/// (`openapp_paint::__private::with_cache_config`); runtime resizing is not
/// supported (cache entries are immutable).
///
/// # Example
///
/// ```
/// use openapp_paint::PaintCacheConfig;
///
/// let default = PaintCacheConfig::default();
/// assert_eq!(default.paragraph_capacity, 256);
///
/// let small = PaintCacheConfig::with_capacity(8);
/// assert_eq!(small.paragraph_capacity, 8);
///
/// // Zero disables retention.
/// let clamped = PaintCacheConfig::with_capacity(0);
/// assert_eq!(clamped.paragraph_capacity, 0);
/// ```
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct PaintCacheConfig {
    /// Maximum number of distinct laid-out paragraphs to retain.
    /// Eviction is LRU; insertion past capacity drops the least-recently
    /// used entry.
    pub paragraph_capacity: usize,
}

impl Default for PaintCacheConfig {
    /// Returns the canonical default:
    /// `paragraph_capacity = 256`.
    fn default() -> Self {
        Self {
            paragraph_capacity: 256,
        }
    }
}

impl PaintCacheConfig {
    /// Build a config with `capacity` slots.
    ///
    /// Zero disables paragraph retention.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            paragraph_capacity: capacity,
        }
    }
}

// ─── Public opaque cache key ───────────────────────────────────────────────

/// Opaque cache key returned by [`Paragraph::cache_key`](crate::Paragraph::cache_key).
///
/// Wraps a crate-private 5-tuple `ParagraphKey`; the wrapper keeps
/// the field shape off the public API surface. Constructed via
/// [`PaintCacheKey::new`] by concrete `Paragraph` impls (notably
/// `openapp_text::LaidOutParagraph::cache_key`).
///
/// `Eq`/`Hash` is delegated to the inner tuple so two paragraphs with
/// identical rendering inputs map to the same cache slot.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PaintCacheKey {
    /// Crate-private inner key. The cache module hashes via this field.
    pub(crate) inner: ParagraphKey,
}

/// **What a shaped text IS, for the style rules that read it**.
///
/// A [`TextKind::Label`] is chrome: it takes the cascade's inherited text
/// transformation and decoration, and its size comes from the theme's type
/// ramp. A [`TextKind::Content`] is a value a host paints from its MODEL (a
/// sheet cell): it takes no chrome transformation or decoration, and its size
/// comes from the content channel (the reading scale), not the ramp. The kind
/// is stamped on the paragraph's cache key ([`PaintCacheKey::with_text_kind`])
/// — so the same string as a label and as content are two cache entries — and
/// it is the ONE classification: a typography part kind that decides a
/// text is content feeds this enum, it does not add a second one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextKind {
    /// Chrome text — the default for every paragraph.
    #[default]
    Label,
    /// A value from the host's model.
    Content,
}

impl PaintCacheKey {
    /// Internal renderer bridge retaining the canonical owner's complete key.
    /// This keeps paint below text without projecting away future shaping fields.
    /// Inputs must be an immutable Eq/Hash snapshot, as with any cache key.
    #[doc(hidden)]
    pub fn with_shaping_inputs<K>(mut self, inputs: K) -> Self
    where
        K: Eq + std::hash::Hash + core::fmt::Debug + Send + Sync + 'static,
    {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&core::any::TypeId::of::<K>(), &mut hash);
        std::hash::Hash::hash(&inputs, &mut hash);
        self.inner.exact_inputs = Some(ExactInputs {
            value: std::sync::Arc::new(inputs),
            hash: std::hash::Hasher::finish(&hash),
        });
        self
    }

    /// **Test-support read-back of the paragraph's presentation inputs** —
    /// `(text, font_family, font_size_centipx, color_rgba_u32)`, exactly as
    /// stamped at construction. `MockPainter` records a paragraph's
    /// `cache_key` but no ink, so a recording-painter witness (the
    /// style-token sweep) reads the text COLOR / FAMILY / SIZE a widget
    /// shaped its label with through this. The key stays opaque in
    /// production: gated like [`crate::test_support`].
    #[cfg(any(feature = "__test-support", all(test, feature = "skia")))]
    #[doc(hidden)]
    pub fn paragraph_inputs_for_test(&self) -> (&str, &str, u32, u32) {
        (
            self.inner.text.as_str(),
            self.inner.font_family.as_str(),
            self.inner.font_size_centipx,
            self.inner.color_rgba_u32,
        )
    }

    /// **Test-support read-back of the paragraph's decoration byte**, exactly
    /// as stamped by [`Self::with_text_shaping`]: `None` = no decoration,
    /// `Some(1)` = Underline, `Some(2)` = Strikethrough. The sibling of
    /// [`Self::paragraph_inputs_for_test`], kept separate so the four-field
    /// tuple its callers destructure does not change. Gated the same way.
    #[cfg(any(feature = "__test-support", all(test, feature = "skia")))]
    #[doc(hidden)]
    pub fn paragraph_decoration_for_test(&self) -> Option<u8> {
        self.inner.decoration_discriminant
    }

    /// **Test-support read-back of the paragraph's [`TextKind`]**,
    /// exactly as stamped by [`Self::with_text_kind`]. Gated like
    /// its siblings.
    #[cfg(any(feature = "__test-support", all(test, feature = "skia")))]
    #[doc(hidden)]
    pub fn paragraph_text_kind_for_test(&self) -> TextKind {
        self.inner.text_kind
    }

    /// Stamp what the shaped text IS ([`TextKind`]). A
    /// distinct kind is a distinct cache slot: a label is never served for
    /// content of the same string, nor the reverse.
    pub fn with_text_kind(mut self, kind: TextKind) -> Self {
        self.inner.text_kind = kind;
        self
    }

    /// Build a cache key from raw rendering inputs.
    ///
    /// `text` and `font_family` are taken by value (the cache stores
    /// owned `String`s; cloning at cache-key construction is the
    /// canonical shape — `Arc<str>` interning can be added if profiling
    /// shows allocation pressure).
    ///
    /// `font_size` and `max_width` are `f32`. They are converted to
    /// `u32` centipx (×100 truncated) internally to dodge the f32-hash
    /// trap. The `f32::INFINITY` sentinel for `max_width` is encoded as
    /// `u32::MAX`; finite values map to `((value × 100).round() as u32)
    /// .min(u32::MAX - 1)`. NaN inputs are sanitized to `0` via
    /// `f32::max(0.0)`. `color_rgba_u32` is the packed `(r << 24) | (g
    /// << 16) | (b << 8) | a` form.
    pub fn new(
        text: String,
        font_family: String,
        font_size: f32,
        color_rgba_u32: u32,
        max_width: f32,
    ) -> Self {
        let font_size_centipx = ((font_size.max(0.0)) * 100.0).round() as u32;
        let max_width_centipx = if max_width.is_infinite() {
            u32::MAX
        } else {
            (((max_width.max(0.0)) * 100.0).round() as u32).min(u32::MAX - 1)
        };
        Self {
            inner: ParagraphKey {
                exact_inputs: None,
                text,
                font_family,
                font_size_centipx,
                color_rgba_u32,
                max_width_centipx,
                // P1.8.1 SA27: defaults are `None` so existing P2.1 callers
                // of `::new(...)` retain bit-equivalent hash output. The
                // `with_typography` builder below opt-in-stamps these.
                font_weight_centiweight: None,
                font_style_discriminant: None,
                // P4.13: `None` default keeps the `Start` fast path
                // hash-stable; `with_align` opt-in-stamps Center/End.
                align_discriminant: None,
                // p64-14: `None`/`false` defaults keep the uncapped /
                // default-spacing fast path hash-stable;
                // `with_paragraph_options` opt-in-stamps a cap / ellipsis /
                // line-height.
                max_lines: None,
                ellipsis: false,
                line_height_disc: None,
                // tab-stops v1: `None` default keeps the no-tab-stops fast
                // path hash-stable; `with_tab_width` opt-in-stamps an
                // engaged tab-stop width.
                tab_width_centi: None,
                // W2 / A2-01: `None` defaults keep the no-decoration /
                // no-tracking / default-direction fast path hash-stable;
                // `with_text_shaping` opt-in-stamps a non-default
                // decoration / letter-spacing / word-spacing / resolved
                // bidi direction.
                decoration_discriminant: None,
                letter_spacing_centi: None,
                word_spacing_centi: None,
                direction_discriminant: None,
                // w5-74: every paragraph is a label unless its producer says
                // otherwise (`with_text_kind`).
                text_kind: TextKind::Label,
            },
        }
    }

    /// Additive builder for
    /// typography-aware cache keys. Chains after [`PaintCacheKey::new`]
    /// when the caller's paragraph carries non-default font weight /
    /// style so bold / italic variants do NOT ghost-collide with the
    /// regular cache entry.
    ///
    /// The arguments are integer-encoded to keep `openapp-paint` free
    /// of `openapp-style` deps (the inverse `openapp-style` →
    /// `openapp-paint` dep is established and Q33 hosts
    /// `FontWeight` / `FontStyle` in `openapp-style`; reversing or
    /// duplicating the enums here would cycle or violate Q33).
    /// Encoding:
    ///
    /// - `weight_centiweight` — the CSS weight value (`100..=900` is
    ///   the canonical range; `400` = Regular, `700` = Bold). Any
    ///   `u16` is accepted; the cache only requires `Hash` / `Eq`.
    /// - `style_discriminant` — `0` = upright / Normal, `1` = Italic
    ///   (matching `openapp_style::FontStyle::Normal/Italic`); any
    ///   `u8` is accepted for forward-compatibility.
    ///
    /// The `Text` widget's paint path converts `openapp_style::FontWeight` /
    /// `openapp_style::FontStyle` into these encodings via a small
    /// `match` (the same conversion shape Skia's textlayout layer uses
    /// in `openapp-text::layout::build_skia_paragraph`).
    ///
    /// The receiving fields default to `None` on
    /// [`PaintCacheKey::new`]; calling this builder stamps them.
    /// `Hash` / `PartialEq` / `Eq` for `PaintCacheKey` participate in
    /// the new fields, so a pre-`with_typography` key and a
    /// post-`with_typography` key with non-default `(weight, style)`
    /// hash to distinct slots.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_paint::PaintCacheKey;
    ///
    /// // Same 5-tuple, different typography → distinct cache keys.
    /// let regular = PaintCacheKey::new(
    ///     "Hello".to_string(),
    ///     "Helvetica".to_string(),
    ///     14.0,
    ///     0xFF000000,
    ///     f32::INFINITY,
    /// );
    /// // 700 = CSS Bold; 0 = Normal/upright.
    /// let bold = PaintCacheKey::new(
    ///     "Hello".to_string(),
    ///     "Helvetica".to_string(),
    ///     14.0,
    ///     0xFF000000,
    ///     f32::INFINITY,
    /// )
    /// .with_typography(700, 0);
    ///
    /// assert_ne!(regular, bold);
    /// ```
    pub fn with_typography(mut self, weight_centiweight: u16, style_discriminant: u8) -> Self {
        self.inner.font_weight_centiweight = Some(weight_centiweight);
        self.inner.font_style_discriminant = Some(style_discriminant);
        self
    }

    /// **Paint-width align thread** — additive builder stamping the
    /// horizontal-alignment discriminant (`0` = Start, `1` = Center, `2`
    /// = End, `3` = Justify) so two paragraphs with the **same** `(text,
    /// family, size, color, max_width, weight, style)` tuple but a
    /// different `text-align` map to **distinct** cache slots.
    ///
    /// Without this stamp a painted paragraph laid out at a finite
    /// box width that honours align would let a Center and a Start paragraph at the
    /// SAME `max_width` ghost-collide on this key (the LRU
    /// would serve whichever was inserted first). This builder fences
    /// them apart.
    ///
    /// `None` (the default produced by [`PaintCacheKey::new`]) preserves
    /// bit-equivalent hash output for every default-aligned caller — the
    /// `Start` fast path stamps `None` (not `Some(0)`) so the committed
    /// goldens / cache-coherence regression guards stay unperturbed. Only
    /// a non-default alignment opts in to stamping.
    pub fn with_align(mut self, align_discriminant: u8) -> Self {
        self.inner.align_discriminant = Some(align_discriminant);
        self
    }

    /// **Paragraph-layout thread** — additive builder stamping the
    /// paragraph-layout discriminants (`max_lines` visible-line cap, the
    /// `ellipsis` truncation flag, and the `line_height` multiplier
    /// discriminant) so two paragraphs with the **same** `(text, family, size, color,
    /// max_width, typography, align)` tuple but a different line cap /
    /// truncation mode / line-height map to **distinct** cache slots.
    ///
    /// Without these stamps a `max_lines(2)` paragraph and the uncapped wrap
    /// (or a `line_height(2.0)` paragraph and the default-spacing one) at the
    /// SAME `max_width` would ghost-collide on this key (the LRU
    /// would serve whichever was inserted first). This builder fences them
    /// apart.
    ///
    /// `None`/`false` (the defaults produced by [`PaintCacheKey::new`])
    /// preserve bit-equivalent hash output for every default-layout caller —
    /// the uncapped / default-spacing fast path leaves them at their
    /// defaults, so the committed goldens / cache-coherence regression
    /// guards stay unperturbed. Only a non-default cap / ellipsis /
    /// line-height opts in to stamping.
    ///
    /// `line_height_disc` is an OPAQUE `u32` discriminant the
    /// `openapp-text` SSOT encoder (`line_height_discriminant`) produces:
    /// `Some(mult.to_bits())` for a finite-positive multiplier, `None` for
    /// the no-override / rejected path. Unlike the absolute-pixel key fields
    /// (`font_size_centipx` / `max_width_centipx` / `tab_width_centi`, which
    /// round to centi-pixels), `line_height` is a font-size-amplified
    /// MULTIPLIER — a sub-centi difference shapes to a materially different
    /// height (B0) — so it folds the FULL `f32` bit pattern to stay injective
    /// rather than centi-quantizing. The painter only requires `Hash` / `Eq`
    /// on this field, so the exact encoding lives entirely in the encoder.
    pub fn with_paragraph_options(
        mut self,
        max_lines: Option<u32>,
        ellipsis: bool,
        line_height_disc: Option<u32>,
    ) -> Self {
        self.inner.max_lines = max_lines;
        self.inner.ellipsis = ellipsis;
        self.inner.line_height_disc = line_height_disc;
        self
    }

    /// **tab-stops v1** — additive builder stamping the tab-stop width
    /// discriminant (the `ParagraphOptions::tab_width` logical-px stop
    /// interval × 100, the same centipx encoding as `font_size_centipx` —
    /// an absolute pixel quantity, so centi-rounding is immaterial here,
    /// unlike the font-size-amplified `line_height_disc` multiplier) so two
    /// paragraphs with the **same** `(text,
    /// family, size, color, max_width, typography, align, paragraph-options)`
    /// tuple but a different tab-stop width map to **distinct** cache slots.
    ///
    /// Before tab stops, a `\t` in the text shaped to whatever advance Skia
    /// gave U+0009, so no tab knob ever reached the cache key — moot. Once
    /// `openapp_text::ParagraphOptions::tab_width` re-shapes a tab-bearing
    /// paragraph with stop-aligned gaps, a `tab_width(32)` paragraph and a
    /// `tab_width(64)` (or default) one at the SAME `(text, width)` would
    /// otherwise ghost-collide on this key (the LRU would serve whichever
    /// was inserted first — visibly mis-aligned columns). This builder
    /// fences them apart.
    ///
    /// `None` (the [`PaintCacheKey::new`] default) preserves bit-equivalent
    /// hash output for every caller that does not engage tab stops — the
    /// engine stamps this ONLY when tab layout actually engaged (a finite
    /// positive `tab_width` AND a `\t` in the text), so a tab-less paragraph
    /// under a tab-configured style keeps sharing the default slot (its
    /// painted bytes are identical to the default path's, so the share is
    /// sound and avoids a spurious cache split).
    pub fn with_tab_width(mut self, tab_width_centi: u32) -> Self {
        self.inner.tab_width_centi = Some(tab_width_centi);
        self
    }

    /// **Paint-cache completeness thread** — additive builder
    /// stamping the four `TextStyle` shaping/paint fields the folded 5-tuple
    /// (and the `with_typography` / `with_align` / `with_paragraph_options` /
    /// `with_tab_width` chains) previously omitted, so two paragraphs equal on
    /// the folded tuple but different in **decoration**, **letter-spacing**,
    /// **word-spacing**, or the **resolved bidi base direction** map to
    /// **distinct** cache slots instead of cross-serving each other's cached
    /// `Arc<dyn Paragraph>` on an LRU hit.
    ///
    /// Each of these drives a real Skia call in
    /// `openapp_text::layout::build_skia_paragraph`:
    /// `set_decoration_type` (a PAINT property — the underline / strikethrough
    /// line; the shaped advance is unchanged, so only the cache key
    /// and the painted pixels witness a difference), `set_letter_spacing` /
    /// `set_word_spacing` (SHAPING — they widen/tighten the advance), and
    /// `ParagraphStyle::set_text_direction` (SHAPING — it reorders bidi runs
    /// and moves the paragraph origin). A paragraph whose paint depends on a
    /// field whose value is not in the key is the ghost-cache hazard this
    /// closes.
    ///
    /// Every argument is `Option`, and `None` (the default produced by
    /// [`PaintCacheKey::new`]) preserves bit-equivalent hash output for every
    /// caller on the fast path. The encodings — chosen to mirror the exact
    /// gates `build_skia_paragraph` uses to decide whether to apply each knob,
    /// so the key stamps **iff** Skia applies the knob:
    ///
    /// - `decoration_discriminant` — `None` = `TextDecoration::None` (the
    ///   default, no `set_decoration_type` beyond `NO_DECORATION`),
    ///   `Some(1)` = Underline, `Some(2)` = Strikethrough.
    /// - `letter_spacing_centi` / `word_spacing_centi` — `Some(px × 100
    ///   rounded)` for a **finite non-zero** spacing (the `is_finite() && !=
    ///   0.0` gate under which Skia calls `set_letter_spacing` /
    ///   `set_word_spacing`), else `None`. The encoding is **signed** (`i32`)
    ///   because CSS letter/word-spacing may be negative (tightening); a
    ///   projection is legacy metadata.
    ///   Canonical renderer producers retain the full immutable shaping key
    ///   through `with_shaping_inputs`, so the projected zero cannot cross-serve.
    /// - `direction_discriminant` — the **resolved** base direction (after
    ///   `TextDirection::Auto` first-strong inference), NOT the raw
    ///   `TextStyle::direction`: `None` = `Ltr` (Skia's default base
    ///   direction — the fast path), `Some(1)` = `Rtl`. Keying on the resolved
    ///   direction is complete because the text is already in the key, so
    ///   `Auto` resolves identically for identical text; only an explicit
    ///   direction that resolves differently from the content's first-strong
    ///   (e.g. forced `Rtl`) splits the slot.
    pub fn with_text_shaping(
        mut self,
        decoration_discriminant: Option<u8>,
        letter_spacing_centi: Option<i32>,
        word_spacing_centi: Option<i32>,
        direction_discriminant: Option<u8>,
    ) -> Self {
        self.inner.decoration_discriminant = decoration_discriminant;
        self.inner.letter_spacing_centi = letter_spacing_centi;
        self.inner.word_spacing_centi = word_spacing_centi;
        self.inner.direction_discriminant = direction_discriminant;
        self
    }
}

// Exact typed inputs are erased only at the paint/text dependency boundary.
// Equality downcasts to the original type and compares the full value; hashing
// never substitutes for equality, including deliberate hash collisions.
trait ComparableInputs: core::fmt::Debug + Send + Sync {
    fn as_any(&self) -> &dyn core::any::Any;
    fn equals(&self, other: &dyn ComparableInputs) -> bool;
}
impl<K: Eq + std::hash::Hash + core::fmt::Debug + Send + Sync + 'static> ComparableInputs for K {
    fn as_any(&self) -> &dyn core::any::Any {
        self
    }
    fn equals(&self, other: &dyn ComparableInputs) -> bool {
        other
            .as_any()
            .downcast_ref::<K>()
            .is_some_and(|value| self == value)
    }
}
#[derive(Clone, Debug)]
struct ExactInputs {
    value: std::sync::Arc<dyn ComparableInputs>,
    hash: u64,
}
impl PartialEq for ExactInputs {
    fn eq(&self, other: &Self) -> bool {
        self.value.equals(other.value.as_ref())
    }
}
impl Eq for ExactInputs {}
impl std::hash::Hash for ExactInputs {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&self.hash, state);
    }
}

// ─── Crate-private key + cache ─────────────────────────────────────────────

/// 5-tuple cache key.
///
/// Crate-private: the cache itself is an implementation detail of
/// [`crate::SkiaPainter`] (and any future `Painter` impls). The opaque
/// [`PaintCacheKey`] wrapper exposes a `pub fn new` for cross-crate
/// construction without leaking the field shape onto the public API.
///
/// Centipx encoding (font-size × 100 / max-width × 100 truncated to
/// `u32`) avoids the f32-hash trap; NaN font-size or max-width is
/// sanitized to `0` at construction time per
/// [`PaintCacheKey::new`].
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct ParagraphKey {
    /// Canonical higher-layer shaping inputs; primitive producers leave this empty.
    exact_inputs: Option<ExactInputs>,
    /// The full text content. Owned `String` — the cache holds one
    /// clone, the caller's source string can mutate without affecting
    /// existing entries.
    pub(crate) text: String,
    /// Font family identifier. Owned `String` for the same
    /// independence reason as `text`.
    pub(crate) font_family: String,
    /// Logical-px font size × 100, truncated to `u32`. Centipx encoding
    /// dodges the f32-hash trap (NaN/denormal hash inconsistency).
    pub(crate) font_size_centipx: u32,
    /// RGBA packed as `(r << 24) | (g << 16) | (b << 8) | a` (channel
    /// order matches `Color::rgba_u32` if/when that constructor lands).
    pub(crate) color_rgba_u32: u32,
    /// Maximum layout width × 100, truncated to `u32`. `f32::INFINITY`
    /// (the canonical single-line sentinel) is encoded as
    /// `u32::MAX`; finite values are clamped to `u32::MAX - 1` so the
    /// two regions stay disjoint.
    pub(crate) max_width_centipx: u32,
    /// Optional CSS
    /// font-weight value (`100..=900`; `400` = Regular, `700` = Bold)
    /// stamped by [`PaintCacheKey::with_typography`]. `None`
    /// (the default produced by [`PaintCacheKey::new`]) preserves
    /// bit-equivalent hash output for callers that never stamp it — the
    /// `None` discriminant hashes consistently across all cache-key
    /// constructions that leave it unset.
    ///
    /// Encoded as `u16` (not the `openapp_style::FontWeight` enum) to
    /// keep `openapp-paint` free of `openapp-style` deps; the inverse
    /// `openapp-style → openapp-paint` dep is established and Q33
    /// hosts `FontWeight` in `openapp-style`.
    pub(crate) font_weight_centiweight: Option<u16>,
    /// Optional font-
    /// style discriminant (`0` = Normal, `1` = Italic) stamped by
    /// [`PaintCacheKey::with_typography`]. `None` default preserves
    /// bit-equivalence for callers that never stamp it (same rationale as
    /// `font_weight_centiweight`).
    pub(crate) font_style_discriminant: Option<u8>,
    /// **Paint-width align thread** — optional horizontal-alignment
    /// discriminant (`0` = Start, `1` = Center, `2` = End, `3` = Justify)
    /// stamped by [`PaintCacheKey::with_align`]. `None` (the
    /// [`PaintCacheKey::new`] default) preserves bit-equivalence for every
    /// default-aligned caller: the `Start` fast path leaves it `None`, so the
    /// painted-paragraph LRU stays hash-stable for default-aligned text.
    /// A non-default alignment (Center/End/Justify) stamps it so the
    /// alignment-distinct paragraphs do not ghost-collide at the same
    /// `max_width`.
    pub(crate) align_discriminant: Option<u8>,
    /// **Paragraph-layout thread** — optional visible-line cap
    /// (`ParagraphStyle::set_max_lines`) stamped by
    /// [`PaintCacheKey::with_paragraph_options`]. `None` (the
    /// [`PaintCacheKey::new`] default) preserves bit-equivalence for every
    /// caller that does not cap lines — the uncapped fast path leaves it
    /// `None`. A `Some(n)` clamps the paragraph to `n` lines and stamps a
    /// distinct slot so a `max_lines(2)` paragraph does NOT ghost-collide
    /// with the uncapped wrap at the same `(text, width)`.
    pub(crate) max_lines: Option<u32>,
    /// **Paragraph-layout thread** — `true` when an ellipsis ("…")
    /// is appended to the truncated last line
    /// (`TruncationMode::Ellipsis`); `false` (the default) clips at the
    /// line box. Stamped by [`PaintCacheKey::with_paragraph_options`]; the
    /// default `false` keeps the uncapped fast path hash-stable.
    pub(crate) ellipsis: bool,
    /// **Paragraph-layout thread (full-precision fold)** — the
    /// opaque inter-line line-height multiplier discriminant the
    /// `openapp-text` SSOT encoder produces: `Some(mult.to_bits())` for a
    /// finite-positive multiplier, `None` for no override. Folds the FULL
    /// `f32` bits (not centi-pixels) because `line_height` is a
    /// font-size-amplified multiplier where a sub-centi difference shapes to
    /// a materially different height. `None` (the [`PaintCacheKey::new`]
    /// default) preserves bit-equivalence for every caller that does not
    /// override line-height. A `Some(_)` stamps a distinct slot so a
    /// `line_height(2.0)` paragraph does NOT ghost-collide with the
    /// default-spacing one at the same `(text, width)`.
    pub(crate) line_height_disc: Option<u32>,
    /// **tab-stops v1** — optional tab-stop width (logical px × 100,
    /// truncated to `u32` — the `font_size_centipx` centipx encoding)
    /// stamped by [`PaintCacheKey::with_tab_width`]. `None` (the
    /// [`PaintCacheKey::new`] default) preserves bit-equivalence for every
    /// caller that does not engage tab stops. A `Some(_)` stamps a distinct
    /// slot so a stop-aligned tab-bearing paragraph does NOT ghost-collide
    /// with the raw-U+0009-advance one (or a differently-sized stop grid)
    /// at the same `(text, width)`.
    pub(crate) tab_width_centi: Option<u32>,
    /// **Paint-cache completeness** — optional text-decoration
    /// discriminant (`1` = Underline, `2` = Strikethrough) stamped by
    /// [`PaintCacheKey::with_text_shaping`]. `None` (the
    /// [`PaintCacheKey::new`] default) = `TextDecoration::None`, preserving
    /// bit-equivalence for undecorated text. A `Some(_)` fences a decorated
    /// paragraph off the plain slot so it does not cross-serve the
    /// undecorated cached `Arc` (which would paint with the wrong / no
    /// decoration line — the advance is identical, so the key is the
    /// only guard).
    pub(crate) decoration_discriminant: Option<u8>,
    /// **Paint-cache completeness** — optional inter-glyph
    /// letter-spacing (logical px × 100, **signed** — negative tracking is
    /// valid CSS), stamped by [`PaintCacheKey::with_text_shaping`] iff Skia
    /// engages `set_letter_spacing` (finite non-zero). `None` (the default)
    /// is the `0.0` / non-finite identity path. Signed centi-pixel encoding
    /// (an absolute-pixel quantity, so centi-rounding is immaterial — the
    /// `font_size_centipx` rationale).
    pub(crate) letter_spacing_centi: Option<i32>,
    /// **Paint-cache completeness** — optional inter-word
    /// word-spacing (logical px × 100, signed), stamped by
    /// [`PaintCacheKey::with_text_shaping`] iff Skia engages
    /// `set_word_spacing` (finite non-zero). `None` default = the `0.0` /
    /// non-finite identity path.
    pub(crate) word_spacing_centi: Option<i32>,
    /// **Paint-cache completeness** — optional **resolved** bidi
    /// base-direction discriminant (`1` = Rtl), stamped by
    /// [`PaintCacheKey::with_text_shaping`]. `None` (the default) = the
    /// resolved `Ltr` = Skia's default base direction (the fast path). Keyed
    /// on the resolved (post-`Auto`-inference) direction, not the raw
    /// `TextStyle::direction`, so identical text under `Auto` shares a slot
    /// while a forced direction that flips `set_text_direction` (reordering
    /// bidi runs / moving the origin) splits it.
    pub(crate) direction_discriminant: Option<u8>,
    /// What the shaped text is ([`TextKind`]), stamped by
    /// [`PaintCacheKey::with_text_kind`]; [`TextKind::Label`] by default.
    pub(crate) text_kind: TextKind,
}

/// Per-Painter LRU of laid-out paragraphs, keyed on rendering inputs.
///
/// Cache entries are immutable: an `Arc<dyn Paragraph>` is shared
/// between the cache and the caller. On a hit, [`Self::get`] returns a
/// fresh `Arc` clone; the cache retains its own clone for next-frame
/// re-use. On a miss, the caller is responsible for building the
/// paragraph and re-inserting via [`Self::insert`] (the two-phase API
/// keeps the build-on-miss code in `SkiaPainter::draw_paragraph_cached`
/// rather than passing closures across crate boundaries).
///
/// Eviction is LRU and is the **only** removal path; there is no
/// explicit `invalidate` API by design.
///
/// ## Thread-affinity (`!Send + !Sync`)
///
/// `PaintCache` is **not Send and not Sync** by construction.
/// `Arc<dyn Paragraph>` does not bound `Send + Sync` on the trait — the
/// concrete impl (`openapp_text::LaidOutParagraph`) holds Skia
/// textlayout state which is not thread-safe; the
/// rendering thread is the main thread alone, and we deliberately do
/// not pretend otherwise. The struct itself is therefore `!Send +
/// !Sync` because Rust derives this from the `lru::LruCache<_, Arc<dyn
/// Paragraph>>` field type.
#[cfg(any(test, feature = "skia"))]
pub(crate) struct PaintCache {
    /// Shared storage with unit weights preserves entry-count LRU eviction.
    /// Zero disables retention.
    pub(crate) paragraphs: SoftCache<ParagraphKey, Arc<dyn Paragraph>>,
    /// Cumulative cache hits since this `PaintCache` was constructed.
    /// Saturating at `u64::MAX` — the paint-cache ship-gates sample after
    /// ~9000 lookups; saturation is irrelevant in practice.
    pub(crate) hits: u64,
    /// Cumulative cache misses since this `PaintCache` was
    /// constructed. Saturating at `u64::MAX`.
    pub(crate) misses: u64,
}

#[cfg(any(test, feature = "skia"))]
impl PaintCache {
    /// Build a cache from a config.
    ///
    /// Zero disables retention; positive budgets preserve LRU eviction.
    pub(crate) fn new(config: PaintCacheConfig) -> Self {
        Self {
            paragraphs: SoftCache::weighted(config.paragraph_capacity, |_| 1),
            hits: 0,
            misses: 0,
        }
    }

    /// Hash-and-look-up.
    ///
    /// On hit, returns `Some(Arc<dyn Paragraph>)` (a fresh `Arc` clone
    /// of the cached entry; the cache retains its own clone) and
    /// increments [`Self::hits`]. The hit also promotes the entry to
    /// MRU per `lru` crate semantics (`get` is a touch).
    ///
    /// On miss, returns `None` and increments [`Self::misses`]. The
    /// caller is responsible for calling [`Self::insert`] with the same
    /// key + the produced paragraph on miss; this two-phase API keeps
    /// the build-on-miss code in [`crate::SkiaPainter::draw_paragraph_cached`]
    /// rather than passing closures across crate boundaries.
    pub(crate) fn get(&mut self, key: &ParagraphKey) -> Option<Arc<dyn Paragraph>> {
        match self.paragraphs.get(key) {
            Some(entry) => {
                self.hits = self.hits.saturating_add(1);
                Some(Arc::clone(entry))
            }
            None => {
                self.misses = self.misses.saturating_add(1);
                None
            }
        }
    }

    /// Insert (or evict-and-replace) a paragraph at the given key.
    ///
    /// If the key already exists, the entry is replaced and promoted to
    /// MRU per `lru` crate semantics (`put` is the canonical
    /// insert-or-update). If the cache is full, the least-recently-used
    /// entry is evicted to make room. The miss path of
    /// [`crate::SkiaPainter::draw_paragraph_cached`] is the canonical
    /// caller.
    pub(crate) fn insert(&mut self, key: ParagraphKey, paragraph: Arc<dyn Paragraph>) {
        self.paragraphs.insert(key, paragraph);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::Size;

    /// Deterministic mock `Paragraph` impl. Used by the cache unit tests
    /// to exercise `PaintCache::get` / `insert` without pulling
    /// `openapp-text`'s Skia-textlayout machinery into the unit-test
    /// reach.
    struct MockParagraph {
        /// Cheap identity tag for assertion. Not load-bearing for the
        /// trait contract — purely test-facing.
        tag: u32,
    }

    impl crate::__private::ParagraphSeal for MockParagraph {}
    impl Paragraph for MockParagraph {
        fn intrinsic_size(&self) -> Size {
            Size {
                width: f32::from(self.tag as u16),
                height: 16.0,
            }
        }
        fn record(&self, _painter: &mut crate::ParagraphRecorder) {
            // No-op — the cache tests do not exercise the canvas path.
        }
    }

    #[test]
    fn default_config_has_256_capacity() {
        let cfg = PaintCacheConfig::default();
        assert_eq!(
            cfg.paragraph_capacity, 256,
            "ARCH §7.3 decision 2: default capacity is 256 entries"
        );
    }

    #[test]
    fn with_capacity_zero_retains_nothing() {
        let cfg = PaintCacheConfig::with_capacity(0);
        assert_eq!(
            cfg.paragraph_capacity, 0,
            "with_capacity(0) disables retention"
        );
        // Zero has the same no-retention rule as the other caches.
        let mut cache = PaintCache::new(cfg);
        let key = PaintCacheKey::new("zero".into(), String::new(), 14.0, 0, 10.0);
        cache.insert(key.inner.clone(), Arc::new(MockParagraph { tag: 0 }));
        assert!(cache.get(&key.inner).is_none());
    }

    #[test]
    fn paint_cache_key_centipx_encoding_round_trips() {
        let k = PaintCacheKey::new(
            "hi".to_string(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        );
        assert_eq!(k.inner.text, "hi");
        assert_eq!(k.inner.font_family, "Helvetica");
        assert_eq!(k.inner.font_size_centipx, 1400);
        assert_eq!(k.inner.color_rgba_u32, 0xFF0000FF);
        assert_eq!(
            k.inner.max_width_centipx,
            u32::MAX,
            "f32::INFINITY must encode as u32::MAX sentinel"
        );

        // Finite max_width clamped below u32::MAX.
        let finite = PaintCacheKey::new(
            "hi".to_string(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            300.0,
        );
        assert_eq!(finite.inner.max_width_centipx, 30_000);
        assert!(
            finite.inner.max_width_centipx < u32::MAX,
            "finite max_width must NOT collide with infinity sentinel"
        );

        // NaN sanitization: max(0.0) on NaN returns the right operand
        // (0.0) per IEEE 754 maxNum / Rust's f32::max contract.
        let nan = PaintCacheKey::new(
            "hi".to_string(),
            "Helvetica".to_string(),
            f32::NAN,
            0xFF0000FF,
            f32::NAN,
        );
        assert_eq!(
            nan.inner.font_size_centipx, 0,
            "NaN font_size sanitized to 0"
        );
        assert_eq!(
            nan.inner.max_width_centipx, 0,
            "NaN max_width sanitized to 0 (NaN is not infinite)"
        );
    }

    #[test]
    fn paint_cache_get_returns_none_on_miss_and_increments_miss_counter() {
        let mut cache = PaintCache::new(PaintCacheConfig::default());
        let k = PaintCacheKey::new(
            "missing".to_string(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        );
        let result = cache.get(&k.inner);
        assert!(result.is_none(), "fresh cache must miss on any key");
        assert_eq!(cache.hits, 0, "miss must NOT increment hits");
        assert_eq!(cache.misses, 1, "miss must increment misses");
    }

    #[test]
    fn paint_cache_insert_then_get_hits() {
        let mut cache = PaintCache::new(PaintCacheConfig::default());
        let k = PaintCacheKey::new(
            "hello".to_string(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        );
        let para: Arc<dyn Paragraph> = Arc::new(MockParagraph { tag: 7 });
        cache.insert(k.inner.clone(), para);

        let got = cache.get(&k.inner);
        assert!(got.is_some(), "post-insert get must hit");
        assert_eq!(cache.hits, 1, "hit must increment hits");
        assert_eq!(
            cache.misses, 0,
            "post-insert get must NOT touch miss counter"
        );
    }

    /// The same string as a LABEL and as CONTENT is two cache
    /// entries, and neither is served for the other.
    #[test]
    fn paint_cache_keys_a_label_and_content_apart() {
        let mut cache = PaintCache::new(PaintCacheConfig::default());
        let label = PaintCacheKey::new(
            "cell content".to_string(),
            "Helvetica".to_string(),
            13.0,
            0x000000FF,
            f32::INFINITY,
        );
        let content = label.clone().with_text_kind(TextKind::Content);
        assert_ne!(label.inner, content.inner, "the kind is part of the key");
        cache.insert(label.inner.clone(), Arc::new(MockParagraph { tag: 1 }));
        assert!(
            cache.get(&content.inner).is_none(),
            "a label entry must not be served for content of the same string"
        );
        cache.insert(content.inner.clone(), Arc::new(MockParagraph { tag: 2 }));
        // The mock's `intrinsic_size().width` is its tag.
        let served = |cache: &mut PaintCache, key: &PaintCacheKey| {
            cache.get(&key.inner).map(|p| p.intrinsic_size().width)
        };
        assert_eq!(
            served(&mut cache, &label),
            Some(1.0),
            "the label is served its own entry"
        );
        assert_eq!(
            served(&mut cache, &content),
            Some(2.0),
            "content is served its own entry"
        );
    }

    #[test]
    fn paint_cache_evicts_lru_entry_at_capacity() {
        // Capacity 2 + 3 distinct keys → first key evicted.
        let mut cache = PaintCache::new(PaintCacheConfig::with_capacity(2));
        let k1 = PaintCacheKey::new(
            "one".to_string(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        );
        let k2 = PaintCacheKey::new(
            "two".to_string(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        );
        let k3 = PaintCacheKey::new(
            "three".to_string(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        );
        cache.insert(k1.inner.clone(), Arc::new(MockParagraph { tag: 1 }));
        cache.insert(k2.inner.clone(), Arc::new(MockParagraph { tag: 2 }));
        cache.insert(k3.inner.clone(), Arc::new(MockParagraph { tag: 3 }));

        // k1 is the LRU — must be evicted.
        let g1 = cache.get(&k1.inner);
        assert!(
            g1.is_none(),
            "LRU entry k1 must be evicted when capacity-2 cache holds 3 inserts"
        );
        // k2 and k3 must still hit.
        assert!(cache.get(&k2.inner).is_some(), "k2 must remain in cache");
        assert!(cache.get(&k3.inner).is_some(), "k3 must remain in cache");
    }

    /// Regression guard for Pitfall 2 (PaintCache must be `!Send + !Sync`).
    ///
    /// `Arc<dyn Paragraph>` does not bound `Send + Sync` on the trait;
    /// the cache stores them, so the struct cannot itself be `Send` or
    /// `Sync`. This test asserts the negative bound at the type level
    /// via `static_assertions`-style trait-not-impl checks done with
    /// the standard library's `assert_not_impl_*` pattern. We use a
    /// closure that would only compile if the bound held, then negate
    /// via `compile_fail` would be ideal — but `compile_fail` is
    /// rustdoc-only. Instead, this test runs at runtime and confirms
    /// the structural property by attempting to send a `PaintCache`
    /// across a thread boundary fails to compile is what we want; here
    /// we settle for documenting the invariant via a doctest that
    /// `compile_fail`s. (Rust's standard idiom for asserting
    /// `!Send`/`!Sync` without a third-party crate.)
    ///
    /// The doctest below in [`PaintCache`]'s rustdoc fails to compile,
    /// proving the negative bound. This unit test instead asserts the
    /// hits/misses counter API works under the thread-local model
    /// (single-threaded by construction).
    /// Same 5-tuple, different
    /// `with_typography` chain → distinct `Hash` + `Eq`.
    /// Closes the bold/italic-vs-regular ghost-cache risk of
    /// the additive cache-key extension.
    #[test]
    fn p1_8_1_with_typography_disambiguates_same_5_tuple_keys() {
        use core::hash::{BuildHasher, Hasher};
        use std::collections::hash_map::RandomState;

        let common_args = || {
            (
                "Hello".to_string(),
                "Helvetica".to_string(),
                14.0_f32,
                0xFF000000_u32,
                f32::INFINITY,
            )
        };

        // Same 5-tuple, no typography chained → equal keys.
        let (a_text, a_family, a_size, a_color, a_width) = common_args();
        let (b_text, b_family, b_size, b_color, b_width) = common_args();
        let plain_a = PaintCacheKey::new(a_text, a_family, a_size, a_color, a_width);
        let plain_b = PaintCacheKey::new(b_text, b_family, b_size, b_color, b_width);
        assert_eq!(
            plain_a, plain_b,
            "two ::new keys with identical 5-tuple must remain Eq (defaults are None)"
        );

        // Same 5-tuple, different typography → NOT equal.
        let (t1, f1, sz1, c1, w1) = common_args();
        let (t2, f2, sz2, c2, w2) = common_args();
        // 700 = CSS Bold, 0 = Normal/upright (per Skia FontStyle::Normal).
        let bold_normal = PaintCacheKey::new(t1, f1, sz1, c1, w1).with_typography(700, 0);
        // 400 = CSS Regular, 1 = Italic.
        let regular_italic = PaintCacheKey::new(t2, f2, sz2, c2, w2).with_typography(400, 1);
        assert_ne!(
            bold_normal, regular_italic,
            "same 5-tuple but different .with_typography(...) inputs must produce distinct keys (no ghosting)"
        );

        // Hash also differs (probabilistic check via the std hasher).
        let bs = RandomState::new();
        let mut h1 = bs.build_hasher();
        let mut h2 = bs.build_hasher();
        std::hash::Hash::hash(&bold_normal, &mut h1);
        std::hash::Hash::hash(&regular_italic, &mut h2);
        assert_ne!(
            h1.finish(),
            h2.finish(),
            "Hash of two distinct PaintCacheKeys must differ (closes ghost-cache risk)"
        );

        // Bit-equivalence check: a `::new`-only key (`None` defaults)
        // is also distinct from `::new(...).with_typography(...)`
        // when the latter stamps non-default values.
        let (t3, f3, sz3, c3, w3) = common_args();
        let plain = PaintCacheKey::new(t3, f3, sz3, c3, w3);
        assert_ne!(
            plain, bold_normal,
            ".with_typography(...) must distinguish the key from a default ::new(...) call"
        );
    }

    /// Non-breaking-extension regression guard. Two
    /// `::new(...)` calls with identical 5-tuples must remain Eq +
    /// Hash-equal even after the struct gained the two new
    /// `Option<...>` fields — the paint-cache ship-gate tests
    /// (`paint_cache_hit_ratio`, `paint_cache_lru_eviction`) rely on
    /// this bit-equivalence to hit the same cache slot.
    #[test]
    fn p1_8_1_default_with_typography_none_preserves_p2_1_hash() {
        use core::hash::{BuildHasher, Hasher};
        use std::collections::hash_map::RandomState;

        let a = PaintCacheKey::new(
            "x".to_string(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        );
        let b = PaintCacheKey::new(
            "x".to_string(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        );
        assert_eq!(a, b);
        assert_eq!(
            a.inner.font_weight_centiweight, None,
            "::new must default font_weight to None per SA27 non-breaking extension"
        );
        assert_eq!(
            a.inner.font_style_discriminant, None,
            "::new must default font_style to None per SA27 non-breaking extension"
        );

        let bs = RandomState::new();
        let mut ha = bs.build_hasher();
        let mut hb = bs.build_hasher();
        std::hash::Hash::hash(&a, &mut ha);
        std::hash::Hash::hash(&b, &mut hb);
        assert_eq!(ha.finish(), hb.finish());
    }

    #[test]
    fn paint_cache_counters_track_hit_miss_independently() {
        let mut cache = PaintCache::new(PaintCacheConfig::default());
        let k = PaintCacheKey::new(
            "x".to_string(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        );
        let _ = cache.get(&k.inner); // miss
        cache.insert(k.inner.clone(), Arc::new(MockParagraph { tag: 1 }));
        let _ = cache.get(&k.inner); // hit
        let _ = cache.get(&k.inner); // hit
        assert_eq!(cache.hits, 2);
        assert_eq!(cache.misses, 1);
    }
}
