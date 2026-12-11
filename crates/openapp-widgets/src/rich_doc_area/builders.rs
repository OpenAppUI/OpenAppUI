// Existing RichDocArea builders implementation.
use super::*;

impl RichDocArea {
    /// The undo depth of this editor's document: Undo steps back through at
    /// most the `steps` most recent edits (at least one; the default is 100),
    /// and older steps are dropped as new ones arrive. The depth belongs to
    /// the document, so every editor bound to it shares it; setting it on an
    /// edited document keeps its most recent steps.
    pub fn undo_limit(self, steps: usize) -> Self {
        self.history.borrow_mut().set_capacity(steps);
        self
    }

    /// Bind read-only viewer mode without rebuilding the document editor.
    /// Navigation, selection and Copy stay available; user edits are refused.
    pub fn read_only(self, read_only: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_read_only(read_only.into());
        self
    }

    /// Bind the local disabled source. Inherited disabled state shares the gate.
    pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.edit_gate.set_disabled(disabled.into());
        self
    }

    /// Switch between the default CONTINUOUS scroll and the PAGED
    /// page view. `false` (default) keeps the continuous layout. Takes a
    /// plain `bool` or a reactive input: a change re-lays the document in the
    /// new presentation on the next frame, keeping the caret and the
    /// selection, and [`RichDocAreaHandle::is_paged`] reads the live value
    /// from then on. A [`Self::page_gap`] / [`Self::page_inset`] rides
    /// through every flip.
    pub fn paged(mut self, paged: impl Into<MaybeSignal<bool>>) -> Self {
        let paged = paged.into();
        self.apply_paged(paged.peek());
        self.paged = Some(paged);
        self
    }

    /// Set the presentation mode to `paged`, keeping its gap and inset.
    /// Returns whether the mode changed.
    pub(super) fn apply_paged(&self, paged: bool) -> bool {
        let current = self.presentation.get();
        if current.is_paged() == paged {
            return false;
        }
        let gap = current.page_gap();
        let inset = current.page_inset();
        self.presentation.set(if paged {
            Presentation::Paged {
                page_gap: gap,
                inset,
            }
        } else {
            Presentation::Continuous {
                page_gap: gap,
                inset,
            }
        });
        true
    }

    /// Follow a bound [`Self::paged`] input: read it (subscribing the
    /// geometry preparation) and flip the presentation on a change.
    pub(super) fn sync_paged(&self) {
        if let Some(paged) = &self.paged {
            self.apply_paged(paged.get());
        }
    }

    /// The inter-block vertical gap (logical px) the layout index stacks
    /// blocks with — default `8.0`
    /// ([`DocLayoutIndex::set_block_gap`]). This is the pagination SSOT: the
    /// widget feeds exactly this value to [`DocPageLayout::paginate`], so the
    /// gap changes WHERE PAGES BREAK — an app porting documents from an engine
    /// that stacks blocks flush passes `0.0` here to reproduce its pagination
    /// page for page. Applies to BOTH presentations (it is the
    /// index's stacking gap, not paged chrome). Sanitized: a non-finite value
    /// is ignored; a negative one clamps to `0.0` (the setter's floor).
    pub fn block_gap(self, gap: f32) -> Self {
        if gap.is_finite() {
            self.index.borrow_mut().set_block_gap(gap.max(0.0));
        }
        self
    }

    /// The PAGED leading inset (scene units, default `16.0`): the workspace
    /// padding above the first page, below the last, and beside a
    /// narrower-than-page viewport (a word-processor-style workspace might use
    /// `48.0`). Scales with [`Self::page_zoom`] like the rest of the scene
    /// chrome. Inert while continuous (the continuous chrome inset stays
    /// `16.0`); a non-finite / negative value is rejected back to the default.
    pub fn page_inset(self, inset: f32) -> Self {
        let i = if inset.is_finite() && inset >= 0.0 {
            inset
        } else {
            PAGE_INSET_DEFAULT
        };
        self.presentation
            .set(self.presentation.get().with_page_inset(i));
        self
    }

    /// PAGED view-scale factor (default `1.0` = true size). A word-processor
    /// zoom control: `4.0/3.0` renders a 612pt US-Letter page 816px wide (96-DPI visual
    /// parity), `2.0` doubles it.
    ///
    /// **Pure VISUAL scale — pagination-invariant.** The model stays in true
    /// 72pt points, text shapes at the UNSCALED [`PageSetup::column_width`],
    /// and the [`DocPageLayout`] carve is untouched: the same `page_count`,
    /// the same [`openapp_text::BlockSlice`]s at every factor. Fit-to-width is
    /// app policy layered on top (compute the factor from
    /// `viewport_width / page_width` and pass it here).
    ///
    /// **One space, no split brain.** Every post-layout surface reports
    /// POST-zoom coordinates — the space the painter draws in and the
    /// [`ScrollController`] scrolls in: [`RichDocAreaHandle::page_rect`],
    /// [`RichDocAreaHandle::block_rects`], the [`PageChromeCtx`] / [`BlockOverlayCtx`]
    /// hook rects, caret / IME-anchor / AX geometry, and the scroll extent.
    /// Scene chrome ([`Self::page_gap`], the outer `16.0` padding, the default page
    /// decoration, the default page numeral, the caret bar) scales WITH the
    /// factor; only the [`Self::workspace_style`] surface stays viewport-fixed.
    /// An app wanting a fixed-px gap divides by the factor in its own value.
    ///
    /// Sanitized: a non-finite / non-positive value falls back to the
    /// default; a finite positive value clamps into `[0.1, 16.0]`. Inert while
    /// continuous (stored for a
    /// later [`Self::paged`]`(true)` — the continuous layout never scales).
    ///
    /// The factor is a reactive [`Signal`] shared with the
    /// handle; this builder writes it once at construction with EXACTLY the
    /// sanitization [`RichDocAreaHandle::set_page_zoom`] applies live. Reactive
    /// re-zoom after mount goes through the handle.
    pub fn page_zoom(self, zoom: f32) -> Self {
        let z = if zoom.is_finite() && zoom > 0.0 {
            zoom.clamp(PAGE_ZOOM_MIN, PAGE_ZOOM_MAX)
        } else {
            PAGE_ZOOM_DEFAULT
        };
        self.zoom.set(z);
        self
    }

    /// Vertical gap (points) between pages in the PAGED view
    /// (default `24.0`). A non-finite / negative value is
    /// rejected back to the default. Inert while continuous (stored for a later
    /// [`Self::paged`]`(true)`).
    pub fn page_gap(self, gap: f32) -> Self {
        let gap = if gap.is_finite() && gap >= 0.0 {
            gap
        } else {
            PAGE_GAP_DEFAULT
        };
        self.presentation
            .set(self.presentation.get().with_page_gap(gap));
        self
    }

    /// Style the viewport surface behind the pages. Its paint frame
    /// stays fixed while the document scrolls.
    pub fn workspace_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.workspace_surface = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// Style the paper fill, border, radius and shadow. All-unset overrides
    /// preserve the theme's paper decoration; document margins and columns
    /// remain described by PageSetup.
    pub fn page_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.page_surface = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// **Register a piece of app chrome** (repeatable): a
    /// [`DocChromeLayer`] painted once per visible block fragment where its
    /// `rect` answers, clipped to that rect, in registration order within its
    /// band ([`DocChromeLayer::z`], read now), and offered a left press inside
    /// that rect in the REVERSE paint order — before the built-in chrome — the
    /// first `begin == true` claiming the gesture. Two layers never need the
    /// app to order their presses: the one painted on top is asked first.
    pub fn chrome_layer(mut self, layer: impl DocChromeLayer + 'static) -> Self {
        let z = layer.z();
        self.chrome_layers.push(ChromeEntry {
            z,
            layer: Rc::new(layer),
        });
        self
    }

    /// Set the whole paged-view [`PresentationSettings`]
    /// struct — the display-flag HOME. Prefer the individual convenience
    /// builders (e.g. [`Self::show_page_numbers`]) for a single flag; this
    /// setter is for seeding several flags at once / round-tripping a stored
    /// config.
    pub fn presentation_settings(mut self, settings: PresentationSettings) -> Self {
        self.presentation_settings = settings;
        self
    }

    /// Toggle the DEFAULT page-number renderer — a 1-based
    /// numeral centered in the bottom margin, theme secondary ink, painted after
    /// each page's content + overlay. Default `false`. Convenience over
    /// [`Self::presentation_settings`] for the single [`PresentationSettings::show_page_numbers`]
    /// flag. Paged mode only. An app wanting a custom placement leaves this off
    /// and paints through a [`ChromeAnchor::Page`] chrome layer.
    pub fn show_page_numbers(mut self, show: bool) -> Self {
        self.presentation_settings.show_page_numbers = show;
        self
    }

    /// Pin an EXPLICIT, STATIC locale for the page numerals (
    /// NumberField's rule): it wins over the format locale and does not track
    /// it. Without it the numerals follow the app's format locale live (ar-EG
    /// pages are numbered ١, ٢, ٣).
    pub fn locale(mut self, locale: crate::Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    /// Inject a SHARED [`ScrollController`] as this editor's
    /// scroll SSOT (replacing the owned default). Co-ownership is the point:
    /// a thumbnail sidebar or an external scrollbar keeps its own clone of the
    /// same controller and drives / observes the SAME `offset` /
    /// `content_size` / `viewport_size` cells the widget commits at paint. The
    /// widget still owns the size commits (equality-guarded) and the
    /// self-healing clamp; the caller's clone should only READ, `scroll_*`, or
    /// `ensure_visible`. Call BEFORE moving the widget into the tree.
    pub fn scroll(mut self, controller: ScrollController) -> Self {
        self.controller = controller;
        self
    }

    /// The editor's [`ScrollController`] — the scroll-position
    /// SSOT. Clone it (`area.controller().clone()`) to co-own the same
    /// `offset` / `content_size` / `viewport_size` cells for an external
    /// scrollbar or a scroll-to-page control; the clone stays valid for as
    /// long as it is held. Reading `offset` is always safe; write only through
    /// its `scroll_*` / `ensure_visible` methods (never reassign a field).
    pub fn controller(&self) -> &ScrollController {
        &self.controller
    }

    // CARD A9 — `.font_size(..)` is the `Styled` trait builder over the one
    // style storage; the declared size is mirrored into the dedicated
    // handle-shared source ([`Self::content_font_size`]). Same name, widened
    // `impl Into<MaybeSignal<f32>>` signature — no inherent shadow.

    /// Spell-check opt-out (sibling of `RichTextArea::spellcheck`).
    /// Default `true`. `false` gates BOTH the squiggle pass (no worker, no
    /// `check_word`) AND the right-click correction rows — ONE flag, held by
    /// the pass runner, so the two can never disagree. FEATURE-FREE: the
    /// builder always exists, with or without `--features spellcheck`.
    pub fn spellcheck(self, spellcheck: impl Into<crate::SpellcheckConfig>) -> Self {
        crate::editor::spell::configure(self, spellcheck)
    }

    /// Auto-list input-rule opt-out. Default `true`: typing a list
    /// trigger prefix then a space at the start of a plain paragraph (`- `,
    /// `* `, `• ` → bullet; `1. ` / `a. ` / `A. ` / `i. ` → numbered with the
    /// matching glyph) converts the paragraph into that list and swallows the
    /// prefix — how a writer starts a list without leaving the keyboard
    /// (every mainstream editor's input rule). `false` disables the rule; the explicit list
    /// commands (`list.bullet` / `list.numbered`, ⌘⇧8 / ⌘⇧7) are unaffected.
    pub fn auto_list(mut self, auto_list: bool) -> Self {
        self.auto_list = auto_list;
        self
    }

    /// **The selected-block OUTLINE part** — style the frame drawn around a
    /// selected atomic block (an embed, a rule, a table) and around a
    /// select-as-unit inline object, with the shared [`HairlineStyle`] kind.
    /// Unset fields keep the stock look:
    ///
    /// * `color` — the theme-derived `block_outline` (it tracks the theme's
    ///   `primary` role); the resize handle of a resizable embed shares it;
    /// * `thickness` — the outline's width, default `2.0`. The outline sits
    ///   just outside the framed box (a `thickness / 2` gap);
    /// * `inset` — trims each of the outline's four edge runs at both ends, so
    ///   at `inset > 0` the CORNERS OPEN (a corner-bracket frame); `0.0` (the
    ///   default) is a closed box.
    ///
    /// ```ignore
    /// use openapp::{rich_doc_area, Color, HairlineStyle};
    ///
    /// // Frame selected blocks in a fixed blue, ignoring `primary`.
    /// let editor = rich_doc_area()
    ///     .block_outline_style(HairlineStyle::new().color(Color::rgb(0x1E, 0x6F, 0xD9)));
    /// ```
    ///
    /// A per-field bound `Signal` restyles reactively: `color` re-prepares the
    /// layout scope (it is applied in [`Widget::prepare_geometry`]) and
    /// repaints; `thickness` / `inset` repaint.
    pub fn block_outline_style(mut self, style: HairlineStyle) -> Self {
        self.block_outline_style = style;
        self
    }

    /// **The table grid-line part** — style every table's grid lines (the
    /// outer frame and the shared row / column boundaries) with the shared
    /// [`HairlineStyle`] kind. Unset fields keep the stock look:
    ///
    /// * `color` — the theme's rule colour, `openapp::defaults::rule(theme)`
    ///   (the horizontal-rule ink);
    /// * `thickness` — the grid line's width, default `1.0`. It is ONE width:
    ///   the doc layout reserves it as the stride of every row boundary
    ///   ([`openapp_text::DocLayoutIndex::set_table_rule_width`]), so the
    ///   painted line, the row stack, the page carve and the click hit-test
    ///   move together;
    /// * `inset` — not read: the grid's lines meet at the corners.
    ///
    /// A per-field bound `Signal` re-prepares the layout (both fields are
    /// resolved in [`Widget::prepare_geometry`]) and repaints.
    pub fn table_rule_style(mut self, style: HairlineStyle) -> Self {
        self.table_rule_style = style;
        self
    }

    /// **The editor-ink part** — the caret, the selection band and the current
    /// find-match band, each a colour that may name a theme role. Unset fields
    /// keep the theme-derived inks (the caret in the text colour, the
    /// selection and find bands in the theme's selection and find inks). A
    /// field bound to a `Signal` re-prepares and repaints when it changes.
    pub fn ink_style(mut self, style: EditorInkStyle) -> Self {
        self.ink_style = style;
        self
    }

    /// **The horizontal-rule part** — style every rule block with the shared
    /// [`HairlineStyle`] kind. Unset fields keep the stock look:
    ///
    /// * `color` — the theme's rule colour, `openapp::defaults::rule(theme)`;
    /// * `thickness` — `1.5`, the bar centred in the rule's line box (a
    ///   thicker bar is clamped to that box);
    /// * `inset` — trims the bar at both ends, default `0.0`.
    ///
    /// A field bound to a `Signal` repaints when it changes.
    pub fn rule_style(mut self, style: HairlineStyle) -> Self {
        self.paint_parts.rule = style;
        self
    }

    /// **The embed-placeholder part** — the box an embed or inline object
    /// with no installed renderer paints, with the shared [`FillStyle`] kind:
    /// `background` (default: the theme's neutral fill), `border`,
    /// `corner_radius` and `shadow` (default: none). A field bound to a
    /// `Signal` repaints when it changes.
    pub fn embed_placeholder_style(mut self, style: FillStyle) -> Self {
        self.paint_parts.embed_placeholder = style.into();
        self
    }

    /// Resolve the [`Self::block_outline_style`] part for THIS paint over the
    /// cached theme bundle (whose `block_outline` already carries the part's
    /// `color`). SUBSCRIBING reads, so a bound `thickness` / `inset` repaints.
    pub(super) fn block_outline(&self, th: &openapp_style::RichDocAreaTheme) -> BlockOutline {
        BlockOutline {
            color: th.block_outline,
            thickness: self.block_outline_style.resolve_thickness(OUTLINE_W),
            inset: self.block_outline_style.resolve_inset(0.0),
        }
    }

    /// **Attach a hover classification reporter** (the document
    /// tier's [`crate::Container::with_hover_reporter`] sibling).
    ///
    /// While the pointer moves over the widget, the reporter's
    /// [`DocHoverReporter::target`] tracks what it is over — block index +
    /// stable id + kind, table cell, inline object, and the affordance
    /// classifications (table-boundary / block-edge proximity, the embed
    /// resize handle) plus the pointer position. It publishes whenever that
    /// whole value changes, so a real move inside one cell publishes the
    /// fresh position, while re-delivering the identical point publishes
    /// nothing (see [`DocHoverReporter`]). Reads compose the
    /// node's runtime `pseudo::HOVER` bit, so leaving the document (or
    /// moving onto its context menu) reads as `None` immediately. A live
    /// table cell edit keeps classifying and publishing pointer moves.
    pub fn with_hover_reporter(mut self, reporter: DocHoverReporter) -> Self {
        self.hover_reporter = Some(reporter);
        self
    }

    /// Install the untyped FALLBACK embed renderer — the one consulted
    /// for any [`openapp_text::DocBlock::Embed`] payload whose concrete
    /// type has no [`Self::embed_renderer_for`] registration. Last-wins.
    /// Pair it with `embed_renderer_for` to route specific payload types
    /// to dedicated renderers and everything else here; used alone it is
    /// the single-renderer install every embed goes through (its
    /// pre-registry semantics, unchanged).
    ///
    /// This slot takes the OBJECT-SAFE [`DocEmbedRenderer`] — payloads
    /// arrive as `&dyn Any` and the renderer downcasts, because a catch-all
    /// serves payloads of every type. A renderer that serves exactly ONE
    /// payload type belongs in [`Self::embed_renderer_for`], which binds the
    /// type for it.
    pub fn embed_renderer(self, renderer: impl DocEmbedRenderer) -> Self {
        self.embeds.borrow_mut().set_fallback(renderer);
        self
    }

    /// Register `renderer` for the CONCRETE embed payload type `P` — the
    /// TYPED slot of the embed registry. One document can host several
    /// embed kinds (images AND display equations AND future callouts),
    /// each drawn by its own renderer; call this once per payload type.
    /// Dispatch is by the block payload's `(&dyn Any).type_id()`: a
    /// payload of type `P` routes here, an unregistered type falls to the
    /// [`Self::embed_renderer`] fallback (or, with none, the placeholder
    /// path). A second registration for the SAME `P` replaces the first
    /// (last-wins). See [`EmbedRendererRegistry`].
    ///
    /// `renderer` is a [`TypedDocEmbedRenderer<P>`]: its hooks receive
    /// `&P`, so the dispatch key and the type the renderer actually renders
    /// are the same `P` by construction. Registering a renderer under a
    /// foreign key does not compile — it cannot reach the old failure mode
    /// where the payload routed here, the renderer's own downcast missed,
    /// and the embed silently drew the placeholder. `P` is inferred from the
    /// renderer when it implements the trait for exactly one payload type,
    /// so the turbofish is optional (and checked when written).
    pub fn embed_renderer_for<P: 'static>(self, renderer: impl TypedDocEmbedRenderer<P>) -> Self {
        self.embeds.borrow_mut().insert::<P>(renderer);
        self
    }

    /// Install the app renderer for INLINE objects —
    /// the `U+FFFC` run content a paragraph carries (equations, inline
    /// images, chips). The renderer measures each object (so the shaped
    /// line reserves its box) and paints it into that reserved rect ON
    /// TOP of the glyphs. Without one, objects reserve a fallback box and
    /// paint a placeholder frame. See [`DocObjectRenderer`].
    pub fn object_renderer(self, renderer: impl DocObjectRenderer) -> Self {
        *self.object_renderer.borrow_mut() = Some(Rc::new(renderer));
        self
    }

    /// Test/diagnostic probe: receives the count of blocks the paint
    /// walk actually painted each frame (the damage-culling
    /// observable; CodeArea's `debug_painted_lines` mirror).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn debug_painted_blocks(mut self, probe: Signal<usize>) -> Self {
        self.painted_probe = Some(probe);
        self
    }

    /// A handle sharing this widget's model, live base font and layout state.
    /// It may be minted before or after font builders; both keep the same source.
    pub fn handle(&self) -> RichDocAreaHandle {
        // Mirror a declared base font into the shared source first.
        let _ = self.content_font_size();
        RichDocAreaHandle {
            explicit_reveal: Rc::clone(&self.explicit_reveal),
            document_view: Rc::clone(&self.document_view),
            editor_repaint: Rc::clone(&self.editor_repaint),
            edit_gate: Rc::clone(&self.edit_gate),
            caret_content_geometry: self.caret_content_geometry.clone(),
            caret_width: Rc::clone(&self.caret_width),
            last_selection_local: Rc::clone(&self.last_selection_local),
            preedit: self.preedit.clone(),
            preedit_cache: Rc::clone(&self.preedit_cache),
            model: self.model.clone(),
            version: self.version.clone(),
            caret: self.caret.clone(),
            caret_at: self.caret_at.clone(),
            anchor: self.anchor.clone(),
            selected_block: self.selected_block.clone(),
            history: Rc::clone(&self.history),
            font_size: self.font_size.clone(),
            pending_format: Rc::clone(&self.pending_format),
            object_renderer: Rc::clone(&self.object_renderer),
            session: Rc::clone(&self.session),
            gesture: Rc::clone(&self.gesture),
            table_occurrence: Rc::clone(&self.table_occurrence),
            cell_selection: self.cell_selection.clone(),
            active_cell: self.active_cell.clone(),
            active_cell_id: self.active_cell_id.clone(),
            // Card K1 — share the paged/view-query ingredients (the SAME cells).
            index: Rc::clone(&self.index),
            page_layout: Rc::clone(&self.page_layout),
            paged_geom_cache: Rc::clone(&self.paged_geom_cache),
            layout_bounds: Rc::clone(&self.layout_bounds),
            theme_cache: Rc::clone(&self.theme_cache),
            presentation: Rc::clone(&self.presentation),
            zoom: self.zoom.clone(),
            embeds: Rc::clone(&self.embeds),
            controller: self.controller.clone(),
            spell: Rc::clone(&self.spell),
            widget_id_cell: self.widget_id_cell.read_only(),
            mounted: Rc::clone(&self.mounted),
        }
    }
}
