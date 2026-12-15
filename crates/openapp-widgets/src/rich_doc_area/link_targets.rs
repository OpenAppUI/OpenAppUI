//! Stored-link commands reuse the original story rewrite and property owner.
use super::*;
use openapp_text::{DocStyleError, DocTransactionError, DocTransactionOutcome, RunEdit};
/// Captured committed link bound to the existing shared storage connection.
/// Clone it for a dialog; cancel simply drops it without source/session edits.
#[derive(Clone)]
pub struct DocLinkEditTarget {
    source: openapp_text::SharedRichDocModel,
    target: openapp_text::DocLinkTarget,
}
impl DocLinkEditTarget {
    /// Original whole link and captured revision; pending-only links never appear.
    pub fn target(&self) -> &openapp_text::DocLinkTarget {
        &self.target
    }
}
impl RichDocAreaHandle {
    /// Capture a whole committed link at the current addressed caret. This is a
    /// read-only query even while modal focus is elsewhere. A borrowed source
    /// refuses; no temporary selection or synthetic reference is created.
    pub fn committed_link_target(&self) -> Option<DocLinkEditTarget> {
        let target = self
            .model
            .try_borrow_untracked()
            .ok()?
            .committed_link_at(self.session.edit_state().selection.caret)?;
        Some(DocLinkEditTarget {
            source: self.model.clone(),
            target,
        })
    }
    /// Replace/remove the captured whole link in one native Undo step, keeping
    /// selection and pending input intact. Stale/foreign/busy/denied targets
    /// refuse before publication. None authors an explicit neutral link override.
    pub fn edit_link_target(
        &self,
        target: &DocLinkEditTarget,
        destination: Option<String>,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        if !self.model.ptr_eq(&target.source) {
            return Err(DocTransactionError::Rejected(
                DocStyleError::InvalidSelection,
            ));
        }
        self.property_transaction(
            target.target.revision(),
            || DocStyleError::InputBusy,
            |draft| {
                let selection = target.target.selection();
                let point = selection.anchor.ok_or(DocStyleError::InvalidSelection)?;
                if draft.committed_link_at(point).as_ref() != Some(&target.target) {
                    return Err(DocStyleError::InvalidSelection);
                }
                if destination.as_deref() == Some(target.target.destination()) {
                    return Ok(false);
                }
                draft
                    .edit_runs(selection, RunEdit::Link(destination))
                    .ok_or(DocStyleError::InvalidSelection)
            },
        )
    }
}
