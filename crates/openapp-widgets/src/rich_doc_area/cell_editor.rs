// Existing RichDocArea cell editor implementation.
use super::*;

impl RichDocArea {
    /// Read-only grapheme range selected within the active table cell's text.
    /// This selection is independent of the parked document selection.
    pub fn cell_text_selection_signal(&self) -> ReadSignal<Option<(usize, usize)>> {
        self.cell_text_selection.clone()
    }

    /// Snapshot of the cell-buffer AT selection; None means its append caret
    /// or no live cell edit. Kept as a test observation of the shared source.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn cell_text_selection_for_test(&self) -> Option<(usize, usize)> {
        self.cell_text_selection.get()
    }

    // ── Phase 7.7 GR5 (p7-7-27) — in-cell DocTable editing ──────────────────
    //
    // A `DocBlock::Table` block hosts per-cell TEXT editing composed from the
    // grid substrate: a click resolves to a cell address off p7-7-26's per-cell
    // layout geometry and enters TEXT mode by routing through the GR3
    // `GridEditController::begin_edit` (`editing_cell.set(Some(addr))`, the sole
    // live-cell register); typed text lands in the cell's REAL styled-paragraph
    // content (the GR1 `StyledParagraphCell` fast path). Esc leaves TEXT mode
    // (`editing_cell.set(None)`) and enters CELL mode — a GR2 `Selection2D`
    // covering the just-edited cell. No new text-editing engine: the widget
    // routes typed text into the model cell the same way it edits its own
    // paragraphs (this tier is a single arena leaf that owns its key input),
    // and the mount is a reactive consequence of the `editing_cell` signal.

    /// Resolve a window-space `pos` to the `(row, col)` [`CellAddr`] of the
    /// cell it lands in WITHIN the table block at `block`, or `None` when the
    /// block is not a table or the point is outside its cell grid.
    ///
    /// The inverse of the paint placement in [`Renderable::paint`]: a table
    /// block's laid-out rows ([`BlockLayoutKind::Table`]) carry each
    /// cell's `x`/`width` relative to the block's left edge and each row's
    /// content-sized `height`; row tops accumulate `height + rule` from an
    /// initial one-rule top-edge inset (`rule` =
    /// [`openapp_text::BlockLayout::table_rule`]). A point past the
    /// last row/column clamps to the nearest edge cell so a click on an interior
    /// border still resolves (never a dead zone).
    pub(super) fn cell_addr_in_block(
        &self,
        block: usize,
        pos: Point<Committed>,
    ) -> Option<CellAddr> {
        let bounds = self.layout_bounds.get()?;
        let current = self
            .handle()
            .current_preedit_read(self.preedit_wrap_width(bounds.size.width));
        let tx = match &current {
            super::preedit_cache::PreeditPublication::Unavailable => {
                return None;
            }
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                self.query_core().view_tx_for_preedit(bounds, prepared)?
            }
            super::preedit_cache::PreeditPublication::Committed => {
                self.sync_layout(bounds.size.width);
                self.view_tx(bounds)
            }
        };
        let index = self.index.borrow();
        let entry = tx.entry_at_point(&index, block, pos)?;
        tx.cell_addr(entry, pos, index.window_direction())
    }

    /// Whether a press at window `pos` on the table block at
    /// `block` should SELECT the whole table as one atomic unit — its CHROME,
    /// as opposed to a cell (which enters a TEXT edit) or the region below the
    /// grid (which falls through to the document caret).
    ///
    /// The chrome is the grid's OUTER frame: the TOP outer border strip (the
    /// band the clamping [`Self::cell_addr_in_block`] would otherwise fold into
    /// row 0) and the horizontal slack beside the grid (a point left of the
    /// first column or right of the last — no cell there). Checked in the
    /// `MouseDown` arm AFTER the border-resize arm ([`Self::arm_table_edge_drag`])
    /// and the chrome layers, so a resize edge or an app move-drag still
    /// wins; a point BELOW the grid's bottom outer edge is deliberately NOT
    /// chrome (it hands it to the document caret so a click below a table
    /// lands after it). The exact inverse frame of `cell_addr_in_block`:
    /// entry-local, border-charged row stack, `total_width` = the column
    /// tiling.
    pub(super) fn table_chrome_select(&self, block: usize, pos: Point<Committed>) -> bool {
        let Some(bounds) = self.layout_bounds.get() else {
            return false;
        };
        let current = self
            .handle()
            .current_preedit_read(self.preedit_wrap_width(bounds.size.width));
        let tx = match &current {
            super::preedit_cache::PreeditPublication::Unavailable => {
                return false;
            }
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                let Some(tx) = self.query_core().view_tx_for_preedit(bounds, prepared) else {
                    return false;
                };
                tx
            }
            super::preedit_cache::PreeditPublication::Committed => {
                self.sync_layout(bounds.size.width);
                self.view_tx(bounds)
            }
        };
        let index = self.index.borrow();
        let Some(entry) = tx.entry_at_point(&index, block, pos) else {
            return false;
        };
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return false;
        };
        let Some(first) = rows.first() else {
            return false;
        };
        if first.cells.is_empty() {
            return false;
        }
        let local = tx.entry_local_point(entry, pos);
        // The grid's border-inclusive bottom (the block-height SSOT) and its
        // column-tiling width — the exact geometry the paint fold + the cell
        // hit-test use.
        let grid_bottom = TableRows::new(rows, entry.table_rule).grid_bottom();
        // G86: the grid's own left/right edges (carry the table's `x_offset`) —
        // auto-fill → `(0, wrap)`, so the slack test below is unchanged there.
        let (grid_left, grid_right) = TableColumns::new(rows, index.window_direction())
            .map(|cols| cols.extent())
            .unwrap_or((0.0, 0.0));
        // Below the grid's bottom outer edge → NOT chrome (K2/G54). Far above
        // the row → not this block's chrome (block_at would give a neighbour).
        if local.y > grid_bottom || local.y < -EDGE_SLOP {
            return false;
        }
        // The TOP outer border strip (the top border line the cell hit-test
        // mis-clamps into row 0).
        if local.y <= entry.table_rule {
            return true;
        }
        // The horizontal slack beside the grid (left / right outer margins) —
        // a resize edge there was already claimed by `arm_table_edge_drag`.
        local.x < grid_left || local.x > grid_right
    }

    /// Resolve a window-space `pos` to the byte offset (into the cell's
    /// JOINED flat text) the in-cell caret should seat at, for the cell `addr`
    /// of the table block at `block`. The inverse of the cell paint placement
    /// ([`Renderable::paint`], the table fold): the block-local point
    /// is inset by the cell's slot origin + [`TABLE_CELL_PADDING`], the owning
    /// stacked paragraph is picked by its `y` band, and that paragraph's shaped
    /// hit-test yields the local byte — folded back to the cell-flat offset over
    /// the `\n` joins. A point left of / above the text clamps to `0`; a point
    /// right of / below it clamps to that paragraph's end. `0` when the block is
    /// not a laid-out table or the address is out of range (the append-at-start
    /// default).
    #[cfg(any(test, feature = "__test-support"))]
    pub(super) fn cell_offset_at_point(
        &self,
        block: usize,
        addr: CellAddr,
        pos: Point<Committed>,
    ) -> usize {
        self.cell_placed_at_point(block, addr, pos).at
    }

    /// **The PLACED cell hit**: its byte offset and
    /// the side of a direction boundary / soft wrap the point stands on.
    pub(super) fn cell_placed_at_point(
        &self,
        block: usize,
        addr: CellAddr,
        pos: Point<Committed>,
    ) -> Placed<usize> {
        let Some(bounds) = self.layout_bounds.get() else {
            return Placed::down(0);
        };
        let current = self
            .handle()
            .current_preedit_read(self.preedit_wrap_width(bounds.size.width));
        let tx = match &current {
            super::preedit_cache::PreeditPublication::Unavailable => {
                return self.session.cell_caret()
            }
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                let Some(tx) = self.query_core().view_tx_for_preedit(bounds, prepared) else {
                    return self.session.cell_caret();
                };
                tx
            }
            super::preedit_cache::PreeditPublication::Committed => {
                self.sync_layout(bounds.size.width);
                self.view_tx(bounds)
            }
        };
        let index = self.index.borrow();
        let Some(entry) = index.entries().get(block) else {
            return Placed::down(0);
        };
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return Placed::down(0);
        };
        let (r, c) = (addr.row as usize, addr.col as usize);
        let Some(row) = rows.get(r) else {
            return Placed::down(0);
        };
        let Some(_) = row.cells.get(c) else {
            return Placed::down(0);
        };
        if let super::preedit_cache::PreeditPublication::Accepted { prepared, .. } = &current {
            if let super::preedit_cache::PreparedPreeditScope::Cell(cell) = &prepared.scope {
                if cell.block == entry.id && cell.addr == addr {
                    return tx
                        .current_cell_placed(entry, prepared, pos)
                        .unwrap_or_else(|| self.session.cell_caret());
                }
            }
        }
        tx.cell_placed(entry, addr, pos)
    }

    /// Current native bytes, read from the canonical session rather than a
    /// deferred observer. The model resolver clamps to a valid UTF-8 boundary.
    fn cell_flat_and_offset(&self) -> Option<(CellAddr, usize, String, usize)> {
        let state = self.session.edit_state();
        let m = self.model.borrow_untracked();
        let openapp_text::ResolvedDocAddress::Cell { caret, .. } =
            m.resolve_address(state.selection.caret)?
        else {
            return None;
        };
        let addr = CellAddr::new(caret.row, caret.col);
        let flat = m
            .block(caret.block)
            .as_table()?
            .cell_or_default(caret.row, caret.col)
            .flat_text();
        let off = caret.pos.0.min(flat.len());
        Some((addr, caret.block, flat, off))
    }

    fn set_cell_text_selection_bytes(&self, _flat: &str, anchor_byte: usize, focus_byte: usize) {
        self.session.set_cell_selection(anchor_byte, focus_byte);
    }

    fn cell_selection_unit(
        flat: &str,
        byte: usize,
        granularity: crate::editor::selection::SelectGranularity,
    ) -> (usize, usize) {
        use crate::editor::selection::{self, SelectGranularity};
        let range = match granularity {
            SelectGranularity::Char => byte..byte,
            SelectGranularity::Word => selection::word_range_at(flat, byte),
            SelectGranularity::Line => selection::line_range_at(flat, byte, false),
        };
        (range.start, range.end)
    }

    /// Seat the native cell caret, select its shared click unit, then place
    /// only transient origin/tolerance bookkeeping in the common gesture slot.
    pub(super) fn select_or_arm_in_cell(
        &self,
        block: usize,
        addr: CellAddr,
        seed_byte: usize,
        click_count: u8,
        point: Point<Committed>,
    ) {
        self.begin_cell_edit(block, addr, seed_byte);
        let Some((_, _, flat, caret_off)) = self.cell_flat_and_offset() else {
            return;
        };
        let selection = crate::editor::selection::SelectionModel::<usize>::default();
        let Some(origin) =
            selection.press(point, click_count, None, caret_off, |byte, granularity| {
                Some(Self::cell_selection_unit(&flat, byte, granularity))
            })
        else {
            return;
        };
        if selection.granularity() != crate::editor::selection::SelectGranularity::Char {
            self.set_cell_text_selection_bytes(&flat, origin.0, origin.1);
        }
        self.arm_cell_text_gesture(selection);
    }

    /// Shift preserves the native anchor and arms character extension using
    /// the same pointer tolerance as an ordinary cell press.
    fn shift_extend_cell_selection(&self, focus_byte: usize, point: Point<Committed>) {
        let Some((addr, block, flat, caret_off)) = self.cell_flat_and_offset() else {
            return;
        };
        let anchor_byte = {
            let state = self.session.edit_state();
            let m = self.model.borrow_untracked();
            state
                .selection
                .anchor
                .and_then(|a| m.resolve_address(a))
                .and_then(|a| match a {
                    openapp_text::ResolvedDocAddress::Cell { caret, .. }
                        if caret.block == block
                            && caret.row == addr.row
                            && caret.col == addr.col =>
                    {
                        Some(caret.pos.0)
                    }
                    _ => None,
                })
                .unwrap_or(caret_off)
        };
        self.set_cell_text_selection_bytes(&flat, anchor_byte, focus_byte);
        let selection = crate::editor::selection::SelectionModel::<usize>::default();
        selection.press(
            point,
            1,
            Some(anchor_byte),
            focus_byte,
            |_, _| unreachable!(),
        );
        self.arm_cell_text_gesture(selection);
    }

    /// False retires a gesture whose cell scope no longer resolves. Remaining
    /// inside the shared click tolerance keeps a valid gesture alive.
    pub(super) fn extend_cell_pointer_selection(
        &self,
        selection: &crate::editor::selection::SelectionModel<usize>,
        point: Point<Committed>,
    ) -> bool {
        let Some((addr, block, flat, caret_off)) = self.cell_flat_and_offset() else {
            return false;
        };
        let anchor_byte = {
            let state = self.session.edit_state();
            let m = self.model.borrow_untracked();
            state
                .selection
                .anchor
                .and_then(|a| m.resolve_address(a))
                .and_then(|a| match a {
                    openapp_text::ResolvedDocAddress::Cell { caret, .. }
                        if caret.block == block
                            && caret.row == addr.row
                            && caret.col == addr.col =>
                    {
                        Some(caret.pos.0)
                    }
                    _ => None,
                })
                .unwrap_or(caret_off)
        };
        let hit = Cell::new(None);
        if let Some((anchor, focus)) = selection.extend(
            point,
            (anchor_byte, caret_off),
            || {
                let placed = self.cell_placed_at_point(block, addr, point);
                hit.set(Some(placed));
                Some(placed.at)
            },
            |byte, granularity| Self::cell_selection_unit(&flat, byte, granularity),
        ) {
            self.session.set_cell_selection(anchor, focus);
            let placed = hit
                .get()
                .filter(|p| p.at == focus)
                .unwrap_or(Placed::down(focus));
            self.session.set_cell_caret(placed);
        }
        true
    }

    /// Resolve a cell-flat byte `off` to the `(paragraph index, local
    /// byte)` it lands in WITHIN a LAID-OUT cell's stacked paragraphs — the
    /// paint-fold twin of [`openapp_text::StyledParagraphCell::resolve_flat`]
    /// (which resolves against the MODEL cell). An offset on an intra-cell `\n`
    /// join resolves to the END of the paragraph before it; past the flat end it
    /// clamps to the last laid-out paragraph's end. Always returns a valid
    /// `(index, byte)` for a non-empty `cell.paras` (the layout invariant: a
    /// cell has at least one shaped paragraph).
    pub(super) fn cell_layout_resolve(cell: &TableCellLayout, off: usize) -> (usize, usize) {
        if cell.paras.is_empty() {
            return (0, 0);
        }
        let n = cell.paras.len();
        let mut local = off;
        for (i, p) in cell.paras.iter().enumerate() {
            let plen = p.shaped.text_byte_len();
            if local <= plen {
                return (i, local);
            }
            local -= plen;
            if i + 1 < n {
                // Step over the single-byte intra-cell `\n` join.
                local = local.saturating_sub(1);
            }
        }
        let last = n - 1;
        (last, cell.paras[last].shaped.text_byte_len())
    }

    /// The live cell's laid-out geometry, `f` applied to it — `None` when no
    /// cell edit is live or the table is not laid out.
    fn with_live_cell_layout<R>(&self, f: impl FnOnce(&TableCellLayout) -> R) -> Option<R> {
        self.handle().with_live_cell_layout(f)
    }

    /// **Cell offset `off` standing at `affinity`, normalised**
    /// against the live cell's painted paragraph: Upstream only where it is a
    /// different place than downstream. The cell keys' placed writes (→, End).
    pub(super) fn cell_placed(
        &self,
        off: usize,
        affinity: openapp_text::Affinity,
    ) -> Placed<usize> {
        if affinity == openapp_text::Affinity::Downstream {
            return Placed::down(off);
        }
        self.with_live_cell_layout(|cell| {
            let (pi, local) = Self::cell_layout_resolve(cell, off);
            cell.paras
                .get(pi)
                .map_or(openapp_text::Affinity::Downstream, |p| {
                    p.shaped
                        .placed_affinity(BytePos(local.min(p.shaped.text_byte_len())), affinity)
                })
        })
        .map_or(Placed::down(off), |a| Placed::new(off, a))
    }

    /// **The in-cell-edit DOCUMENT-MUTATION containment invariant — the ONE
    /// canonical predicate every inbound channel
    /// consults.**
    ///
    /// `true` while a [`DocBlock`](openapp_text::DocBlock)`::Table` cell edit is
    /// live (`editing_cell` is `Some`). During that window the document caret is
    /// PARKED at a stale position — [`Self::begin_cell_edit`] clears
    /// `anchor`/`selected_block`/`preedit` but deliberately NOT `self.caret` — so
    /// the invariant is: **no document mutation, and no move of the parked
    /// document caret / selection / preedit, while a cell edit is live.** The
    /// `UiEvent` channel enforces this at the single [`Self::handle_inner`]
    /// whitelist chokepoint (FT-1/5/7). This predicate re-asserts the SAME rule
    /// at every NON-`UiEvent` inbound channel — the funnels that reach a
    /// document-mutating method WITHOUT passing through `handle_inner`.
    ///
    /// ── Inbound-channel census (every non-`UiEvent` path into this widget) ──
    ///
    /// **GATED** — each early-returns from the document path while this predicate
    /// holds:
    ///   * the a11y `Action::SetTextSelection` funnel →
    ///     [`Self::accessibility_actions`] (FT-8; REDIRECTED by the
    ///     table accessibility routing). The runtime a11y drain (`runtime.rs`)
    ///     resolves the AT request's run nodes and calls
    ///     `WidgetArena::set_accessibility_text_selection` → this widget method,
    ///     bypassing `handle_inner`. Ungated it moved the parked caret + created a
    ///     document selection out from under the live cell edit (council #4
    ///     BLOCKER, probe-confirmed). FT-8 suppressed it; A11Y-2 now REDIRECTS it
    ///     into the cell edit buffer: while a cell edit is live the widget's AX
    ///     text surface IS the cell buffer (see [`Self::cell_edit_ax_text`]), so
    ///     the funnel selects within `cell_text_selection` instead of the
    ///     document. The document caret/selection are STILL never moved and the
    ///     document model is STILL never mutated — the redirect touches ONLY
    ///     cell-edit state, so the containment invariant holds unweakened.
    ///   * the `Findable` replace channel → `Findable` +
    ///     `Findable` (FT-8). A `FindBar` opened
    ///     BEFORE the cell edit stays live (`Cmd/Ctrl+F` DURING the edit is
    ///     `handle_inner`-contained, but a prior bar's Replace / Replace-All button
    ///     is not); its click resolves the live `&dyn Findable` and calls
    ///     `replace()` → `replace_for_findable`, mutating the document + moving the
    ///     parked caret (council #4 MEDIUM, probe-confirmed reachable).
    ///   * the documented PROGRAMMATIC seam [`RichDocAreaHandle`] and ALL its
    ///     document-mutating mutators (FT-9) — `toggle_format`, `set_alignment`,
    ///     `set_paragraph_font_size`, `step_paragraph_font_size`, `toggle_list`, `select_all`, `cut`,
    ///     `paste`, `insert_object`, `undo`, `redo` (the last two via the shared
    ///     `apply_history` chokepoint). The toolbar / app-menu seam shares the
    ///     model + document signals but never passes through `handle_inner`; the
    ///     handle carries a `Copy` clone of the `editing_cell` SSOT and gates on
    ///     its OWN [`RichDocAreaHandle::cell_edit_active`] mirror. Ungated,
    ///     `handle.select_all()` moved the parked caret + formed a document
    ///     selection and `handle.cut()`/`paste()`/`insert_object()`/`undo()`
    ///     mutated the document out from under the live cell edit (council #5 HIGH,
    ///     probe-confirmed). Read-only handle accessors (`selected_text`, `copy`,
    ///     `caret_format`) stay UNGATED — doc-inert (the cleared selection makes
    ///     them observe the collapsed parked caret). This ALSO hardens the document
    ///     context-menu Cut/Paste/Select-All callbacks below (belt-and-suspenders:
    ///     they route through these now-gated handle mutators). The REFUSAL is the
    ///     DEFAULT (no implicit commit-then-apply); the EXPLICIT sanctioned exit
    ///     for async app flows is [`RichDocAreaHandle::commit_cell_edit`], which
    ///     ends the live edit through the SAME tear-down as
    ///     [`Self::exit_cell_edit`] (it shares this widget's cell-edit tear-down
    ///     state behind `Rc`s), after which the mutators + `with_history` proceed.
    ///
    /// **PROVEN-SAFE** — reasoned at source; no gate needed:
    ///   * the table STRUCTURE ops ([`RichDocAreaHandle::insert_table_row`],
    ///     [`RichDocAreaHandle::insert_table_col`],
    ///     [`RichDocAreaHandle::delete_table_row`],
    ///     [`RichDocAreaHandle::delete_table_col`]): the editing session holds
    ///     stable table / row / column identities, so an insertion keeps the
    ///     live cell while numeric positions shift, and deleting the edited
    ///     cell's row or column exits the cell edit to the nearest body
    ///     paragraph.
    ///   * the table geometry ops [`RichDocAreaHandle::resize_table_col`] /
    ///     [`RichDocAreaHandle::resize_table_row`] — set a per-column weight / per-row
    ///     minimum + bump the block version but REMAP NO cell
    ///     ([`RichDocModel::resize_col`] / [`RichDocModel::resize_row`]: "A resize
    ///     perturbs no cell or cell version"). The table layout DOES repaint the
    ///     new geometry, but the parked `editing_cell` address survives (no cell
    ///     was re-addressed) and the mounted repaint bump rebuilds the layout index
    ///     so the in-cell editor's caret transform is recomputed from the new
    ///     geometry — both stay valid. Runs during a live edit.
    ///   * the `Findable` NON-mutating members (FT-9, source-verified doc-inert):
    ///     `Findable::find` (read-only match scan), `Findable::highlight_match` →
    ///     `Findable` (writes only the
    ///     `find_highlight` display `Cell`), `Findable::scroll_to` →
    ///     `Findable` (writes only `scroll_y`),
    ///     `Findable::clear_find_highlights` (clears the display highlight), and
    ///     `Findable` (only closes the transaction
    ///     bracket — the per-match `Findable` it brackets is
    ///     itself GATED above). None mutate document text or move the document
    ///     caret, so a live `FindBar`'s find / highlight / scroll during a cell
    ///     edit is harmless.
    ///   * the inherited no-op `Widget::set_accessibility_labelled_by` (FT-9) —
    ///     `RichDocArea` does NOT override it (inherits the empty default), so the
    ///     a11y labelled-by funnel touches no document state and moves no caret.
    ///   * a11y `Action::Click` / `Expand` / `Collapse` — the runtime synthesizes
    ///     a positional `MouseDown{Left}` + `MouseUp` through `dispatch_event`,
    ///     which re-enters `Widget::handle` → `handle_inner`, where the single
    ///     `MouseDown{Left}` boundary ([`Self::handle_cell_edit_left_press`])
    ///     contains it (switch-or-exit, never a doc mutation). Contained by FT-7.
    ///   * a11y `Action::Focus` — routes to the focus manager only; it invokes no
    ///     document-mutating widget method and does not move the caret.
    ///   * a11y `Action::Increment` / `Decrement` / `SetValue` →
    ///     `Widget::set_accessibility_value_action`. `RichDocArea` does NOT
    ///     override it (inherits the empty default) and declares no `AxNumeric`
    ///     range, so a real AT never sends it and the funnel is inert regardless.
    ///   * a11y synthetic item actions (grid row/cell `Click` / `ScrollIntoView`)
    ///     → `Widget::accessibility_item_action`. `RichDocArea` does NOT override
    ///     it (inherits the empty default) — the grid AX subtree is read-only.
    ///   * a landed spell-check pass (`spell_runner::SpellRunner`) — writes ONLY
    ///     the squiggle `Signal` (display underlines); it mutates no document text
    ///     and moves no caret.
    ///   * the IME / drop caret-geometry registry callbacks
    ///     ([`Widget::mount`] registers `caret_position` +
    ///     `caret_view`) — they PUBLISH read-only caret geometry to the runtime;
    ///     they never write the model.
    ///   * the document context-menu Paste / Cut / Select-All callbacks and the
    ///     spell correction-replace closure ([`Self::misspelled_rows_at`]) — these
    ///     fire ONLY from a menu popup mounted by [`Self::open_context_menu`],
    ///     reached solely via `MouseDown{Right}`, which `handle_inner` SUPPRESSES
    ///     during a cell edit. A menu mounted BEFORE the edit is dismissed by the
    ///     outside-click that enters the edit (the dismiss consumes that click, so
    ///     entering the edit takes a SEPARATE later click — by which point no menu
    ///     is mounted). The callback therefore cannot fire while `editing_cell` is
    ///     `Some`: proven-unreachable, unlike the persistent `FindBar` above.
    ///
    /// The gated channels above call this predicate; a new inbound channel that
    /// can reach a document-mutating method MUST either be added to the
    /// PROVEN-SAFE list with its reasoning or gated on this predicate.
    pub(super) fn cell_edit_active(&self) -> bool {
        self.session.editing_cell().is_some()
    }

    fn begin_cell_edit(&self, block: usize, addr: CellAddr, seed_offset: usize) {
        self.preedit.cancel(&self.editor_repaint);
        self.history.borrow_mut().break_run();
        self.cell_selection.set_if_changed(Selection2D::default());
        gestures::retire(&self.gesture);
        self.session
            .enter_cell(block, addr, Placed::down(seed_offset));
        crate::editor::caret::repaint(&self.editor_repaint);
    }

    pub(super) fn exit_cell_edit_to_cell_mode(&self) {
        self.handle().exit_cell_mode(true);
    }

    pub(super) fn exit_cell_edit(&self) {
        self.handle().exit_cell_mode(false);
    }

    /// Enter the same stable original cell for an admitted object receipt.
    pub(super) fn activate_cell_object(&self, address: openapp_text::DocAddress) -> bool {
        let resolved = self.model.borrow_untracked().resolve_address(address);
        let Some(openapp_text::ResolvedDocAddress::Cell { caret, .. }) = resolved else {
            return false;
        };
        self.begin_cell_edit(
            caret.block,
            CellAddr::new(caret.row, caret.col),
            caret.pos.0,
        );
        true
    }

    /// The single `MouseDown{Left}` boundary while a table cell edit is live.
    /// This is the ONE admitted mutation-adjacent
    /// interaction inside the in-cell whitelist ([`Self::handle_inner`]): it
    /// SWITCHES the live cell, SELECTS within it, or DISMISSES the
    /// edit. Original cell objects are admitted by their canonical address;
    /// body objects and embeds NEVER receive this live-cell press — the mutation holes, where [`Self::forward_to_embed`] /
    /// [`Self::select_object`] / [`Self::forward_to_object`] would run `touch_*` +
    /// [`Self::commit_edit`] (or set a document selection / move the caret) at
    /// the STALE parked document caret.
    ///
    /// Pinned contract:
    ///   • a non-shift press on a table cell re-enters [`Self::begin_cell_edit`]
    ///     on that cell (the switch transition — same or another table; the
    ///     document caret stays parked, the new cell becomes live) and then
    ///     ([`Self::select_or_arm_in_cell`]) SELECTS THE WORD under a double-click
    ///     or ARMS a character text drag under a single click — the ensuing
    ///     `MouseMove`s extend the CELL's own selection ([`Self::cell_text_selection`]);
    ///   • a SHIFT press inside the LIVE cell EXTENDS that cell's text selection
    ///     to the click ([`Self::shift_extend_cell_selection`]) instead of
    ///     dismissing (shift-click extends, like document text);
    ///   • ANY other press (empty area, a paragraph, an embed row, an inline
    ///     object, an atomic block, or a shift-press outside the live cell) EXITS
    ///     the edit via the one GR3 path [`Self::exit_cell_edit`] and consumes the
    ///     press. These outside-body/embed paths leave document content and
    ///     the parked body caret untouched. Admitted original cell objects can
    ///     select or signal Changed only through their canonical cell address;
    ///     they never create a body selection or forward to a body payload.
    ///     Ordinary ICS text selection retains its existing containment.
    pub(super) fn handle_cell_edit_left_press(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
        hit: &editing::PointerHit,
        pos: Point<Committed>,
        modifiers: Modifiers,
        click_count: u8,
    ) -> EventResult {
        for region in hit.regions() {
            match region {
                editing::PointerRegion::TableEdge(block, edge) => {
                    if self.arm_table_edge_drag(*block, *edge, pos) {
                        return EventResult::Handled;
                    }
                }
                editing::PointerRegion::Object(hit) => {
                    return self.handle_object_press(ctx, event, hit, click_count);
                }
                editing::PointerRegion::Cell(block, addr, placed) => {
                    if modifiers.shift {
                        let state = self.session.edit_state();
                        let same_cell = matches!(self.model.borrow_untracked().resolve_address(state.selection.caret),
                            Some(openapp_text::ResolvedDocAddress::Cell { caret, .. })
                                if caret.block == *block && caret.row == addr.row && caret.col == addr.col);
                        if same_cell {
                            let occurrence_changed =
                                self.accept_table_occurrence(*block, *addr, pos);
                            self.shift_extend_cell_selection(placed.at, pos);
                            self.finish_table_occurrence(ctx, occurrence_changed);
                            return EventResult::Handled;
                        }
                    } else {
                        let occurrence_changed = self.accept_table_occurrence(*block, *addr, pos);
                        self.deselect_block(ctx);
                        self.select_or_arm_in_cell(*block, *addr, placed.at, click_count, pos);
                        if click_count < 2 {
                            self.session.set_cell_caret(*placed);
                        }
                        self.finish_table_occurrence(ctx, occurrence_changed);
                        return EventResult::Handled;
                    }
                }
                // The live-cell admission policy excludes every document-
                // mutating built-in. No body-object/embed handler can run here.
                _ => {}
            }
        }
        self.exit_cell_edit();
        EventResult::Handled
    }

    /// Pure current hit receipt. Hover never writes the active presentation.
    pub(super) fn table_occurrence_at(
        &self,
        block: usize,
        addr: CellAddr,
        pos: Point<Committed>,
    ) -> Option<Option<TableOccurrence>> {
        let bounds = self.layout_bounds.get()?;
        let tx = self.current_query_view(bounds)?;
        let model = self.model.borrow_untracked();
        let original = model.blocks().nth(block)?;
        let row = original.as_table()?.row_id(addr.row)?;
        match &tx {
            DocViewTransform::Continuous { .. } => Some(None),
            DocViewTransform::Paged(geometry) => {
                let (_, _, _, slice) = geometry.resolve(pos)?;
                if slice.block_index != block || !geometry.table_fragment_contains(slice, pos) {
                    return None;
                }
                let index = self.index.borrow();
                let entry = index.entries().get(block)?;
                if entry.id != original.id()
                    || (!slice
                        .table_sections(entry)
                        .any(|section| section.original_rows.contains(&(addr.row as usize)))
                        && !slice.table_pieces.as_ref().is_some_and(|pieces| {
                            pieces
                                .iter()
                                .any(|piece| piece.cells.iter().any(|cell| cell.cell == addr))
                        }))
                {
                    return None;
                }
                // Unique original rows already have the canonical placement.
                // Keep ordinary/default-zero presses on their existing damage path.
                if !slice
                    .repeated_table_rows
                    .as_ref()
                    .is_some_and(|rows| rows.contains(&(addr.row as usize)))
                {
                    return Some(None);
                }
                Some(Some(TableOccurrence {
                    table: original.id(),
                    row,
                    page: slice.page,
                    column: slice.column,
                }))
            }
        }
    }
    pub(super) fn accept_table_occurrence(
        &self,
        block: usize,
        addr: CellAddr,
        pos: Point<Committed>,
    ) -> bool {
        let Some(next) = self.table_occurrence_at(block, addr, pos) else {
            return false;
        };
        self.table_occurrence.replace(next) != next
    }
    /// Physical-copy changes can leave the semantic caret and byte unchanged.
    /// Reuse existing geometry publication/damage, with no model/history clock.
    pub(super) fn finish_table_occurrence(&self, ctx: &mut EventCtx<'_>, changed: bool) {
        if !changed {
            return;
        }
        self.caret_follow.set_if_changed(None);
        self.refresh_caret_cache();
        self.refresh_selection_cache();
        if let Some(bounds) = self.layout_bounds.get() {
            ctx.damage_rect(Rect {
                origin: Point::new(0.0, 0.0),
                size: bounds.size,
            });
        }
    }

    /// Read-only TEXT-mode observation; no controller or second session.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn editing_cell_for_test(&self) -> ReadSignal<Option<CellAddr>> {
        self.editing_cell.clone()
    }

    /// Read-only grid-cell selection shared with the table editor's mode transitions.
    pub fn cell_selection_signal(&self) -> ReadSignal<Selection2D> {
        self.cell_selection.read_only()
    }

    /// Snapshot of the CELL-mode selection, whose ranges cover the just-edited cell.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn cell_selection_for_test(&self) -> Selection2D {
        self.cell_selection.get()
    }

    /// The widget-LOCAL rect of table cell `(row, col)` in the block at
    /// `block`, for tests — the inverse of `Self::cell_addr_in_block`, so a
    /// test can click a cell's center deterministically. `None` before the
    /// first paint or for a non-table block.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn table_cell_rect_for_test(
        &self,
        block: usize,
        row: u32,
        col: u32,
    ) -> Option<Rect<Local>> {
        if !self.query_core().ordinary_layout_allowed() {
            return None;
        }
        let bounds = self.layout_bounds.get()?;
        self.sync_layout(bounds.size.width);
        let tx = self.view_tx(bounds);
        let index = self.index.borrow();
        let [x, y, w, h] =
            Self::table_cell_local_rect(&index, &tx, block, row as usize, col as usize)?;
        Some(Rect {
            origin: Point::new(bounds.origin.x + x, bounds.origin.y + y),
            size: Size {
                width: w,
                height: h,
            },
        })
    }

    /// Full cell slot projected once through the current live view transform.
    /// Padding remains in native text space until each text consumer scales it.
    pub(super) fn table_cell_local_rect(
        index: &DocLayoutIndex,
        tx: &DocViewTransform,
        block: usize,
        row: usize,
        col: usize,
    ) -> Option<[f32; 4]> {
        let entry = index.entries().get(block)?;
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return None;
        };
        let row_layout = rows.get(row)?;
        let cell = row_layout.cells.get(col)?;
        if cell.is_covered() {
            return None;
        }
        if let DocViewTransform::Paged(geometry) = tx {
            let block = geometry.primary.get(&entry.id)?.block_index;
            let addr = CellAddr::new(row as u32, col as u32);
            let preferred = geometry
                .occurrence
                .filter(|at| at.table == entry.id && at.row == row)
                .and_then(|at| {
                    geometry
                        .pages
                        .get(at.page)?
                        .slices
                        .iter()
                        .find(|slice| slice.column == at.column && slice.block_index == block)
                });
            for slice in preferred.into_iter().chain(
                geometry
                    .pages
                    .iter()
                    .flat_map(|page| &page.slices)
                    .filter(|slice| slice.block_index == block),
            ) {
                let Some(physical) = slice.cell_rows(entry) else {
                    continue;
                };
                if let Some(cell) = physical
                    .flat_map(|row| row.cells())
                    .find(|cell| cell.addr == addr)
                {
                    let slot = cell.slot();
                    let column = geometry.slice_window_origin(slice)?;
                    return Some([
                        column.x + (entry.indent + slot.origin.x) * geometry.zoom
                            - tx.bounds().origin.x,
                        column.y + slice.col_top + slot.origin.y * geometry.zoom
                            - tx.bounds().origin.y,
                        slot.size.width * geometry.zoom,
                        slot.size.height * geometry.zoom,
                    ]);
                }
            }
            return None;
        }
        let top = TableRows::new(rows, entry.table_rule).row_top(row)?;
        let rect = tx.entry_rect_to_local(
            entry,
            cell.face_rect(top, cell.display_height(row_layout.height), (true, true)),
        );
        Some([
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ])
    }
}

impl<S: Copy> DocViewTransform<S> {
    pub(super) fn cell_addr(
        &self,
        entry: &BlockLayout,
        pos: Point<S>,
        direction: openapp_geo::LayoutDirection,
    ) -> Option<CellAddr> {
        let entry = self.prepared_entry_at(entry, pos);
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return None;
        };
        if rows.is_empty() {
            return None;
        }
        if let Some(result) = self.cell_piece_addr(entry, pos, direction) {
            return result;
        }
        let local = self.entry_local_point(entry, pos);
        let (local_x, local_y) = (local.x, local.y);
        if local_y < 0.0 {
            return None;
        }
        // Row: accumulate content-sized heights + the interior borders (K4). The
        // row content tops start one `TABLE_BORDER` in (the top outer edge). A
        // point INSIDE the grid — the top border band and every interior border
        // included — resolves to a row (the top border falls to row 0, an
        // interior border to the row below it), so the grid interior is never a
        // dead zone. A point BELOW the grid's bottom edge by more than
        // [`EDGE_SLOP`] is NOT clamped into the last row (K2/G54): it returns
        // `None`, and the caller falls through to the document caret path, which
        // lands the click in the block AFTER the table — the word-processor
        // convention. Within `EDGE_SLOP` of the bottom edge still lands in the
        // last row (the grid's own bottom is not a dead zone).
        let hit_row = TableRows::new(rows, entry.table_rule).row_at(local_y, EDGE_SLOP)?;
        let cells = &rows[hit_row].cells;
        if cells.is_empty() {
            return None;
        }
        // Column, through the ONE column geometry (w5-184 — mirrored under
        // Rtl): the band that covers `local_x`; a point past the TRAILING outer
        // edge clamps to the last column; a point in the LEADING slack (beside
        // the grid's leading edge, when the table carries an `x_offset`) is NOT
        // a cell (G86) — the chrome / caret path takes it.
        let hit_col = TableColumns::new(rows, direction)?.col_at(local_x)?;
        let address = rows[hit_row].cells[hit_col]
            .span
            .map_or(CellAddr::new(hit_row as u32, hit_col as u32), |span| {
                span.anchor
            });
        let source = &rows[address.row as usize].cells[address.col as usize];
        if source.spacing != openapp_geo::Insets::default() {
            let row = &rows[address.row as usize];
            if !source
                .face_rect(row.top, source.display_height(row.height), (true, true))
                .contains(local)
            {
                return None;
            }
        }
        Some(address)
    }
    pub(super) fn cell_placed(
        &self,
        entry: &BlockLayout,
        addr: CellAddr,
        pos: Point<S>,
    ) -> Placed<usize> {
        let entry = self.prepared_entry_at(entry, pos);
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return Placed::down(0);
        };
        let Some(row) = rows.get(addr.row as usize) else {
            return Placed::down(0);
        };
        let Some(cell) = row.cells.get(addr.col as usize) else {
            return Placed::down(0);
        };
        if let Some(placed) = self.cell_piece_placed(entry, addr, pos) {
            return placed;
        }
        let row_top = row.top;
        let local = self.entry_local_point(entry, pos);
        // The PADDED text origin (the cell slot inset by TABLE_CELL_PADDING).
        let text_x = cell.display_x() + cell.content_insets().left;
        let text_y = row_top + cell.content_insets().top + cell.content_origin;
        let rel_y = local.y - text_y;
        // The stacked paragraph whose `y` band contains `rel_y` (the last whose
        // top is at or above it); default to the first for a point above.
        let mut pi = 0usize;
        for (i, p) in cell.paras.iter().enumerate() {
            if rel_y >= p.y {
                pi = i;
            } else {
                break;
            }
        }
        let Some(para) = cell.paras.get(pi) else {
            return Placed::down(0);
        };
        let plen = para.shaped.text_byte_len();
        let local_pt = Point::new(local.x - text_x - para.indent, rel_y - para.y);
        // The CLAMPING hit-test (legacy CoWriter `hit_test_blocks` semantics): a
        // point LEFT of / above the text seats at `0`, a point right of / below
        // it at the paragraph end — never a dead `None` that would mis-default to
        // the append end for a left-of-text click.
        // w5-141b2 — the placed hit.
        let (local_byte, affinity) =
            openapp_text::hit_test_paragraph_placed(&para.shaped, local_pt);
        let local_byte = local_byte.min(plen);
        // Fold `(pi, local_byte)` back to the cell-flat offset: Σ preceding
        // paragraph byte lengths + one `\n` join each, then the local byte.
        let mut flat = 0usize;
        for p in cell.paras.iter().take(pi) {
            flat += p.shaped.text_byte_len() + 1;
        }
        Placed::new(flat + local_byte, affinity)
    }
}
