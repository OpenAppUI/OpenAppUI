//! Table definitions and bindings use the SAME native property/history owner.
use super::*;
use openapp_text::{DocTableStyle, DocTableStyleLook, TableStyleId};
impl RichDocAreaHandle {
    /// Create an owned native table definition in one input-safe Undo step.
    pub fn create_table_style(
        &self,
        revision: u64,
        value: DocTableStyle,
    ) -> Result<DocTransactionOutcome<TableStyleId>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.create_table_style(value),
        )
    }
    /// Update all bound original tables without replacing their source cells.
    pub fn update_table_style(
        &self,
        revision: u64,
        id: &TableStyleId,
        value: DocTableStyle,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.update_table_style(id, value),
        )
    }
    /// Remove an unbound native definition, preserving input/session and history.
    pub fn remove_table_style(
        &self,
        revision: u64,
        id: &TableStyleId,
    ) -> Result<DocTransactionOutcome<()>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.remove_table_style(id),
        )
    }
    /// Bind or clear the definition of `table`; direct appearance remains
    /// authored. An id that names no table of this document is
    /// [`DocStyleError::InvalidSelection`].
    pub fn bind_table_style(
        &self,
        revision: u64,
        table: openapp_text::BlockId,
        id: Option<&TableStyleId>,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                let index = table_block_index(draft, table)?;
                draft.bind_table_style(index, id)
            },
        )
    }
    /// Change the conditional roles of `table` in one input-safe native history
    /// step. An id that names no table is [`DocStyleError::InvalidSelection`].
    pub fn set_table_style_look(
        &self,
        revision: u64,
        table: openapp_text::BlockId,
        look: DocTableStyleLook,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                let index = table_block_index(draft, table)?;
                draft.set_table_style_look(index, look)
            },
        )
    }
}

impl RichDocAreaHandle {
    /// Author canonical original border segments in one input-safe property
    /// transaction/Undo step, preserving native cell/grid/pending state.
    pub fn set_table_border_segments(
        &self,
        revision: u64,
        table: openapp_text::BlockId,
        edits: &[(
            openapp_text::DocTableBorderSegment,
            Option<openapp_text::DocCellBorder>,
        )],
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.set_table_appearance(revision, table, &[], edits)
            .map(|out| DocTransactionOutcome::new(out.value.1, out.changed, out.revision))
    }
}

impl RichDocAreaHandle {
    /// Apply original-cell properties and canonical segment intent in one
    /// input-safe native Undo step. Pending input and orthogonal grid selection
    /// are preserved; the host owns preset/range selection policy.
    pub fn set_table_appearance(
        &self,
        revision: u64,
        table: openapp_text::BlockId,
        cells: &[(CellAddr, openapp_text::DocCellProps)],
        edits: &[(
            openapp_text::DocTableBorderSegment,
            Option<openapp_text::DocCellBorder>,
        )],
    ) -> Result<DocTransactionOutcome<(usize, bool)>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_table_appearance(table, cells, edits),
        )
    }
}

impl RichDocAreaHandle {
    /// Set sparse native table content defaults in one input-safe property Undo.
    /// Raw absent sides inherit; explicit zero remains owned after style changes.
    pub fn set_table_inset_defaults(
        &self,
        revision: u64,
        table: openapp_text::BlockId,
        value: Option<openapp_text::DocCellInsets>,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_table_inset_defaults(table, value),
        )
    }
}

impl RichDocAreaHandle {
    /// Author sizing on a stable original table in one input-safe Undo step.
    /// outcome.value means accepted (including no-op); outcome.changed means a
    /// publication. Fill widths are relative; exact replay has a separate door.
    pub fn set_table_sizing(
        &self,
        revision: u64,
        table: openapp_text::BlockId,
        sizing: openapp_text::TableSizing,
        widths: &[f32],
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                let index = (0..draft.block_count())
                    .find(|&i| draft.block(i).id() == table)
                    .ok_or(DocStyleError::InvalidSelection)?;
                if !draft.set_table_sizing(index, sizing, widths) {
                    return Err(DocStyleError::InvalidDefinition);
                }
                Ok(true)
            },
        )
    }
    /// Future-table defaults in one native property transaction; existing source
    /// tables, selection and pending input are preserved.
    pub fn set_table_defaults(
        &self,
        revision: u64,
        value: openapp_text::DocTableDefaults,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                if draft.set_table_defaults(value) {
                    Ok(true)
                } else {
                    Err(DocStyleError::InvalidDefinition)
                }
            },
        )
    }
    /// Exact raw geometry replay without Fill weight renormalization.
    pub fn restore_table_geometry(
        &self,
        revision: u64,
        table: openapp_text::BlockId,
        value: &openapp_text::DocTableGeometry,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                if draft.restore_table_geometry(table, value) {
                    Ok(true)
                } else {
                    Err(DocStyleError::InvalidDefinition)
                }
            },
        )
    }
    /// Quiet offset-only edit preserving sizing and inactive widths. A live
    /// pointer gesture refuses; native table movement owns its drag protocol.
    pub fn set_table_offset(
        &self,
        revision: u64,
        table: openapp_text::BlockId,
        value: f32,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                if draft.set_table_offset(table, value) {
                    Ok(true)
                } else {
                    Err(DocStyleError::InvalidDefinition)
                }
            },
        )
    }
    /// Sparse direct table padding, above named rules and below cell source.
    pub fn set_table_direct_insets(
        &self,
        revision: u64,
        table: openapp_text::BlockId,
        value: Option<openapp_text::DocCellInsets>,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_table_direct_insets(table, value),
        )
    }
}

impl RichDocAreaHandle {
    /// Change one table-style parent in the existing input-safe property Undo;
    /// cycles/foreign IDs refuse before any definition or session publication.
    pub fn set_table_style_parent(
        &self,
        revision: u64,
        id: &TableStyleId,
        parent: Option<TableStyleId>,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_table_style_parent(id, parent),
        )
    }
}

/// The current block index of `table` in a draft, when it names a table block.
fn table_block_index(
    draft: &openapp_text::RichDocModel,
    table: openapp_text::BlockId,
) -> Result<usize, DocStyleError> {
    draft
        .blocks()
        .position(|block| block.id() == table && block.as_table().is_some())
        .ok_or(DocStyleError::InvalidSelection)
}
