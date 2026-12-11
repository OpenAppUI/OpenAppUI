//! Selective review adapts the existing preview and its ONE native history.
use super::*;
use openapp_text::{DocReview, DocReviewAppend, DocReviewDecision, DocReviewId};
#[derive(Clone)]
struct ReviewView {
    session: session::State,
    pending: Option<(openapp_text::DocAddress, PendingStyle)>,
    cell: Selection2D,
}
impl ReviewView {
    fn capture(handle: &RichDocAreaHandle) -> Self {
        Self {
            session: handle.session.checkpoint(),
            pending: handle.pending_format.borrow().clone(),
            cell: handle.cell_selection.peek(),
        }
    }
    fn of(checkpoint: &Checkpoint) -> Self {
        Self {
            session: checkpoint.session,
            pending: checkpoint.pending.clone(),
            cell: checkpoint.cell.clone(),
        }
    }
    fn with_history(self, history: DocHistory) -> Checkpoint {
        Checkpoint {
            session: self.session,
            pending: self.pending,
            cell: self.cell,
            history,
        }
    }
}
#[derive(Clone)]
pub(super) struct ReviewCheckpoint {
    id: DocReviewId,
    before: DocHistorySnapshot,
    view: ReviewView,
}
impl RichDocPreview {
    pub(super) fn interval_source_key(&self) -> openapp_text::DocHistoryCheckpoint {
        self.reviews
            .first()
            .map(|turn| turn.id.checkpoint())
            .unwrap_or_else(|| self.preview.base_source_key())
    }
    pub(super) fn retained_sources_before(
        &self,
        source: &openapp_text::DocHistoryCheckpoint,
    ) -> Vec<openapp_text::DocHistoryCheckpoint> {
        self.reviews
            .iter()
            .take_while(|turn| turn.id.checkpoint() != *source)
            .map(|turn| turn.id.checkpoint())
            .collect()
    }
    /// Explicitly compose independent character formatting with the live native
    /// reviews. Ordinary editor commands retain their usual promotion policy.
    /// Whole-document/paragraph ranges and provably unchanged partial source
    /// ranges compose; inseparable replacements refuse with FormatConflict.
    /// Checkpoint translations let the host retain matching sidecar data.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a live preview without its expected checkpoint.
    pub fn format_characters(
        &mut self,
        edit: openapp_text::RunEdit,
    ) -> Result<
        DocTransactionOutcome<
            Vec<(
                openapp_text::DocHistoryCheckpoint,
                openapp_text::DocHistoryCheckpoint,
            )>,
        >,
        DocPreviewError,
    > {
        self.format_characters_in(edit, openapp_text::DocCharacterScope::TextOnly)
    }
    /// Retain native reviews while editing the explicitly chosen character scope.
    /// The same eligibility applies to insertion queries and all immutable source
    /// alternatives. Admission, one native history and checkpoint translations
    /// remain those of the existing text-only composition operation.
    ///
    /// # Panics
    ///
    /// Only on broken internal review invariants: a validated live preview
    /// lacks its prefix, expected/cancellation checkpoint, restoration state
    /// or retained session capture. Ordinary admission failures return errors.
    pub fn format_characters_in(
        &mut self,
        edit: openapp_text::RunEdit,
        scope: openapp_text::DocCharacterScope,
    ) -> Result<
        DocTransactionOutcome<
            Vec<(
                openapp_text::DocHistoryCheckpoint,
                openapp_text::DocHistoryCheckpoint,
            )>,
        >,
        DocPreviewError,
    > {
        self.review(true)?;
        let state = self.handle.session.edit_state();
        let collapsed = {
            let model = self
                .handle
                .model
                .try_borrow_untracked()
                .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
            model
                .run_format_in(state.selection, scope)
                .is_some_and(|query| query.insertion_style().is_some())
        };
        if collapsed {
            let out = self
                .handle
                .edit_characters_in(self.preview.expected_revision(), edit, scope)
                .map_err(|error| {
                    DocPreviewError::Edit(match error {
                        DocTransactionError::Borrowed => DocTransactionError::Borrowed,
                        DocTransactionError::EditDenied => DocTransactionError::EditDenied,
                        DocTransactionError::StaleRevision { expected, actual } => {
                            DocTransactionError::StaleRevision { expected, actual }
                        }
                        _ => DocTransactionError::InvalidEditState,
                    })
                })?;
            *self
                .expected
                .as_ref()
                .expect("live checkpoint")
                .borrow_mut() = Checkpoint::capture(&self.handle);
            return Ok(DocTransactionOutcome::new(
                Vec::new(),
                out.changed,
                out.revision,
            ));
        }
        let before = {
            let model = self
                .handle
                .model
                .try_borrow_untracked()
                .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
            self.handle
                .history
                .try_borrow()
                .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?
                .capture_for_review(&model, state, self.handle.grid_history())
        };
        let pending_interval = self.preview.has_changes();
        let sources = if pending_interval {
            let model = self
                .handle
                .model
                .try_borrow_untracked()
                .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
            let mut sources = vec![(
                self.preview.base_source_key(),
                self.before
                    .as_ref()
                    .expect("live prefix")
                    .for_review_format(&model, state)
                    .ok_or(DocPreviewError::FormatConflict)?,
            )];
            for turn in &self.reviews {
                sources.push((
                    turn.id.checkpoint(),
                    turn.before
                        .for_review_format(&model, state)
                        .ok_or(DocPreviewError::FormatConflict)?,
                ));
            }
            sources
        } else {
            Vec::new()
        };
        let out = self
            .preview
            .format_characters_in(state.selection, edit, scope)?;
        if out.changed {
            self.before = Some(
                self.preview
                    .refresh_capture(None, self.before.as_ref().expect("live prefix"))
                    .expect("formatting retains original session"),
            );
            for turn in &mut self.reviews {
                turn.before = self
                    .preview
                    .refresh_capture(Some(&turn.id), &turn.before)
                    .expect("formatting retains review session");
            }
            let mut history = self.handle.history.borrow_mut();
            if pending_interval {
                history.record_review_format(before, sources, self.preview.checkpoint());
                history.stage_review_preview_from(
                    self.before.as_ref().expect("live prefix").clone(),
                    out.revision,
                    self.preview.checkpoint(),
                    self.interval_source_key(),
                );
            } else {
                history.record_review_capture(before, self.preview.checkpoint());
            }
            let mut restore_history = history.clone();
            restore_history.reject_review_source(
                &self.interval_source_key(),
                self.before
                    .as_ref()
                    .expect("live prefix")
                    .source_checkpoint()
                    .expect("source key"),
            );
            restore_history.retain_review_sources(&[]);
            self.restoration
                .as_ref()
                .expect("live restoration")
                .borrow_mut()
                .history = restore_history;
            drop(history);
            self.handle.commit();
            let cancel = ReviewView::of(
                &self
                    .cancel_expected
                    .as_ref()
                    .expect("live cancellation")
                    .borrow(),
            );
            self.refresh_expected(Some(cancel));
        }
        Ok(out)
    }
    /// Live independent review verdicts in original order, without snapshots.
    pub fn reviews(&self) -> Vec<DocReview> {
        self.preview.reviews()
    }
    fn refresh_expected(&mut self, cancel_view: Option<ReviewView>) {
        if self.preview.is_closed() {
            return;
        }
        let current = Checkpoint::capture(&self.handle);
        *self
            .expected
            .as_ref()
            .expect("live review checkpoint")
            .borrow_mut() = current.clone();
        let cancel = match cancel_view {
            Some(view) => view.with_history(current.history),
            None => current,
        };
        *self
            .cancel_expected
            .as_ref()
            .expect("live cancellation checkpoint")
            .borrow_mut() = cancel;
    }
    pub(super) fn publish_visible(&mut self, state: DocEditState, revision: u64) {
        self.handle.session.restore(state);
        self.handle.pending_format.borrow_mut().take();
        self.handle
            .cell_selection
            .set_if_changed(Selection2D::default());
        self.handle.history.borrow_mut().stage_review_preview_from(
            self.before.as_ref().expect("live review capture").clone(),
            revision,
            self.preview.checkpoint(),
            self.interval_source_key(),
        );
        self.handle.commit();
        self.refresh_expected(None);
    }
    /// Append an atomic immutable review turn. Empty/failed turns publish no ID
    /// or history; native input/revision/selection guards match single preview.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a changed turn without its review id or its validated before view.
    pub fn append_review<R, E>(
        &mut self,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>, &mut DocEditState) -> Result<R, E>,
    ) -> Result<DocTransactionOutcome<DocReviewAppend<R>>, DocPreviewError<E>> {
        self.check(true).map_err(control)?;
        let before_state = self.handle.session.edit_state();
        let before_grid = self.handle.grid_history();
        let view = ReviewView::capture(&self.handle);
        let mut state = before_state;
        let checkpoint = self.handle.session.checkpoint();
        let handle = &self.handle;
        let result = flatten(
            self.preview
                .append_review(|draft| guarded_edit(handle, &checkpoint, &mut state, draft, f)),
        );
        if let Ok(out) = &result
            && out.changed
        {
            let id = out
                .value
                .id
                .as_ref()
                .expect("changed native review ID")
                .clone();
            let before = self
                .preview
                .review_capture(&id, before_state, before_grid)
                .expect("validated native before view");
            self.reviews.push(ReviewCheckpoint { id, before, view });
            self.publish_visible(state, out.revision);
        }
        self.tidy();
        result
    }
    /// Accept one independent verdict. Accepted later turns remain dependent;
    /// only a contiguous accepted prefix enters ordinary native history.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a live preview without its cancellation or prefix-restoration state.
    pub fn accept_review(
        &mut self,
        id: &DocReviewId,
    ) -> Result<DocTransactionOutcome<DocReviewDecision>, DocPreviewError> {
        self.review(true)?;
        let cancel = ReviewView::of(
            &self
                .cancel_expected
                .as_ref()
                .expect("live cancellation")
                .borrow(),
        );
        let result = self.preview.accept_review(id);
        if let Ok(out) = &result {
            if !out.value.committed.is_empty() {
                let mut history = self.handle.history.borrow_mut();
                history.clear_preview(out.revision);
                for id in &out.value.committed {
                    let index = self
                        .reviews
                        .iter()
                        .position(|turn| &turn.id == id)
                        .expect("native committed review checkpoint");
                    let turn = self.reviews.remove(index);
                    history.commit_review_interval(turn.before, id.checkpoint(), &id.checkpoint());
                }
                let retained: Vec<_> = self
                    .reviews
                    .iter()
                    .map(|turn| turn.id.checkpoint())
                    .collect();
                history.retain_review_sources(&retained);
                if let Some(next) = self.reviews.first() {
                    self.before = Some(next.before.clone());
                    let mut restore_history = history.clone();
                    restore_history.reject_review_source(
                        &next.id.checkpoint(),
                        next.before.source_checkpoint().expect("source key"),
                    );
                    restore_history.retain_review_sources(&[]);
                    *self
                        .restoration
                        .as_ref()
                        .expect("live prefix restoration")
                        .borrow_mut() = next.view.clone().with_history(restore_history);
                    history.stage_review_preview_from(
                        next.before.clone(),
                        out.revision,
                        out.value.checkpoint.clone(),
                        next.id.checkpoint(),
                    );
                }
            }
            self.refresh_expected(Some(cancel));
        }
        self.tidy();
        result
    }
    /// Reject a checkpoint and every newer dependency, including independently
    /// accepted descendants. No rejected content is left in native Undo/Redo.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a live preview without its cancellation or prefix-restoration state.
    pub fn reject_review(
        &mut self,
        id: &DocReviewId,
    ) -> Result<DocTransactionOutcome<DocReviewDecision>, DocPreviewError> {
        // Revision/control validation comes before identity lookup; stale review
        // cannot overwrite newer ordinary content or sidecar checkpoints.
        let revision = self.preview.check_revision();
        self.tidy();
        revision?;
        if !self.preview.is_queue() {
            return Err(DocPreviewError::WrongMode);
        }
        let index = self
            .reviews
            .iter()
            .position(|turn| &turn.id == id)
            .ok_or(DocPreviewError::UnknownReview)?;
        let turn = self.reviews[index].clone();
        let restoration = self
            .restoration
            .as_ref()
            .expect("live prefix restoration")
            .clone();
        let base = restoration.borrow().clone();
        *restoration.borrow_mut() = turn.view.clone().with_history(base.history.clone());
        let result = self
            .review_at(false, Some(turn.before.clone()), turn.id.checkpoint())
            .and_then(|()| self.preview.reject_review(id));
        let mut base = base;
        if result.is_ok() {
            base.history = self.handle.history.borrow().clone();
            base.history.reject_review_source(
                &self.interval_source_key(),
                self.before
                    .as_ref()
                    .expect("live prefix")
                    .source_checkpoint()
                    .expect("source key"),
            );
            base.history.retain_review_sources(&[]);
        }
        *restoration.borrow_mut() = base;
        if let Ok(out) = &result {
            self.reviews.truncate(index);
            if !self.preview.is_closed() {
                self.handle.history.borrow_mut().stage_review_preview_from(
                    self.before
                        .as_ref()
                        .expect("live prefix before capture")
                        .clone(),
                    out.revision,
                    out.value.checkpoint.clone(),
                    self.interval_source_key(),
                );
            }
            self.handle.commit();
            self.refresh_expected(Some(turn.view));
        }
        self.tidy();
        result
    }
    /// Accept all remaining reviews as ONE native interval, preserving each
    /// previously committed prefix and pre-existing user history step.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a live preview without its open review interval.
    pub fn accept_all(
        &mut self,
    ) -> Result<DocTransactionOutcome<DocReviewDecision>, DocPreviewError> {
        self.review(true)?;
        let source = self.interval_source_key();
        let result = self.preview.accept_all();
        if let Ok(out) = &result
            && out.changed
        {
            self.handle.history.borrow_mut().commit_review_interval(
                self.before.take().expect("live review interval"),
                out.value.checkpoint.clone(),
                &source,
            );
        }
        if result.is_ok() {
            self.handle.history.borrow_mut().retain_review_sources(&[]);
        }
        self.tidy();
        result
    }
    /// Reject the remaining interval back to its committed prefix. A temporary
    /// Borrowed refusal stays retryable; stale revision never restores content.
    pub fn reject_all(
        &mut self,
    ) -> Result<DocTransactionOutcome<DocReviewDecision>, DocPreviewError> {
        let restoration = self
            .restoration
            .as_ref()
            .ok_or(DocPreviewError::Closed)?
            .clone();
        let old = restoration.borrow().clone();
        let result = self.review(false).and_then(|()| self.preview.reject_all());
        if result.is_err() {
            *restoration.borrow_mut() = old;
        }
        if let Ok(out) = &result
            && out.changed
        {
            self.handle.commit();
        }
        self.tidy();
        result
    }
}
