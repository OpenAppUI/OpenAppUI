//! `not(feature = "skia")` compile-parity stub for [`LaidOutParagraph`]
//! (wasm compile-parity sweep — see `docs/WEB_PORT.md`).
//!
//! The real backend (`paragraph.rs`) shapes and measures through
//! skia-textlayout; this twin exists so the crate's DOWNSTREAM consumers
//! (`openapp-widgets` in particular) compile unmodified on
//! `wasm32-unknown-unknown` where skia-safe cannot build. It retains the
//! source text (so the byte-indexed queries `text_byte_len` / `line_range`
//! stay total and coherent) but performs NO shaping: every geometry query
//! returns a degenerate value (`Rect::ZERO`-shaped rects, empty vecs,
//! `None` hits, zero intrinsic size).
//!
//! **Compile ≠ run:** rendering text on wasm needs a real shaper seam and
//! is explicitly out of the compile-parity campaign's scope. Behavior of
//! these bodies is UNSPECIFIED beyond "total, panic-free, degenerate" —
//! do not pin tests to it.

extern crate alloc;

use crate::caret::BytePos;
use alloc::vec::Vec;
use openapp_geo::space::{Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::Size;
type Point = SpacePoint<Local>;
type Rect = SpaceRect<Local>;
use openapp_paint::{Color, Paragraph};

/// Compile-parity stub of the shaped-paragraph handle (see the module
/// docs). Mirrors the real type's public construction + query surface;
/// all geometry is degenerate.
#[derive(Default)]
pub struct LaidOutParagraph {
    object_contexts: Vec<std::rc::Rc<crate::ObjectPaintCtx>>,
    // Immutable-shape memo: every constructor starts empty; the first resource
    // request records this paragraph once. Text/style/layout replacement creates
    // a new paragraph, so no event writer or invalidation epoch is required.
    // The retained picture has no paragraph callback or active canvas reference.
    recorded: core::cell::OnceCell<openapp_paint::RecordedParagraph>,
    /// Retained source text — keeps the byte-indexed query surface
    /// (`text_byte_len` / `line_range`) total and coherent.
    pub(crate) text: alloc::string::String,
    /// Whether this paragraph came from a SHAPING constructor (`from_text`
    /// and friends) rather than [`Self::new_empty`].
    ///
    /// The real backend's line contract (G77) turns on exactly this
    /// distinction, not on emptiness: a shaped paragraph always occupies one
    /// line box — an EMPTY one included, because the shaper keeps the caret's
    /// line — while the unshaped `new_empty` placeholder has no lines at all.
    /// Text alone cannot tell the two apart here (both are `""`), so the stub
    /// records it to mirror the same contract.
    pub(crate) shaped: bool,
}

impl LaidOutParagraph {
    /// Accepted immutable style of an authored object placeholder, in original
    /// placeholder order. Synthetic tabs are not authored object occurrences.
    pub fn object_paint_context(
        &self,
        ordinal: usize,
    ) -> Option<std::rc::Rc<crate::ObjectPaintCtx>> {
        self.object_contexts.get(ordinal).cloned()
    }

    /// Whether an explicit line cap omitted some shaped source content.
    #[must_use]
    pub fn exceeds_line_limit(&self) -> bool {
        false
    }
    /// No native font resolution is available in a portable build.
    pub fn unresolved_codepoints(&self) -> &[char] {
        &[]
    }
    /// A portable paragraph retains no native font faces.
    pub fn font_families(&self) -> Vec<String> {
        Vec::new()
    }

    /// Immutable drawing data reused for this paragraph's complete shaping lifetime.
    /// A new text/style/layout creates a new paragraph and therefore a new recording.
    pub fn recorded(&self) -> openapp_paint::RecordedParagraph {
        self.recorded
            .get_or_init(|| openapp_paint::RecordedParagraph::record(self))
            .clone()
    }

    /// Stub twin of the real `with_text_kind`: the stub has no
    /// cache key to stamp, so the kind is accepted and dropped. Without it a
    /// `--no-default-features` build of the widgets would not compile (the
    /// feature-matrix gate checks it).
    #[must_use]
    pub fn with_text_kind(self, _kind: openapp_paint::TextKind) -> Self {
        self
    }

    /// Stub twin of the real `new_empty` — an empty, shape-free paragraph.
    pub fn new_empty() -> Self {
        Self::default()
    }

    /// Stub constructor from a retained text (used by the stub
    /// `TextLayoutEngine`; no shaping happens).
    pub(crate) fn from_text(text: alloc::string::String) -> Self {
        Self {
            object_contexts: Vec::new(),
            recorded: core::cell::OnceCell::new(),
            text,
            shaped: true,
        }
    }

    /// Stub twin of the real single-style constructor — retains `text`,
    /// ignores the style inputs, shapes nothing.
    pub fn from_simple_string(
        text: &str,
        _font_size: f32,
        _color: Color,
        _fallback: crate::LayoutDirection,
    ) -> Self {
        Self::from_text(text.into())
    }

    /// Stub twin of the weighted single-style constructor.
    pub fn from_simple_string_weighted(
        text: &str,
        _font_size: f32,
        _color: Color,
        _weight: crate::FontWeight,
        _fallback: crate::LayoutDirection,
    ) -> Self {
        Self::from_text(text.into())
    }

    /// Stub twin of the family-pinned single-style constructor.
    pub fn from_simple_string_in_family(
        text: &str,
        _font_size: f32,
        _color: Color,
        _family: &str,
        _fallback: crate::LayoutDirection,
    ) -> Self {
        Self::from_text(text.into())
    }

    /// Stub hit-test: no shaped glyphs → no hit.
    /// The point is paragraph-local, not a committed widget/event position.
    /// ```compile_fail
    /// use openapp_geo::space::{Committed, Point};
    /// fn wrong_origin(paragraph: &openapp_text::LaidOutParagraph) {
    ///     paragraph.hit_test(Point::<Committed>::new(3.0, 4.0));
    /// }
    /// ```
    pub fn hit_test(&self, _local: Point) -> Option<usize> {
        None
    }

    pub(crate) fn with_wrap_request(self, _width: f32) -> Self {
        self
    }
    /// Stub twin of the real `with_reshape`: the stub holds no shaped state
    /// to release, so the recipe is accepted and dropped.
    pub(crate) fn with_reshape(self, _reshape: Reshape) -> Self {
        self
    }
    pub(crate) fn prepared_wrap_width(&self) -> f32 {
        0.0
    }

    /// Byte length of the retained source text (coherent with the real
    // Compile-parity source attribution only: no native glyph or geometry
    // capability exists here. Keep the stub total and retain original bytes.
    pub(crate) fn with_context_boundary(
        mut self,
        original: &str,
        start: usize,
        _objects: &[usize],
    ) -> Result<Self, ()> {
        if !original.is_char_boundary(start) {
            return Err(());
        }
        self.recorded.take();
        self.text = original.into();
        Ok(self)
    }
    /// Stub original-source window starts at zero without native shaping.
    #[doc(hidden)]
    pub fn source_window_start(&self) -> usize {
        0
    }
    /// Stub native source window has no preceding native lines.
    #[doc(hidden)]
    pub fn source_window_first_line(&self) -> usize {
        0
    }
    /// backend — this query is text-side, not geometry-side).
    pub fn text_byte_len(&self) -> usize {
        self.text.len()
    }

    /// Feature-free occupied bounds are empty because no layout is performed.
    #[doc(hidden)]
    pub fn content_horizontal_bounds(&self) -> (f32, f32) {
        (0.0, 0.0)
    }

    /// Stub caret geometry: degenerate zero rect.
    /// Caret metrics retain the paragraph-local coordinate space.
    /// ```compile_fail
    /// use openapp_geo::space::{Window, Rect};
    /// fn wrong_space(paragraph: &openapp_text::LaidOutParagraph) -> Rect<Window> {
    ///     paragraph.caret_rect(openapp_text::BytePos(0))
    /// }
    /// ```
    pub fn caret_rect(&self, _byte_offset: BytePos) -> Rect {
        Rect::new(0.0, 0.0, 0.0, 0.0)
    }

    /// Stub line box: no shaped lines.
    pub fn line_box_for_byte(&self, _byte_offset: BytePos) -> Option<(f32, f32)> {
        None
    }

    /// Stub placed caret geometry: degenerate zero rect.
    pub fn caret_rect_at(&self, byte_offset: BytePos, _affinity: crate::caret::Affinity) -> Rect {
        self.caret_rect(byte_offset)
    }

    /// Stub normalisation: no geometry, so no second place.
    pub fn placed_affinity(
        &self,
        _byte_offset: BytePos,
        _affinity: crate::caret::Affinity,
    ) -> crate::caret::Affinity {
        crate::caret::Affinity::Downstream
    }

    /// Stub placed line box: no shaped lines.
    #[doc(hidden)]
    pub fn line_box_for_byte_at(
        &self,
        _byte_offset: BytePos,
        _affinity: crate::caret::Affinity,
    ) -> Option<(f32, f32)> {
        None
    }

    /// Stub: no shaping, so no knowable ink (callers fall back to advances).
    pub fn cluster_ink(
        &self,
        _range: core::ops::Range<usize>,
    ) -> Vec<(core::ops::Range<usize>, usize, Rect)> {
        Vec::new()
    }

    /// Stub glyph-box probe: no shaped glyphs.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn glyph_boxes_for_test(&self, _start: usize, _end: usize) -> Vec<(f32, f32, f32, f32)> {
        Vec::new()
    }

    /// Stub base direction: nothing was shaped → `false`.
    pub fn is_rtl_base(&self) -> bool {
        false
    }

    /// Stub character box: no shaped glyphs → `None`.
    pub fn char_box(&self, _range: core::ops::Range<usize>) -> Option<crate::CharBox> {
        None
    }

    /// Stub selection geometry: no shaped lines → no rects.
    /// Selection metric rectangles remain paragraph-local until placement.
    /// ```compile_fail
    /// use openapp_geo::space::{Committed, Rect};
    /// fn wrong_space(paragraph: &openapp_text::LaidOutParagraph) -> Vec<Rect<Committed>> {
    ///     paragraph.selection_rects(0..1)
    /// }
    /// ```
    pub fn selection_rects(&self, _range: core::ops::Range<usize>) -> Vec<Rect> {
        Vec::new()
    }

    /// Stub placeholder geometry: no shaped placeholders.
    pub fn placeholder_rects(&self) -> Vec<Rect> {
        Vec::new()
    }

    /// Compile-parity authored-ordinal API; no native geometry exists here.
    #[doc(hidden)]
    pub fn authored_placeholder_rects(&self) -> Vec<Option<Rect>> {
        Vec::new()
    }

    /// Stub line range: the whole retained text as one logical line
    /// (index 0); any other index is the empty end range — total, like
    /// the real backend's clamped contract.
    pub fn line_range(&self, line_index: usize) -> core::ops::Range<usize> {
        if line_index == 0 {
            0..self.text.len()
        } else {
            self.text.len()..self.text.len()
        }
    }

    /// Stub line count, mirroring the real backend's G77 contract: a SHAPED
    /// paragraph always occupies one logical line — an empty one included —
    /// and only the unshaped [`Self::new_empty`] placeholder reports zero.
    ///
    /// (Keying this on emptiness instead would re-introduce, on this backend,
    /// exactly the defect G77 fixed on the real one: the paged carve sizes
    /// fragments off line boxes, so a shaped-but-empty paragraph reporting
    /// zero lines collapses its row and stacks its successor on top of it.)
    pub fn line_count(&self) -> usize {
        if self.shaped {
            1
        } else {
            0
        }
    }

    /// Stub line box: degenerate like every other geometry query here, but
    /// TOTAL and index-coherent with [`Self::line_count`] — the real
    /// backend's `line_box` is a load-bearing call in the paged carve
    /// (`doc_page_layout.rs`), so its absence broke every `not(feature =
    /// "skia")` build of this crate outright.
    pub fn line_box(&self, _line_index: usize) -> (f32, f32) {
        (0.0, 0.0)
    }

    /// Stub notdef probe: no shaped glyphs → no `.notdef` boxes.
    pub fn notdef_glyph_count(&mut self) -> usize {
        0
    }

    /// Total laid-out height — the skia backend's block-stacker input
    /// ([`crate::DocLayoutIndex`] sums it per block). Compile-parity
    /// stub: degenerate `0.0` (no shaping happened).
    pub fn height(&self) -> f32 {
        0.0
    }
}

impl openapp_paint::__private::ParagraphSeal for LaidOutParagraph {}
impl Paragraph for LaidOutParagraph {
    fn recorded(&self) -> openapp_paint::RecordedParagraph {
        LaidOutParagraph::recorded(self)
    }
    /// Stub intrinsic size: zero (no shaping happened).
    fn intrinsic_size(&self) -> Size {
        Size {
            width: 0.0,
            height: 0.0,
        }
    }

    /// Stub paint: a no-op (there is no shaped state to draw).
    fn record(&self, _painter: &mut openapp_paint::ParagraphRecorder) {}
}

#[cfg(test)]
mod local_metric_api_types {
    use super::LaidOutParagraph;
    use openapp_geo::space::{Local, Point, Rect};
    #[test]
    fn paragraph_metric_inputs_and_outputs_are_local_in_this_backend() {
        let _: fn(&LaidOutParagraph, Point<Local>) -> Option<usize> = LaidOutParagraph::hit_test;
        let _: fn(&LaidOutParagraph, crate::BytePos) -> Rect<Local> = LaidOutParagraph::caret_rect;
        let _: fn(&LaidOutParagraph, core::ops::Range<usize>) -> Vec<Rect<Local>> =
            LaidOutParagraph::selection_rects;
        let _: fn(&LaidOutParagraph) -> Vec<Rect<Local>> = LaidOutParagraph::placeholder_rects;
    }
}

impl LaidOutParagraph {
    /// Compile parity: no native visual-line drawing exists without Skia.
    #[doc(hidden)]
    pub fn recorded_line(&self, _line: usize) -> Option<openapp_paint::RecordedParagraph> {
        None
    }
}

/// Stub twin of the real reshape recipe type.
pub(crate) type Reshape = std::rc::Rc<dyn Fn() -> LaidOutParagraph>;

/// What the current thread's releasable shaped paragraphs amount to, as
/// reported by [`shaped_paragraph_usage`]. Stub twin of the real usage
/// report: the stub backend holds no shaped state, so every number is zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ShapedParagraphUsage {
    /// Estimated bytes of the paragraphs currently shaped.
    pub bytes: usize,
    /// The budget those bytes are held under.
    pub budget: usize,
    /// How often a released paragraph was shaped again, since thread start.
    pub reshapes: u64,
    /// How often a paragraph's shape was released, since thread start.
    pub releases: u64,
}

/// Stub twin of the real `shaped_paragraph_usage`: nothing is ever shaped.
///
/// Without the `skia` feature there is no shaping backend, so every field of
/// the answer is zero.
pub fn shaped_paragraph_usage() -> ShapedParagraphUsage {
    ShapedParagraphUsage {
        bytes: 0,
        budget: 0,
        reshapes: 0,
        releases: 0,
    }
}

/// Stub twin of the real `set_shaped_paragraph_budget`: accepted and
/// dropped, as the stub holds no shaped state.
pub fn set_shaped_paragraph_budget(_bytes: usize) -> usize {
    0
}
