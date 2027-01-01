// Existing RichDocArea handle implementation.
use super::*;

use core::ops::Range;
use openapp_geo::WidgetId;
use openapp_text::TextError;

/// W5: the crate-private edit surface the framework context-menu
/// rows drive — a NAMED policy object, no closures.
impl crate::context_menu::TextEditOps for RichDocAreaHandle {
    fn can_edit(&self) -> bool {
        self.edit_gate.permits_edit()
    }
    fn cut(&self) {
        let _ = RichDocAreaHandle::cut(self);
    }
    fn copy(&self) {
        let _ = RichDocAreaHandle::copy(self);
    }
    fn paste(&self) {
        let _ = RichDocAreaHandle::paste(self);
    }
    fn select_all(&self) {
        RichDocAreaHandle::select_all(self);
    }
}
impl RichDocAreaHandle {
    /// Prepared caret in scroll-independent content coordinates (widget-local x).
    /// None before preparation, without actual caret geometry, or after retirement.
    /// A native Region keeps its actual current caret even outside fixed paper.
    /// IME uses this same source mapped into widget/window coordinates.
    pub fn caret_rect_signal(&self) -> openapp_signals::ReadSignal<Option<Rect<Content>>> {
        self.caret_content_geometry.read_only()
    }

    /// Set the same spellcheck source configured on the editor.
    pub fn set_spellcheck(&self, enabled: bool) {
        self.spell.set_enabled(enabled);
    }
    /// Install a provider through the same session used by the mounted editor.
    pub fn install_spell_provider<P>(&self, provider: P)
    where
        P: openapp_text::SpellCheckProvider + Send + Sync + 'static,
    {
        self.spell.install_provider(std::sync::Arc::new(provider));
    }

    /// Whether the canonical TEXT session currently addresses a table cell.
    /// Body-only operations use this guard and require explicit dismissal through
    /// [`Self::commit_cell_edit`]. Story-aware text, clipboard, run formatting and
    /// paragraph commands address their supported current cell operations through
    /// the same Handle executor; they do not move the parked body caret.
    pub(super) fn cell_edit_active(&self) -> bool {
        self.session.editing_cell().is_some()
    }

    /// Leave the current table-cell interaction through the shared teardown.
    /// Returns whether a live TEXT or CELL target was cleared.
    ///
    /// Typed edits are already in the model. This cancels any provisional IME
    /// composition, clears the cell text and grid selection, restores the stored
    /// body insertion point, ends the typing run and requests mounted repaint.
    /// It changes neither committed text nor the native Undo stack.
    ///
    /// Pointer dismissal uses this same full exit. Escape leaves TEXT mode while
    /// retaining its orthogonal CELL target. Apps can call this full exit before
    /// a body-only operation such as [`Self::with_history`]; supported story-aware
    /// text and formatting commands can act on the live cell directly.
    pub fn commit_cell_edit(&self) -> bool {
        self.exit_cell_mode(false)
    }

    pub(super) fn exit_cell_mode(&self, keep_grid: bool) -> bool {
        let cell = self.session.editing_cell();
        if !self.session.exit_cell(keep_grid) {
            return false;
        }
        self.preedit.cancel(&self.editor_repaint);
        self.history.borrow_mut().break_run();
        gestures::retire(&self.gesture);
        if keep_grid {
            if let Some(addr) = cell {
                self.cell_selection.update_if_changed(|s| s.click(addr));
            }
        } else {
            self.cell_selection.set_if_changed(Selection2D::default());
        }
        crate::editor::caret::repaint(&self.editor_repaint);
        true
    }

    /// **The ONE live table-cell source, published reactive.**
    ///
    /// The `(table, cell address)` of the live table cell — the table by the
    /// stable [`BlockId`] every table door takes:
    /// `Some((table, addr))` whenever a table cell is the interaction target,
    /// `None` when none is. It is the SINGLE source — a `derived` over the GR3
    /// `editing_cell` SSOT, the GR2 CELL-mode [`Selection2D`], and which table
    /// block is live — not a mirror an app has to keep honest:
    ///
    ///   • **TEXT mode** (a cell is being typed into) reports the edited cell;
    ///   • **CELL mode** (Escape from TEXT, then plain-arrow walk of the active
    ///     cell) reports the keyboard-walked cell — the widget moves it with no
    ///     press anywhere, and this follows on the SAME flush;
    ///   • it clears to `None` the instant the edit ends
    ///     ([`Self::commit_cell_edit`] or a click elsewhere).
    ///
    /// An app binds a menu row's `enabled_when` (or a `derived` over this) to it
    /// and the row addresses the caret's cell without arming an effect to keep a
    /// derived mirror in step. The widget's own CELL-mode `Alt+Shift` structural
    /// chords read this SAME derived — there is no parallel store to drift.
    pub fn active_cell_signal(&self) -> ReadSignal<Option<(BlockId, CellAddr)>> {
        self.active_cell_id.clone()
    }

    /// Peek [`Self::active_cell_signal`] without subscribing — the live table
    /// cell `(table, addr)`, or `None` when no table cell is the interaction
    /// target. Use inside a command handler that reads the cell at action time.
    pub fn active_cell(&self) -> Option<(BlockId, CellAddr)> {
        let (block, addr) = self.active_cell_at()?;
        let table = self.model.borrow_untracked().blocks().nth(block)?.id();
        Some((table, addr))
    }

    /// [`Self::active_cell`] with the table's current block index (the
    /// widget's own CELL-mode chords and select-all read it).
    pub(super) fn active_cell_at(&self) -> Option<(usize, CellAddr)> {
        let block = self.session.editing_table()?;
        let addr = self
            .session
            .editing_cell()
            .unwrap_or_else(|| self.cell_selection.peek().active());
        Some((block, addr))
    }

    /// Test-support: the [`BlockId`] of the block at `index`, or an id no
    /// block of this document has when `index` is out of range — so a test
    /// written against block positions addresses the table doors.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn block_id_for_test(&self, index: usize) -> BlockId {
        self.model
            .borrow_untracked()
            .blocks()
            .nth(index)
            .map_or(BlockId::new(u64::MAX), |block| block.id())
    }

    /// The current block index of `table`, when it names a table block of
    /// this document (`None` for an unknown id or a non-table block).
    pub(super) fn table_index(&self, table: BlockId) -> Option<usize> {
        self.model
            .borrow_untracked()
            .blocks()
            .position(|block| block.id() == table && block.as_table().is_some())
    }

    /// Build the shared [`DocQueryCore`] over this handle's clones of
    /// the widget's `Rc`-held query ingredients — the SAME engine (over the SAME
    /// cells) the widget's inherent paged queries and paint run.
    pub(super) fn query_core(&self) -> DocQueryCore<'_> {
        DocQueryCore::new(DocQueryInputs::from(self), self.font_size.get())
    }

    /// Current native paged preparation, including an unmounted paged view.
    /// None means explicit continuous presentation; errors retain native content
    /// and history but expose no old successful page geometry as current.
    pub fn page_layout_status(&self) -> Option<Result<(), openapp_text::DocPreparationError>> {
        let status = self
            .with_page_query(|core| core.page_layout_status())
            .or_else(|| self.query_core().page_layout_status());
        if status.as_ref().is_some_and(|result| result.is_err()) {
            self.caret_content_geometry.set_if_changed(None);
            self.last_selection_local.set(None);
        }
        status
    }

    /// **Public page-count query.** The number of
    /// carved pages in PAGED presentation, or `None` in CONTINUOUS mode.
    /// It re-syncs the shared layout and pagination first (when the
    /// widget has painted at least once), so a query issued right after a handle
    /// edit — with NO intervening paint — reports the carve the next paint will
    /// show. `Some(0)` means no accepted native pages are currently prepared.
    /// An unmounted paged status query can prepare native pages before paint;
    /// allocation-dependent page rectangles still require a mounted layout.
    ///
    /// A read-only VIEW op: deliberately not refused during a cell edit
    /// (`Self::cell_edit_active`) — it mutates no document state and moves no
    /// caret. Do NOT call from inside the widget's paint hooks or a
    /// [`Self::with_page_layout`] closure (it borrows the shared page layout).
    pub fn page_count(&self) -> Option<usize> {
        self.with_page_query(|core| core.page_count())
    }

    /// **Public page-rectangle query.** The rectangle of
    /// page `page` in CONTENT coordinates (the [`ScrollController`] `offset`
    /// space), or `None` in continuous mode, before the first paint, or for an
    /// out-of-range page,
    /// including sync-first freshness after a handle edit. A read-only VIEW op,
    /// UNGATED by the cell-edit refusal (see [`Self::page_count`]).
    pub fn page_rect(&self, page: usize) -> Option<Rect<Content>> {
        self.with_page_query(|core| core.page_rect(page))
    }

    /// **Replay page `page`'s painted CONTENT into `dst`.** Draws the
    /// widget's OWN carved-page content walk — glyphs, list markers, inline
    /// objects, rules, embeds and table cell text — scaled from the page's true
    /// canvas into the app-supplied `dst` rect, using `ctx`'s painter. This is
    /// the seam a Pages-rail thumbnail reads to show REAL text (and real tables /
    /// images / embeds) instead of greeked bars: it replays the SAME shaped
    /// paragraphs the editor painted (no second layout, no re-shape), so a
    /// glyph-only edit that moves no line box still changes the thumbnail.
    ///
    /// **CONTENT ONLY.** No page paper, no chrome hooks, no selection band, no
    /// find band, no caret (document or in-cell), no misspelling squiggle, no
    /// block-selection outline — a thumbnail is the page, not a view of the
    /// user's cursor. The replay is bracketed in a painter `save`/`restore` and
    /// clipped to the page, so it never leaks its transform or spills past `dst`.
    ///
    /// Returns `true` when it replayed the page. `false` — painting nothing — in
    /// CONTINUOUS mode (the document has no pages), before the widget's first
    /// paint (no carve yet, matching [`Self::with_page_layout`]'s `None`), for an
    /// out-of-range `page`, or a degenerate page / `dst` size.
    ///
    /// Pair with [`Self::page_content_version`] to cache the rasterized result:
    /// equal versions ⇒ an identical picture into an equal `dst`.
    /// The destination is an explicit detached paint capability: its published
    /// bounds are the export target. Mounted widget authority is never borrowed
    /// from the source editor, and application chrome hooks do not run in replay.
    ///
    /// api-plumbing-drop: `DetachedPaintFixture` is a test fixture off the app
    /// surface, so this replay door exists only under __test-support (its
    /// callers are the page-export witnesses).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn paint_page(
        &self,
        ctx: &mut PaintCtx<'_>,
        page: usize,
        destination: &openapp_widget::DetachedPaintFixture,
    ) -> bool {
        let result = Rc::new(Cell::new(false));
        let replay = PageReplay {
            sizing: openapp_widget::LayoutStyle::default(),
            handle: self.clone(),
            page,
            result: result.clone(),
        };
        destination.paint_leaf(ctx, &replay);
        result.get()
    }

    /// **A fingerprint of page `page`'s painted CONTENT.** Equal values ⇒
    /// `Self::paint_page` would emit the identical picture into an equal `dst`,
    /// so a consumer may keep its own rasterized thumbnail cache keyed on
    /// `(page_content_version(page), dst.size)` and pay nothing on an idle rail
    /// or an edit to a page it is not showing.
    ///
    /// It sees what the rail's geometry-only repaint fingerprint (`column`,
    /// `height`, `line_count`) structurally CANNOT: a glyph-only edit that moves
    /// no line box changes this value (the sliced block's `para_version` bumps),
    /// while a pure repaint with no edit leaves it stable. Folds the page's slice
    /// list, each sliced block's `para_version` + rendered list-marker text, and
    /// the `PageSetup` + inter-block `block_gap`, native resource/paint keys,
    /// actual region and table-piece placements, and this page's frozen field
    /// glyphs. Unrelated page preparation does not change this value. `None`
    /// means continuous mode, an out-of-range page, or native preparation,
    /// a saturated resource or incomplete/nonfinite native paragraph metrics
    /// that cannot qualify caching. Rich painter-cache bypasses remain valid
    /// through original source versions and complete prepared base inputs.
    /// The page can still be painted normally when it has no reusable version.
    pub fn page_content_version(&self, page: usize) -> Option<u64> {
        self.with_page_query(|core| core.page_content_version(page))
    }

    /// **Public current-page query.** The page
    /// whose rect sits under the viewport CENTER, clamped to the first / last
    /// page; `None` in continuous mode, before the first paint, or when no page
    /// exists. Tracks the SHARED scroll offset, so after a
    /// [`Self::scroll_to_page`] (or any controller scroll) it reports the same
    /// page the widget's inherent `current_page` does. A read-only VIEW op,
    /// UNGATED by the cell-edit refusal.
    pub fn current_page(&self) -> Option<usize> {
        self.with_page_query(|core| core.current_page())
    }

    /// **Public visible-page query.** The
    /// inclusive `(lo, hi)` range of page indices whose band intersects the
    /// viewport in POST-zoom content space — the thumbnail-rail autoscroll (and
    /// future page-virtualization) substrate. `None` in continuous mode, before
    /// the first paint, or with zero pages. Runs the SAME shared query core over
    /// the SAME cells as the widget's inherent method, so it agrees
    /// coordinate-for-coordinate at the current scroll offset and zoom factor,
    /// with the same guaranteed invariants (`lo <= hi`, both `< page_count`,
    /// `current_page()` inside `[lo, hi]`). A read-only VIEW op, UNGATED by the
    /// cell-edit refusal.
    pub fn visible_page_range(&self) -> Option<(usize, usize)> {
        self.with_page_query(|core| core.visible_page_range())
    }

    /// **Public page-scroll command.** Scroll so
    /// page `page`'s top parks at the viewport top (minus the leading page inset,
    /// zoom-scaled); `page` clamps to the last page; a NO-OP in continuous mode or
    /// before the first layout. Drives the SAME shared [`ScrollController`] the
    /// widget's inherent method does (and re-arms the SAME overlay scrollbar), so
    /// the resulting offset is identical.
    ///
    /// This is a read-only/VIEW op, deliberately not refused during a cell
    /// edit: it moves ONLY the shared scroll offset — exactly like the
    /// sanctioned [`ScrollController`] escape hatch — mutating no document state
    /// and moving no caret, so it is safe during a live cell edit.
    pub fn scroll_to_page(&self, page: usize) {
        // An accepted later view command supersedes an unfocused navigation reveal.
        if self.query_core().scroll_to_page(page) {
            self.explicit_reveal.set(Some((
                self.model.revision(),
                self.session.edit_state(),
                Some(DocQuietView::Page(page)),
            )));
        }
    }

    /// **Public prepared-layout borrow.** Borrow
    /// the live shared pagination engine ([`DocPageLayout`]) for the duration of
    /// `f`, or `None` in continuous mode — the SAME carve the widget paints
    /// (synced first when the widget has painted). `f` MUST NOT re-enter a query
    /// that borrows the page layout again (it is borrowed for the call). A
    /// read-only VIEW op, UNGATED by the cell-edit refusal.
    pub fn with_page_layout<R>(&self, f: impl FnOnce(&DocPageLayout) -> R) -> Option<R> {
        self.with_page_query(|core| core.with_page_layout(f))
    }

    /// **Public block-fragment query.** Every placed
    /// fragment of `block` in CONTENT coordinates — the AI-review-diff / thumbnail
    /// substrate. PAGED: one rect per placed slice fragment (each carrying its
    /// page); CONTINUOUS: exactly one fragment with `page` `None`. An EMPTY vector
    /// for an unknown block, before the first paint, or (paged) a not-yet-carved
    /// document. Byte-identical to the widget's inherent method, sync-first fresh
    /// after a handle edit. A read-only VIEW op, UNGATED by the cell-edit refusal.
    pub fn block_rects(&self, block: BlockId) -> Vec<BlockFragmentRect> {
        self.with_geometry_query(|core| Some(core.block_rects(block)))
            .unwrap_or_default()
    }

    /// **Reactive paged view-scale.** Set the PAGED view-scale factor
    /// LIVE — the runtime counterpart of the [`RichDocArea::page_zoom`] builder
    /// (a word-processor zoom control: a toolbar chip, ⌘+/⌘−, fit-to-width). A
    /// paged live window re-zooms on this call with a REPAINT but NO re-shape and
    /// NO re-carve: the model stays in true 72pt, text keeps its shaped runs, and
    /// the [`DocPageLayout`] carve is untouched (same `page_count`, same slices).
    /// Only the painted scene scales — every post-layout surface reports POST-zoom
    /// coordinates, exactly as the builder documents.
    ///
    /// Preserve the viewport's leading reading point on the same native paper.
    /// The existing viewport restores that point after committing new extents,
    /// then clamps at document boundaries. Rapid unsettled changes keep the
    /// original point; a later explicit page jump supersedes it. A user scroll
    /// before settlement cancels restoration. Caret, selection, IME and history
    /// are untouched. Before mounted geometry exists only the scale is stored.
    ///
    /// **Sanitized EXACTLY like the builder** ([`RichDocArea::page_zoom`]): a
    /// non-finite / non-positive value falls back to `1.0` (true size); a finite
    /// positive value clamps into `[0.1, 16.0]`.
    ///
    /// **Equality-guarded.** If the sanitized factor equals the stored one this is
    /// a no-op — no signal write, so no spurious repaint and no re-emit to
    /// [`Self::zoom_signal`] subscribers (a slider dragged onto its current value
    /// does not storm the frame).
    ///
    /// **Mode-agnostic (matches the builder's pending semantics).** In CONTINUOUS
    /// mode the factor is STORED but the view applies `1.0` (the continuous layout
    /// never scales); a later paged build over the same shared factor picks it up.
    /// So calling it while continuous stages the zoom without changing the
    /// continuous op-stream.
    ///
    /// **A read-only VIEW op — deliberately not refused during a cell edit**
    /// (`Self::cell_edit_active`): it mutates no document state and moves no
    /// caret (it only re-scales the painted view), so — like
    /// [`Self::scroll_to_page`] — it is safe during a live table-cell edit.
    pub fn set_page_zoom(&self, zoom: f32) {
        let z = if zoom.is_finite() && zoom > 0.0 {
            zoom.clamp(PAGE_ZOOM_MIN, PAGE_ZOOM_MAX)
        } else {
            PAGE_ZOOM_DEFAULT
        };
        if self.zoom.peek() == z {
            return;
        }
        // A second slider update before settlement retains the original native
        // anchor, rather than interpreting old offsets at an uncommitted scale.
        let user_scroll = self.controller.user_scroll_signal().peek();
        let anchor = match self.explicit_reveal.get() {
            Some((
                revision,
                state,
                Some(DocQuietView::Zoom {
                    page,
                    point,
                    user_scroll: epoch,
                    pending: true,
                }),
            )) if revision == self.model.revision()
                && state == self.session.edit_state()
                && epoch == user_scroll =>
            {
                Some((page, point))
            }
            _ => self.with_page_query(|core| core.reading_anchor()),
        };
        if let Some((page, point)) = anchor {
            self.explicit_reveal.set(Some((
                self.model.revision(),
                self.session.edit_state(),
                Some(DocQuietView::Zoom {
                    page,
                    point,
                    user_scroll,
                    pending: true,
                }),
            )));
        }
        self.zoom.set_if_changed(z);
    }

    /// **Observable paged view-scale.** A read-only mirror of the paged
    /// view-scale [`Signal`] the widget paints at and [`Self::set_page_zoom`] /
    /// [`RichDocArea::page_zoom`] write. An app binds a `derived` / `effect` to it
    /// for a live zoom read-back (a percentage label, a slider position) that
    /// follows every programmatic zoom.
    ///
    /// It emits the SANITIZED stored factor (finite, in `[0.1, 16.0]`) — the
    /// exact value the setter clamped to. NOTE this is the
    /// STORED factor, which in CONTINUOUS mode is PENDING: the continuous view
    /// applies `1.0` regardless (the factor takes visual effect only while paged),
    /// mirroring the builder's pending-zoom semantics.
    pub fn zoom_signal(&self) -> ReadSignal<f32> {
        self.zoom.read_only()
    }

    /// Whether the live mount is currently in the PAGED page view — the
    /// read-back of the [`RichDocArea::paged`] builder.
    pub fn is_paged(&self) -> bool {
        self.presentation.get().is_paged()
    }

    /// The active span: the selection, else the collapsed caret pair.
    pub(super) fn span(&self) -> (DocCaret, DocCaret) {
        let caret = self.session.body_caret().at;
        match self.session.body_anchor().filter(|a| *a != caret) {
            Some(a) => (a.min(caret), a.max(caret)),
            None => (caret, caret),
        }
    }

    /// Pre-edit snapshot (structural — handle ops are discrete
    /// commands, never typing-coalesced).
    pub(super) fn record(&self) {
        self.record_edit(SnapshotSource::Structural);
    }

    /// Commit: mirror the version (relayout+repaint) and honest
    /// whole-widget damage (handle ops have no EventCtx bands).
    pub(super) fn commit(&self) {
        self.retire_unavailable_region();
        self.session.reconcile();
        self.publish_edit();
        crate::editor::caret::repaint(&self.editor_repaint);
    }

    fn publish_edit(&self) {
        self.spell.invalidate();
        if let Some(bounds) = self.layout_bounds.get() {
            self.query_core().sync_layout(bounds.size.width);
            let _ = self.preedit_prepared(self.preedit_wrap_width(bounds.size.width));
        }
        self.refresh_caret_cache();
        self.refresh_selection_cache();
    }

    /// Native text commands edit the addressed story through the model's one
    /// paragraph contract. Plain typing uses the existing native run policy.
    pub(super) fn edit_story_text(&self, edit: openapp_text::DocTextEdit<'_>) -> bool {
        self.edit_story_text_in(edit, true, false).is_some()
    }

    /// Event callers retain their attributed content damage; programmatic
    /// commands use the same transaction with mounted repaint publication.
    pub(super) fn edit_story_text_scoped(
        &self,
        edit: openapp_text::DocTextEdit<'_>,
        auto_list: bool,
    ) -> Option<bool> {
        self.edit_story_text_in(edit, false, auto_list)
    }

    fn edit_story_text_in(
        &self,
        edit: openapp_text::DocTextEdit<'_>,
        whole_repaint: bool,
        auto_list: bool,
    ) -> Option<bool> {
        if !self.edit_gate.permits_edit() {
            return None;
        }
        let state = self.session.edit_state();
        let selected = self.session.has_selection();
        let pending_at = {
            use openapp_text::ResolvedDocAddress;
            let m = self.model.borrow_untracked();
            let target = m.resolve_address(state.selection.caret)?;
            let (pos, len, before, after) = match target {
                ResolvedDocAddress::Document { caret, .. } => (
                    caret.pos.0,
                    m.paragraph(caret.block).len().0,
                    caret.block > 0,
                    caret.block + 1 < m.block_count(),
                ),
                ResolvedDocAddress::Cell { caret, .. } => (
                    caret.pos.0,
                    m.block(caret.block)
                        .as_table()
                        .expect("resolved cell table")
                        .cell_or_default(caret.row, caret.col)
                        .flat_len(),
                    false,
                    false,
                ),
                ResolvedDocAddress::Region {
                    region,
                    paragraph,
                    pos,
                    ..
                } => {
                    let source = m.region(region)?;
                    let text = source.paragraphs().get(paragraph)?;
                    (
                        pos.0,
                        text.len().0,
                        paragraph > 0,
                        paragraph + 1 < source.paragraphs().len(),
                    )
                }
                ResolvedDocAddress::Atomic { .. } => {
                    if selected {
                        (0, 0, false, false)
                    } else {
                        return None;
                    }
                }
            };
            // The edit answers whether it changes this collapsed story (api-h2 lane E2).
            let can_change = selected || edit.changes_collapsed(pos, len, before, after);
            if !can_change {
                return None;
            }
            if edit.inserted_text().is_some() {
                Self::story_insertion_start(&m, state.selection)
            } else {
                None
            }
        };
        let pending = pending_at.and_then(|at| {
            self.pending_format
                .borrow_mut()
                .take()
                .filter(|(anchor, patch)| *anchor == at && !patch.is_empty())
                .map(|(_, patch)| (at, patch))
        });
        let typed_link = pending
            .as_ref()
            .and_then(|(_, patch)| patch.link.clone())
            .filter(Option::is_some);
        let source = if edit
            .inserted_text()
            .is_some_and(|text| !text.contains('\u{2028}'))
        {
            SnapshotSource::Text
        } else {
            SnapshotSource::Structural
        };
        self.record_edit(source);
        let (selection, converted) = {
            let mut model = self.model.borrow_mut();
            Self::apply_native_text_input(&mut model, state.selection, edit, pending, auto_list)
                .expect("validated native story selection")
        };
        // Text after a link is not part of it, so a link that waited for the
        // typing goes on to the next character.
        if let Some(link) = typed_link {
            let patch = PendingStyle {
                link: Some(link),
                ..Default::default()
            };
            *self.pending_format.borrow_mut() = Some((selection.caret, patch));
        }
        self.session.set_selection(selection);
        if whole_repaint {
            self.commit();
        } else {
            self.session.reconcile();
            self.publish_edit();
        }
        Some(converted)
    }

    // One insertion boundary in the actual story, also used by public text input.
    // Cell bytes remain the existing newline-joined original-cell convention.
    fn story_insertion_start(
        model: &RichDocModel,
        selection: openapp_text::DocSelection,
    ) -> Option<openapp_text::DocAddress> {
        use openapp_text::{DocAddress, ResolvedDocAddress};
        let focus = model.resolve_address(selection.caret)?;
        let anchor = selection.anchor.unwrap_or(selection.caret);
        let fixed = model.resolve_address(anchor)?;
        if model.address_of(focus) != Some(selection.caret)
            || model.address_of(fixed) != Some(anchor)
        {
            return None;
        }
        match (focus, fixed) {
            (
                ResolvedDocAddress::Cell { caret: a, .. },
                ResolvedDocAddress::Cell { caret: b, .. },
            ) if (a.block, a.row, a.col) == (b.block, b.row, b.col) => Some(if a.pos <= b.pos {
                selection.caret
            } else {
                anchor
            }),
            (
                ResolvedDocAddress::Region {
                    region: a,
                    paragraph: p,
                    pos: x,
                    ..
                },
                ResolvedDocAddress::Region {
                    region: b,
                    paragraph: q,
                    pos: y,
                    ..
                },
            ) if a == b => Some(if (p, x) <= (q, y) {
                selection.caret
            } else {
                anchor
            }),
            (a, b)
                if matches!(selection.caret, DocAddress::Document { .. })
                    && matches!(anchor, DocAddress::Document { .. }) =>
            {
                Some(if a.body_boundary()? <= b.body_boundary()? {
                    selection.caret
                } else {
                    anchor
                })
            }
            _ => None,
        }
    }

    // Keyboard and public insertion execute this SAME model rewrite and pending
    // formatting application. Their existing admission/history adapters differ.
    pub(super) fn apply_native_text_input(
        model: &mut openapp_text::SharedRichDocEdit<'_>,
        selection: openapp_text::DocSelection,
        edit: openapp_text::DocTextEdit<'_>,
        pending: Option<(openapp_text::DocAddress, PendingStyle)>,
        auto_list: bool,
    ) -> Option<(openapp_text::DocSelection, bool)> {
        let mut selection = model.edit_text(selection, edit)?;
        if let Some((at, patch)) = pending {
            Self::apply_pending_in(model, at, selection.caret, patch);
        }
        let version = model.version();
        if auto_list {
            selection = model.convert_auto_list(selection)?;
        }
        Some((selection, model.version() != version))
    }

    /// Insert text using native typing formatting and the existing addressed
    /// session. Body, original-cell and region text share the keyboard rewrite;
    /// this discrete command records one native Undo step. Empty input is a no-op.
    /// Stale revisions, unavailable text targets, read-only input, active IME or
    /// gestures and borrow conflicts refuse without consuming pending formatting.
    pub fn insert_text(
        &self,
        start_revision: u64,
        text: &str,
    ) -> Result<
        openapp_text::DocTransactionOutcome<()>,
        openapp_text::DocTransactionError<openapp_text::DocFormatError>,
    > {
        self.insert_text_command(start_revision, text, None)
    }

    /// Insert a link label in the active body/cell/region story. Native pending
    /// typing attributes apply first, then the explicit normalized link target.
    /// Replacement, formatting and caret publication form one native Undo step.
    /// The host owns URL validation/opening and label policy.
    pub fn insert_linked_text(
        &self,
        start_revision: u64,
        text: &str,
        link: Option<String>,
    ) -> Result<
        openapp_text::DocTransactionOutcome<()>,
        openapp_text::DocTransactionError<openapp_text::DocFormatError>,
    > {
        self.insert_text_command(start_revision, text, Some(link))
    }

    fn insert_text_command(
        &self,
        start_revision: u64,
        text: &str,
        link: Option<Option<String>>,
    ) -> Result<
        openapp_text::DocTransactionOutcome<()>,
        openapp_text::DocTransactionError<openapp_text::DocFormatError>,
    > {
        use openapp_text::{DocAddress, DocFormatError, DocTextEdit, DocTransactionError};
        self.input_ready(|| DocFormatError::InputBusy)?;
        if !self.session.has_text_target() || self.session.edit_state().selected_atomic.is_some() {
            return Err(DocTransactionError::Rejected(
                DocFormatError::InvalidSelection,
            ));
        }
        let pending = self
            .pending_format
            .try_borrow()
            .map_err(|_| DocTransactionError::Borrowed)?
            .clone();
        self.transaction(start_revision, |draft, state| {
            let at = Self::story_insertion_start(draft, state.selection)
                .ok_or(DocFormatError::InvalidSelection)?;
            if text.is_empty() {
                return Ok(());
            }
            let mut pending = pending.filter(|(anchor, patch)| *anchor == at && !patch.is_empty());
            if let Some(link) = link {
                let mut value = RichStyle::plain();
                openapp_text::RunEdit::Link(link)
                    .apply(&mut value)
                    .ok_or(DocFormatError::InvalidSelection)?;
                let mut patch = pending.take().map(|(_, patch)| patch).unwrap_or_default();
                patch.link = Some(value.link);
                pending = Some((at, patch));
            }
            let (selection, _) = Self::apply_native_text_input(
                draft,
                state.selection,
                DocTextEdit::Insert(text),
                pending,
                false,
            )
            .ok_or(DocFormatError::InvalidSelection)?;
            state.selection = selection;
            state.selected_atomic = None;
            if matches!(selection.caret, DocAddress::Document { .. }) {
                state.body_return = selection.caret;
            }
            Ok(())
        })
    }

    pub(super) fn edit_story_paragraphs_scoped(
        &self,
        edit: openapp_text::DocParagraphEdit,
    ) -> bool {
        self.edit_story_paragraphs_in(edit, false)
    }

    fn edit_story_paragraphs_in(
        &self,
        edit: openapp_text::DocParagraphEdit,
        whole_repaint: bool,
    ) -> bool {
        self.edit_story_properties(whole_repaint, |model, selection| {
            model.edit_paragraphs(selection, edit)
        })
    }

    fn edit_story_properties(
        &self,
        whole_repaint: bool,
        edit: impl FnOnce(&mut openapp_text::SharedRichDocEdit<'_>, openapp_text::DocSelection) -> bool,
    ) -> bool {
        let state = self.session.edit_state();
        if super::last_write_unrecorded(&self.model) {
            self.history.borrow_mut().clear();
        }
        let before = DocHistory::capture(&self.model.borrow_untracked(), state);
        if !edit(&mut self.model.borrow_mut(), state.selection) {
            return false;
        }
        self.history
            .borrow_mut()
            .record_capture(before, SnapshotSource::Structural);
        if whole_repaint {
            self.commit();
        } else {
            self.session.reconcile();
            self.publish_edit();
        }
        true
    }

    pub(super) fn apply_pending_in(
        model: &mut openapp_text::SharedRichDocEdit<'_>,
        at: openapp_text::DocAddress,
        caret: openapp_text::DocAddress,
        patch: PendingStyle,
    ) {
        use openapp_text::DocSelection;
        let selection = DocSelection::new(caret).with_anchor(Some(at));
        for edit in patch.ordered_edits() {
            let _ = model.edit_runs(selection, edit);
        }
    }

    /// Apply one closed character command to the current native selection.
    /// Selected bytes rewrite the existing story in one Undo step. A collapsed
    /// body/cell/region caret changes only its addressed pending typing slot.
    /// `value` is true only when pending input changed; `changed` reports source
    /// publication. Both false means a successful no-op. Refusals are atomic.
    pub fn edit_characters(
        &self,
        revision: u64,
        edit: openapp_text::RunEdit,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<openapp_text::DocFormatError>,
    > {
        self.edit_character_request(
            revision,
            edit,
            true,
            openapp_text::DocCharacterScope::TextOnly,
        )
    }

    fn edit_characters_normalized(
        &self,
        revision: u64,
        edit: openapp_text::RunEdit,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<openapp_text::DocFormatError>,
    > {
        self.edit_character_request(
            revision,
            edit,
            false,
            openapp_text::DocCharacterScope::TextOnly,
        )
    }

    /// Edit native character source using explicit ordinary-object eligibility.
    /// Uses the same query, admission, pending slot and Undo as edit_characters.
    pub fn edit_characters_in(
        &self,
        revision: u64,
        edit: openapp_text::RunEdit,
        scope: openapp_text::DocCharacterScope,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<openapp_text::DocFormatError>,
    > {
        self.edit_character_request(revision, edit, true, scope)
    }

    fn edit_character_request(
        &self,
        revision: u64,
        edit: openapp_text::RunEdit,
        authored: bool,
        scope: openapp_text::DocCharacterScope,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<openapp_text::DocFormatError>,
    > {
        use openapp_text::{
            DocFormatError as Format, DocTransactionError as Error, DocTransactionOutcome, RunEdit,
        };
        if !self.edit_gate.permits_edit() {
            return Err(Error::EditDenied);
        }
        if self.preedit.is_active() || !self.gesture.try_borrow().is_ok_and(|g| g.is_none()) {
            return Err(Error::Rejected(Format::InputBusy));
        }
        if !self.session.has_text_target() || self.session.edit_state().selected_atomic.is_some() {
            return Err(Error::Rejected(Format::InvalidSelection));
        }
        let selection = self.session.edit_state().selection;
        let query = {
            let model = self
                .model
                .try_borrow_untracked()
                .map_err(|_| Error::Borrowed)?;
            if model.version() != revision {
                return Err(Error::StaleRevision {
                    expected: revision,
                    actual: model.version(),
                });
            }
            model
                .run_format_in(selection, scope)
                .ok_or(Error::Rejected(Format::InvalidSelection))?
        };
        let mut normalized = RichStyle::plain();
        if edit.apply(&mut normalized).is_none() {
            return Err(Error::Rejected(Format::InvalidSelection));
        }
        let Some(insertion) = query.insertion_style() else {
            return self.transaction(revision, |draft, state| {
                if authored {
                    draft.edit_runs_in(state.selection, edit, scope)
                } else {
                    draft.edit_runs_normalized(state.selection, edit)
                }
                .ok_or(Format::InvalidSelection)?;
                Ok(false)
            });
        };
        let anchor = selection.caret;
        let before = self
            .pending_format
            .try_borrow()
            .map_err(|_| Error::Borrowed)?
            .clone();
        // A later absolute choice supersedes a pending inheritance reset for
        // that same native field. Other pending attributes remain independent.
        // The request is read through its own accessors (api-h2 lane E2):
        // its flag axis, its inheritance reset, its native field.
        let is_toggle = edit.flag().is_some_and(|(_, on)| on.is_none());
        if edit.inherited_field().is_none() && !is_toggle {
            if let Some(field) = edit.field() {
                if let Some((at, patch)) = self
                    .pending_format
                    .borrow_mut()
                    .as_mut()
                    .filter(|(at, _)| *at == anchor)
                {
                    let _ = at;
                    patch
                        .flags
                        .retain(|old| old.inherited_field() != Some(field));
                }
            }
        }
        // A pending Toggle or absolute Flag request on `format`.
        let flags_format =
            |edit: &RunEdit, format: RunFormat| edit.flag().is_some_and(|(f, _)| f == format);
        if let Some((format, on)) = edit.flag() {
            match on {
                None => {
                    let absolute = before.as_ref().filter(|(at, _)| *at == anchor).is_some_and(
                        |(_, patch)| {
                            patch.flags.iter().any(|edit| {
                                edit.flag().is_some_and(|(other, on)| {
                                    on.is_some()
                                        && (other == format
                                            || (format.is_script() && other.is_script()))
                                })
                            })
                        },
                    );
                    if absolute {
                        let style = before
                            .as_ref()
                            .filter(|(at, _)| *at == anchor)
                            .and_then(|(_, patch)| {
                                Self::pending_style_at(
                                    &self.model.borrow_untracked(),
                                    anchor,
                                    patch,
                                )
                            })
                            .unwrap_or_else(|| insertion.clone());
                        let on = !Self::flag_value(&style, format);
                        set_pending_value(&self.pending_format, anchor, |patch| {
                            patch.flags.retain(|edit| !flags_format(edit, format));
                            patch.flags.push(RunEdit::absolute_flag(format, on));
                        });
                    } else {
                        toggle_pending(&self.pending_format, anchor, format);
                    }
                }
                Some(on) => set_pending_value(&self.pending_format, anchor, |patch| {
                    patch.flags.retain(|edit| !flags_format(edit, format));
                    patch.flags.push(RunEdit::absolute_flag(format, on));
                }),
            }
        } else if let Some(field) = edit.inherited_field() {
            set_pending_value(&self.pending_format, anchor, |patch| {
                use openapp_text::RunStyleField;
                match field {
                    RunStyleField::Color => patch.color = None,
                    RunStyleField::Highlight => patch.highlight = None,
                    RunStyleField::Link => patch.link = None,
                    RunStyleField::FontFamily => patch.font_family = None,
                    RunStyleField::FontSize => patch.run_font_size = None,
                    _ => {}
                }
                patch.flags.retain(|old| old.field() != Some(field));
                patch.flags.push(RunEdit::Inherit(field));
            });
        } else if let Some(field) = edit.field() {
            use openapp_text::RunStyleField as Field;
            match field {
                Field::Color => set_pending_value(&self.pending_format, anchor, |p| {
                    p.color = Some(normalized.color)
                }),
                Field::Highlight => set_pending_value(&self.pending_format, anchor, |p| {
                    p.highlight = Some(normalized.highlight)
                }),
                Field::Link => set_pending_value(&self.pending_format, anchor, |p| {
                    p.link = Some(normalized.link)
                }),
                Field::FontFamily => set_pending_value(&self.pending_format, anchor, |p| {
                    p.font_family = Some(normalized.font_family)
                }),
                Field::FontSize => set_pending_value(&self.pending_format, anchor, |p| {
                    p.run_font_size = Some(normalized.font_size)
                }),
                // Language / kerning ride the flag list, one entry per field.
                Field::Shading
                | Field::Kerning
                | Field::Language
                | Field::EastAsianLanguage
                | Field::ComplexLanguage
                | Field::Bold
                | Field::Italic
                | Field::Underline
                | Field::Strikethrough
                | Field::Superscript
                | Field::Subscript => set_pending_value(&self.pending_format, anchor, |patch| {
                    patch.flags.retain(|old| old.field() != edit.field());
                    patch.flags.push(edit);
                }),
            }
        } else {
            // `RunEdit::Clear`: the one request that addresses every attribute.
            self.pending_format.borrow_mut().take();
        }
        let changed = before != *self.pending_format.borrow();
        if changed {
            // A real insertion-format choice ends the previous typing run.
            // No source/history entry is created; redundant requests keep
            // coalescing and Redo unchanged. Subsequent input owns one step.
            self.history.borrow_mut().break_run();
            crate::editor::caret::repaint(&self.editor_repaint);
        }
        Ok(DocTransactionOutcome::new(changed, false, revision))
    }

    /// Explicit whole-cell character formatting. Unlike a collapsed typing
    /// command this addresses every original-cell byte through the same rewrite.
    pub fn edit_cell_characters(
        &self,
        revision: u64,
        edit: openapp_text::RunEdit,
    ) -> Result<
        openapp_text::DocTransactionOutcome<()>,
        openapp_text::DocTransactionError<openapp_text::DocFormatError>,
    > {
        use openapp_text::{DocAddress, DocFormatError, DocSelection, DocTransactionError};
        if self.preedit.is_active() || !self.gesture.try_borrow().is_ok_and(|g| g.is_none()) {
            return Err(DocTransactionError::Rejected(DocFormatError::InputBusy));
        }
        self.transaction(revision, |draft, state| {
            let DocAddress::Cell {
                table,
                row,
                col,
                affinity,
                ..
            } = state.selection.caret
            else {
                return Err(DocFormatError::InvalidSelection);
            };
            let Some(openapp_text::ResolvedDocAddress::Cell { caret, .. }) =
                draft.resolve_address(state.selection.caret)
            else {
                return Err(DocFormatError::InvalidSelection);
            };
            let len = draft
                .block(caret.block)
                .as_table()
                .ok_or(DocFormatError::InvalidSelection)?
                .cell_or_default(caret.row, caret.col)
                .flat_len();
            let selection = DocSelection::new(DocAddress::Cell {
                table,
                row,
                col,
                pos: BytePos(len),
                affinity,
            })
            .with_anchor(Some(DocAddress::Cell {
                table,
                row,
                col,
                pos: BytePos(0),
                affinity,
            }));
            draft
                .edit_runs(selection, edit)
                .ok_or(DocFormatError::InvalidSelection)?;
            Ok(())
        })
    }

    /// One toolbar fold over the canonical body/cell/Region query projection.
    fn fold_story_caret_format(
        &self,
        styles: Vec<RichStyle>,
        props: Vec<openapp_text::ParagraphProps>,
    ) -> CaretFormat {
        // Run tier: the one vote every editor's read-back shares.
        let mut format = CaretFormat::from_runs(&styles);
        // Paragraph-tier: agreement across every covered cell paragraph, else
        // `None` — the document paragraph-props walk convention.
        fn agreed<T: PartialEq>(values: impl Iterator<Item = T>) -> Option<T> {
            let mut acc: Option<T> = None;
            for v in values {
                match &acc {
                    None => acc = Some(v),
                    Some(prev) if *prev != v => return None,
                    _ => {}
                }
            }
            acc
        }
        let base = self.font_size.get();
        format.align = agreed(props.iter().map(|p| p.align));
        format.paragraph_font_size = agreed(props.iter().map(|p| p.font_size.unwrap_or(base)));
        format.list = agreed(props.iter().map(|p| p.list));
        format.line_spacing = agreed(props.iter().map(|p| p.line_spacing));
        format.number_style = agreed(props.iter().map(|p| p.number_style));
        format
    }

    fn pending_style_at(
        model: &RichDocModel,
        at: openapp_text::DocAddress,
        patch: &PendingStyle,
    ) -> Option<RichStyle> {
        model
            .insertion_format(at)?
            .preview_run_edits(&patch.ordered_edits())
    }

    /// Complete immutable native text-format query for the current addressed
    /// selection. Stored and effective typography remain separate; a collapsed
    /// sample includes the actual native pending requests at that exact caret.
    /// Borrowed/invalid targets are unavailable without changing composition,
    /// source, session, pending input, history or Redo.
    pub fn run_format(&self) -> Option<openapp_text::DocRunFormat> {
        self.run_format_in(openapp_text::DocCharacterScope::TextOnly)
    }
    /// Query native character source with the same eligibility as edit_characters_in.
    /// Collapsed insertion still reads the one original pending typing slot.
    pub fn run_format_in(
        &self,
        scope: openapp_text::DocCharacterScope,
    ) -> Option<openapp_text::DocRunFormat> {
        let _ = self.version.get();
        self.session.track();
        let selection = self.session.edit_state().selection;
        let query = {
            let model = self.model.try_borrow_untracked().ok()?;
            let _ = self.model.revision_signal().get();
            model.run_format_in(selection, scope)?
        };
        let pending = self.pending_format.try_borrow().ok()?;
        let edits = pending
            .as_ref()
            .filter(|(at, _)| *at == selection.caret)
            .map(|(_, patch)| patch.ordered_edits())
            .unwrap_or_default();
        query.with_insertion_edits(&edits)
    }
    fn story_caret_format(&self) -> CaretFormat {
        let Some(query) = self.run_format() else {
            return self.fold_story_caret_format(Vec::new(), Vec::new());
        };
        let mut styles = query.styles().to_vec();
        styles.extend(query.insertion_style().cloned());
        self.fold_story_caret_format(styles, query.paragraphs().to_vec())
    }

    /// The live document caret, clamped through the model — the position a
    /// caret-addressed insert (e.g. [`Self::insert_rule`]) acts at, and the
    /// read half of the consumer's caret gap. This reads current canonical
    /// state and tracks its session/model dependencies in a reactive scope.
    /// During cell TEXT mode this body projection retains the parked return;
    /// native caret geometry and accessibility address the current text story.
    pub fn caret(&self) -> DocCaret {
        let _ = self.version.get();
        self.session.track();
        self.model
            .borrow_untracked()
            .clamp(self.session.body_caret().at)
    }

    /// The active selection as a normalized `start..end` range with both
    /// endpoints clamped, or `None` when the caret is collapsed — the handle
    /// mirror of `RichDocArea::selection_for_test` semantics. `None` is
    /// returned both when no anchor is armed and when the anchor coincides with
    /// the caret (a zero-width selection is not a selection).
    pub fn selection(&self) -> Option<Range<DocCaret>> {
        let _ = self.version.get();
        self.session.track();
        let (a, b) = self
            .model
            .borrow_untracked()
            .selection_range(self.session.body_anchor()?, self.session.body_caret().at);
        (a != b).then_some(a..b)
    }

    /// The document's plain text (`\n` between blocks — [`RichDocModel::full_text`]),
    /// borrowed from the shared model: the editors' common text read. The view
    /// reads the document as it is when read; `TextView::snapshot` keeps a
    /// frozen copy. [`Self::selected_text`] reads the selection in the same
    /// shape, as a snapshot.
    pub fn text(&self) -> openapp_text::TextView {
        self.model.text_view()
    }

    /// Byte length of [`Self::text`].
    pub fn length(&self) -> usize {
        self.model.borrow_untracked().full_text().len()
    }

    /// Reactive view of [`Self::text`]: the shared model's plain-text
    /// publication, published at every managed edit that changes the text
    /// (a formatting-only edit does not fire it).
    pub fn text_signal(&self) -> ReadSignal<openapp_text::TextView> {
        self.model.text_signal()
    }

    /// Reactive [`Self::length`] (the shared model's publication).
    pub fn length_signal(&self) -> ReadSignal<usize> {
        self.model.length_signal()
    }

    /// Reactive focus flag: `true` while the node carries the runtime's FOCUS
    /// bit; `false` before mount. Each call mints a `derived`
    /// owned by the returned [`ReadSignal`], like [`Self::selection_signal`].
    pub fn has_focus_signal(&self) -> ReadSignal<bool> {
        let states = self.edit_gate.states.clone();
        derived(move || {
            states
                .get()
                .is_some_and(|bits| bits & openapp_widget::pseudo::FOCUS != 0)
        })
    }

    /// Shared model revision. Every managed document mutation publishes,
    /// including external edits and edits originating in another view.
    pub fn version_signal(&self) -> ReadSignal<u64> {
        self.version.clone()
    }

    /// Read-only body-caret projection of the canonical session. Normal derived
    /// settlement updates retained observations; commands needing current body
    /// facts use [`Self::caret`]. Cell TEXT mode retains the parked body return.
    /// An atomic selection endpoint can project to an exclusive body boundary;
    /// [`Self::caret`] clamps it to an ordinary insertion position.
    pub fn caret_signal(&self) -> ReadSignal<DocCaret> {
        self.caret_at.clone()
    }

    /// **Observable selection.** A `derived` reporting the live
    /// selection as a normalized `(min, max)` pair, or `None` when the caret is
    /// collapsed — the reactive mirror of [`Self::selection`]. Recomputes when
    /// EITHER the caret or the anchor moves (both are tracked inside the derived),
    /// so a subscriber sees `None -> Some` on a shift-extend / drag and
    /// `Some -> None` on a collapse. `None` is reported both when no anchor is
    /// armed and when the anchor coincides with the caret (a zero-width selection
    /// is not a selection).
    ///
    /// Each call mints a fresh `derived` owned by the returned [`ReadSignal`]
    /// (last-handle-drop reclaim); hold the handle for as long as you observe it.
    pub fn selection_signal(&self) -> ReadSignal<Option<Range<DocCaret>>> {
        let model = self.model.clone();
        let caret = self.caret.clone();
        let anchor = self.anchor.clone();
        let version = self.version.clone();
        derived(move || {
            let _ = version.get();
            let m = model.borrow_untracked();
            let focus = caret.get().at;
            match anchor.get() {
                Some(a) => {
                    let (anchor, caret) = m.selection_range(a, focus);
                    if anchor == caret {
                        None
                    } else {
                        Some(anchor.min(caret)..anchor.max(caret))
                    }
                }
                None => None,
            }
        })
    }

    /// **The selected ATOMIC block, re-validated.** `Some(block)`
    /// while a rule/embed/table/break is selected as a unit (the click-to-
    /// select story), `None` otherwise — the SAME re-validation the widget's
    /// `selected_atomic` applies (a stored index gone stale under an
    /// undo/restore, or no longer addressing an atomic block, reads `None`).
    /// This is what an app-side chrome layer ([`RichDocArea::chrome_layer`]) needs
    /// OUTSIDE the paint callback: which block to outline / anchor resize
    /// handles to.
    pub fn selected_block(&self) -> Option<usize> {
        let block = self.session.selected_block()?;
        let m = self.model.borrow_untracked();
        (block < m.block_count() && m.block(block).is_atomic()).then_some(block)
    }

    /// **The WRITE mirror of [`Self::selected_block`].** Seat a
    /// whole-block selection on the ATOMIC block `id` (its stable id, which
    /// survives an insert above) — a
    /// rule/image/table/break selected as one unit — returning `true` iff the
    /// selection was seated. This is what an app's claiming chrome layer
    /// needs: the layer lets the app CLAIM a press, and this gives the claim
    /// somewhere to put the resulting selection (the built-in click-to-select
    /// only reaches rules/images/breaks/tables through the pointer). The
    /// reactive read half is [`Self::selected_block`] / [`Self::selected_block_signal`],
    /// off which a block-selection chrome (outline + handles via
    /// a chrome layer) re-renders.
    ///
    /// Rejected (returns `false`, the prior selection untouched) when `id`
    /// names no block of this document, addresses a PARAGRAPH (text blocks are not selected as a
    /// unit — [`Self::select`] arms a text selection instead), or a table
    /// cell edit is live (the parked document caret/selection must not move out
    /// from under it — the same `Self::cell_edit_active` refusal
    /// [`Self::set_caret`] / [`Self::select`] take).
    ///
    /// On success the caret is parked at the block start (clamped FORWARD onto
    /// the neighbouring paragraph, so a follow-up keystroke lands sensibly), any
    /// text selection is dropped (a block and a text selection are mutually
    /// exclusive), a fresh coalescing run is broken, and the whole-widget damage
    /// counter is bumped (a handle op carries no `EventCtx` band) so the next
    /// frame repaints the outline.
    pub fn select_block(&self, id: BlockId) -> bool {
        if self.session.region_edit_active() {
            return false;
        }
        // Refuse while a cell edit is live (parked-caret invariant).
        if self.cell_edit_active() {
            return false;
        }
        let Some(idx) = self
            .model
            .borrow_untracked()
            .blocks()
            .position(|block| block.id() == id && block.is_atomic())
        else {
            return false;
        };
        self.history.borrow_mut().break_run();
        let caret = self.model.borrow_untracked().clamp(DocCaret {
            block: idx,
            pos: BytePos(0),
        });
        self.session.set_body_anchor(None);
        self.session.set_body_caret(Placed::down(caret));
        self.session.set_selected(Some(idx));
        // Handle ops carry no `EventCtx` damage band; the whole-widget bump is
        // the honest floor (paint only subscribes the mounted repaint channel + scroll).
        crate::editor::caret::repaint(&self.editor_repaint);
        true
    }

    /// **The canonical [`WidgetId`] the arena minted for this
    /// document area.** `None` until the widget is inserted into an arena;
    /// once inserted, the arena writes the id through
    /// [`openapp_widget::MountCtx::publish_id`] and every handle clone observes the same
    /// value.
    ///
    /// The companion to [`crate::TextFieldBuilder::submit_focus`]: a
    /// toolbar field that releases focus on Enter blurs to NOWHERE, so the app
    /// needs a way to aim focus back AT the page. With this id and an
    /// [`EventCtx::request_focus`] (or a mount-time
    /// [`openapp_widget::WidgetArena::register_initial_focus`]) the app can
    /// hand the keyboard to the document, so the next keystroke after the
    /// spinner's Enter types onto the page rather than being dropped.
    pub fn widget_id(&self) -> Option<WidgetId> {
        self.widget_id_cell.peek()
    }

    /// **Observable selected block.** The reactive mirror of
    /// [`Self::selected_block`]: a `derived` an app keys its block-selection
    /// chrome off (outline + handle overlay re-render on select/deselect).
    /// Recomputes when the widget's selection SSOT changes AND when the
    /// document version moves (an undo/restore can invalidate the stored
    /// index without touching the selection signal — the version track keeps
    /// the re-validation live). Same shape as [`Self::selection_signal`]:
    /// each call mints a fresh `derived` owned by the returned [`ReadSignal`];
    /// hold the handle for as long as you observe it.
    pub fn selected_block_signal(&self) -> ReadSignal<Option<usize>> {
        let model = self.model.clone();
        let selected = self.selected_block.clone();
        let version = self.version.clone();
        derived(move || {
            let _ = version.get();
            let block = selected.get()?;
            let m = model.borrow_untracked();
            (block < m.block_count() && m.block(block).is_atomic()).then_some(block)
        })
    }

    /// Toggle a run format over the selection (the engine's
    /// all-set→clear toolbar convention). A COLLAPSED caret arms a
    /// pending flip for the next insertion — the same slot
    /// the keyboard shortcuts use.
    pub fn toggle_format(&self, fmt: RunFormat) {
        let _ = self
            .edit_characters_normalized(self.model.revision(), openapp_text::RunEdit::Toggle(fmt));
    }

    /// **Absolute-SET one run-format flag over the selection in ONE undo
    /// step.** The absolute-set twin of [`Self::toggle_format`]: where the toggle
    /// probes the span and FLIPS (the all-set→clear toolbar convention), this
    /// drives every spanned character to `on` unconditionally — `on == true` sets
    /// the flag everywhere, `on == false` clears it — delegating to
    /// [`RichDocModel::set_run_format`]. This is what a consumer wants when the
    /// desired state is KNOWN (an AI turn that must make a run bold, not "flip its
    /// boldness"). Returns `true` when the command applied (a version-silent no-op
    /// included — see below).
    ///
    /// **Version-silent on a redundant re-apply (T-idempotence).** The pre-set
    /// snapshot is kept — and the version mirror + repaint fire — ONLY when the
    /// model actually changes: an absolute set over an already-conforming span
    /// (every run already at `on`) records NO undo entry and bumps NO version,
    /// mirroring the model op's own idempotent silence, so a double-set adds no
    /// history. Mirrors [`Self::clear_run_style`]'s conditional commit.
    ///
    /// **Super/subscript exclusion fires ONLY on rewritten runs.** The model op
    /// rewrites only runs that DISAGREE with `on`, so its super/subscript mutual
    /// exclusion (setting one script clears the other) applies solely to runs
    /// actually changed: a run ALREADY at `on` keeps its opposite-script flag
    /// untouched. Setting `Superscript` `true` over a span where some runs are
    /// already superscript never re-touches those runs (their absent subscript is
    /// left as-is).
    ///
    /// **Collapsed caret (no selection).** With nothing selected there is no run
    /// to rewrite. The `pending_format` slot models a boolean flag only as a FLIP
    /// (there is no "pending absolute set" for a bool axis), so the HONEST
    /// absolute-set equivalent is armed: the effective current state at the caret
    /// — the character BEFORE it (the typing-continues-the-left-neighbor
    /// convention), folded through any pending flip already armed here — is probed,
    /// and a pending flip is armed ONLY when that state DIFFERS from `on`. Setting
    /// `on == true` where the next keystroke would already be bold is a no-op;
    /// setting it where it would not arms the flip; a redundant set never
    /// double-arms (a second identical set is idempotent). Returns `true`.
    ///
    /// Body, original-cell and region text use the same selected/pending semantics.
    pub fn set_format(&self, fmt: RunFormat, on: bool) -> bool {
        self.edit_characters_normalized(
            self.model.revision(),
            openapp_text::RunEdit::absolute_flag(fmt, on),
        )
        .is_ok()
    }

    pub(super) fn flag_value(style: &RichStyle, format: RunFormat) -> bool {
        format.is_set_in(style)
    }

    /// Set or clear semantic headings on the selected body/cell paragraphs in
    /// one native history step. Font size and other visual styling are unchanged.
    pub fn set_heading_level(&self, level: Option<openapp_text::HeadingLevel>) {
        self.edit_story_paragraphs_in(openapp_text::DocParagraphEdit::Heading(level), true);
    }

    /// Tracked native heading snapshot, retaining stable body and cell addresses.
    pub fn outline(&self) -> openapp_text::DocOutline {
        self.model.borrow().outline()
    }

    /// Set normalized insets on the current body/cell story in one history step.
    pub fn set_paragraph_indents(&self, indents: openapp_text::ParagraphIndents) {
        self.edit_story_paragraphs_in(openapp_text::DocParagraphEdit::Indents(indents), true);
    }

    /// Set normalized before/after spacing on the current body/cell story in one history step.
    pub fn set_paragraph_spacing(&self, spacing: openapp_text::ParagraphSpacing) {
        self.edit_story_paragraphs_in(openapp_text::DocParagraphEdit::Spacing(spacing), true);
    }

    /// Set custom tab stops on the active story in the same native Undo history.
    /// None resumes named inheritance; Some(default) explicitly clears stops.
    pub fn set_paragraph_tabs(&self, tabs: Option<openapp_text::ParagraphTabs>) -> bool {
        let tabs = tabs.map_or(
            openapp_text::DocParagraphTabChange::Restore,
            openapp_text::DocParagraphTabChange::Set,
        );
        self.edit_paragraph_batch(
            self.model.revision(),
            &openapp_text::DocParagraphBatch::default()
                .with_edits(Vec::new())
                .with_tabs(tabs),
        )
        .is_ok_and(|out| out.changed)
    }

    /// Set native-line pagination controls on the active story in one Undo step.
    pub fn set_paragraph_pagination(&self, policy: openapp_text::ParagraphPagination) {
        self.edit_story_paragraphs_in(openapp_text::DocParagraphEdit::Pagination(policy), true);
    }

    /// Set the spanned paragraphs' alignment.
    pub fn set_alignment(&self, align: TextAlign) {
        self.edit_story_paragraphs_in(openapp_text::DocParagraphEdit::Alignment(align), true);
    }

    /// Set the spanned paragraphs' line-spacing multiplier — the natural
    /// line-advance scale (Word parity: `2.0` = truly double; `1.0` = no
    /// override). Mirrors [`Self::set_alignment`] (one undo step, one version
    /// bump per changed paragraph). The model op HARDENS `spacing` through the
    /// `finite_positive_line_height` SSOT, so a non-finite / `<= 0` value
    /// becomes `1.0` before storage.
    pub fn set_line_spacing(&self, spacing: f32) {
        self.edit_story_paragraphs_in(openapp_text::DocParagraphEdit::LineSpacing(spacing), true);
    }

    /// Set the spanned paragraphs' fixed numbering convention. A
    /// non-[`NumberStyle::Auto`] style is honored at every list depth; `Auto`
    /// restores the legacy depth-cycled markers. Mirrors
    /// [`Self::set_alignment`] (one undo step, one version bump per changed
    /// paragraph).
    pub fn set_number_style(&self, style: NumberStyle) {
        self.edit_story_paragraphs_in(openapp_text::DocParagraphEdit::NumberStyle(style), true);
    }

    /// Set (or clear) the spanned paragraphs' font-size override — the
    /// PARAGRAPH-level size.
    ///
    /// **Paragraph base vs run override.** This is the block-tier size:
    /// it becomes each paragraph's BASE shaping size (`None` inherits the
    /// widget base). A per-run override set via [`Self::set_run_font_size`]
    /// layers ON TOP of it — a run without its own size shapes at this
    /// paragraph size, a run WITH one shapes at the run size (and a
    /// super/subscript run scales off whichever size is effective). The pair is
    /// reflected separately on [`CaretFormat`]: `paragraph_font_size` (this
    /// paragraph's effective size) and `run_font_size` (the run override).
    /// When both are set, the run size wins for that run.
    pub fn set_paragraph_font_size(&self, size: Option<f32>) {
        self.edit_story_paragraphs_in(openapp_text::DocParagraphEdit::FontSize(size), true);
    }

    /// Step each spanned paragraph's font size from its EFFECTIVE size
    /// (override or widget base), clamped 6..=96 — the Accelerator+Shift+.
    /// and Accelerator+Shift+, op (Cmd on macOS, Ctrl on Windows and Linux).
    /// Like [`Self::set_paragraph_font_size`], this is the PARAGRAPH-level
    /// size (the base a [`Self::set_run_font_size`] override layers on top of).
    pub fn step_paragraph_font_size(&self, delta: f32) {
        self.edit_story_paragraphs_in(
            openapp_text::DocParagraphEdit::step_font_size(delta, self.font_size.get()),
            true,
        );
    }

    /// Set (or clear, `None`) the RUN-level foreground color over the
    /// selection — a valued run op. A COLLAPSED caret arms it as a pending
    /// assignment for the next insertion (the same slot ⌘B uses); a second set
    /// at the same caret replaces the pending value, and `set_color(None)`
    /// pends CLEARING the inherited color. Delegates to
    /// [`RichDocModel::set_run_color`] (inline-object bytes skipped;
    /// per-run attributes preserved; one undo step).
    pub fn set_color(&self, color: Option<Color>) {
        let _ = self
            .edit_characters_normalized(self.model.revision(), openapp_text::RunEdit::Color(color));
    }

    /// Set (or clear, `None`) the RUN-level highlight (background wash) over the
    /// selection — a valued run op. Collapsed-caret pending + delegation
    /// semantics mirror [`Self::set_color`]
    /// ([`RichDocModel::set_run_highlight`]).
    pub fn set_highlight(&self, color: Option<Color>) {
        let _ = self.edit_characters_normalized(
            self.model.revision(),
            openapp_text::RunEdit::Highlight(color),
        );
    }

    /// Set (or clear, `None`) the RUN-level link target over the selection —
    /// a valued run op. Collapsed-caret pending + delegation semantics mirror
    /// [`Self::set_color`] ([`RichDocModel::set_run_link`]).
    pub fn set_link(&self, link: Option<String>) {
        let _ = self
            .edit_characters_normalized(self.model.revision(), openapp_text::RunEdit::Link(link));
    }

    /// Set (or clear, `None`) the RUN-level font-family override over the
    /// selection — a valued run op (a run override on top of the paragraph's
    /// base family). Collapsed-caret pending + delegation semantics mirror
    /// [`Self::set_color`] ([`RichDocModel::set_run_font_family`], which
    /// normalizes `Some("")` to `None`).
    pub fn set_font_family(&self, family: Option<String>) {
        let _ = self.edit_characters_normalized(
            self.model.revision(),
            openapp_text::RunEdit::FontFamily(family),
        );
    }

    /// Set (or clear, `None`) the RUN-level font-size override over the
    /// selection — a valued run op. This is the per-RUN size that layers on
    /// top of the paragraph base size (contrast
    /// [`Self::set_paragraph_font_size`], which is the paragraph-level size);
    /// for the run it covers, the run size wins over the paragraph size. A non-finite or `<= 0.0` `size` is REJECTED
    /// at the door (decision 4): the whole call is a no-op — nothing is written
    /// over a selection AND no pending assignment is armed at a collapsed caret
    /// (so a garbage value never reaches the toolbar read-back). Collapsed-caret
    /// pending + delegation semantics otherwise mirror [`Self::set_color`]
    /// ([`RichDocModel::set_run_font_size`]).
    pub fn set_run_font_size(&self, size: Option<f32>) {
        let _ = self.edit_characters_normalized(
            self.model.revision(),
            openapp_text::RunEdit::FontSize(size),
        );
    }

    /// **Clear ALL run-level formatting over the selection in ONE undo
    /// step.** Strips the six [`RunFormat`] flags AND every valued run attribute
    /// (color / highlight / link / font_family / run font-size) at once —
    /// delegating to [`RichDocModel::clear_run_style`] — so the widget's own
    /// Cmd/Ctrl+Z restores the whole pre-clear formatting in a SINGLE step (the
    /// consumer's "clear formatting" toolbar button, instead of chaining up to
    /// ten separate `set_run_*` / `toggle_format` calls that would each be their
    /// own undo entry). This is the RUN tier only — paragraph properties
    /// (alignment / list / spacing / number style / the PARAGRAPH font size) are
    /// untouched. Returns `true` when the command applied.
    ///
    /// **Version-silent on a no-op (T-idempotence).** The pre-clear snapshot is
    /// kept ONLY when the model actually changes: a clear over an
    /// already-plain selection records no undo entry and bumps no version
    /// (mirroring the model op's own idempotent silence), so a double-press adds
    /// no history.
    ///
    /// **Collapsed caret (no selection).** With nothing selected there is no run
    /// to rewrite, so the model is left untouched (no history entry, no version
    /// bump); instead any ARMED pending format — the flip flags AND the valued
    /// assignments waiting for the next keystroke (the `pending_format` slot ⌘B /
    /// `set_color` arm) — is disarmed, so the NEXT typed character arrives plain.
    /// Returns `true`.
    ///
    /// Body, original-cell and region text use the same selected/pending semantics.
    pub fn clear_run_style(&self) -> bool {
        self.edit_characters_normalized(self.model.revision(), openapp_text::RunEdit::Clear)
            .is_ok()
    }

    /// Toggle the spanned paragraphs' list style (all-set→clear).
    pub fn toggle_list(&self, style: ListStyle) {
        self.edit_story_paragraphs_in(openapp_text::DocParagraphEdit::ToggleList(style), true);
    }

    /// Select the whole document.
    pub fn select_all(&self) {
        crate::editor::selection::select_all(self.clone());
    }

    /// **Programmatic caret placement (the WRITE half of the caret gap).**
    /// Move the document caret to `caret` and COLLAPSE any selection, so an app
    /// can position the caret after an app-driven insert or jump it to a
    /// computed location WITHOUT synthesizing a pointer gesture (the read half
    /// is [`Self::caret`] / [`Self::caret_signal`]).
    ///
    /// `caret` is CLAMPED through [`RichDocModel::clamp`]: a past-end byte
    /// offset snaps to the paragraph end, an out-of-range block index to the
    /// last block, and a caret addressing an ATOMIC block parks FORWARD onto the
    /// next paragraph (the park-forward rule — the stored caret never sits
    /// on a rule/embed). The anchor is dropped (a collapsed caret is not a
    /// selection) and any atomic-block selection is cleared: this places a TEXT
    /// caret, the mirror of a plain pointer press landing at `caret`. It does
    /// NOT select the atomic a click would (a click on a rule selects it as a
    /// unit; `set_caret` only positions the text caret the clamp resolves).
    ///
    /// Requests mounted repaint so the next frame shows the new placement.
    /// Read-only caret and selection observations follow normal settlement.
    /// No text or model revision changes.
    ///
    /// **During a cell edit.** A no-op while a table cell edit is live (see
    /// `Self::cell_edit_active`): moving the parked document caret out from
    /// under the live cell edit requires explicit dismissal. [`Self::select_all`]
    /// instead selects the current body or cell text story.
    pub fn set_caret(&self, caret: DocCaret) {
        self.explicit_reveal.set(None);
        self.finish_region_edit();
        // FT-9: refuse while a cell edit is live (see `cell_edit_active`) — the
        // parked document caret must not move out from under the live edit.
        if self.cell_edit_active() {
            return;
        }
        let clamped = self.model.borrow_untracked().clamp(caret);
        if self.session.body_caret().at == clamped
            && self.session.body_anchor().is_none()
            && self.session.selected_block().is_none()
        {
            return;
        }
        // A programmatic placement starts a fresh coalescing run (the same
        // break the gesture caret placement + `select_all` take), so the next
        // typing op does not merge into a pre-move undo run.
        self.history.borrow_mut().break_run();
        self.session.set_selected(None);
        self.session.set_body_anchor(None);
        self.session.set_body_caret(Placed::down(clamped));
        // Handle ops carry no `EventCtx` damage band; the whole-widget bump is
        // the honest floor (paint only subscribes the mounted repaint channel + scroll).
        crate::editor::caret::repaint(&self.editor_repaint);
    }

    /// **Programmatic SELECTION placement (the find-result-focus seam).**
    /// Arm a text selection from `range.start` (the anchor, the fixed end) to
    /// `range.end` (the focus, where the caret lands); a reversed range is a
    /// backward selection — the same anchor..focus meaning as the five text
    /// editors' `select`. The WRITE half a find/replace uses to
    /// focus a match; the reactive read half is [`Self::selection`] /
    /// [`Self::selection_signal`], which report the range normalized.
    ///
    /// Both endpoints CLAMP exactly as [`Self::set_caret`] describes (past-end
    /// offsets, out-of-range block indices, atomic-block park-forward). Any
    /// atomic-block selection is cleared (a text selection and a block selection
    /// are mutually exclusive). A zero-width result — the two clamped endpoints
    /// coincide — is a collapsed caret, not a selection: [`Self::selection`]
    /// then reports `None`.
    ///
    /// Damage-correct exactly as [`Self::set_caret`]: bumps whole-widget damage
    /// and fires the caret / selection signals with the clamped endpoints;
    /// no bytes move, so the version + squiggle overlay are untouched.
    ///
    /// **During a cell edit.** A no-op while a table cell edit is live (see
    /// `Self::cell_edit_active`), for the same parked-caret reason as
    /// [`Self::set_caret`] / [`Self::select_all`].
    pub fn select(&self, range: Range<DocCaret>) {
        let (anchor, focus) = (range.start, range.end);
        self.finish_region_edit();
        // FT-9: refuse while a cell edit is live (see `cell_edit_active`).
        if self.cell_edit_active() {
            return;
        }
        let (anchor, focus) = {
            let m = self.model.borrow_untracked();
            (m.clamp(anchor), m.clamp(focus))
        };
        if self.session.body_caret().at == focus
            && self.session.body_anchor() == Some(anchor)
            && self.session.selected_block().is_none()
        {
            return;
        }
        self.history.borrow_mut().break_run();
        self.session.set_selected(None);
        self.session.set_body_anchor(Some(anchor));
        self.session.set_body_caret(Placed::down(focus));
        crate::editor::caret::repaint(&self.editor_repaint);
    }

    /// Replace `range` with `replacement` (`\n` splits paragraphs) as ONE
    /// undo step. The new text looks like the first character it replaces. The
    /// caret lands after it (returned) and the selection is cleared — the
    /// editors' one write door, in the document's position unit.
    ///
    /// Both endpoints must address the document exactly: a block that exists,
    /// a paragraph offset on a UTF-8 boundary within the paragraph, offset 0
    /// on a structural block (a rule, table, embed or break), or the exclusive
    /// document end `DocCaret { block: block_count, pos: 0 }`; and
    /// `range.start <= range.end`. Anything else is
    /// [`TextError::InvalidByteRange`] and changes nothing. While a table-cell
    /// edit is live the write is refused with
    /// [`TextError::EditInProgress`]. A live header/footer region edit is
    /// finished first, as [`Self::select`] does.
    pub fn replace(
        &self,
        range: Range<DocCaret>,
        replacement: &str,
    ) -> Result<DocCaret, TextError> {
        self.replace_with(range.clone(), |model| {
            model.replace_range(range.start, range.end, replacement)
        })
    }

    fn replace_with(
        &self,
        range: Range<DocCaret>,
        write: impl FnOnce(&mut openapp_text::SharedRichDocEdit<'_>) -> DocCaret,
    ) -> Result<DocCaret, TextError> {
        {
            let m = self.model.borrow_untracked();
            let valid = |c: DocCaret| {
                if c.block == m.block_count() {
                    return c.pos.0 == 0;
                }
                if c.block > m.block_count() {
                    return false;
                }
                match m.block(c.block).as_paragraph() {
                    Some(p) => p.text().as_str().is_char_boundary(c.pos.0),
                    None => c.pos.0 == 0,
                }
            };
            if !valid(range.start) || !valid(range.end) || range.start > range.end {
                return Err(TextError::InvalidByteRange);
            }
        }
        self.finish_region_edit();
        if self.cell_edit_active() {
            return Err(TextError::EditInProgress);
        }
        self.preedit.cancel(&self.editor_repaint);
        self.record();
        let at = write(&mut self.model.borrow_mut());
        self.session.set_selected(None);
        self.session.set_body_anchor(None);
        self.session.set_body_caret(Placed::down(at));
        self.commit();
        Ok(at)
    }

    /// Replace the whole document's text with `text` (one undo step; `\n`
    /// splits paragraphs), without the formatting of the text before it.
    pub fn set_text(&self, text: &str) {
        let (start, end) = (DocCaret::start(), self.document_end());
        let _ = self.replace_with(start..end, |model| {
            let at = model.delete_range(start, end);
            model.insert_multiline(at, text)
        });
    }

    /// Empty the document (one undo step) — `set_text("")`.
    pub fn clear(&self) {
        self.set_text("");
    }

    /// The exclusive document end: the last paragraph's end, or past a
    /// trailing structural block.
    fn document_end(&self) -> DocCaret {
        let m = self.model.borrow_untracked();
        let last = m.block_count() - 1;
        m.block(last).as_paragraph().map_or(
            DocCaret {
                block: m.block_count(),
                pos: BytePos(0),
            },
            |p| DocCaret {
                block: last,
                pos: p.len(),
            },
        )
    }

    /// The active selection's plain text (`\n` between paragraphs), or
    /// `None` when the caret is collapsed — in the same [`TextView`] shape as
    /// [`Self::text`] (`.to_string()` gives a `String`). A snapshot taken at
    /// the call: a later edit does not change it.
    ///
    /// [`TextView`]: openapp_text::TextView
    pub fn selected_text(&self) -> Option<openapp_text::TextView> {
        let copy = self.prepared_selection_clip()?;
        let renderer = self.object_renderer.borrow().clone();
        Some(openapp_text::TextView::from(
            copy.transfer(|payload| object_alt_text(renderer.as_deref(), payload))
                .plain,
        ))
    }

    /// Capture only source bytes, native rich payloads and accepted field
    /// labels. Application descriptions run after all live borrows are gone.
    fn prepared_selection_clip(&self) -> Option<openapp_text::PreparedDocClip> {
        let state = self.session.edit_state();
        let fields = self.index.borrow().prepared_fields();
        let occurrence = match state.selection.caret {
            openapp_text::DocAddress::Region { .. } => state.region_occurrence.map(|hint| {
                openapp_text::DocFieldOccurrence::new(hint.page)
                    .with_region_role(hint.running_role())
            }),
            openapp_text::DocAddress::Cell { .. } => self.table_occurrence.get().map(|hint| {
                openapp_text::DocFieldOccurrence::new(hint.page).with_column(Some(hint.column))
            }),
            openapp_text::DocAddress::Document { .. } => None,
        };
        self.model
            .borrow_untracked()
            .slice_selection_with_fields_at(state.selection, fields.as_ref(), occurrence)
    }

    /// Copy the selection to the system clipboard (the ⌘C op — also the
    /// context menu's Copy row). `false` when nothing is selected.
    ///
    /// Each inline object in the selection is written to
    /// the system clipboard as its alt text (`object_alt_text`) and, for a
    /// possible in-document paste, the rich slice (objects with payload `Rc`
    /// identity) is stashed in-process (`write_object_clipboard`).
    pub fn copy(&self) -> bool {
        crate::editor::clipboard::command(
            self.document_view
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade),
            self,
            crate::editor::clipboard::ClipboardCommand::Copy,
        )
    }

    /// Cut the selection to the clipboard as ONE undo step (the ⌘X op —
    /// also the context menu's Cut row). `false` when nothing is selected.
    /// Objects ride the clipboard exactly as [`Self::copy`] describes.
    pub fn cut(&self) -> bool {
        crate::editor::clipboard::command(
            self.document_view
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade),
            self,
            crate::editor::clipboard::ClipboardCommand::Cut,
        )
    }

    /// Paste the clipboard, replacing any selection, as ONE undo step (the
    /// ⌘V op — also the context menu's Paste row). `false` when the clipboard
    /// holds no text.
    ///
    /// When the clipboard still holds exactly what a prior
    /// copy/cut wrote AND that selection carried objects, the objects are
    /// re-materialized in-place with their payload `Rc` identity preserved (an
    /// in-document round-trip); otherwise the clipboard's (CRLF-normalized)
    /// plain text is inserted, multiline splitting paragraphs.
    pub fn paste(&self) -> bool {
        crate::editor::clipboard::command(
            self.document_view
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade),
            self,
            crate::editor::clipboard::ClipboardCommand::Paste,
        )
    }

    /// Insert one inline object into the active body or original cell story,
    /// replacing its text selection as one native Structural Undo step. The
    /// installed renderer measures/paints the fresh ObjectId's shared payload.
    /// Invalid or edit-denied targets return None without changing history.
    /// A live cell keeps the body caret parked; the common native session owns
    /// the resulting selection and the existing history restores both together.
    pub fn insert_object(&self, payload: Rc<dyn Any>) -> Option<ObjectId> {
        let revision = self.model.try_borrow_untracked().ok()?.version();
        self.insert_object_command(revision, payload)
            .ok()
            .map(|outcome| outcome.value)
    }

    /// Insert an ordinary immutable object through the native revision-checked
    /// input boundary. Active composition/gestures, unavailable text targets,
    /// stale/borrowed/denied edits refuse before source, pending input or history
    /// changes. The same native pending rules as ordinary typing apply.
    pub fn insert_object_command(
        &self,
        revision: u64,
        payload: Rc<dyn Any>,
    ) -> Result<
        openapp_text::DocTransactionOutcome<ObjectId>,
        openapp_text::DocTransactionError<openapp_text::DocObjectError>,
    > {
        use openapp_text::{DocObjectError, DocTransactionError};
        self.input_ready(|| openapp_text::DocObjectError::InputBusy)?;
        if !self.session.has_text_target() || self.session.edit_state().selected_atomic.is_some() {
            return Err(DocTransactionError::Rejected(
                DocObjectError::InvalidSelection,
            ));
        }
        let pending = self
            .pending_format
            .try_borrow()
            .map_err(|_| DocTransactionError::Borrowed)?
            .clone();
        self.transaction(revision, |draft, state| {
            let at = Self::story_insertion_start(draft, state.selection)
                .ok_or(DocObjectError::InvalidSelection)?;
            let edits = pending
                .filter(|(anchor, patch)| *anchor == at && !patch.is_empty())
                .map(|(_, patch)| patch.ordered_edits())
                .unwrap_or_default();
            let (selection, id) = draft
                .insert_object_selection_with_edits(state.selection, payload, &edits)
                .ok_or(DocObjectError::InvalidSelection)?;
            state.selection = selection;
            state.selected_atomic = None;
            if matches!(selection.caret, openapp_text::DocAddress::Document { .. }) {
                state.body_return = selection.caret;
            }
            Ok(id)
        })
    }
    /// Replace one exact ordinary object's immutable payload as one property
    /// Undo step. The addressed session, pending typing, original ObjectId and
    /// run/reference source remain unchanged. Native fields use dedicated APIs.
    pub fn replace_object_payload(
        &self,
        revision: u64,
        address: openapp_text::DocAddress,
        id: ObjectId,
        payload: Rc<dyn Any>,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<openapp_text::DocObjectError>,
    > {
        self.input_ready(|| openapp_text::DocObjectError::InputBusy)?;
        self.property_transaction(
            revision,
            || openapp_text::DocObjectError::InputBusy,
            |draft| draft.replace_object_payload_at_address(address, id, payload),
        )
    }

    /// Insert one semantic page/reference field in the active native text story.
    /// It shares the existing transaction/history owner and retains the
    /// original region/cell selection and view hint through one Undo step.
    /// Edit denial, invalid selection and unknown references are silent None.
    /// Page glyphs/values are resolved by the separate accepted preparation.
    pub fn insert_field(&self, kind: openapp_text::DocFieldKind) -> Option<ObjectId> {
        let revision = self.model.try_borrow_untracked().ok()?.version();
        self.insert_field_options(
            revision,
            kind,
            openapp_text::DocPageReferenceDisplay::Number,
            None,
            Default::default(),
            None,
        )
        .ok()
        .map(|outcome| outcome.value)
    }
    /// Insert the existing native reference with relative or numeric display as
    /// one revision-checked history step, preserving its original target scope.
    pub fn insert_page_reference(
        &self,
        revision: u64,
        target: openapp_text::AnchorId,
        display: openapp_text::DocPageReferenceDisplay,
        format: Option<openapp_text::NumberStyle>,
    ) -> Result<
        openapp_text::DocTransactionOutcome<ObjectId>,
        openapp_text::DocTransactionError<openapp_text::FieldInsertError>,
    > {
        self.insert_page_reference_with_options(
            revision,
            target,
            openapp_text::DocPageReferenceOptions::default()
                .with_display(display)
                .with_number_format(format),
        )
    }
    /// Insert complete reference semantics using the same native pending-style
    /// consumption, source splice and revision-checked history transaction.
    pub fn insert_page_reference_with_options(
        &self,
        revision: u64,
        target: openapp_text::AnchorId,
        options: openapp_text::DocPageReferenceOptions,
    ) -> Result<
        openapp_text::DocTransactionOutcome<ObjectId>,
        openapp_text::DocTransactionError<openapp_text::FieldInsertError>,
    > {
        self.insert_field_options(
            revision,
            openapp_text::DocFieldKind::PageReference(target),
            options.display,
            options.number_format,
            options.interaction,
            None,
        )
    }
    /// Insert NUMPAGES with explicit native format intent. Default remains
    /// decimal; occurrence style is opt-in and uses the accepted section context.
    /// Pending typing is consumed through the same native field insertion path.
    pub fn insert_total_pages_field(
        &self,
        revision: u64,
        format: openapp_text::DocFieldNumberFormat,
    ) -> Result<
        openapp_text::DocTransactionOutcome<ObjectId>,
        openapp_text::DocTransactionError<openapp_text::FieldInsertError>,
    > {
        self.insert_field_options(
            revision,
            openapp_text::DocFieldKind::TotalPages,
            Default::default(),
            None,
            Default::default(),
            Some(format),
        )
    }
    /// Insert PAGE using its native printed default or an explicit picture.
    /// Uses the same addressed splice, pending typing and one native Undo as
    /// ordinary field insertion. Physical totals remain a separate field kind.
    pub fn insert_page_number_field(
        &self,
        revision: u64,
        format: Option<openapp_text::NumberStyle>,
    ) -> Result<
        openapp_text::DocTransactionOutcome<ObjectId>,
        openapp_text::DocTransactionError<openapp_text::FieldInsertError>,
    > {
        self.insert_field_options(
            revision,
            openapp_text::DocFieldKind::PageNumber,
            Default::default(),
            format,
            Default::default(),
            None,
        )
    }
    fn insert_field_options(
        &self,
        revision: u64,
        kind: openapp_text::DocFieldKind,
        display: openapp_text::DocPageReferenceDisplay,
        format: Option<openapp_text::NumberStyle>,
        interaction: openapp_text::DocFieldInteraction,
        total: Option<openapp_text::DocFieldNumberFormat>,
    ) -> Result<
        openapp_text::DocTransactionOutcome<ObjectId>,
        openapp_text::DocTransactionError<openapp_text::FieldInsertError>,
    > {
        use openapp_text::{DocTransactionError, FieldInsertError};
        self.input_ready(|| FieldInsertError::InputBusy)?;
        if !self.session.has_text_target() || self.session.edit_state().selected_atomic.is_some() {
            return Err(DocTransactionError::Rejected(
                FieldInsertError::InvalidSelection,
            ));
        }
        let pending = self
            .pending_format
            .try_borrow()
            .map_err(|_| DocTransactionError::Borrowed)?
            .clone();
        self.transaction(revision, |draft, state| {
            let at = state.selection.caret;
            let (selection, id) = if let Some(format) = total {
                draft.insert_total_pages_field(state.selection, format)?
            } else {
                match kind {
                    openapp_text::DocFieldKind::PageReference(target) => draft
                        .insert_page_reference_with_options(state.selection, target, {
                            let mut value = openapp_text::DocPageReferenceOptions::default();
                            value.display = display;
                            value.number_format = format;
                            value.interaction = interaction;
                            value
                        })?,
                    _ => draft.insert_formatted_field_selection(state.selection, kind, format)?,
                }
            };
            if let Some((anchor, patch)) = pending.filter(|(anchor, patch)| {
                state.selection.anchor.is_none() && *anchor == at && !patch.is_empty()
            }) {
                Self::apply_pending_in(draft, anchor, selection.caret, patch);
            }
            state.selection = selection;
            state.selected_atomic = None;
            if matches!(selection.caret, openapp_text::DocAddress::Document { .. }) {
                state.body_return = selection.caret;
            }
            Ok(id)
        })
    }

    /// **Block-addressed BLOCK insert (shared machinery).** Insert `kind`
    /// DIRECTLY after the block the user is on through [`Self::insert_block`]
    /// (`DocBlockPlacement::After`, one transaction, ONE undo step) and return
    /// the created block's stable [`BlockId`].
    ///
    /// **The anchor block — selected atomic, else clamped caret block.** The
    /// op inserts DIRECTLY after block `idx`, where `idx` is:
    ///   * the SELECTED atomic block (a rule/embed clicked as a unit) when one is
    ///     live — its own caret is parked FORWARD on the next paragraph
    ///     ([`RichDocModel::clamp`] resolves a caret on an atomic past it), so the
    ///     selection is the only record of which atomic the user is on; else
    ///   * the clamped live caret's block.
    ///
    /// **Why block-addressing.** The caret-addressed model ops
    /// (`insert_rule_after(caret)` &c.) CANNOT splice directly after block N when
    /// N and N+1 are both atomic — they re-`clamp` the caret FORWARD past N+1, so
    /// the block lands a slot too late. Selecting a rule then inserting after it is
    /// exactly that case (the parked caret sits past the NEXT atomic). Naming
    /// block N's id as the placement addresses the splice point verbatim, so the
    /// selected-atomic insert lands where the user sees the selection.
    ///
    /// There are NO replace semantics: an armed selection is neither deleted nor
    /// honored (the anchor is cleared), and any block selection is cleared (the
    /// caret moves to the op's returned paragraph). Contrast the inline
    /// [`Self::insert_object`], which DOES replace a selection.
    ///
    /// **Refusals.** Returns `None` — inserting NOTHING — whenever
    /// [`Self::insert_block`] refuses: a live table cell or region edit (a
    /// document insert at the parked caret would corrupt an unrelated block), a
    /// read-only or disabled editor, busy input, a stale revision or a borrowed
    /// model. The `Option` is the honest refused signature (there is no created
    /// block to hand an id back for).
    fn insert_atomic_block(&self, kind: openapp_text::DocBlockInsert) -> Option<BlockId> {
        let revision = self.model.try_borrow_untracked().ok()?.version();
        let after = {
            let model = self.model.try_borrow_untracked().ok()?;
            let index = self
                .selected_block
                .peek()
                .filter(|&i| i < model.block_count() && model.block(i).is_atomic())
                .unwrap_or_else(|| model.clamp(self.session.body_caret().at).block);
            model.block(index).id()
        };
        self.insert_block(
            revision,
            openapp_text::DocBlockPlacement::After(after),
            kind,
        )
        .ok()
        .map(|out| out.value)
    }

    /// Insert one closed native block with explicit placement and revision.
    /// Body-only; busy input, read-only/disabled, stale, borrowed and unsupported
    /// stories refuse without mutation. AtSelection replaces/splits in one Undo;
    /// After retains the legacy after-block contract. Pending typing follows the
    /// returned native caret without a second input/history owner.
    pub fn insert_block(
        &self,
        revision: u64,
        placement: openapp_text::DocBlockPlacement,
        kind: openapp_text::DocBlockInsert,
    ) -> Result<
        openapp_text::DocTransactionOutcome<BlockId>,
        openapp_text::DocTransactionError<openapp_text::DocBlockInsertError>,
    > {
        use openapp_text::{DocBlockInsertError as Error, DocTransactionError};
        self.input_ready(|| Error::InputBusy)?;
        if self.session.region_edit_active() || self.cell_edit_active() {
            return Err(DocTransactionError::Rejected(Error::UnsupportedStory));
        }
        self.transaction_moving_pending(revision, |draft, state| {
            let (id, selection) = draft.insert_block_selection(state.selection, placement, kind)?;
            state.selection = selection;
            state.body_return = selection.caret;
            state.selected_atomic = None;
            Ok(id)
        })
    }

    /// Insert a horizontal rule DIRECTLY after the block the user is
    /// on (the selected atomic, else the clamped caret's block) — the
    /// block-tier mirror of the inline [`Self::insert_object`]. Runs through
    /// [`Self::insert_block`] with `DocBlockPlacement::After`; one undo step;
    /// the anchor and any block selection are cleared (no replace). Returns
    /// `Some` with the created rule's [`BlockId`], or `None` when the insert is
    /// refused (a live cell or region edit, a read-only or disabled editor,
    /// busy input — see [`Self::insert_block`]).
    pub fn insert_rule(&self) -> Option<BlockId> {
        self.insert_atomic_block(openapp_text::DocBlockInsert::Rule)
    }

    /// Insert a forced PAGE break DIRECTLY after the block the user is
    /// on (see [`Self::insert_rule`]). Runs through [`Self::insert_block`];
    /// one undo step; the anchor and any block selection are cleared (no
    /// replace). Returns `Some` with the created break's [`BlockId`], or `None`
    /// when the insert is refused.
    pub fn insert_page_break(&self) -> Option<BlockId> {
        self.insert_atomic_block(openapp_text::DocBlockInsert::PageBreak)
    }

    /// Insert a forced COLUMN break DIRECTLY after the block the user
    /// is on (see [`Self::insert_rule`]). Runs through [`Self::insert_block`];
    /// one undo step; the anchor and any block selection are cleared (no
    /// replace). Returns `Some` with the created break's [`BlockId`], or `None`
    /// when the insert is refused.
    pub fn insert_column_break(&self) -> Option<BlockId> {
        self.insert_atomic_block(openapp_text::DocBlockInsert::ColumnBreak)
    }

    /// Insert an app-defined embed BLOCK DIRECTLY after the block the
    /// user is on (see [`Self::insert_rule`]) — contrast the INLINE
    /// [`Self::insert_object`] (which mints a `U+FFFC` char inside a paragraph and
    /// replaces any selection). Runs through [`Self::insert_block`]; the
    /// installed [`crate::DocEmbedRenderer`] measures + paints the payload. One
    /// undo step; the anchor and any block selection are cleared (no replace).
    /// Returns `Some` with the created embed block's [`BlockId`], or `None` when
    /// the insert is refused.
    ///
    /// A payload no registered renderer resolves paints the empty fallback; in
    /// debug builds that emits ONE `widgets::embed_without_renderer` warning per
    /// payload type, naming it. A chart goes in through [`Self::insert_chart`].
    pub fn insert_embed<P: 'static>(&self, payload: Rc<P>) -> Option<BlockId> {
        #[cfg(debug_assertions)]
        if self.embeds.borrow().resolve(&*payload).is_none() {
            debug_warn_embed_without_renderer::<P>();
        }
        let payload: Rc<dyn Any> = payload;
        self.insert_atomic_block(openapp_text::DocBlockInsert::Embed(payload))
    }

    /// **Charts.** Insert `chart` as an embed block after the block the
    /// user is on — THE way to put a chart into a document. Takes a kind
    /// constructor's typed front as is (`insert_chart(line_chart(data))`) and
    /// inserts the [`crate::Chart`], which the built-in chart renderer paints
    /// (also in PDF export). Same contract as [`Self::insert_embed`]: one undo
    /// step, `None` when the insert is refused.
    pub fn insert_chart(&self, chart: impl Into<crate::chart::Chart>) -> Option<BlockId> {
        self.insert_embed(Rc::new(chart.into()))
    }

    /// Insert a `rows`×`cols` table BLOCK DIRECTLY after the block the
    /// user is on (see [`Self::insert_rule`]). Runs through
    /// [`Self::insert_block`]; one undo step; the anchor and any block
    /// selection are cleared (no replace). Returns `Some` with the created
    /// table block's [`BlockId`], or `None` when the insert is refused.
    ///
    /// **Degenerate geometry is HARDENED at the door.** `rows` / `cols` are each
    /// clamped up to `>= 1` before the model op — a `0`-dimension request never
    /// mints a degenerate zero-sized table (the model op itself would accept a
    /// `0`, leaving an unusable block).
    pub fn insert_table(&self, rows: u32, cols: u32) -> Option<BlockId> {
        let rows = rows.max(1);
        let cols = cols.max(1);
        self.insert_atomic_block(openapp_text::DocBlockInsert::Table {
            rows,
            columns: cols,
        })
    }

    // ── DocTable structure ops — THE ONE DOOR (w6-04d) ──────────────────────
    //
    // Every table structure op has ONE body — [`Self::apply_table_op`] — and ONE
    // public door — the methods below. The widget keeps no mirror (a second,
    // unrecorded door per op); the CELL-mode `Alt+Shift` chords
    // reach these doors (so a KEYBOARD table edit is one undo step), and the
    // built-in border drags (G37 / G86) reach the body UNRECORDED inside their
    // own single-undo bracket. A `'static` app closure (a context-menu row
    // action) reaches them without a `with_area` borrow.
    //
    // THE CONTRACT, held by the one body:
    //   • GATED: a read-only or disabled area refuses every op — door, chord
    //     and border drag alike — with `false`, version-silent, nothing recorded.
    //   • HARDENED: a non-table (or out-of-range) block, an OOB row/col target,
    //     or a non-finite width/min_height returns `false` version-silent — the
    //     model is untouched, NO snapshot is recorded, and nothing panics (the
    //     model ops reach through `table_mut`, which PANICS on a non-table index).
    //   • STABLE SESSION: insertion preserves the editing table/row/column IDs
    //     while numeric positions shift. Deleting the active cell exits to the
    //     nearest following, then preceding body paragraph; Undo restores the
    //     original IDs and session. Another table's edit leaves this story live.
    //     Resizes preserve identity and recompute caret geometry on repaint.
    //   • ONE UNDO STEP ON A REAL CHANGE: the pre-op model is snapshotted only
    //     when the op changed the model (a same-value resize, a single-column
    //     trade, or a refused op records nothing and returns `false`).

    /// Insert a row at logical index `at` in `table` (the [`BlockId`]
    /// [`Self::insert_table`] returns), via [`RichDocModel::insert_row`]. One
    /// undo step; `version_signal` fires and the widget's grid gains a new
    /// [`openapp_a11y::AxRole::Row`] node. Returns `true` when the row was
    /// inserted.
    ///
    /// `at` must be `<= rows` (`at == rows` appends a bottom row); otherwise —
    /// or for an id that names no table of this document, or on a read-only
    /// or disabled area — `false` version-silent. A live cell keeps its stable
    /// row/column identity when numeric positions shift.
    pub fn insert_table_row(&self, table: BlockId, at: u32) -> bool {
        self.table_door(table, TableOp::InsertRow(at))
    }

    /// Insert a column at logical index `at` in `table`, via
    /// [`RichDocModel::insert_col`] (occupied cells at/after `at` shift RIGHT;
    /// the new column claims the mean weight). One undo step. Returns `true`
    /// when the column was inserted.
    ///
    /// `at` must be `<= cols` (`at == cols` appends a right-hand column);
    /// otherwise, or on a read-only or disabled area, `false` version-silent. A
    /// live cell keeps its stable identity when numeric column positions shift.
    pub fn insert_table_col(&self, table: BlockId, at: u32) -> bool {
        self.table_door(table, TableOp::InsertCol(at))
    }

    /// Delete the row at logical index `row` in `table`, via
    /// [`RichDocModel::delete_row`] (the rows after it shift UP). One undo step.
    /// Returns `true` when the row was deleted.
    ///
    /// `row` must be `< rows`; otherwise, or on a read-only or disabled area,
    /// `false` version-silent. Deleting the LAST row is permitted (the table goes to `rows == 0` — layout guards the
    /// empty case). Deleting the active cell exits to body; Undo restores its
    /// original stable identity and session.
    pub fn delete_table_row(&self, table: BlockId, row: u32) -> bool {
        self.table_door(table, TableOp::DeleteRow(row))
    }

    /// Delete the column at logical index `col` in `table`, via
    /// [`RichDocModel::delete_col`] (the columns after it shift LEFT). One
    /// undo step. Returns `true` when the column was deleted.
    ///
    /// `col` must be `< cols`; otherwise, or on a read-only or disabled area,
    /// `false` version-silent. Deleting the LAST column is permitted. Deleting the active cell exits to body; Undo
    /// restores its original stable identity and session.
    pub fn delete_table_col(&self, table: BlockId, col: u32) -> bool {
        self.table_door(table, TableOp::DeleteCol(col))
    }

    /// Resize the column at logical index `col` to `width` logical-px WEIGHT in
    /// `table`, via [`RichDocModel::resize_col`] (neighbor
    /// scaling — the delta trades with an adjacent column; the layout gives
    /// each column its weight's share of the wrap). One undo step on a real
    /// change. Returns `true` when the width actually changed.
    ///
    /// A non-finite `width`, an id that names no table, an out-of-range `col`, or a
    /// read-only or disabled area returns `false` version-silent (sub-minimum widths are CLAMPED by the
    /// model, not rejected). A same-value width or a single-column table (no
    /// neighbor to trade with) is version-silent and returns `false`.
    /// **Ungated** during a live cell edit (a resize perturbs no cell address).
    pub fn resize_table_col(&self, table: BlockId, col: u32, width: f32) -> bool {
        self.table_door(table, TableOp::ResizeCol(col, width))
    }

    /// Set the minimum height of `row` to `min_height` logical px in `table`,
    /// via [`RichDocModel::resize_row`]. One undo step on a
    /// real change. Returns `true` when the minimum actually changed.
    ///
    /// A non-finite `min_height`, an id that names no table, an out-of-range `row`, or
    /// a read-only or disabled area returns `false` version-silent (a negative finite value is CLAMPED to
    /// `0.0` by the model). A same-value minimum returns `false`. **Ungated**
    /// during a live cell edit.
    pub fn resize_table_row(&self, table: BlockId, row: u32, min_height: f32) -> bool {
        self.table_door(table, TableOp::ResizeRow(row, min_height))
    }

    /// Merge original cells of `table` as one existing structural undo step.
    /// Invalid, overlapping, header-crossing and read-only requests are silent.
    pub fn merge_table_cells(&self, table: BlockId, rect: openapp_model::CellRect) -> bool {
        let Some(block) = self.table_index(table) else {
            return false;
        };
        // The live source must not become a hidden covered story while a
        // native composition can still own it. Anchor/outside sources stay live.
        if self.session.editing_table() == Some(block)
            && self.session.editing_cell().is_some_and(|addr| {
                rect.contains(addr.row, addr.col) && addr != CellAddr::new(rect.r0, rect.c0)
            })
        {
            return false;
        }
        self.table_op_recorded(block, TableOp::MergeCells(rect))
    }
    /// Restore covered original stories of `table` with one undo step, using
    /// any address in the span. An absent span creates no history or revision.
    pub fn unmerge_table_cell(&self, table: BlockId, addr: CellAddr) -> bool {
        self.table_door(table, TableOp::UnmergeCell(addr))
    }

    /// Set an original row's page/column splitting policy in `table`. A real
    /// change is one structural Undo step; invalid/read-only/same-value calls
    /// are silent. The original live cell and parked body caret keep their
    /// identities.
    pub fn set_table_row_can_split(&self, table: BlockId, row: u32, can_split: bool) -> bool {
        self.table_door(table, TableOp::RowCanSplit(row, can_split))
    }

    /// Set the number of repeated leading header rows of `table`. Original
    /// rows/cells and the live story stay canonical. A real change is one
    /// ordinary Structural undo; invalid/read-only/no-op commands are silent.
    pub fn set_table_header_rows(&self, table: BlockId, count: u32) -> bool {
        self.table_door(table, TableOp::HeaderRows(count))
    }

    /// Resolve a public door's `table` id and run its op inside the undo
    /// bracket; an id that names no table of this document is refused
    /// version-silent.
    fn table_door(&self, table: BlockId, op: TableOp<'_>) -> bool {
        self.table_index(table)
            .is_some_and(|block| self.table_op_recorded(block, op))
    }

    /// The public door's undo bracket around [`Self::apply_table_op`]: snapshot
    /// the pre-op model as ONE structural undo step iff the op changed it.
    pub(super) fn table_op_recorded(&self, block: usize, op: TableOp<'_>) -> bool {
        if super::last_write_unrecorded(&self.model) {
            self.history.borrow_mut().clear();
        }
        let state = self.session.edit_state();
        let before = self.model.borrow_untracked().clone();
        if !self.apply_table_op(block, op) {
            return false;
        }
        self.history
            .borrow_mut()
            .snapshot_state(&before, state, SnapshotSource::Structural);
        true
    }

    /// **THE ONE BODY of every table structure op.** Refuse on a read-only or
    /// disabled area, validate (a table block, an in-range target, finite
    /// geometry), run the [`RichDocModel`] op, and on a real change commit
    /// (caret clamp + whole-widget damage; a structural op also invalidates
    /// the spell overlay, since cells shifted). Returns whether
    /// the model changed. RECORDS NOTHING: the public doors bracket it with one
    /// undo step ([`Self::table_op_recorded`]); the built-in border drags call it
    /// inside their own single-undo bracket.
    pub(super) fn apply_table_op(&self, block: usize, op: TableOp<'_>) -> bool {
        // A read-only or disabled area refuses every table structure change —
        // the doors, the cell-mode chords and the border drags all land here.
        if !self.edit_gate.permits_edit() {
            return false;
        }
        {
            let m = self.model.borrow_untracked();
            if block >= m.block_count() {
                return false;
            }
            let Some(t) = m.block(block).as_table() else {
                return false;
            };
            let in_range = match op {
                TableOp::InsertRow(at) => at <= t.rows(),
                TableOp::InsertCol(at) => at <= t.cols(),
                TableOp::DeleteRow(row) => row < t.rows(),
                TableOp::DeleteCol(col) => col < t.cols(),
                TableOp::ResizeCol(col, width) => col < t.cols() && width.is_finite(),
                TableOp::ResizeRow(row, min_height) => row < t.rows() && min_height.is_finite(),
                TableOp::HeaderRows(count) => count.min(t.rows()) != t.header_rows(),
                TableOp::RowCanSplit(row, can_split) => {
                    row < t.rows() && t.row_can_split(row) != can_split
                }
                TableOp::MergeCells(rect) => t.can_merge_cells(rect),
                TableOp::UnmergeCell(addr) => t.span_at(addr).is_some(),
                TableOp::ColumnsPx(widths, x_offset) => {
                    widths.iter().all(|w| w.is_finite()) && x_offset.is_finite()
                }
            };
            if !in_range {
                return false;
            }
        }
        let version = self.model.borrow_untracked().version();
        {
            let mut m = self.model.borrow_mut();
            // The op's own accept-bool is not the change contract: a same-value
            // resize is accepted but version-silent. The version compare below is.
            let _ = match op {
                TableOp::InsertRow(at) => m.insert_row(block, at),
                TableOp::InsertCol(at) => m.insert_col(block, at),
                TableOp::DeleteRow(row) => m.delete_row(block, row),
                TableOp::DeleteCol(col) => m.delete_col(block, col),
                TableOp::ResizeCol(col, width) => m.resize_col(block, col, width),
                TableOp::ResizeRow(row, min_height) => m.resize_row(block, row, min_height),
                TableOp::HeaderRows(count) => m.set_table_header_rows(block, count),
                TableOp::RowCanSplit(row, can_split) => {
                    m.set_table_row_can_split(block, row, can_split)
                }
                TableOp::MergeCells(rect) => m.merge_table_cells(block, rect),
                TableOp::UnmergeCell(addr) => m.unmerge_table_cell(block, addr),
                TableOp::ColumnsPx(widths, x_offset) => {
                    m.set_table_columns_px(block, widths, x_offset)
                }
            };
        }
        if self.model.borrow_untracked().version() == version {
            return false;
        }
        self.session.reconcile();
        crate::editor::caret::repaint(&self.editor_repaint);
        if op.is_structural() {
            // Cells shifted — the squiggle overlay is stale until the re-scan.
            self.spell.invalidate();
        }
        true
    }

    /// Undo one step (the app-menu Edit▸Undo seam). Returns whether a
    /// step applied.
    pub fn undo(&self) -> bool {
        self.apply_history(false)
    }

    /// Redo one step.
    pub fn redo(&self) -> bool {
        self.apply_history(true)
    }

    pub(super) fn apply_history(&self, redo: bool) -> bool {
        if super::last_write_unrecorded(&self.model) {
            self.history.borrow_mut().clear();
        }
        gestures::retire(&self.gesture);
        let current = self.session.edit_state();
        let current_grid = self.grid_history();
        let restored = {
            let mut m = self.model.borrow_mut();
            let mut h = self.history.borrow_mut();
            if redo {
                m.redo_grid(&mut h, current, current_grid)
            } else {
                m.undo_grid(&mut h, current, current_grid)
            }
        };
        let Some((state, grid)) = restored else {
            return false;
        };
        self.preedit.cancel(&self.editor_repaint);
        self.session.restore(state);
        if let Some(grid) = grid.filter(|grid| grid.is_valid_in(&self.model.borrow_untracked())) {
            self.session.restore_grid_target(grid.table);
            self.cell_selection.set_if_changed(grid.selection);
        } else {
            self.cell_selection.set_if_changed(Selection2D::default());
        }
        self.commit();
        true
    }

    /// Toolbar read-back from the same native body/cell/region run query used
    /// by character commands. A collapsed caret reads its exact Active-boundary
    /// insertion style, affinity and addressed pending choices. Selected text
    /// votes across canonical runs and paragraph properties (see [`CaretFormat`]).
    pub fn caret_format(&self) -> CaretFormat {
        let _ = self.version.get();
        self.session.track();
        self.story_caret_format()
    }

    /// **The sanctioned app-side mutation BRACKET.** Run `f` against the
    /// widget's shared [`RichDocModel`] — through the managed
    /// [`openapp_text::SharedRichDocEdit`] guard — wrapped in the widget's OWN history +
    /// damage machinery: take ONE pre-edit [`DocHistory`] snapshot at the clamped
    /// live caret with the CALLER's [`SnapshotSource`], run `f` in a single
    /// `borrow_mut` scope, then `Self::commit` (version mirror + caret re-clamp
    /// + mounted repaint bump). Returns `Some(r)` with `f`'s return value.
    ///
    /// **THE CONTRACT — ONE snapshot, ONE undo entry.** No matter how many model
    /// ops `f` performs, the bracket records exactly ONE `DocHistory` step, so a
    /// single undo (the widget's ⌘Z, or [`Self::undo`]) restores the WHOLE
    /// pre-bracket document. Compose e.g. `split_paragraph` + `insert_embed_after`
    /// inside one bracket for a mid-paragraph content insert and the app-side
    /// batch is a single undoable action. This is the reason to route ALL
    /// app-side mutations (an AI `apply_turn` included) through here rather than
    /// mutating the model directly: a direct write through the plain model
    /// connection is recorded too, but as one `Structural` undo step with the
    /// caret at the document start, one step per write (the editors repaint
    /// through the document's change publication); the bracket instead records
    /// the caller's [`SnapshotSource`] at the live caret and bundles every op
    /// of `f` into one step.
    ///
    /// **Refused on a gated editor, and inside a cell or region.** Returns
    /// `None` — running `f` NOT AT ALL — while the editor is read-only or
    /// disabled (the same gate every other edit door of this handle honours),
    /// and while the caret is in a table cell or a shared header / footer
    /// region: a document mutation at that caret would land in an unrelated
    /// block. The refusal short-circuits before `f`, so no snapshot is taken
    /// and the model is untouched.
    ///
    /// **Re-entrancy (a hard contract, not a suggestion).** `f` receives
    /// `&mut SharedRichDocEdit` under a live `borrow_mut` of the shared model
    /// cell.
    /// Calling ANOTHER [`RichDocAreaHandle`] op — or nesting `with_history` —
    /// from inside `f` re-borrows that SAME `RefCell` and PANICS. The entry guard
    /// makes the nested-bracket / already-borrowed case legible (the panic message
    /// names `with_history`); a plain nested handle op panics at its own borrow.
    /// Do all model work through the `&mut SharedRichDocEdit` the bracket hands
    /// you.
    ///
    /// # Panics
    ///
    /// If the shared model is already borrowed: `with_history` nested in itself or called from inside another handle op (see the re-entrancy contract above).
    pub fn with_history<R>(
        &self,
        source: SnapshotSource,
        f: impl FnOnce(&mut openapp_text::SharedRichDocEdit<'_>) -> R,
    ) -> Option<R> {
        if !self.edit_gate.permits_edit() {
            return None;
        }
        // ONE borrow_mut for the whole bracket. `try_borrow_mut` makes a
        // re-entrant call (nested `with_history`, or `with_history` invoked while
        // the model is already borrowed) fail with a message naming this method
        // instead of the opaque RefCell default.
        let r = {
            let mut m = self.model.try_borrow_mut().expect(
                "with_history: the model is already borrowed — `f` (or the \
                 calling context) must not re-enter a RichDocAreaHandle op / \
                 another with_history while this bracket runs",
            );
            // ONE pre-edit snapshot at the clamped live caret, honoring the
            // caller's source (the private `record()` mirror, generalized).
            let state = self.session.edit_state();
            // Resolve the same native cell predicate under this one borrow,
            // after the named entry guard and before any snapshot or callback.
            if matches!(
                state.selection.caret,
                openapp_text::DocAddress::Region { .. }
            ) || matches!(
                m.resolve_address(state.selection.caret),
                Some(openapp_text::ResolvedDocAddress::Cell { .. })
            ) {
                return None;
            }
            if super::last_write_unrecorded(&self.model) {
                self.history.borrow_mut().clear();
            }
            self.history.borrow_mut().snapshot_state(&m, state, source);
            f(&mut m)
        };
        // Commit: version mirror (relayout + repaint) + caret re-clamp + honest
        // whole-widget damage — identical to every other handle mutator.
        self.commit();
        Some(r)
    }
}
impl crate::editor::selection::AllSelection for RichDocAreaHandle {
    fn after_preedit(&self, command: Box<dyn FnOnce()>) {
        if let Some(target) = self.editor_repaint.borrow().as_ref() {
            openapp_widget::editor_after_preedit(target, command);
        } else {
            command();
        }
    }

    type Range = DocAllRange;
    fn whole_range(&self) -> Self::Range {
        let m = self.model.borrow_untracked();
        if self.session.region_edit_active() {
            let selection = self.session.edit_state().selection;
            let all = m
                .move_selection(selection, openapp_text::DocTextMove::StoryStart, false)
                .and_then(|first| {
                    m.move_selection(first, openapp_text::DocTextMove::StoryEnd, true)
                });
            return DocAllRange::Source(all);
        }
        if let Some((block, cell)) = self.active_cell_at() {
            let len = m.block(block).as_table().map_or(0, |table| {
                table.cell_or_default(cell.row, cell.col).flat_len()
            });
            return DocAllRange::Cell(len);
        }
        let last = m.block_count() - 1;
        let end = m.block(last).as_paragraph().map_or(
            openapp_text::DocCaret {
                block: m.block_count(),
                pos: openapp_text::BytePos(0),
            },
            |p| openapp_text::DocCaret {
                block: last,
                pos: p.len(),
            },
        );
        DocAllRange::Document(DocCaret::start(), end)
    }
    fn apply_range(&self, range: Self::Range) {
        if matches!(range, DocAllRange::Source(None)) {
            return;
        }
        self.history.borrow_mut().break_run();
        match range {
            DocAllRange::Source(selection) => {
                if let Some(selection) = selection {
                    self.session.set_selection(selection);
                }
            }
            DocAllRange::Cell(len) => {
                self.session.set_cell_selection(0, len);
            }
            DocAllRange::Document(start, end) => {
                self.session.set_selected(None);
                self.session
                    .set_body_anchor((start != end).then_some(start));
                self.session.set_body_caret(Placed::down(end));
            }
        }
        crate::editor::caret::repaint(&self.editor_repaint);
    }
}
impl crate::editor::clipboard::ClipboardDocument for RichDocAreaHandle {
    fn clipboard_mode(&self) -> crate::editor::clipboard::ClipboardMode {
        crate::editor::clipboard::ClipboardMode::Document
    }
    fn clipboard_can_copy(&self) -> bool {
        self.edit_gate.permits_input()
    }
    fn clipboard_can_edit(&self) -> bool {
        self.edit_gate.permits_edit()
    }
    fn clipboard_selection(&self) -> Option<crate::editor::clipboard::CopyContent> {
        let copy = self.prepared_selection_clip()?;
        let renderer = self.object_renderer.borrow().clone();
        let transfer = copy.transfer(|payload| object_alt_text(renderer.as_deref(), payload));
        Some(crate::editor::clipboard::CopyContent {
            transfer,
            document: Some(copy.into_slice()),
        })
    }
    fn clipboard_delete(&self) -> bool {
        self.session.has_selection()
            && self.edit_story_text(openapp_text::DocTextEdit::DeleteBackward)
    }
    fn clipboard_apply(&self, content: crate::editor::clipboard::ClipboardInput) -> bool {
        let crate::editor::clipboard::ClipboardInput::Document(content) = content else {
            return false;
        };
        let state = self.session.edit_state();
        if super::last_write_unrecorded(&self.model) {
            self.history.borrow_mut().clear();
        }
        let (before, version) = {
            let model = self.model.borrow_untracked();
            (DocHistory::capture(&model, state), model.version())
        };
        let selection = {
            let mut model = self.model.borrow_mut();
            match content {
                PasteContent::Rich(slice) => model.paste_selection(state.selection, &slice),
                PasteContent::Plain(text) => {
                    if text.is_empty() {
                        return false;
                    }
                    let at = Self::story_insertion_start(&model, state.selection);
                    let pending = self
                        .pending_format
                        .borrow()
                        .clone()
                        .filter(|(anchor, patch)| Some(*anchor) == at && !patch.is_empty());
                    Self::apply_native_text_input(
                        &mut model,
                        state.selection,
                        openapp_text::DocTextEdit::Insert(&text),
                        pending,
                        false,
                    )
                    .map(|(selection, _)| selection)
                }
            }
        };
        let Some(selection) = selection else {
            return false;
        };
        if self.model.revision() == version {
            return false;
        }
        self.history
            .borrow_mut()
            .record_capture(before, SnapshotSource::Structural);
        self.session.set_selection(selection);
        self.pending_format.borrow_mut().take();
        self.commit();
        true
    }
}
impl crate::editor::spell::SpellingDocument for RichDocAreaHandle {
    fn spell_text(&self) -> String {
        self.model
            .borrow_untracked()
            .kept_proofing_text()
            .text()
            .to_owned()
    }
    fn spell_revision(&self) -> u64 {
        self.model.revision()
    }
    fn spell_can_edit(&self) -> bool {
        self.edit_gate.permits_edit()
            && !self.preedit.is_active()
            && self.gesture.try_borrow().is_ok_and(|g| g.is_none())
    }
    fn spell_replace(&self, range: core::ops::Range<usize>, suggestion: &str) {
        if !self.spell_can_edit() {
            return;
        }
        let selection = {
            let model = self.model.borrow_untracked();
            model.proofing_selection(range)
        };
        let Some(selection) = selection else {
            return;
        };
        let _ = self.transaction(self.model.revision(), |draft, state| {
            state.selection = draft
                .edit_text(selection, openapp_text::DocTextEdit::Insert(suggestion))
                .ok_or(openapp_text::DocFormatError::InvalidSelection)?;
            state.selected_atomic = None;
            if matches!(
                state.selection.caret,
                openapp_text::DocAddress::Document { .. }
            ) {
                state.body_return = state.selection.caret;
            }
            Ok::<(), openapp_text::DocFormatError>(())
        });
    }
}
// Canonical mutation publication and arbitrary-position caret projection.
impl RichDocAreaHandle {
    pub(super) fn refresh_caret_cache(&self) {
        let Some(bounds) = self.layout_bounds.get() else {
            return;
        };
        let current = self.current_preedit_read(self.preedit_wrap_width(bounds.size.width));
        // An unadmitted read retains the last genuine IME stamp. It cannot
        // substitute committed geometry or manufacture a widget-origin anchor.
        if matches!(
            current,
            super::preedit_cache::PreeditPublication::Unavailable
        ) {
            return;
        }
        let composing = matches!(
            current,
            super::preedit_cache::PreeditPublication::Accepted { .. }
        );
        // Selection hides caret INK; a valid composition still needs its true
        // native CaretView position for the operating system's IME bridge.
        if self.selected_block().is_some() || (self.session.has_selection() && !composing) {
            self.caret_content_geometry.set_if_changed(None);
            return;
        }
        // w5-141b2 — during a cell edit the CELL caret is the caret: the
        // stamp (the IME anchor and the CaretView rect) is its place, the
        // same one the paint draws. The parked document caret stays hidden
        // (K5).
        if self.cell_edit_active() {
            let rectangle = match &current {
                super::preedit_cache::PreeditPublication::Accepted { prepared, caret } => {
                    match self.prepared_cell_caret_local(bounds, prepared, *caret) {
                        Some((rectangle, _)) => Some(self.cell_local_to_content(rectangle)),
                        None => return,
                    }
                }
                _ => self.cell_caret_content_rect(),
            };
            self.caret_content_geometry.set_if_changed(rectangle);
            return;
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return;
        };
        if !composing && !self.session.region_edit_active() {
            self.query_core().sync_layout(bounds.size.width);
        }
        // **Card B1.** The WINDOW caret rect comes from the page-aware seam
        // (paged: the caret's own card / column / line; continuous: the linear
        // map, unchanged); the CaretView cell is its widget-LOCAL projection
        // (window − bounds.origin — mode-independent). The pre-B1
        // `content_to_local(r.origin)` published the CONTINUOUS y even in paged
        // mode, docking the OS IME candidate window >= margin_top off the glyph.
        let current = if self.session.region_edit_active() {
            self.region_caret_view_in(bounds, &current)
                .map(|(geometry, hint)| {
                    self.session.set_region_occurrence(hint);
                    geometry
                })
        } else {
            self.caret_view_geometry(bounds)
        };
        match current {
            Some((win, _band)) => {
                let local = self.layout_bounds.to_local(win.origin);
                let height = win.size.height.max(4.0);
                if !composing && (local.y + height < 0.0 || local.y > bounds.size.height) {
                    self.caret_content_geometry.set_if_changed(None);
                } else {
                    let Some(caret_width) = self.caret_width.get() else {
                        self.caret_content_geometry.set_if_changed(None);
                        return;
                    };
                    self.caret_content_geometry.set_if_changed(Some(Rect {
                        origin: Point::new(
                            local.x + self.query_core().scroll_offset_x(),
                            local.y + self.query_core().scroll_offset_y(),
                        ),
                        size: Size {
                            // The bar is scene chrome — its width scales with
                            // the paged zoom (1.0 continuous), matching the
                            // painted bar so the IME anchor hugs the glyphs.
                            width: caret_width * self.query_core().view_zoom(),
                            height,
                        },
                    }));
                }
            }
            None => {
                self.caret_content_geometry.set_if_changed(None);
            }
        }
    }

    pub(super) fn refresh_selection_cache(&self) {
        if self.session.region_edit_active() {
            let band = (|| {
                let bounds = self.layout_bounds.get()?;
                let state = self.session.edit_state();
                let current = self.current_preedit_read(self.preedit_wrap_width(bounds.size.width));
                let geometry = self.region_geometry_for_publication(bounds, &current)?;
                let (rectangles, hint) = self.query_core().region_selection_geometry(
                    bounds,
                    state.selection,
                    state.region_occurrence,
                    &current,
                    Some(&geometry),
                )?;
                self.session.set_region_occurrence(hint);
                let mut left = f32::INFINITY;
                let mut top = f32::INFINITY;
                let mut right = f32::NEG_INFINITY;
                let mut bottom = f32::NEG_INFINITY;
                for rect in rectangles {
                    let local = self.layout_bounds.to_local(rect.origin);
                    left = left.min(local.x);
                    top = top.min(local.y);
                    right = right.max(local.x + rect.size.width);
                    bottom = bottom.max(local.y + rect.size.height);
                }
                if !left.is_finite() || !top.is_finite() {
                    return None;
                }
                Rect::<Local>::new(left, top, (right - left).max(0.0), (bottom - top).max(0.0))
                    .intersection(Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height))
            })();
            self.last_selection_local.set(band);
            return;
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return;
        };
        let current = self.current_preedit_read(self.preedit_wrap_width(bounds.size.width));
        let tx = match &current {
            super::preedit_cache::PreeditPublication::Unavailable => {
                self.last_selection_local.set(None);
                return;
            }
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                let Some(tx) = self.query_core().view_tx_for_preedit(bounds, prepared) else {
                    self.last_selection_local.set(None);
                    return;
                };
                tx
            }
            super::preedit_cache::PreeditPublication::Committed => {
                self.query_core().sync_layout(bounds.size.width);
                self.query_core().view_tx(bounds)
            }
        };
        if self.presentation.get().is_paged()
            && self.page_layout.borrow().preparation_error().is_some()
        {
            self.last_selection_local.set(None);
            return;
        }
        if self.cell_edit_active() {
            let band = (|| {
                if !self.session.has_selection() {
                    return None;
                }
                let addr = self.session.editing_cell()?;
                let block = self.session.editing_table()?;
                let index = self.index.borrow();
                let [x, y, width, height] = RichDocArea::table_cell_local_rect(
                    &index,
                    &tx,
                    block,
                    addr.row as usize,
                    addr.col as usize,
                )?;
                Rect::<Local>::new(x, y, width, height).intersection(Rect::new(
                    0.0,
                    0.0,
                    bounds.size.width,
                    bounds.size.height,
                ))
            })();
            self.last_selection_local.set(band);
            return;
        }
        let Some(Range { start, end }) = self.selection() else {
            self.last_selection_local.set(None);
            return;
        };
        if let DocViewTransform::Paged(geometry) = &tx {
            let index = self.index.borrow();
            let mut top = f32::INFINITY;
            let mut bottom = f32::NEG_INFINITY;
            for slice in geometry
                .pages
                .iter()
                .flat_map(|page| &page.slices)
                .filter(|slice| slice.block_index >= start.block && slice.block_index <= end.block)
            {
                let Some(original) = index.entries().get(slice.block_index) else {
                    continue;
                };
                let entry = slice.entry(original);
                if let Some(shape) = entry.shaped() {
                    if slice.line_count == 0 {
                        continue;
                    }
                    let first = shape.line_range(slice.first_line).start;
                    let last = shape
                        .line_range(slice.first_line + slice.line_count - 1)
                        .end;
                    let low = if slice.block_index == start.block {
                        start.pos.0
                    } else {
                        0
                    };
                    let high = if slice.block_index == end.block {
                        end.pos.0
                    } else {
                        shape.text_byte_len()
                    };
                    if low >= last || high <= first {
                        continue;
                    }
                }
                let y = geometry.card_top_window(slice.page)
                    + slice.column_rect.origin.y
                    + slice.col_top
                    - bounds.origin.y;
                top = top.min(y);
                bottom = bottom.max(y + slice.height);
            }
            top = top.max(0.0);
            bottom = bottom.min(bounds.size.height);
            self.last_selection_local
                .set((bottom > top).then(|| Rect::new(0.0, top, bounds.size.width, bottom - top)));
            return;
        }
        let index = self.index.borrow();
        let (Some(s_e), Some(e_e)) = (
            index.entries().get(start.block),
            index
                .entries()
                .get(end.block.min(index.entries().len().saturating_sub(1))),
        ) else {
            drop(index);
            self.last_selection_local.set(None);
            return;
        };
        let top = tx.entry_local_top(s_e).max(0.0);
        // `e_e.height` is TEXT-space — scale into the post-zoom band.
        let bottom = (tx.entry_local_top(e_e) + e_e.height * tx.zoom()).min(bounds.size.height);
        drop(index);
        self.last_selection_local.set(if bottom > top {
            Some(Rect {
                origin: Point::new(0.0, top),
                size: Size {
                    width: bounds.size.width,
                    height: bottom - top,
                },
            })
        } else {
            None
        });
    }

    /// Current native story position; readers and the reactive source share
    /// the same immediate addressed session rather than its body projection.
    pub(super) fn story_caret_placement(&self) -> openapp_widget::CaretPlacement {
        let selection = self.session.edit_state().selection;
        let model = self.model.borrow_untracked();
        let (usv, affinity) = match model.resolve_address(selection.caret) {
            Some(openapp_text::ResolvedDocAddress::Region {
                region, affinity, ..
            }) => {
                let value =
                    super::region_source::RegionText::new(&model, region).and_then(|view| {
                        view.position(selection.caret)
                            .map(|(byte, _)| view.text()[..byte].chars().count())
                    });
                (value.unwrap_or(0), affinity)
            }
            Some(openapp_text::ResolvedDocAddress::Cell { caret, affinity }) => {
                let flat = model
                    .block(caret.block)
                    .as_table()
                    .expect("resolved cell")
                    .cell_or_default(caret.row, caret.col)
                    .flat_text();
                (flat[..caret.pos.0].chars().count(), affinity)
            }
            _ => {
                let placed = self.session.body_caret();
                (doc_caret_global_usv(&model, placed.at), placed.affinity)
            }
        };
        openapp_widget::CaretPlacement::new(usv, affinity)
    }

    pub(super) fn preedit_wrap_width(&self, width: f32) -> f32 {
        self.query_core().wrap_width(width)
    }

    pub(super) fn with_live_cell_layout<R>(
        &self,
        f: impl FnOnce(&TableCellLayout) -> R,
    ) -> Option<R> {
        let addr = self.session.editing_cell()?;
        let block = self.session.editing_table()?;
        let index = self.index.borrow();
        let BlockLayoutKind::Table(rows) = &index.entries().get(block)?.kind else {
            return None;
        };
        let cell = rows.get(addr.row as usize)?.cells.get(addr.col as usize)?;
        Some(f(cell))
    }

    /// One immediate native cell content stamp for both caret paint and follow.
    /// Do not read the published caret cache before the dispatch finisher refresh.
    fn cell_caret_content_rect(&self) -> Option<Rect<Content>> {
        let (x, y, height) = self.cell_caret_local_rect()?;
        let caret_width = self.caret_width.get()?;
        Some(Rect {
            origin: Point::new(
                x + self.query_core().scroll_offset_x(),
                y + self.query_core().scroll_offset_y(),
            ),
            size: Size {
                width: caret_width * self.query_core().view_zoom(),
                height,
            },
        })
    }

    pub(super) fn cell_caret_local_rect(&self) -> Option<(f32, f32, f32)> {
        let bounds = self.layout_bounds.get()?;
        match self.current_preedit_read(self.preedit_wrap_width(bounds.size.width)) {
            super::preedit_cache::PreeditPublication::Unavailable => None,
            super::preedit_cache::PreeditPublication::Accepted { prepared, caret } => {
                let (rectangle, _) = self.prepared_cell_caret_local(bounds, &prepared, caret)?;
                Some((
                    rectangle.origin.x,
                    rectangle.origin.y,
                    rectangle.size.height,
                ))
            }
            super::preedit_cache::PreeditPublication::Committed => {
                let addr = self.session.editing_cell()?;
                let block = self.session.editing_table()?;
                let placed = self.session.cell_caret();
                self.query_core().sync_layout(bounds.size.width);
                let tx = self.query_core().view_tx(bounds);
                let index = self.index.borrow();
                let entry = index.entries().get(block)?;
                let BlockLayoutKind::Table(rows) = &entry.kind else {
                    return None;
                };
                let cell = rows.get(addr.row as usize)?.cells.get(addr.col as usize)?;
                let (paragraph, byte) = RichDocArea::cell_layout_resolve(cell, placed.at);
                let prepared = cell.paras.get(paragraph)?;
                let byte = byte.min(prepared.shaped.text_byte_len());
                let shaped =
                    tx.cell_native_paragraph(entry, addr, paragraph, byte, placed.affinity)?;
                let mut native = shaped.caret_rect_at(BytePos(byte), placed.affinity);
                // Preserve the committed cell caret's existing native tight
                // rectangle; current composition has its separate line band.
                native.size.height = native.size.height.max(4.0);
                let rect = tx.cell_paragraph_rect_to_local(
                    entry,
                    addr,
                    paragraph,
                    byte,
                    placed.affinity,
                    native,
                )?;
                Some((rect.origin.x, rect.origin.y, rect.size.height))
            }
        }
    }

    pub(super) fn caret_doc_rect_blocked_at(
        &self,
        placed: Placed<DocCaret>,
    ) -> Option<(usize, Rect<Content>)> {
        let index = self.index.borrow();
        let caret = self.model.borrow_untracked().clamp(placed.at);
        let entry = index.entries().get(caret.block)?;
        let shaped = entry.shaped()?;
        let clamped = BytePos(caret.pos.0.min(shaped.text_byte_len()));
        // w5-141b2 — the caret where it stands. A caret the clamp moved
        // stands at the default place.
        let affinity = if caret == placed.at {
            placed.affinity
        } else {
            openapp_text::Affinity::Downstream
        };
        let r = shaped.caret_rect_at(clamped, affinity);
        // Frame the bar to the caret's visual LINE box (top + advance),
        // not the per-run glyph tight box — TextArea's line-box caret
        // idiom: on a mixed-font line the tight box is the run's ink
        // band (shorter, pushed down), which live smoke read as "caret
        // a little smaller and off by a few px". x still comes from
        // caret_rect; empty/unshaped paragraphs keep the tight box.
        let (top, height) = shaped
            .line_box_for_byte_at(clamped, affinity)
            .unwrap_or((r.origin.y, r.size.height));
        Some((
            caret.block,
            Rect {
                origin: Point::new(r.origin.x + entry.indent, top + entry.y),
                size: Size {
                    width: r.size.width,
                    height,
                },
            },
        ))
    }

    pub(super) fn caret_view_geometry_at(
        &self,
        bounds: Rect<Committed>,
        placed: Placed<DocCaret>,
        include_preedit: bool,
    ) -> Option<(Rect<Committed>, (f32, f32))> {
        if self.session.region_edit_active() {
            return None;
        }
        let caret_width = self.caret_width.get()?;
        let wrap = self.preedit_wrap_width(bounds.size.width);
        let current = if include_preedit {
            self.current_preedit_read(wrap)
        } else {
            super::preedit_cache::PreeditPublication::Committed
        };
        let prepared = match &current {
            super::preedit_cache::PreeditPublication::Unavailable => return None,
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => Some(prepared),
            super::preedit_cache::PreeditPublication::Committed => None,
        };
        let preedit = match &current {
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
        let (block, doc_rect) = if let Some((shaped, caret_in)) = &preedit {
            let caret = self.model.borrow_untracked().clamp(placed.at);
            let index = self.index.borrow();
            let entry = index.entries().get(caret.block)?;
            let pos = BytePos((*caret_in).min(shaped.text_byte_len()));
            // Inside a composition: never at a committed boundary — the
            // default place, named (w5-141b2).
            let rect = shaped.caret_rect_at(pos, openapp_text::Affinity::Downstream);
            let (top, height) = shaped
                .line_box_for_byte_at(pos, openapp_text::Affinity::Downstream)
                .unwrap_or((rect.origin.y, rect.size.height));
            (
                caret.block,
                Rect {
                    origin: Point::new(rect.origin.x + entry.indent, top + entry.y),
                    size: Size {
                        width: rect.size.width,
                        height,
                    },
                },
            )
        } else {
            self.caret_doc_rect_blocked_at(placed)?
        };
        let tx = match prepared {
            Some(prepared) => self.query_core().view_tx_for_preedit(bounds, prepared)?,
            None => self.query_core().view_tx(bounds),
        };
        if self.presentation.get().is_paged()
            && self.page_layout.borrow().preparation_error().is_some()
        {
            return None;
        }
        let index = self.index.borrow();
        let entry = index.entries().get(block)?;
        let shaped = match &preedit {
            Some((shaped, _)) => shaped.as_ref(),
            None => entry.shaped()?.as_ref(),
        };
        // The shaper publishes a zero-width insertion point for an empty
        // paragraph, including its resolved alignment/direction at the far
        // edge. Our visible bar extends rightward by its width; keep that bar
        // inside the same line before the continuous/paged transform scales it.
        // Nonempty first-strong and mixed-run caret positions remain untouched.
        let mut doc_rect = doc_rect;
        if shaped.text_byte_len() == 0 {
            doc_rect.origin.x = doc_rect
                .origin
                .x
                .min((index.layout_width() - caret_width).max(entry.indent));
        }
        Some(
            tx.caret_geometry(
                block,
                entry,
                doc_rect,
                preedit
                    .as_ref()
                    .map_or(placed.at.pos, |(_, caret)| BytePos(*caret)),
                placed.affinity,
            ),
        )
    }

    pub(super) fn caret_view_geometry(
        &self,
        bounds: Rect<Committed>,
    ) -> Option<(Rect<Committed>, (f32, f32))> {
        if self.session.region_edit_active() {
            let current = self.current_preedit_read(self.preedit_wrap_width(bounds.size.width));
            self.region_caret_view_in(bounds, &current)
                .map(|(geometry, _)| geometry)
        } else {
            self.caret_view_geometry_at(bounds, self.session.body_caret(), true)
        }
    }

    pub(super) fn caret_band_for(
        &self,
        placed: Placed<DocCaret>,
        include_preedit: bool,
    ) -> Option<Rect<Content>> {
        let bounds = self.layout_bounds.get()?;
        if !self.preedit.is_active() {
            self.query_core().sync_layout(bounds.size.width);
        }
        // **Card B1.** The caret's CONTENT-space band comes from the page-aware
        // seam (in paged mode the fragment holding the caret's line, NOT the
        // continuous axis — the pre-B1 `content_scroll_top(r.origin.y)` diverged
        // from the paged axis by ~(page step − content) per page). Continuous
        // mode reproduces `content_scroll_top` exactly.
        let (caret_win, (top, band_bottom)) =
            self.caret_view_geometry_at(bounds, placed, include_preedit)?;
        let bottom = top + (band_bottom - top).max(4.0);
        // w7-15c — through the engine: the band goes to the declared follow,
        // which reveals it (minimal move, clamped against the page-aware extent
        // it commits first) at the next commit and flashes the bar when it
        // moved. The caret's x keeps two caret positions on one line distinct.
        let local = self.layout_bounds.to_local(caret_win.origin);
        Some(Rect::new(
            local.x + self.query_core().scroll_offset_x(),
            top,
            caret_win
                .size
                .width
                .max(self.caret_width.get()? * self.query_core().view_zoom()),
            bottom - top,
        ))
    }

    pub(super) fn caret_band_at(&self, placed: Placed<DocCaret>) -> Option<Rect<Content>> {
        self.caret_band_for(placed, false)
    }

    pub(super) fn caret_band(&self) -> Option<Rect<Content>> {
        if self.session.region_edit_active() {
            let bounds = self.layout_bounds.get()?;
            let current = self.current_preedit_read(self.preedit_wrap_width(bounds.size.width));
            let geometry = self.region_geometry_for_publication(bounds, &current)?;
            let ((rect, _), hint) = self.region_caret_view(&current, Some(&geometry))?;
            // A fixed paper cannot reveal its invisible temporary tail. Keep
            // the actual caret in the cache/IME path; only follow stays quiet.
            let paper = self.query_core().region_paper_geometry(hint, &geometry)?;
            let visible = rect.intersection(paper)?;
            let local = self.layout_bounds.to_local(visible.origin);
            let top = local.y + self.query_core().scroll_offset_y();
            return Some(Rect::new(
                local.x + self.query_core().scroll_offset_x(),
                top,
                visible.size.width,
                visible.size.height.max(4.0),
            ));
        }
        if self.cell_edit_active() {
            if self.preedit.is_active() {
                let bounds = self.layout_bounds.get()?;
                let super::preedit_cache::PreeditPublication::Accepted { prepared, caret } =
                    self.current_preedit_read(self.preedit_wrap_width(bounds.size.width))
                else {
                    return None;
                };
                let (rectangle, clip) = self.prepared_cell_caret_local(bounds, &prepared, caret)?;
                if self.presentation.get().is_paged()
                    && !super::current_cell_geometry::current_caret_fits_paper(rectangle, clip)
                {
                    return None;
                }
                return Some(self.cell_local_to_content(rectangle));
            }
            return self.cell_caret_content_rect();
        }
        if self.preedit.is_active() {
            self.caret_band_for(self.session.body_caret(), true)
        } else {
            self.caret_band_at(self.session.body_caret())
        }
    }

    pub(super) fn record_edit(&self, source: SnapshotSource) {
        if super::last_write_unrecorded(&self.model) {
            self.history.borrow_mut().clear();
        }
        let state = self.session.edit_state();
        let source = if self.session.has_selection() {
            SnapshotSource::Structural
        } else {
            source
        };
        let m = self.model.borrow_untracked();
        self.history.borrow_mut().snapshot_state(&m, state, source);
    }

    /// Shared post-mutation publication. Native event callers retain their
    /// scoped damage band; programmatic commands request damage in commit.
    pub(super) fn commit_edit_at(&self, caret: DocCaret) {
        self.session.set_body_caret(Placed::down(caret));
        self.publish_edit();
    }

    /// One keyboard formatting table for body and live-cell callers.
    /// Each row is the accelerator (plus Shift where marked) and nothing else,
    /// decoded through the one chord door ([`openapp_platform::Shortcut::matches`],
    /// [`openapp_platform::ModifierMatch::Exact`]) — the same door the edit
    /// commands' table takes, so ⌃⌘B (macOS) or Super+Ctrl+B is not Bold.
    pub(super) fn apply_formatting_key(&self, key: &Key, modifiers: Modifiers) -> bool {
        use crate::editor::input::FormattingCommand;
        match crate::editor::input::formatting(key, modifiers) {
            Some(FormattingCommand::Toggle(format)) => self.toggle_format(format),
            Some(FormattingCommand::Align(alignment)) => self.set_alignment(alignment),
            Some(FormattingCommand::StepSize(step)) => self.step_paragraph_font_size(step),
            None => return false,
        }
        true
    }
}

#[cfg(test)]
#[path = "handle/field_tests.rs"]
mod field_tests;

impl RichDocAreaHandle {
    /// Read accepted original-table fragments without a second layout algorithm.
    /// Paged receipt coordinates are page-local; continuous coordinates are
    /// widget-local. Empty means unavailable/non-table; never guessed full-wrap ink.
    pub fn prepared_table_fragments(&self, table: BlockId) -> Vec<Rc<PreparedTableFragment>> {
        self.query_core().prepared_table_fragments(table)
    }
}

/// The debug-only warning for an embed payload no renderer resolves: it would
/// paint the empty fallback silently. Once per payload type per thread.
#[cfg(debug_assertions)]
fn debug_warn_embed_without_renderer<P: 'static>() {
    thread_local! {
        static WARNED: std::cell::RefCell<std::collections::HashSet<std::any::TypeId>> = Default::default();
    }
    // The thread-local is named only in the non-generic fn below
    // (tests/misc_12/conf_tls_outside_hot_patches.rs).
    #[cfg_attr(debug_assertions, inline(never))]
    fn first_warning(payload: std::any::TypeId) -> bool {
        WARNED.with(|w| w.borrow_mut().insert(payload))
    }
    if first_warning(std::any::TypeId::of::<P>()) {
        openapp_trace::event!(
            "widgets::embed_without_renderer",
            "level" => "warn",
            "payload" => std::any::type_name::<P>(),
            "hint" => "no renderer is registered for this embed payload type, so it paints the \
                       empty fallback: register one with `embed_renderer_for`, or insert a chart \
                       with `insert_chart`.",
        );
    }
}

impl RichDocAreaHandle {
    /// Set native embed placement as one property-only Undo step. Source IDs,
    /// pending typing and addressed sessions stay with their existing owners.
    pub fn set_embed_placement(
        &self,
        revision: u64,
        block: openapp_text::BlockId,
        value: openapp_text::DocEmbedPlacement,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<openapp_text::DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || openapp_text::DocStyleError::InputBusy,
            |draft| {
                if draft.set_embed_placement(block, value) {
                    Ok(true)
                } else {
                    Err(openapp_text::DocStyleError::InvalidDefinition)
                }
            },
        )
    }
}

impl RichDocAreaHandle {
    /// Convert selected native source text with one Undo/Redo step. No-op output
    /// leaves revision/Redo/input untouched. Busy/read-only/stale/borrowed or
    /// cross-story work refuses; no app traversal or guessed byte map is needed.
    pub fn transform_text(
        &self,
        revision: u64,
        fold: openapp_style::TextTransform,
    ) -> Result<
        openapp_text::DocTransactionOutcome<()>,
        openapp_text::DocTransactionError<openapp_text::DocFormatError>,
    > {
        self.transform_text_with(revision, openapp_text::DocCaseEdit::new(fold))
    }
    /// Apply Sentence/Toggle or explicit supported authored casing policy using
    /// the same source mapper, native admission, session and one Undo as transform_text.
    pub fn transform_text_with(
        &self,
        revision: u64,
        request: openapp_text::DocCaseEdit,
    ) -> Result<
        openapp_text::DocTransactionOutcome<()>,
        openapp_text::DocTransactionError<openapp_text::DocFormatError>,
    > {
        self.input_ready(|| openapp_text::DocFormatError::InputBusy)?;
        if self.session.edit_state().selected_atomic.is_some() || !self.session.has_text_target() {
            return Err(openapp_text::DocTransactionError::Rejected(
                openapp_text::DocFormatError::InvalidSelection,
            ));
        }
        self.transaction(revision, |draft, state| {
            state.selection = draft
                .transform_text_with(state.selection, request)
                .ok_or(openapp_text::DocFormatError::InvalidSelection)?;
            if matches!(
                state.selection.caret,
                openapp_text::DocAddress::Document { .. }
            ) {
                state.body_return = state.selection.caret;
            }
            Ok(())
        })
    }
}

impl RichDocAreaHandle {
    /// Apply a desired original row order as one closed native Undo step. Sort
    /// keys/collation remain app policy; ID/bijection/span validation is native.
    pub fn reorder_table_rows(
        &self,
        revision: u64,
        table: openapp_text::BlockId,
        ids: &[openapp_text::RowId],
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<openapp_text::DocStyleError>,
    > {
        let order = {
            let model = self
                .model
                .try_borrow_untracked()
                .map_err(|_| openapp_text::DocTransactionError::Borrowed)?;
            let t = model
                .blocks()
                .find(|b| b.id() == table)
                .and_then(|b| b.as_table())
                .ok_or(openapp_text::DocTransactionError::Rejected(
                    openapp_text::DocStyleError::InvalidSelection,
                ))?;
            ids.iter()
                .map(|id| t.row_index(*id))
                .collect::<Option<Vec<_>>>()
                .ok_or(openapp_text::DocTransactionError::Rejected(
                    openapp_text::DocStyleError::InvalidSelection,
                ))?
        };
        let grid = if self.grid_history().is_some_and(|g| g.table == table) {
            Some(self.cell_selection.peek().permuted(&order, &[]).ok_or(
                openapp_text::DocTransactionError::Rejected(
                    openapp_text::DocStyleError::InvalidSelection,
                ),
            )?)
        } else {
            None
        };
        self.property_transaction_grid(
            revision,
            || openapp_text::DocStyleError::InputBusy,
            grid,
            |draft| {
                if draft.reorder_table_rows(table, ids) {
                    Ok(true)
                } else {
                    Err(openapp_text::DocStyleError::InvalidSelection)
                }
            },
        )
    }
    /// Column counterpart; original widths and addressed selections follow IDs.
    pub fn reorder_table_cols(
        &self,
        revision: u64,
        table: openapp_text::BlockId,
        ids: &[openapp_text::ColId],
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<openapp_text::DocStyleError>,
    > {
        let order = {
            let model = self
                .model
                .try_borrow_untracked()
                .map_err(|_| openapp_text::DocTransactionError::Borrowed)?;
            let t = model
                .blocks()
                .find(|b| b.id() == table)
                .and_then(|b| b.as_table())
                .ok_or(openapp_text::DocTransactionError::Rejected(
                    openapp_text::DocStyleError::InvalidSelection,
                ))?;
            ids.iter()
                .map(|id| t.col_index(*id))
                .collect::<Option<Vec<_>>>()
                .ok_or(openapp_text::DocTransactionError::Rejected(
                    openapp_text::DocStyleError::InvalidSelection,
                ))?
        };
        let grid = if self.grid_history().is_some_and(|g| g.table == table) {
            Some(self.cell_selection.peek().permuted(&[], &order).ok_or(
                openapp_text::DocTransactionError::Rejected(
                    openapp_text::DocStyleError::InvalidSelection,
                ),
            )?)
        } else {
            None
        };
        self.property_transaction_grid(
            revision,
            || openapp_text::DocStyleError::InputBusy,
            grid,
            |draft| {
                if draft.reorder_table_cols(table, ids) {
                    Ok(true)
                } else {
                    Err(openapp_text::DocStyleError::InvalidSelection)
                }
            },
        )
    }
}
