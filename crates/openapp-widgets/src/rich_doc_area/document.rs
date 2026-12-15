//! Document lifetime adapter retaining the editor's existing shared history.
use super::*;
use openapp_model::{DocumentError, DocumentModel};
use openapp_text::{DocHistoryCheckpoint, DocSourceToken, SharedRichDocModel};

/// Retains the SAME native history used by every editor of a shared rich document,
/// including when the last editor is unmounted. No second undo stack is created.
#[derive(Clone)]
pub struct RichDocument {
    model: SharedRichDocModel,
    history: Rc<RefCell<DocHistory>>,
    saved: openapp_signals::ReadSignal<Option<DocHistoryCheckpoint>>,
}
/// An exact native content checkpoint, independent of view selection/scroll.
/// Captured from the one native history a [`RichDocument`] retains; layout never makes it stale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RichDocumentSavepoint {
    source: DocSourceToken,
    checkpoint: DocHistoryCheckpoint,
}
impl RichDocument {
    /// Retain an existing shared model and its one native history.
    pub fn new(model: SharedRichDocModel) -> Result<Self, DocumentError> {
        drop(
            model
                .try_borrow_untracked()
                .map_err(|_| DocumentError::Unsettled)?,
        );
        let history = document_history(&model);
        if model.last_write_unrecorded() {
            history
                .try_borrow_mut()
                .map_err(|_| DocumentError::Unsettled)?
                .invalidate_external(model.revision());
        }
        let saved = history
            .try_borrow()
            .map_err(|_| DocumentError::Unsettled)?
            .document_saved_signal();
        let document = Self {
            model,
            history,
            saved,
        };
        document.point()?;
        Ok(document)
    }
    /// Shared model suitable for rich_doc_area_shared.
    pub fn model(&self) -> SharedRichDocModel {
        self.model.clone()
    }
    fn point(&self) -> Result<RichDocumentSavepoint, DocumentError> {
        drop(
            self.model
                .try_borrow_untracked()
                .map_err(|_| DocumentError::Unsettled)?,
        );
        let _ = self.model.revision_signal().get();
        if self.model.has_preview() || document_has_preedit(&self.model) {
            return Err(DocumentError::Unsettled);
        }
        if self.model.last_write_unrecorded() {
            self.history
                .try_borrow_mut()
                .map_err(|_| DocumentError::Unsettled)?
                .invalidate_external(self.model.revision());
        }
        let history = self
            .history
            .try_borrow()
            .map_err(|_| DocumentError::Unsettled)?;
        Ok(RichDocumentSavepoint {
            source: self.model.source_token(),
            checkpoint: history.checkpoint(),
        })
    }
}
impl DocumentModel for RichDocument {
    type Snapshot = RichDocModel;
    type Savepoint = RichDocumentSavepoint;
    fn is_dirty(&self) -> bool {
        self.point()
            .map_or(true, |p| Some(p.checkpoint) != self.saved.get())
    }
    fn mark_unsaved(&self) {
        // The history is mutably borrowed only inside one synchronous edit
        // step, which never calls out to the document's owner.
        if let Ok(history) = self.history.try_borrow() {
            history.set_document_saved(None);
        }
    }
    fn capture(&self) -> Result<(Self::Savepoint, RichDocModel), DocumentError> {
        let point = self.point()?;
        let snapshot = self
            .model
            .try_borrow_untracked()
            .map_err(|_| DocumentError::Unsettled)?
            .clone();
        Ok((point, snapshot))
    }
    fn matches(&self, p: &Self::Savepoint) -> bool {
        self.point().as_ref().is_ok_and(|point| point == p)
    }
    fn acknowledge(&self, p: &Self::Savepoint) -> Result<(), DocumentError> {
        if p.source != self.model.source_token() {
            return Err(DocumentError::Stale);
        }
        self.history
            .try_borrow()
            .map_err(|_| DocumentError::Unsettled)?
            .set_document_saved(Some(p.checkpoint.clone()));
        Ok(())
    }
}
