//! Native atomic editing batches; the shared owner is the revision authority.
use super::*;
use openapp_text::{DocEditState, DocTransactionError, DocTransactionOutcome, SharedRichDocEdit};

impl RichDocAreaHandle {
    /// Current addressed selection and body return, read from the one native
    /// session. This value is a snapshot, not another selection owner.
    pub fn edit_state(&self) -> DocEditState {
        self.session.edit_state()
    }

    /// Execute an atomic native batch from an explicit document revision.
    ///
    /// `f` edits a private draft and its resulting addressed session. Separate
    /// operations may address body and cells; each individual selection stays
    /// within its own story. A changed accepted batch is ONE Structural native
    /// Undo step, restoring content and session together. Failure, panic, stale
    /// revision and unchanged drafts preserve this editor's history and session.
    /// Read-only/disabled editors refuse before calling `f`.
    ///
    /// The callback must update its draft selection/body return when removing
    /// those addresses. Invalid, clamped and cross-story results are refused.
    /// A concurrent live-session change is preserved and refuses this batch.
    pub fn transaction<R, E>(
        &self,
        start_revision: u64,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>, &mut DocEditState) -> Result<R, E>,
    ) -> Result<DocTransactionOutcome<R>, DocTransactionError<E>> {
        self.transaction_impl(start_revision, false, None, f)
    }

    pub(super) fn transaction_impl<R, E>(
        &self,
        start_revision: u64,
        preserve_view: bool,
        grid_after: Option<Selection2D>,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>, &mut DocEditState) -> Result<R, E>,
    ) -> Result<DocTransactionOutcome<R>, DocTransactionError<E>> {
        self.transaction_finish(start_revision, preserve_view, grid_after, false, f)
    }

    // Only closed native structural commands use this finalizer. A moved native
    // selection transfers its one addressed pending slot; arbitrary app batches
    // keep the existing cancellation semantics.
    pub(super) fn transaction_moving_pending<R, E>(
        &self,
        start_revision: u64,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>, &mut DocEditState) -> Result<R, E>,
    ) -> Result<DocTransactionOutcome<R>, DocTransactionError<E>> {
        self.transaction_finish(start_revision, false, None, true, f)
    }
    fn transaction_finish<R, E>(
        &self,
        start_revision: u64,
        preserve_view: bool,
        grid_after: Option<Selection2D>,
        move_pending: bool,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>, &mut DocEditState) -> Result<R, E>,
    ) -> Result<DocTransactionOutcome<R>, DocTransactionError<E>> {
        use DocTransactionError::{
            Borrowed, EditDenied, InvalidEditState, Rejected, StaleRevision,
        };
        if !self.edit_gate.permits_edit() {
            return Err(EditDenied);
        }
        let session_checkpoint = self.session.checkpoint();
        let initial = self.session.edit_state();
        let mut pending = if move_pending {
            self.pending_format
                .try_borrow()
                .map_err(|_| Borrowed)?
                .clone()
        } else {
            None
        };
        if let Some((anchor, patch)) = pending.as_mut() {
            let model = self.model.try_borrow_untracked().map_err(|_| Borrowed)?;
            if let Some(style) = model
                .insertion_format(*anchor)
                .and_then(|sample| sample.preview_run_edits(&patch.ordered_edits()))
            {
                for edit in &mut patch.flags {
                    if let openapp_text::RunEdit::Toggle(format) = edit {
                        *edit = openapp_text::RunEdit::absolute_flag(
                            *format,
                            Self::flag_value(&style, *format),
                        );
                    }
                }
            }
        }
        let before = {
            let model = self.model.try_borrow_untracked().map_err(|_| Borrowed)?;
            if model.version() != start_revision {
                return Err(StaleRevision {
                    expected: start_revision,
                    actual: model.version(),
                });
            }
            DocHistory::capture_grid(
                &model,
                initial,
                if preserve_view {
                    self.grid_history()
                } else {
                    None
                },
            )
        };
        let unrecorded = super::last_write_unrecorded(&self.model);
        let mut state = initial;
        let result = self.model.transaction(start_revision, |draft| {
            let value = f(draft, &mut state).map_err(Rejected)?;
            if !self.edit_gate.permits_edit() {
                return Err(EditDenied);
            }
            if self.session.checkpoint() != session_checkpoint
                || !state.is_valid_in(draft)
                || (preserve_view && state != initial)
            {
                return Err(InvalidEditState);
            }
            Ok(value)
        });
        // The shared boundary wraps callback errors; retain the editor's typed
        // rejection rather than exposing a nested error vocabulary to callers.
        let outcome = match result {
            Err(Rejected(error)) => return Err(error),
            Err(StaleRevision { expected, actual }) => {
                return Err(StaleRevision { expected, actual })
            }
            Err(Borrowed) => return Err(Borrowed),
            Err(_) => unreachable!("shared transaction only rejects revision, borrow or callback"),
            Ok(outcome) => outcome,
        };
        if outcome.changed {
            if unrecorded {
                self.history.borrow_mut().clear();
            }
            self.history
                .borrow_mut()
                .record_capture(before, SnapshotSource::Structural);
            if preserve_view {
                self.session.restore_checkpoint(session_checkpoint);
                if let Some(grid) = grid_after {
                    self.cell_selection.set_if_changed(grid);
                }
            } else {
                self.preedit.cancel(&self.editor_repaint);
                self.session.restore(state);
                *self.pending_format.borrow_mut() = pending
                    .filter(|(at, _)| *at == initial.selection.caret)
                    .map(|(_, patch)| (state.selection.caret, patch));
                gestures::retire(&self.gesture);
                self.cell_selection.set_if_changed(Selection2D::default());
            }
            self.commit();
        }
        Ok(outcome)
    }
}

impl RichDocAreaHandle {
    pub(super) fn grid_history(&self) -> Option<openapp_text::DocGridSelection> {
        let selection = self.cell_selection.peek();
        if selection.rects().is_empty() {
            return None;
        }
        let table = self.session.editing_table()?;
        let model = self.model.borrow_untracked();
        Some(openapp_text::DocGridSelection::new(
            model.block(table).id(),
            selection,
        ))
    }
    // Only native style-bank and property-only table commands call this door.
    // It never accepts an application callback that could move text or sessions.
    pub(super) fn input_ready<E>(
        &self,
        busy: impl FnOnce() -> E,
    ) -> Result<(), DocTransactionError<E>> {
        if !self.edit_gate.permits_edit() {
            return Err(DocTransactionError::EditDenied);
        }
        if self.preedit.is_active()
            || !self
                .gesture
                .try_borrow()
                .is_ok_and(|gesture| gesture.is_none())
        {
            return Err(DocTransactionError::Rejected(busy()));
        }
        Ok(())
    }
    pub(super) fn property_transaction<R, E>(
        &self,
        start_revision: u64,
        busy: impl Fn() -> E,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>) -> Result<R, E>,
    ) -> Result<DocTransactionOutcome<R>, DocTransactionError<E>> {
        self.property_transaction_grid(start_revision, busy, None, f)
    }
    pub(super) fn property_transaction_grid<R, E>(
        &self,
        start_revision: u64,
        busy: impl Fn() -> E,
        grid_after: Option<Selection2D>,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>) -> Result<R, E>,
    ) -> Result<DocTransactionOutcome<R>, DocTransactionError<E>> {
        self.input_ready(&busy)?;
        let pending = self
            .pending_format
            .try_borrow()
            .map_err(|_| DocTransactionError::Borrowed)?
            .clone();
        let pending_before = if let Some((anchor, _)) = &pending {
            let model = self
                .model
                .try_borrow_untracked()
                .map_err(|_| DocTransactionError::Borrowed)?;
            model
                .run_format(openapp_text::DocSelection::new(*anchor))
                .and_then(|query| query.insertion_style().cloned())
        } else {
            None
        };
        self.transaction_impl(start_revision, true, grid_after, |draft, _state| {
            let value = f(draft)?;
            // Relative pending flips cannot silently change meaning when their
            // inherited definition changes. Refuse that draft without publishing.
            if let (Some((anchor, patch)), Some(before)) = (&pending, &pending_before) {
                let after = draft.run_format(openapp_text::DocSelection::new(*anchor))
                    .and_then(|query| query.insertion_style().cloned());
                if after.as_ref().is_none_or(|after| patch.flags.iter()
                    .any(|edit| matches!(edit,openapp_text::RunEdit::Toggle(format) if Self::flag_value(before,*format)!=Self::flag_value(after,*format)))) {
                    return Err(busy());
                }
            }
            Ok(value)
        })
    }
}
