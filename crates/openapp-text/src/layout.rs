//! [`TextLayoutEngine`] — multi-line text shaper.
//!
//! The multi-line layout entry point: a widget constructs a
//! `TextLayoutEngine` once per logical owner and calls
//! [`TextLayoutEngine::layout`] for each shape pass.
//! [`crate::LaidOutParagraph::from_simple_string`] stays as a convenience for
//! read-only text.
//!
//! # Foreign-type discipline
//!
//! The engine's Skia font collection is crate-private: no Skia type appears
//! in a public signature. The public methods use only primitives,
//! [`crate::TextStyle`], [`crate::LaidOutParagraph`], and `openapp-geo`
//! types.
//!
//! # Construction
//!
//! - [`TextLayoutEngine::new`] — the app-wide installed collection
//!   ([`crate::install_font_collection`]), else the system default.
//! - [`TextLayoutEngine::with_font_collection`] — shapes against a
//!   [`crate::FontCollection`]: its bundled faces, family aliases and
//!   codepoint-range fallback chains.

mod first_line_construction;
mod min_content_memo;

use crate::caret::BytePos;
use crate::paragraph::LaidOutParagraph;
use crate::style::{TextDecoration, TextStyle};
use crate::styled_model::StyledTextModel;

// Pure value types + finiteness helpers shared with the `not(skia)`
// compile-parity stub backend (wasm sweep) — moved to `layout_types`,
// re-exported here so `crate::layout::ParagraphOptions` etc. stay stable.
pub use crate::layout_types::{
    finite_positive_line_height, finite_positive_tab_width, line_height_discriminant,
    tab_width_discriminant, LineInfo, ParagraphOptions, PlaceholderVerticalAlign, StyledLayoutItem,
};

/// Owns the text-shaping pipeline (font collection + measurement +
/// multi-line layout). Constructed once per logical owner (per-window
/// painter or shared across windows; lifetime is the caller's choice).
///
/// The multi-line layout entry point.
///
/// # Foreign-type discipline
///
/// The `font_collection` field is `pub(crate)`: `skia_safe::*` types stay
/// off the public surface.
pub struct TextLayoutEngine {
    /// The Skia font collection plus the fallback policy. `pub(crate)`:
    /// foreign types stay off the public surface.
    pub(crate) font_collection: crate::fonts::ShaperFonts,
    font_generation: u64,
    collection_key: Option<crate::shaping_key::CollectionKey>,
    /// Styled min-content probe answers (width-independent).
    min_content: core::cell::RefCell<min_content_memo::MinContentMemo>,
}

impl TextLayoutEngine {
    fn shaping_key(
        &self,
        style: &TextStyle,
        options: &ParagraphOptions,
        fallback: crate::Direction,
    ) -> crate::ShapingKey {
        crate::ShapingKey::new(style, options, fallback.into())
            .with_font_context(self.font_generation, self.collection_key.clone())
    }

    /// Construct an engine that shapes against the app-wide installed
    /// collection ([`crate::install_font_collection`]), or the system default
    /// fonts when none is installed.
    pub fn new() -> Self {
        Self {
            font_collection: crate::fonts::default_collection(),
            font_generation: crate::font_install_generation(),
            collection_key: None,
            min_content: Default::default(),
        }
    }

    /// Construct an engine that shapes against `fc`: its bundled faces
    /// ([`crate::FontCollection::register_font`]), family aliases
    /// ([`crate::FontCollection::set_family_alias`]) and codepoint-range
    /// fallback chains ([`crate::FontCollection::set_fallback_chain`],
    /// [`crate::FontCollection::set_default_fallback`]) with its locale.
    ///
    /// A collection that carries chains but no faces or aliases shapes its
    /// chains over the faces [`Self::new`] would use. An empty collection is
    /// equivalent to [`Self::new`].
    pub fn with_font_collection(fc: crate::FontCollection) -> Self {
        // The build logic is shared with the app-wide install path
        // (`crate::install_font_collection`). A collection that carries
        // nothing the shaper reads takes the cheap shared default path.
        match crate::fonts::shaper_fonts(&fc, || crate::fonts::default_collection().skia) {
            Some(collection) => Self {
                font_collection: collection,
                font_generation: crate::font_install_generation(),
                collection_key: Some(crate::shaping_key::CollectionKey::new()),
                min_content: Default::default(),
            },
            None => Self::new(),
        }
    }

    /// The styled min-content width of `items` under `base`: the probe's
    /// answer, shaped once per distinct paragraph and remembered.
    pub(crate) fn styled_min_content(&self, items: &[StyledLayoutItem], base: &TextStyle) -> f32 {
        if let Some(width) = self.min_content.borrow().get(items, base) {
            return width;
        }
        let width = styled_min_content_width(&self.font_collection, items, base);
        self.min_content.borrow_mut().insert(items, base, width);
        width
    }

    /// Lay out `text` styled with `style`, wrapping at `width`
    /// (logical pixels).
    ///
    /// Pass `f32::INFINITY` for no-wrap (single-logical-line) shaping;
    /// pass `0.0` for narrowest-possible (one grapheme per line where
    /// Skia is able). `width < 0.0` is treated as `0.0` by the shaper
    /// — no panic.
    ///
    /// Returns a multi-line [`LaidOutParagraph`]; consumers query
    /// `intrinsic_size`, `hit_test`, `caret_rect`, `selection_rects`,
    /// `line_range`, `line_count` against the returned value.
    ///
    /// This is a thin default-forward over
    /// [`Self::layout_with_paragraph_options`] with
    /// [`ParagraphOptions::default()`] — no line cap, no ellipsis, no
    /// line-height override — so the shaped paragraph + stamped
    /// `PaintCacheKey` are byte-identical to a layout with no paragraph
    /// options applied. Every
    /// existing caller (`text_area.rs`, the read-only `Text` paint path)
    /// is unperturbed.
    pub fn layout(
        &self,
        text: &str,
        style: &TextStyle,
        width: f32,
        fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph {
        self.layout_with_paragraph_options(
            text,
            style,
            width,
            ParagraphOptions::default(),
            fallback,
        )
    }

    /// Lay out `text` with `style` at `width`, honouring the
    /// paragraph-level [`ParagraphOptions`] (visible-line cap, last-line
    /// ellipsis, inter-line line-height multiplier).
    ///
    /// This is the params-carrying entry the `Text` paragraph-layout
    /// builders (`max_lines` / `truncation` / `line_height`) route
    /// through. The discriminants ride the [`PaintCacheKey`](openapp_paint::PaintCacheKey) (via
    /// `with_paragraph_options`) so a clamped / re-spaced paragraph does
    /// NOT ghost-collide with the uncapped / default-spacing one at the
    /// same `(text, width)` in the per-Painter LRU.
    ///
    /// [`ParagraphOptions::default()`] produces a paragraph byte-identical
    /// to [`Self::layout`]'s historical output (no `set_max_lines` /
    /// `set_ellipsis` / `set_height` call), which is exactly what
    /// `layout`'s default-forward relies on.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a native paragraph whose source and geometry tables disagree.
    pub fn layout_with_paragraph_options(
        &self,
        text: &str,
        style: &TextStyle,
        width: f32,
        opts: ParagraphOptions,
        fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph {
        let fallback = crate::Direction::from(fallback);
        if crate::layout_types::normalized_first_line(opts.first_line) != 0.0
            || (finite_positive_tab_width(opts.tab_width).is_some() && text.contains('\t'))
        {
            return self
                .prepare_plain_candidate(text, style, width, opts, fallback)
                .expect("native paragraph source and geometry must agree");
        }
        // w5-147: `Auto` resolves HERE, against this entry's `fallback`; the
        // builders below see an explicit direction.
        let style = &resolved_style(style, text, fallback);
        // tab-stops v1: the tabbed build engages ONLY when the SSOT accepts
        // the stop width AND the text actually contains a tab. A tab-less
        // text under a tab-configured caller shapes byte-identically to the
        // default path (there is no gap to insert), so it takes the default
        // build + the default cache key — sound sharing, no spurious split.
        let engaged_tab_width =
            finite_positive_tab_width(opts.tab_width).filter(|_| text.contains('\t'));
        // Tab state: the byte-reconciliation map + the emitted gap widths
        // (tab emission order) the wrap-aware iteration below consumes.
        let mut tab_state: Option<(TabbedMap, Vec<f32>)> = None;
        // w5-105a: a right-to-left paragraph laid out at infinite width settles
        // (`crate::paragraph::settle_right_to_left`).
        let settle = crate::paragraph::settles_at_infinite_width(
            crate::bidi::built_direction(style.direction, text) == crate::bidi::Direction::Rtl,
            width.max(0.0),
        );
        let mut paragraph = match engaged_tab_width {
            Some(tw) => {
                let (p, map, gaps) = build_tabbed_skia_paragraph(
                    &self.font_collection,
                    text,
                    style,
                    &opts,
                    tw,
                    None,
                    settle,
                );
                tab_state = Some((map, gaps));
                p
            }
            None => build_skia_paragraph(&self.font_collection, text, style, &opts, settle),
        };
        // Skia clamps `width < 0` to 0 internally; we forward as-is
        // and document the behaviour in rustdoc above.
        //
        // P4.13 CSS line-break contract (`word-break: normal` /
        // `overflow-wrap: normal`): Skia's textlayout applies a
        // BREAK-ANYWHERE grapheme fallback when a single unbreakable
        // word is wider than the layout budget — a 60-glyph spaceless
        // word at width=40 wraps into ~12 grapheme lines. CSS keeps
        // words whole and OVERFLOWS instead. skia-safe 0.93.1 exposes
        // no `word-break`/`break-strategy` knob on `ParagraphStyle`
        // (only `set_max_lines`), so we honor the contract by raising
        // the layout width up to the paragraph's min-content width (the
        // widest indivisible word, derived from the oracle below). At
        // that width Skia has no sub-word break to take, so each word
        // stays whole and the run overflows the caller's narrow budget —
        // exactly CSS `overflow-wrap: normal`. Soft wrapping at SPACES
        // is unaffected (min-content < the space-separated full width).
        let effective_width = {
            let req = width.max(0.0);
            // An explicit line cap plus ellipsis must honor the requested
            // width, even for an indivisible token (formula, URL, identifier).
            // The normal word-overflow floor otherwise prevents truncation.
            if req.is_finite()
                && opts.overflow_wrap == crate::OverflowWrap::Normal
                && !(opts.ellipsis && opts.max_lines.is_some())
            {
                let min_content = css_min_content_width(&self.font_collection, text, style);
                // Skia's `apply_rounding_hack` rounds line widths UP to
                // integer pixels, so a word laid out at exactly its
                // reported `max_intrinsic_width` can still overflow by a
                // sub-pixel and trigger one grapheme break. Add a small
                // headroom (one logical pixel + a relative slack) above
                // min-content so the widest word fits whole. This budget
                // is INTERNAL to layout — it only suppresses the
                // sub-word break; every reported geometry width
                // (`intrinsic_size`, `longest_line`, line bounds) is
                // derived from glyph advances, not this budget, so the
                // overflow geometry the caller sees is unchanged.
                let floor = min_content * 1.001 + 1.0;
                req.max(floor)
            } else {
                req
            }
        };
        paragraph.layout(effective_width);
        // tab-stops v2 (wrap-aware): under a finite wrapping width, the v1
        // gaps (unwrapped-pen based) are only iteration 0 — re-derive each
        // gap from the visual row it actually landed on until the layout is
        // self-consistent (or the rebuild cap hits; the last layout is then
        // accepted). Infinite width / no soft wrap / RTL short-circuit
        // inside, returning the v1 paragraph untouched. Cache soundness:
        // the iterated result is a pure deterministic function of
        // `(text, style, width, opts)` — the exact tuple the `PaintCacheKey`
        // below is composed from — so a converged paragraph can never
        // poison a cache slot keyed for a different width or stop grid.
        if let (Some(tw), Some((map, gaps))) = (engaged_tab_width, tab_state.as_mut()) {
            let ltr = matches!(
                crate::bidi::built_direction(style.direction, text),
                crate::bidi::Direction::Ltr
            );
            iterate_wrapped_tab_gaps(
                &mut paragraph,
                map,
                core::mem::take(gaps),
                effective_width,
                tw,
                ltr,
                |g| {
                    let (p, m, _) = build_tabbed_skia_paragraph(
                        &self.font_collection,
                        text,
                        style,
                        &opts,
                        tw,
                        Some(g),
                        settle,
                    );
                    (p, m)
                },
            );
        }
        // w5-105a: after every layout at the requested width (tab iteration
        // included), a settling paragraph is relaid at its own width.
        crate::paragraph::settle_right_to_left(&mut paragraph, settle);
        let cache_key = self
            .shaping_key(style, &opts, fallback)
            .paint_cache_key(text, width);
        // Multi-script wrap-truncation recovery: detect + re-shape any tail Skia
        // dropped (see `synthetic_geometry`), so the dropped lines get real,
        // distinct vertical bands the query helpers can bind clicks/carets to.
        // Empty for every non-truncated paragraph (the common case) — the
        // detection is a cheap per-byte rect scan that finds no gap, and the
        // constructor stores `SyntheticGeometry::none()`.
        //
        // tab-stops v1: a TABBED paragraph instead builds a FULL-COVER
        // synthetic table (frontier = 0) from the paint path + the
        // placeholder rects. Skia's internal text carries a 3-byte U+FFFC
        // per tab gap while `LaidOutParagraph.text` stays the 1-byte-`\t`
        // SOURCE, so Skia's raw byte-range queries are index-shifted for
        // every byte past the first tab; the source-stamped table is the
        // single geometry oracle instead (`build_synthetic_tail`'s
        // Skia-byte scan would misread the placeholder stream, so the
        // tabbed builder replaces it wholesale on this path).
        // Card `w5-141`: the synthetic geometry reads each character's
        // direction under the base Skia shaped with.
        let rtl_base =
            crate::bidi::built_direction(style.direction, text) == crate::bidi::Direction::Rtl;
        let synthetic = match &tab_state {
            Some((map, _)) => build_tabbed_geometry(&mut paragraph, text, map, rtl_base),
            // w5-152: one geometry — Skia's, asked in UTF-16 units.
            None => crate::synthetic_geometry::SyntheticGeometry::none(),
        };
        let laid = LaidOutParagraph::__p2_3_from_skia_parts_with_synthetic(
            paragraph,
            text.to_owned(),
            cache_key,
            synthetic,
        );
        // Card `w5-141c`: the base the characters' levels resolve under.
        let laid = laid.with_glyph_paint(style.glyph_paint);
        laid.set_rtl_base(rtl_base);
        // w5-105a: an empty paragraph's caret stands at its line's start.
        if text.is_empty() {
            laid.set_empty_line_start(
                crate::bidi::built_direction(style.direction, text) == crate::bidi::Direction::Rtl,
                style.align,
                effective_width,
            );
        }
        laid
    }

    /// Native first-line/tab preparation. Failures indicate inconsistent
    /// builder emissions or unsupported native drawing operations.
    pub(crate) fn prepare_plain_candidate(
        &self,
        text: &str,
        style: &TextStyle,
        width: f32,
        opts: ParagraphOptions,
        fallback: crate::Direction,
    ) -> Result<LaidOutParagraph, crate::source_projection::ProjectionError> {
        let first = crate::layout_types::normalized_first_line(opts.first_line);
        let tabs = finite_positive_tab_width(opts.tab_width).is_some() && text.contains('\t');
        if first == 0.0 && !tabs {
            return Ok(self.layout_with_paragraph_options(
                text,
                style,
                width,
                opts,
                fallback.into(),
            ));
        }
        let style = resolved_style(style, text, fallback);
        let rtl =
            crate::bidi::built_direction(style.direction, text) == crate::bidi::Direction::Rtl;
        let key = self
            .shaping_key(&style, &opts, fallback)
            .paint_cache_key(text, width);
        first_line_construction::prepare_candidate(
            self,
            first_line_construction::MeasuredInput::Plain(text),
            text.to_owned(),
            &style,
            &opts,
            width,
            rtl,
            Some(key),
            None,
        )
    }

    /// Native measured styled-item preparation. All original providers have
    /// already run; no bounded native rebuild invokes an object callback.
    /// Ordinary zero/no-tab input retains its historical construction path.
    pub(crate) fn prepare_styled_items_candidate(
        &self,
        items: &[StyledLayoutItem],
        base: &TextStyle,
        width: f32,
        opts: ParagraphOptions,
        fallback: crate::Direction,
    ) -> Result<LaidOutParagraph, crate::source_projection::ProjectionError> {
        let first = crate::layout_types::normalized_first_line(opts.first_line);
        let tabs = finite_positive_tab_width(opts.tab_width).is_some()
            && items
                .iter()
                .any(|item| matches!(item,StyledLayoutItem::Text{text,..} if text.contains('\t')));
        if first == 0.0 && !tabs {
            return Ok(self.layout_styled_items_with_options(
                items,
                base,
                width,
                opts,
                fallback.into(),
            ));
        }
        let text_only = styled_items_text_only(items);
        let base = resolved_style(base, &text_only, fallback);
        let rtl =
            crate::bidi::built_direction(base.direction, &text_only) == crate::bidi::Direction::Rtl;
        first_line_construction::prepare_candidate(
            self,
            first_line_construction::MeasuredInput::Styled(items),
            styled_items_retained_text(items),
            &base,
            &opts,
            width,
            rtl,
            None,
            None,
        )
    }

    /// Lay out a styled (N-run) model: each run of the
    /// model gets its own Skia `TextStyle` folded from the run's [`RichStyle`]
    /// OVER the widget `base` (font family + size INHERIT from `base`,
    /// never per-run), wrapping at `width` (logical pixels, `f32::INFINITY`
    /// = no-wrap).
    ///
    /// This is the styled counterpart of [`Self::layout`]; it returns the SAME
    /// [`LaidOutParagraph`] wrapper, so every downstream query
    /// (`intrinsic_size` / `caret_rect` / `selection_rects` /
    /// `placeholder_rects` / `paint`) works unchanged. The single-style path
    /// ([`Self::layout`] / [`crate::LaidOutParagraph::from_simple_string`]) is
    /// byte-for-byte untouched — a 1-run default-[`RichStyle`] styled
    /// paragraph shapes identically to the single-style layout over the same
    /// text + base (the font-inheritance soundness obligation the behavioral
    /// witness pins).
    ///
    /// `M` is any styled model over the framework-default [`RichStyle`]
    /// (`StyledString` out of the box, or an app model that binds
    /// `Style = RichStyle`). The model carries TEXT runs only; the inline-block
    /// placeholder seam is on [`Self::layout_styled_items`] (a model has no
    /// notion of an embedded block — the widget interleaves block placeholders
    /// via that entry point).
    ///
    /// `#[doc(hidden)] pub`: reachable cross-crate (the `RichTextField`/
    /// `RichTextArea` widgets + their behavioral witness drive it) but OFF
    /// the documented public surface, and foreign-type-clean (it takes
    /// only `openapp-text` types + primitives and returns `LaidOutParagraph` —
    /// no `skia_safe::*` leaks). This is the `ReplaceAllTransactionState`
    /// `#[doc(hidden)] pub` precedent.
    ///
    /// **RDA-PP C2:** thin default-forward over
    /// [`Self::layout_styled_with_options`] with [`ParagraphOptions::default()`]
    /// — no line-height override / no tab stops — so a caller that does not
    /// carry paragraph options shapes byte-identically to the pre-C2 output.
    #[doc(hidden)]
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

    /// **RDA-PP C2** — [`Self::layout_styled`] with [`ParagraphOptions`] threaded
    /// through. Honours `opts.line_height` (the CSS `line-height` analogue,
    /// applied per-run through the finiteness SSOT) and `opts.tab_width` (the
    /// tab-stops feature) on the styled path; `max_lines` / `ellipsis` remain
    /// documented-inert here (the styled builder has never consumed them).
    ///
    /// [`ParagraphOptions::default()`] shapes byte-identically to the pre-C2
    /// [`Self::layout_styled`] output — the default path makes no new Skia call.
    ///
    /// `#[doc(hidden)] pub` per the same rationale as [`Self::layout_styled`].
    #[doc(hidden)]
    pub fn layout_styled_with_options<M>(
        &self,
        model: &M,
        base: &TextStyle,
        width: f32,
        opts: ParagraphOptions,
        fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph
    where
        M: StyledTextModel,
        M::Style: crate::resolved_style::ShapedRunStyle,
    {
        // Styled-shaping seam: the model's OWN run-style vocabulary enters
        // here and is resolved to the plain shaping input
        // (`ResolvedRunStyle`) at collection time — `StyledLayoutItem`
        // stays non-generic and the Skia fold consumes one type. `RichStyle`
        // models resolve to the pre-seam fold values byte-for-byte
        // (`resolved_style.rs`), so this generalization is invisible to
        // every existing consumer.
        // Materialize the model's runs into text layout items. `runs_in` over
        // `0..len()` yields styled runs the StyledTextModel contract explicitly
        // permits in ANY ORDER ("Implementations may return runs in any order;
        // the framework sorts" — styled_model.rs). THIS is the framework's
        // primary `runs_in` consumer, so it MUST honor that contract: a
        // conformant custom model (or the `DynStyledTextModel` escape hatch)
        // returning runs out of document order, overlapping, gapped, or with an
        // end past `len` must still lay out the document's text in BYTE ORDER —
        // never scrambled, dropped, duplicated, or a slice-OOB panic.
        //
        // The reconciliation, done over CONCRETE `BytePos` so it composes with
        // any conformant impl:
        //   1. clamp each run's range to `[0, len]` (a run end past `len` would
        //      panic `text_slice`; an inverted range is dropped),
        //   2. sort the surviving runs by ascending start (the "framework
        //      sorts" obligation),
        //   3. sweep left-to-right reconstructing a CONTIGUOUS, NON-OVERLAPPING
        //      cover of `0..len`: a gap between runs is filled with a
        //      default-styled run (no text loss), an overlap is clipped to the
        //      already-emitted frontier (no duplicated text), and a leading gap
        //      / trailing gap are filled too.
        // The retained text is therefore ALWAYS `model.text_slice(0..len)` in
        // document order, whatever order/coverage `runs_in` returned. The
        // shipped `StyledString` already emits ascending, contiguous,
        // non-overlapping runs, so this is the IDENTITY transform for it (the
        // single-style + 1-run goldens are byte-unchanged).
        let items = styled_text_items(model);
        self.layout_styled_items_with_options(&items, base, width, opts, fallback)
    }

    /// Lay out a styled model that carries inline OBJECTS —
    /// the placeholder-bearing counterpart of [`Self::layout_styled`]. Walks the
    /// model's runs into styled text spans (via [`styled_text_items`], the exact
    /// reconciliation [`Self::layout_styled`] uses), then SPLITS those spans at
    /// each object's `U+FFFC` byte and interleaves a
    /// [`StyledLayoutItem::Placeholder`] sized by the app `measure` hook.
    ///
    /// Returns an [`crate::ObjectParagraph`] — the shaped paragraph plus the
    /// document-order list of [`crate::ObjectId`]s, so a caller maps each
    /// reserved placeholder rect back to its object through a TYPED accessor
    /// ([`crate::ObjectParagraph::object_rects`]) rather than a bare index.
    ///
    /// # The measure hook
    ///
    /// `measure: FnMut(ObjectId, &Rc<dyn Any>, &ObjectMeasureCtx) -> Size` is a
    /// plain closure, NOT a trait: it is a pure measurement seam (given the
    /// payload + the object's style context, produce the intrinsic size),
    /// exactly the shape of `BlockRenderer::layout` / `DocEmbedRenderer::measure`
    /// — never an `on_*` event callback, so it does not violate
    /// reactive-by-design. The app downcasts the shared payload to lay its block
    /// out.
    ///
    /// The [`crate::ObjectMeasureCtx`] carries the available inline
    /// width AND the fully resolved effective style of the object's OWN `U+FFFC`
    /// character — the run covering the object's byte folded over `base` (the
    /// same fold every text run gets), so an object measures like the
    /// character it is (Option 3) and scales with its surrounding text.
    ///
    /// # Version- AND style-keyed measure caching
    ///
    /// Each object's size is resolved through `cache`
    /// ([`crate::ObjectMeasureCache`]) keyed on `(ObjectId, version, width,
    /// style)` — the [`crate::DocLayoutIndex`] discipline. An unchanged version
    /// AND width AND resolved style HITS the cache (the hook is not called); a
    /// payload change the app signals via [`crate::StyledString::touch_object`]
    /// bumps the version and forces a re-measure (mirroring `touch_embed` for
    /// block embeds), and a style change (a paragraph or run reformat, which
    /// bumps the PARAGRAPH version not the object version) misses on the style
    /// hash so the object re-measures under its new character style.
    ///
    /// # Pure-text parity
    ///
    /// An EMPTY `objects` slice produces items byte-identical to
    /// [`Self::layout_styled_with_options`] under the same `opts` (the splice is
    /// the identity transform), so a model with no objects shapes identically
    /// down to the last glyph rect.
    ///
    /// **RDA-PP C2:** `opts: ParagraphOptions` is a direct param (owner-approved
    /// breaking change — framework unreleased, no compat shim). It is forwarded
    /// to the styled build, so the objects path honours `opts.line_height` (and
    /// tab stops) exactly as the pure-text styled path.
    ///
    /// `#[doc(hidden)] pub` per the same rationale as [`Self::layout_styled`].
    #[doc(hidden)]
    #[allow(clippy::too_many_arguments)]
    pub fn layout_styled_with_objects<M, F>(
        &self,
        model: &M,
        objects: &[crate::inline_object::InlineObject],
        base: &TextStyle,
        width: f32,
        opts: ParagraphOptions,
        cache: &mut crate::inline_object::ObjectMeasureCache,
        measure: F,
        fallback: crate::LayoutDirection,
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
        let fallback = crate::Direction::from(fallback);
        self.layout_items_with_objects(
            styled_text_items(model),
            crate::inline_object::ObjectLayoutRequest {
                objects,
                base,
                width,
                opts,
                cache,
                measure,
                transient_measure: None,
                baseline: None,
                fallback,
            },
        )
    }

    pub(crate) fn layout_native_with_objects<F>(
        &self,
        text: &crate::StyledString,
        defaults: &crate::RichStyle,
        source: (&crate::ParagraphFormatting, crate::ParagraphProps),
        request: crate::inline_object::ObjectLayoutRequest<'_, F>,
        tabs: &crate::ParagraphTabs,
    ) -> crate::inline_object::ObjectParagraph
    where
        F: FnMut(
            crate::ObjectId,
            &std::rc::Rc<dyn std::any::Any>,
            &crate::ObjectMeasureCtx,
        ) -> openapp_geo::Size,
    {
        use crate::ShapedRunStyle as _;
        let items = styled_text_items_with(
            text,
            |style| source.0.effective_run(source.1, style).resolve(),
            defaults.resolve(),
        );
        let (paragraph, ids, contexts) = self.layout_items_with_objects_core(
            items,
            request,
            |items, base, width, opts, fallback| {
                self.layout_styled_items_with_tab_stops(
                    items,
                    base,
                    width,
                    opts,
                    tabs,
                    fallback.into(),
                )
            },
        );
        crate::inline_object::ObjectParagraph::__new(paragraph.with_object_contexts(contexts), ids)
    }

    fn layout_items_with_objects<F>(
        &self,
        text_items: Vec<StyledLayoutItem>,
        request: crate::inline_object::ObjectLayoutRequest<'_, F>,
    ) -> crate::inline_object::ObjectParagraph
    where
        F: FnMut(
            crate::ObjectId,
            &std::rc::Rc<dyn std::any::Any>,
            &crate::ObjectMeasureCtx,
        ) -> openapp_geo::Size,
    {
        let (paragraph, ids, contexts) = self.layout_items_with_objects_core(
            text_items,
            request,
            |items, base, width, opts, fallback| {
                self.layout_styled_items_with_options(items, base, width, opts, fallback.into())
            },
        );
        crate::inline_object::ObjectParagraph::__new(paragraph.with_object_contexts(contexts), ids)
    }

    fn layout_items_with_objects_core<F, P, R>(
        &self,
        text_items: Vec<StyledLayoutItem>,
        request: crate::inline_object::ObjectLayoutRequest<'_, F>,
        prepare: P,
    ) -> (R, Vec<crate::ObjectId>, Vec<crate::ObjectPaintCtx>)
    where
        F: FnMut(
            crate::ObjectId,
            &std::rc::Rc<dyn std::any::Any>,
            &crate::ObjectMeasureCtx,
        ) -> openapp_geo::Size,
        P: FnOnce(&[StyledLayoutItem], &TextStyle, f32, ParagraphOptions, crate::Direction) -> R,
    {
        let crate::inline_object::ObjectLayoutRequest {
            objects,
            base,
            width,
            opts,
            cache,
            mut measure,
            mut transient_measure,
            mut baseline,
            fallback,
        } = request;
        // Resolve each object's size through the version-keyed cache, in
        // document (byte) order. `sort_by_key` is defensive: `objects()`
        // enumerates ascending, but a caller assembling the slice by hand must
        // still splice correctly.
        let mut sorted: Vec<&crate::inline_object::InlineObject> = objects.iter().collect();
        sorted.sort_by_key(|o| o.pos.0);
        let measured: Vec<MeasuredObject> = sorted
            .iter()
            .map(|o| {
                // Card R2 (Option 3): the object's measure style is the resolved
                // effective style of its OWN U+FFFC character — the run covering
                // `o.pos` folded over the block `base` (the SAME D9 fold every
                // text run gets). `text_items` already carries each run's
                // `ResolvedRunStyle`, so the fold reuses the exact per-field
                // inheritance the shaper applies.
                let style = effective_object_style(&text_items, o.pos.0, base);
                let ctx = crate::inline_object::ObjectMeasureCtx {
                    avail_width: width,
                    style,
                };
                let (size, baseline_offset) = transient_measure
                    .as_mut()
                    .and_then(|measure| {
                        let default = crate::ResolvedRunStyle::default();
                        let run =
                            effective_object_run_style(&text_items, o.pos.0).unwrap_or(&default);
                        measure(o.id, o.pos, &o.payload, &ctx, run)
                    })
                    .unwrap_or_else(|| {
                        let size = cache.measure(o.id, o.version, &o.payload, &ctx, &mut measure);
                        let offset = baseline
                            .as_mut()
                            .map_or(o.baseline_offset, |baseline| baseline(&o.payload, &ctx));
                        (size, offset)
                    });
                // Keep the raw cached measurement for failure provenance,
                // but never pass NaN/infinity into a native placeholder.
                let size = openapp_geo::Size {
                    width: if size.width.is_finite() {
                        size.width
                    } else {
                        0.0
                    },
                    height: if size.height.is_finite() {
                        size.height
                    } else {
                        0.0
                    },
                };
                MeasuredObject {
                    context: crate::ObjectPaintCtx {
                        measure: ctx,
                        run: effective_object_run_style(&text_items, o.pos.0)
                            .cloned()
                            .unwrap_or_default(),
                    },
                    pos: o.pos.0,
                    size,
                    align: o.align,
                    id: o.id,
                    // Card R3: carry the per-object internal-baseline offset
                    // through to the placeholder build site.
                    baseline_offset,
                }
            })
            .collect();

        // Splice placeholders into the text spans at each object's U+FFFC byte.
        let (items, ids, contexts) = splice_object_placeholders(text_items, &measured);
        // RDA-PP C2: forward the paragraph options so the objects path honours
        // `line_height` (and tab stops) exactly as the pure-text styled path —
        // an empty `objects` slice still shapes byte-identically to
        // `layout_styled_with_options` (the splice is the identity transform).
        let paragraph = prepare(&items, base, width, opts, fallback);
        (paragraph, ids, contexts)
    }

    /// Lay out an explicit sequence of styled-layout
    /// items — styled text spans AND inline-block placeholders — wrapping at
    /// `width`. This is the placeholder-capable styled-layout entry point the
    /// widget layout/paint pass drives when a flow interleaves embedded blocks
    /// (images / equations / charts) between styled text spans.
    ///
    /// Each [`StyledLayoutItem::Text`] run folds its [`RichStyle`] over `base`
    /// and is `push_style` / `add_text` / `pop`'d (the `pop` is
    /// load-bearing — without it the next run inherits this run's style).
    /// Each [`StyledLayoutItem::Placeholder`] reserves a `width × height`
    /// line-box rect via Skia `add_placeholder`; after layout, the reserved
    /// rects are queryable via
    /// [`crate::LaidOutParagraph::placeholder_rects`] in document order, and
    /// Skia flows the surrounding text around the placeholder on the baseline.
    ///
    /// Under the `NoBlockRenderer` default `B` the block type is
    /// uninhabited, so a plain styled widget never emits a
    /// [`StyledLayoutItem::Placeholder`] — `placeholder_rects` is always empty
    /// and this path shapes pure styled text.
    ///
    /// `#[doc(hidden)] pub` per the same rationale as [`Self::layout_styled`].
    ///
    /// **tab-stops v1:** thin default-forward over
    /// [`Self::layout_styled_items_with_options`] with
    /// [`ParagraphOptions::default()`] — no tab stops — so the shaped
    /// paragraph is byte-identical to the pre-tab-stops output for every
    /// existing caller (`layout_styled`, `LineShapeCache::shape_highlighted`,
    /// the p6 widgets).
    #[doc(hidden)]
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

    /// **tab-stops v1 + RDA-PP C2** — [`Self::layout_styled_items`] with
    /// [`ParagraphOptions`] threaded through. This styled path now honours
    /// `opts.tab_width` (the tab-stops feature) AND `opts.line_height` (the CSS
    /// `line-height` analogue — the per-run `set_height` override the
    /// single-style path ships, routed through the finiteness SSOT so a
    /// non-finite / non-positive multiplier is rejected to natural metrics; it
    /// composes with tab stops, growing the line box vertically while the tab
    /// x-grid is untouched). `opts.max_lines` / `opts.ellipsis` remain
    /// documented-INERT here (the styled builder has never consumed them —
    /// passing them is documented-inert, not a silent half-support).
    ///
    /// When the SSOT accepts `tab_width` AND any text item contains a `\t`,
    /// each text run is split at its tabs (a `HighlightSpan` run straddling
    /// a tab becomes two same-styled runs) and a stop-aligned gap
    /// placeholder is interleaved per tab; the pen is measured per piece
    /// with the piece's TRUE folded style (metric-changing spans change
    /// advances, so a base-styled probe would mis-place the stop). Under a
    /// finite wrapping width the stops are WRAP-AWARE (v2): the same
    /// fixed-point iteration as the plain path re-derives each gap from the
    /// visual row it landed on ([`iterate_wrapped_tab_gaps`]). The
    /// returned paragraph carries a full-cover source-stamped synthetic
    /// geometry table, so every byte-range query answers in SOURCE bytes
    /// (`\t` = 1 byte) even though Skia's internal stream carries a 3-byte
    /// U+FFFC per gap. Existing user block placeholders keep working: they
    /// are tracked alongside the tab gaps and enter the table as their
    /// reserved rects (note: `placeholder_rects` reports tab gaps AND user
    /// blocks in emission order on this path — a tabbed flow that also
    /// embeds blocks must skip the tab entries; recorded v1 bound).
    ///
    /// `#[doc(hidden)] pub` per the same rationale as
    /// [`Self::layout_styled`].
    /// Lay out measured styled content using an immutable custom tab ruler.
    /// Native line geometry owns gaps, cursor positions, and object placement.
    /// Decimal separators are explicit; no process-global locale is consulted.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a native custom-tab layout that loses its source identity or produces non-finite geometry.
    #[doc(hidden)]
    pub fn layout_styled_items_with_tab_stops(
        &self,
        items: &[StyledLayoutItem],
        base: &TextStyle,
        width: f32,
        mut opts: ParagraphOptions,
        tabs: &crate::ParagraphTabs,
        fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph {
        let fallback = crate::Direction::from(fallback);
        if !tabs.is_engaged()
            || !items
                .iter()
                .any(|item| matches!(item, StyledLayoutItem::Text {text,..} if text.contains('\t')))
        {
            return self.layout_styled_items_with_options(
                items,
                base,
                width,
                opts,
                fallback.into(),
            );
        }
        opts.tab_width = Some(tabs.fallback_interval());
        let text_only = styled_items_text_only(items);
        let base = resolved_style(base, &text_only, fallback);
        let rtl = crate::bidi::built_direction(base.direction, &text_only) == crate::Direction::Rtl;
        first_line_construction::prepare_candidate(
            self,
            first_line_construction::MeasuredInput::Styled(items),
            styled_items_retained_text(items),
            &base,
            &opts,
            width,
            rtl,
            None,
            Some(tabs),
        )
        .expect("native custom tabs must retain source identity and finite geometry")
    }

    #[doc(hidden)]
    /// # Panics
    ///
    /// Only on a broken internal invariant: a native paragraph whose source and geometry tables disagree.
    pub fn layout_styled_items_with_options(
        &self,
        items: &[StyledLayoutItem],
        base: &TextStyle,
        width: f32,
        opts: ParagraphOptions,
        fallback: crate::LayoutDirection,
    ) -> LaidOutParagraph {
        let fallback = crate::Direction::from(fallback);
        if crate::layout_types::normalized_first_line(opts.first_line) != 0.0
            || (finite_positive_tab_width(opts.tab_width).is_some()
                && items.iter().any(
                    |item| matches!(item, StyledLayoutItem::Text{text,..} if text.contains('\t')),
                ))
        {
            return self
                .prepare_styled_items_candidate(items, base, width, opts, fallback)
                .expect("native paragraph source and geometry must agree");
        }
        // w5-147: `Auto` resolves HERE, against the runs' text and this
        // entry's `fallback`; the builders (tabbed or not) see an explicit
        // direction.
        let base = &resolved_style(base, &styled_items_text_only(items), fallback);
        // tab-stops v1 gate — mirrors the plain path: engage only on a
        // finite-positive stop width AND an actual `\t` in some text run.
        let engaged_tab_width = finite_positive_tab_width(opts.tab_width).filter(|_| {
            items
                .iter()
                .any(|i| matches!(i, StyledLayoutItem::Text { text, .. } if text.contains('\t')))
        });
        if let Some(tw) = engaged_tab_width {
            return self.layout_styled_items_tabbed(items, base, width, tw, &opts);
        }
        // w5-105a: a right-to-left paragraph laid out at infinite width settles.
        // (w5-141: the synthetic geometry reads each character's direction
        // under the same base.)
        let rtl_base = crate::bidi::built_direction(base.direction, &styled_items_text_only(items))
            == crate::bidi::Direction::Rtl;
        let settle = crate::paragraph::settles_at_infinite_width(rtl_base, width.max(0.0));
        let mut paragraph =
            build_styled_skia_paragraph(&self.font_collection, items, base, &opts, settle);
        // Mirror `layout`'s CSS `overflow-wrap: normal` budget: raise the
        // layout width up to the min-content width (widest indivisible token)
        // of the concatenated text so a single unbreakable word overflows the
        // caller's narrow budget instead of taking Skia's break-anywhere
        // grapheme fallback. Geometry the caller reads is derived from glyph
        // advances, not this budget, so it is unchanged. Placeholders carry no
        // text, so they do not participate in min-content.
        // The width the paragraph ends up laid out at.
        let effective_width = {
            let req = width.max(0.0);
            // An explicit line cap plus ellipsis must honor the requested
            // width, even for an indivisible token (formula, URL, identifier).
            // The normal word-overflow floor otherwise prevents truncation.
            if req.is_finite()
                && opts.overflow_wrap == crate::OverflowWrap::Normal
                && !(opts.ellipsis && opts.max_lines.is_some())
            {
                // CSS `overflow-wrap: normal` min-content MUST be measured with
                // each token's OWN style — a bold/italic/heavier run shapes its
                // widest token ~7-9% wider than the base/Regular face, so a
                // base-styled probe under-reports the floor and Skia takes its
                // break-anywhere grapheme fallback ON the heavier run, breaking a
                // bold word mid-word at a finite width while the identical plain
                // word overflows whole (the single-style path's contract). The
                // styled min-content probe splits the concatenated text on
                // whitespace and shapes each indivisible token with its TRUE
                // per-run styles (a token that itself spans a run boundary —
                // e.g. a bold prefix + plain suffix forming one word — is shaped
                // with both styles), then takes the max. Placeholders carry no
                // text, so they do not participate.
                let floor = |min_content: f32| min_content * 1.001 + 1.0;
                if laid_out_knows_min_content(items, &opts) {
                    // The shaped paragraph measures its own widest
                    // unbreakable unit, so the probe's second shaping of the
                    // same text is spared. Skia measures that unit only on a
                    // layout that holds it unbroken: once a line breaks a
                    // too-long word, the word is measured from the break,
                    // and a zero width reports one cluster. So a layout
                    // whose widest line does not fit is laid out again
                    // without a width limit before the floor is read.
                    // Laying out again only breaks the lines again.
                    paragraph.layout(req);
                    let mut laid_at = req;
                    if paragraph.max_intrinsic_width() > req {
                        paragraph.layout(f32::INFINITY);
                        laid_at = f32::INFINITY;
                    }
                    let width = req.max(floor(paragraph.min_intrinsic_width()));
                    if width != laid_at {
                        paragraph.layout(width);
                    }
                    width
                } else {
                    let width = req.max(floor(self.styled_min_content(items, base)));
                    paragraph.layout(width);
                    width
                }
            } else {
                paragraph.layout(req);
                req
            }
        };
        // w5-105a: after every layout at the requested width (tab iteration
        // included), a settling paragraph is relaid at its own width.
        crate::paragraph::settle_right_to_left(&mut paragraph, settle);
        // The styled path threads no `PaintCacheKey` (the single-style LRU key
        // is composed from one (text, family, size, color, width) tuple, which
        // does not describe an N-run paragraph). A styled paragraph is keyed
        // `None` — it paints every frame until p6-05+ adds a styled-aware key.
        // This keeps the single-style cache-coherence guards untouched (the
        // styled path never collides into the single-style key space). The
        // retained text includes a U+FFFC per placeholder so the byte-range
        // query helpers stay aligned with Skia's text+placeholder indexing.
        let retained = styled_items_retained_text(items);
        // Multi-script wrap-truncation recovery, SAME medicine as the
        // single-style exit above: without the synthetic table, every
        // byte-range query (caret_rect / hit_test / selection_rects) on a
        // styled paragraph containing any multibyte scalar answers from
        // Skia's broken raw rects — observed as caret/selection/click all
        // shifted one char rightward past an `é` at ∞ width (CodeArea
        // syntax highlighting was the first ∞-width styled consumer to
        // hit it). Guard: text-only item sets. A placeholder emits no
        // glyphs, so the tail detector would misread the U+FFFC as a
        // dropped tail; placeholder paragraphs keep the pre-existing
        // no-synthetic behavior (finite-width RichTextArea block case).
        let text_only = items
            .iter()
            .all(|i| matches!(i, StyledLayoutItem::Text { .. }));
        let empty = retained.is_empty();
        let laid = if text_only {
            // w5-152: one geometry — Skia's, asked in UTF-16 units.
            let synthetic = crate::synthetic_geometry::SyntheticGeometry::none();
            LaidOutParagraph::__p2_3_from_skia_parts_uncached_with_synthetic(
                paragraph, retained, synthetic,
            )
        } else {
            LaidOutParagraph::__p2_3_from_skia_parts(paragraph, retained)
        };
        // Card `w5-141c`: the base the characters' levels resolve under.
        let laid = laid.with_glyph_paint(base.glyph_paint);
        laid.set_rtl_base(rtl_base);
        // w5-105a: an empty paragraph's caret stands at its line's start.
        if empty {
            laid.set_empty_line_start(
                crate::bidi::built_direction(base.direction, "") == crate::bidi::Direction::Rtl,
                base.align,
                effective_width,
            );
        }
        laid
    }

    /// **tab-stops v1** — the engaged tabbed styled build (private; reached
    /// only through [`Self::layout_styled_items_with_options`]'s gate, so
    /// `tw` is already SSOT-accepted and some text item contains a `\t`).
    ///
    /// Note the "placeholder items disable synthetic" guard of the untabbed
    /// styled exit does NOT apply here: tab-gap placeholders are OURS —
    /// tracked byte-exactly in the [`TabbedMap`] — and user block
    /// placeholders enter the full-cover table as their reserved rects, so
    /// the tabbed synthetic builder runs regardless. (Without it, every
    /// byte-range query would answer from Skia's U+FFFC-shifted byte space —
    /// off by 2 bytes per preceding tab.)
    fn layout_styled_items_tabbed(
        &self,
        items: &[StyledLayoutItem],
        base: &TextStyle,
        width: f32,
        tw: f32,
        opts: &ParagraphOptions,
    ) -> LaidOutParagraph {
        // w5-105a: a right-to-left paragraph laid out at infinite width settles.
        // (w5-141: the synthetic geometry reads each character's direction
        // under the same base.)
        let rtl_base = crate::bidi::built_direction(base.direction, &styled_items_text_only(items))
            == crate::bidi::Direction::Rtl;
        let settle = crate::paragraph::settles_at_infinite_width(rtl_base, width.max(0.0));
        let (mut paragraph, mut map, gaps) = build_tabbed_styled_skia_paragraph(
            &self.font_collection,
            items,
            base,
            tw,
            None,
            opts,
            settle,
        );
        // Mirror the untabbed styled exit's CSS `overflow-wrap: normal`
        // budget. `\t` is Unicode whitespace, so `split_whitespace` inside
        // the min-content probe already treats each tab as a break
        // opportunity — the widest indivisible token never spans a tab,
        // which is exactly the min-content semantics the tab feature keeps
        // (a tab is a break opportunity, not part of any word).
        let effective_width = {
            let req = width.max(0.0);
            // An explicit line cap plus ellipsis must honor the requested
            // width, even for an indivisible token (formula, URL, identifier).
            // The normal word-overflow floor otherwise prevents truncation.
            if req.is_finite()
                && opts.overflow_wrap == crate::OverflowWrap::Normal
                && !(opts.ellipsis && opts.max_lines.is_some())
            {
                let min_content = self.styled_min_content(items, base);
                let floor = min_content * 1.001 + 1.0;
                req.max(floor)
            } else {
                req
            }
        };
        paragraph.layout(effective_width);
        // tab-stops v2 (wrap-aware): same fixed-point iteration as the plain
        // path — under a finite wrapping width, re-derive each tab gap from
        // the visual row it landed on (row-local pen) until self-consistent
        // or capped. Infinite width / no soft wrap / RTL short-circuit
        // inside, keeping the v1 build untouched. The styled path threads no
        // `PaintCacheKey` (keyed `None` — see the untabbed exit), so there
        // is no cache slot the iterated result could poison.
        {
            let ltr = matches!(
                crate::bidi::built_direction(base.direction, &styled_items_text_only(items)),
                crate::bidi::Direction::Ltr
            );
            iterate_wrapped_tab_gaps(
                &mut paragraph,
                &mut map,
                gaps,
                effective_width,
                tw,
                ltr,
                |g| {
                    let (p, m, _) = build_tabbed_styled_skia_paragraph(
                        &self.font_collection,
                        items,
                        base,
                        tw,
                        Some(g),
                        opts,
                        settle,
                    );
                    (p, m)
                },
            );
        }
        // w5-105a: after every layout at the requested width (tab iteration
        // included), a settling paragraph is relaid at its own width.
        crate::paragraph::settle_right_to_left(&mut paragraph, settle);
        // The styled path threads no `PaintCacheKey` (see the untabbed exit);
        // the retained text is the SOURCE form — text-run bytes verbatim
        // (tabs stay 1-byte `\t`) + a U+FFFC per USER placeholder only. The
        // tab-gap placeholders exist only in Skia's internal stream; the
        // TabbedMap carries the byte reconciliation.
        let retained = styled_items_retained_text(items);
        let synthetic = build_tabbed_geometry(&mut paragraph, &retained, &map, rtl_base);
        let laid = LaidOutParagraph::__p2_3_from_skia_parts_uncached_with_synthetic(
            paragraph, retained, synthetic,
        );
        // Card `w5-141c`: the base the characters' levels resolve under.
        let laid = laid.with_glyph_paint(base.glyph_paint);
        laid.set_rtl_base(rtl_base);
        laid
    }

    /// Narrowest width the paragraph can be without breaking inside a
    /// word — i.e. the maximum of all individual word widths. Taffy's
    /// `MeasureFunc` consumes this as the lower bound for paragraph
    /// width; below this, Skia would break inside words (there is no
    /// hyphenation).
    ///
    /// **Cross-crate seam:** the `openapp-layout` Taffy `MeasureFunc`
    /// integration consumes this method; widget paint paths exercise it
    /// indirectly via the layout crate's measurement protocol.
    ///
    /// **tab-stops v1:** min-content semantics are UNCHANGED under tab
    /// stops, by design — CSS min-content is the widest INDIVISIBLE word,
    /// and a tab (Unicode whitespace) is a legitimate break opportunity,
    /// never part of a word. `css_min_content_width`'s
    /// `split_whitespace` already splits at `\t`, so a stop-aligned
    /// paragraph's lower width bound is the same as the raw-tab one.
    pub fn measure_intrinsic_min_width(&self, text: &str, style: &TextStyle) -> f32 {
        // P4.13 CSS min-content contract: the narrowest the paragraph can
        // be without breaking INSIDE a word is the width of its widest
        // whole word (CSS `min-content` under `word-break: normal`). Every
        // inter-word space is a legitimate break opportunity, so the
        // column collapses to the widest indivisible token.
        //
        // Skia's `Paragraph::min_intrinsic_width()` on this build reports
        // a SINGLE-GRAPHEME no-break floor (its break-anywhere grapheme
        // fallback) — e.g. ~7.79px for "aa bbbbbbbb cc", not the 62.29px
        // longest word. skia-safe 0.93.1 exposes no `word-break` knob to
        // flip that, so we DERIVE min-content from the oracle directly:
        // the max over whitespace-delimited words of each word's natural
        // (no-wrap) advance, measured through Skia itself. This is the
        // standard way to compute CSS min-content and is what the Taffy
        // `MeasureFunc` consumes as the paragraph's lower width bound.
        css_min_content_width(&self.font_collection, text, style)
    }

    /// Minimum native width under the retained overflow policy. Normal keeps
    /// ordinary unbreakable words; Anywhere reads the native cluster fallback
    /// minimum without splitting source or changing shaping/Unicode rules.
    pub fn measure_intrinsic_min_width_with_paragraph_options(
        &self,
        text: &str,
        style: &TextStyle,
        options: &ParagraphOptions,
    ) -> f32 {
        if options.overflow_wrap == crate::OverflowWrap::Normal {
            return self.measure_intrinsic_min_width(text, style);
        }
        build_skia_paragraph(&self.font_collection, text, style, options, false)
            .min_intrinsic_width()
    }

    /// Widest the paragraph wants to be — i.e. its single-line natural
    /// width (no wrapping applied). Taffy's `MeasureFunc` consumes
    /// this as the upper bound; above this, additional width is
    /// wasted.
    ///
    /// Equivalent to
    /// `engine.layout(text, style, f32::INFINITY).intrinsic_size().width`,
    /// but skips the full layout pass for the common case where only
    /// the width is needed (Taffy's measure pass).
    pub fn measure_intrinsic_max_width(&self, text: &str, style: &TextStyle) -> f32 {
        // P4.13 CSS max-content contract: trailing whitespace is TRIMMED
        // from the natural single-line width. CSS `max-content` is the
        // full unwrapped advance MINUS any trailing-whitespace run — a
        // line laid out at the bare-word width still must not wrap, so
        // counting the trailing-space advance would over-state the Taffy
        // upper bound. Skia's `max_intrinsic_width()` on this build
        // COUNTS the trailing-space advance ("word " measures ~4.45px
        // wider than "word"), so we strip the trailing whitespace from
        // the measured text before shaping. Leading and INTERIOR spaces
        // are preserved (they carry real advance — the anti-vacuity
        // `interior_space_does_widen_max_intrinsic_width` sibling stays
        // green); only the TRAILING run is excluded.
        let trimmed = text.trim_end_matches(char::is_whitespace);
        // p64-14: measurement-only oracle — never apply a line cap /
        // ellipsis / line-height here (the intrinsic-width measure must
        // see the whole run). `ParagraphOptions::default()` is the
        // byte-identical pre-p64-14 shape.
        let mut paragraph = build_skia_paragraph(
            &self.font_collection,
            trimmed,
            style,
            &ParagraphOptions::default(),
            false,
        );
        paragraph.layout(f32::INFINITY);
        paragraph.max_intrinsic_width()
    }

    /// **tab-stops v1** — [`Self::measure_intrinsic_max_width`] honouring
    /// `opts.tab_width`: when tab stops are engaged (SSOT-accepted width AND
    /// a `\t` surviving the trailing-whitespace trim), the max-content width
    /// includes the stop-aligned tab GAPS — the same pen walk the tabbed
    /// builder performs (per-piece Skia advance, `next_stop` at each tab,
    /// reset at each `\n`, max over logical lines) — so a Taffy upper bound
    /// measured through this agrees with the laid-out tabbed paragraph.
    ///
    /// The trailing-whitespace trim is applied FIRST (mirroring the untabbed
    /// oracle): `\t` IS Unicode whitespace, so trailing tabs — like trailing
    /// spaces — do not widen max-content (a line laid out at the bare-word
    /// width still must not wrap). Interior tabs carry their full gap.
    ///
    /// `ParagraphOptions::default()` (or a tab-less text) forwards to the
    /// byte-identical untabbed oracle.
    pub fn measure_intrinsic_max_width_with_paragraph_options(
        &self,
        text: &str,
        style: &TextStyle,
        opts: &ParagraphOptions,
    ) -> f32 {
        let trimmed = text.trim_end_matches(char::is_whitespace);
        if let Some(tw) =
            finite_positive_tab_width(opts.tab_width).filter(|_| trimmed.contains('\t'))
        {
            return tabbed_unwrapped_max_width(&self.font_collection, trimmed, style, tw);
        }
        self.measure_intrinsic_max_width(text, style)
    }
}

impl Default for TextLayoutEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// **A style with its `Auto` direction resolved at an entry.** `Auto`
/// takes `text`'s first strong character's direction, else the entry's
/// `fallback` (the window the caller lays the text out in); an explicit
/// direction passes through. Every public layout entry resolves once, here, so
/// no builder below it decides a neutral text's direction itself.
fn resolved_style(style: &TextStyle, text: &str, fallback: crate::Direction) -> TextStyle {
    let mut resolved = style.clone();
    resolved.direction = match crate::bidi::resolved(style.direction, text, fallback) {
        crate::Direction::Ltr => crate::LayoutDirection::Ltr,
        crate::Direction::Rtl => crate::LayoutDirection::Rtl,
    };
    resolved
}

fn build_skia_paragraph(
    font_collection: &crate::fonts::ShaperFonts,
    text: &str,
    style: &TextStyle,
    opts: &ParagraphOptions,
    settle: bool,
) -> skia_safe::textlayout::Paragraph {
    // Legacy observation is a no-op and cannot produce a projection error.
    build_skia_paragraph_core(
        font_collection,
        text,
        style,
        opts,
        settle,
        crate::native_emission::EmissionPlan::Legacy,
    )
    .expect("legacy builder has no projection operations")
    .0
}

fn build_skia_paragraph_core(
    font_collection: &crate::fonts::ShaperFonts,
    text: &str,
    style: &TextStyle,
    opts: &ParagraphOptions,
    settle: bool,
    plan: crate::native_emission::EmissionPlan,
) -> Result<
    (
        skia_safe::textlayout::Paragraph,
        Option<crate::source_projection::SourceProjection>,
    ),
    crate::source_projection::ProjectionError,
> {
    use skia_safe::textlayout::ParagraphBuilder;

    // tab-stops v1 refactor: the `TextStyle` / `ParagraphStyle` translations
    // are extracted into `translate_text_style` / `translate_paragraph_style`
    // (byte-identical — same calls in the same order) so the tabbed builder
    // (`build_tabbed_skia_paragraph`) shares them instead of forking the
    // weight/slant/decoration/direction maps.
    let sk_style = translate_text_style(style, opts, font_collection);
    let para_style = translate_paragraph_style(style, text, opts, settle);
    let mut builder = ParagraphBuilder::new(&para_style, font_collection);
    let mut emission = crate::native_emission::NativeEmission::begin(
        &mut builder,
        text,
        plan,
        false,
        font_collection,
    )?;
    builder.push_style(&sk_style);
    emission.text(&mut builder, &sk_style, text, None)?;
    crate::record_shape_work(text);
    let projection = emission.finish(&mut builder)?;
    Ok((builder.build(), projection))
}

/// [`crate::style::FontStyle`] → Skia `Slant`, one entry per variant (the
/// match lives in `openapp-style`, so a new variant is a compile error here).
const SKIA_SLANT: openapp_style::__private::FontStyleTable<skia_safe::font_style::Slant> =
    openapp_style::__private::FontStyleTable {
        normal: skia_safe::font_style::Slant::Upright,
        italic: skia_safe::font_style::Slant::Italic,
    };

/// [`TextDecoration`] → Skia's decoration bitflag, one entry per variant.
const SKIA_DECORATION: openapp_style::__private::TextDecorationTable<
    skia_safe::textlayout::TextDecoration,
> = openapp_style::__private::TextDecorationTable {
    none: skia_safe::textlayout::TextDecoration::NO_DECORATION,
    underline: skia_safe::textlayout::TextDecoration::UNDERLINE,
    strikethrough: skia_safe::textlayout::TextDecoration::LINE_THROUGH,
};

/// Apply the host's font rendering policy (hinting and antialiasing, read
/// from fontconfig on Linux; no policy elsewhere) to a Skia text style. Every
/// translation into a Skia `TextStyle` calls this, so a styled run rasterises
/// like single-style text. Bundled test faces keep Skia's defaults, except
/// that `OPENAPP_TEST_FONT_HINTING=none` turns hinting off.
fn apply_font_rendering(sk_style: &mut skia_safe::textlayout::TextStyle) {
    let bundled = {
        #[cfg(any(test, feature = "__test-support"))]
        {
            crate::test_font::TestFontMode::current() == crate::test_font::TestFontMode::Bundled
        }
        #[cfg(not(any(test, feature = "__test-support")))]
        {
            false
        }
    };
    if !bundled {
        if let Some(policy) = openapp_platform_services::font_rendering::font_rendering_policy() {
            use openapp_platform_services::font_rendering::FontHinting;
            sk_style.set_font_hinting(match policy.hinting {
                FontHinting::None => skia_safe::FontHinting::None,
                FontHinting::Slight => skia_safe::FontHinting::Slight,
                FontHinting::Normal => skia_safe::FontHinting::Normal,
                FontHinting::Full => skia_safe::FontHinting::Full,
            });
            sk_style.set_font_edging(if policy.antialias {
                skia_safe::font::Edging::AntiAlias
            } else {
                skia_safe::font::Edging::Alias
            });
        }
    }
    #[cfg(any(test, feature = "__test-support"))]
    if openapp_platform_services::font_rendering::font_rendering_policy().is_some()
        && openapp_env::var("OPENAPP_TEST_FONT_HINTING").as_deref() == Ok("none")
    {
        sk_style.set_font_hinting(skia_safe::FontHinting::None);
    }
}

/// Translate the framework [`TextStyle`] (+ the paragraph-level
/// `line_height` option) → Skia's textlayout `TextStyle`. Extracted
/// verbatim from [`build_skia_paragraph`] (tab-stops v1) so the tabbed
/// builder shares the single translation; the call sequence is unchanged.
fn translate_text_style(
    style: &TextStyle,
    opts: &ParagraphOptions,
    fonts: &skia_safe::textlayout::FontCollection,
) -> skia_safe::textlayout::TextStyle {
    use skia_safe::font_style::{Weight, Width};
    use skia_safe::textlayout::TextStyle as SkTextStyle;

    // Translate `TextStyle` → Skia's textlayout `TextStyle`.
    let mut sk_style = SkTextStyle::new();
    apply_font_rendering(&mut sk_style);
    sk_style.set_font_size(style.font_size);
    let sk_color = skia_safe::Color::from_argb(
        style.color.a(),
        style.color.r(),
        style.color.g(),
        style.color.b(),
    );
    sk_style.set_color(sk_color);
    apply_glyph_paint(&mut sk_style, style.glyph_paint, style.color);

    if !style.font_family.is_empty() {
        sk_style.set_font_families(&[crate::fonts::resolve_platform_alias(
            &style.font_family,
            fonts,
        )
        .as_ref()]);
    }

    // Map `openapp-style::FontWeight` → Skia `Weight`. Both are the CSS
    // 100..=900 scale, so the canonical `FontWeight::centiweight()` IS the
    // Skia weight (Skia's `THIN` … `BLACK` constants are 100 … 900).
    let weight = Weight::from(i32::from(style.weight.centiweight()));
    let slant = SKIA_SLANT.pick(style.style);
    let sk_font_style = skia_safe::FontStyle::new(weight, Width::NORMAL, slant);
    sk_style.set_font_style(sk_font_style);

    // Map decoration. Skia's `TextDecoration` is a bitflag; we set
    // the rendering type (no thickness/color overrides — those land
    // in Phase 6).
    sk_style.set_decoration_type(SKIA_DECORATION.pick(style.decoration));

    // letter-spacing / word-spacing (the CSS analogues). GUARDED on
    // finite-AND-nonzero: the `0.0` default (and any non-finite value)
    // makes NO Skia call, so a default `TextStyle` shapes byte-identically
    // to the pre-field output (no golden moves), and a `NaN` / `±Inf`
    // advance can never reach Skia to poison the shaped width — the same
    // finiteness-SSOT discipline the line-height multiplier uses below. A
    // positive value widens the advance; a negative value tightens it.
    if style.letter_spacing.is_finite() && style.letter_spacing != 0.0 {
        sk_style.set_letter_spacing(style.letter_spacing);
    }
    if style.word_spacing.is_finite() && style.word_spacing != 0.0 {
        sk_style.set_word_spacing(style.word_spacing);
    }

    // p64-14 line-height: the inter-line spacing multiplier rides
    // `ParagraphOptions`, NOT `TextStyle` (so `TextArea`/`squiggle` stay
    // bit-equivalent). When set, it is the CSS `line-height` analogue —
    // `set_height(mult)` + `set_height_override(true)` makes Skia scale
    // the line box height by `mult`, so a multi-line paragraph grows
    // materially taller. When `None`, the line box is R15's
    // `NORMALISED_LINE_HEIGHT` (never the font's natural metrics) — see
    // `apply_line_box`.
    //
    // phase6.4-airtight bug #18 (finiteness SSOT): a non-finite OR
    // non-positive multiplier (`NaN` / `±Inf` / `0.0` / negative) is
    // REJECTED to `None` via `finite_positive_line_height` BEFORE it can
    // reach `set_height` — Skia's `set_height(NaN)` otherwise poisons the
    // shaped paragraph to a non-finite / absurd `fHeight`. The reject is the
    // grid-gap / Dial-range finitize-SSOT remedy; it also dissolves the
    // `NaN`↔`0.0` cache-discriminant collision (the encoder routes through
    // the same SSOT).
    apply_line_box(&mut sk_style, opts.line_height);

    sk_style
}

// Main merge 2026-10-02: `NORMALISED_LINE_HEIGHT` lives in the crate root
// (backend-neutral), so the skia-off build (`layout_stub.rs`) exports it too.
use crate::NORMALISED_LINE_HEIGHT;

/// Give `sk_style` its line box (R15): `line_height × font size` when an
/// explicit multiplier is valid (finite and positive, the
/// [`finite_positive_line_height`] SSOT), else [`NORMALISED_LINE_HEIGHT`] ×
/// font size, never the font's natural metrics. Half-leading centres the
/// glyphs in the box: the space the box adds (or removes) is split evenly
/// above and below, instead of in proportion to the font's ascent and descent,
/// so a line's baseline position no longer depends on which font shaped it.
pub(crate) fn apply_line_box(
    sk_style: &mut skia_safe::textlayout::TextStyle,
    line_height: Option<f32>,
) {
    let mult = finite_positive_line_height(line_height).unwrap_or(NORMALISED_LINE_HEIGHT);
    sk_style.set_height(mult);
    sk_style.set_height_override(true);
    sk_style.set_half_leading(true);
}

/// [`apply_line_box`] for a rich run, except a super/subscript run, which keeps
/// its font's natural metrics. Skia centres a height-overridden run's glyphs in
/// that run's own box, so a script run given ANY line box sits at the box's
/// middle instead of on its shifted baseline: measured, a superscript given the
/// 1.2 em box of its shrunk size inked 1 px below the plain word beside it, and
/// given its text's box, 10 px below. Its natural (smaller) extents never set
/// the line box, which its full-size neighbours do.
pub(crate) fn apply_rich_run_line_box(
    sk_style: &mut skia_safe::textlayout::TextStyle,
    line_height: Option<f32>,
    style: &crate::resolved_style::ResolvedRunStyle,
) {
    if style.script.is_none() {
        apply_line_box(sk_style, line_height);
    }
}

fn apply_line_cap(para_style: &mut skia_safe::textlayout::ParagraphStyle, opts: &ParagraphOptions) {
    if let Some(n) = opts.max_lines {
        para_style.set_max_lines(Some(n));
        if opts.ellipsis {
            para_style.set_ellipsis("…");
        }
    }
}

/// Translate the paragraph-level knobs (base direction, align, max-lines /
/// ellipsis) → Skia's `ParagraphStyle`. Extracted verbatim from
/// [`build_skia_paragraph`] (tab-stops v1) so the tabbed builder shares the
/// single translation; the call sequence is unchanged.
fn translate_paragraph_style(
    style: &TextStyle,
    text: &str,
    opts: &ParagraphOptions,
    settle: bool,
) -> skia_safe::textlayout::ParagraphStyle {
    use skia_safe::textlayout::{
        ParagraphStyle, TextAlign as SkTextAlign, TextDirection as SkTextDirection,
    };

    // Translate `TextAlign` at the paragraph-style level (not the
    // per-run text-style level — that's where Skia exposes it).
    let mut para_style = ParagraphStyle::new();
    // Tabs without an explicit stop grid render as whitespace; source indices stay intact.
    para_style.set_replace_tab_characters(true);
    // U+00AD is a break opportunity that shows a hyphen only where the line breaks.
    para_style.set_render_soft_hyphens(true);

    // p5i18n-18 (C6/B1): resolve + stamp the paragraph base direction
    // BEFORE the align, so `TextAlign::Start`/`End` (direction-relative in
    // Skia/HarfBuzz) anchor against the correct edge. `Auto` infers the
    // direction from the run text via UAX-9 first-strong; explicit
    // `Ltr`/`Rtl` force it. For Latin content under `Auto` the resolved
    // direction is `Ltr` = Skia's default base direction, so the built
    // paragraph is byte-identical to today's (Latin goldens unchanged).
    // Skia/HarfBuzz owns all run reordering — no hand-rolled BiDi
    // (I18N.md §6).
    let resolved_dir = crate::bidi::built_direction(style.direction, text);
    para_style.set_text_direction(match resolved_dir {
        crate::bidi::Direction::Rtl => SkTextDirection::RTL,
        crate::bidi::Direction::Ltr => SkTextDirection::LTR,
    });

    // `TextAlign` is `#[non_exhaustive]` and matched only in
    // `openapp-style`: the per-variant table makes a new variant a compile
    // error here instead of a silent `Start`.
    para_style.set_text_align(
        openapp_style::__private::TextAlignTable {
            start: SkTextAlign::Start,
            center: SkTextAlign::Center,
            end: SkTextAlign::End,
            justify: SkTextAlign::Justify,
        }
        .pick(style.align),
    );

    // p64-14 max-lines / truncation: clamp the laid-out paragraph to at
    // most `n` visible lines (`set_max_lines`) and, for
    // `TruncationMode::Ellipsis`, append "…" to the truncated last line
    // (`set_ellipsis`). When `max_lines` is `None` (the default-forward
    // path) no call is made and the wrap is unbounded — byte-identical to
    // the pre-p64-14 output. `Clip` (the default truncation) leaves the
    // ellipsis empty so Skia clips at the line box.
    apply_line_cap(&mut para_style, opts);

    // w5-105a: a right-to-left paragraph laid out at infinite width settles.
    crate::paragraph::prepare_for_settle(&mut para_style, settle);
    para_style
}

// The paint-path machinery below serves the TABBED path
// (`build_tabbed_geometry`, w5-141's direction rule with it).

/// Walk the paint path (`Paragraph::visit`) and collect EVERY glyph's TRUE
/// geometry, grouped by paint-line index — extracted verbatim from
/// [`build_synthetic_tail`] (tab-stops v1) so [`build_tabbed_geometry`]
/// shares the single visit walk. Each run yields `origin` (absolute),
/// per-glyph `positions` (relative to origin), `utf8_starts` (byte offsets
/// into Skia's INTERNAL text — identical to the source for the untabbed
/// path; the tabbed caller remaps them), and the font metrics (ascent is
/// negative-up). Glyphs whose byte is `< cover_from` are skipped.
fn collect_paint_glyphs(
    paragraph: &mut skia_safe::textlayout::Paragraph,
    cover_from: usize,
) -> Vec<RawGlyph> {
    let mut raw: Vec<RawGlyph> = Vec::new();
    paragraph.visit(|line_index, info| {
        let Some(info) = info else { return };
        let origin = info.origin();
        let (_spacing, metrics) = info.font().metrics();
        let top = origin.y + metrics.ascent; // ascent is negative-up
        let bottom = origin.y + metrics.descent;
        let positions = info.positions();
        let starts = info.utf8_starts();
        let count = info.count();
        // The advance edge for a run's LAST glyph (the glyph with no intra-run
        // successor to derive a `positions[i+1] - positions[i]` delta from).
        //
        // Skia's `advance_x` is the run's pen extent measured from the LINE
        // origin (x = 0), NOT from the run's own `origin.x`. Skia positions the
        // run by giving it a non-zero `origin.x` while its per-glyph `positions`
        // stay RUN-relative (start at 0). So a run's own width — and thus its
        // last glyph's advance edge — is
        //     advance_x - origin.x - positions[last].x
        // NOT `advance_x - positions[last].x` (which folds the preceding runs'
        // cumulative line-origin advance into a NON-FIRST run's single-glyph
        // width). Concretely, for the synthetic line 'AB中' Skia splits it into
        // an ASCII run (origin.x = 0, advance_x = 18.68) and a CJK run
        // (origin.x = 18.68, advance_x = 32.97, one glyph at pos 0): the old
        // `advance_x - positions[last].x` = 32.97 leaked the 18.68px 'AB' width
        // into '中''s advance, inflating its box right to 51.65 and drifting the
        // after-caret +18.68px past the true 32.97 edge (the very bug-2
        // gap-then-overlap symptom, re-introduced for CJK/emoji glyphs). The
        // origin-relative form yields the true 14.29px CJK advance. For a FIRST
        // (or single) run origin.x is 0, so this reduces to the correct ASCII
        // form and the 'Z'/'Za'/… controls are byte-identical.
        //
        // A run whose trailing whitespace Skia stretches to the wrap/justify
        // budget can still report an `advance_x` beyond the last glyph's ink
        // (the trailing space carries the extra pen extent), so we still BOUND
        // the derived advance: accept it only as a plausible single-glyph width
        // (<= `cap_height * 3` ≈ 2.1×font-size, which admits wide CJK/emoji yet
        // rejects tens-to-hundreds-of-px whitespace inflation), else fall back
        // to the intra-run mean (multi-glyph) or `cap_height` (lone glyph).
        let cap_fallback = metrics.cap_height.abs().max(1.0);
        let intra_mean = if count > 1 {
            (positions[count - 1].x - positions[0].x) / (count as f32 - 1.0)
        } else {
            cap_fallback
        };
        let last_adv_bound = cap_fallback * 3.0;
        let last_glyph_advance = {
            let true_adv = info.advance_x() - origin.x - positions[count - 1].x;
            if true_adv > 0.0 && true_adv <= last_adv_bound {
                true_adv
            } else {
                intra_mean
            }
        };
        for i in 0..count {
            let byte = starts[i] as usize;
            if byte < cover_from {
                continue;
            }
            let left = origin.x + positions[i].x;
            // The glyph's own advance = the next glyph's position delta within the
            // run; for the run's final glyph use the bounded true advance.
            let advance = if i + 1 < count {
                positions[i + 1].x - positions[i].x
            } else {
                last_glyph_advance.max(0.0)
            };
            raw.push(RawGlyph {
                line: line_index,
                byte,
                left,
                advance,
                top,
                bottom,
                baseline: Some(origin.y),
            });
        }
    });
    raw
}

/// One paint-path (`Paragraph::visit`) glyph box, pre-band-assembly. Hoisted
/// out of [`build_synthetic_tail`] (tab-stops v1) so the tabbed geometry
/// builder ([`build_tabbed_geometry`]) can feed the SAME band assembler
/// ([`synthetic_from_paint_glyphs`]) with source-byte-stamped glyphs + tab
/// placeholder pseudo-glyphs.
struct RawGlyph {
    /// Visual-row group key (ascending = top-to-bottom; the assembler's
    /// `BTreeMap` iteration order is the band order).
    line: usize,
    /// Byte offset of the glyph's leading char boundary in the paragraph's
    /// SOURCE text (for the tabbed path this is the map-reconciled source
    /// byte, NOT Skia's internal U+FFFC-shifted offset).
    byte: usize,
    left: f32,
    /// The glyph's own advance (width). NOT the run's `advance_x` — for the
    /// LAST glyph of a run that includes trailing whitespace up to the wrap
    /// budget, which would inflate the box (observed: a Chinese line's final
    /// `。` reported a 180px "advance" spanning to the wrap edge). We take the
    /// intra-run per-glyph delta where available, and only a bounded font-size
    /// fallback for a run's final glyph, so the box stays glyph-tight and a
    /// far-right hit resolves to the true content end, not mid-line.
    advance: f32,
    top: f32,
    bottom: f32,
    /// The run's baseline y (`visit`'s `origin.y`) — the anchor the band
    /// widener grows run-ink bands to the per-line STRUT advance around.
    /// `None` on the tabbed path (rect-derived glyphs carry no baseline),
    /// which keeps its bands ink-tight as before.
    baseline: Option<f32>,
}

/// Assemble a [`SyntheticGeometry`] table from paint-path glyph boxes —
/// the band-construction tail of [`build_synthetic_tail`], extracted
/// verbatim (tab-stops v1) so [`build_tabbed_geometry`] shares it. The
/// input `raw` must be non-empty; `text` is the SOURCE text the glyph
/// `byte`s index into.
fn synthetic_from_paint_glyphs(
    mut raw: Vec<RawGlyph>,
    text: &str,
    cover_from: usize,
    real_line_count: usize,
    strut: Option<(f32, f32)>,
    rtl_base: bool,
) -> crate::synthetic_geometry::SyntheticGeometry {
    use crate::synthetic_geometry::{SynthBand, SynthGlyph, SyntheticGeometry};

    // Card `w5-141`: each character's direction — an odd UAX #9 level under
    // the paragraph's base (the base Skia shaped with) is right-to-left. The
    // caret and the hit test read a glyph's leading edge by it.
    let base_level = if rtl_base {
        unicode_bidi::Level::rtl()
    } else {
        unicode_bidi::Level::ltr()
    };
    let levels = unicode_bidi::BidiInfo::new(text, Some(base_level)).levels;
    let rtl_at = |b: usize| levels.get(b).is_some_and(|l| l.is_rtl());

    let text_len = text.len();
    raw.sort_by_key(|g| g.byte);
    // Compute each glyph's RIGHT edge = the LEFT of the glyph visually after it
    // when that one sits on the SAME visual line, in the SAME direction, and to
    // the right, else `left + advance`. This gives glyph-tight boxes that abut
    // across run boundaries without the trailing-whitespace inflation of a
    // run's `advance_x`. Visually after a left-to-right glyph is the NEXT glyph
    // in byte order; after a right-to-left glyph the PREVIOUS one (card
    // `w5-141`: the byte-order neighbour of the last character before a
    // direction change stands at the far end of the other run — a space before
    // "حفظ" stretched over the Arabic word).
    let rtl_of: Vec<bool> = raw.iter().map(|g| rtl_at(g.byte)).collect();
    let rights: Vec<f32> = (0..raw.len())
        .map(|i| {
            let g = &raw[i];
            let fallback = g.left + g.advance;
            let neighbour = if rtl_of[i] {
                i.checked_sub(1)
            } else {
                (i + 1 < raw.len()).then_some(i + 1)
            };
            if let Some(j) = neighbour {
                let n = &raw[j];
                if n.line == g.line && rtl_of[j] == rtl_of[i] && n.left >= g.left {
                    return n.left.max(g.left);
                }
            }
            fallback
        })
        .collect();

    // ── 3. Build per-paint-line bands, then the flat glyph table. ────────────
    // A band spans the visit line's glyph byte range; the band's `top` is the
    // min glyph top on the line and its `height` the max (bottom - top).
    use std::collections::BTreeMap;
    let mut by_line: BTreeMap<usize, Vec<usize>> = BTreeMap::new(); // line -> raw idxs
    for (idx, g) in raw.iter().enumerate() {
        by_line.entry(g.line).or_default().push(idx);
    }

    let mut bands: Vec<SynthBand> = Vec::new();
    let mut glyphs: Vec<SynthGlyph> = Vec::new();
    let mut prev_band_end: Option<usize> = None;
    // The bottom (paragraph-local y) of the last painted band emitted — used to
    // give EMPTY logical lines (which have no glyphs to derive a y from) a
    // vertical band between their painted neighbours.
    let mut prev_band_bottom: f32 = 0.0;
    let nl_positions: Vec<usize> = text
        .bytes()
        .enumerate()
        .filter(|&(_, b)| b == b'\n')
        .map(|(i, _)| i)
        .collect();
    for idxs in by_line.values() {
        // Pre-pass: the band's vertical extent = the union of its glyph tops /
        // bottoms across ALL its font runs (a line mixing Latin + emoji has two
        // ascents; the ROW top is the highest). Then every glyph on the band is
        // stamped with the SAME row `top` / `bottom` — mirroring how Skia's real
        // per-line rects share a consistent row top — so the byte→row oracle sees
        // a FLAT row and cross-run ascent jitter (e.g. Latin "Emoji:" at one top,
        // the emoji glyphs a few px lower) never masquerades as a monotonicity
        // violation.
        let mut min_top = f32::INFINITY;
        let mut max_bottom = f32::NEG_INFINITY;
        let mut min_left = f32::INFINITY;
        let mut max_right = f32::NEG_INFINITY;
        let mut min_byte = usize::MAX;
        let mut max_byte = 0usize;
        for &idx in idxs {
            let g = &raw[idx];
            if g.top < min_top {
                min_top = g.top;
            }
            if g.bottom > max_bottom {
                max_bottom = g.bottom;
            }
            if g.left < min_left {
                min_left = g.left;
            }
            if rights[idx] > max_right {
                max_right = rights[idx];
            }
            if g.byte < min_byte {
                min_byte = g.byte;
            }
            if g.byte > max_byte {
                max_byte = g.byte;
            }
        }
        let row_top = if min_top.is_finite() { min_top } else { 0.0 };
        let row_bottom = if max_bottom.is_finite() {
            max_bottom
        } else {
            row_top
        };
        let row_left = if min_left.is_finite() { min_left } else { 0.0 };

        // ── Strut widening (caret live-smoke follow-on, 2026-07-19). ──
        // The run-font ink union is SHORTER than the row Skia lays (a
        // ~22px PingFang span inside a 24px CJK row): grow the band to
        // the per-line STRUT advance — `baseline ± (max ascent/descent
        // from the paragraph's line metrics)`, no leading (the
        // behav_rich_caret pin caps slivers at the ADVANCE). Widen-only
        // (ink is never shrunk), and the top never rises above the
        // previous band's widened bottom NOR below its own ink top —
        // rows stay non-overlapping without sacrificing coverage. The
        // dominant baseline is the band's max run baseline (baseline-
        // shifted runs sit above it).
        let (row_top, row_bottom) = {
            let band_baseline = idxs
                .iter()
                .filter_map(|&idx| raw[idx].baseline)
                .fold(None::<f32>, |m, b| Some(m.map_or(b, |m| m.max(b))));
            match (strut, band_baseline) {
                (Some((a, d)), Some(baseline)) => {
                    let wt = (baseline - a)
                        .min(row_top)
                        .max(prev_band_bottom.min(row_top));
                    let wb = (baseline + d).max(row_bottom);
                    (wt, wb)
                }
                _ => (row_top, row_bottom),
            }
        };

        // ── EMPTY LOGICAL LINES that Skia's PAINT path dropped (no glyphs). ──
        // A glyphless logical line — an isolated `\n` (a `\n\n` interior run, or
        // a `\n` at the tail frontier) — produces NO glyph on any visit line, so
        // `by_line` never yields a band for it and byte-contiguity would fold its
        // `\n` byte into the NEXT painted band's start (the reported bug: the
        // empty Korean-tail line's byte was absorbed into the Emoji band, killing
        // its click / caret / typing). Recover every empty line in the gap
        // `[prev_band_end, this_band_content_start)`: each `\n` there is its own
        // logical line spanning `p..p+1`. There are no glyphs for the
        // rect-enumeration cascade to drop on a glyphless row, so its y is
        // derived from the vertical GAP between the previous painted band's bottom
        // and this band's top (robust, glyph-independent) and split evenly when
        // several stack. `newline_terminated = true` so a right-edge click never
        // crosses the `\n` into the next line, and the caret sits at the line's
        // (empty) content start.
        let gap_start = prev_band_end.unwrap_or(cover_from);
        let gap_end = min_byte.min(text_len);
        let gap_nls: Vec<usize> = nl_positions
            .iter()
            .copied()
            .filter(|&p| p >= gap_start && p < gap_end)
            .collect();
        if !gap_nls.is_empty() {
            // Opus-army bug fix (tabbed CRLF / trailing-space): a `\n` in
            // the gap is a genuinely EMPTY line only when nothing but other
            // `\n`s precede it inside the gap. GLYPHLESS RESIDUE before it
            // (the CR of a CRLF; trailing whitespace Skia's visit dropped)
            // means that `\n` is the TERMINATOR of the PREVIOUS painted
            // line — fabricating an empty band there inflated line_count
            // and set caret_rect and hit_test disagreeing about rows. Such
            // a `\n` (plus its residue) EXTENDS the previous band
            // terminator-inclusively; with no previous band to extend (a
            // line of ONLY invisible bytes), the fabricated band absorbs
            // the residue so coverage stays hole-free.
            let mut cursor = gap_start;
            // Classify first: vertical tiling divides the gap among the
            // bands actually PUSHED (extensions consume no slot).
            let mut plan: Vec<(usize, usize, bool)> = Vec::new(); // (span_start, nl_pos, extend)
            for &p in &gap_nls {
                let residue = cursor < p;
                let can_extend =
                    residue && bands.last().map(|b: &SynthBand| b.byte_end) == Some(cursor);
                plan.push((cursor, p, can_extend));
                cursor = p + 1;
            }
            let pushes = plan.iter().filter(|(_, _, ext)| !ext).count();
            // Stack the pushed rows in the vertical gap below the previous
            // painted band and above this one, FILLING the whole gap
            // `[gap_top, row_top)` with no dead space (`pushes`, NOT
            // `pushes + 1`: a lone empty line owns a full-height band and
            // the gap has no hit-test dead zone).
            let gap_top = prev_band_bottom;
            let slot = if pushes > 0 {
                ((row_top - gap_top) / pushes as f32).max(0.0)
            } else {
                0.0
            };
            let mut pushed = 0usize;
            for (span_start, p, extend) in plan {
                if extend {
                    let last = bands.last_mut().expect("classified against last band");
                    last.byte_end = p + 1;
                    last.newline_terminated = true;
                } else {
                    let top = gap_top + slot * (pushed as f32);
                    bands.push(SynthBand {
                        byte_start: span_start,
                        byte_end: p + 1,
                        top,
                        height: slot,
                        left: row_left,
                        right: row_left,
                        newline_terminated: true,
                    });
                    pushed += 1;
                }
                prev_band_end = Some(p + 1);
            }
            // `prev_band_bottom` is set from this painted band's `row_bottom`
            // below (it is the reference for the NEXT gap), so no update here.
        }

        for &idx in idxs {
            let g = &raw[idx];
            glyphs.push(SynthGlyph {
                byte: g.byte,
                left: g.left,
                top: row_top,
                right: rights[idx],
                bottom: row_bottom,
                rtl: rtl_at(g.byte),
            });
        }
        // Band byte span: from this band's first content byte to the start of
        // the next band (contiguous, abutting). The first band's start is the
        // frontier so it abuts the last real Skia line's end downstream. When an
        // empty-line band was just emitted, `prev_band_end` is its `\n`+1 so this
        // band starts AFTER the empty line (no longer absorbing its byte).
        let byte_start = prev_band_end.unwrap_or(cover_from);
        // The band's content ends at its last glyph's next char boundary; if a
        // `\n` sits at/after that within this logical line, INCLUDE it (abutment
        // + terminator-inclusive contract).
        let mut content_after = max_byte + 1;
        content_after = crate::grapheme::ceil_char_boundary(text, content_after);
        // Include a terminating `\n` immediately at `content_after`.
        let newline_terminated = nl_positions.contains(&content_after);
        let byte_end = if newline_terminated {
            content_after + 1
        } else {
            content_after
        };
        let band = SynthBand {
            byte_start,
            byte_end,
            top: row_top,
            height: (row_bottom - row_top).max(0.0),
            left: row_left,
            right: if max_right.is_finite() {
                max_right
            } else {
                0.0
            },
            newline_terminated,
        };
        prev_band_end = Some(band.byte_end);
        prev_band_bottom = row_bottom;
        bands.push(band);
    }
    // Ensure the FINAL band reaches the document end (a trailing glyph-less
    // remainder — e.g. a final `\n` — must be covered so the doc-end caret binds).
    if let Some(last) = bands.last_mut() {
        if last.byte_end < text_len {
            last.byte_end = text_len;
            last.newline_terminated = false;
        }
    }
    if bands.is_empty() {
        return SyntheticGeometry::none();
    }
    // Band heights are the per-line STRUT advance (run-ink union grown
    // to `baseline ± max line-metrics ascent/descent` — the widening
    // pass above) when the caller supplied a strut, else the raw
    // run-font ink union (the tabbed path). NOT the row pitch: pitch
    // includes leading and overshoots the advance, which
    // behav_rich_caret_frames_its_line pins slivers against. Consumers
    // still frame caret bars from `line_box_for_byte` (whole-band,
    // line-consistent), never per-run tight boxes.
    SyntheticGeometry::new(cover_from, bands, glyphs, real_line_count)
}

// ─── tab-stops machinery (v1 build + v2 wrap-aware iteration) ───────────────
//
// A tab-bearing paragraph under an engaged `ParagraphOptions::tab_width` is
// built by SEGMENTING the source at each `\t` and emitting a Skia
// `add_placeholder` gap per tab whose width advances the pen to the next
// stop. Skia's internal text then carries a 3-byte U+FFFC per gap while the
// retained `LaidOutParagraph.text` stays the 1-byte-`\t` SOURCE, so a
// [`TabbedMap`] records the byte reconciliation and a FULL-COVER
// source-stamped [`SyntheticGeometry`] table (frontier = 0 — the
// truncation-cascade construction at `build_synthetic_tail`'s `cover_from =
// 0` exit) answers every public byte-range query. No `paragraph.rs` query
// changes: `covers()` already routes everything through the table.
//
// ── tab-stops wrap-aware iteration (v2) ─────────────────────────────────────
//
// The initial build's gap widths come from the UNWRAPPED pen (the v1 walk):
// exact at `f32::INFINITY` width and whenever no tab-bearing content
// soft-wraps, but WRONG for a tab that lands on a soft-wrapped continuation
// row — its gap was computed from the logical line's cumulative advance, not
// the row's left edge. The fix is a fixed-point iteration over the
// placeholder widths ([`iterate_wrapped_tab_gaps`]):
//
//   0. iteration 0 = the v1 build, laid out at the effective width;
//   1. MEASURE: each tab gap's laid-out rect (`get_rects_for_placeholders`,
//      emission order = [`TabbedMap`] placeholder order) is attributed to
//      its visual row via `get_line_metrics` (`start_index` converted into the SAME
//      Skia-internal byte space the map records), and the row-local pen is
//      `rect.left - line.left`;
//   2. DESIRE: the gap SHOULD be `next_tab_stop(row_pen) - row_pen`
//      (same [`next_tab_stop`] + FP guard as the build — never zero-width);
//   3. if every |desired − emitted| ≤ [`TAB_WRAP_GAP_EPSILON`] the layout is
//      self-consistent — accept it. Otherwise rebuild with the desired gaps
//      as overrides (no pen probes on a rebuild — the gaps are given),
//      relayout, and repeat.
//
// TERMINATION (cap-and-accept contract): gap changes can move Skia's break
// points, which reassigns rows, which changes the desired gaps — adversarial
// inputs can oscillate. The loop is therefore capped at
// [`TAB_WRAP_MAX_REBUILDS`] rebuilds and, on hitting the cap, ACCEPTS the
// last iteration's layout as-is: deterministic (same inputs → same output;
// no randomness, no time), never loops forever, never panics. Geometry,
// caret, and hit-testing are built from whatever layout was accepted, so
// they stay internally coherent even at the cap.
//
// SHORT-CIRCUITS (behavior preservation + perf): an infinite effective
// width, a layout with NO soft-wrapped row (`hard_break` on every non-last
// line), or a resolved-RTL paragraph (v1's pen accumulation is LTR; RTL tab
// semantics remain a recorded subset bound) return the iteration-0
// paragraph UNTOUCHED — no-wrap callers (CodeArea / `LineShapeCache`, every
// pre-v2 test) get byte-identical output, paying at most one
// line-metrics read.

/// The next tab stop strictly AFTER pen position `x` on a `tw`-spaced grid:
/// `(⌊x/tw⌋ + 1) · tw`. A pen sitting exactly ON a stop advances a FULL
/// `tw` — never a 0-width gap (the classic terminal/editor tab contract).
///
/// `tw` is SSOT-guaranteed finite-positive ([`finite_positive_tab_width`]
/// gates every caller). FP guard: dividing an exact stop by `tw` in `f32`
/// can land an ulp below the integer, making the "next" stop compute as the
/// pen's own position — any computed stop within `tw × 1e-4` of the pen is
/// treated as "on the stop" and the following one is taken, so the emitted
/// gap is always materially positive (consecutive tabs each jump a full
/// successive stop).
fn next_tab_stop(x: f32, tw: f32) -> f32 {
    debug_assert!(
        tw.is_finite() && tw > 0.0,
        "next_tab_stop: SSOT-rejected tw {tw}"
    );
    let next = ((x / tw).floor() + 1.0) * tw;
    if next > x + tw * 1e-4 {
        next
    } else {
        next + tw
    }
}

/// **tab-stops v2 (wrap-aware).** Rebuild cap for the fixed-point iteration:
/// after the initial (v1) build, at most this many override-driven rebuilds
/// are performed before the last layout is accepted as-is (the cap-and-accept
/// termination contract — see the "tab-stops wrap-aware iteration" section).
/// Row assignments almost always stabilize in 1-2 passes; the headroom
/// absorbs break-point churn on adversarial narrow widths.
const TAB_WRAP_MAX_REBUILDS: usize = 8;

/// **tab-stops v2 (wrap-aware).** Convergence epsilon (logical px): a tab
/// gap within this of its row-measured desired width is self-consistent.
/// Well under any visible sub-pixel, comfortably above f32 noise at
/// paragraph-scale coordinates.
const TAB_WRAP_GAP_EPSILON: f32 = 0.01;

/// Whether the laid-out paragraph contains any SOFT-wrapped visual row: a
/// non-last line whose `hard_break` flag is false. Every hard-broken (or
/// single-line) layout means the v1 unwrapped pen equals every row-local pen
/// — the v1 build is already the fixed point, and the iteration returns it
/// byte-identically without reading a single placeholder rect.
fn tabbed_layout_has_soft_wrap(paragraph: &skia_safe::textlayout::Paragraph) -> bool {
    let lines = paragraph.get_line_metrics();
    let n = lines.len();
    n > 1 && lines[..n - 1].iter().any(|m| !m.hard_break)
}

/// **tab-stops v2 (wrap-aware).** For each TAB gap of a laid-out tabbed
/// paragraph, the gap width the tab's visual row actually wants:
/// `next_tab_stop(row_pen) - row_pen`, where the row-local pen is the gap
/// rect's left edge measured from its line's own left origin.
///
/// Row attribution: `get_rects_for_placeholders` reports rects in emission
/// order — the same order [`TabbedMap`] recorded its placeholder spans, so
/// index `i` of both sequences is the same gap/block. Each gap's line is the
/// last line whose `start_index`, converted from UTF-16 to the emitted UTF-8
/// stream (where the map's `skia_start` lives), is at or before the gap's
/// U+FFFC byte; lines
/// partition the stream, so that line contains the byte. The pen is
/// `rect.left - line.left` (`line.left` is 0 for Start-aligned LTR; a
/// Center/End paragraph measures its stops from the shifted row start,
/// consistently with how its rows are placed).
///
/// Returns `None` when attribution is unreliable (no line metrics, or Skia
/// reported a different rect count than the map's placeholders — a
/// truncation-cascade-class degenerate). The caller then accepts the current
/// layout (the documented v1 fallback) rather than iterate on garbage.
fn desired_wrapped_tab_gaps(
    paragraph: &skia_safe::textlayout::Paragraph,
    map: &TabbedMap,
    tw: f32,
) -> Option<Vec<f32>> {
    let rects = paragraph.get_rects_for_placeholders();
    let lines = paragraph.get_line_metrics();
    if lines.is_empty() {
        return None;
    }
    // (skia byte, is-tab) per emitted placeholder, emission order. A tab gap
    // retains 1 source byte (`\t`); a user block retains 3 (U+FFFC).
    let placeholders: Vec<(usize, bool)> = map
        .spans
        .iter()
        .filter(|s| s.is_placeholder)
        .map(|s| (s.skia_start, s.source_len == 1))
        .collect();
    if rects.len() != placeholders.len() {
        return None;
    }
    let mut desired = Vec::new();
    for (i, &(skia_start, is_tab)) in placeholders.iter().enumerate() {
        if !is_tab {
            continue;
        }
        let rect = rects[i].rect;
        let line = lines
            .iter()
            .rev()
            .find(|m| map.utf16_map.byte_for_units(m.start_index) <= skia_start)?;
        let pen = (rect.left - line.left as f32).max(0.0);
        let stop = next_tab_stop(pen, tw);
        desired.push((stop - pen).max(0.0));
    }
    Some(desired)
}

/// **tab-stops v2 (wrap-aware).** The fixed-point iteration driver shared by
/// the plain and styled tabbed paths — see the "tab-stops wrap-aware
/// iteration" section comment for the full design. `paragraph` arrives as
/// the LAID-OUT iteration-0 (v1) build with `initial_gaps` emitted;
/// `rebuild` constructs a fresh paragraph + map with the given gap widths as
/// overrides (this function lays it out at `effective_width`). On return,
/// `paragraph`/`map` hold the accepted layout: the v1 build untouched
/// (short-circuits), a converged fixed point, or the capped last iteration.
fn iterate_wrapped_tab_gaps(
    paragraph: &mut skia_safe::textlayout::Paragraph,
    map: &mut TabbedMap,
    initial_gaps: Vec<f32>,
    effective_width: f32,
    tw: f32,
    ltr: bool,
    mut rebuild: impl FnMut(&[f32]) -> (skia_safe::textlayout::Paragraph, TabbedMap),
) {
    // Short-circuits: ∞ width (no wrapping exists — the code-editor tier),
    // RTL (recorded subset bound: v1 pen accumulation is LTR), or a layout
    // with no soft-wrapped row (the v1 pen IS every row-local pen). Each
    // returns the iteration-0 paragraph byte-identically.
    if !effective_width.is_finite() || !ltr || !tabbed_layout_has_soft_wrap(paragraph) {
        return;
    }
    let mut current = initial_gaps;
    for _ in 0..TAB_WRAP_MAX_REBUILDS {
        let Some(desired) = desired_wrapped_tab_gaps(paragraph, map, tw) else {
            // Unreliable attribution: accept the current layout (v1 fallback).
            return;
        };
        debug_assert_eq!(
            desired.len(),
            current.len(),
            "tab count is layout-invariant across rebuilds"
        );
        if desired.len() == current.len()
            && desired
                .iter()
                .zip(&current)
                .all(|(d, c)| (d - c).abs() <= TAB_WRAP_GAP_EPSILON)
        {
            // Self-consistent: every gap is what its own row derives.
            return;
        }
        let (mut next, next_map) = rebuild(&desired);
        next.layout(effective_width);
        *paragraph = next;
        *map = next_map;
        current = desired;
    }
    // Cap hit: ACCEPT the last iteration's layout (deterministic — the
    // documented cap-and-accept termination contract).
}

/// One source segment of a tab-bearing text: a maximal `\t`-free text run,
/// or a single tab. Produced by [`split_at_tabs`]; consumed by the tabbed
/// builders and the tabbed max-content oracle.
enum TabSegment {
    /// A non-empty `\t`-free run, as a byte range into the SOURCE text.
    Text {
        /// Byte range of the run in the source text.
        source_range: core::ops::Range<usize>,
    },
    /// A single `\t`.
    Tab {
        /// Byte offset of the `\t` in the source text.
        source_byte: usize,
    },
}

/// Split `text` at each `\t` into [`TabSegment`]s (empty text runs between
/// adjacent tabs are NOT emitted — consecutive tabs yield consecutive `Tab`
/// segments, each of which jumps its own successive stop).
fn split_at_tabs(text: &str) -> Vec<TabSegment> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (i, b) in text.bytes().enumerate() {
        if b == b'\t' {
            if i > start {
                out.push(TabSegment::Text {
                    source_range: start..i,
                });
            }
            out.push(TabSegment::Tab { source_byte: i });
            start = i + 1;
        }
    }
    if start < text.len() {
        out.push(TabSegment::Text {
            source_range: start..text.len(),
        });
    }
    out
}

/// One contiguous span of the source↔Skia byte reconciliation: either a
/// text piece emitted verbatim (`skia_len == source_len`) or a placeholder
/// (`skia_len` = 3, the U+FFFC Skia appends; `source_len` = 1 for a tab
/// gap's `\t`, 3 for a user block's retained U+FFFC).
struct MapSpan {
    /// Start byte in Skia's internal text stream.
    skia_start: usize,
    /// Byte length in Skia's internal text stream.
    skia_len: usize,
    /// Start byte in the retained SOURCE text.
    source_start: usize,
    /// Byte length in the retained SOURCE text.
    source_len: usize,
    /// `true` for a placeholder span (tab gap or user block) — its glyphless
    /// U+FFFC bytes all map to `source_start`.
    is_placeholder: bool,
}

/// The source↔Skia byte reconciliation for one tabbed build: ascending,
/// contiguous [`MapSpan`]s (text pieces interleaved with placeholders) plus
/// the emission-ordered source byte of every placeholder —
/// `Paragraph::get_rects_for_placeholders` reports rects in the same
/// emission order, so index `i` of both sequences is the same gap/block.
struct TabbedMap {
    /// UTF-16 ↔ UTF-8 reconciliation for the actual emitted placeholder stream.
    utf16_map: crate::layout_types::Utf16ByteMap,
    /// Spans ascending by `skia_start`, contiguous over the Skia stream.
    spans: Vec<MapSpan>,
    /// Source byte offset of each emitted placeholder (the `\t` for a tab
    /// gap, the U+FFFC start for a user block), in emission order.
    placeholder_source_bytes: Vec<usize>,
}

impl TabbedMap {
    fn for_source(source: &str) -> Self {
        // A tab emits a three-byte U+FFFC, still one UTF-16 unit. User
        // placeholders already use U+FFFC in the retained source.
        Self {
            utf16_map: crate::layout_types::Utf16ByteMap::build(&source.replace('\t', "\u{fffc}")),
            spans: Vec::new(),
            placeholder_source_bytes: Vec::new(),
        }
    }

    /// Record a text piece emitted verbatim at `skia_start` ↔ `source_start`.
    fn push_text(&mut self, skia_start: usize, source_start: usize, len: usize) {
        self.spans.push(MapSpan {
            skia_start,
            skia_len: len,
            source_start,
            source_len: len,
            is_placeholder: false,
        });
    }

    /// Record an emitted placeholder (Skia side always the 3-byte U+FFFC;
    /// `source_len` = 1 for a tab gap, 3 for a user block).
    fn push_placeholder(&mut self, skia_start: usize, source_start: usize, source_len: usize) {
        self.spans.push(MapSpan {
            skia_start,
            skia_len: OBJECT_REPLACEMENT_CHAR.len_utf8(),
            source_start,
            source_len,
            is_placeholder: true,
        });
        self.placeholder_source_bytes.push(source_start);
    }

    /// Index of the span containing Skia byte `b`, if any.
    fn span_index_for_skia(&self, b: usize) -> Option<usize> {
        self.spans
            .binary_search_by(|s| {
                use core::cmp::Ordering;
                if b < s.skia_start {
                    Ordering::Greater
                } else if b >= s.skia_start + s.skia_len {
                    Ordering::Less
                } else {
                    Ordering::Equal
                }
            })
            .ok()
    }

    /// Whether Skia byte `b` falls inside a placeholder's U+FFFC bytes.
    fn skia_byte_in_placeholder(&self, b: usize) -> bool {
        self.span_index_for_skia(b)
            .map(|i| self.spans[i].is_placeholder)
            .unwrap_or(false)
    }

    /// Map a Skia-internal byte offset back to its SOURCE byte. Text pieces
    /// map 1:1; a placeholder's bytes map to its source start (`\t` /
    /// U+FFFC); a byte at/past the stream end maps to the source end.
    fn skia_to_source(&self, b: usize) -> usize {
        match self.span_index_for_skia(b) {
            Some(i) => {
                let s = &self.spans[i];
                if s.is_placeholder {
                    s.source_start
                } else {
                    s.source_start + (b - s.skia_start)
                }
            }
            None => self
                .spans
                .last()
                .map(|s| s.source_start + s.source_len)
                .unwrap_or(0),
        }
    }
}

/// A text run's natural (no-wrap) advance — the tabbed pen oracle. A gap
/// placeholder breaks Skia shaping between pieces, so the main paragraph
/// shapes each piece EXACTLY as this isolated probe does and per-piece
/// accumulation (`pen += advance(piece)`) is additive-exact; Skia's
/// `max_intrinsic_width` counts leading/trailing whitespace advance, which
/// is precisely the pen semantics a stop position needs. O(tabs) probes per
/// tabbed paragraph — acceptable v1 cost (tab-bearing code lines are short
/// and `LineShapeCache` memoizes the shape on content).
fn measure_unwrapped_advance(
    font_collection: &crate::fonts::ShaperFonts,
    text: &str,
    style: &TextStyle,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut para = build_skia_paragraph(
        font_collection,
        text,
        style,
        &ParagraphOptions::default(),
        false,
    );
    para.layout(f32::INFINITY);
    para.max_intrinsic_width()
}

/// The styled counterpart of [`measure_unwrapped_advance`]: the pending
/// pieces are shaped with their TRUE folded styles (adjacent
/// push/add/pop runs — the same emission shape the main tabbed styled
/// paragraph uses between two gaps), so a metric-changing span
/// (bold/italic/family/size) measures the pen at its real advance and the
/// following stop lands where the paint pen actually is.
fn measure_styled_unwrapped_advance(
    font_collection: &crate::fonts::ShaperFonts,
    items: &[StyledLayoutItem],
    base: &TextStyle,
) -> f32 {
    if items.is_empty() {
        return 0.0;
    }
    // Measurement-only probe — line-height does not change advances, so pass
    // default opts (never a caller multiplier).
    let mut para = build_styled_skia_paragraph(
        font_collection,
        items,
        base,
        &ParagraphOptions::default(),
        false,
    );
    para.layout(f32::INFINITY);
    para.max_intrinsic_width()
}

/// The metrics-neutral vertical size for a tab-gap placeholder: the base
/// style's alphabetic baseline (≈ the text ascent). Emitted with
/// `PlaceholderAlignment::Baseline` + `baseline_offset = height`, the gap's
/// box spans from the line top to the baseline — an ascent equal to the
/// text's own and zero descent — so reserving the gap NEVER grows the line
/// box (a tabbed line and its tab-less neighbour keep identical line
/// heights, the code-editor row-grid invariant). Fallback for a fontless
/// host: `font_size` (still ≤ any real line box the host produces).
fn tab_gap_placeholder_height(
    font_collection: &crate::fonts::ShaperFonts,
    style: &TextStyle,
    opts: &ParagraphOptions,
) -> f32 {
    let mut probe = build_skia_paragraph(font_collection, "M", style, opts, false);
    probe.layout(f32::INFINITY);
    let baseline = probe.alphabetic_baseline();
    if baseline.is_finite() && baseline > 0.0 {
        baseline
    } else {
        style.font_size.max(1.0)
    }
}

/// **tab-stops (plain path).** Build the Skia paragraph for a tab-bearing
/// text under an engaged stop width `tw`: the source is segmented at each
/// `\t` (see [`split_at_tabs`]); text pieces are `add_text`'d verbatim under
/// the single translated style; each tab emits an `add_placeholder` gap.
///
/// With `gap_overrides: None` (iteration 0 — the v1 walk), each gap is
/// `next_tab_stop(pen) - pen` where the pen is the accumulated UNWRAPPED
/// advance of everything emitted since the line start (per-piece probe —
/// additive-exact because the gap placeholder breaks shaping between
/// pieces; a `\n` inside a piece resets the pen to the advance of the
/// piece's post-`\n` tail, so stops are logical-line-relative). Exact
/// whenever no tab-bearing content soft-wraps; the wrap-aware v2 iteration
/// ([`iterate_wrapped_tab_gaps`]) owns the wrapped case.
///
/// With `gap_overrides: Some(widths)` (an iteration rebuild), the i-th tab
/// emits `widths[i]` verbatim and NO pen probes run (the gaps are given, so
/// a rebuild is cheaper than the initial build). The byte structure — text
/// pieces, placeholder count, [`TabbedMap`] — is identical either way.
///
/// Returns the built paragraph, the [`TabbedMap`] byte reconciliation the
/// geometry builder ([`build_tabbed_geometry`]) needs, and the emitted gap
/// widths in tab emission order (the iteration's "current" vector).
struct TabBuildSettings<'a> {
    opts: &'a ParagraphOptions,
    tw: f32,
    gap_overrides: Option<&'a [f32]>,
    settle: bool,
    plan: crate::native_emission::EmissionPlan,
}
struct TabbedParagraphBuild {
    paragraph: skia_safe::textlayout::Paragraph,
    map: Option<TabbedMap>,
    gaps: Vec<f32>,
    projection: Option<crate::source_projection::SourceProjection>,
}

fn build_tabbed_skia_paragraph(
    font_collection: &crate::fonts::ShaperFonts,
    text: &str,
    style: &TextStyle,
    opts: &ParagraphOptions,
    tw: f32,
    gap_overrides: Option<&[f32]>,
    settle: bool,
) -> (skia_safe::textlayout::Paragraph, TabbedMap, Vec<f32>) {
    let TabbedParagraphBuild {
        paragraph,
        map,
        gaps,
        projection,
    } = build_tabbed_skia_paragraph_core(
        font_collection,
        text,
        style,
        TabBuildSettings {
            opts,
            tw,
            gap_overrides,
            settle,
            plan: crate::native_emission::EmissionPlan::Legacy,
        },
    )
    .expect("legacy builder has no projection operations");
    debug_assert!(projection.is_none());
    (
        paragraph,
        map.expect("legacy tab construction keeps its existing map"),
        gaps,
    )
}

fn build_tabbed_skia_paragraph_core(
    font_collection: &crate::fonts::ShaperFonts,
    text: &str,
    style: &TextStyle,
    settings: TabBuildSettings<'_>,
) -> Result<TabbedParagraphBuild, crate::source_projection::ProjectionError> {
    let TabBuildSettings {
        opts,
        tw,
        gap_overrides,
        settle,
        plan,
    } = settings;
    use skia_safe::textlayout::{
        ParagraphBuilder, PlaceholderAlignment, PlaceholderStyle, TextBaseline,
    };

    let sk_style = translate_text_style(style, opts, font_collection);
    let para_style = translate_paragraph_style(style, text, opts, settle);
    let mut builder = ParagraphBuilder::new(&para_style, font_collection);
    let mut emission = crate::native_emission::NativeEmission::begin(
        &mut builder,
        text,
        plan,
        para_style.text_direction() == skia_safe::textlayout::TextDirection::RTL,
        font_collection,
    )?;
    builder.push_style(&sk_style);

    let ph_height = tab_gap_placeholder_height(font_collection, style, opts);
    let mut map = (!plan.needs_source()).then(|| TabbedMap::for_source(text));
    let mut gaps: Vec<f32> = Vec::new();
    let mut skia_pos = 0usize;
    let mut pen = 0.0f32;
    for seg in split_at_tabs(text) {
        match seg {
            TabSegment::Text { source_range } => {
                let piece = &text[source_range.clone()];
                let following = text.as_bytes().get(source_range.end).copied();
                emission.text(&mut builder, &sk_style, piece, following)?;
                if let Some(map) = map.as_mut() {
                    map.push_text(skia_pos, source_range.start, piece.len());
                }
                skia_pos += piece.len();
                // Pen: line-relative. A hard `\n` inside the piece restarts
                // the pen at the line start; only the post-`\n` tail is on
                // the pen's line. Skipped entirely on an override rebuild —
                // the gaps are given, so the probes would be dead work.
                if gap_overrides.is_none() {
                    match crate::native_emission::native_line_breaks(piece, following)
                        .rfind(crate::is_hard_break)
                    {
                        Some(nl) => {
                            pen = measure_unwrapped_advance(
                                font_collection,
                                &piece[nl + piece[nl..].chars().next().unwrap().len_utf8()..],
                                style,
                            );
                        }
                        None => {
                            pen += measure_unwrapped_advance(font_collection, piece, style);
                        }
                    }
                }
            }
            TabSegment::Tab { source_byte } => {
                let gap = match gap_overrides {
                    // Same text ⇒ same tab count ⇒ the index always exists;
                    // the `tw` fallback keeps the builder total regardless.
                    Some(widths) => widths.get(gaps.len()).copied().unwrap_or(tw),
                    None => {
                        let stop = next_tab_stop(pen, tw);
                        let gap = (stop - pen).max(0.0);
                        pen = stop;
                        gap
                    }
                };
                let ph = PlaceholderStyle::new(
                    gap,
                    ph_height,
                    PlaceholderAlignment::Baseline,
                    TextBaseline::Alphabetic,
                    ph_height,
                );
                emission.before_tab(&mut builder)?;
                builder.add_placeholder(&ph);
                emission.tab(&mut builder)?;
                if let Some(map) = map.as_mut() {
                    map.push_placeholder(skia_pos, source_byte, 1);
                }
                skia_pos += OBJECT_REPLACEMENT_CHAR.len_utf8();
                gaps.push(gap);
            }
        }
    }
    crate::record_shape_work(text);
    let projection = emission.finish(&mut builder)?;
    Ok(TabbedParagraphBuild {
        paragraph: builder.build(),
        map,
        gaps,
        projection,
    })
}

/// **tab-stops (styled path).** The styled counterpart of
/// [`build_tabbed_skia_paragraph`]: each text ITEM is split at its `\t`s (a
/// run straddling a tab becomes two same-styled pieces, each pushed with the
/// run's OWN full folded style — the per-run-isolation invariant of
/// [`build_styled_skia_paragraph`] is preserved piece-wise); a stop-aligned
/// gap placeholder is interleaved per tab.
///
/// With `gap_overrides: None` (iteration 0 — the v1 walk), the pen
/// accumulates PENDING pieces (possibly spanning item boundaries) and
/// measures them together with their true styles at each flush point (tab /
/// user block), so metric-changing spans place the stop where the paint pen
/// actually is; a `\n` resets the pen to the post-`\n` tail. A user
/// [`StyledLayoutItem::Placeholder`] advances the pen by its reserved width
/// and keeps its 3-byte U+FFFC identity in the source map. Exact whenever no
/// tab-bearing content soft-wraps; the wrap-aware v2 iteration
/// ([`iterate_wrapped_tab_gaps`]) owns the wrapped case.
///
/// With `gap_overrides: Some(widths)` (an iteration rebuild), the i-th tab
/// emits `widths[i]` verbatim and NO pen probes / pending bookkeeping run.
/// The byte structure — pieces, placeholder count, [`TabbedMap`] — is
/// identical either way. Returns the built paragraph, the map, and the
/// emitted TAB gap widths in tab emission order (user blocks excluded).
fn build_tabbed_styled_skia_paragraph(
    font_collection: &crate::fonts::ShaperFonts,
    items: &[StyledLayoutItem],
    base: &TextStyle,
    tw: f32,
    gap_overrides: Option<&[f32]>,
    opts: &ParagraphOptions,
    settle: bool,
) -> (skia_safe::textlayout::Paragraph, TabbedMap, Vec<f32>) {
    let TabbedParagraphBuild {
        paragraph,
        map,
        gaps,
        projection,
    } = build_tabbed_styled_skia_paragraph_core(
        font_collection,
        items,
        base,
        TabBuildSettings {
            opts,
            tw,
            gap_overrides,
            settle,
            plan: crate::native_emission::EmissionPlan::Legacy,
        },
    )
    .expect("legacy builder has no projection operations");
    debug_assert!(projection.is_none());
    (
        paragraph,
        map.expect("legacy tab construction keeps its existing map"),
        gaps,
    )
}

fn build_tabbed_styled_skia_paragraph_core(
    font_collection: &crate::fonts::ShaperFonts,
    items: &[StyledLayoutItem],
    base: &TextStyle,
    settings: TabBuildSettings<'_>,
) -> Result<TabbedParagraphBuild, crate::source_projection::ProjectionError> {
    let TabBuildSettings {
        opts,
        tw,
        gap_overrides,
        settle,
        plan,
    } = settings;
    use skia_safe::textlayout::{
        ParagraphBuilder, PlaceholderAlignment, PlaceholderStyle, TextBaseline,
    };

    // Paragraph-level style: IDENTICAL derivation to
    // `build_styled_skia_paragraph` (direction from the text-only content —
    // tabs are direction-neutral, so the resolved direction matches the
    // untabbed shape of the same items).
    let text_only = styled_items_text_only(items);
    let para_style = translate_paragraph_style(base, &text_only, opts, settle);

    let mut builder = ParagraphBuilder::new(&para_style, font_collection);
    let mapped_source = plan
        .needs_source()
        .then(|| styled_items_retained_text(items));
    let mut emission = crate::native_emission::NativeEmission::begin(
        &mut builder,
        mapped_source.as_deref().unwrap_or(""),
        plan,
        para_style.text_direction() == skia_safe::textlayout::TextDirection::RTL,
        font_collection,
    )?;
    let ph_height = tab_gap_placeholder_height(font_collection, base, opts);

    let mut map =
        (!plan.needs_source()).then(|| TabbedMap::for_source(&styled_items_retained_text(items)));
    let mut gaps: Vec<f32> = Vec::new();
    let mut skia_pos = 0usize;
    // Position in the retained SOURCE text (text bytes verbatim + 3-byte
    // U+FFFC per USER placeholder — `styled_items_retained_text` shape).
    let mut src_pos = 0usize;
    let mut pen = 0.0f32;
    // Pieces emitted since the last flush point (tab / user block / `\n`),
    // with their true styles — measured together at the next flush so
    // cross-item shaping within the pending run matches the main build.
    // Untouched on an override rebuild (the gaps are given; the probes and
    // the pending bookkeeping would be dead work).
    let mut pending: Vec<StyledLayoutItem> = Vec::new();

    for (item_index, item) in items.iter().enumerate() {
        let following = if matches!(item,StyledLayoutItem::Text{text,..}if text.ends_with('\r')) {
            items[item_index + 1..].iter().find_map(|item| match item {
                StyledLayoutItem::Text { text, .. } => text.as_bytes().first().copied(),
                StyledLayoutItem::Placeholder { .. } => Some(0xef),
            })
        } else {
            None
        };
        match item {
            StyledLayoutItem::Text { text, style } => {
                let mut sk_style = resolved_over_base_to_skia(style, base, font_collection);
                // RDA-PP C2: the line-height multiplier composes with tab
                // stops — apply the SAME per-run `set_height` override the
                // untabbed styled builder uses (SSOT-guarded). Tabs are
                // horizontal (gap placeholders keep their metrics-neutral
                // height, so the stop x-grid is untouched); the line box grows
                // vertically exactly as the untabbed path.
                apply_rich_run_line_box(&mut sk_style, opts.line_height, style);
                for seg in split_at_tabs(text) {
                    match seg {
                        TabSegment::Text { source_range } => {
                            let piece = &text[source_range.clone()];
                            let next = text.as_bytes().get(source_range.end).copied().or(following);
                            add_authored_text(
                                &mut builder,
                                piece,
                                &sk_style,
                                style,
                                &mut emission,
                                next,
                            )?;
                            builder.pop();
                            if let Some(map) = map.as_mut() {
                                map.push_text(skia_pos, src_pos + source_range.start, piece.len());
                            }
                            skia_pos += piece.len();
                            if gap_overrides.is_none() {
                                match crate::native_emission::native_line_breaks(piece, next)
                                    .rfind(crate::is_hard_break)
                                {
                                    Some(nl) => {
                                        // Hard line break: the pen restarts;
                                        // only the post-`\n` tail stays pending.
                                        pending.clear();
                                        pen = 0.0;
                                        let tail = &piece
                                            [nl + piece[nl..].chars().next().unwrap().len_utf8()..];
                                        if !tail.is_empty() {
                                            pending.push(StyledLayoutItem::Text {
                                                text: tail.to_string(),
                                                style: style.clone(),
                                            });
                                        }
                                    }
                                    None => {
                                        pending.push(StyledLayoutItem::Text {
                                            text: piece.to_string(),
                                            style: style.clone(),
                                        });
                                    }
                                }
                            }
                        }
                        TabSegment::Tab { source_byte } => {
                            let gap = match gap_overrides {
                                // Same items ⇒ same tab count ⇒ the index
                                // always exists; the `tw` fallback keeps the
                                // builder total regardless.
                                Some(widths) => widths.get(gaps.len()).copied().unwrap_or(tw),
                                None => {
                                    if !pending.is_empty() {
                                        pen += measure_styled_unwrapped_advance(
                                            font_collection,
                                            &pending,
                                            base,
                                        );
                                        pending.clear();
                                    }
                                    let stop = next_tab_stop(pen, tw);
                                    let gap = (stop - pen).max(0.0);
                                    pen = stop;
                                    gap
                                }
                            };
                            let ph = PlaceholderStyle::new(
                                gap,
                                ph_height,
                                PlaceholderAlignment::Baseline,
                                TextBaseline::Alphabetic,
                                ph_height,
                            );
                            emission.before_tab(&mut builder)?;
                            builder.add_placeholder(&ph);
                            emission.tab(&mut builder)?;
                            if let Some(map) = map.as_mut() {
                                map.push_placeholder(skia_pos, src_pos + source_byte, 1);
                            }
                            skia_pos += OBJECT_REPLACEMENT_CHAR.len_utf8();
                            gaps.push(gap);
                        }
                    }
                }
                src_pos += text.len();
            }
            StyledLayoutItem::Placeholder {
                size,
                baseline_offset,
                ..
            } => {
                // User block: reserve its intrinsic size exactly as the
                // untabbed styled builder does, and advance the pen by its
                // reserved width (an inline block occupies pen space, so a
                // tab AFTER it measures from past its right edge). Tab-stops v1
                // does not combine with inline-object alignment (a tabbed flow
                // that also embeds blocks is a recorded v1 bound); user blocks
                // on this path keep Baseline alignment — but Card R3's per-object
                // internal-baseline offset is still honoured (None ⇒ byte-
                // identical box-bottom-on-baseline).
                if gap_overrides.is_none() {
                    if !pending.is_empty() {
                        pen += measure_styled_unwrapped_advance(font_collection, &pending, base);
                        pending.clear();
                    }
                    pen += size.width.max(0.0);
                }
                let native_width = emission.object_width(size.width)?;
                let ph = PlaceholderStyle::new(
                    native_width,
                    size.height,
                    PlaceholderAlignment::Baseline,
                    TextBaseline::Alphabetic,
                    placeholder_baseline_offset(
                        size.height,
                        PlaceholderVerticalAlign::Baseline,
                        *baseline_offset,
                    ),
                );
                builder.add_placeholder(&ph);
                emission.authored_object()?;
                if let Some(map) = map.as_mut() {
                    map.push_placeholder(skia_pos, src_pos, OBJECT_REPLACEMENT_CHAR.len_utf8());
                }
                skia_pos += OBJECT_REPLACEMENT_CHAR.len_utf8();
                src_pos += OBJECT_REPLACEMENT_CHAR.len_utf8();
            }
        }
    }
    crate::record_shape_work(&text_only);
    let projection = emission.finish(&mut builder)?;
    Ok(TabbedParagraphBuild {
        paragraph: builder.build(),
        map,
        gaps,
        projection,
    })
}

/// **tab-stops v1.** Build the FULL-COVER source-stamped
/// [`SyntheticGeometry`] table for a laid-out tabbed paragraph: paint-path
/// (`visit`) glyphs remapped from Skia bytes to SOURCE bytes via the
/// [`TabbedMap`], plus one pseudo-glyph per placeholder (tab gap or user
/// block) whose box is its laid-out reserved rect
/// (`get_rects_for_placeholders`, emission order = map order). `frontier =
/// 0` / `real_line_count = 0` — the truncation-cascade construction — so
/// EVERY public byte-range query answers from the table in source-byte
/// space (Skia's own rect/metric queries are U+FFFC-shifted past the first
/// tab and must never serve a tabbed paragraph).
///
/// The tab pseudo-glyph makes the caret/hit-test contract fall out of the
/// existing [`SyntheticGeometry`] logic for free: `caret_box(tab)` = the
/// gap's LEFT edge (glyph leading edge); `caret_box(tab + 1)` = the next
/// piece's first glyph = the STOP (or the gap's right edge for a trailing
/// tab); a hit inside the gap resolves to the tab / tab+1 by the half-gap
/// x-center rule; a selection crossing the tab is one continuous band (the
/// gap box abuts its neighbours).
///
/// Query-behavior notes inherited from the full-cover construction (same as
/// the truncation-cascade path): `hit_test` below/right of content CLAMPS
/// to the nearest content byte (the tail clamp) instead of returning
/// `None`, and a sub-pixel sliver above the first band's top still answers
/// from Skia (harmless: it is above the first glyph's ascent line).
fn build_tabbed_geometry(
    paragraph: &mut skia_safe::textlayout::Paragraph,
    source: &str,
    map: &TabbedMap,
    rtl_base: bool,
) -> crate::synthetic_geometry::SyntheticGeometry {
    use crate::synthetic_geometry::SyntheticGeometry;
    use std::collections::{BTreeMap, HashMap};

    if source.is_empty() {
        return SyntheticGeometry::none();
    }

    // ── 1. Paint-path glyphs, remapped to SOURCE bytes. ─────────────────────
    let mut raw: Vec<RawGlyph> = Vec::new();
    for g in collect_paint_glyphs(paragraph, 0) {
        // A placeholder's U+FFFC never paints a glyph; if a Skia build ever
        // emitted one anyway, the placeholder pseudo-glyph below already
        // owns that source byte — skip the duplicate.
        if map.skia_byte_in_placeholder(g.byte) {
            continue;
        }
        let byte = map.skia_to_source(g.byte);
        raw.push(RawGlyph { byte, ..g });
    }

    // Vertical extent of each visit line (for assigning placeholder rects,
    // which carry no visit line index, to their row).
    let mut line_extents: BTreeMap<usize, (f32, f32)> = BTreeMap::new();
    for g in &raw {
        let e = line_extents.entry(g.line).or_insert((g.top, g.bottom));
        e.0 = e.0.min(g.top);
        e.1 = e.1.max(g.bottom);
    }

    // ── 2. Placeholder pseudo-glyphs (tab gaps + user blocks). ──────────────
    // `get_rects_for_placeholders` reports reserved rects in EMISSION order —
    // the same order `TabbedMap::push_placeholder` recorded source bytes.
    // Each rect's row = the visit line whose vertical extent contains its
    // center (½px slack); a rect on a GLYPHLESS row (a line of only tabs)
    // opens a fresh row group, shared by other rects at the same top.
    const FRESH_GROUP_BASE: usize = usize::MAX / 2;
    let mut fresh_groups: Vec<(f32, usize)> = Vec::new(); // (top, group id)
    let rects = paragraph.get_rects_for_placeholders();
    for (i, tb) in rects.iter().enumerate() {
        let Some(&src_byte) = map.placeholder_source_bytes.get(i) else {
            break;
        };
        let r = tb.rect;
        let cy = (r.top + r.bottom) * 0.5;
        let line = line_extents
            .iter()
            .find(|&(_, &(t, b))| cy >= t - 0.5 && cy <= b + 0.5)
            .map(|(&l, _)| l)
            .unwrap_or_else(|| {
                if let Some(&(_, id)) = fresh_groups
                    .iter()
                    .find(|(top, _)| (top - r.top).abs() < 0.5)
                {
                    id
                } else {
                    let id = FRESH_GROUP_BASE + fresh_groups.len();
                    fresh_groups.push((r.top, id));
                    id
                }
            });
        raw.push(RawGlyph {
            line,
            byte: src_byte,
            left: r.left,
            advance: (r.right - r.left).max(0.0),
            top: r.top,
            bottom: r.bottom,
            // Rect-derived glyphs carry no baseline — the tabbed path
            // keeps ink-tight bands (no strut widening).
            baseline: None,
        });
    }

    if raw.is_empty() {
        // Fontless host emitted neither glyphs nor placeholder rects:
        // nothing to stamp — the degenerate no-geometry fallbacks apply.
        return SyntheticGeometry::none();
    }

    // ── 3. Renumber row groups densely by ascending top. ────────────────────
    // The assembler's `BTreeMap` iteration order IS the band order, so the
    // group ids must ascend top-to-bottom whatever mix of visit indices and
    // fresh ids the assignment used.
    let mut group_top: BTreeMap<usize, f32> = BTreeMap::new();
    for g in &raw {
        let e = group_top.entry(g.line).or_insert(f32::INFINITY);
        *e = (*e).min(g.top);
    }
    let mut order: Vec<(usize, f32)> = group_top.into_iter().collect();
    order.sort_by(|a, b| {
        a.1.partial_cmp(&b.1)
            .unwrap_or(core::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });
    let renumber: HashMap<usize, usize> = order
        .iter()
        .enumerate()
        .map(|(dense, (id, _))| (*id, dense))
        .collect();
    for g in &mut raw {
        g.line = renumber[&g.line];
    }

    // No strut: tabbed glyphs are rect-derived (no baselines to anchor a
    // widening on) — bands stay ink-tight, byte-identical to pre-strut.
    synthetic_from_paint_glyphs(raw, source, 0, 0, None, rtl_base)
}

/// **tab-stops v1.** The tabbed max-content oracle: the widest logical
/// line's unwrapped pen extent under stop-aligned tabs — per-piece Skia
/// advance accumulation, `next_tab_stop` at each tab, pen reset at each
/// `\n` (the exact walk [`build_tabbed_skia_paragraph`] performs), max over
/// lines. Consumed by
/// [`TextLayoutEngine::measure_intrinsic_max_width_with_paragraph_options`].
fn tabbed_unwrapped_max_width(
    font_collection: &crate::fonts::ShaperFonts,
    text: &str,
    style: &TextStyle,
    tw: f32,
) -> f32 {
    let mut widest = 0.0f32;
    let mut pen = 0.0f32;
    for seg in split_at_tabs(text) {
        match seg {
            TabSegment::Text { source_range } => {
                let piece = &text[source_range];
                for (i, part) in piece.split(crate::is_hard_break).enumerate() {
                    if i > 0 {
                        widest = widest.max(pen);
                        pen = 0.0;
                    }
                    if !part.is_empty() {
                        pen += measure_unwrapped_advance(font_collection, part, style);
                    }
                }
            }
            TabSegment::Tab { .. } => {
                pen = next_tab_stop(pen, tw);
            }
        }
    }
    widest.max(pen)
}

/// The Unicode Object Replacement Character (U+FFFC). Skia's
/// `ParagraphBuilder::addPlaceholder` appends exactly this codepoint to the
/// internal text stream for each placeholder, so the retained source text must
/// mirror it (3 UTF-8 bytes per placeholder) to keep `LaidOutParagraph`'s byte-
/// range queries (`selection_rects` / `caret_rect` / `line_range`) aligned with
/// Skia's text+placeholder index space.
const OBJECT_REPLACEMENT_CHAR: char = '\u{FFFC}';

/// Reconcile a styled model's runs into a
/// contiguous, document-order cover of `0..len` as [`StyledLayoutItem::Text`]
/// spans (NO placeholders — the object splice adds those). Extracted verbatim
/// from [`TextLayoutEngine::layout_styled`] so the object path
/// ([`TextLayoutEngine::layout_styled_with_objects`]) shares the identical
/// gap-fill / overlap-clip / ordering reconciliation — the pure-text-parity
/// obligation rests on this being the SAME transform.
fn styled_text_items<M>(model: &M) -> Vec<StyledLayoutItem>
where
    M: StyledTextModel,
    M::Style: crate::resolved_style::ShapedRunStyle,
{
    styled_text_items_with(
        model,
        crate::ShapedRunStyle::resolve,
        crate::ResolvedRunStyle::default(),
    )
}

fn styled_text_items_with<M: StyledTextModel>(
    model: &M,
    resolve: impl Fn(&M::Style) -> crate::ResolvedRunStyle,
    default_style: crate::ResolvedRunStyle,
) -> Vec<StyledLayoutItem> {
    let len = model.len();
    // Empty native carriers still own their insertion style. Preserve the
    // exact legacy base-only empty path for neutral custom/default styles.
    if len.0 == 0 {
        let style = resolve(
            &model.boundary_insertion_style(BytePos(0), crate::BoundaryInsertionStyle::Active),
        );
        return if style == crate::ResolvedRunStyle::default() {
            Vec::new()
        } else {
            vec![StyledLayoutItem::Text {
                text: String::new(),
                style,
            }]
        };
    }

    let mut runs: Vec<(usize, usize, crate::resolved_style::ResolvedRunStyle)> = model
        .runs_in(BytePos(0)..len)
        .filter_map(|(range, style)| {
            let s = range.start.0.min(len.0);
            let e = range.end.0.min(len.0);
            // Drop inverted / zero-length runs; they carry no text.
            (e > s).then(|| (s, e, resolve(style)))
        })
        .collect();
    runs.sort_by_key(|(s, _, _)| *s);

    let mut items: Vec<StyledLayoutItem> = Vec::with_capacity(runs.len() + 1);
    let mut frontier = 0usize;
    let mut push_text = |range: core::ops::Range<usize>,
                         style: &crate::resolved_style::ResolvedRunStyle| {
        // DEAD-DEFENSIVE (harden-verify:styled_layout): every caller below
        // already guards the range non-empty before calling — gap-fill
        // (`*s > frontier`), run-emit (`*e > run_start`), and trailing-gap
        // (`frontier < len.0`) all guarantee `start < end`. This guard keeps
        // the closure total against a future caller, so it is intentionally
        // unreachable from any present input (not coverage-closable without a
        // synthetic empty call that would not exercise real layout).
        if range.start >= range.end {
            return;
        }
        // `runs_in` promises grapheme-aligned boundaries (styled_model.rs);
        // the endpoints are already clamped to `[0, len]` above, so the
        // slice is in-bounds. (A model violating the grapheme-alignment
        // contract is out of scope — the documented contract owns that.)
        let slice = model.text_slice(BytePos(range.start)..BytePos(range.end));
        items.push(StyledLayoutItem::Text {
            text: slice.into_owned(),
            style: style.clone(),
        });
    };
    for (s, e, style) in &runs {
        // Fill any gap before this run with default-styled text (no loss).
        if *s > frontier {
            push_text(frontier..*s, &default_style);
        }
        // Clip an overlap to the already-covered frontier (no duplication).
        let run_start = (*s).max(frontier);
        if *e > run_start {
            push_text(run_start..*e, style);
            frontier = *e;
        }
    }
    // Trailing gap (or a model that returned NO runs): cover `frontier..len`
    // with default-styled text so the whole document is laid out.
    if frontier < len.0 {
        push_text(frontier..len.0, &default_style);
    }
    items
}

/// One object resolved to its measured geometry, ready to
/// splice into the text spans: absolute `pos` of its `U+FFFC` byte, the
/// `measure`d intrinsic size, its vertical `align`, and its `id` (for the
/// document-order rect mapping).
struct MeasuredObject {
    context: crate::ObjectPaintCtx,
    pos: usize,
    size: openapp_geo::Size,
    align: PlaceholderVerticalAlign,
    id: crate::ObjectId,
    /// The object's internal-baseline offset (box bottom → payload
    /// baseline), carried verbatim from [`crate::inline_object::InlineObject`]
    /// onto the spliced [`StyledLayoutItem::Placeholder`]. `None` for the
    /// historical box-bottom-on-baseline placement.
    baseline_offset: Option<f32>,
}

/// Split the (contiguous, document-order) `text_items` at
/// each object's `U+FFFC` byte, replacing that char with a
/// [`StyledLayoutItem::Placeholder`] carrying the object's measured size +
/// alignment. Returns the spliced item flow AND the parallel document-order
/// [`crate::ObjectId`] list (one id per emitted placeholder, so the caller
/// zips it against [`crate::LaidOutParagraph::placeholder_rects`]).
///
/// The U+FFFC bytes are CONSUMED (not re-emitted as text); the styled builder
/// re-inserts exactly one U+FFFC per placeholder into Skia's stream, so the
/// retained text stays byte-identical to the model text.
///
/// Robust against a malformed object position: an object whose byte does NOT
/// point at a live `U+FFFC` in the reconstructed text is SKIPPED (its text is
/// left intact and no placeholder / id is emitted) — the conversion never
/// slices off a char boundary nor corrupts the flow. `objects` MUST be sorted
/// ascending by `pos` (the caller guarantees it).
fn splice_object_placeholders(
    text_items: Vec<StyledLayoutItem>,
    objects: &[MeasuredObject],
) -> (
    Vec<StyledLayoutItem>,
    Vec<crate::ObjectId>,
    Vec<crate::ObjectPaintCtx>,
) {
    // The empty splice is the identity, including an empty carrier's styled
    // insertion span. Dropping that span would discard its native font metrics.
    if objects.is_empty() {
        return (text_items, Vec::new(), Vec::new());
    }
    let obj_len = OBJECT_REPLACEMENT_CHAR.len_utf8();
    let mut out: Vec<StyledLayoutItem> = Vec::with_capacity(text_items.len() + objects.len());
    let mut ids: Vec<crate::ObjectId> = Vec::with_capacity(objects.len());
    let mut contexts = Vec::with_capacity(objects.len());
    let mut abs = 0usize; // absolute byte offset at the start of the current item
    let mut oi = 0usize; // index into `objects`

    for item in text_items {
        match item {
            StyledLayoutItem::Text { text, style } => {
                let start = abs;
                let end = abs + text.len();
                let mut cut = 0usize; // relative cursor within `text`
                while oi < objects.len() && objects[oi].pos >= start && objects[oi].pos < end {
                    let rel = objects[oi].pos - start;
                    // The object byte MUST point at a live U+FFFC; otherwise the
                    // position is malformed — leave the text intact and skip it.
                    if !text[rel..].starts_with(OBJECT_REPLACEMENT_CHAR) {
                        oi += 1;
                        continue;
                    }
                    // Emit the text BEFORE the object (if any), then the
                    // placeholder, then advance past the 3 U+FFFC bytes.
                    if rel > cut {
                        out.push(StyledLayoutItem::Text {
                            text: text[cut..rel].to_owned(),
                            style: style.clone(),
                        });
                    }
                    out.push(StyledLayoutItem::Placeholder {
                        size: objects[oi].size,
                        align: objects[oi].align,
                        baseline_offset: objects[oi].baseline_offset,
                    });
                    ids.push(objects[oi].id);
                    contexts.push(objects[oi].context.clone());
                    cut = rel + obj_len;
                    oi += 1;
                }
                if cut < text.len() {
                    out.push(StyledLayoutItem::Text {
                        text: text[cut..].to_owned(),
                        style,
                    });
                }
                abs = end;
            }
            // `styled_text_items` never emits a placeholder; a caller that
            // pre-supplied one is passed through untouched (its U+FFFC occupies
            // 3 bytes in the retained-text index space).
            other => {
                abs += obj_len;
                out.push(other);
            }
        }
    }
    (out, ids, contexts)
}

/// Map the framework [`PlaceholderVerticalAlign`] to Skia's
/// `PlaceholderAlignment`. `Baseline` is the default placement
/// (the box bottom on the alphabetic baseline via `baseline_offset = height`);
/// the other modes anchor the box against the line box (Skia ignores the
/// baseline params for them).
fn skia_placeholder_alignment(
    align: PlaceholderVerticalAlign,
) -> skia_safe::textlayout::PlaceholderAlignment {
    use skia_safe::textlayout::PlaceholderAlignment;
    match align {
        PlaceholderVerticalAlign::Baseline => PlaceholderAlignment::Baseline,
        PlaceholderVerticalAlign::Middle => PlaceholderAlignment::Middle,
        PlaceholderVerticalAlign::Top => PlaceholderAlignment::Top,
        PlaceholderVerticalAlign::Bottom => PlaceholderAlignment::Bottom,
    }
}

/// The Skia `PlaceholderStyle` baseline offset (the 5th
/// `PlaceholderStyle::new` arg — the distance from the box TOP down to the text
/// baseline the box aligns to) for a placeholder of `height` under `align`,
/// honouring an optional per-object internal-baseline `offset`.
///
/// For [`PlaceholderVerticalAlign::Baseline`] the historical value is `height`
/// (box BOTTOM on the text baseline). A `Some(offset)` — the distance from the
/// box bottom UP to the payload's own internal baseline — makes the skia offset
/// `height - offset`, so the box bottom sits `offset` BELOW the baseline (the
/// box shifts DOWN by `offset`) and the payload's internal baseline lands on the
/// text baseline. `None` / offset `0` gives `height` verbatim, byte-identical to
/// the pre-R3 call.
///
/// The offset is HARDENED here (the `pub` renderer seam may report garbage): a
/// non-finite value is treated as `None` (→ `height`), and a finite value is
/// clamped to `0.0..=height` (negative → `0`, oversized → `height`), so the
/// returned skia offset stays within `0.0..=height` regardless of payload input.
///
/// The `Middle` / `Top` / `Bottom` modes IGNORE `offset` and keep `height`
/// (Skia ignores the baseline params for those modes; passing `height` matches
/// the pre-R3 call byte-for-byte).
fn placeholder_baseline_offset(
    height: f32,
    align: PlaceholderVerticalAlign,
    offset: Option<f32>,
) -> f32 {
    match align {
        PlaceholderVerticalAlign::Baseline => {
            let hi = height.max(0.0);
            let off = offset
                .filter(|o| o.is_finite())
                .map(|o| o.clamp(0.0, hi))
                .unwrap_or(0.0);
            height - off
        }
        PlaceholderVerticalAlign::Middle
        | PlaceholderVerticalAlign::Top
        | PlaceholderVerticalAlign::Bottom => height,
    }
}

/// The retained source text for a styled flow: text-run bytes verbatim, plus a
/// U+FFFC object-replacement character per placeholder (mirroring Skia's
/// internal placeholder index). The `LaidOutParagraph` query helpers index
/// against this string, so it MUST match Skia's internal byte indexing.
fn styled_items_retained_text(items: &[StyledLayoutItem]) -> String {
    let mut s = String::new();
    for it in items {
        match it {
            StyledLayoutItem::Text { text, .. } => s.push_str(text),
            StyledLayoutItem::Placeholder { .. } => s.push(OBJECT_REPLACEMENT_CHAR),
        }
    }
    s
}

/// The concatenated TEXT of the `Text` items only (placeholders contribute no
/// text). Used for the min-content budget probe — placeholders carry no glyphs,
/// so they do not participate in min-content width.
fn styled_items_text_only(items: &[StyledLayoutItem]) -> String {
    let mut s = String::new();
    for it in items {
        if let StyledLayoutItem::Text { text, .. } = it {
            s.push_str(text);
        }
    }
    s
}

/// Build a Skia textlayout `Paragraph` from an N-run
/// styled-layout flow, sharing the engine's font collection.
///
/// LOOPS the items and, per styled-text run, folds the run's [`RichStyle`]
/// OVER `base` into a per-run Skia `TextStyle` (REUSING the single-style
/// `RichStyle → Skia` translation knobs — font-size, families, weight, slant,
/// color, decoration — that [`build_skia_paragraph`] uses), then `push_style`,
/// `add_text`, `pop`. Each run pushes its OWN FULL folded style, so `add_text`
/// always shapes against that run's complete style — the per-run-isolation
/// step the behavioral witness's 3-run distinct-width assertion pins (collapse
/// the loop to one shared push/add over the whole text and the widths collapse
/// → RED). A placeholder item instead calls `add_placeholder` to reserve the
/// block's intrinsic size; `Paragraph::get_rects_for_placeholders` reports the
/// reserved rect after layout (surfaced via
/// [`crate::LaidOutParagraph::placeholder_rects`]).
///
/// **Font family + size INHERIT from `base`, NEVER per-run.** The per-run
/// fold sets ONLY weight (bold), slant (italic), decoration (underline,
/// strikethrough, link-as-underline), and color; it copies `base.font_family`
/// and `base.font_size` verbatim. A 1-run default-`RichStyle` flow therefore
/// shapes byte-identically to the single-style path over the same text + base.
///
/// `pub(crate)` per foreign-type discipline (the
/// `skia_safe::textlayout::Paragraph` return type cannot leak past the crate
/// boundary; only the `LaidOutParagraph` wrapper does).
pub(crate) fn build_styled_skia_paragraph(
    font_collection: &crate::fonts::ShaperFonts,
    items: &[StyledLayoutItem],
    base: &TextStyle,
    opts: &ParagraphOptions,
    settle: bool,
) -> skia_safe::textlayout::Paragraph {
    // Legacy observation has no map and never changes the native program.
    build_styled_skia_paragraph_core(
        font_collection,
        items,
        base,
        opts,
        settle,
        crate::native_emission::EmissionPlan::Legacy,
    )
    .expect("legacy builder has no projection operations")
    .0
}

fn build_styled_skia_paragraph_core(
    font_collection: &crate::fonts::ShaperFonts,
    items: &[StyledLayoutItem],
    base: &TextStyle,
    opts: &ParagraphOptions,
    settle: bool,
    plan: crate::native_emission::EmissionPlan,
) -> Result<
    (
        skia_safe::textlayout::Paragraph,
        Option<crate::source_projection::SourceProjection>,
    ),
    crate::source_projection::ProjectionError,
> {
    use skia_safe::textlayout::{ParagraphBuilder, PlaceholderStyle, TextBaseline};

    // Paragraph-level style (align + base direction) is taken from the widget
    // base — it is a whole-paragraph property, not per-run. Resolve direction
    // from the TEXT-ONLY content so first-strong inference sees the real run
    // glyphs (placeholders contribute no strong character).
    let text_only = styled_items_text_only(items);
    let para_style = translate_paragraph_style(base, &text_only, opts, settle);

    let mut builder = ParagraphBuilder::new(&para_style, font_collection);
    // No extra retained-source allocation on the historical path.
    let mapped_source = plan
        .needs_source()
        .then(|| styled_items_retained_text(items));
    let mut emission = crate::native_emission::NativeEmission::begin(
        &mut builder,
        mapped_source.as_deref().unwrap_or(""),
        plan,
        false,
        font_collection,
    )?;

    // Empty-paragraph height contract (`paragraph.rs:565` — "an empty-but-shaped
    // paragraph reports one line box's height (Skia keeps a line for the caret),
    // so empty document paragraphs still occupy a row"). The single-style path
    // (`build_skia_paragraph`) satisfies it by calling `push_style` / `add_text`
    // UNCONDITIONALLY, even for `""`. The styled collection
    // (`styled_text_items`) emits ZERO items for a `len == 0` model, so without
    // this arm the builder would receive no `push_style` / `add_text` at all and
    // Skia would lay out ZERO lines → `height() == 0.0`, violating the contract:
    // an empty document paragraph would occupy no row (the on-screen caret never
    // advances on Enter, and the paragraph is un-clickable — the reported
    // "consecutive Enter presses do nothing" bug, G52).
    //
    // Mirror the single-style empty shape EXACTLY: one base-styled empty
    // `add_text`, pushed through the identical `translate_text_style(base, opts, ..)`
    // the single-style path uses (so `opts.line_height` is honoured the same
    // way), which makes `layout_styled` of an empty model height-identical to
    // `layout("", base, width)`. Gated on `items.is_empty()`: a paragraph with
    // ANY text run or placeholder already pushes to the builder in the loop
    // below, so this arm is unreachable for it — NO non-empty paragraph's shape
    // (or height) can change.
    if items.is_empty() {
        let empty_style = translate_text_style(base, opts, font_collection);
        builder.push_style(&empty_style);
        emission.text(&mut builder, &empty_style, "", None)?;
    }

    for (item_index, item) in items.iter().enumerate() {
        let following = if matches!(item,StyledLayoutItem::Text{text,..}if text.ends_with('\r')) {
            items[item_index + 1..].iter().find_map(|item| match item {
                StyledLayoutItem::Text { text, .. } => text.as_bytes().first().copied(),
                StyledLayoutItem::Placeholder { .. } => Some(0xef),
            })
        } else {
            None
        };
        match item {
            StyledLayoutItem::Text { text, style } => {
                // Each run pushes its OWN FULL folded style (not a delta), so
                // `add_text` always shapes against this run's complete style —
                // THIS is the load-bearing per-run-isolation step the
                // behavioral witness pins (collapse all runs to one shared
                // push_style/add_text and the 3-run widths collapse → RED).
                let mut sk_style = resolved_over_base_to_skia(style, base, font_collection);
                // p64-14 line-height, generalized to the styled path (RDA-PP
                // C2): the paragraph-level inter-line multiplier rides
                // `ParagraphOptions`, applied per-run — the same
                // `set_height(mult)` + `set_height_override(true)` the
                // single-style precedent (`translate_text_style`) uses, routed
                // through the finiteness SSOT so a non-finite / non-positive
                // multiplier is REJECTED to R15's normalised line box before it
                // can reach Skia (`apply_line_box`). Every run carries it (a
                // whole-paragraph property), so a multi-run flow keeps one
                // uniform line box per font size.
                apply_rich_run_line_box(&mut sk_style, opts.line_height, style);
                add_authored_text(
                    &mut builder,
                    text,
                    &sk_style,
                    style,
                    &mut emission,
                    following,
                )?;
                // Balance the style stack: `pop` returns to the previous style
                // so the stack does not grow unboundedly across N runs and the
                // builder stays in the canonical Skia/Flutter
                // push/add/pop-per-span idiom (defensive — because every run
                // pushes a FULL style above, a following run never INHERITS
                // this one, so a missing pop would not bleed here; it would,
                // however, in any future delta-push refactor, so the pop stays).
                // Skia pop starts a new style block, replacing a zero-byte
                // block with the base style. Keep the sole empty carrier's
                // resolved style until Build, exactly as the plain empty arm.
                if !text.is_empty() || items.len() != 1 {
                    builder.pop();
                }
            }
            StyledLayoutItem::Placeholder {
                size,
                align,
                baseline_offset,
            } => {
                // Reserve the block's intrinsic size in the line box. The
                // per-placeholder alignment (Phase 8 / IE2) is plumbed to Skia's
                // `PlaceholderStyle`: Baseline keeps the block bottom on the
                // alphabetic baseline (`baseline_offset = height`), byte-
                // identical to the pre-Phase-8 hardcoded path when the object
                // reports no offset; Middle / Top / Bottom anchor the box
                // against the line box (Skia ignores the baseline params for
                // those modes). Card R3: for Baseline, an object-reported
                // internal-baseline offset shifts the box DOWN by that offset
                // (`height - offset`, sanitised + clamped in
                // `placeholder_baseline_offset`) so the payload's own baseline
                // rests on the text baseline.
                let native_width = emission.object_width(size.width)?;
                let ph = PlaceholderStyle::new(
                    native_width,
                    size.height,
                    skia_placeholder_alignment(*align),
                    TextBaseline::Alphabetic,
                    placeholder_baseline_offset(size.height, *align, *baseline_offset),
                );
                builder.add_placeholder(&ph);
                emission.authored_object()?;
            }
        }
    }
    crate::record_shape_work(&text_only);
    let projection = emission.finish(&mut builder)?;
    Ok((builder.build(), projection))
}

/// A rich run's EFFECTIVE font size before any super/subscript scale: the
/// per-run override when finite and `> 0.0` (times the base's
/// `content_scale`), else the base size — [`TextStyle::own_size`].
fn run_effective_size(style: &crate::resolved_style::ResolvedRunStyle, base: &TextStyle) -> f32 {
    base.own_size(style.size)
}

/// Glyph-size multiplier for a super/subscript run — the shaped glyphs are
/// this fraction of the run-effective size. Word-processor house constant
/// (decision 2). ~0.65 matches the optical size of a typographic superior.
pub(crate) const SCRIPT_SIZE_FACTOR: f32 = 0.65;
/// Superscript baseline shift as a FRACTION of the run-effective size. NEGATIVE
/// because Skia's baseline-shift convention is positive = downward, and a
/// superscript rides ABOVE the baseline (decision 2).
pub(crate) const SUPERSCRIPT_SHIFT_FACTOR: f32 = -0.35;
/// Subscript baseline shift as a FRACTION of the run-effective size. POSITIVE
/// (downward) — a subscript sits BELOW the baseline (decision 2). Smaller in
/// magnitude than the superscript rise, matching typographic convention.
pub(crate) const SUBSCRIPT_SHIFT_FACTOR: f32 = 0.15;

/// Fold a
/// [`ResolvedRunStyle`](crate::ResolvedRunStyle) OVER the widget `base`
/// [`TextStyle`] into a Skia textlayout `TextStyle`, REUSING the exact
/// `RichStyle → Skia` knobs the single-style path uses.
///
/// Each resolved field's `None`/`false` INHERITS the base (per-field
/// inheritance). The run contributes: `size` → the per-run size override (else
/// `base.font_size`); `family` → the per-run family override (else
/// `base.font_family`); `bold` → at-least-Bold over `base.weight`; `italic` →
/// `Slant::Italic` (else `base.style`); `color` → override (else `base.color`);
/// `background` → the highlight wash; `underline` / `strikethrough` → the
/// decoration type (`link` paints as underline). Underline precedes
/// strikethrough if both are set (Skia's decoration TYPE is one value here).
///
/// **Super/subscript** (`script`) is resolved base-relatively HERE, the one
/// place the base size is known: the glyphs shrink by [`SCRIPT_SIZE_FACTOR`]
/// and the baseline shifts by [`SUPERSCRIPT_SHIFT_FACTOR`] /
/// [`SUBSCRIPT_SHIFT_FACTOR`] × the run-effective size (the override if set,
/// else base). An explicit [`ResolvedRunStyle::baseline_shift`] from a custom
/// vocabulary COMPOSES ADDITIVELY on top of the script shift.
fn resolved_over_base_to_skia(
    style: &crate::resolved_style::ResolvedRunStyle,
    base: &TextStyle,
    fonts: &skia_safe::textlayout::FontCollection,
) -> skia_safe::textlayout::TextStyle {
    use skia_safe::font_style::{Weight, Width};
    use skia_safe::textlayout::TextStyle as SkTextStyle;

    let mut sk = SkTextStyle::new();
    apply_font_rendering(&mut sk);
    let effective = resolved_over_base(style, base);

    // Run-EFFECTIVE size (BEFORE any super/subscript scale): the per-run
    // override when finite AND `> 0.0`, else the base. A garbage override
    // (`<= 0.0` / non-finite) degrades to the base — the input-hardening
    // backstop for the public `RichStyle.font_size` field. This is also the
    // size the script math is measured against, so a script run WITH a size
    // override scales the OVERRIDE, not the base.
    let effective_size = run_effective_size(style, base);
    if let Some(value) = style
        .kerning
        .and_then(|policy| policy.feature(effective_size))
    {
        sk.add_font_feature("kern", value);
    }

    // Super/subscript, resolved base-relatively (decision 2): the glyphs shrink
    // by `SCRIPT_SIZE_FACTOR` and the baseline shifts by a FRACTION of the
    // run-effective size (negative = up for superscript, positive = down for
    // subscript — Skia's convention is positive = downward). `None` = on the
    // baseline, so a script-free run's size/shift are byte-identical to the
    // pre-campaign fold.
    let (font_size, script_shift) = match style.script {
        Some(crate::resolved_style::ScriptPosition::Superscript) => (
            effective_size * SCRIPT_SIZE_FACTOR,
            effective_size * SUPERSCRIPT_SHIFT_FACTOR,
        ),
        Some(crate::resolved_style::ScriptPosition::Subscript) => (
            effective_size * SCRIPT_SIZE_FACTOR,
            effective_size * SUBSCRIPT_SHIFT_FACTOR,
        ),
        None => (effective_size, 0.0),
    };
    sk.set_font_size(font_size);

    // Font FAMILY: per-run override when non-empty, else base.
    match style.family.as_deref() {
        Some(f) if !f.is_empty() => {
            sk.set_font_families(&[crate::fonts::resolve_platform_alias(f, fonts).as_ref()]);
        }
        _ => {
            if !base.font_family.is_empty() {
                sk.set_font_families(&[crate::fonts::resolve_platform_alias(
                    &base.font_family,
                    fonts,
                )
                .as_ref()]);
            }
        }
    }

    // Per-run background fill (highlight) — NEW seam capability.
    if let Some(bg) = style.background {
        let mut paint = skia_safe::Paint::default();
        paint.set_color(skia_safe::Color::from_argb(bg.a(), bg.r(), bg.g(), bg.b()));
        sk.set_background_paint(&paint);
    } else if let Some(shading) = style.shading {
        // Both channels have already resolved independently. The backend uses
        // the same bounded vector mask as cell and generic native painting.
        let foreground = style.color.unwrap_or(base.color);
        let paint = openapp_paint::__private::shading_background(
            shading,
            foreground,
            openapp_paint::Color::from_rgba_u32(0),
        );
        sk.set_background_paint(&paint);
    }
    // Baseline shift: a `script` shift (super/subscript) COMPOSES ADDITIVELY
    // with an explicit `baseline_shift` a custom vocabulary requests (decision
    // 2). Only emit a Skia call when the total is a non-zero finite value, so a
    // script-free, shift-free run is byte-identical to the pre-campaign fold.
    let explicit_shift = match style.baseline_shift {
        Some(s) if s.is_finite() => s,
        _ => 0.0,
    };
    let total_shift = script_shift + explicit_shift;
    if total_shift.is_finite() && total_shift != 0.0 {
        sk.set_baseline_shift(total_shift);
    }

    // Color: run override, else base.
    let color = style.color.unwrap_or(base.color);
    sk.set_color(skia_safe::Color::from_argb(
        color.a(),
        color.r(),
        color.g(),
        color.b(),
    ));

    apply_glyph_paint(&mut sk, base.glyph_paint, color);

    // Weight: RichStyle.bold means "AT LEAST Bold" — it folds to
    // `max(Bold, base.weight)` so a bold run over a heavier-than-Bold base
    // (SemiBold/ExtraBold/Black) never renders LIGHTER than its surrounding
    // text (a Black-900 base + bold run stays Black, not clobbered to 700).
    // A non-bold run inherits base.weight verbatim. The chosen framework
    // weight is then mapped through the same map the single-style path uses.
    let weight = Weight::from(i32::from(effective.weight.centiweight()));
    // Slant: RichStyle.italic forces Italic; else fold base.style.
    let slant = SKIA_SLANT.pick(effective.style);
    sk.set_font_style(skia_safe::FontStyle::new(weight, Width::NORMAL, slant));

    // Decoration: RichStyle underline / strikethrough (link → underline, the
    // rendering-neutral D9 hyperlink signal). If the RichStyle sets neither,
    // fall back to the base decoration so a base-underlined widget still
    // underlines a plain run.
    sk.set_decoration_type(SKIA_DECORATION.pick(effective.decoration));

    // letter-spacing / word-spacing are paragraph-wide (a `RichStyle` run
    // never overrides them — D9), so they fold from `base`. Same
    // finite-AND-nonzero guard as the single-style path: a `0.0` base makes
    // no Skia call, so a rich paragraph over a default base is byte-identical
    // to the pre-field fold.
    if base.letter_spacing.is_finite() && base.letter_spacing != 0.0 {
        sk.set_letter_spacing(base.letter_spacing);
    }
    if base.word_spacing.is_finite() && base.word_spacing != 0.0 {
        sk.set_word_spacing(base.word_spacing);
    }

    sk
}

/// The resolved EFFECTIVE style of the object whose `U+FFFC` sits
/// at absolute byte `pos` — the run covering that byte folded over `base`
/// (Option 3: *an inline object is styled like the character it is*).
///
/// `text_items` is the document-order cover of `0..len` (from
/// [`styled_text_items`]) BEFORE the placeholder splice, so the object's byte is
/// still text and lands inside exactly one [`StyledLayoutItem::Text`] span whose
/// [`ResolvedRunStyle`](crate::ResolvedRunStyle) is the object's own run style.
/// A byte not covered by any span (a degenerate flow) falls back to `base`
/// verbatim — never a panic.
fn effective_object_run_style(
    items: &[StyledLayoutItem],
    pos: usize,
) -> Option<&crate::ResolvedRunStyle> {
    let mut abs = 0usize;
    for item in items {
        if let StyledLayoutItem::Text { text, style } = item {
            let end = abs + text.len();
            if pos >= abs && pos < end {
                return Some(style);
            }
            abs = end;
        }
    }
    None
}
fn effective_object_style(items: &[StyledLayoutItem], pos: usize, base: &TextStyle) -> TextStyle {
    effective_object_run_style(items, pos)
        .map_or_else(|| base.clone(), |style| resolved_over_base(style, base))
}

/// Fold a [`ResolvedRunStyle`](crate::ResolvedRunStyle) OVER `base`
/// into a resolved effective [`TextStyle`], reusing the exact per-field
/// inheritance [`resolved_over_base_to_skia`] applies (the shaping fold) — so
/// the object's measure style matches the style the character shapes under.
///
/// `size` is the run-EFFECTIVE size (the override when finite AND `> 0`, else
/// `base.font_size`); no super/subscript glyph scaling is applied (a
/// [`TextStyle`] carries no baseline shift — see [`crate::ObjectMeasureCtx`]).
/// `family` / `bold` (→ at-least-Bold, the `heavier_weight` contract) / `italic`
/// / `color` / decoration fold field-for-field; alignment, direction, and
/// letter/word spacing inherit `base` (never a per-run override).
pub(crate) fn resolved_over_base(
    style: &crate::resolved_style::ResolvedRunStyle,
    base: &TextStyle,
) -> TextStyle {
    // w5-188 — the run's own size through the ONE fold (scaled by the base's
    // `content_scale`).
    let font_size = base.own_size(style.size);
    let font_family = match style.family.as_deref() {
        Some(f) if !f.is_empty() => f.to_string(),
        _ => base.font_family.clone(),
    };
    use crate::RunStyleField;
    let weight = if style.explicit_off.contains(RunStyleField::Bold) {
        crate::style::FontWeight::Regular
    } else if style.bold {
        heavier_weight(base.weight, crate::style::FontWeight::Bold)
    } else {
        base.weight
    };
    let font_style = if style.explicit_off.contains(RunStyleField::Italic) {
        crate::style::FontStyle::Normal
    } else if style.italic {
        crate::style::FontStyle::Italic
    } else {
        base.style
    };
    let color = style.color.unwrap_or(base.color);
    // Decoration: a run underline (or link) wins over strikethrough (the
    // `resolved_over_base_to_skia` precedence); an unset run inherits `base`.
    let decoration = if style.underline
        || (style.link.is_some() && !style.explicit_off.contains(RunStyleField::Underline))
    {
        TextDecoration::Underline
    } else if style.strikethrough {
        TextDecoration::Strikethrough
    } else {
        // A run that explicitly switches the base's decoration off shows none.
        let switched_off = openapp_style::__private::TextDecorationTable {
            none: false,
            underline: style.explicit_off.contains(RunStyleField::Underline),
            strikethrough: style.explicit_off.contains(RunStyleField::Strikethrough),
        }
        .pick(base.decoration);
        if switched_off {
            TextDecoration::None
        } else {
            base.decoration
        }
    };
    TextStyle {
        font_size,
        color,
        font_family,
        weight,
        style: font_style,
        align: base.align,
        direction: base.direction,
        decoration,
        letter_spacing: base.letter_spacing,
        word_spacing: base.word_spacing,
        content_scale: base.content_scale,
        glyph_paint: base.glyph_paint,
    }
}

/// **CSS min-content derivation.** The narrowest the paragraph
/// can be without breaking INSIDE a word — i.e. the maximum over all
/// whitespace-delimited words of each word's natural (no-wrap) advance.
///
/// This is the standard way to compute CSS `min-content` from a shaper
/// that does not expose a `word-break: normal` knob (skia-safe 0.93.1):
/// every inter-word space is a legitimate break opportunity, so the
/// min-content column collapses to the width of the widest indivisible
/// token. We measure each word THROUGH Skia (build a single-word
/// paragraph, lay it out at `INFINITY`, read `max_intrinsic_width()` —
/// a lone word has no break opportunity, so this is its true advance),
/// then take the max. This derives the answer FROM the oracle rather
/// than relying on Skia's `Paragraph::min_intrinsic_width()`, which on
/// this build reports a single-grapheme break-anywhere floor.
///
/// Word boundaries use Unicode whitespace (`char::is_whitespace`), the
/// same break class Skia honors for soft wrapping, so soft word-wrap at
/// spaces is unchanged. A string with no words (empty / all-whitespace)
/// has no indivisible ink run; we fall through to Skia's own
/// `min_intrinsic_width()` for that degenerate case so a lone-space /
/// whitespace-only run keeps its existing reported width.
fn css_min_content_width(
    font_collection: &crate::fonts::ShaperFonts,
    text: &str,
    style: &TextStyle,
) -> f32 {
    // The widest UNBREAKABLE unit per Skia's own UAX-14 breaker —
    // `min_intrinsic_width` over the whole text. For space-separated
    // scripts this is the widest word (the historical whitespace-token
    // oracle's answer, so the Latin goldens are unchanged); for
    // spaceless CJK it is ~one ideograph, because ideographs carry
    // their own break opportunities. The retired `split_whitespace`
    // oracle treated a spaceless CJK paragraph as ONE indivisible word,
    // raising the layout floor to the full text advance — which
    // disabled wrapping for CJK entirely (live-smoke find, 2026-07-18).
    // p64-14: measurement-only — no paragraph options.
    let mut para = build_skia_paragraph(
        font_collection,
        text,
        style,
        &ParagraphOptions::default(),
        false,
    );
    para.layout(f32::INFINITY);
    para.min_intrinsic_width()
}

/// Styled (N-run) CSS `min-content` width — the
/// widest indivisible (whitespace-delimited) token of the concatenated text,
/// shaped with each token's TRUE per-run styles.
///
/// The single-style [`css_min_content_width`] over the base style under-reports
/// this for any heavier-than-base run (bold/italic/SemiBold/…): a bold token
/// shapes ~7-9% wider than its Regular face, so a base-styled floor lets Skia
/// take its break-anywhere grapheme fallback ON the bold run and break a bold
/// word mid-word at a finite width — violating the `overflow-wrap: normal`
/// contract [`TextLayoutEngine::layout_styled_items`] documents. This probe
/// shapes each whitespace-delimited token at its actual style instead.
///
/// **Cross-run words.** A run boundary is grapheme-aligned, NOT word-aligned, so
/// a single visual word can straddle two runs (a bold prefix + a plain suffix).
/// We therefore split the CONCATENATED text on whitespace, and for each token's
/// byte range build a styled sub-paragraph from the items clipped to that range
/// (each contributing run keeps its own style) and read `max_intrinsic_width` —
/// the token's true mixed-style advance. This is the correct floor whether the
/// widest token is single-style or run-straddling.
///
/// For the shipped single-bold-word case it is `max_intrinsic_width` of the
/// bold word at the bold face; for a 1-run default flow it reduces to the
/// base-styled [`css_min_content_width`] (so the 1-run / single-style goldens
/// are unchanged). A no-word (empty / whitespace-only) flow falls through to
/// the base-styled degenerate floor.
fn styled_min_content_width(
    font_collection: &crate::fonts::ShaperFonts,
    items: &[StyledLayoutItem],
    base: &TextStyle,
) -> f32 {
    // Flatten the TEXT runs into (byte_range_in_concatenated_text, &RichStyle).
    // Placeholders carry no glyphs, so they are excluded from the concatenated
    // text AND the min-content probe (an atomic placeholder is never broken; if
    // it is the widest element it simply overflows — documented behavior).
    let mut concat = String::new();
    let mut run_spans: Vec<(usize, usize, &crate::resolved_style::ResolvedRunStyle)> = Vec::new();
    for item in items {
        if let StyledLayoutItem::Text { text, style } = item {
            let start = concat.len();
            concat.push_str(text);
            let end = concat.len();
            if end > start {
                run_spans.push((start, end, style));
            }
        }
    }
    if concat.is_empty() {
        return 0.0;
    }

    // The widest UNBREAKABLE unit per Skia's own UAX-14 breaker, shaped
    // with the TRUE per-run styles — `min_intrinsic_width` over the full
    // styled paragraph. Run boundaries are shaping boundaries, not break
    // boundaries, so a cross-run word (bold prefix + plain suffix) still
    // reports its whole mixed-style advance; spaceless CJK reports ~one
    // ideograph because ideographs carry their own break opportunities.
    // (The retired whitespace-token walk treated a spaceless CJK
    // paragraph as ONE indivisible word and disabled wrapping for CJK —
    // live-smoke find, 2026-07-18; see `css_min_content_width`.)
    let text_items: Vec<StyledLayoutItem> = run_spans
        .iter()
        .map(|(rs, re, style)| StyledLayoutItem::Text {
            text: concat[*rs..*re].to_string(),
            style: (*style).clone(),
        })
        .collect();
    // Measurement-only probe (min-content) — line-height does not change
    // advances, so pass default opts.
    let mut para = build_styled_skia_paragraph(
        font_collection,
        &text_items,
        base,
        &ParagraphOptions::default(),
        false,
    );
    para.layout(f32::INFINITY);
    para.min_intrinsic_width()
}

/// Whether a paragraph built from `items` under `opts` reports, once laid
/// out with its widest line unbroken, the min-content width
/// [`styled_min_content_width`] probes for.
///
/// The probe shapes the text runs alone and lays them out without a line
/// cap. A paragraph with placeholders measures those too, and a capped one
/// stops measuring at its last line, so neither can stand in for it.
fn laid_out_knows_min_content(items: &[StyledLayoutItem], opts: &ParagraphOptions) -> bool {
    opts.max_lines.is_none()
        && items
            .iter()
            .all(|item| matches!(item, StyledLayoutItem::Text { .. }))
}

/// The heavier of two [`crate::style::FontWeight`]s (by CSS centiweight). Used
/// so `RichStyle.bold` over a base heavier than Bold keeps the heavier weight
/// (a Black-900 base + bold run stays Black, not dropped to Bold-700).
fn heavier_weight(
    a: crate::style::FontWeight,
    b: crate::style::FontWeight,
) -> crate::style::FontWeight {
    if a.centiweight() >= b.centiweight() {
        a
    } else {
        b
    }
}

// Plain and rich-run native styles share this recipe translator; resolved run
// color remains authoritative and ordinary Fill adds no native foreground.
fn apply_glyph_paint(
    style: &mut skia_safe::textlayout::TextStyle,
    recipe: openapp_paint::GlyphPaint,
    color: openapp_paint::Color,
) {
    if let Some(paint) = openapp_paint::__private::glyph_paint(recipe, color) {
        style.set_foreground_paint(&paint);
    }
}

#[cfg(feature = "skia")]
fn add_authored_text(
    builder: &mut skia_safe::textlayout::ParagraphBuilder,
    text: &str,
    style: &skia_safe::textlayout::TextStyle,
    source: &crate::ResolvedRunStyle,
    emission: &mut crate::native_emission::NativeEmission<'_>,
    following: Option<u8>,
) -> Result<(), crate::source_projection::ProjectionError> {
    builder.push_style(style);
    if text.is_empty() {
        return emission.text(builder, style, "", following);
    }
    for (range, locale) in source
        .languages
        .spans_with_fields(text, source.explicit_off)
    {
        let mut run = style.clone();
        if let Some(locale) = locale {
            run.set_locale(locale.to_string());
        }
        let next = text.as_bytes().get(range.end).copied().or(following);
        builder.push_style(&run);
        emission.text(builder, &run, &text[range], next)?;
        builder.pop();
    }
    Ok(())
}

#[cfg(test)]
mod harden_weight_fold {
    //! Seam test for `heavier_weight`, the
    //! `RichStyle.bold` weight fold used by `resolved_over_base_to_skia`.
    //!
    //! `RichStyle.bold` means "AT LEAST Bold": it folds to
    //! `max(Bold, base.weight)` so a bold run over a base heavier than Bold
    //! (SemiBold/ExtraBold/Black) never renders LIGHTER than its surrounding
    //! text. The Skia-resolved weight is NOT on the public query surface and the
    //! system font ties Black/Bold glyph advances, so this seam — not a shaped
    //! width — is the band-aid-immune home for the kill.
    //!
    //! MUTATION-KILL (verified by applying + reverting): replacing the bold arm
    //! `heavier_weight(base.weight, FontWeight::Bold)` in
    //! `resolved_over_base_to_skia` with a flat `Weight::BOLD` makes a bold run
    //! over a Black base resolve to Bold-700, which would make
    //! `bold_over_black_stays_black` (the integration analogue) wrong; here we
    //! pin the pure fold so any aliasing / flattening of the max() dies.
    use super::heavier_weight;
    use crate::style::FontWeight;

    #[test]
    fn bold_over_heavier_base_keeps_heavier_weight() {
        // Black (900) is heavier than Bold (700): the fold keeps Black.
        assert_eq!(
            heavier_weight(FontWeight::Black, FontWeight::Bold),
            FontWeight::Black,
            "bold over a Black-900 base must stay Black, never drop to Bold-700"
        );
        assert_eq!(
            heavier_weight(FontWeight::ExtraBold, FontWeight::Bold),
            FontWeight::ExtraBold,
            "bold over ExtraBold-800 stays ExtraBold"
        );
        // Lighter-than-Bold base: the fold promotes to Bold.
        assert_eq!(
            heavier_weight(FontWeight::Regular, FontWeight::Bold),
            FontWeight::Bold,
            "bold over a Regular-400 base promotes to Bold-700"
        );
        assert_eq!(
            heavier_weight(FontWeight::SemiBold, FontWeight::Bold),
            FontWeight::Bold,
            "bold over SemiBold-600 promotes to Bold-700 (SemiBold is lighter)"
        );
        // Equal: idempotent.
        assert_eq!(
            heavier_weight(FontWeight::Bold, FontWeight::Bold),
            FontWeight::Bold
        );
    }

    #[test]
    fn heavier_weight_is_symmetric_max_by_centiweight() {
        // The argument order does not matter — it is a max by centiweight.
        for (a, b) in [
            (FontWeight::Thin, FontWeight::Black),
            (FontWeight::Light, FontWeight::Medium),
            (FontWeight::Regular, FontWeight::ExtraBold),
        ] {
            assert_eq!(
                heavier_weight(a, b),
                heavier_weight(b, a),
                "heavier_weight must be order-independent for {a:?} / {b:?}"
            );
        }
    }
}

#[cfg(test)]
mod harden_script_fold {
    //! **Word-processor parity (T1).** Seam test for the super/subscript math
    //! in `resolved_over_base_to_skia` — the ONE place the base size is known,
    //! so the ONLY band-aid-immune home for the exact scale + shift.
    //!
    //! The Skia-resolved `font_size` / `baseline_shift` are NOT on any public
    //! query surface (a shaped WIDTH proves "narrower" but cannot pin the 0.65
    //! factor or the shift signs), so this pins the pure fold: any aliasing of
    //! the constants, a wrong shift SIGN, or applying the scale to the base
    //! instead of the run-effective size dies here.
    use super::resolved_over_base_to_skia;
    use super::{SCRIPT_SIZE_FACTOR, SUBSCRIPT_SHIFT_FACTOR, SUPERSCRIPT_SHIFT_FACTOR};
    use crate::resolved_style::{ResolvedRunStyle, ScriptPosition};
    use crate::style::TextStyle;
    use openapp_paint::Color;

    fn base(size: f32) -> TextStyle {
        TextStyle::plain(size, Color::rgb(0, 0, 0))
    }

    #[test]
    fn plain_run_uses_base_size_and_no_shift() {
        // Invariance: a script-free, size-free run emits the base size and NO
        // baseline shift — byte-identical to the pre-campaign fold.
        let sk = resolved_over_base_to_skia(
            &ResolvedRunStyle::default(),
            &base(40.0),
            &crate::fonts::system_collection(),
        );
        assert_eq!(sk.font_size(), 40.0);
        assert_eq!(
            sk.baseline_shift(),
            0.0,
            "default run must not shift the baseline"
        );
    }

    #[test]
    fn superscript_scales_by_factor_and_shifts_up() {
        let rs = ResolvedRunStyle {
            script: Some(ScriptPosition::Superscript),
            ..Default::default()
        };
        let sk = resolved_over_base_to_skia(&rs, &base(40.0), &crate::fonts::system_collection());
        // Glyph shrinks to 0.65 x base.
        assert!(
            (sk.font_size() - 40.0 * SCRIPT_SIZE_FACTOR).abs() < 1e-4,
            "superscript size must be SCRIPT_SIZE_FACTOR x effective size, got {}",
            sk.font_size()
        );
        // Shift is NEGATIVE (Skia positive = down; superscript goes UP).
        let expected = 40.0 * SUPERSCRIPT_SHIFT_FACTOR;
        assert!(
            expected < 0.0,
            "the superscript factor must be negative (upward)"
        );
        assert!(
            (sk.baseline_shift() - expected).abs() < 1e-4,
            "superscript shift must be SUPERSCRIPT_SHIFT_FACTOR x effective size, got {}",
            sk.baseline_shift()
        );
    }

    #[test]
    fn subscript_scales_by_factor_and_shifts_down() {
        let rs = ResolvedRunStyle {
            script: Some(ScriptPosition::Subscript),
            ..Default::default()
        };
        let sk = resolved_over_base_to_skia(&rs, &base(40.0), &crate::fonts::system_collection());
        assert!((sk.font_size() - 40.0 * SCRIPT_SIZE_FACTOR).abs() < 1e-4);
        let expected = 40.0 * SUBSCRIPT_SHIFT_FACTOR;
        assert!(
            expected > 0.0,
            "the subscript factor must be positive (downward)"
        );
        assert!(
            (sk.baseline_shift() - expected).abs() < 1e-4,
            "subscript shift must be SUBSCRIPT_SHIFT_FACTOR x effective size, got {}",
            sk.baseline_shift()
        );
    }

    #[test]
    fn script_scales_the_run_size_override_not_the_base() {
        // A superscript run WITH a per-run size override: the scale + shift are
        // measured against the OVERRIDE (60), not the base (40).
        let rs = ResolvedRunStyle {
            size: Some(60.0),
            script: Some(ScriptPosition::Superscript),
            ..Default::default()
        };
        let sk = resolved_over_base_to_skia(&rs, &base(40.0), &crate::fonts::system_collection());
        assert!(
            (sk.font_size() - 60.0 * SCRIPT_SIZE_FACTOR).abs() < 1e-4,
            "size override must be scaled: expected {}, got {}",
            60.0 * SCRIPT_SIZE_FACTOR,
            sk.font_size()
        );
        assert!(
            (sk.baseline_shift() - 60.0 * SUPERSCRIPT_SHIFT_FACTOR).abs() < 1e-4,
            "shift must be measured against the override size, got {}",
            sk.baseline_shift()
        );
    }

    #[test]
    fn explicit_baseline_shift_composes_additively_with_script() {
        // A custom vocabulary can request an ABSOLUTE baseline_shift; it adds on
        // top of the script shift (decision 2).
        let rs = ResolvedRunStyle {
            script: Some(ScriptPosition::Superscript),
            baseline_shift: Some(5.0),
            ..Default::default()
        };
        let sk = resolved_over_base_to_skia(&rs, &base(40.0), &crate::fonts::system_collection());
        let expected = 40.0 * SUPERSCRIPT_SHIFT_FACTOR + 5.0;
        assert!(
            (sk.baseline_shift() - expected).abs() < 1e-4,
            "explicit shift must add to the script shift: expected {expected}, got {}",
            sk.baseline_shift()
        );
    }

    #[test]
    fn explicit_baseline_shift_alone_is_unchanged() {
        // Invariance for the pre-campaign custom-vocabulary path: an explicit
        // shift with no script is emitted verbatim, at the un-scaled base size.
        let rs = ResolvedRunStyle {
            baseline_shift: Some(-7.0),
            ..Default::default()
        };
        let sk = resolved_over_base_to_skia(&rs, &base(40.0), &crate::fonts::system_collection());
        assert_eq!(sk.font_size(), 40.0, "no script => no size scale");
        assert!((sk.baseline_shift() - (-7.0)).abs() < 1e-4);
    }

    #[test]
    fn richstyle_highlight_resolves_to_an_emitted_background_paint() {
        // End-to-end at the style seam (the painted-rect witness is T4's, at the
        // widgets tier): a `RichStyle.highlight` resolves to `background` and the
        // fold emits a Skia background paint of that color.
        use crate::resolved_style::ShapedRunStyle;

        use crate::rich_style::RichStyle;
        let hi = Color::rgb(0xFF, 0xD6, 0x0A);
        let resolved = RichStyle {
            highlight: Some(hi),
            ..RichStyle::default()
        }
        .resolve();
        let sk =
            resolved_over_base_to_skia(&resolved, &base(20.0), &crate::fonts::system_collection());
        assert!(
            sk.has_background(),
            "a highlighted run must emit a Skia background paint"
        );
        let c = sk.background().color();
        assert_eq!(
            (c.r(), c.g(), c.b()),
            (0xFF, 0xD6, 0x0A),
            "the background paint color must be the highlight color"
        );
        // A run with no highlight emits NO background (invariance).
        let plain = resolved_over_base_to_skia(
            &ResolvedRunStyle::default(),
            &base(20.0),
            &crate::fonts::system_collection(),
        );
        assert!(
            !plain.has_background(),
            "an un-highlighted run emits no background"
        );
    }
}

#[cfg(test)]
mod ellipsis_raster_tests {
    use super::*;
    #[test]
    fn tabbed_plain_and_styled_ellipsis_paint_inside_the_requested_width() {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0));
        let source = "id\tUnbrokenIdentifierThatExceedsTheWholeParagraphBudget";
        let items = [StyledLayoutItem::Text {
            text: source.into(),
            style: crate::ResolvedRunStyle::default(),
        }];
        let opts = (crate::ParagraphOptions::default())
            .with_tab_width(Some(40.0))
            .with_max_lines(Some(1))
            .with_ellipsis(true);
        for paragraph in [
            engine.layout_with_paragraph_options(
                source,
                &style,
                100.0,
                opts,
                openapp_geo::LayoutDirection::Ltr,
            ),
            engine.layout_styled_items_with_options(
                &items,
                &style,
                100.0,
                opts,
                openapp_geo::LayoutDirection::Ltr,
            ),
        ] {
            // Tabbed source geometry intentionally covers the entire source.
            // Inspect actual painted pixels rather than that logical fallback.
            let info = skia_safe::ImageInfo::new_n32_premul((700, 80), None);
            let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
            surface.canvas().clear(skia_safe::Color::WHITE);
            paragraph
                .native()
                .unwrap()
                .paint(surface.canvas(), (4.0, 5.0));
            let mut pixels = vec![0u8; 700 * 80 * 4];
            assert!(surface.read_pixels(&info, &mut pixels, 700 * 4, (0, 0)));
            let mut ink = 0;
            for y in 0..80 {
                for x in 0..700 {
                    if pixels[(y * 700 + x) * 4 + 1] < 200 {
                        ink += 1;
                        assert!(x <= 106 && y <= 30, "paint overflow at {x},{y}");
                    }
                }
            }
            assert!(ink > 20, "the paragraph must paint visible content");
        }
    }
}

// F4a2 original native behavior witnesses; the production path is unchanged.
#[cfg(test)]
mod f4a2_original;

#[cfg(test)]
mod named_character_fold_tests {
    use super::*;
    use crate::{DocCharacterStyle, RichDocModel, RichStyle, RunStyleField, ShapedRunStyle};
    use openapp_paint::Color;
    #[test]
    fn glyph_and_object_fold_share_named_size_weight_color_and_explicit_off() {
        let mut model = RichDocModel::new();
        let id = model
            .create_character_style(DocCharacterStyle {
                name: "named".into(),
                character: RichStyle {
                    bold: true,
                    font_size: Some(26.0),
                    color: Some(Color::rgb(90, 10, 120)),
                    ..RichStyle::plain()
                },
            })
            .unwrap();
        let mut run = RichStyle {
            named_style: Some(model.character_style_binding(&id).unwrap()),
            ..RichStyle::plain()
        };
        let mut base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
        base.weight = crate::style::FontWeight::Black;
        base.style = crate::style::FontStyle::Italic;
        base.decoration = TextDecoration::Underline;
        let effective = resolved_over_base(&run.resolve(), &base);
        let sk =
            resolved_over_base_to_skia(&run.resolve(), &base, &crate::fonts::system_collection());
        assert_eq!(effective.font_size, 26.0);
        assert_eq!(effective.weight, crate::style::FontWeight::Black);
        assert_eq!(sk.font_size(), 26.0);
        assert_eq!(
            sk.font_style().weight(),
            skia_safe::font_style::Weight::BLACK
        );
        for field in [
            RunStyleField::Bold,
            RunStyleField::Italic,
            RunStyleField::Underline,
        ] {
            run.direct.insert(field);
        }
        let resolved = run.resolve();
        let effective = resolved_over_base(&resolved, &base);
        let sk = resolved_over_base_to_skia(&resolved, &base, &crate::fonts::system_collection());
        assert_eq!(effective.weight, crate::style::FontWeight::Regular);
        assert_eq!(effective.style, crate::style::FontStyle::Normal);
        assert_eq!(effective.decoration, TextDecoration::None);
        assert_eq!(
            sk.font_style().weight(),
            skia_safe::font_style::Weight::NORMAL
        );
        assert_eq!(
            sk.decoration_type(),
            skia_safe::textlayout::TextDecoration::NO_DECORATION
        );
        let items = vec![StyledLayoutItem::Text {
            text: "\u{fffc}".into(),
            style: resolved,
        }];
        assert_eq!(effective_object_style(&items, 0, &base), effective);
    }
    #[test]
    fn explicit_underline_off_suppresses_link_but_preserves_other_base_decoration() {
        let mut run = RichStyle {
            link: Some("https://example.test".into()),
            ..RichStyle::plain()
        };
        run.direct.insert(RunStyleField::Underline);
        let mut base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
        base.decoration = TextDecoration::Strikethrough;
        assert_eq!(
            resolved_over_base(&run.resolve(), &base).decoration,
            TextDecoration::Strikethrough
        );
        base.weight = crate::style::FontWeight::Black;
        assert_eq!(
            resolved_over_base(&RichStyle::plain().resolve(), &base),
            base
        );
    }
}

#[cfg(test)]
mod f4a2_native_comparative;

#[cfg(test)]
mod f4a2_signed_budget;

#[cfg(test)]
mod native_first_line_checks;

#[cfg(test)]
mod custom_tab_checks;
#[cfg(test)]
mod font_diagnostics_checks;
#[cfg(test)]
mod min_content_memo_checks;
