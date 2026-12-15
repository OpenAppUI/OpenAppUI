//! Engine-tier value types for inline OBJECT layout: the
//! per-object layout input ([`InlineObject`]), the version-keyed measure cache
//! ([`ObjectMeasureCache`]), and the shaped-paragraph wrapper that maps each
//! reserved placeholder rect back to its [`ObjectId`] ([`ObjectParagraph`]).
//!
//! These are pure value types over the crate's own vocabulary + `openapp-geo`
//! (no `skia_safe::*` leaks), so they compile against BOTH the real Skia
//! backend and the `not(feature = "skia")` compile-parity stub — they need no
//! stub twin (they wrap the cfg-switched [`crate::LaidOutParagraph`], whose
//! `placeholder_rects` query both backends expose). Only the
//! [`crate::TextLayoutEngine::layout_styled_with_objects`] engine method — the
//! surface that actually SHAPES — has a `layout_stub` twin.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use openapp_geo::space::{Local, Rect as SpaceRect};
use openapp_geo::Size;
type Rect = SpaceRect<Local>;

use crate::caret::BytePos;
use crate::layout_types::PlaceholderVerticalAlign;
use crate::paragraph::LaidOutParagraph;
use crate::style::TextStyle;
use crate::styled_string::ObjectId;

/// Transient exact-source native reservations bypass the ordinary ID cache.
/// Size and existing bottom-up baseline offset are one inseparable receipt.
/// The private native seam also receives the ORIGINAL resolved source run;
/// ObjectMeasureCtx intentionally carries no script/baseline-shift attributes.
/// Native field glyphs reuse the canonical styled fold; ordinary objects keep
/// their existing unscripted measure context/cache/callback contract.
pub(crate) type TransientObjectMetrics = (Size, Option<f32>);
pub(crate) type TransientObjectMeasure<'a> = &'a mut dyn FnMut(
    ObjectId,
    BytePos,
    &Rc<dyn Any>,
    &ObjectMeasureCtx,
    &crate::ResolvedRunStyle,
) -> Option<TransientObjectMetrics>;

/// Ephemeral engine inputs shared by generic and native styled object layout.
pub(crate) type ObjectBaseline<'a> =
    &'a mut dyn FnMut(&Rc<dyn Any>, &ObjectMeasureCtx) -> Option<f32>;
pub(crate) struct ObjectLayoutRequest<'a, F> {
    pub objects: &'a [InlineObject],
    pub base: &'a TextStyle,
    pub width: f32,
    pub opts: crate::ParagraphOptions,
    pub cache: &'a mut ObjectMeasureCache,
    pub measure: F,
    /// Native caller captures exact original story/paragraph context. Called
    /// with the already folded style BEFORE any ordinary measure-cache hit.
    /// None preserves the complete ordinary renderer/cache/baseline path.
    pub transient_measure: Option<TransientObjectMeasure<'a>>,
    pub baseline: Option<ObjectBaseline<'a>>,
    pub fallback: crate::Direction,
}

/// The style context handed to
/// [`crate::DocObjectRenderer::measure`]: the available inline width plus the
/// fully resolved EFFECTIVE style of the object's OWN `U+FFFC` character.
///
/// # Option 3 — an inline object is styled like the character it IS
///
/// [`Self::style`] is the exact fold every surrounding text run receives:
/// the block style (the widget base + the paragraph's font-size / align
/// overrides) with the object's OWN run-range overrides
/// ([`crate::ResolvedRunStyle`]) folded on top — NOT the block style alone, and
/// NOT a neighbouring run's style. So an equation whose `U+FFFC` sits in a 40px
/// run measures against a 40px style and scales with the text around it. The
/// WHOLE resolved style travels (never a cherry-picked size): a math renderer
/// may read `weight` / `style` (slant) / `font_family` / `color` too.
///
/// [`Self::style.font_size`](TextStyle::font_size) is the run-EFFECTIVE size —
/// the size the character shapes at, taken from the run's own size override
/// when set (finite and `> 0`) else the block size. It carries no super/
/// subscript glyph scaling (a [`TextStyle`] has no baseline-shift concept); an
/// object inside a script run still measures against the run-effective size.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ObjectMeasureCtx {
    /// The available inline width — the paragraph wrap width, the same value
    /// the pre-R2 `measure(payload, avail_width)` seam received.
    pub avail_width: f32,
    /// The fully resolved effective style of the object's own character (the
    /// Option-3 rule; see the type docs).
    pub style: TextStyle,
}

/// Accepted style of one inline-object occurrence, retained with its immutable
/// native paragraph even when measurement hit the cache. Paint never queries a
/// live model or a last-measure stamp in an opaque source payload. This freezes
/// style values; applications still own immutable payload/provider behavior.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ObjectPaintCtx {
    /// The exact resolved style and available width used for native measurement.
    pub measure: ObjectMeasureCtx,
    /// Independently resolved run details, including background and script intent.
    pub run: crate::ResolvedRunStyle,
}

/// Hash the ENTIRE resolved effective style for the measure-cache key. Manual
/// (mirroring [`crate::line_layout`]'s run-style hashing precedent) because
/// [`TextStyle`] holds `f32`s (`to_bits` — bit-identical styles are the same
/// key, the exact memo contract) and two of its enum fields do not derive
/// [`Hash`]. Covers every field a fold can move, so a lookup misses on ANY
/// style change (run size override, family, weight, slant, colour, …).
fn hash_text_style(style: &TextStyle) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    style.font_size.to_bits().hash(&mut h);
    style.color.hash(&mut h);
    style.font_family.hash(&mut h);
    style.weight.hash(&mut h);
    style.style.hash(&mut h);
    style.align.hash(&mut h);
    // `LayoutDirection` / `TextDecoration` do not derive `Hash` — fold in a
    // stable discriminant instead.
    text_direction_key(style.direction).hash(&mut h);
    style.decoration.cache_discriminant().hash(&mut h);
    style.letter_spacing.to_bits().hash(&mut h);
    style.word_spacing.to_bits().hash(&mut h);
    style.content_scale.to_bits().hash(&mut h);
    h.finish()
}

/// Stable discriminant for [`crate::LayoutDirection`] (no `Hash` derive).
fn text_direction_key(d: crate::LayoutDirection) -> u8 {
    match d {
        crate::LayoutDirection::Auto => 0,
        crate::LayoutDirection::Ltr => 1,
        crate::LayoutDirection::Rtl => 2,
    }
}

/// One inline object's layout input to
/// [`crate::TextLayoutEngine::layout_styled_with_objects`]: its stable
/// [`ObjectId`], the byte position of its `U+FFFC` char, the payload `version`
/// (the measure-cache key), the shared `payload`, and the vertical `align`ment
/// of its reserved box.
///
/// The widget assembles this slice per frame from a model's live object table
/// ([`crate::StyledString::objects`] + [`crate::StyledString::object_version`])
/// plus its own per-object alignment choice; `version` is what a
/// [`crate::StyledString::touch_object`] bump advances to force a re-measure.
///
/// `#[doc(hidden)] pub` per the same rationale as
/// [`crate::layout_types::StyledLayoutItem`].
#[doc(hidden)]
#[derive(Clone)]
#[non_exhaustive]
pub struct InlineObject {
    /// Stable identity of the object (from [`crate::StyledString::objects`]).
    pub id: ObjectId,
    /// Byte offset of the object's `U+FFFC` char in the model text.
    pub pos: BytePos,
    /// The object payload's measure-cache version
    /// ([`crate::StyledString::object_version`]).
    pub version: u64,
    /// The shared, type-erased app payload (the measure hook downcasts it).
    pub payload: Rc<dyn Any>,
    /// Vertical alignment of the reserved placeholder box.
    pub align: PlaceholderVerticalAlign,
    /// Distance, in logical px, from the box BOTTOM up to the
    /// payload's own internal baseline — so the object's internal baseline can
    /// rest on the surrounding text baseline (an inline equation on the text
    /// line) instead of the box bottom.
    ///
    /// `None` (the historical behavior) sits the box BOTTOM on the text
    /// baseline. `Some(d)` shifts the reserved box DOWN by `d`, landing the
    /// point `d` above its bottom on the baseline. CONSULTED ONLY when
    /// [`Self::align`] is [`PlaceholderVerticalAlign::Baseline`]; the other
    /// modes anchor the whole box against the line box and ignore it.
    ///
    /// The value is sanitised at the shaper edge
    /// ([`crate::DocObjectRenderer::baseline_offset`] documents the rule): a
    /// non-finite offset is treated as `None`, and a finite one is clamped to
    /// `0.0..=height`. The widget fills it from
    /// [`crate::DocObjectRenderer::baseline_offset`].
    pub baseline_offset: Option<f32>,
}

impl InlineObject {
    /// An inline object `id` at byte `pos` with measure-cache `version` and `payload`, baseline-aligned with no internal baseline offset.
    pub fn new(id: ObjectId, pos: BytePos, version: u64, payload: Rc<dyn Any>) -> Self {
        Self {
            id,
            pos,
            version,
            payload,
            align: PlaceholderVerticalAlign::default(),
            baseline_offset: None,
        }
    }

    /// This value with [`Self::align`] set to `align`.
    #[must_use]
    pub fn with_align(mut self, align: PlaceholderVerticalAlign) -> Self {
        self.align = align;
        self
    }

    /// This value with [`Self::baseline_offset`] set to `baseline_offset`.
    #[must_use]
    pub fn with_baseline_offset(mut self, baseline_offset: Option<f32>) -> Self {
        self.baseline_offset = baseline_offset;
        self
    }
}

impl std::fmt::Debug for InlineObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InlineObject")
            .field("id", &self.id)
            .field("pos", &self.pos)
            .field("version", &self.version)
            .field("align", &self.align)
            .field("baseline_offset", &self.baseline_offset)
            .finish_non_exhaustive()
    }
}

/// One cached measure: the `version`, `avail_width`, and resolved-style hash it
/// was measured under, and the resulting `size`. A lookup hits only when the
/// version AND the width AND the style all match (a width change re-measures —
/// a block's intrinsic size may depend on the available inline width; a style
/// change re-measures because the object is styled like its own
/// character, and a paragraph or run reformatting bumps the PARAGRAPH version,
/// not the object version, so version alone would leave a stale size).
#[derive(Clone, Copy)]
struct CacheSlot {
    version: u64,
    width_bits: u32,
    style_hash: u64,
    size: Size,
}

/// Version-keyed inline-object measure cache — the
/// [`crate::DocLayoutIndex`] discipline applied to inline objects: an object's
/// intrinsic size is measured once per `(ObjectId, version, avail_width,
/// style_hash)` and reused until the app bumps the version (via
/// [`crate::StyledString::touch_object`] — the `touch_embed` mirror), the
/// available width changes, or the object's resolved effective style changes
/// (the object is styled like its own `U+FFFC` character, and a
/// paragraph or run reformatting bumps the PARAGRAPH version, not the object
/// version, so version alone would leave a stale size).
///
/// The cache is owned by the widget (one per document surface) and threaded
/// into [`crate::TextLayoutEngine::layout_styled_with_objects`] each layout
/// pass. It is pure (no Skia / FFI), so its behavior is identical on both
/// backends.
///
/// `#[doc(hidden)] pub` per the same rationale as [`InlineObject`].
#[doc(hidden)]
#[derive(Default)]
pub struct ObjectMeasureCache {
    slots: HashMap<ObjectId, CacheSlot>,
}

impl ObjectMeasureCache {
    /// A fresh, empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolve object `id`'s size at `version` under `ctx`: return the stored
    /// size on a HIT (same version AND width AND resolved style), otherwise call
    /// `miss` (handed the same `ctx`) to measure, store, and return the fresh
    /// size.
    ///
    /// A version bump, a width change, OR a style change misses; nothing else
    /// re-measures — so a steady-state relayout of an unchanged document calls
    /// `miss` zero times. The style is keyed by a hash of the ENTIRE resolved
    /// effective style: because an inline object is styled like
    /// its own `U+FFFC` character, a paragraph font-size override or a run
    /// reformatting — which bump the PARAGRAPH version, not the object version —
    /// would otherwise leave a stale size behind the unchanged object version.
    pub fn measure(
        &mut self,
        id: ObjectId,
        version: u64,
        payload: &Rc<dyn Any>,
        ctx: &ObjectMeasureCtx,
        miss: impl FnOnce(ObjectId, &Rc<dyn Any>, &ObjectMeasureCtx) -> Size,
    ) -> Size {
        let width_bits = ctx.avail_width.to_bits();
        let style_hash = hash_text_style(&ctx.style);
        if let Some(slot) = self.slots.get(&id) {
            if slot.version == version
                && slot.width_bits == width_bits
                && slot.style_hash == style_hash
            {
                return slot.size;
            }
        }
        let size = miss(id, payload, ctx);
        self.slots.insert(
            id,
            CacheSlot {
                version,
                width_bits,
                style_hash,
                size,
            },
        );
        size
    }

    /// Current raw metrics from the existing cache, including cache hits.
    /// The native shaper keeps the backend finite; region preparation must
    /// still reject a non-finite app measure rather than publish fallback ink.
    pub(crate) fn has_non_finite_measure(&self, ids: &[ObjectId]) -> bool {
        ids.iter().any(|id| {
            self.slots
                .get(id)
                .is_some_and(|slot| !(slot.size.width.is_finite() && slot.size.height.is_finite()))
        })
    }

    /// Number of cached objects (test/introspection).
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether the cache holds no measures.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Drop every cached measure whose object id is NOT in `live` — the
    /// bounded-growth GC [`crate::DocLayoutIndex`] runs on the first relayout
    /// after a document edit (a retired [`ObjectId`] never recurs, so its
    /// slot is dead weight). O(cache + live), including duplicate live IDs.
    pub fn retain_live(&mut self, live: &[ObjectId]) {
        let live: HashSet<_> = live.iter().copied().collect();
        self.slots.retain(|id, _| live.contains(id));
    }
}

/// The result of
/// [`crate::TextLayoutEngine::layout_styled_with_objects`]: the shaped
/// [`LaidOutParagraph`] plus the document-order [`ObjectId`] list that binds
/// each reserved placeholder rect to its object.
///
/// The typed accessors ([`Self::object_rects`], [`Self::rect_for`]) map
/// placeholder geometry back to object identity — callers never index
/// [`LaidOutParagraph::placeholder_rects`] by bare position and hope the order
/// matches.
///
/// `#[doc(hidden)] pub` per the same rationale as [`InlineObject`].
#[doc(hidden)]
pub struct ObjectParagraph {
    paragraph: LaidOutParagraph,
    /// Document-order object ids — parallel to
    /// [`LaidOutParagraph::placeholder_rects`] (one id per reserved rect).
    object_ids: Vec<ObjectId>,
}

impl ObjectParagraph {
    /// Construct from the shaped paragraph + the document-order id list.
    /// Crate-internal (`__`-prefixed): only the engine layout methods build it.
    #[doc(hidden)]
    pub fn __new(paragraph: LaidOutParagraph, object_ids: Vec<ObjectId>) -> Self {
        Self {
            paragraph,
            object_ids,
        }
    }

    /// The shaped paragraph — feed every existing query
    /// (`intrinsic_size` / `caret_rect` / `selection_rects` / `paint`) through
    /// it unchanged.
    pub fn paragraph(&self) -> &LaidOutParagraph {
        &self.paragraph
    }

    /// Consume the wrapper, yielding the shaped paragraph.
    pub fn into_paragraph(self) -> LaidOutParagraph {
        self.paragraph
    }

    /// The document-order object ids (parallel to the placeholder rects).
    pub fn object_ids(&self) -> &[ObjectId] {
        &self.object_ids
    }

    /// Each inline object paired with its reserved rect, in document order.
    ///
    /// Zips the document-order id list against
    /// [`LaidOutParagraph::placeholder_rects`] (Skia reports the reserved rects
    /// in the same insertion order the placeholders were added, which is
    /// document order). If the two lengths ever disagree (a degenerate
    /// paragraph that dropped a placeholder), the pairing stops at the shorter —
    /// no panic, no misaligned tail.
    pub fn object_rects(&self) -> Vec<(ObjectId, Rect)> {
        self.object_ids
            .iter()
            .copied()
            .zip(self.paragraph.authored_placeholder_rects())
            .filter_map(|(id, rect)| rect.map(|rect| (id, rect)))
            .collect()
    }

    /// The paragraph-local reserved rect for object `id`, if it has one.
    /// ```compile_fail
    /// use openapp_geo::space::{Committed, Rect};
    /// fn already_placed(paragraph: &openapp_text::ObjectParagraph, id: openapp_text::ObjectId) -> Option<Rect<Committed>> {
    ///     paragraph.rect_for(id)
    /// }
    /// ```
    pub fn rect_for(&self, id: ObjectId) -> Option<Rect> {
        let idx = self.object_ids.iter().position(|&o| o == id)?;
        self.paragraph
            .authored_placeholder_rects()
            .get(idx)
            .copied()
            .flatten()
    }
}
