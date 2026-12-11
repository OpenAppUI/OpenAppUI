//! The live pointer gesture owns its transient inputs and lazy undo checkpoint.
use super::*;

pub(super) enum DocGesture {
    Selection(crate::editor::selection::SelectionModel<DocCaret>, u64),
    CellText(crate::editor::selection::SelectionModel<usize>, u64),
    RegionText(
        crate::editor::selection::SelectionModel<usize>,
        openapp_text::RegionId,
        openapp_text::RegionOccurrenceHint,
        u64,
    ),
    Resize(ResizeDrag, DragUndoBracket),
    TableEdge(TableEdgeDrag, DragUndoBracket),
    TableMove(Box<TableMoveDrag>, DragUndoBracket),
    Chrome(Rc<ChromeGesture>, CursorIcon),
}

// This lease is part of the existing gesture, not a second pointer registry.
// Keeping it in the slot during step makes closed commands see InputBusy;
// reentrant cancellation cannot resurrect a temporarily removed gesture.
#[must_use = "retain the gesture until release; dropping it cancels the chrome operation"]
pub(super) struct ChromeGesture {
    layer: Rc<dyn DocChromeLayer>,
    live: Cell<bool>,
}
impl ChromeGesture {
    pub(super) fn new(layer: Rc<dyn DocChromeLayer>) -> Rc<Self> {
        Rc::new(Self {
            layer,
            live: Cell::new(true),
        })
    }
    pub(super) fn cancel(&self) {
        if self.live.replace(false) {
            self.layer.cancel();
        }
    }
    fn finish(&self, pos: Point<Local>) {
        if self.live.replace(false) {
            self.layer.finish(pos);
        }
    }
}
impl Drop for ChromeGesture {
    fn drop(&mut self) {
        self.cancel();
    }
}
/// Release the slot borrow before calling foreign chrome code.
pub(super) struct ChromeRetirement(pub(super) std::rc::Weak<RefCell<Option<DocGesture>>>);
impl crate::editor::EditRetirement for ChromeRetirement {
    fn retire(&self) {
        if let Some(slot) = self.0.upgrade() {
            let chrome = matches!(slot.borrow().as_ref(), Some(DocGesture::Chrome(..)));
            if chrome {
                retire(&slot);
            }
        }
    }
}
pub(super) fn retire(slot: &RefCell<Option<DocGesture>>) {
    let old = { slot.borrow_mut().take() };
    if let Some(DocGesture::Chrome(chrome, _)) = &old {
        chrome.cancel();
    }
    drop(old);
}
pub(super) fn replace(slot: &RefCell<Option<DocGesture>>, next: DocGesture) {
    retire(slot);
    let vacant = slot.borrow().is_none();
    if vacant {
        *slot.borrow_mut() = Some(next);
    } else {
        drop(next);
    }
}

/// Capture once, record only after the first actual model change. Both resize
/// variants use the same bracket; cancellation never adds a release edit.
pub(super) struct DragUndoBracket {
    before: Option<Box<openapp_text::DocHistorySnapshot>>,
    version: u64,
    history_before: DocHistory,
}
impl DragUndoBracket {
    pub(super) fn capture(area: &RichDocArea) -> Self {
        let state = area.session.edit_state();
        let model = area.model.borrow_untracked();
        Self {
            before: Some(Box::new(DocHistory::capture(&model, state))),
            version: model.version(),
            history_before: area.history.borrow().clone(),
        }
    }
    fn capture_grid(area: &RichDocArea) -> Self {
        let mut bracket = Self::capture(area);
        bracket.before = Some(Box::new(DocHistory::capture_grid(
            &area.model.borrow_untracked(),
            area.session.edit_state(),
            area.handle().grid_history(),
        )));
        bracket
    }
    fn current(&self, area: &RichDocArea) -> bool {
        self.version == area.model.borrow_untracked().version()
    }
    fn observe(&mut self, area: &RichDocArea) {
        let version = area.model.borrow_untracked().version();
        if version != self.version {
            if let Some(before) = self.before.take() {
                area.history
                    .borrow_mut()
                    .record_capture(*before, SnapshotSource::Structural);
            }
            self.version = version;
        }
    }
}
impl DocGesture {
    fn admits_cell_edit(&self) -> bool {
        matches!(
            self,
            Self::CellText(..) | Self::TableEdge(..) | Self::TableMove(..) | Self::Chrome(..)
        )
    }
    /// The cursor a drag holds until release: the I-beam for the three TEXT
    /// drags (like the editors' `SelectionModel::start_drag`),
    /// the resize / chrome cursor for the others.
    fn cursor(&self) -> CursorIcon {
        match self {
            Self::Selection(..) | Self::CellText(..) | Self::RegionText(..) => CursorIcon::IBeam,
            Self::Resize(drag, _) => drag.corner.cursor(),
            Self::TableEdge(drag, _) => match drag.edge {
                DocTableEdge::Col { .. } | DocTableEdge::ColOuterLeading => CursorIcon::EwResize,
                DocTableEdge::Row { .. } | DocTableEdge::RowOuterTop => CursorIcon::NsResize,
            },
            Self::TableMove(drag, _) => drag.cursor,
            Self::Chrome(_, cursor) => *cursor,
        }
    }
}
impl RichDocArea {
    /// Cell adapters supply only transient native-byte granularity/origin.
    /// The session remains the sole owner of its anchor and active position.
    pub(super) fn arm_cell_text_gesture(
        &self,
        selection: crate::editor::selection::SelectionModel<usize>,
    ) {
        let version = self.model.borrow_untracked().version();
        replace(&self.gesture, DocGesture::CellText(selection, version));
    }

    /// Every admitted press takes the runtime hold, including text and app
    /// chrome, holding the gesture's cursor until release: the I-beam for a
    /// text drag, the resize / chrome cursor otherwise.
    pub(super) fn hold_pointer_gesture(&self, ctx: &mut EventCtx<'_>) {
        if let Some(gesture) = self.gesture.borrow().as_ref() {
            ctx.hold_cursor_until_release(gesture.cursor());
        }
    }

    /// One move/release route, with the cell-edit admission proof kept explicit.
    pub(super) fn pointer_gesture_event(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
    ) -> Option<EventResult> {
        let (pos, finish) = match event {
            UiEvent::MouseMove { pos, .. } => (*pos, false),
            UiEvent::MouseUp {
                pos,
                button: MouseButton::Left,
                ..
            } => (*pos, true),
            _ => return None,
        };
        let chrome = {
            let slot = self.gesture.borrow();
            match slot.as_ref() {
                Some(DocGesture::Chrome(chrome, _)) => Some(Rc::clone(chrome)),
                _ => None,
            }
        };
        if let Some(chrome) = chrome {
            if self.layout_bounds.get().is_none() || !self.edit_gate.permits_edit() {
                retire(&self.gesture);
            } else {
                let local = self.layout_bounds.to_local(pos);
                if finish {
                    let old = { self.gesture.borrow_mut().take() };
                    chrome.finish(local);
                    drop(old);
                } else if chrome.live.get() {
                    chrome.layer.step(local);
                }
            }
            return Some(EventResult::Handled);
        }
        let mut gesture = self.gesture.borrow_mut().take()?;
        if self.cell_edit_active() && !gesture.admits_cell_edit() {
            return Some(EventResult::Ignored);
        }
        let mut keep = !finish;
        match &mut gesture {
            DocGesture::Selection(selection, version) => {
                // Undo or an external edit invalidates the press's byte anchors.
                if *version != self.model.borrow_untracked().version() {
                    keep = false;
                } else {
                    self.extend_pointer_selection(selection, pos);
                    if finish && self.session.body_anchor() == Some(self.session.body_caret().at) {
                        self.session.set_body_anchor(None);
                    }
                }
            }
            DocGesture::CellText(selection, version) => {
                if *version != self.model.borrow_untracked().version()
                    || !self.extend_cell_pointer_selection(selection, pos)
                {
                    keep = false;
                }
            }
            DocGesture::RegionText(selection, source, hint, version) => {
                if *version != self.model.revision()
                    || !self.extend_region_pointer_selection(selection, *source, *hint, pos)
                {
                    keep = false;
                }
            }
            DocGesture::Resize(drag, undo) => {
                if !undo.current(self) {
                    keep = false;
                } else if !finish {
                    self.apply_resize_step(ctx, *drag, pos);
                    undo.observe(self);
                }
            }
            DocGesture::TableEdge(drag, undo) => {
                if !undo.current(self) {
                    keep = false;
                } else if !finish {
                    self.apply_table_edge_drag_step(drag, pos);
                    undo.observe(self);
                }
            }
            DocGesture::TableMove(drag, undo) => {
                if !undo.current(self) || !self.edit_gate.permits_edit() {
                    keep = false;
                } else if !finish {
                    if let Some(bounds) = self.layout_bounds.get()
                        && let Some(delta) = drag.frame.delta(&self.view_tx(bounds), pos)
                    {
                        let offset =
                            (drag.offset + if drag.rtl { -delta.x } else { delta.x }).max(0.0);
                        let accepted = self.model.borrow_mut().set_table_offset(drag.table, offset);
                        if accepted {
                            undo.observe(self);
                            self.handle().commit();
                        }
                    } else {
                        keep = false;
                    }
                }
            }
            DocGesture::Chrome(..) => {
                unreachable!("chrome retains its lease in the slot during dispatch")
            }
        }
        if keep {
            replace(&self.gesture, gesture);
        }
        Some(EventResult::Handled)
    }
}

pub(super) struct TableMoveDrag {
    cursor: CursorIcon,
    table: BlockId,
    offset: f32,
    rtl: bool,
    frame: super::editing::TableEdgeFrame,
    pending: Option<(openapp_text::DocAddress, PendingStyle)>,
    session: session::State,
}
impl RichDocArea {
    pub(super) fn arm_table_move(
        &self,
        table: BlockId,
        request: &DocDragRequest,
        source_version: u64,
        revision: u64,
        cursor: CursorIcon,
    ) -> bool {
        if !self.edit_gate.permits_edit()
            || self.preedit.is_active()
            || self.gesture.borrow().is_some()
        {
            return false;
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return false;
        };
        let Ok(model) = self.model.try_borrow_untracked() else {
            return false;
        };
        let Some(source) = model
            .blocks()
            .find(|b| b.id() == table)
            .and_then(openapp_text::DocBlock::as_table)
        else {
            return false;
        };
        if source.version() != source_version || model.version() != revision {
            return false;
        }
        let offset = source.geometry_source().x_offset;
        drop(model);
        let pos = Point::new(
            bounds.origin.x + request.target.pos.x,
            bounds.origin.y + request.target.pos.y,
        );
        let frame = super::editing::TableEdgeFrame::capture(&self.view_tx(bounds), pos);
        let rtl = self.index.borrow().window_direction() == openapp_geo::LayoutDirection::Rtl;
        let pending = self.pending_format.borrow().clone();
        let session = self.session.checkpoint();
        let undo = DragUndoBracket::capture_grid(self);
        replace(
            &self.gesture,
            DocGesture::TableMove(
                Box::new(TableMoveDrag {
                    cursor,
                    table,
                    offset,
                    rtl,
                    frame,
                    pending,
                    session,
                }),
                undo,
            ),
        );
        true
    }
    pub(super) fn cancel_table_move(&self) -> bool {
        let gesture = self.gesture.borrow_mut().take();
        match gesture {
            Some(DocGesture::TableMove(drag, undo)) => {
                if undo.current(self) && undo.before.is_none() {
                    let _ = self.handle().undo();
                    *self.history.borrow_mut() = undo.history_before;
                    self.session.restore_checkpoint(drag.session);
                    *self.pending_format.borrow_mut() = drag.pending;
                }
                true
            }
            other => {
                *self.gesture.borrow_mut() = other;
                false
            }
        }
    }
}
