//! A closed source/revision-qualified range command over the native reorder.
use super::*;
/// An exact source-owner and revision receipt for an offscreen block range.
/// Capture it from this handle: the receipt cannot execute in another source
/// owner even if numeric IDs coincide. Preparation interprets addresses within
/// this source. Cell paragraph identities are deliberately unsupported.
#[derive(Clone, Debug)]
pub struct DocBlockMove {
    owner: openapp_text::DocSourceToken,
    revision: u64,
    first: openapp_text::DocAddress,
    last: openapp_text::DocAddress,
    target: openapp_text::DocAddress,
    side: openapp_text::DocBoundarySide,
}
impl RichDocAreaHandle {
    /// Capture a complete inclusive source range and its pre-edit destination.
    /// This reads no layout or provider and publishes no editor/source state.
    pub fn prepare_block_move(
        &self,
        first: openapp_text::DocAddress,
        last: openapp_text::DocAddress,
        target: openapp_text::DocAddress,
        side: openapp_text::DocBoundarySide,
    ) -> Result<DocBlockMove, openapp_text::DocTransactionError<openapp_text::DocBlockInsertError>>
    {
        let model = self
            .model
            .try_borrow_untracked()
            .map_err(|_| openapp_text::DocTransactionError::Borrowed)?;
        model
            .validate_block_move(first, last, target, side)
            .map_err(openapp_text::DocTransactionError::Rejected)?;
        Ok(DocBlockMove {
            owner: self.model.source_token(),
            revision: model.version(),
            first,
            last,
            target,
            side,
        })
    }
    /// Publish one native structural source+session Undo step. The existing
    /// addressed selection/body return and one PendingSlot follow original IDs;
    /// stale/foreign/busy/denied requests and no-ops preserve Redo and revisions.
    pub fn move_blocks(
        &self,
        request: &DocBlockMove,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<openapp_text::DocBlockInsertError>,
    > {
        use openapp_text::{DocBlockInsertError as Error, DocTransactionError};
        self.input_ready(|| Error::InputBusy)?;
        if request.owner != self.model.source_token() {
            return Err(DocTransactionError::Rejected(Error::InvalidSelection));
        }
        self.transaction_moving_pending(request.revision, |draft, _state| {
            draft.reorder_blocks(request.first, request.last, request.target, request.side)
        })
    }
}
