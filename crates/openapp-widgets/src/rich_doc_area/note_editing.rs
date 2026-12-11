//! Closed note edits over the existing addressed transaction/history owner.
use super::*;
use openapp_text::{
    AnchorGravity, AnchorState, DocAddress, DocNoteError, DocNoteKind, DocNotePolicy,
    DocNoteSource, DocSelection, DocStoryRetirement, DocTransactionError, DocTransactionOutcome,
    RegionParagraphContent,
};
impl RichDocAreaHandle {
    /// Create and attach an original note to the current body/cell selection.
    /// Pending native insertion style applies to its semantic reference once;
    /// one Structural Undo restores source, selection and content together.
    pub fn insert_note(
        &self,
        revision: u64,
        kind: DocNoteKind,
        content: Vec<RegionParagraphContent>,
    ) -> Result<DocTransactionOutcome<DocNoteSource>, DocTransactionError<DocNoteError>> {
        self.input_ready(|| DocNoteError::InputBusy)?;
        let pending = self
            .pending_format
            .try_borrow()
            .map_err(|_| DocTransactionError::Borrowed)?
            .clone();
        self.transaction(revision, move |draft, state| {
            let at = state.selection.caret;
            let (selection, source) = draft.insert_note(state.selection, kind, content)?;
            if let Some((anchor, patch)) = pending.filter(|(anchor, patch)| {
                state.selection.anchor.is_none() && *anchor == at && !patch.is_empty()
            }) {
                Self::apply_pending_in(draft, anchor, selection.caret, patch);
            }
            state.selection = selection;
            state.selected_atomic = None;
            if matches!(selection.caret, DocAddress::Document { .. }) {
                state.body_return = selection.caret;
            }
            Ok(source)
        })
    }
    /// Attach a retained scoped orphan through the same native inline splice.
    /// A foreign source or existing original reference refuses atomically.
    pub fn attach_note(
        &self,
        revision: u64,
        source: &DocNoteSource,
    ) -> Result<DocTransactionOutcome<ObjectId>, DocTransactionError<DocNoteError>> {
        self.input_ready(|| DocNoteError::InputBusy)?;
        let pending = self
            .pending_format
            .try_borrow()
            .map_err(|_| DocTransactionError::Borrowed)?
            .clone();
        self.transaction(revision, |draft, state| {
            let at = state.selection.caret;
            let (selection, object) = draft.attach_note(state.selection, source)?;
            if let Some((anchor, patch)) = pending.filter(|(anchor, patch)| {
                state.selection.anchor.is_none() && *anchor == at && !patch.is_empty()
            }) {
                Self::apply_pending_in(draft, anchor, selection.caret, patch);
            }
            state.selection = selection;
            state.selected_atomic = None;
            if matches!(selection.caret, DocAddress::Document { .. }) {
                state.body_return = selection.caret;
            }
            Ok(object)
        })
    }
    /// Author native counter and placement intent without replacing selection,
    /// pending style or grid. File-format defaults and admission remain external.
    pub fn set_note_policy(
        &self,
        revision: u64,
        policy: DocNotePolicy,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocNoteError>> {
        self.property_transaction(
            revision,
            || DocNoteError::InputBusy,
            |draft| draft.set_note_policy(policy),
        )
    }
    /// Retire an original source and its reference in one input-safe Undo step.
    /// Active source removal requires an explicit native return-to-body choice.
    /// Disposable native anchors transform surviving session endpoints through
    /// the same splice; no second persistent position tracker is installed.
    pub fn remove_note(
        &self,
        revision: u64,
        source: &DocNoteSource,
        retirement: DocStoryRetirement,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocNoteError>> {
        self.input_ready(|| DocNoteError::InputBusy)?;
        let retiring = matches!(self.edit_state().selection.caret,DocAddress::Region{region,..}if region==source.region_id());
        if retiring && retirement != DocStoryRetirement::ReturnToBody {
            return Err(DocTransactionError::Rejected(DocNoteError::ActiveStory));
        }
        let returned = self.session.returned_body_state();
        self.transaction_impl(revision, false, None, |draft, state| {
            if !draft.owns_note_source(source) {
                return Err(DocNoteError::ForeignSource);
            }
            if retiring {
                *state = returned;
            }
            let mut addresses = vec![state.selection.caret, state.body_return];
            if let Some(anchor) = state.selection.anchor {
                addresses.push(anchor);
            }
            let anchors = addresses
                .into_iter()
                .map(|address| {
                    draft
                        .create_anchor(address, AnchorGravity::After)
                        .map_err(|_| DocNoteError::InvalidSelection)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let changed = draft.remove_note(source)?;
            let positions = anchors
                .iter()
                .map(|id| match draft.anchor(*id) {
                    Some(AnchorState::Attached(at)) => Ok(at),
                    _ => Err(DocNoteError::InvalidSelection),
                })
                .collect::<Result<Vec<_>, _>>()?;
            state.selection =
                DocSelection::new(positions[0]).with_anchor(positions.get(2).copied());
            state.body_return = positions[1];
            for id in anchors {
                draft.remove_anchor(id);
            }
            Ok(changed)
        })
    }
    /// Quiet source navigation to an attached native note. Read-only access is
    /// allowed; an orphan, stale source or unavailable paged view refuses intact.
    pub fn go_to_note(&self, source: &DocNoteSource) -> Result<(), openapp_text::ReferenceError> {
        let address = {
            let model = self
                .model
                .try_borrow_untracked()
                .map_err(|_| openapp_text::ReferenceError::Borrowed)?;
            model
                .note_reference(source)
                .map_err(|_| openapp_text::ReferenceError::DetachedTarget)?;
            model
                .note_start(source)
                .map_err(|_| openapp_text::ReferenceError::UnknownTarget)?
        };
        self.navigate_selection(DocSelection::new(address))
    }
}
