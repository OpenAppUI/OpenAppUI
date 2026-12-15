//! A document adapter over the existing shared plaintext editor owner.
use crate::{EditHistory, GapBuffer, SharedTextModel, TextModel};
use openapp_model::{DocumentError, DocumentModel};
use openapp_signals::Signal;
use std::rc::Rc;

/// Plaintext save state over one shared native model/history. The immutable saved
/// string is a historical baseline, never a second editable buffer. Equality is
/// content-based, so undo (or an equivalent edit) back to saved text is clean.
/// Reading dirty is an O(text length) comparison that never copies the baseline:
/// the saved text is one shared `Arc<str>`. An editor binds [`Self::model`]
/// directly, and the document adds no observer between that model and its views.
#[derive(Clone)]
pub struct TextDocument {
    model: SharedTextModel<EditHistory<GapBuffer>>,
    saved: Signal<Option<std::sync::Arc<str>>>,
    owner: Rc<()>,
}
/// An exact immutable plaintext savepoint.
/// Captured by a [`TextDocument`]; acknowledging it after a save makes its text the baseline.
#[derive(Clone)]
pub struct TextSavepoint {
    owner: Rc<()>,
    text: std::sync::Arc<str>,
}
impl TextDocument {
    /// Retain the existing model; its current settled text is the initial baseline.
    pub fn new(model: SharedTextModel<EditHistory<GapBuffer>>) -> Result<Self, DocumentError> {
        {
            let m = model
                .try_document_borrow()
                .map_err(|_| DocumentError::Unsettled)?;
            if m.composition_range().is_some() || m.has_open_transaction() {
                return Err(DocumentError::Unsettled);
            }
        }
        let (owner, saved) = model.document_save_owner();
        Ok(Self {
            model,
            saved,
            owner,
        })
    }
    /// A new empty document over a fresh native model and history: what a
    /// "New document" command creates. Its empty text is the saved baseline.
    pub fn empty() -> Self {
        let model = SharedTextModel::new(EditHistory::new(GapBuffer::new()));
        let (owner, saved) = model.document_save_owner();
        Self {
            model,
            saved,
            owner,
        }
    }
    /// Shared authoritative native text, suitable for text_area_shared.
    pub fn model(&self) -> SharedTextModel<EditHistory<GapBuffer>> {
        self.model.clone()
    }
}
impl DocumentModel for TextDocument {
    type Snapshot = String;
    type Savepoint = TextSavepoint;
    fn is_dirty(&self) -> bool {
        let Ok(m) = self.model.try_document_borrow() else {
            return true;
        };
        m.composition_range().is_some()
            || self.saved.get().as_deref() != Some(m.full_text().as_ref())
    }
    fn mark_unsaved(&self) {
        self.saved.set(None);
    }
    fn capture(&self) -> Result<(TextSavepoint, String), DocumentError> {
        let m = self
            .model
            .try_document_borrow()
            .map_err(|_| DocumentError::Unsettled)?;
        if m.composition_range().is_some() || m.has_open_transaction() {
            return Err(DocumentError::Unsettled);
        }
        let text = m.full_text().into_owned();
        Ok((
            TextSavepoint {
                owner: self.owner.clone(),
                text: std::sync::Arc::from(text.as_str()),
            },
            text,
        ))
    }
    fn matches(&self, p: &TextSavepoint) -> bool {
        Rc::ptr_eq(&self.owner, &p.owner) && self.capture().is_ok_and(|(_, text)| *text == *p.text)
    }
    fn acknowledge(&self, p: &TextSavepoint) -> Result<(), DocumentError> {
        if !Rc::ptr_eq(&self.owner, &p.owner) {
            return Err(DocumentError::Stale);
        }
        self.saved.set_if_changed(Some(p.text.clone()));
        Ok(())
    }
}
