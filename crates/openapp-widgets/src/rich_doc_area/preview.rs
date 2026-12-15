//! Native preview binds the existing shared token to this editor's one history/session.
use super::*;
mod queue;
use openapp_text::{
    DocEditState, DocHistorySnapshot, DocPreview, DocPreviewError, DocTransactionError,
    DocTransactionOutcome, SharedRichDocEdit,
};

#[derive(Clone)]
struct Checkpoint {
    session: session::State,
    pending: Option<(openapp_text::DocAddress, PendingStyle)>,
    cell: Selection2D,
    history: DocHistory,
}
impl Checkpoint {
    fn capture(handle: &RichDocAreaHandle) -> Self {
        Self {
            session: handle.session.checkpoint(),
            pending: handle.pending_format.borrow().clone(),
            cell: handle.cell_selection.peek(),
            history: handle.history.borrow().clone(),
        }
    }
}
fn control<E>(error: DocPreviewError) -> DocPreviewError<E> {
    error.map_rejected(|()| unreachable!("preview control does not reject an edit callback"))
}
fn guarded_edit<R, E>(
    handle: &RichDocAreaHandle,
    checkpoint: &session::State,
    state: &mut DocEditState,
    draft: &mut SharedRichDocEdit<'_>,
    f: impl FnOnce(&mut SharedRichDocEdit<'_>, &mut DocEditState) -> Result<R, E>,
) -> Result<R, DocPreviewError<E>> {
    let value =
        f(draft, state).map_err(|e| DocPreviewError::Edit(DocTransactionError::Rejected(e)))?;
    if !handle.edit_gate.permits_edit() {
        return Err(DocPreviewError::Edit(DocTransactionError::EditDenied));
    }
    if handle.preedit.is_active() || handle.gesture.borrow().is_some() {
        return Err(DocPreviewError::InputBusy);
    }
    if handle.session.checkpoint() != *checkpoint || !state.is_valid_in(draft) {
        return Err(DocPreviewError::Edit(DocTransactionError::InvalidEditState));
    }
    Ok(value)
}
fn flatten<R, E>(
    result: Result<DocTransactionOutcome<R>, DocPreviewError<DocPreviewError<E>>>,
) -> Result<DocTransactionOutcome<R>, DocPreviewError<E>> {
    match result {
        Err(DocPreviewError::Edit(DocTransactionError::Rejected(error))) => Err(error),
        Err(error) => {
            Err(error.map_rejected(|_| unreachable!("native preview callback rejection flattened")))
        }
        Ok(out) => Ok(out),
    }
}
fn context_guard(
    handle: &RichDocAreaHandle,
    current: Rc<RefCell<Checkpoint>>,
) -> Rc<dyn Fn() -> bool> {
    let (session, pending, history, gesture) = (
        Rc::downgrade(&handle.session),
        Rc::downgrade(&handle.pending_format),
        Rc::downgrade(&handle.history),
        Rc::downgrade(&handle.gesture),
    );
    let cell = handle.cell_selection.clone();
    let busy = handle.preedit.weak_is_active();
    Rc::new(move || {
        let (Some(session), Some(pending), Some(history), Some(gesture)) = (
            session.upgrade(),
            pending.upgrade(),
            history.upgrade(),
            gesture.upgrade(),
        ) else {
            return true;
        };
        let (Ok(pending), Ok(history), Ok(gesture)) = (
            pending.try_borrow_mut(),
            history.try_borrow_mut(),
            gesture.try_borrow(),
        ) else {
            return false;
        };
        let expected = current.borrow();
        !busy()
            && gesture.is_none()
            && session.checkpoint() == expected.session
            && *pending == expected.pending
            && cell.peek() == expected.cell
            && history.matches_checkpoint(&expected.history)
    })
}
/// Visible native preview using the editor's existing session and Undo history.
/// Single preview Accept and queue Accept All each create one Structural step;
/// individual queue verdicts commit accepted prefixes in original turn order.
///
/// Normal editing stays available. Stale Accept/Reject refuse and release the
/// lease; Drop preserves newer content/session/history, including an ordinary
/// edit based on visible preview formatting. Selection/history/pending/input
/// changes also prevent cancellation from restoring an obsolete editor state.
/// Explicit Accept/Reject permit caret navigation at the same content revision;
/// Reject retains it only when its stable addresses also resolve in the original
/// content. Ordinary typing keeps the preview as a separate native Undo step.
#[must_use = "retain until Accept or Reject; Drop requests native cancellation"]
pub struct RichDocPreview {
    preview: DocPreview,
    handle: RichDocAreaHandle,
    expected: Option<Rc<RefCell<Checkpoint>>>,
    before: Option<DocHistorySnapshot>,
    restoration: Option<Rc<RefCell<Checkpoint>>>,
    cancel_expected: Option<Rc<RefCell<Checkpoint>>>,
    reviews: Vec<queue::ReviewCheckpoint>,
}
impl RichDocAreaHandle {
    /// Start the document's sole visible preview. Settle IME/drag first.
    pub fn preview(&self, start_revision: u64) -> Result<RichDocPreview, DocPreviewError> {
        self.preview_mode(start_revision, false)
    }
    /// Start ordered immutable reviews using the SAME lease/session/history.
    pub fn review_queue(&self, start_revision: u64) -> Result<RichDocPreview, DocPreviewError> {
        self.preview_mode(start_revision, true)
    }
    fn preview_mode(
        &self,
        start_revision: u64,
        queued: bool,
    ) -> Result<RichDocPreview, DocPreviewError> {
        if !self.edit_gate.permits_edit() {
            return Err(DocPreviewError::Edit(DocTransactionError::EditDenied));
        }
        if self.preedit.is_active() || self.gesture.borrow().is_some() {
            return Err(DocPreviewError::InputBusy);
        }
        {
            let model = self
                .model
                .try_borrow_untracked()
                .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
            let state = self.session.edit_state();
            if !state.is_valid_in(&model) {
                return Err(DocPreviewError::Edit(DocTransactionError::InvalidEditState));
            }
        };
        let marker = self.history.borrow().checkpoint();
        let mut preview = self
            .model
            .preview_with_checkpoint(start_revision, queued, marker)?;
        if super::last_write_unrecorded(&self.model) {
            self.history.borrow_mut().clear();
        }
        self.history.borrow_mut().promote_preview(start_revision);
        let before = preview
            .original_capture(self.session.edit_state(), self.grid_history())
            .ok_or(DocPreviewError::Edit(DocTransactionError::InvalidEditState))?;
        let original = Checkpoint::capture(self);
        let restoration = Rc::new(RefCell::new(original.clone()));
        let expected = Rc::new(RefCell::new(original.clone()));
        let cancel_expected = Rc::new(RefCell::new(original.clone()));
        let valid = context_guard(self, expected.clone());
        let cancel_valid = context_guard(self, cancel_expected.clone());
        let cell = self.cell_selection.clone();
        let (session, pending, history) = (
            Rc::downgrade(&self.session),
            Rc::downgrade(&self.pending_format),
            Rc::downgrade(&self.history),
        );
        let (repaint, spell) = (
            Rc::downgrade(&self.editor_repaint),
            Rc::downgrade(&self.spell),
        );
        let caret_width = Rc::downgrade(&self.caret_width);
        let last_selection = Rc::downgrade(&self.last_selection_local);
        let caret_geometry = self.caret_content_geometry.clone();
        let restore = restoration.clone();
        openapp_text::__private::install_doc_preview_hooks(
            &mut preview,
            valid,
            Box::new(move || {
                let original = restore.borrow().clone();
                if let Some(session) = session.upgrade() {
                    session.restore_checkpoint(original.session);
                }
                if let Some(pending) = pending.upgrade()
                    && let Ok(mut pending) = pending.try_borrow_mut()
                {
                    *pending = original.pending;
                }
                if let Some(history) = history.upgrade()
                    && let Ok(mut history) = history.try_borrow_mut()
                {
                    *history = original.history;
                }
                cell.set_if_changed(original.cell);
                if let Some(width) = caret_width.upgrade() {
                    width.set(None);
                }
                if let Some(selection) = last_selection.upgrade() {
                    selection.set(None);
                }
                caret_geometry.set_if_changed(None);
                if let Some(spell) = spell.upgrade() {
                    spell.invalidate();
                }
                if let Some(repaint) = repaint.upgrade() {
                    crate::editor::caret::repaint(&repaint);
                }
            }),
        );
        openapp_text::__private::install_doc_preview_cancel_guard(&mut preview, cancel_valid);
        Ok(RichDocPreview {
            preview,
            handle: self.clone(),
            expected: Some(expected),
            before: Some(before),
            restoration: Some(restoration),
            cancel_expected: Some(cancel_expected),
            reviews: Vec::new(),
        })
    }
}
impl RichDocPreview {
    /// Historical committed-prefix export input. Reading never settles reviews
    /// or changes editor input/history; the host owns save and recovery policy.
    pub fn committed_view(&self) -> Result<openapp_text::DocCommittedView, DocPreviewError> {
        self.preview.committed_view()
    }
    /// Expected authoritative revision, updated only after this token publishes.
    pub fn expected_revision(&self) -> u64 {
        self.preview.expected_revision()
    }
    /// Whether the token has finished or been invalidated.
    pub fn is_closed(&self) -> bool {
        self.preview.is_closed()
    }
    fn tidy(&mut self) {
        if self.preview.is_closed() {
            self.expected.take();
            self.before.take();
            self.restoration.take();
            self.cancel_expected.take();
            self.reviews.clear();
        }
    }
    fn check(&mut self, edit: bool) -> Result<(), DocPreviewError> {
        let result = self.preview.check_revision().and_then(|()| {
            if self.handle.preedit.is_active() || self.handle.gesture.borrow().is_some() {
                return Err(DocPreviewError::InputBusy);
            }
            if edit && !self.handle.edit_gate.permits_edit() {
                return Err(DocPreviewError::Edit(DocTransactionError::EditDenied));
            }
            self.preview.validate()
        });
        self.tidy();
        result
    }
    // Explicit review can retain navigation while Update and ordinary Drop
    // continue to require their exact checkpoint. Revision validation comes
    // first, so newer content is never restored through this path.
    fn review(&mut self, accept: bool) -> Result<(), DocPreviewError> {
        self.review_at(accept, self.before.clone(), self.interval_source_key())
    }
    fn review_at(
        &mut self,
        accept: bool,
        before: Option<DocHistorySnapshot>,
        source: openapp_text::DocHistoryCheckpoint,
    ) -> Result<(), DocPreviewError> {
        let revision = self.preview.check_revision();
        self.tidy();
        revision?;
        if self.handle.preedit.is_active() || self.handle.gesture.borrow().is_some() {
            return Err(DocPreviewError::InputBusy);
        }
        if accept && !self.handle.edit_gate.permits_edit() {
            return Err(DocPreviewError::Edit(DocTransactionError::EditDenied));
        }
        let current = Checkpoint {
            session: self.handle.session.checkpoint(),
            pending: self
                .handle
                .pending_format
                .try_borrow()
                .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?
                .clone(),
            cell: self.handle.cell_selection.peek(),
            history: self
                .handle
                .history
                .try_borrow()
                .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?
                .clone(),
        };
        let expected = self.expected.as_ref().expect("live preview");
        let old = expected.borrow();
        let navigation = self
            .cancel_expected
            .as_ref()
            .expect("live cancellation checkpoint")
            .borrow();
        let navigated = current.session != navigation.session
            || !current.history.matches_checkpoint(&navigation.history);
        drop(navigation);
        let retain_input = navigated || current.pending != old.pending || current.cell != old.cell;
        let same_review = current.history.matches_navigation_checkpoint(&old.history);
        drop(old);
        let state = self.handle.session.edit_state();
        let valid = {
            let model = self
                .handle
                .model
                .try_borrow_untracked()
                .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
            state.is_valid_in(&model)
        };
        if !same_review
            || !valid
            || (navigated && !self.handle.session.has_text_target())
            || (!accept
                && retain_input
                && !before
                    .as_ref()
                    .expect("live preview capture")
                    .contains_edit_state(state))
        {
            return Err(DocPreviewError::Edit(DocTransactionError::InvalidEditState));
        }
        if !accept && retain_input {
            let mut pending = current.pending.clone();
            if let Some((anchor, patch)) = &mut pending {
                if *anchor != state.selection.caret {
                    return Err(DocPreviewError::Edit(DocTransactionError::InvalidEditState));
                }
                let source = {
                    let model = self
                        .handle
                        .model
                        .try_borrow_untracked()
                        .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
                    model.insertion_format(*anchor)
                };
                let target = before
                    .as_ref()
                    .expect("live preview capture")
                    .insertion_format(*anchor);
                let (Some(source), Some(target)) = (source, target) else {
                    return Err(DocPreviewError::Edit(DocTransactionError::InvalidEditState));
                };
                let desired = source
                    .preview_run_edits(&patch.ordered_edits())
                    .ok_or(DocPreviewError::Edit(DocTransactionError::InvalidEditState))?;
                let mut prefix = patch
                    .link
                    .clone()
                    .map(openapp_text::RunEdit::Link)
                    .into_iter()
                    .collect::<Vec<_>>();
                let mut flags = Vec::new();
                for edit in &patch.flags {
                    let current = target
                        .preview_run_edits(&prefix)
                        .ok_or(DocPreviewError::Edit(DocTransactionError::InvalidEditState))?;
                    let retain = match edit.flag() {
                        Some((format, None)) => {
                            RichDocAreaHandle::flag_value(&current, format)
                                != RichDocAreaHandle::flag_value(&desired, format)
                        }
                        Some((_, Some(_))) | None => true,
                    };
                    if retain {
                        prefix.push(edit.clone());
                        flags.push(edit.clone());
                    }
                }
                patch.flags = flags;
                if patch.is_empty() {
                    pending = None;
                }
            }
            let mut restore = self
                .restoration
                .as_ref()
                .expect("live preview restoration")
                .borrow_mut();
            restore.session = current.session;
            restore.pending = pending;
            restore.cell = current.cell.clone();
        }
        if !accept {
            let mut restore = self
                .restoration
                .as_ref()
                .expect("live restoration")
                .borrow_mut();
            restore.history = current.history.clone();
            restore.history.reject_review_source(
                &source,
                before
                    .as_ref()
                    .expect("live capture")
                    .source_checkpoint()
                    .expect("native source key"),
            );
            restore
                .history
                .retain_review_sources(&self.retained_sources_before(&source));
        }
        *expected.borrow_mut() = current;
        self.check(accept)
    }
    /// Update the visible native draft without adding a history step.
    pub fn update<R, E>(
        &mut self,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>, &mut DocEditState) -> Result<R, E>,
    ) -> Result<DocTransactionOutcome<R>, DocPreviewError<E>> {
        self.check(true).map_err(control)?;
        let mut state = self.handle.session.edit_state();
        let checkpoint = self.handle.session.checkpoint();
        let handle = &self.handle;
        let result = flatten(
            self.preview
                .update(|draft| guarded_edit(handle, &checkpoint, &mut state, draft, f)),
        );
        if let Ok(outcome) = &result
            && outcome.changed
        {
            self.publish_visible(state, outcome.revision);
        }
        self.tidy();
        result
    }
    /// Keep a current single preview or remaining queue interval as one step.
    pub fn accept(&mut self) -> Result<DocTransactionOutcome<()>, DocPreviewError> {
        self.accept_all()
            .map(|out| DocTransactionOutcome::new((), out.changed, out.revision))
    }
    /// Cancel the remaining interval, retaining committed prefix/user history.
    pub fn reject(&mut self) -> Result<DocTransactionOutcome<()>, DocPreviewError> {
        self.reject_all()
            .map(|out| DocTransactionOutcome::new((), out.changed, out.revision))
    }
}

impl Drop for RichDocPreview {
    fn drop(&mut self) {
        // The native token drops while this Handle still keeps its weak view
        // owners alive. If a model borrow defers cancellation, schedule the
        // ordinary live frame which can settle it after that borrow ends.
        if !self.preview.is_closed() {
            crate::editor::caret::repaint(&self.handle.editor_repaint);
        }
    }
}
