//! `not(feature = "skia")` compile-parity stub for the text-shaping
//! engine (wasm compile-parity sweep — see `docs/WEB_PORT.md`).
//!
//! Mirrors the real `layout` module's public surface over the stub
//! [`LaidOutParagraph`]: every `layout*` entry point retains the source
//! text (keeping the byte-indexed query surface coherent) and shapes
//! nothing. The pure value types + finiteness helpers are NOT duplicated —
//! they live in [`crate::layout_types`] and are re-exported here exactly
//! like the real backend does, so `crate::layout::ParagraphOptions` etc.
//! resolve identically in both configurations.
//!
//! **Compile ≠ run:** behavior is UNSPECIFIED beyond "total, panic-free,
//! degenerate" — do not pin tests to it.

extern crate alloc;

use crate::paragraph::LaidOutParagraph;
use crate::style::TextStyle;
use crate::styled_model::StyledTextModel;

// Pure value types + finiteness helpers shared with the Skia backend —
// re-exported here so `crate::layout::ParagraphOptions` etc. stay stable.
pub use crate::layout_types::{
    finite_positive_line_height, finite_positive_tab_width, line_height_discriminant,
    tab_width_discriminant, LineInfo, ParagraphOptions, PlaceholderVerticalAlign, StyledLayoutItem,
};

/// Compile-parity stub of the multi-line text shaper (see the module
/// docs). Holds no font state; every layout call retains text and shapes
/// nothing.
pub struct TextLayoutEngine {}

impl TextLayoutEngine {
    /// Stub twin of the real constructor — no font manager to enumerate.
    pub fn new() -> Self {
        Self {}
    }

    /// Stub twin of the production `FontCollection` constructor — the
    /// chain is accepted and dropped (there is no shaper to wire it to).
    pub fn with_font_collection(fc: crate::FontCollection) -> Self {
        let _ = fc;
        Self::new()
    }

    /// Stub layout: retains `text`, ignores style/width, shapes nothing.
    pub fn layout(
        &self,
        text: &str,
        _style: &TextStyle,
        _width: f32,
        _fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph {
        LaidOutParagraph::from_text(text.into())
    }

    /// Stub layout with paragraph options: identical to [`Self::layout`]
    /// (the options have no shaper to act on).
    pub fn layout_with_paragraph_options(
        &self,
        text: &str,
        style: &TextStyle,
        width: f32,
        _opts: ParagraphOptions,
        fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph {
        self.layout(text, style, width, fallback)
    }

    /// Stub styled layout: retains the model's full text, shapes nothing.
    pub fn layout_styled<M>(
        &self,
        model: &M,
        base: &TextStyle,
        width: f32,
        fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph
    where
        M: StyledTextModel,
        M::Style: crate::resolved_style::ShapedRunStyle,
    {
        self.layout_styled_with_options(model, base, width, ParagraphOptions::default(), fallback)
    }

    /// Stub twin of [the real `layout_styled_with_options`]: identical to
    /// [`Self::layout_styled`] (the options have no shaper to act on).
    ///
    /// [the real `layout_styled_with_options`]: crate::TextLayoutEngine::layout_styled_with_options
    pub fn layout_styled_with_options<M>(
        &self,
        model: &M,
        _base: &TextStyle,
        _width: f32,
        _opts: ParagraphOptions,
        _fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph
    where
        M: StyledTextModel,
        M::Style: crate::resolved_style::ShapedRunStyle,
    {
        let len = model.len();
        LaidOutParagraph::from_text(model.text_slice(crate::caret::BytePos(0)..len).into_owned())
    }

    /// Stub styled-items layout: retains the items' text runs (plus a
    /// U+FFFC object-replacement char per placeholder, mirroring the real
    /// backend's retained-text indexing), shapes nothing.
    pub fn layout_styled_items(
        &self,
        items: &[StyledLayoutItem],
        base: &TextStyle,
        width: f32,
        fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph {
        self.layout_styled_items_with_options(
            items,
            base,
            width,
            ParagraphOptions::default(),
            fallback,
        )
    }

    /// Stub styled-items layout with paragraph options: see
    /// [`Self::layout_styled_items`].
    pub fn layout_styled_items_with_options(
        &self,
        items: &[StyledLayoutItem],
        _base: &TextStyle,
        _width: f32,
        _opts: ParagraphOptions,
        _fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph {
        let mut retained = alloc::string::String::new();
        for item in items {
            match item {
                StyledLayoutItem::Text { text, .. } => retained.push_str(text),
                StyledLayoutItem::Placeholder { .. } => retained.push('\u{FFFC}'),
            }
        }
        LaidOutParagraph::from_text(retained)
    }

    /// Stub twin of [the real `layout_styled_with_objects`] — retains the
    /// model's full text (which already carries a `U+FFFC` per inline object,
    /// so the byte-indexed query surface stays coherent) and the document-order
    /// object ids, shapes nothing, and ignores the measure cache + hook (there
    /// is no shaper to reserve geometry for). Degenerate + total per the
    /// compile-parity contract.
    ///
    /// [the real `layout_styled_with_objects`]: crate::TextLayoutEngine::layout_styled_with_objects
    #[allow(clippy::too_many_arguments)]
    pub fn layout_styled_with_objects<M, F>(
        &self,
        model: &M,
        objects: &[crate::inline_object::InlineObject],
        _base: &TextStyle,
        _width: f32,
        _opts: ParagraphOptions,
        _cache: &mut crate::inline_object::ObjectMeasureCache,
        _measure: F,
        _fallback: crate::LayoutDirection,
    ) -> crate::inline_object::ObjectParagraph
    where
        M: StyledTextModel,
        M::Style: crate::resolved_style::ShapedRunStyle,
        F: FnMut(
            crate::ObjectId,
            &std::rc::Rc<dyn std::any::Any>,
            &crate::inline_object::ObjectMeasureCtx,
        ) -> openapp_geo::Size,
    {
        let len = model.len();
        let text = model.text_slice(crate::caret::BytePos(0)..len).into_owned();
        let mut sorted: alloc::vec::Vec<&crate::inline_object::InlineObject> =
            objects.iter().collect();
        sorted.sort_by_key(|o| o.pos.0);
        let ids: alloc::vec::Vec<crate::ObjectId> = sorted.iter().map(|o| o.id).collect();
        crate::inline_object::ObjectParagraph::__new(LaidOutParagraph::from_text(text), ids)
    }

    pub(crate) fn layout_native_with_objects<F>(
        &self,
        text: &crate::StyledString,
        _defaults: &crate::RichStyle,
        _source: (&crate::ParagraphFormatting, crate::ParagraphProps),
        request: crate::inline_object::ObjectLayoutRequest<'_, F>,
        _tabs: &crate::ParagraphTabs,
    ) -> crate::inline_object::ObjectParagraph
    where
        F: FnMut(
            crate::ObjectId,
            &std::rc::Rc<dyn std::any::Any>,
            &crate::ObjectMeasureCtx,
        ) -> openapp_geo::Size,
    {
        // No native metrics are fabricated by the compile-parity backend.
        let _ = (request.transient_measure, request.baseline);
        self.layout_styled_with_objects(
            text,
            request.objects,
            request.base,
            request.width,
            request.opts,
            request.cache,
            request.measure,
            request.fallback.into(),
        )
    }

    /// Feature-free parity for the custom-ruler native entry.
    #[doc(hidden)]
    pub fn layout_styled_items_with_tab_stops(
        &self,
        items: &[crate::StyledLayoutItem],
        base: &TextStyle,
        width: f32,
        opts: ParagraphOptions,
        _tabs: &crate::ParagraphTabs,
        fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph {
        self.layout_styled_items_with_options(items, base, width, opts, fallback)
    }

    /// Compile-parity minimum-width query with the retained native policy.
    pub fn measure_intrinsic_min_width_with_paragraph_options(
        &self,
        text: &str,
        style: &TextStyle,
        _options: &ParagraphOptions,
    ) -> f32 {
        self.measure_intrinsic_min_width(text, style)
    }

    /// Stub min-content measure: no shaper → zero.
    pub fn measure_intrinsic_min_width(&self, _text: &str, _style: &TextStyle) -> f32 {
        0.0
    }

    /// Stub max-content measure: no shaper → zero.
    pub fn measure_intrinsic_max_width(&self, _text: &str, _style: &TextStyle) -> f32 {
        0.0
    }

    /// Stub max-content measure with paragraph options: no shaper → zero.
    pub fn measure_intrinsic_max_width_with_paragraph_options(
        &self,
        _text: &str,
        _style: &TextStyle,
        _opts: &ParagraphOptions,
    ) -> f32 {
        0.0
    }
}

impl Default for TextLayoutEngine {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn resolved_over_base(_run: &crate::ResolvedRunStyle, base: &TextStyle) -> TextStyle {
    base.clone()
}
