//! Formatting composes existing immutable review sources, never callbacks.
use super::*;
impl DocPreview {
    /// Apply an explicit character command while retaining native reviews.
    /// The same absolute edit is projected into the visible source and existing
    /// immutable before/prefix models. Inseparable ranges refuse unchanged.
    /// Returned pairs translate old sidecar checkpoints to formatted checkpoints;
    /// persistence and review/typing policy remain application decisions.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a live preview without its validated review source.
    pub fn format_characters(
        &mut self,
        selection: crate::DocSelection,
        edit: crate::RunEdit,
    ) -> Result<
        DocTransactionOutcome<Vec<(DocHistoryCheckpoint, DocHistoryCheckpoint)>>,
        DocPreviewError,
    > {
        self.format_characters_in(selection, edit, crate::DocCharacterScope::TextOnly)
    }
    /// Compose character formatting with explicit ordinary-object eligibility.
    /// One absolute edit and scope apply to the visible source, committed prefix
    /// and every retained review source through the existing projection proof.
    /// Object identities/payloads and native review/history ownership stay intact.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a validated live preview lacks
    /// its original review source or a translated retained checkpoint.
    pub fn format_characters_in(
        &mut self,
        selection: crate::DocSelection,
        edit: crate::RunEdit,
        scope: crate::DocCharacterScope,
    ) -> Result<
        DocTransactionOutcome<Vec<(DocHistoryCheckpoint, DocHistoryCheckpoint)>>,
        DocPreviewError,
    > {
        self.validate()?;
        let visible = self
            .model
            .inner
            .model
            .try_borrow()
            .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
        let query = visible
            .run_format_in(selection, scope)
            .ok_or(DocPreviewError::FormatConflict)?;
        if query.insertion_style().is_some() {
            return Err(DocPreviewError::FormatConflict);
        }
        let edit = visible
            .review_run_edit_in(selection, edit, scope)
            .ok_or(DocPreviewError::FormatConflict)?;
        let mut projected = std::collections::HashMap::new();
        let mut project = |source: &Rc<RichDocModel>| -> Result<Rc<RichDocModel>, DocPreviewError> {
            let identity = Rc::as_ptr(source);
            if let Some(model) = projected.get(&identity) {
                return Ok(Rc::clone(model));
            }
            let range = visible
                .project_review_range(source, selection)
                .ok_or(DocPreviewError::FormatConflict)?;
            let mut draft = (**source).clone();
            let changed = draft
                .edit_runs_in(range, edit.clone(), scope)
                .ok_or(DocPreviewError::FormatConflict)?;
            let model = if changed {
                Rc::new(draft)
            } else {
                source.clone()
            };
            projected.insert(identity, model.clone());
            Ok(model)
        };
        let original = project(self.original.as_ref().expect("validated review source"))?;
        let before: Vec<_> = self
            .reviews
            .iter()
            .map(|turn| project(&turn.before))
            .collect::<Result<_, _>>()?;
        drop(visible);
        let mut writer = self
            .model
            .inner
            .model
            .try_borrow_mut()
            .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
        // No host callback occurs during planning, nevertheless recheck the
        // authoritative source at the publication boundary.
        if writer.version() != self.expected {
            return Err(DocPreviewError::Edit(DocTransactionError::StaleRevision {
                expected: self.expected,
                actual: writer.version(),
            }));
        }
        let changed = writer
            .edit_runs_in(selection, edit, scope)
            .ok_or(DocPreviewError::FormatConflict)?;
        self.expected = writer.version();
        drop(writer);
        let mut keys = Vec::new();
        let mut updated = std::collections::HashMap::new();
        let mut key = |old: &DocHistoryCheckpoint| -> DocHistoryCheckpoint {
            updated
                .entry(old.clone())
                .or_insert_with(|| {
                    let new = DocHistoryCheckpoint::new();
                    keys.push((old.clone(), new.clone()));
                    new
                })
                .clone()
        };
        let prefix_changed = !Rc::ptr_eq(self.original.as_ref().expect("live source"), &original);
        let any = changed
            || prefix_changed
            || self
                .reviews
                .iter()
                .zip(&before)
                .any(|(turn, new)| !Rc::ptr_eq(&turn.before, new));
        if any {
            self.base_checkpoint = key(&self.base_checkpoint);
            self.checkpoint = key(&self.checkpoint);
            self.original = Some(original);
            for (turn, before) in self.reviews.iter_mut().zip(before) {
                turn.before = before;
                turn.before_checkpoint = key(&turn.before_checkpoint);
            }
            // `changed` describes the entire review interval: a redundant visible
            // set can still author an original source hidden by a pending turn.
        }
        if changed {
            self.model.publish();
        }
        Ok(DocTransactionOutcome {
            value: keys,
            changed: any,
            revision: self.expected,
        })
    }
    /// Native history bridge: stable identity of the committed source interval.
    #[doc(hidden)]
    pub fn base_source_key(&self) -> DocHistoryCheckpoint {
        self.base_source.clone()
    }
    /// Rebind a native history/view capture to the SAME updated immutable source.
    #[doc(hidden)]
    pub fn refresh_capture(
        &self,
        id: Option<&DocReviewId>,
        snapshot: &DocHistorySnapshot,
    ) -> Option<DocHistorySnapshot> {
        let (model, key) = if let Some(id) = id {
            let turn = self.reviews.iter().find(|turn| &turn.id == id)?;
            (&turn.before, &turn.before_checkpoint)
        } else {
            (self.original.as_ref()?, &self.base_checkpoint)
        };
        snapshot.rebind(model.clone(), key.clone())
    }
}
