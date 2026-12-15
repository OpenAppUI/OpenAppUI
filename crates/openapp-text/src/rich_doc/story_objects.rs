//! Inline object producers use the same addressed body/cell story splice.
use super::*;
impl RichDocModel {
    /// Insert one object, replacing a selection in one stable body or cell
    /// story. Returns a collapsed post-object selection and a fresh insertion
    /// ID. Invalid or cross-story targets are refused before writing.
    pub fn insert_object_selection(
        &mut self,
        selection: DocSelection,
        payload: Rc<dyn Any>,
    ) -> Option<(DocSelection, ObjectId)> {
        self.insert_object_selection_impl(selection, payload, &[])
    }
    /// Insert an ordinary object using ordered native pending-character edits.
    /// The object is styled by the same stored run evaluator as text, without
    /// changing selection formatting's deliberate ordinary-object exclusion.
    /// Invalid edits and targets refuse before the original source splice.
    pub fn insert_object_selection_with_edits(
        &mut self,
        selection: DocSelection,
        payload: Rc<dyn Any>,
        edits: &[RunEdit],
    ) -> Option<(DocSelection, ObjectId)> {
        if payload.is::<fields::NativeFieldSource>() {
            return None;
        }
        self.insert_object_selection_impl(selection, payload, edits)
    }
    // The existing semantic-field producer and ordinary-object producer share
    // exactly one source splice. Only the ordinary command rejects field payloads.
    fn insert_object_selection_impl(
        &mut self,
        selection: DocSelection,
        payload: Rc<dyn Any>,
        edits: &[RunEdit],
    ) -> Option<(DocSelection, ObjectId)> {
        let mut probe = RichStyle::plain();
        for edit in edits {
            edit.apply(&mut probe)?;
        }
        for address in std::iter::once(selection.caret).chain(selection.anchor) {
            let resolved = self.resolve_address(address)?;
            if self.address_of(resolved) != Some(address) {
                return None;
            }
        }
        let slice = DocClipSlice {
            notes: Vec::new(),
            sections: Vec::new(),
            section_regions: Vec::new(),
            anchors: Vec::new(),
            list_definitions: Vec::new(),
            text: OBJECT_REPLACEMENT.to_string(),
            objects: vec![(0, payload)],
            runs: Vec::new(),
            atomics: Vec::new(),
            breaks: Vec::new(),
            paragraphs: Vec::new(),
            page_counters: Vec::new(),
            restore_paragraphs: false,
        };
        let after = self.paste_selection(selection, &slice)?;
        let mut start = after.caret;
        match &mut start {
            DocAddress::Document { pos, .. }
            | DocAddress::Cell { pos, .. }
            | DocAddress::Region { pos, .. } => {
                pos.0 = pos
                    .0
                    .checked_sub(OBJECT_REPLACEMENT.len_utf8())
                    .expect("the story splice inserted one object");
            }
        }
        let (id, _) = self
            .object_at_address(start)
            .expect("the inserted object belongs to its resulting story");
        if !edits.is_empty() {
            match &mut start {
                DocAddress::Document { affinity, .. }
                | DocAddress::Cell { affinity, .. }
                | DocAddress::Region { affinity, .. } => *affinity = crate::Affinity::Downstream,
            }
            let sample = self.format_at(start).expect("new exact object source");
            let styled = sample
                .with_run_edits(edits)
                .expect("validated native run requests");
            self.set_inserted_object_style(start, id, styled.style().clone());
        }
        Some((after, id))
    }

    /// Look up an object at an exact stable address. Deleted identities and
    /// clamped UTF-8 offsets never retarget a different object or cell.
    pub fn object_at_address(&self, address: DocAddress) -> Option<(ObjectId, Rc<dyn Any>)> {
        let resolved = self.resolve_address(address)?;
        if self.address_of(resolved) != Some(address) {
            return None;
        }
        match resolved {
            ResolvedDocAddress::Region {
                region,
                paragraph,
                pos,
                ..
            } => self
                .region(region)?
                .paragraphs()
                .get(paragraph)?
                .text()
                .object_at(pos),
            ResolvedDocAddress::Document { caret, .. } => {
                self.paragraph(caret.block).text().object_at(caret.pos)
            }
            ResolvedDocAddress::Cell { caret, .. } => {
                let cell = self
                    .block(caret.block)
                    .as_table()?
                    .cell_or_default(caret.row, caret.col);
                let (paragraph, byte) = cell.resolve_flat(caret.pos.0);
                cell.paras.get(paragraph)?.text.object_at(byte)
            }
            ResolvedDocAddress::Atomic { .. } => None,
        }
    }

    /// Announce a payload change at one exact body/cell object address. This is
    /// invalidation, not a history step. Only the addressed owning block and
    /// cell damage versions change; unknown IDs/addresses are version-silent.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a resolved cell address whose block is not a table.
    pub fn touch_object_at_address(&mut self, address: DocAddress, id: ObjectId) -> bool {
        if self
            .object_at_address(address)
            .is_none_or(|(found, _)| found != id)
        {
            return false;
        }
        match self.resolve_address(address) {
            Some(ResolvedDocAddress::Region {
                region, paragraph, ..
            }) => self.touch_region_object(region, paragraph, id),
            Some(ResolvedDocAddress::Document { caret, .. }) => self.touch_object(caret.block, id),
            Some(ResolvedDocAddress::Cell { caret, .. }) => {
                let mut cell = self
                    .block(caret.block)
                    .as_table()
                    .expect("resolved table")
                    .cell_or_default(caret.row, caret.col);
                let (paragraph, _) = cell.resolve_flat(caret.pos.0);
                if !cell.paras[paragraph].text.touch_object(id) {
                    return false;
                }
                self.write_cell(
                    caret.block,
                    CellAddr::new(caret.row, caret.col),
                    cell,
                    CellAnchorWrite::PreservePositions,
                )
            }
            _ => false,
        }
    }
}

/// A refusal from the native ordinary-object command boundary. Rejected
/// requests publish no source, selection or history changes. Finish active
/// input before retrying; native semantic fields retain their dedicated
/// validated producers instead of the ordinary payload-replacement command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocObjectError {
    /// The insertion selection is invalid or crosses native text stories.
    InvalidSelection,
    /// The exact address no longer identifies the expected original object.
    UnknownObject,
    /// Native semantic field payloads require their dedicated source commands.
    SemanticField,
    /// Finish composition or pointer input before issuing this command.
    InputBusy,
}
impl std::fmt::Display for DocObjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidSelection => "the insertion selection is invalid or crosses stories",
            Self::UnknownObject => "the address no longer holds the expected object",
            Self::SemanticField => "semantic field payloads use their dedicated commands",
            Self::InputBusy => "finish composition or pointer input first",
        })
    }
}
impl std::error::Error for DocObjectError {}
impl RichDocModel {
    /// Replace one ordinary object's immutable payload, retaining its original
    /// ObjectId, run/source formatting and reference boundaries. Equal Rc
    /// identity is a revision-silent no-op; semantic fields use their own API.
    pub fn replace_object_payload_at_address(
        &mut self,
        address: DocAddress,
        id: ObjectId,
        payload: Rc<dyn Any>,
    ) -> Result<bool, DocObjectError> {
        let (found, old) = self
            .object_at_address(address)
            .ok_or(DocObjectError::UnknownObject)?;
        if found != id {
            return Err(DocObjectError::UnknownObject);
        }
        if old.is::<fields::NativeFieldSource>() || payload.is::<fields::NativeFieldSource>() {
            return Err(DocObjectError::SemanticField);
        }
        if Rc::ptr_eq(&old, &payload) {
            return Ok(false);
        }
        Ok(self.replace_object_payload_in_story(address, id, payload))
    }
    pub(in crate::rich_doc) fn replace_object_payload_in_story(
        &mut self,
        address: DocAddress,
        object: ObjectId,
        payload: Rc<dyn Any>,
    ) -> bool {
        match self.resolve_address(address) {
            Some(ResolvedDocAddress::Document { caret, .. }) => {
                if !self
                    .para_mut(caret.block)
                    .text
                    .edit()
                    .replace_object_payload(object, payload)
                {
                    return false;
                }
                self.touch(caret.block);
                true
            }
            Some(ResolvedDocAddress::Cell { caret, .. }) => {
                let Some(table) = self.block(caret.block).as_table() else {
                    return false;
                };
                let mut cell = table.cell_or_default(caret.row, caret.col);
                let (paragraph, _) = cell.resolve_flat(caret.pos.0);
                if !cell.paras[paragraph]
                    .text
                    .replace_object_payload(object, payload)
                {
                    return false;
                }
                self.write_cell(
                    caret.block,
                    CellAddr::new(caret.row, caret.col),
                    cell,
                    CellAnchorWrite::PreservePositions,
                )
            }
            Some(ResolvedDocAddress::Region {
                region, paragraph, ..
            }) => self.replace_region_object_payload(region, paragraph, object, payload),
            _ => false,
        }
    }
}

impl RichDocModel {
    // The closed insertion producer alone applies typography to its new object.
    // Ordinary selection character commands still exclude opaque objects.
    fn set_inserted_object_style(&mut self, address: DocAddress, id: ObjectId, style: RichStyle) {
        assert_eq!(
            self.object_at_address(address).map(|(found, _)| found),
            Some(id)
        );
        match self.resolve_address(address).expect("new object address") {
            ResolvedDocAddress::Document { caret, .. } => {
                self.para_mut(caret.block).text.edit().set_style(
                    caret.pos..BytePos(caret.pos.0 + OBJECT_REPLACEMENT.len_utf8()),
                    style,
                );
                self.touch(caret.block);
            }
            ResolvedDocAddress::Cell { caret, .. } => {
                let mut cell = self
                    .block(caret.block)
                    .as_table()
                    .expect("new cell object")
                    .cell_or_default(caret.row, caret.col);
                let (paragraph, byte) = cell.resolve_flat(caret.pos.0);
                cell.paras[paragraph]
                    .text
                    .set_style(byte..BytePos(byte.0 + OBJECT_REPLACEMENT.len_utf8()), style);
                self.write_cell(
                    caret.block,
                    CellAddr::new(caret.row, caret.col),
                    cell,
                    CellAnchorWrite::PreservePositions,
                );
            }
            ResolvedDocAddress::Region {
                region,
                paragraph,
                pos,
                ..
            } => self.set_inserted_region_object_style(region, paragraph, pos, style),
            ResolvedDocAddress::Atomic { .. } => unreachable!("new inline object has a text story"),
        }
    }
}
