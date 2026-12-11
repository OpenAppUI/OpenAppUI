//! Named-style writes use the existing managed document publisher.
use super::*;

impl SharedRichDocEdit<'_> {
    /// Create a native paragraph style through this publication guard.
    pub fn create_paragraph_style(
        &mut self,
        value: crate::DocParagraphStyle,
    ) -> Result<crate::ParagraphStyleId, crate::DocStyleError> {
        self.storage().create_paragraph_style(value)
    }
    /// Replace a paragraph definition, preserving its native identity.
    pub fn update_paragraph_style(
        &mut self,
        id: &crate::ParagraphStyleId,
        value: crate::DocParagraphStyle,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().update_paragraph_style(id, value)
    }
    /// Remove a native paragraph definition through this publication guard.
    pub fn remove_paragraph_style(
        &mut self,
        id: &crate::ParagraphStyleId,
    ) -> Result<(), crate::DocStyleError> {
        self.storage().remove_paragraph_style(id)
    }
    /// Create a native character style through this publication guard.
    pub fn create_character_style(
        &mut self,
        value: crate::DocCharacterStyle,
    ) -> Result<crate::CharacterStyleId, crate::DocStyleError> {
        self.storage().create_character_style(value)
    }
    /// Replace a character definition, preserving its native identity.
    pub fn update_character_style(
        &mut self,
        id: &crate::CharacterStyleId,
        value: crate::DocCharacterStyle,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().update_character_style(id, value)
    }
    /// Remove a native character definition through this publication guard.
    pub fn remove_character_style(
        &mut self,
        id: &crate::CharacterStyleId,
    ) -> Result<(), crate::DocStyleError> {
        self.storage().remove_character_style(id)
    }
}

impl SharedRichDocEdit<'_> {
    /// Bind selected native characters through this existing publication guard.
    pub fn bind_character_style(
        &mut self,
        selection: crate::DocSelection,
        id: Option<&crate::CharacterStyleId>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().bind_character_style(selection, id)
    }
    /// Clear direct attributes while retaining selected characters' named defaults.
    pub fn clear_character_direct(
        &mut self,
        selection: crate::DocSelection,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().clear_character_direct(selection)
    }
}

impl SharedRichDocEdit<'_> {
    /// Bind addressed native paragraphs through this existing publication guard.
    pub fn bind_paragraph_style(
        &mut self,
        selection: crate::DocSelection,
        id: Option<&crate::ParagraphStyleId>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().bind_paragraph_style(selection, id)
    }
    /// Restore only selected paragraph properties through this publication guard.
    pub fn clear_paragraph_overrides(
        &mut self,
        selection: crate::DocSelection,
        fields: crate::ParagraphStyleFields,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().clear_paragraph_overrides(selection, fields)
    }
    /// Resume named paragraph defaults without replacing text or anchors.
    pub fn clear_paragraph_direct(
        &mut self,
        selection: crate::DocSelection,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().clear_paragraph_direct(selection)
    }
}

impl SharedRichDocEdit<'_> {
    /// Managed native table definition allocation in the existing style bank.
    pub fn create_table_style(
        &mut self,
        value: crate::DocTableStyle,
    ) -> Result<crate::TableStyleId, crate::DocStyleError> {
        self.storage().create_table_style(value)
    }
    /// Managed atomic definition update and original-table invalidation.
    pub fn update_table_style(
        &mut self,
        id: &crate::TableStyleId,
        value: crate::DocTableStyle,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().update_table_style(id, value)
    }
    /// Managed removal of an unbound definition.
    pub fn remove_table_style(
        &mut self,
        id: &crate::TableStyleId,
    ) -> Result<(), crate::DocStyleError> {
        self.storage().remove_table_style(id)
    }
    /// Managed original-table binding; direct cell properties remain intact.
    pub fn bind_table_style(
        &mut self,
        index: usize,
        id: Option<&crate::TableStyleId>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().bind_table_style(index, id)
    }
    /// Managed conditional look switches without source-cell rewrites.
    pub fn set_table_style_look(
        &mut self,
        index: usize,
        look: crate::DocTableStyleLook,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_table_style_look(index, look)
    }
}

impl SharedRichDocEdit<'_> {
    /// Move an intact original row band through the native sparse grid.
    pub fn move_table_rows(&mut self, index: usize, from: u32, to: u32, len: u32) -> bool {
        self.storage().move_table_rows(index, from, to, len)
    }
    /// Move an intact original column band with its identities and widths.
    pub fn move_table_cols(&mut self, index: usize, from: u32, to: u32, len: u32) -> bool {
        self.storage().move_table_cols(index, from, to, len)
    }
}

impl SharedRichDocEdit<'_> {
    /// Managed canonical original unit-edge overrides; one model revision.
    pub fn set_table_border_segments(
        &mut self,
        table: crate::BlockId,
        edits: &[(crate::DocTableBorderSegment, Option<crate::DocCellBorder>)],
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_table_border_segments(table, edits)
    }
    /// One validated plan for original cell properties and canonical segments.
    pub fn set_table_appearance(
        &mut self,
        table: crate::BlockId,
        cells: &[(openapp_model::CellAddr, crate::DocCellProps)],
        edits: &[(crate::DocTableBorderSegment, Option<crate::DocCellBorder>)],
    ) -> Result<(usize, bool), crate::DocStyleError> {
        self.storage().set_table_appearance(table, cells, edits)
    }
}

impl SharedRichDocEdit<'_> {
    /// Author a closed family on this guard's one detached native draft.
    pub fn author_style_family(
        &mut self,
        plan: &crate::DocStyleFamilyPlan,
    ) -> Result<crate::DocStyleFamilyResult, crate::DocStyleError> {
        self.storage().author_style_family(plan)
    }
    /// Update original-table context through the existing managed publication.
    pub fn set_table_border_defaults(
        &mut self,
        table: crate::BlockId,
        value: Option<crate::DocCellBorders>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_table_border_defaults(table, value)
    }
}

impl SharedRichDocEdit<'_> {
    /// Replace the raw document paragraph baseline in this managed publication.
    pub fn set_document_paragraph_defaults(
        &mut self,
        value: Option<crate::DocParagraphDefaults>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_document_paragraph_defaults(value)
    }
    /// Rejoin the receiving document baseline without flattening raw source.
    pub fn inherit_document_paragraph_defaults(
        &mut self,
        selection: crate::DocSelection,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage()
            .inherit_document_paragraph_defaults(selection)
    }
}

impl SharedRichDocEdit<'_> {
    /// Set the complete tagged original-table border fallback in this publication.
    pub fn set_table_border_fallback(
        &mut self,
        table: crate::BlockId,
        value: Option<crate::DocTableBorderDefaults>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_table_border_fallback(table, value)
    }
}

impl SharedRichDocEdit<'_> {
    /// Replace the independent character root through this native publication.
    pub fn set_document_character_defaults(
        &mut self,
        value: Option<crate::RichStyle>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_document_character_defaults(value)
    }
    /// Replace lower caller-selected ambient source through this publication.
    pub fn set_document_ambient_defaults(
        &mut self,
        value: Option<crate::DocAmbientDefaults>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_document_ambient_defaults(value)
    }
    /// Restore one table's raw immutable lower context without rewriting cells.
    pub fn set_table_paragraph_defaults_context(
        &mut self,
        table: crate::BlockId,
        value: Option<crate::DocParagraphDefaultsBinding>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage()
            .set_table_paragraph_defaults_context(table, value)
    }
}

impl SharedRichDocEdit<'_> {
    /// Managed atomic desired order of original table rows.
    pub fn reorder_table_rows(&mut self, table: crate::BlockId, ids: &[crate::RowId]) -> bool {
        self.storage().reorder_table_rows(table, ids)
    }
    /// Managed atomic desired order of original table columns.
    pub fn reorder_table_cols(&mut self, table: crate::BlockId, ids: &[crate::ColId]) -> bool {
        self.storage().reorder_table_cols(table, ids)
    }
}

impl SharedRichDocEdit<'_> {
    /// Managed native parent update through the same definition/graph publisher.
    pub fn set_table_style_parent(
        &mut self,
        id: &crate::TableStyleId,
        parent: Option<crate::TableStyleId>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_table_style_parent(id, parent)
    }
}
