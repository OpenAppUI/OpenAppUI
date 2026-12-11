//! Native formatting and paste commands share the existing atomic transaction.
use super::*;
use openapp_text::{
    DocFormat, DocFormatError, DocFormatScope, DocPaste, DocTransactionError, DocTransactionOutcome,
};
impl RichDocAreaHandle {
    fn format_input_ready(&self) -> Result<(), DocTransactionError<DocFormatError>> {
        if self.preedit.is_active()
            || !self
                .gesture
                .try_borrow()
                .is_ok_and(|gesture| gesture.is_none())
        {
            Err(DocTransactionError::Rejected(DocFormatError::InputBusy))
        } else if !self.session.has_text_target() {
            Err(DocTransactionError::Rejected(
                DocFormatError::InvalidSelection,
            ))
        } else {
            Ok(())
        }
    }
    /// Copy stored formatting to the current addressed body/cell selection.
    /// Uses one revision-checked transaction and one native Undo step. A
    /// collapsed character-only command is a no-op, not pending typing policy.
    /// Whole CELL-grid/atomic selections refuse rather than editing parked text.
    pub fn apply_format(
        &self,
        start_revision: u64,
        sample: &DocFormat,
        scope: DocFormatScope,
    ) -> Result<DocTransactionOutcome<()>, DocTransactionError<DocFormatError>> {
        self.format_input_ready()?;
        self.transaction(start_revision, |draft, state| {
            draft
                .apply_format(state.selection, sample, scope)
                .ok_or(DocFormatError::InvalidSelection)?;
            Ok(())
        })
    }
    /// Replace the current selection with an explicitly chosen paste policy.
    /// Receiving paragraph properties follow ordinary native paste; callers
    /// supply plain text and object descriptions for the Plain policy. Live
    /// composition/drag refuses without cancelling it. A changed paste records
    /// one native Undo step and restores the same story/session on Undo/Redo.
    pub fn paste_special(
        &self,
        start_revision: u64,
        paste: DocPaste<'_>,
    ) -> Result<DocTransactionOutcome<()>, DocTransactionError<DocFormatError>> {
        self.format_input_ready()?;
        self.transaction(start_revision, |draft, state| {
            state.selection = draft
                .paste_special(state.selection, paste)
                .ok_or(DocFormatError::InvalidSelection)?;
            if matches!(
                state.selection.caret,
                openapp_text::DocAddress::Document { .. }
            ) {
                state.body_return = state.selection.caret;
            }
            Ok(())
        })
    }
}

impl RichDocAreaHandle {
    /// Bind the current addressed characters in one revision-checked native transaction.
    /// Composition/drag and whole-grid/atomic selections refuse without interruption.
    pub fn bind_character_style(
        &self,
        start_revision: u64,
        id: Option<&openapp_text::CharacterStyleId>,
    ) -> Result<DocTransactionOutcome<()>, DocTransactionError<openapp_text::DocStyleError>> {
        self.character_input_ready()?;
        self.transaction(start_revision, |draft, state| {
            draft.bind_character_style(state.selection, id)?;
            Ok(())
        })
    }
    /// Clear direct attributes in one transaction, retaining the named binding.
    pub fn clear_character_direct(
        &self,
        start_revision: u64,
    ) -> Result<DocTransactionOutcome<()>, DocTransactionError<openapp_text::DocStyleError>> {
        self.character_input_ready()?;
        self.transaction(start_revision, |draft, state| {
            draft.clear_character_direct(state.selection)?;
            Ok(())
        })
    }
    fn character_input_ready(
        &self,
    ) -> Result<(), DocTransactionError<openapp_text::DocStyleError>> {
        self.format_input_ready().map_err(|error| match error {
            DocTransactionError::Rejected(DocFormatError::InputBusy) => {
                DocTransactionError::Rejected(openapp_text::DocStyleError::InputBusy)
            }
            DocTransactionError::Rejected(DocFormatError::InvalidSelection) => {
                DocTransactionError::Rejected(openapp_text::DocStyleError::InvalidSelection)
            }
            _ => unreachable!("format_input_ready only returns typed input refusals"),
        })
    }
}

impl RichDocAreaHandle {
    /// Bind addressed native paragraphs in one revision-checked transaction and Undo.
    /// Live input/drag refuses without cancelling it; text and parked stories stay intact.
    pub fn bind_paragraph_style(
        &self,
        start_revision: u64,
        id: Option<&openapp_text::ParagraphStyleId>,
    ) -> Result<DocTransactionOutcome<()>, DocTransactionError<openapp_text::DocStyleError>> {
        self.character_input_ready()?;
        self.transaction(start_revision, |draft, state| {
            draft.bind_paragraph_style(state.selection, id)?;
            Ok(())
        })
    }
    /// Restore selected paragraph properties in one native Undo step. Pending
    /// absolute typing intent and view/session state remain intact; an inherited
    /// change that would alter a relative pending toggle refuses atomically.
    pub fn clear_paragraph_overrides(
        &self,
        revision: u64,
        fields: openapp_text::ParagraphStyleFields,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<openapp_text::DocStyleError>> {
        self.character_input_ready()?;
        let selection = self.session.edit_state().selection;
        self.property_transaction(
            revision,
            || openapp_text::DocStyleError::InputBusy,
            |draft| draft.clear_paragraph_overrides(selection, fields),
        )
    }
    /// Clear direct paragraph properties in one existing transaction, retaining its name.
    pub fn clear_paragraph_direct(
        &self,
        start_revision: u64,
    ) -> Result<DocTransactionOutcome<()>, DocTransactionError<openapp_text::DocStyleError>> {
        self.character_input_ready()?;
        self.transaction(start_revision, |draft, state| {
            draft.clear_paragraph_direct(state.selection)?;
            Ok(())
        })
    }
}

impl RichDocAreaHandle {
    /// Author native paragraph properties, including independent components,
    /// through the same property transaction and original-story dispatcher.
    pub fn edit_paragraphs(
        &self,
        revision: u64,
        edit: openapp_text::DocParagraphEdit,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocFormatError>> {
        self.format_input_ready()?;
        let selection = self.session.edit_state().selection;
        self.property_transaction(
            revision,
            || DocFormatError::InputBusy,
            |draft| Ok(draft.edit_paragraphs(selection, edit)),
        )
    }
}

impl RichDocAreaHandle {
    /// Apply changed paragraph properties and tagged tabs in one input-safe Undo.
    /// Exact story addresses and every field validate before publication. Empty
    /// and same-source plans retain Redo, selection, pending input and grid state.
    pub fn edit_paragraph_batch(
        &self,
        revision: u64,
        plan: &openapp_text::DocParagraphBatch,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocFormatError>> {
        self.format_input_ready()?;
        let selection = self.session.edit_state().selection;
        self.property_transaction(
            revision,
            || DocFormatError::InputBusy,
            |draft| draft.edit_paragraph_batch(selection, plan),
        )
    }
}
