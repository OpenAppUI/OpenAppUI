//! Input-safe native style-bank commands and original-cell property batches.
use super::*;
mod tables;
use openapp_text::{DocStyleError, DocTransactionError, DocTransactionOutcome};
impl RichDocAreaHandle {
    /// Change one exact empty paragraph's durable insertion defaults in one
    /// native Undo step. Preserve selection, grid and pending input; live IME
    /// or pointer input refuses without interruption. Invalid values/targets
    /// refuse before publication, and identical defaults create no history.
    pub fn edit_empty_paragraph_defaults(
        &self,
        revision: u64,
        address: openapp_text::DocAddress,
        edits: &[openapp_text::RunEdit],
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.edit_empty_paragraph_defaults(address, edits),
        )
    }

    /// Create a raw paragraph definition and its graph edges in one input-safe
    /// native Undo step. Any invalid edge refuses the entire unpublished draft.
    pub fn create_paragraph_style_with_relations(
        &self,
        revision: u64,
        value: openapp_text::DocParagraphStyle,
        relations: openapp_text::DocParagraphStyleRelations,
    ) -> Result<
        DocTransactionOutcome<openapp_text::ParagraphStyleId>,
        DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                let id = draft.create_paragraph_style(value)?;
                draft.set_paragraph_style_relations(&id, relations)?;
                Ok(id)
            },
        )
    }
    /// Update raw paragraph properties and relationships atomically, retaining
    /// selection/pending input and one native history entry for the whole edit.
    pub fn update_paragraph_style_with_relations(
        &self,
        revision: u64,
        id: &openapp_text::ParagraphStyleId,
        value: openapp_text::DocParagraphStyle,
        relations: openapp_text::DocParagraphStyleRelations,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                let properties = draft.update_paragraph_style(id, value)?;
                let graph = draft.set_paragraph_style_relations(id, relations)?;
                Ok(properties || graph)
            },
        )
    }
    /// Create a named native target without disturbing the addressed selection,
    /// grid state or pending typing. One changed command is one native Undo step;
    /// invalid names and addresses refuse before allocating an anchor identity.
    pub fn create_bookmark(
        &self,
        start_revision: u64,
        name: &str,
        address: openapp_text::DocAddress,
    ) -> Result<
        DocTransactionOutcome<openapp_text::AnchorId>,
        DocTransactionError<openapp_text::BookmarkError>,
    > {
        self.property_transaction(
            start_revision,
            || openapp_text::BookmarkError::InputBusy,
            |draft| draft.create_bookmark(name, address),
        )
    }
    /// Create a native text range in the existing target graph while preserving
    /// pending typing and current input/session/grid state. Endpoints stay in
    /// one body, original cell or region story; unsupported column scopes refuse.
    pub fn create_bookmark_range(
        &self,
        revision: u64,
        name: &str,
        selection: openapp_text::DocSelection,
        start: openapp_text::AnchorGravity,
        end: openapp_text::AnchorGravity,
    ) -> Result<
        DocTransactionOutcome<openapp_text::AnchorId>,
        DocTransactionError<openapp_text::BookmarkError>,
    > {
        self.property_transaction(
            revision,
            || openapp_text::BookmarkError::InputBusy,
            |draft| draft.create_bookmark_range(name, selection, start, end),
        )
    }
    /// Rename the existing native bookmark identity in one input-safe history
    /// step. References keep their original target; an identical canonical name
    /// is a no-op that preserves pending input and the existing Redo stack.
    pub fn rename_bookmark(
        &self,
        start_revision: u64,
        id: openapp_text::AnchorId,
        name: &str,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<openapp_text::BookmarkError>> {
        self.property_transaction(
            start_revision,
            || openapp_text::BookmarkError::InputBusy,
            |draft| draft.rename_bookmark(id, name),
        )
    }
    /// Remove a named native target while retaining surviving reference fields
    /// as explicitly missing. Unknown identities are unchanged; Undo restores
    /// the same original target record and its references in the one history.
    pub fn remove_bookmark(
        &self,
        start_revision: u64,
        id: openapp_text::AnchorId,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<openapp_text::BookmarkError>> {
        self.property_transaction(
            start_revision,
            || openapp_text::BookmarkError::InputBusy,
            |draft| Ok(draft.remove_bookmark(id)),
        )
    }

    /// Create a character definition and its parent/link/combination together.
    pub fn create_character_style_with_relations(
        &self,
        revision: u64,
        value: openapp_text::DocCharacterStyle,
        relations: openapp_text::DocCharacterStyleRelations,
    ) -> Result<
        DocTransactionOutcome<openapp_text::CharacterStyleId>,
        DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                let id = draft.create_character_style(value)?;
                draft.set_character_style_relations(&id, relations)?;
                Ok(id)
            },
        )
    }
    /// Update a character definition and its graph in one input-safe native step.
    pub fn update_character_style_with_relations(
        &self,
        revision: u64,
        id: &openapp_text::CharacterStyleId,
        value: openapp_text::DocCharacterStyle,
        relations: openapp_text::DocCharacterStyleRelations,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                let properties = draft.update_character_style(id, value)?;
                let graph = draft.set_character_style_relations(id, relations)?;
                Ok(properties || graph)
            },
        )
    }
    /// Allocate and attach a new explicit sequence to original numbered/list
    /// paragraphs in one native history step, without an empty allocation Undo.
    /// List kind and depth are existing native paragraph properties.
    pub fn create_selected_list_instance(
        &self,
        revision: u64,
        selection: openapp_text::DocSelection,
        start: Option<std::num::NonZeroU32>,
    ) -> Result<
        DocTransactionOutcome<openapp_text::ListInstanceId>,
        DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                let id = draft.create_list_instance();
                draft.set_list_numbering(selection, Some(id), start)?;
                Ok(id)
            },
        )
    }

    /// Allocate a native explicit list sequence in one input-safe history step.
    pub fn create_list_instance(
        &self,
        revision: u64,
    ) -> Result<
        DocTransactionOutcome<openapp_text::ListInstanceId>,
        DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| Ok(draft.create_list_instance()),
        )
    }
    /// Change list start/continue instructions on an exact original selection.
    pub fn set_list_numbering(
        &self,
        revision: u64,
        selection: openapp_text::DocSelection,
        instance: Option<openapp_text::ListInstanceId>,
        start: Option<std::num::NonZeroU32>,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_list_numbering(selection, instance, start),
        )
    }

    /// Allocate a sequence with definition-owned starts/formats in one input-safe
    /// native Undo step. All referring stories retain their current editing state.
    pub fn create_list_instance_with_definition(
        &self,
        revision: u64,
        value: openapp_text::DocListDefinition,
    ) -> Result<
        DocTransactionOutcome<openapp_text::ListInstanceId>,
        DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| Ok(draft.create_list_instance_with_definition(value)),
        )
    }
    /// Update the existing sequence definition without moving source paragraphs,
    /// consuming pending typing or adding a separate numbering history owner.
    pub fn set_list_definition(
        &self,
        revision: u64,
        id: openapp_text::ListInstanceId,
        value: openapp_text::DocListDefinition,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_list_definition(id, value),
        )
    }

    /// Edit native paragraph graph edges and Enter policy in one input-safe Undo step.
    pub fn set_paragraph_style_relations(
        &self,
        start_revision: u64,
        id: &openapp_text::ParagraphStyleId,
        value: openapp_text::DocParagraphStyleRelations,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            start_revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_paragraph_style_relations(id, value),
        )
    }
    /// Edit native character graph edges and explicit named-layer combination.
    pub fn set_character_style_relations(
        &self,
        start_revision: u64,
        id: &openapp_text::CharacterStyleId,
        value: openapp_text::DocCharacterStyleRelations,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            start_revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_character_style_relations(id, value),
        )
    }

    /// Update complete reference options in one input-safe native property Undo.
    /// Update one original PAGE/NUMPAGES field without replacing its ObjectId,
    /// character formatting, pending input or native property-history owner.
    pub fn set_page_field_format(
        &self,
        revision: u64,
        address: openapp_text::DocAddress,
        object: openapp_text::ObjectId,
        format: openapp_text::DocFieldNumberFormat,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<openapp_text::FieldInsertError>,
    > {
        self.property_transaction(
            revision,
            || openapp_text::FieldInsertError::InputBusy,
            |draft| draft.set_page_field_format(address, object, format),
        )
    }
    /// Update the original native page-reference options as one property edit.
    pub fn set_page_reference_options(
        &self,
        revision: u64,
        address: openapp_text::DocAddress,
        options: openapp_text::DocPageReferenceOptions,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<openapp_text::FieldInsertError>>
    {
        self.property_transaction(
            revision,
            || openapp_text::FieldInsertError::InputBusy,
            |draft| draft.set_page_reference_options(address, options),
        )
    }
    /// Update the existing native reference display without consuming pending
    /// input or changing selection; one input-safe native property Undo step.
    pub fn set_page_reference_display(
        &self,
        revision: u64,
        address: openapp_text::DocAddress,
        display: openapp_text::DocPageReferenceDisplay,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<openapp_text::FieldInsertError>>
    {
        self.property_transaction(
            revision,
            || openapp_text::FieldInsertError::InputBusy,
            |draft| draft.set_page_reference_display(address, display),
        )
    }

    /// Publish global page geometry through the native input-safe property gate.
    /// Selection, body return and pending typing survive; live composition or
    /// gestures refuse. `value` reports model acceptance (including an accepted
    /// no-op); `changed` reports publication and the single native Undo step.
    /// Invalid geometry is refused atomically by the model's existing sanitizer.
    pub fn set_page_setup(
        &self,
        revision: u64,
        value: openapp_text::PageSetup,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| {
                if draft.set_page_setup(value) {
                    Ok(true)
                } else {
                    Err(DocStyleError::InvalidDefinition)
                }
            },
        )
    }

    /// Change native printed numbering without disturbing selection or pending input.
    /// Restarts name original body paragraphs, never viewport or PDF page ordinals.
    pub fn set_page_numbering(
        &self,
        start_revision: u64,
        value: openapp_text::DocPageNumbering,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            start_revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_page_numbering(value),
        )
    }

    /// Restore complete target/field provenance in one input-safe native history step.
    /// Addresses are already remapped by the caller's file factory; no text or
    /// selection is moved and unknown references cannot bind by ordinal equality.
    pub fn restore_target_graph(
        &self,
        start_revision: u64,
        graph: &openapp_text::DocTargetGraph,
    ) -> Result<
        DocTransactionOutcome<openapp_text::DocTargetMapping>,
        DocTransactionError<openapp_text::DocTargetGraphError>,
    > {
        self.property_transaction(
            start_revision,
            || openapp_text::DocTargetGraphError::InputBusy,
            |draft| draft.restore_target_graph(graph),
        )
    }

    /// Create a character definition in one revision-checked Undo step.
    /// Live composition/gestures refuse without interruption; pending typing and
    /// the existing addressed/grid session remain intact. Incompatible pending
    /// relative flips refuse before publication when their base would change.
    pub fn create_character_style(
        &self,
        start_revision: u64,
        value: openapp_text::DocCharacterStyle,
    ) -> Result<
        DocTransactionOutcome<openapp_text::CharacterStyleId>,
        DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            start_revision,
            || DocStyleError::InputBusy,
            |draft| draft.create_character_style(value),
        )
    }
    /// Update a character definition in one revision-checked Undo step.
    /// Live composition/gestures refuse without interruption; pending typing and
    /// the existing addressed/grid session remain intact. Incompatible pending
    /// relative flips refuse before publication when their base would change.
    pub fn update_character_style(
        &self,
        start_revision: u64,
        id: &openapp_text::CharacterStyleId,
        value: openapp_text::DocCharacterStyle,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            start_revision,
            || DocStyleError::InputBusy,
            |draft| draft.update_character_style(id, value),
        )
    }
    /// Remove a character definition in one revision-checked Undo step.
    /// Live composition/gestures refuse without interruption; pending typing and
    /// the existing addressed/grid session remain intact. Incompatible pending
    /// relative flips refuse before publication when their base would change.
    pub fn remove_character_style(
        &self,
        start_revision: u64,
        id: &openapp_text::CharacterStyleId,
    ) -> Result<DocTransactionOutcome<()>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            start_revision,
            || DocStyleError::InputBusy,
            |draft| draft.remove_character_style(id),
        )
    }
    /// Create a paragraph definition in one revision-checked Undo step.
    /// Live composition/gestures refuse without interruption; pending typing and
    /// the existing addressed/grid session remain intact. Incompatible pending
    /// relative flips refuse before publication when their base would change.
    pub fn create_paragraph_style(
        &self,
        start_revision: u64,
        value: openapp_text::DocParagraphStyle,
    ) -> Result<
        DocTransactionOutcome<openapp_text::ParagraphStyleId>,
        DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            start_revision,
            || DocStyleError::InputBusy,
            |draft| draft.create_paragraph_style(value),
        )
    }
    /// Update a paragraph definition in one revision-checked Undo step.
    /// Live composition/gestures refuse without interruption; pending typing and
    /// the existing addressed/grid session remain intact. Incompatible pending
    /// relative flips refuse before publication when their base would change.
    pub fn update_paragraph_style(
        &self,
        start_revision: u64,
        id: &openapp_text::ParagraphStyleId,
        value: openapp_text::DocParagraphStyle,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            start_revision,
            || DocStyleError::InputBusy,
            |draft| draft.update_paragraph_style(id, value),
        )
    }
    /// Remove a paragraph definition in one revision-checked Undo step.
    /// Live composition/gestures refuse without interruption; pending typing and
    /// the existing addressed/grid session remain intact. Incompatible pending
    /// relative flips refuse before publication when their base would change.
    pub fn remove_paragraph_style(
        &self,
        start_revision: u64,
        id: &openapp_text::ParagraphStyleId,
    ) -> Result<DocTransactionOutcome<()>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            start_revision,
            || DocStyleError::InputBusy,
            |draft| draft.remove_paragraph_style(id),
        )
    }
    /// Set properties on original cells of one stable table in one native step.
    /// All addresses and numeric properties validate before publication. Covered
    /// originals keep their identities; text, pending input and grid unions stay
    /// intact. Undo/Redo restores the native orthogonal grid selection as well.
    pub fn set_table_cell_properties(
        &self,
        start_revision: u64,
        table: BlockId,
        updates: &[(CellAddr, openapp_text::DocCellProps)],
    ) -> Result<DocTransactionOutcome<usize>, DocTransactionError<DocStyleError>> {
        self.set_table_appearance(start_revision, table, updates, &[])
            .map(|out| DocTransactionOutcome::new(out.value.0, out.changed, out.revision))
    }
}

impl RichDocAreaHandle {
    /// Create/update a complete linked family in one input-safe native Undo step.
    /// No callback can move source, selection or input; parent validation sees
    /// the complete final graph. Pending absolute choices and grid state stay.
    pub fn author_style_family(
        &self,
        revision: u64,
        plan: &openapp_text::DocStyleFamilyPlan,
    ) -> Result<
        DocTransactionOutcome<openapp_text::DocStyleFamilyResult>,
        DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.author_style_family(plan),
        )
    }
    /// Author only table-scoped border fallback, retaining raw original cells.
    pub fn set_table_border_defaults(
        &self,
        revision: u64,
        table: BlockId,
        value: Option<openapp_text::DocCellBorders>,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_table_border_defaults(table, value),
        )
    }
}

impl RichDocAreaHandle {
    /// Replace the document paragraph baseline in one input-safe native Undo.
    /// Raw paragraphs/definitions, selection and pending typing remain owned by
    /// the same model; foreign pasted captures are not globally redirected.
    pub fn set_document_paragraph_defaults(
        &self,
        revision: u64,
        value: Option<openapp_text::DocParagraphDefaults>,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_document_paragraph_defaults(value),
        )
    }
    /// Explicitly rejoin current document paragraph defaults for this selection.
    pub fn inherit_document_paragraph_defaults(
        &self,
        revision: u64,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<DocStyleError>> {
        let selection = self.session.edit_state().selection;
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.inherit_document_paragraph_defaults(selection),
        )
    }
}

impl RichDocAreaHandle {
    /// Split at an exact body source position and start a section in one
    /// structural native Undo step. The caret moves to the new boundary; normal
    /// structural publication retires pending input and grid/atomic selection.
    /// Live composition or pointer gestures refuse before the draft is edited.
    pub fn split_section(
        &self,
        revision: u64,
        at: openapp_text::DocAddress,
        value: openapp_text::DocSectionProperties,
    ) -> Result<
        DocTransactionOutcome<openapp_text::DocSectionId>,
        DocTransactionError<openapp_text::DocSectionError>,
    > {
        if self.preedit.is_active()
            || !self
                .gesture
                .try_borrow()
                .is_ok_and(|gesture| gesture.is_none())
        {
            return Err(DocTransactionError::Rejected(
                openapp_text::DocSectionError::InputBusy,
            ));
        }
        self.transaction(revision, |draft, state| {
            let (id, boundary) = draft.split_section(at, value)?;
            state.selection = openapp_text::DocSelection::new(boundary);
            state.body_return = boundary;
            state.selected_atomic = None;
            state.region_occurrence = None;
            Ok(id)
        })
    }
    /// Create/clone/reuse scoped native region stories and bind exact section
    /// slots in one input-safe property Undo. Pending typing, selection and grid
    /// remain intact; native composition/gestures refuse before publication.
    /// Change root class activation as one input-safe native property edit.
    pub fn set_page_region_activation(
        &self,
        revision: u64,
        value: openapp_text::PageRegionActivation,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<openapp_text::DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || openapp_text::DocStyleError::InputBusy,
            |draft| Ok(draft.set_page_region_activation(value)),
        )
    }
    /// Create and bind a closed native section-story plan as one property edit.
    pub fn author_section_stories(
        &self,
        revision: u64,
        plan: openapp_text::DocSectionStoryPlan,
    ) -> Result<
        DocTransactionOutcome<Vec<openapp_text::DocRegionSource>>,
        DocTransactionError<openapp_text::DocSectionError>,
    > {
        self.property_transaction(
            revision,
            || openapp_text::DocSectionError::InputBusy,
            |draft| draft.author_section_stories(plan),
        )
    }
    /// Create a native anchored section through the existing input-safe property
    /// gate. Boundaries name original paragraph starts or leading atomic block boundaries; pending input survives.
    pub fn create_section(
        &self,
        revision: u64,
        start: openapp_text::DocAddress,
        value: openapp_text::DocSectionProperties,
    ) -> Result<
        DocTransactionOutcome<openapp_text::DocSectionId>,
        DocTransactionError<openapp_text::DocSectionError>,
    > {
        self.property_transaction(
            revision,
            || openapp_text::DocSectionError::InputBusy,
            |draft| draft.create_section(start, value),
        )
    }
    /// Change scoped section geometry/region choices in one native property Undo.
    pub fn set_section_properties(
        &self,
        revision: u64,
        id: &openapp_text::DocSectionId,
        value: openapp_text::DocSectionProperties,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<openapp_text::DocSectionError>>
    {
        self.property_transaction(
            revision,
            || openapp_text::DocSectionError::InputBusy,
            |draft| draft.set_section_properties(id, value),
        )
    }
    /// Remove the native boundary and retain its body and shared region originals.
    pub fn remove_section(
        &self,
        revision: u64,
        id: &openapp_text::DocSectionId,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<openapp_text::DocSectionError>>
    {
        self.property_transaction(
            revision,
            || openapp_text::DocSectionError::InputBusy,
            |draft| draft.remove_section(id),
        )
    }
}

impl RichDocAreaHandle {
    /// Set the complete retained table border fallback as one input-safe property
    /// transaction, preserving original cells, pending typing and grid selection.
    pub fn set_table_border_fallback(
        &self,
        revision: u64,
        table: BlockId,
        value: Option<openapp_text::DocTableBorderDefaults>,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_table_border_fallback(table, value),
        )
    }
}

impl RichDocAreaHandle {
    /// Edit the independent authored character root as one input-safe property
    /// Undo, retaining exact source masks, pending typing and foreign captures.
    pub fn set_document_character_defaults(
        &self,
        revision: u64,
        value: Option<RichStyle>,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_document_character_defaults(value),
        )
    }
    /// Select lower native ambient context without materializing authored source.
    /// File/Word omission policy belongs to the caller, not the native layout.
    pub fn set_document_ambient_defaults(
        &self,
        revision: u64,
        value: Option<openapp_text::DocAmbientDefaults>,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_document_ambient_defaults(value),
        )
    }
    /// Change one original table's raw lower context, independently of current
    /// cell overrides, using the same native property/history/input boundary.
    pub fn set_table_paragraph_defaults_context(
        &self,
        revision: u64,
        table: BlockId,
        value: Option<openapp_text::DocParagraphDefaultsBinding>,
    ) -> Result<
        openapp_text::DocTransactionOutcome<bool>,
        openapp_text::DocTransactionError<DocStyleError>,
    > {
        self.property_transaction(
            revision,
            || DocStyleError::InputBusy,
            |draft| draft.set_table_paragraph_defaults_context(table, value),
        )
    }
}

impl RichDocAreaHandle {
    /// Author complete original table/row spacing in one input-safe property
    /// Undo step. Pending typing/grid selection survive; active IME/gestures,
    /// foreign/stale/busy/read-only requests refuse before publication.
    pub fn set_table_spacing(
        &self,
        revision: u64,
        table: BlockId,
        value: &openapp_text::DocTableSpacing,
    ) -> Result<DocTransactionOutcome<bool>, DocTransactionError<openapp_text::DocStyleError>> {
        self.property_transaction(
            revision,
            || openapp_text::DocStyleError::InputBusy,
            |draft| draft.set_table_spacing(table, value),
        )
    }
}

impl RichDocAreaHandle {
    /// Author root originals, bindings, activation and paper intent in one native
    /// history step. Normal plans preserve addressed selection, grid and pending
    /// format. Explicit active-source deletion may opt into the native parked
    /// body return; provisional input, invalid/foreign plans and stale revisions
    /// refuse before publication. Application save/link/admission policy is external.
    pub fn author_root_stories(
        &self,
        revision: u64,
        plan: openapp_text::DocRootStoryPlan,
    ) -> Result<
        openapp_text::DocTransactionOutcome<Vec<openapp_text::DocRegionSource>>,
        openapp_text::DocTransactionError<openapp_text::DocStoryPlanError>,
    > {
        use openapp_text::{DocStoryPlanError, DocStoryRetirement};
        self.input_ready(|| DocStoryPlanError::InputBusy)?;
        let active = match self.edit_state().selection.caret {
            openapp_text::DocAddress::Region { region, .. } => Some(region),
            _ => None,
        };
        let retiring =
            active.is_some_and(|id| plan.removals.iter().any(|source| source.id() == id));
        if retiring && plan.retirement != DocStoryRetirement::ReturnToBody {
            return Err(openapp_text::DocTransactionError::Rejected(
                DocStoryPlanError::ActiveStory,
            ));
        }
        if !retiring {
            return self.property_transaction(
                revision,
                || DocStoryPlanError::InputBusy,
                move |draft| {
                    let sources = draft.author_root_stories(plan)?;
                    if !super::region_editing::available(draft, self.edit_state().selection.caret) {
                        return Err(DocStoryPlanError::ActiveStory);
                    }
                    Ok(sources)
                },
            );
        }
        let returned = self.session.returned_body_state();
        self.transaction_impl(revision, false, None, move |draft, state| {
            let sources = draft.author_root_stories(plan)?;
            *state = returned;
            Ok(sources)
        })
    }
}
