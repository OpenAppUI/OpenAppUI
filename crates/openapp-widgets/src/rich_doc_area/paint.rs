// Existing RichDocArea paint implementation.
use super::*;

use super::content::{
    paint_fragment_content, paint_paged_fragment_content, paragraph_fragment_clip, ContentFrame,
    ContentPaintInputs, ContentRenderers, ContentResources, FragmentPaint, PagedFragmentPaint,
};

/// A frame borrows the SAME admitted native value; snapshots never retain it.
pub(super) struct CellPreeditPaint {
    pub(super) block: usize,
    pub(super) addr: CellAddr,
    pub(super) prepared: Option<Rc<super::preedit_cache::PreparedPreeditParagraph>>,
}
#[derive(Clone, Copy)]
pub(super) struct CellPreeditInput<'a> {
    pub(super) addr: CellAddr,
    pub(super) prepared: Option<&'a super::preedit_cache::PreparedPreeditParagraph>,
}
impl CellPreeditPaint {
    pub(super) fn for_block(&self, block: usize) -> Option<CellPreeditInput<'_>> {
        (self.block == block).then_some(CellPreeditInput {
            addr: self.addr,
            prepared: self.prepared.as_deref(),
        })
    }
}

type RegionPreeditPaint = (
    openapp_text::RegionId,
    BlockId,
    openapp_text::RegionOccurrenceHint,
    Rc<super::preedit_cache::PreparedPreeditParagraph>,
    core::ops::Range<usize>,
);
impl RichDocArea {
    fn region_preedit_paint(
        &self,
        read: &super::preedit_cache::PreeditPublication,
    ) -> Option<RegionPreeditPaint> {
        let super::preedit_cache::PreeditPublication::Accepted { prepared, .. } = read else {
            return None;
        };
        let super::preedit_cache::PreparedPreeditScope::Region(scope) = &prepared.scope else {
            return None;
        };
        let state = self.session.edit_state();
        let openapp_text::DocAddress::Region { region, block, .. } = state.selection.caret else {
            return None;
        };
        if scope.source != region || scope.paragraph != block {
            return None;
        }
        Some((
            scope.source,
            scope.paragraph,
            scope.occurrence,
            Rc::clone(prepared),
            prepared.byte_map.marked_range(),
        ))
    }

    /// The document (continuous or paged), inside the scrolled scope of
    /// [`Renderable::paint`].
    pub(super) fn paint_document(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect<Committed>,
        th: &openapp_style::RichDocAreaTheme,
        scroll_y: f32,
    ) {
        // Document background. In PAGED mode the workspace fill is owned by
        // `paint_paged` through the viewport-fixed workspace surface part, so it is skipped here and painted there.
        if !self.presentation.get().is_paged() {
            ctx.painter.fill_rect(bounds, &Paint::Solid(th.background));
        }

        let renderers = ContentRenderers::new(
            self.embeds.borrow().clone(),
            self.object_renderer.borrow().clone(),
        );

        // ══ Card A3 — PAGED presentation ══
        // A wholly separate walk (page cards → columns → fragments); the
        // continuous walk below is byte-for-byte the pre-A3 path.
        if self.presentation.get().is_paged() {
            let current = self
                .handle()
                .current_preedit_read(self.preedit_wrap_width(bounds.size.width));
            self.paint_paged(ctx, bounds, th, scroll_y, &renderers, &current);
            return;
        }

        self.paint_addressed_find(ctx, th.find_highlight);

        // Live composition: temp-shape the caret block once per frame.
        let wrap = self.query_core().wrap_width(bounds.size.width);
        let caret_now = {
            let m = self.model.borrow_untracked();
            m.clamp(self.session.body_caret().at)
        };
        let current = self
            .handle()
            .current_preedit_read(self.preedit_wrap_width(bounds.size.width));
        let pre_shape = match &current {
            super::preedit_cache::PreeditPublication::Accepted { prepared, caret }
                if matches!(
                    prepared.scope,
                    super::preedit_cache::PreparedPreeditScope::Body
                ) =>
            {
                Some((Rc::clone(&prepared.shaped), *caret))
            }
            _ => None,
        };
        let cell_preedit = self.cell_preedit_paint(&current);
        let selection = {
            let sel = self.selection();
            // Clamp against the CURRENT model so a stale signal pair can
            // never index past a shrunken document.
            let m = self.model.borrow_untracked();
            sel.map(|(a, b)| m.selection_range(a, b))
        };
        // CURRENT ⌘F match band (findable seam) — same stale-pair clamp.
        let find_band = None;
        // CURRENT ⌘F match band when it lands inside a table cell (Phase 7.7
        // GR5, p7-7-28) — resolved to the cell rect in the Table paint branch.
        let find_cell_band = None;
        // p6-08: squiggle spans (flat offsets) + per-block flat starts.
        // Subscribing `get()`: a landed pass repaints through the Signal.
        let squiggles = self.spell.spans();
        let squiggle_starts: Vec<usize> = if squiggles.is_empty() {
            Vec::new()
        } else {
            let m = self.model.borrow_untracked();
            let mut starts = Vec::with_capacity(m.block_count());
            let mut off = 0usize;
            for b in 0..m.block_count() {
                if b > 0 {
                    off += 1; // the \n join
                }
                starts.push(off);
                off += m.block_flat_text_len(b);
            }
            starts
        };
        // The ERROR red as a thin GRAPHIC on the document background.
        let squiggle_color = openapp_style::defaults::error_graphic(ctx.app_theme(), th.background);
        // Peeked (validated) — select/deselect repaint via block bands.
        let selected_block = self.selected_atomic();
        // The resolved block-outline PART (subscribing: a bound thickness /
        // inset repaints), shared by the block frame and the select-as-unit
        // object frame below.
        let outline = self.block_outline(th);
        let index = self.index.borrow();
        // Field glyphs come from the SAME accepted preparation as the native
        // placeholder slots. Painting never resolves labels or prepares pages.
        let fields = match &current {
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                prepared.resources.fields.clone()
            }
            super::preedit_cache::PreeditPublication::Committed => index.prepared_fields(),
            super::preedit_cache::PreeditPublication::Unavailable => None,
        };
        // The frame's coordinate seam — built with the SETTLED `scroll_y`
        // (post-clamp `min`), not the peeked signal, so paint and its damage
        // culling agree with the clip.
        let tx = DocViewTransform::<Committed>::new(bounds, scroll_y);
        // The content-space origin in window coords — the list-marker gutter's
        // x anchor (block text origins come off the seam per block below).
        let origin_x = tx.content_to_window(Point::new(0.0, 0.0)).x;
        let visible = tx.visible_blocks(&index, bounds.size.height);
        // The borrowed preview can paint below its committed entry.
        let composition_extent = pre_shape
            .as_ref()
            .and_then(|(shape, _)| {
                index.entries().get(caret_now.block).map(|entry| {
                    (
                        caret_now.block,
                        (entry.y + entry.height).max(entry.y + shape.height()),
                    )
                })
            })
            .or_else(|| {
                cell_preedit.as_ref().and_then(|preview| {
                    let prepared = preview.prepared.as_ref()?;
                    let super::preedit_cache::PreparedPreeditScope::Cell(current) = &prepared.scope
                    else {
                        return None;
                    };
                    let entry = index.entries().get(preview.block)?;
                    let BlockLayoutKind::Table(rows) = &entry.kind else {
                        return None;
                    };
                    let row = rows.get(preview.addr.row as usize)?;
                    let last = current.cell.paras.last()?;
                    let bottom = entry.y
                        + row.top
                        + current.cell.content_insets().top
                        + last.y
                        + last.shaped.height();
                    Some((preview.block, (entry.y + entry.height).max(bottom)))
                })
            });
        // Paint-walk damage culling (the CodeArea `painted` range's
        // block-tier mirror): the band this frame repaints and shows, through
        // THE door (`PaintCtx::repaint_rect`, w5-73) — in the SAME space as
        // `bounds`, which `tx` maps from (the raw window-space damage rect
        // against content-space bounds culled every block under a scrolled
        // parent). Blocks outside it are neither shaped (cache-hashed) nor
        // issued to Skia. ±8px overscan covers the selection outline's
        // out-of-row overhang. The bounds→content inverse map is the seam's.
        let damage_band = {
            let d = ctx.repaint_rect(bounds);
            let top = tx.content_y_at_window_y(d.origin.y) - 8.0;
            let bot = tx.content_y_at_window_y(d.origin.y + d.size.height) + 8.0;
            Some((top, bot))
        };
        // ── Card K8 (Chip B2) — per-block UNDERLAY pass (continuous): UNDER the
        // block content AND the per-block selection chrome (both painted by the
        // walk below), widget-local frame, viewport-clipped, using the SAME
        // `visible` range + damage cull + fragment rect as the overlay pass (the
        // ONE fragment-rect SSOT), so underlay and overlay observe IDENTICAL
        // ctxs. Runs before the walk so its ink lands beneath the glyphs / bands
        // / outline; the overlay pass (after the walk) lands above them.
        if self.chrome_paints(ChromeZ::Underlay) {
            let frame = ChromeFrame::Continuous {
                tx: &tx,
                visible: visible.clone(),
                wrap,
                viewport_h: bounds.size.height,
                cull: damage_band,
            };
            let ctxs = Self::chrome_ctxs(&index, self.model.revision(), frame);
            self.with_callback_local(ctx, |painter| {
                painter.clip_rect(Rect {
                    origin: Point::new(0.0, 0.0),
                    size: bounds.size,
                });
                self.paint_chrome_band(painter, ChromeZ::Underlay, &ctxs);
            });
        }

        #[cfg(any(test, feature = "__test-support"))]
        let mut painted_blocks = 0usize;
        let extra_before = composition_extent
            .filter(|(block, _)| *block < visible.start)
            .map(|(block, _)| (block, &index.entries()[block]));
        let extra_after = composition_extent
            .filter(|(block, _)| *block >= visible.end)
            .map(|(block, _)| (block, &index.entries()[block]));
        let committed_visible = index.entries()[visible.clone()]
            .iter()
            .enumerate()
            .map(|(i, entry)| (visible.start + i, entry));
        for (block, entry) in extra_before
            .into_iter()
            .chain(committed_visible)
            .chain(extra_after)
        {
            if let Some((top, bot)) = damage_band {
                let bottom = composition_extent
                    .filter(|(owner, _)| *owner == block)
                    .map_or(entry.y + entry.height, |(_, bottom)| bottom);
                if bottom < top || entry.y > bot {
                    continue;
                }
            }
            #[cfg(any(test, feature = "__test-support"))]
            {
                painted_blocks += 1;
            }
            let block_origin = tx.entry_window_origin(entry);
            let cell_selection =
                (self.session.editing_table() == Some(block)).then(|| self.cell_selection.get());
            let mut resources =
                ContentResources::from_model(&self.model.borrow_untracked(), block, entry);
            if let Some(prepared) = cell_preedit
                .as_ref()
                .and_then(|preview| preview.for_block(block))
                .and_then(|preview| preview.prepared)
            {
                if let super::preedit_cache::PreparedPreeditScope::Cell(current) = &prepared.scope {
                    resources.current_cell_bytes(current);
                }
            }
            let body_preedit = match &current {
                super::preedit_cache::PreeditPublication::Accepted { prepared, .. }
                    if block == caret_now.block
                        && matches!(
                            prepared.scope,
                            super::preedit_cache::PreparedPreeditScope::Body
                        ) =>
                {
                    Some(prepared.as_ref())
                }
                _ => None,
            };
            if let Some(prepared) = body_preedit {
                resources.current_objects(&prepared.objects);
            }
            let inputs = ContentPaintInputs {
                theme: th,
                parts: Some(&self.paint_parts),
                renderers: &renderers,
                resources: &resources,
                selection,
                selected_block,
                outline: Some(outline),
                in_cell_edit: self.in_cell_edit_paint(block),
                cell_selection: cell_selection.as_ref(),
                cell_preedit: cell_preedit.as_ref().and_then(|p| p.for_block(block)),
                find_cell_band,
                direction: index.window_direction(),
                fields: fields.as_ref(),
                physical_page: None,
                region_role: None,
                field_column: None,
                preedit_map: body_preedit.map(|prepared| prepared.byte_map),
            };
            let frame = ContentFrame {
                entry,
                source: super::content::ContentSource::Body(block),
                origin: block_origin,
                width: wrap,
                height: entry.height,
                show_break_markers: true,
            };
            let preedit = pre_shape.as_ref().and_then(|(tmp, _)| {
                body_preedit.map(|prepared| (tmp.as_ref(), prepared.byte_map.marked_range()))
            });
            paint_fragment_content(
                ctx,
                FragmentPaint {
                    frame,
                    clip: None,
                    table_slice: None,
                    first_fragment: true,
                    native_lines: None,
                    marker_x: super::content::paragraph_marker_x(origin_x, entry.marker_origin_x()),
                    preedit,
                    paragraph_selection: None,
                    find_band,
                    squiggles: &squiggles,
                    block_flat_start: squiggle_starts.get(block).copied().unwrap_or(0),
                    spelling_color: Some(squiggle_color),
                    paint_objects: true,
                },
                &inputs,
            );
        }
        drop(index);
        #[cfg(any(test, feature = "__test-support"))]
        if let Some(probe) = &self.painted_probe {
            if probe.peek() != painted_blocks {
                probe.set(painted_blocks);
            }
        }

        // ── Card B3 — per-block OVERLAY pass (continuous): above ALL content,
        // widget-local frame, viewport-clipped, using the SAME `visible` range +
        // damage cull as the content walk (so a culled block never fires it).
        // Each block is one fragment (page `None`); the local rect is the
        // block's content band mapped through the scroll offset — the exact
        // inverse of `block_rects`' content rect (`content = local + scroll_y`).
        if self.chrome_paints(ChromeZ::Overlay) {
            let index = self.index.borrow();
            let frame = ChromeFrame::Continuous {
                tx: &tx,
                visible: visible.clone(),
                wrap,
                viewport_h: bounds.size.height,
                cull: damage_band,
            };
            let ctxs = Self::chrome_ctxs(&index, self.model.revision(), frame);
            self.with_callback_local(ctx, |painter| {
                painter.clip_rect(Rect {
                    origin: Point::new(0.0, 0.0),
                    size: bounds.size,
                });
                self.paint_chrome_band(painter, ChromeZ::Overlay, &ctxs);
            });
        }

        // w6-04a2b (G2) — the one caret rule: painted iff focused.
        let focused = crate::pseudo_state_paint::read_pseudo_state(ctx).focused();
        if crate::editor::caret::paints_caret(
            focused,
            self.caret_visible.peek(),
            self.session.has_selection(),
        ) {
            self.paint_current_caret(ctx, bounds, th.caret);
        }
    }
}

impl RichDocArea {
    // Bound-but-unpublished geometry remains a hard error. Only a genuinely
    // unbound inline engine may use its parent's active detached allocation.
    fn with_callback_local<R>(
        &self,
        ctx: &mut PaintCtx<'_>,
        draw: impl FnOnce(&mut openapp_paint::LocalPaintScope<'_>) -> R,
    ) -> R {
        if self.layout_bounds.is_bound() {
            ctx.with_local(&self.layout_bounds, draw)
        } else {
            ctx.with_detached_local(draw)
        }
    }

    fn with_callback_local_ctx<R>(
        &self,
        ctx: &mut PaintCtx<'_>,
        draw: impl FnOnce(&mut openapp_widget::LocalPaintCtx<'_, '_>) -> R,
    ) -> R {
        if self.layout_bounds.is_bound() {
            ctx.with_local_ctx(&self.layout_bounds, draw)
        } else {
            ctx.with_detached_local_ctx(draw)
        }
    }

    fn callback_local_point(&self, ctx: &PaintCtx<'_>, point: Point<Committed>) -> Point<Local> {
        if self.layout_bounds.is_bound() {
            self.layout_bounds.to_local(point)
        } else {
            ctx.detached_frame()
                .expect("unbound RichDocArea requires scoped detached paint")
                .to_local(point)
        }
    }

    /// **The PAGED paint walk.** Pages stacked vertically,
    /// each `page_width × page_height`, separated by `page_gap`, centered when
    /// the viewport is wider than a page (else left-aligned at [`PAD`]).
    ///
    /// Paint order per frame:
    /// 1. WORKSPACE — the viewport-fixed styled surface behind the pages.
    /// 2. per visible page:
    ///    a. PAPER — the shared surface part paints the resolved paper shadow,
    ///       rounded fill and border, preserving the theme defaults.
    ///    b. CONTENT — `save + clip` to the page, each fragment painted inside.
    ///    c. OVERLAY — page then fragment layers, above the content,
    ///       clipped to the page.
    ///    d. PAGE NUMBER — the default renderer when
    ///       [`PresentationSettings::show_page_numbers`].
    ///
    /// Off-screen pages are culled before any layer paints; only visible
    /// paper pages construct Page and Fragment paint anchors. `PageBreak` / `ColumnBreak` rows
    /// produce NO fragment (they ARE the page/column edge) so they paint nothing
    /// and consume no height — the exact P2-consume semantics.
    fn paint_paged(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect<Committed>,
        th: &openapp_style::RichDocAreaTheme,
        _scroll_y: f32,
        renderers: &ContentRenderers,
        current_read: &super::preedit_cache::PreeditPublication,
    ) {
        // Fresh preview shaping can resync committed resource geometry. Do
        // that before taking a page receipt or an immutable index borrow.
        let current = current_read;
        let cell_preedit = self.cell_preedit_paint(current);
        let geom = match current {
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                let Some(DocViewTransform::Paged(view)) =
                    self.query_core().view_tx_for_preedit(bounds, prepared)
                else {
                    return;
                };
                view.geometry
            }
            super::preedit_cache::PreeditPublication::Unavailable => return,
            super::preedit_cache::PreeditPublication::Committed => {
                self.build_paged_geometry(bounds, self.presentation.get().page_gap())
            }
        };
        let regional_preedit = self.region_preedit_paint(current_read);
        let regional_selection = {
            let state = self.session.edit_state();
            match (state.selection.caret, state.region_occurrence) {
                (openapp_text::DocAddress::Region { region, .. }, Some(hint)) => {
                    let model = self.model.borrow_untracked();
                    super::region_source::RegionText::new(&model, region)
                        .and_then(|view| view.selection_ranges(state.selection))
                        .map(|ranges| {
                            (
                                region,
                                hint,
                                ranges
                                    .into_iter()
                                    .collect::<std::collections::HashMap<_, _>>(),
                            )
                        })
                }
                _ => None,
            }
        };
        let repaint = ctx.repaint_rect(bounds);
        // Zoom chip: `geom` (and its echoed `setup`) are natively POST-zoom —
        // cards, columns, clips, hook rects, and extents below need no factor.
        // `z` marks the TEXT-space boundary: glyph fragments paint under a
        // scaled canvas, and shaping reads the UNSCALED model setup.
        let z = geom.zoom;
        // ── (1) WORKSPACE — behind the cards, viewport-fixed (Card A5) ──
        self.workspace_surface.paint(
            ctx,
            bounds,
            openapp_style::Style::default()
                .with_background(th.background)
                .with_corner_radius(0.0),
        );
        let page_radius = self
            .page_radius
            .get()
            .expect("paged paint requires prepared paper radius");

        let index = self.index.borrow();
        // Field glyphs come from the SAME accepted preparation as the native
        // placeholder slots. Painting never resolves labels or prepares pages.
        let fields = match current {
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                prepared.resources.fields.clone()
            }
            super::preedit_cache::PreeditPublication::Committed => index.prepared_fields(),
            super::preedit_cache::PreeditPublication::Unavailable => None,
        };
        // Selection / find bands, clamped against the LIVE model (mirror of the
        // continuous path's stale-pair guard).
        let selection = {
            let sel = self.selection();
            let m = self.model.borrow_untracked();
            sel.map(|(a, b)| m.selection_range(a, b))
        };
        let find_band = None;
        let selected_block = self.selected_atomic();
        let caret_now = self
            .model
            .borrow_untracked()
            .clamp(self.session.body_caret().at);
        // **Card B2.** Misspelling squiggles: the flat-offset span set (a
        // TRACKED `get` — a landed spell pass repaints) plus each block's flat
        // byte start, so `paint_paged_slice` can carve block-local ranges and
        // paint the bristles per fragment (clipped to the fragment band, exactly
        // like the selection / find bands). Mirrors the continuous paint walk.
        let squiggles = self.spell.spans();
        let squiggle_starts: Vec<usize> = if squiggles.is_empty() {
            Vec::new()
        } else {
            let m = self.model.borrow_untracked();
            let mut starts = Vec::with_capacity(m.block_count());
            let mut off = 0usize;
            for b in 0..m.block_count() {
                if b > 0 {
                    off += 1; // the \n join between blocks
                }
                starts.push(off);
                off += m.block_flat_text_len(b);
            }
            starts
        };
        let table_occurrence = self.query_core().current_table_presentation(&geom);
        let vtop = geom.scroll_y;
        let vbot = vtop + bounds.size.height;
        // Freeze visible-page occurrence receipts/resources before any app
        // chrome/content callback. No live model/page borrow crosses replay.
        let (region_sources, region_occurrences, current_region_blocks, column_rules, note_content) = {
            let model = self.model.borrow_untracked();
            let layout = self.page_layout.borrow();
            let mut rules = std::collections::HashMap::new();
            let mut sources = std::collections::HashMap::new();
            let mut occurrences = std::collections::HashMap::new();
            let mut current = None;
            let mut note_content = std::collections::HashMap::new();
            for (page, assignment) in layout.pages().iter().enumerate() {
                let projected = if let Some((_, _, hint, prepared, _)) = regional_preedit
                    .as_ref()
                    .filter(|(_, _, hint, _, _)| hint.page == page)
                {
                    let super::preedit_cache::PreparedPreeditScope::Region(scope) = &prepared.scope
                    else {
                        return;
                    };
                    let Some(input) = scope.geometry_input_for_page(assignment, &prepared.shaped)
                    else {
                        return;
                    };
                    let Some(projected) = input.project(assignment, layout.setup()) else {
                        return;
                    };
                    debug_assert_eq!(input.occurrence, *hint);
                    Some(projected)
                } else {
                    None
                };
                let assignment = projected.as_ref().unwrap_or(assignment);
                if !geom.stack.touches(page, vtop, vbot) {
                    continue;
                }
                rules.insert(page, assignment.column_rule_bands());
                let mut notes = Vec::new();
                for (fragment, note) in assignment.notes().iter().enumerate() {
                    let active = regional_preedit.as_ref().filter(|(source, _, hint, _, _)| {
                        *source == note.source().region_id()
                            && hint.page == page
                            && hint.note_fragment() == Some((note.source().id(), fragment))
                    });
                    let blocks = if let Some((_, _, _, prepared, _)) = active {
                        let Some(blocks) =
                            super::content::prepare_note_blocks_current(&model, note, prepared)
                        else {
                            return;
                        };
                        blocks
                    } else {
                        super::content::prepare_region_blocks(
                            &model,
                            note.source().region_id(),
                            note.entries(),
                        )
                    };
                    notes.push((note.clone(), blocks));
                }
                note_content.insert(page, notes);
                let mut selected = Vec::new();
                for role in [
                    openapp_text::PageRegionRole::Header,
                    openapp_text::PageRegionRole::Footer,
                ] {
                    if let Some((region, rect, entries)) = assignment.region_layout(role) {
                        sources
                            .entry((page, role == openapp_text::PageRegionRole::Header, region))
                            .or_insert_with(|| {
                                super::content::prepare_region_blocks(&model, region, entries)
                            });
                        if let Some((source, _, hint, accepted, _)) = regional_preedit.as_ref() {
                            if *source == region
                                && hint.page == page
                                && hint.running_role() == Some(role)
                            {
                                let Some(blocks) = super::content::prepare_region_blocks_current(
                                    &model, region, entries, accepted,
                                ) else {
                                    return;
                                };
                                current = Some((region, *hint, blocks));
                            }
                        }
                        selected.push((region, role, rect));
                    }
                }
                if !selected.is_empty() {
                    occurrences.insert(page, selected);
                }
            }
            (sources, occurrences, current, rules, note_content)
        };
        // **Card B3.** Per-block fragment identities in document order (page
        // ascending, then the column-major push order — the same order
        // `fragments_of` / `block_rects` yield), so the block-overlay hook can
        // report each fragment's TRUE ordinal + count even when an earlier
        // fragment sits on a CULLED page. Built once (only when the hook is set).
        let block_frags: std::collections::HashMap<usize, Vec<(usize, u32, usize)>> =
            if self.chrome_paints(ChromeZ::Overlay) || self.chrome_paints(ChromeZ::Underlay) {
                paged_fragment_ordinals(&geom)
            } else {
                std::collections::HashMap::new()
            };
        #[cfg(any(test, feature = "__test-support"))]
        let mut painted = 0usize;
        for (p, page) in geom.pages.iter().enumerate() {
            let true_setup = self.page_layout.borrow().pages()[p].page_setup().clone();
            let setup = page.setup.clone();
            let card_local = Rect::<Local>::new(0.0, 0.0, setup.page_width, setup.page_height);
            if !geom.stack.touches(p, vtop, vbot) {
                continue; // off-screen page culled
            }
            let card_rect = geom.paper_rect(p).expect("iterated prepared page");
            // The shared surface part owns paper fill, shadow and border.
            // The prepared radius also clips every content/chrome pass below.
            let paper_style = openapp_style::Style::default()
                .with_background(th.background)
                .with_corner_radius(page_radius)
                .with_shadow(ctx.app_theme().elevation.page);
            self.page_surface.paint(ctx, card_rect, paper_style);

            // ── (2a′) BLOCK UNDERLAY — per visible fragment, UNDER the page's
            // content AND its per-block selection chrome (both painted by (2b)'s
            // `paint_paged_slice`), card-clipped, card-local frame (Card K8). The
            // fragment rect + ordinal/count are the IDENTICAL SSOT the (2b′)
            // overlay pass reads (`fragment_local_rect` + `block_frags`), so
            // underlay and overlay observe the same ctx; runs before the content
            // so its ink lands beneath the glyphs / bands / outline. ──
            if self.chrome_paints(ChromeZ::Underlay) {
                let ctxs = Self::chrome_ctxs(
                    &index,
                    self.model.revision(),
                    ChromeFrame::Paged {
                        geom: &geom,
                        page: p,
                        frags: &block_frags,
                    },
                );
                let origin = self.callback_local_point(ctx, card_rect.origin);
                self.with_callback_local(ctx, |painter| {
                    painter.translate(origin.x, origin.y);
                    painter.clip_rrect(card_local, page_radius);
                    self.paint_chrome_band(painter, ChromeZ::Underlay, &ctxs);
                });
            }

            // ── (2b) CONTENT — clipped to the card (window frame, A3) ──
            // Content and both layer bands use the prepared surface radius,
            // so decoration, native clipping and pointer picking agree.
            ctx.painter.save();
            ctx.painter.clip_rrect(card_rect, page_radius);
            self.paint_addressed_find(ctx, th.find_highlight);
            if let Some(rules) = column_rules.get(&p) {
                ctx.painter.save();
                ctx.painter
                    .translate(card_rect.origin.x, card_rect.origin.y);
                ctx.painter.scale(z, z);
                super::content::paint_column_rules(ctx, rules);
                ctx.painter.restore();
            }
            if let Some(notes) = note_content.get(&p) {
                ctx.painter.save();
                ctx.painter
                    .translate(card_rect.origin.x, card_rect.origin.y);
                ctx.painter.scale(z, z);
                for (fragment, (note, blocks)) in notes.iter().enumerate() {
                    super::content::paint_note_marks(ctx, note, th.rule);
                    for (block, window) in blocks.iter().zip(note.windows()) {
                        let original_lines =
                            window.first_line..window.first_line + window.line_count;
                        let active =
                            regional_preedit
                                .as_ref()
                                .filter(|(source, id, hint, _, _)| {
                                    *source == note.source().region_id()
                                        && *id == block.original_block()
                                        && hint.page == p
                                        && hint.note_fragment()
                                            == Some((note.source().id(), fragment))
                                });
                        let lines = if let Some((_, _, _, prepared, _)) = active {
                            let Some(original) = note
                                .entries()
                                .iter()
                                .find(|entry| entry.id == block.original_block())
                            else {
                                continue;
                            };
                            let Some(lines) = super::region_geometry::note_current_lines(
                                original,
                                original_lines,
                                prepared,
                            ) else {
                                continue;
                            };
                            lines
                        } else {
                            original_lines
                        };
                        let selection = regional_selection
                            .as_ref()
                            .filter(|(source, hint, _)| {
                                *source == note.source().region_id()
                                    && hint.note_fragment().is_some()
                            })
                            .and_then(|(_, _, ranges)| {
                                ranges
                                    .iter()
                                    .find(|(id, _)| **id == block.original_block())
                                    .map(|(_, range)| range.clone())
                            });
                        super::content::paint_region_block(
                            ctx,
                            note.source().region_id(),
                            note.rect(),
                            block,
                            true_setup.clone(),
                            super::content::RegionPaintContext {
                                native_lines: Some(lines),
                                spelling: self
                                    .model
                                    .borrow_untracked()
                                    .proofing_offset(openapp_text::DocAddress::Region {
                                        region: note.source().region_id(),
                                        block: block.original_block(),
                                        pos: BytePos(0),
                                        affinity: openapp_text::Affinity::Downstream,
                                    })
                                    .map(|start| (squiggles.as_slice(), start)),
                                theme: th,
                                renderers,
                                direction: index.window_direction(),
                                paragraph_selection: selection,
                                preedit: active.map(|(_, _, _, prepared, range)| {
                                    (prepared.shaped.as_ref(), range.clone())
                                }),
                                fields: fields.as_ref(),
                                physical_page: Some(p),
                                region_role: None,
                                field_column: None,
                                preedit_map: active.map(|(_, _, _, prepared, _)| prepared.byte_map),
                            },
                        );
                    }
                }
                ctx.painter.restore();
            }
            if let Some(occurrences) = region_occurrences.get(&p) {
                for &(region, role, rect) in occurrences {
                    let blocks = current_region_blocks
                        .as_ref()
                        .filter(|(source, hint, _)| {
                            *source == region && hint.page == p && hint.running_role() == Some(role)
                        })
                        .map(|(_, _, blocks)| blocks)
                        .unwrap_or_else(|| {
                            region_sources
                                .get(&(p, role == openapp_text::PageRegionRole::Header, region))
                                .expect("frozen current region resources")
                        });
                    ctx.painter.save();
                    ctx.painter
                        .translate(card_rect.origin.x, card_rect.origin.y);
                    ctx.painter.scale(z, z);
                    for block in blocks {
                        let preedit = regional_preedit
                            .as_ref()
                            .filter(|(source, id, hint, _, _)| {
                                *source == region
                                    && *id == block.original_block()
                                    && hint.page == p
                                    && hint.running_role() == Some(role)
                            })
                            .map(|(_, _, _, accepted, range)| {
                                (accepted.shaped.as_ref(), range.clone())
                            });
                        // Provisional glyphs/culling read the SAME current shape.
                        // Actual paper clipping above retains fixed page count.
                        let clip = super::content::region_block_clip(
                            block,
                            rect,
                            true_setup.clone(),
                            preedit.as_ref().map(|(shape, _)| *shape),
                        );
                        if !geom
                            .native_page_rect_to_view(p, clip)
                            .is_some_and(|ink| ink.intersects(repaint))
                        {
                            continue;
                        }
                        super::content::paint_region_block(
                            ctx,
                            region,
                            rect,
                            block,
                            true_setup.clone(),
                            super::content::RegionPaintContext {
                                native_lines: None,
                                spelling: self
                                    .model
                                    .borrow_untracked()
                                    .proofing_offset(openapp_text::DocAddress::Region {
                                        region,
                                        block: block.original_block(),
                                        pos: BytePos(0),
                                        affinity: openapp_text::Affinity::Downstream,
                                    })
                                    .map(|start| (squiggles.as_slice(), start)),
                                theme: th,
                                renderers,
                                direction: index.window_direction(),
                                paragraph_selection: regional_selection
                                    .as_ref()
                                    .filter(|(source, hint, _)| {
                                        *source == region
                                            && hint.page == p
                                            && hint.running_role() == Some(role)
                                    })
                                    .and_then(|(_, _, ranges)| ranges.get(&block.original_block()))
                                    .cloned(),
                                preedit,
                                fields: fields.as_ref(),
                                physical_page: Some(p),
                                region_role: Some(role),
                                field_column: None,
                                preedit_map: regional_preedit
                                    .as_ref()
                                    .filter(|(source, id, hint, _, _)| {
                                        *source == region
                                            && *id == block.original_block()
                                            && hint.page == p
                                            && hint.running_role() == Some(role)
                                    })
                                    .map(|(_, _, _, prepared, _)| prepared.byte_map),
                            },
                        );
                    }
                    ctx.painter.restore();
                }
            }
            for slice in &page.slices {
                let Some(col_origin) = geom.slice_window_origin(slice) else {
                    continue;
                };
                let Some(col_rect) = Some(slice.column_rect) else {
                    continue;
                };
                let Some(base) = index.entries().get(slice.block_index) else {
                    continue;
                };
                let entry = slice.entry(base);
                let slice_top_win = col_origin.y + slice.col_top;
                // Content callbacks are admitted by actual repaint geometry.
                // Only a selected row/object may owe its outside outline;
                // ordinary glyph/object ink stays inside its fragment band.
                let owes_outline = selected_block == Some(slice.block_index)
                    || (!entry.object_ids.is_empty()
                        && selection.is_some_and(|(a, b)| {
                            a.block == slice.block_index && b.block == slice.block_index
                        }));
                let bleed = if owes_outline {
                    (1.5 * self.block_outline(th).thickness.max(0.0) * z).ceil() + 1.0
                } else {
                    0.0
                };
                let fragment = Rect::new(
                    col_origin.x,
                    slice_top_win,
                    col_rect.size.width,
                    slice.height,
                );
                let ink = if entry.shaped().is_some() {
                    let model = self.model.borrow_untracked();
                    let indents = model
                        .block(slice.block_index)
                        .as_paragraph()
                        .map(|paragraph| paragraph.effective_props().indents)
                        .unwrap_or_default();
                    let native_bounds = entry.shaped().and_then(|shape| {
                        let shape = shape.as_ref();
                        super::content::paragraph_clip_bounds(entry, shape, indents)
                    });
                    paragraph_fragment_clip(
                        fragment,
                        slice.native_setup.clone(),
                        slice.column,
                        indents,
                        z,
                        native_bounds,
                    )
                } else {
                    super::content::table_fragment_clip(
                        fragment,
                        slice.native_setup.clone(),
                        slice.column,
                        z,
                        entry,
                    )
                };
                let ink_band = Rect::new(
                    ink.origin.x - bleed,
                    ink.origin.y - bleed,
                    ink.size.width + 2.0 * bleed,
                    ink.size.height + 2.0 * bleed,
                );
                if !ink_band.intersects(repaint) {
                    continue;
                }
                // The composing block's fragments render the temp preedit shape
                // (underlined) instead of the committed one (Card B1).
                let body_preedit = match current {
                    super::preedit_cache::PreeditPublication::Accepted { prepared, .. }
                        if slice.block_index == caret_now.block
                            && matches!(
                                prepared.scope,
                                super::preedit_cache::PreparedPreeditScope::Body
                            ) =>
                    {
                        Some(prepared.as_ref())
                    }
                    _ => None,
                };
                let preedit = body_preedit.and_then(|prepared| {
                    entry
                        .shaped()
                        .map(|shape| (shape.as_ref(), prepared.byte_map.marked_range()))
                });
                // Zoom chip: at the DEFAULT factor the fragment paints in the
                // legacy direct window frame — byte-for-byte the pre-zoom
                // paged op-stream (the existing witness corpus asserts those
                // window-space glyph origins, which a canvas transform would
                // hide from the recording MockPainter). Under any OTHER factor
                // the fragment paints in TEXT space beneath a canvas
                // translated to its (post-zoom) window top-left and scaled by
                // the factor — glyphs, bands, squiggles, and embedded content
                // all scale through that ONE transform.
                if page.provisional_region && col_rect.size.height <= 0.0 {
                    continue;
                }
                ctx.painter.save();
                if page.provisional_region {
                    ctx.painter.clip_rect(Rect::new(
                        card_rect.origin.x,
                        col_origin.y,
                        card_rect.size.width,
                        col_rect.size.height,
                    ));
                }
                let flat = z == 1.0;
                if flat {
                    self.paint_paged_slice(
                        ctx,
                        th,
                        entry,
                        slice,
                        col_origin.x,
                        slice_top_win,
                        slice.height,
                        col_rect.size.width,
                        true_setup.clone(),
                        selection,
                        find_band,
                        selected_block,
                        preedit,
                        &squiggles,
                        squiggle_starts.get(slice.block_index).copied().unwrap_or(0),
                        renderers,
                        cell_preedit.as_ref(),
                        table_occurrence,
                        fields.as_ref(),
                        p,
                        body_preedit,
                    );
                } else {
                    ctx.painter.save();
                    ctx.painter.translate(col_origin.x, slice_top_win);
                    ctx.painter.scale(z, z);
                    self.paint_paged_slice(
                        ctx,
                        th,
                        entry,
                        slice,
                        0.0,
                        0.0,
                        slice.height / z,
                        col_rect.size.width / z,
                        true_setup.clone(),
                        selection,
                        find_band,
                        selected_block,
                        preedit,
                        &squiggles,
                        squiggle_starts.get(slice.block_index).copied().unwrap_or(0),
                        renderers,
                        cell_preedit.as_ref(),
                        table_occurrence,
                        fields.as_ref(),
                        p,
                        body_preedit,
                    );
                    ctx.painter.restore();
                }
                ctx.painter.restore();
                #[cfg(any(test, feature = "__test-support"))]
                {
                    painted += 1;
                }
            }
            ctx.painter.restore();

            // ── (2b′) BLOCK OVERLAY — per visible fragment, above the page's
            // content, card-clipped, card-local frame (Card B3). The fragment
            // rect is the SSOT `fragment_local_rect`; culled pages never reach
            // here, so the hook never fires for an off-screen fragment. ──
            if self.chrome_paints(ChromeZ::Overlay) {
                let ctxs = Self::chrome_ctxs(
                    &index,
                    self.model.revision(),
                    ChromeFrame::Paged {
                        geom: &geom,
                        page: p,
                        frags: &block_frags,
                    },
                );
                let origin = self.callback_local_point(ctx, card_rect.origin);
                self.with_callback_local(ctx, |painter| {
                    painter.translate(origin.x, origin.y);
                    painter.clip_rrect(card_local, page_radius);
                    self.paint_chrome_band(painter, ChromeZ::Overlay, &ctxs);
                });
            }

            // ── (2d) PAGE NUMBER — default renderer (G27) ──
            // The default numeral shares the prepared paper silhouette,
            // including explicit radius overrides.
            if self.presentation_settings.show_page_numbers {
                let origin = self.callback_local_point(ctx, card_rect.origin);
                self.with_callback_local_ctx(ctx, |local| {
                    local.painter.translate(origin.x, origin.y);
                    local.painter.clip_rrect(card_local, page_radius);
                    self.paint_default_page_number(local, &true_setup, p, z);
                });
            }
        }
        #[cfg(any(test, feature = "__test-support"))]
        if let Some(probe) = &self.painted_probe {
            if probe.peek() != painted {
                probe.set(painted);
            }
        }

        // w6-04a2b (G2) — the one caret rule: painted iff focused.
        let focused = crate::pseudo_state_paint::read_pseudo_state(ctx).focused();
        if crate::editor::caret::paints_caret(
            focused,
            self.caret_visible.peek(),
            self.session.has_selection(),
        ) {
            self.paint_current_caret(ctx, bounds, th.caret);
        }
    }

    /// **The DEFAULT page-number renderer.** Paints the 1-based
    /// page numeral (`page_index + 1`) centered horizontally, in the vertical
    /// middle of the BOTTOM margin band, in the app theme's muted ink on the
    /// editor's `surface` ground. Called in the page's LOCAL frame (the
    /// caller has translated `ctx.painter` to the page top-left), so the numeral
    /// origin is page-local. An app wanting a different placement disables
    /// [`PresentationSettings::show_page_numbers`] and paints its own numeral
    /// with a page-anchored chrome layer.
    /// Zoom chip: `setup` is the UNSCALED model setup — the numeral shapes and
    /// places in true text space, and `zoom` scales the whole band through one
    /// canvas transform (scene chrome scales with the view, like the pages).
    fn paint_default_page_number(
        &self,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        setup: &PageSetup,
        page_index: usize,
        zoom: f32,
    ) {
        let mut s = StyledString::new();
        s.replace_styled(
            BytePos(0)..BytePos(0),
            // Card `w7-05`: the numeral in the locale's digits, through the one
            // door.
            &openapp_i18n::format::value(
                &openapp_i18n::format::Value::integer(page_index as i128 + 1, false),
                &crate::numeric_domain::format_locale(&self.locale),
            ),
            RichStyle::plain(),
        );
        // Card `w3-03`: a page number is THE secondary ink on the editor's
        // `surface` ground (it was the foreground at a private alpha).
        let ink =
            openapp_style::defaults::muted_ink(ctx.app_theme(), openapp_style::GroundRole::Surface)
                .resolve(ctx.app_theme());
        // w5-188 — the page number reads the reading scale like the text.
        let style = crate::typography::content_text_style(self.content_font_size(), ink);
        // Shape at the full page width; a numeral never wraps.
        let shaped =
            self.preedit_engine
                .borrow()
                .layout_styled(&s, &style, setup.page_width, ctx.direction);
        let sz = shaped.intrinsic_size();
        let x = ((setup.page_width - sz.width) * 0.5).max(0.0);
        let band_top = setup.page_height - setup.margin_bottom;
        let y = band_top + ((setup.margin_bottom - sz.height) * 0.5).max(0.0);
        if zoom == 1.0 {
            // Legacy direct frame — byte-for-byte the pre-zoom op-stream.
            ctx.painter
                .draw_paragraph(&shaped.recorded(), Point::new(x, y));
        } else {
            ctx.painter.save();
            ctx.painter.scale(zoom, zoom);
            ctx.painter
                .draw_paragraph(&shaped.recorded(), Point::new(x, y));
            ctx.painter.restore();
        }
    }

    /// No shaping, resync or independent currentness read during paint.
    fn cell_preedit_paint(
        &self,
        publication: &super::preedit_cache::PreeditPublication,
    ) -> Option<CellPreeditPaint> {
        let addr = self.session.editing_cell()?;
        let block = self.session.editing_table()?;
        match publication {
            super::preedit_cache::PreeditPublication::Committed => None,
            super::preedit_cache::PreeditPublication::Unavailable => Some(CellPreeditPaint {
                block,
                addr,
                prepared: None,
            }),
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                let super::preedit_cache::PreparedPreeditScope::Cell(current) = &prepared.scope
                else {
                    return None;
                };
                (current.addr == addr).then(|| CellPreeditPaint {
                    block,
                    addr,
                    prepared: Some(Rc::clone(prepared)),
                })
            }
        }
    }

    fn in_cell_edit_paint(&self, block: usize) -> InCellEditPaint {
        if self.session.editing_table() != Some(block) {
            return None;
        }
        self.session
            .editing_cell()
            .map(|addr| (addr, self.session.cell_range()))
    }

    /// Live state is projected once into prepared content plus optional overlays.
    #[allow(clippy::too_many_arguments)]
    fn paint_paged_slice(
        &self,
        ctx: &mut PaintCtx<'_>,
        th: &openapp_style::RichDocAreaTheme,
        entry: &BlockLayout,
        slice: &PagedSlice,
        col_x: f32,
        slice_top_win: f32,
        frag_h: f32,
        col_w: f32,
        setup: PageSetup,
        selection: Option<(DocCaret, DocCaret)>,
        find_band: Option<(DocCaret, DocCaret)>,
        selected_block: Option<usize>,
        preedit: Option<(&LaidOutParagraph, core::ops::Range<usize>)>,
        squiggles: &[openapp_text::MisspelledSpan],
        block_flat_start: usize,
        renderers: &ContentRenderers,
        cell_preedit: Option<&CellPreeditPaint>,
        table_occurrence: Option<TablePresentation>,
        fields: Option<&openapp_text::PreparedDocFields>,
        physical_page: usize,
        body_preedit: Option<&super::preedit_cache::PreparedPreeditParagraph>,
    ) {
        let block = slice.block_index;
        // Current views originate from validated committed pagination.
        // Refuse a malformed private receipt without invoking application paint
        // callbacks; accepted source errors use try_paginate before publication.
        let preview = cell_preedit.and_then(|preview| preview.for_block(block));
        let active =
            preview
                .and_then(|preview| preview.prepared)
                .filter(|prepared| match &prepared.scope {
                    super::preedit_cache::PreparedPreeditScope::Cell(current) => {
                        slice.table_overlay_at(entry, current.addr.row as usize, table_occurrence)
                    }
                    _ => false,
                });
        let Ok(mut resources) = ContentResources::for_live_fragment(
            &self.model.borrow_untracked(),
            block,
            entry,
            slice,
            active,
        ) else {
            return;
        };
        if let Some(prepared) = body_preedit {
            resources.current_objects(&prepared.objects);
        }
        let cell_selection =
            (self.session.editing_table() == Some(block)).then(|| self.cell_selection.get());
        let inputs = ContentPaintInputs {
            theme: th,
            parts: Some(&self.paint_parts),
            renderers,
            resources: &resources,
            selection,
            selected_block,
            outline: Some(self.block_outline(th)),
            in_cell_edit: self.in_cell_edit_paint(block),
            cell_preedit: cell_preedit.and_then(|p| p.for_block(block)),
            cell_selection: cell_selection.as_ref(),
            find_cell_band: None,
            direction: self.index.borrow().window_direction(),
            fields,
            physical_page: Some(physical_page),
            region_role: None,
            field_column: Some(slice.column),
            preedit_map: body_preedit.map(|prepared| prepared.byte_map),
        };
        paint_paged_fragment_content(
            ctx,
            PagedFragmentPaint {
                entry,
                slice,
                column: Rect::new(col_x, slice_top_win, col_w, frag_h),
                setup,
                preedit,
                find_band,
                squiggles,
                block_flat_start,
                table_occurrence,
            },
            &inputs,
        );
    }
}
#[cfg(any(test, feature = "__test-support"))]
impl Renderable for PageReplay {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.result.set(
            self.handle
                .with_page_query(|core| Some(core.paint_page(ctx, self.page, bounds)))
                .unwrap_or(false),
        );
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl openapp_widget::Sizable for PageReplay {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Widget for PageReplay {
    fn style_properties(&self) -> Option<&openapp_style::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
}

impl RichDocArea {
    /// Ink has a paper/row clip; the true CaretView/IME rectangle does not.
    fn paint_current_caret(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect<Committed>,
        color: openapp_paint::Color,
    ) {
        let handle = self.handle();
        let current = handle.current_preedit_read(handle.preedit_wrap_width(bounds.size.width));
        let (local, clip) = match current {
            super::preedit_cache::PreeditPublication::Unavailable => return,
            super::preedit_cache::PreeditPublication::Accepted { prepared, caret }
                if matches!(
                    prepared.scope,
                    super::preedit_cache::PreparedPreeditScope::Cell(_)
                ) =>
            {
                let Some((rectangle, clip)) =
                    handle.prepared_cell_caret_local(bounds, &prepared, caret)
                else {
                    return;
                };
                if self.presentation.get().is_paged() && clip.is_none() {
                    return;
                }
                (rectangle, clip)
            }
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. }
                if matches!(
                    prepared.scope,
                    super::preedit_cache::PreparedPreeditScope::Region(_)
                ) =>
            {
                let super::preedit_cache::PreparedPreeditScope::Region(scope) = &prepared.scope
                else {
                    return;
                };
                let Some(rectangle) = self.published_caret_local_rect() else {
                    return;
                };
                let Some(DocViewTransform::Paged(geometry)) =
                    self.query_core().view_tx_for_preedit(bounds, &prepared)
                else {
                    return;
                };
                let Some(paper) = geometry.paper_rect(scope.occurrence.page) else {
                    return;
                };
                (
                    rectangle,
                    Some(Rect::new(
                        paper.origin.x - bounds.origin.x,
                        paper.origin.y - bounds.origin.y,
                        paper.size.width,
                        paper.size.height,
                    )),
                )
            }
            _ => {
                let Some(rectangle) = self.published_caret_local_rect() else {
                    return;
                };
                (rectangle, None)
            }
        };
        ctx.painter.save();
        if let Some(clip) = clip {
            ctx.painter.clip_rect(Rect::new(
                bounds.origin.x + clip.origin.x,
                bounds.origin.y + clip.origin.y,
                clip.size.width,
                clip.size.height,
            ));
        }
        crate::editor::paint_editing_layers(
            ctx,
            crate::editor::EditingLayer::Rect(
                Rect::new(
                    bounds.origin.x + local.origin.x,
                    bounds.origin.y + local.origin.y,
                    local.size.width,
                    local.size.height,
                ),
                color,
            ),
        );
        ctx.painter.restore();
    }
}
