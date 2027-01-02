//! One addressed TEXT session. Positional signals are read-only projections;
//! pointer gestures, provisional IME and two-dimensional CELL selection keep
//! their existing owners and never store another text insertion point.
use super::*;
use openapp_text::{DocAddress, DocEditState, DocSelection, ResolvedDocAddress};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct State {
    edit: DocEditState,
    grid_table: Option<BlockId>,
}

impl openapp_signals::ReflexiveEq for State {}

pub(super) struct DocEditSession {
    model: openapp_text::SharedRichDocModel,
    state: Signal<State>,
    // A disposable projection used only if a deleted table no longer resolves.
    // Surviving text is always addressed by identity, never by this old index.
    last_story_block: Cell<usize>,
    /// Where the last Up/Down/Page move landed and the document x it aimed at,
    /// so a run of them keeps its column through shorter lines.
    vertical_goal: Cell<Option<(Placed<DocCaret>, f32)>>,
}

impl DocEditSession {
    pub(super) fn new(model: &openapp_text::SharedRichDocModel) -> Rc<Self> {
        let address = {
            let m = model.borrow_untracked();
            Self::body_address(&m, Placed::down(m.clamp(DocCaret::start())))
        };
        Rc::new(Self {
            model: model.clone(),
            state: Signal::new(State {
                edit: DocEditState::new(DocSelection::new(address), address),
                grid_table: None,
            }),
            last_story_block: Cell::new(0),
            vertical_goal: Cell::new(None),
        })
    }

    fn body_address(m: &RichDocModel, at: Placed<DocCaret>) -> DocAddress {
        m.address_of(ResolvedDocAddress::Document {
            caret: m.clamp(at.at),
            affinity: at.affinity,
        })
        .expect("body paragraph invariant")
    }
    // Structural endpoints remain structural; ordinary insertion commands still
    // clamp the projected DocCaret before accessing a paragraph.
    fn body_endpoint(m: &RichDocModel, at: Placed<DocCaret>) -> DocAddress {
        let (block, affinity) = if at.at.block >= m.block_count() {
            (m.block_count() - 1, openapp_text::Affinity::Upstream)
        } else {
            (at.at.block, openapp_text::Affinity::Downstream)
        };
        if m.block(block).is_atomic() {
            m.address_of(ResolvedDocAddress::Atomic { block, affinity })
                .expect("body unit")
        } else {
            Self::body_address(m, at)
        }
    }
    fn project_body_caret(m: &RichDocModel, state: State) -> Placed<DocCaret> {
        for address in [state.edit.selection.caret, state.edit.body_return] {
            if let Some(resolved) = m.resolve_address(address) {
                let affinity = match resolved {
                    ResolvedDocAddress::Document { affinity, .. }
                    | ResolvedDocAddress::Atomic { affinity, .. }
                    | ResolvedDocAddress::Cell { affinity, .. }
                    | ResolvedDocAddress::Region { affinity, .. } => affinity,
                };
                if let Some(caret) = resolved.body_boundary() {
                    return Placed::new(caret, affinity);
                }
            }
        }
        Placed::down(m.clamp(DocCaret::start()))
    }
    fn project_body_anchor(m: &RichDocModel, state: State) -> Option<DocCaret> {
        m.resolve_address(state.edit.selection.caret)?
            .body_boundary()?;
        m.resolve_address(state.edit.selection.anchor?)?
            .body_boundary()
    }
    fn project_selected(m: &RichDocModel, state: State) -> Option<usize> {
        state
            .edit
            .selected_atomic
            .and_then(|id| m.blocks().position(|b| b.id() == id && b.is_atomic()))
    }
    fn project_editing_cell(m: &RichDocModel, state: State) -> Option<CellAddr> {
        Self::cell(m, state).map(|(c, _)| CellAddr::new(c.row, c.col))
    }
    fn project_editing_table(m: &RichDocModel, state: State) -> Option<usize> {
        Self::cell(m, state)
            .map(|(c, _)| c.block)
            .or_else(|| state.grid_table.and_then(|id| Self::table(m, id)))
    }
    fn project_cell_caret(m: &RichDocModel, state: State) -> Placed<usize> {
        Self::cell(m, state).map_or(Placed::down(0), |(c, affinity)| {
            Placed::new(c.pos.0, affinity)
        })
    }
    fn cell(
        m: &RichDocModel,
        state: State,
    ) -> Option<(openapp_text::CellCaret, openapp_text::Affinity)> {
        match m.resolve_address(state.edit.selection.caret)? {
            ResolvedDocAddress::Cell { caret, affinity } => Some((caret, affinity)),
            _ => None,
        }
    }
    fn table(m: &RichDocModel, id: BlockId) -> Option<usize> {
        m.blocks()
            .position(|b| b.id() == id && b.as_table().is_some())
    }
    fn change(&self, f: impl FnOnce(&RichDocModel, &mut State)) {
        let mut state = self.state.peek();
        {
            let m = self.model.borrow_untracked();
            f(&m, &mut state);
            if !matches!(state.edit.selection.caret, DocAddress::Region { .. }) {
                state.edit.region_occurrence = None;
            } else if !matches!(
                m.resolve_address(state.edit.body_return),
                Some(ResolvedDocAddress::Document { .. })
            ) {
                // Repair only the parked BODY return after its original paragraph
                // retires. A live regional input owner and physical hint stay put.
                state.edit.body_return =
                    Self::body_address(&m, Self::project_body_caret(&m, state));
            }
        }
        self.state.set_if_changed(state);
    }
    fn observe<T: Clone + openapp_signals::MemoEq + 'static>(
        self: &Rc<Self>,
        f: impl Fn(&RichDocModel, State) -> T + 'static,
    ) -> ReadSignal<T> {
        let session = Rc::clone(self);
        derived(move || {
            let state = session.state.get();
            f(&session.model.borrow(), state)
        })
    }

    pub(super) fn caret_signal(self: &Rc<Self>) -> ReadSignal<Placed<DocCaret>> {
        self.observe(Self::project_body_caret)
    }
    pub(super) fn anchor_signal(self: &Rc<Self>) -> ReadSignal<Option<DocCaret>> {
        self.observe(Self::project_body_anchor)
    }
    pub(super) fn selected_signal(self: &Rc<Self>) -> ReadSignal<Option<usize>> {
        self.observe(Self::project_selected)
    }
    pub(super) fn editing_cell_signal(self: &Rc<Self>) -> ReadSignal<Option<CellAddr>> {
        self.observe(Self::project_editing_cell)
    }
    pub(super) fn editing_table_signal(self: &Rc<Self>) -> ReadSignal<Option<usize>> {
        self.observe(Self::project_editing_table)
    }

    // Native commands read the current owner, never a frame-settled memo. The
    // reactive observers above call these same projections at graph settlement.
    fn current<T>(&self, project: impl FnOnce(&RichDocModel, State) -> T) -> T {
        project(&self.model.borrow_untracked(), self.state.peek())
    }
    pub(super) fn track(&self) {
        let _ = self.state.get();
    }
    pub(super) fn body_caret(&self) -> Placed<DocCaret> {
        self.current(Self::project_body_caret)
    }
    pub(super) fn body_anchor(&self) -> Option<DocCaret> {
        self.current(Self::project_body_anchor)
    }
    pub(super) fn selected_block(&self) -> Option<usize> {
        self.current(Self::project_selected)
    }
    pub(super) fn editing_cell(&self) -> Option<CellAddr> {
        self.current(Self::project_editing_cell)
    }
    pub(super) fn editing_table(&self) -> Option<usize> {
        self.current(Self::project_editing_table)
    }
    pub(super) fn cell_caret(&self) -> Placed<usize> {
        self.current(Self::project_cell_caret)
    }
    pub(super) fn has_selection(&self) -> bool {
        self.current(|m, state| {
            let Some(anchor) = state
                .edit
                .selection
                .anchor
                .and_then(|a| m.resolve_address(a))
            else {
                return false;
            };
            let Some(focus) = m.resolve_address(state.edit.selection.caret) else {
                return false;
            };
            match (anchor, focus) {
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
                ) => a == b && (p, x) != (q, y),
                (
                    ResolvedDocAddress::Cell { caret: a, .. },
                    ResolvedDocAddress::Cell { caret: f, .. },
                ) => (a.block, a.row, a.col) == (f.block, f.row, f.col) && a.pos != f.pos,
                (a, f) => a
                    .body_boundary()
                    .zip(f.body_boundary())
                    .is_some_and(|(a, f)| a != f),
            }
        })
    }
    // Public compatibility observation only. Native editing/paint/AX use bytes.
    pub(super) fn cell_grapheme_selection_signal(
        self: &Rc<Self>,
    ) -> ReadSignal<Option<(usize, usize)>> {
        self.observe(|m, state| {
            let (caret, _) = Self::cell(m, state)?;
            let anchor = state.edit.selection.anchor?;
            let ResolvedDocAddress::Cell { caret: a, .. } = m.resolve_address(anchor)? else {
                return None;
            };
            let flat = m
                .block(caret.block)
                .as_table()?
                .cell_or_default(caret.row, caret.col)
                .flat_text();
            let starts = crate::text_ax::character_starts(&flat);
            let a = starts.partition_point(|&b| b < a.pos.0);
            let f = starts.partition_point(|&b| b < caret.pos.0);
            (a != f).then_some((a, f))
        })
    }
    // Value-only checkpoint of this SAME owner, including atomic/grid metadata.
    // Used to reject a batch if an unrelated native selection changed while its
    // draft was prepared; it is not another persistent session or revision.
    // Pure view-owner observation: no model borrow, including under a caller's
    // exclusive model guard. CELL/atomic selections have a parked text address.
    pub(super) fn has_text_target(&self) -> bool {
        let state = self.state.peek();
        state.edit.selected_atomic.is_none() && state.grid_table.is_none()
    }

    pub(super) fn region_edit_active(&self) -> bool {
        matches!(
            self.state.peek().edit.selection.caret,
            DocAddress::Region { .. }
        )
    }

    /// Set the SAME native text owner. A current physical receipt is optional
    /// for logical AT selection; pointer/IME callers require its real view.
    pub(super) fn enter_region(
        &self,
        address: DocAddress,
        occurrence: Option<openapp_text::RegionOccurrenceHint>,
    ) -> bool {
        let mut accepted = false;
        self.change(|m, s| {
            let Some(resolved @ ResolvedDocAddress::Region { .. }) = m.resolve_address(address)
            else {
                return;
            };
            if m.address_of(resolved) != Some(address) {
                return;
            }
            if !matches!(
                s.edit.selection.caret,
                DocAddress::Region { .. } | DocAddress::Cell { .. }
            ) {
                s.edit.body_return = Self::body_address(m, Self::project_body_caret(m, *s));
            }
            s.edit.selection = DocSelection::new(address);
            s.edit.region_occurrence = occurrence;
            s.edit.selected_atomic = None;
            s.grid_table = None;
            accepted = true;
        });
        accepted
    }

    fn return_to_body(m: &RichDocModel, s: &mut State) {
        let caret = Self::body_address(m, Self::project_body_caret(m, *s));
        s.edit.selection = DocSelection::new(caret);
        s.edit.body_return = caret;
        s.edit.region_occurrence = None;
        s.edit.selected_atomic = None;
        s.grid_table = None;
    }
    // Read-only projection for a closed atomic source-retirement transaction.
    // Publication and input ending remain with that transaction's normal tail.
    pub(super) fn returned_body_state(&self) -> DocEditState {
        let m = self.model.borrow_untracked();
        let mut state = self.state.peek();
        Self::return_to_body(&m, &mut state);
        state.edit
    }
    /// Only the common cancel-before-fallback finisher calls this method.
    pub(super) fn exit_region(&self) -> bool {
        let mut exited = false;
        self.change(|m, s| {
            if !matches!(s.edit.selection.caret, DocAddress::Region { .. }) {
                return;
            }
            Self::return_to_body(m, s);
            exited = true;
        });
        exited
    }

    pub(super) fn set_region_occurrence(&self, occurrence: openapp_text::RegionOccurrenceHint) {
        self.change(|_, s| {
            if matches!(s.edit.selection.caret, DocAddress::Region { .. }) {
                s.edit.region_occurrence = Some(occurrence);
            }
        });
    }

    pub(super) fn has_grid_target(&self) -> bool {
        self.state.peek().grid_table.is_some()
    }

    pub(super) fn checkpoint(&self) -> State {
        self.state.peek()
    }
    // Exact restoration of the same owner; safe when model access triggered a
    // deferred cancellation while a query already holds its layout cache.
    pub(super) fn restore_checkpoint(&self, state: State) {
        self.state.set_if_changed(state);
    }
    pub(super) fn edit_state(&self) -> DocEditState {
        self.state.peek().edit
    }
    pub(super) fn cell_range(&self) -> Option<(usize, usize)> {
        let state = self.state.peek();
        let m = self.model.borrow_untracked();
        let (focus, _) = Self::cell(&m, state)?;
        let ResolvedDocAddress::Cell { caret: anchor, .. } =
            m.resolve_address(state.edit.selection.anchor?)?
        else {
            return None;
        };
        (anchor.pos != focus.pos)
            .then_some((anchor.pos.0.min(focus.pos.0), anchor.pos.0.max(focus.pos.0)))
    }
    /// The document x a vertical move aims at: the previous one's while the
    /// caret still stands where it landed, else `x`, the caret's own.
    pub(super) fn vertical_aim(&self, x: f32) -> f32 {
        let caret = self.body_caret();
        self.vertical_goal
            .get()
            .filter(|(landed, _)| *landed == caret)
            .map_or(x, |(_, goal)| goal)
    }
    /// Land a vertical move and keep its aim for the next one.
    pub(super) fn set_body_caret_aiming(&self, caret: Placed<DocCaret>, x: f32) {
        self.set_body_caret(caret);
        self.vertical_goal.set(Some((self.body_caret(), x)));
    }
    /// A move along the line picks a new column.
    pub(super) fn drop_vertical_goal(&self) {
        self.vertical_goal.set(None);
    }
    pub(super) fn set_body_caret(&self, caret: Placed<DocCaret>) {
        self.last_story_block.set(caret.at.block);
        self.vertical_goal.set(None);
        self.change(|m, s| {
            s.edit.selection.caret = if s.edit.selection.anchor.is_some() {
                Self::body_endpoint(m, caret)
            } else {
                Self::body_address(m, caret)
            };
            s.edit.body_return = Self::body_address(m, caret);
        });
    }
    pub(super) fn set_body_anchor(&self, anchor: Option<DocCaret>) {
        self.change(|m, s| {
            if Self::cell(m, *s).is_some() {
                return;
            }
            s.edit.selection.anchor = anchor.map(|a| Self::body_endpoint(m, Placed::down(a)));
        });
    }
    pub(super) fn set_selected(&self, selected: Option<usize>) {
        self.change(|m, s| {
            s.edit.selected_atomic = selected
                .filter(|&i| i < m.block_count() && m.block(i).is_atomic())
                .map(|i| m.block(i).id())
        });
    }
    pub(super) fn enter_cell(&self, block: usize, addr: CellAddr, caret: Placed<usize>) {
        self.change(|m, s| {
            let Some(address) = m.address_of(ResolvedDocAddress::Cell {
                caret: openapp_text::CellCaret::new(block, addr.row, addr.col, BytePos(caret.at)),
                affinity: caret.affinity,
            }) else {
                return;
            };
            if Self::cell(m, *s).is_none() {
                s.edit.body_return = Self::body_address(m, Self::project_body_caret(m, *s));
            }
            s.edit.selection = DocSelection::new(address);
            s.edit.selected_atomic = None;
            s.grid_table = None;
            self.last_story_block.set(block);
        });
    }
    pub(super) fn set_cell_caret(&self, placed: Placed<usize>) {
        self.change(|m, s| {
            let Some((mut caret, _)) = Self::cell(m, *s) else {
                return;
            };
            caret.pos = BytePos(placed.at);
            if let Some(address) = m.address_of(ResolvedDocAddress::Cell {
                caret,
                affinity: placed.affinity,
            }) {
                s.edit.selection.caret = address;
            }
        });
    }
    pub(super) fn set_cell_selection(&self, anchor: usize, focus: usize) -> bool {
        let before = self.state.peek().edit.selection;
        self.change(|m, s| {
            let Some((caret, _)) = Self::cell(m, *s) else {
                return;
            };
            let address = |byte| {
                m.address_of(ResolvedDocAddress::Cell {
                    caret: caret.with_pos(BytePos(byte)),
                    affinity: openapp_text::Affinity::Downstream,
                })
            };
            let (Some(a), Some(f)) = (address(anchor), address(focus)) else {
                return;
            };
            s.edit.selection = DocSelection::new(f).with_anchor((a != f).then_some(a));
        });
        self.state.peek().edit.selection != before
    }
    pub(super) fn set_selection(&self, selection: DocSelection) {
        self.change(|_, s| {
            s.edit.selection = selection;
            s.edit.selected_atomic = None;
        });
        self.reconcile();
    }
    pub(super) fn restore(&self, state: DocEditState) {
        self.change(|_, s| {
            s.edit = state;
            s.grid_table = None;
        });
        self.reconcile();
    }
    pub(super) fn restore_grid_target(&self, table: BlockId) {
        self.change(|m, state| {
            if !matches!(state.edit.selection.caret, DocAddress::Cell { .. })
                && Self::table(m, table).is_some()
            {
                state.grid_table = Some(table);
            }
        });
    }
    pub(super) fn exit_cell(&self, keep_grid: bool) -> bool {
        let mut exited = false;
        self.change(|m, s| {
            let table = match s.edit.selection.caret {
                DocAddress::Cell { table, .. } => Some(table),
                _ => s.grid_table,
            };
            if table.is_none() {
                return;
            }
            let caret = Self::body_address(
                m,
                match m.resolve_address(s.edit.body_return) {
                    Some(ResolvedDocAddress::Document { caret, affinity }) => {
                        Placed::new(caret, affinity)
                    }
                    _ => Placed::down(m.clamp(DocCaret {
                        block: self.last_story_block.get(),
                        pos: BytePos(0),
                    })),
                },
            );
            s.edit.selection = DocSelection::new(caret);
            s.edit.body_return = caret;
            s.grid_table = if keep_grid {
                table.filter(|id| Self::table(m, *id).is_some())
            } else {
                None
            };
            exited = true;
        });
        exited
    }
    pub(super) fn reconcile(&self) {
        self.change(|m, s| {
            if let Some(resolved) = m.resolve_address(s.edit.selection.caret) {
                s.edit.selection.caret = m.address_of(resolved).expect("resolved address");
                if let ResolvedDocAddress::Cell { caret, .. } = resolved {
                    self.last_story_block.set(caret.block);
                }
                s.edit.selection.anchor = s
                    .edit
                    .selection
                    .anchor
                    .and_then(|a| m.resolve_address(a))
                    .and_then(|a| m.address_of(a));
            } else {
                // Missing regional content must pass through the input owner's
                // cancellation finisher before another story can become active.
                if matches!(s.edit.selection.caret, DocAddress::Region { .. }) {
                    return;
                }
                let hint = match s.edit.selection.caret {
                    DocAddress::Cell { table, .. } => {
                        Self::table(m, table).unwrap_or(self.last_story_block.get())
                    }
                    _ => self.last_story_block.get(),
                };
                let caret = Self::body_address(
                    m,
                    Placed::down(m.clamp(DocCaret {
                        block: hint,
                        pos: BytePos(0),
                    })),
                );
                s.edit.selection = DocSelection::new(caret);
                s.edit.body_return = caret;
                s.grid_table = None;
            }
            s.edit.selected_atomic = s
                .edit
                .selected_atomic
                .filter(|id| m.blocks().any(|b| b.id() == *id && b.is_atomic()));
            s.grid_table = s.grid_table.filter(|id| Self::table(m, *id).is_some());
        });
    }
    /// Another connection edited the document: keep the caret and selection on
    /// their own text, then repair what no longer resolves.
    pub(super) fn external_change(&self, moves: &openapp_text::DocMoves) {
        self.change(|m, s| {
            let order = |at| match at {
                DocAddress::Document { block, pos, .. } => {
                    m.blocks().position(|b| b.id() == block).map(|b| (b, pos))
                }
                _ => None,
            };
            let selection = s.edit.selection;
            let anchor = selection
                .anchor
                .map(|anchor| (anchor, order(anchor) < order(selection.caret)));
            let (caret, anchor) = moves.follow(m, selection.caret, anchor);
            s.edit.selection.caret = caret;
            s.edit.selection.anchor = anchor.filter(|anchor| *anchor != caret);
            s.edit.body_return = moves.follow(m, s.edit.body_return, None).0;
        });
        self.reconcile();
        self.exit_cell(false);
        self.set_selected(None);
    }
}
