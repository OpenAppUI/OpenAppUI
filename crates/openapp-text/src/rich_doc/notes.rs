//! Native note semantics over the existing original-story storage and fields.
use super::*;
use std::collections::BTreeMap;

/// Stable note identity in one document. Its editable paragraphs use the same
/// original-story allocator, anchors, rich runs and mutation operations as other
/// native stories; a note is never a header/footer binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DocNoteId(pub(super) RegionId);
impl DocNoteId {
    /// Opaque stable source key; numeric equality grants no foreign authority.
    pub fn get(self) -> u64 {
        self.0.get()
    }
}
/// Scoped original note source. Snapshots retain identity; rich adoption mints
/// or deliberately moves the original graph rather than rebinding numeric IDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocNoteSource {
    pub(super) source: DocRegionSource,
}
impl DocNoteSource {
    /// Existing native editable story identity underlying this scoped note.
    pub fn region_id(&self) -> RegionId {
        self.source.id()
    }
    /// Native original identity, independent of page and continuation fragments.
    pub fn id(&self) -> DocNoteId {
        DocNoteId(self.source.id())
    }
}
/// Authored semantic placement class, independent of file-format identifiers. Footnotes reserve space on their accepted reference page; endnotes join the terminal note flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocNoteKind {
    /// Reserve space with the actual original reference page and continue in
    /// native source order when the note does not fit that physical page.
    Footnote,
    /// Flow at the document's retained native endnote placement boundary.
    Endnote,
}
/// Retained automatic note counter restart, resolved from accepted placements. This controls native counter evaluation; applications retain file-format admission and custom mark policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocNoteRestart {
    /// Count original references in document source order.
    #[default]
    Continuous,
    /// Restart at each original native section boundary.
    Section,
    /// Restart on each accepted physical reference page.
    Page,
}
/// One note kind's authored number picture and start/restart intent. The native counter owner resolves this retained configuration against original references and accepted page placements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocNoteNumbering {
    /// Positive first value; arithmetic overflow is an explicit layout refusal.
    pub start: u32,
    /// Existing native number picture; Auto selects decimal for notes.
    pub style: NumberStyle,
    /// Native original section/physical-page restart intent.
    pub restart: DocNoteRestart,
}
impl Default for DocNoteNumbering {
    fn default() -> Self {
        Self {
            start: 1,
            style: NumberStyle::Decimal,
            restart: DocNoteRestart::Continuous,
        }
    }
}
impl DocNoteNumbering {
    /// Construct retained native numbering, validated when published.
    pub fn new(start: u32, style: NumberStyle, restart: DocNoteRestart) -> Self {
        Self {
            start,
            style,
            restart,
        }
    }
}
/// Document-level placement for endnotes; file-format admission/mapping remains
/// application policy. Section mode uses native original section boundaries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocEndnotePlacement {
    /// After all original document body content.
    #[default]
    Document,
    /// At each original native section end.
    Section,
}
/// Native separator and inter-note spacing in document points. This is source
/// layout intent; applications own UI, styles and file-format defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DocNoteLayout {
    /// Separation between body ink and the note separator.
    pub body_gap: f32,
    /// Vector separator length, capped to available native story width.
    pub separator_length: f32,
    /// Native vector separator stroke width; zero omits its ink.
    pub separator_width: f32,
    /// Gap after separator ink and before the first note line.
    pub separator_gap: f32,
    /// Separation between distinct original notes.
    pub note_gap: f32,
    /// Native gap between the automatic mark and original rich note text.
    pub mark_gap: f32,
}
impl Default for DocNoteLayout {
    fn default() -> Self {
        Self {
            body_gap: 6.0,
            separator_length: 72.0,
            separator_width: 0.5,
            separator_gap: 4.0,
            note_gap: 4.0,
            mark_gap: 4.0,
        }
    }
}
impl DocNoteLayout {
    /// Construct complete native note spacing/ink intent, validated on publication.
    pub fn new(
        body_gap: f32,
        separator_length: f32,
        separator_width: f32,
        separator_gap: f32,
        note_gap: f32,
        mark_gap: f32,
    ) -> Self {
        Self {
            body_gap,
            separator_length,
            separator_width,
            separator_gap,
            note_gap,
            mark_gap,
        }
    }
    pub(super) fn valid(&self) -> bool {
        [
            self.body_gap,
            self.separator_length,
            self.separator_width,
            self.separator_gap,
            self.note_gap,
            self.mark_gap,
        ]
        .into_iter()
        .all(|x| x.is_finite() && x >= 0.0)
            && self.body_gap
                + self.separator_width
                + self.separator_gap
                + self.note_gap
                + self.mark_gap
                < f32::MAX
    }
}
/// Retained document-owned note counters and placement. Footnotes and endnotes
/// keep independent numbering; no rendered digits are stored in body source.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct DocNotePolicy {
    /// Original footnote numbering intent.
    pub footnotes: DocNoteNumbering,
    /// Original endnote numbering intent.
    pub endnotes: DocNoteNumbering,
    /// Document-wide endnote placement.
    pub endnote_placement: DocEndnotePlacement,
    /// Authored vector separator and spacing policy.
    pub layout: DocNoteLayout,
}
impl DocNotePolicy {
    /// Complete retained native counter/placement/spacing source.
    pub fn new(
        footnotes: DocNoteNumbering,
        endnotes: DocNoteNumbering,
        endnote_placement: DocEndnotePlacement,
        layout: DocNoteLayout,
    ) -> Self {
        Self {
            footnotes,
            endnotes,
            endnote_placement,
            layout,
        }
    }
}
/// A note source/edit/placement request refused before publication. The caller can inspect the cause without observing a partially inserted reference or a partially adopted source graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocNoteError {
    /// The scoped original is absent or belongs to another native document.
    ForeignSource,
    /// The selection is invalid, clamped or crosses native stories.
    InvalidSelection,
    /// A reference cannot be authored inside another note or running story.
    UnsupportedContext,
    /// Nested semantic note references are not valid rich note content.
    NestedNote,
    /// The same original note already has an original reference.
    MultipleReferences,
    /// Authored counters or geometric values are invalid.
    InvalidPolicy,
    /// A valid reference has no attached native body location.
    Orphan,
    /// Input, composition or gesture ownership prevents a safe publication.
    InputBusy,
    /// Explicit source retirement requires the native return-to-body choice.
    ActiveStory,
}
impl std::fmt::Display for DocNoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ForeignSource => "note source is missing or foreign",
            Self::InvalidSelection => "note reference selection is invalid",
            Self::UnsupportedContext => "note reference is unsupported in this story",
            Self::NestedNote => "nested note reference is unsupported",
            Self::MultipleReferences => "note source already has a reference",
            Self::InvalidPolicy => "invalid native note policy",
            Self::Orphan => "note source has no original reference",
            Self::InputBusy => "native note input is busy",
            Self::ActiveStory => "active note source needs explicit retirement",
        })
    }
}
impl std::error::Error for DocNoteError {}
#[derive(Clone, Debug, Default)]
pub(super) struct NoteStore {
    pub(super) entries: BTreeMap<DocNoteId, DocNoteKind>,
    pub(super) policy: DocNotePolicy,
}
impl RichDocModel {
    /// Complete authored note policy, independent of any generated page values.
    pub fn note_policy(&self) -> DocNotePolicy {
        self.notes.policy
    }
    /// Set native note source intent. Invalid policy is atomic and identical
    /// intent is revision-silent; existing original references/stories remain.
    pub fn set_note_policy(&mut self, value: DocNotePolicy) -> Result<bool, DocNoteError> {
        if value.footnotes.start == 0 || value.endnotes.start == 0 || !value.layout.valid() {
            return Err(DocNoteError::InvalidPolicy);
        }
        if self.notes.policy == value {
            return Ok(false);
        }
        self.notes.policy = value;
        self.version += 1;
        Ok(true)
    }
    /// All scoped original notes, including explicitly retained orphan content.
    /// Deleting a reference does not silently delete the note's rich source.
    pub fn note_sources(&self) -> Vec<DocNoteSource> {
        self.notes
            .entries
            .keys()
            .filter_map(|id| self.note_source(*id))
            .collect()
    }
    /// Read a current scoped original. Equal numeric keys in foreign models do
    /// not authorize mutation, attachment or source adoption.
    pub fn note_source(&self, id: DocNoteId) -> Option<DocNoteSource> {
        self.notes
            .entries
            .contains_key(&id)
            .then(|| self.region_source(id.0))
            .flatten()
            .map(|source| DocNoteSource { source })
    }
    /// Whether this exact original note remains owned by the receiving document.
    pub fn owns_note_source(&self, source: &DocNoteSource) -> bool {
        self.notes.entries.contains_key(&source.id()) && self.owns_region_source(&source.source)
    }
    /// Retained footnote/endnote class of one scoped original source.
    pub fn note_kind(&self, source: &DocNoteSource) -> Option<DocNoteKind> {
        self.owns_note_source(source)
            .then(|| self.notes.entries[&source.id()])
    }
    /// Borrow the rich original paragraphs. These are not generated pages,
    /// copied footer content or a second document model.
    pub fn note_paragraphs(&self, source: &DocNoteSource) -> Option<&[DocParagraph]> {
        self.owns_note_source(source)
            .then(|| self.region(source.id().0).map(DocRegion::paragraphs))
            .flatten()
    }
    /// Create an unreferenced original note. Restore/import code may populate
    /// the complete rich source before explicitly attaching its native reference.
    /// Orphan source is retained/readable but never painted as a running story.
    pub fn create_note(
        &mut self,
        kind: DocNoteKind,
        content: Vec<RegionParagraphContent>,
    ) -> Result<DocNoteSource, DocNoteError> {
        if content
            .iter()
            .flat_map(|p| p.text.objects())
            .any(|(_, _, p)| {
                p.downcast_ref::<fields::NativeFieldSource>()
                    .is_some_and(|f| matches!(f.kind(), DocFieldKind::NoteReference(_)))
            })
        {
            return Err(DocNoteError::NestedNote);
        }
        let region = self
            .create_region(content)
            .map_err(|_| DocNoteError::InvalidSelection)?;
        self.notes.entries.insert(DocNoteId(region), kind);
        self.version += 1;
        self.note_source(DocNoteId(region))
            .ok_or(DocNoteError::ForeignSource)
    }
    /// Create and attach one original note atomically through the existing
    /// native inline-object splice. Body/cell selection and rich note source
    /// remain owned by this same model/history. No app save/admission policy runs.
    pub fn insert_note(
        &mut self,
        selection: DocSelection,
        kind: DocNoteKind,
        content: Vec<RegionParagraphContent>,
    ) -> Result<(DocSelection, DocNoteSource), DocNoteError> {
        if matches!(selection.caret, DocAddress::Region { .. })
            || selection
                .anchor
                .is_some_and(|a| matches!(a, DocAddress::Region { .. }))
        {
            return Err(DocNoteError::UnsupportedContext);
        }
        let mut draft = self.clone();
        let source = draft.create_note(kind, content)?;
        let selection = draft.attach_note(selection, &source)?.0;
        *self = draft;
        Ok((selection, source))
    }
    /// Attach one scoped orphan original. A copied reference must go through
    /// native rich graph adoption; multiple original references are explicit refusal.
    pub fn attach_note(
        &mut self,
        selection: DocSelection,
        source: &DocNoteSource,
    ) -> Result<(DocSelection, ObjectId), DocNoteError> {
        if !self.owns_note_source(source) {
            return Err(DocNoteError::ForeignSource);
        }
        if matches!(selection.caret, DocAddress::Region { .. })
            || selection
                .anchor
                .is_some_and(|a| matches!(a, DocAddress::Region { .. }))
        {
            return Err(DocNoteError::UnsupportedContext);
        }
        if self.note_reference(source).is_ok() {
            return Err(DocNoteError::MultipleReferences);
        }
        self.insert_note_reference(selection, source)
            .map_err(|_| DocNoteError::InvalidSelection)
    }
    /// Bind an owned orphan note to one exact existing U+FFFC source scalar.
    /// Original text, scalar run/default attributes and anchors remain verbatim;
    /// no interactive insertion, grapheme restyling or construction Undo occurs.
    /// A repeated identical binding is quiet. Foreign sources, other objects,
    /// duplicate references and unsupported stories refuse before any mutation.
    pub fn bind_stored_note_reference(
        &mut self,
        mut address: DocAddress,
        source: &DocNoteSource,
    ) -> Result<ObjectId, DocNoteError> {
        if !self.owns_note_source(source) {
            return Err(DocNoteError::ForeignSource);
        }
        if matches!(address, DocAddress::Region { .. }) {
            return Err(DocNoteError::UnsupportedContext);
        }
        let resolved = self
            .resolve_address(address)
            .ok_or(DocNoteError::InvalidSelection)?;
        if self.address_of(resolved) != Some(address) {
            return Err(DocNoteError::InvalidSelection);
        }
        // Field slots have canonical downstream affinity; the original byte
        // and object identity are the binding, not a caller's visual caret side.
        match &mut address {
            DocAddress::Document { affinity, .. }
            | DocAddress::Cell { affinity, .. }
            | DocAddress::Region { affinity, .. } => *affinity = Affinity::Downstream,
        }
        match self.note_reference(source) {
            Ok(current) if current == address => {
                return self
                    .object_at_address(address)
                    .filter(|(_, payload)| {
                        payload
                            .downcast_ref::<fields::NativeFieldSource>()
                            .is_some_and(|field| field.matches_note_source(source))
                    })
                    .map(|(id, _)| id)
                    .ok_or(DocNoteError::InvalidSelection)
            }
            Ok(_) => return Err(DocNoteError::MultipleReferences),
            Err(DocNoteError::Orphan) => {}
            Err(error) => return Err(error),
        }
        if self.object_at_address(address).is_some() {
            return Err(DocNoteError::InvalidSelection);
        }
        let reference = self
            .note_identity(source.id())
            .ok_or(DocNoteError::ForeignSource)?;
        let payload: Rc<dyn std::any::Any> = Rc::new(fields::NativeFieldSource::stored_note(
            source.id(),
            reference,
        ));
        match resolved {
            ResolvedDocAddress::Document { caret, .. } => {
                let id = self
                    .para_mut(caret.block)
                    .text
                    .edit()
                    .bind_stored_object(caret.pos, payload)
                    .ok_or(DocNoteError::InvalidSelection)?;
                self.touch(caret.block);
                Ok(id)
            }
            ResolvedDocAddress::Cell { caret, .. } => {
                let table = self
                    .block(caret.block)
                    .as_table()
                    .ok_or(DocNoteError::InvalidSelection)?;
                let mut cell = table.cell_or_default(caret.row, caret.col);
                let (paragraph, pos) = cell.resolve_flat(caret.pos.0);
                let id = cell
                    .paras
                    .get_mut(paragraph)
                    .ok_or(DocNoteError::InvalidSelection)?
                    .text
                    .bind_stored_object(pos, payload)
                    .ok_or(DocNoteError::InvalidSelection)?;
                if !self.write_cell(
                    caret.block,
                    CellAddr::new(caret.row, caret.col),
                    cell,
                    CellAnchorWrite::PreservePositions,
                ) {
                    return Err(DocNoteError::InvalidSelection);
                }
                Ok(id)
            }
            _ => Err(DocNoteError::UnsupportedContext),
        }
    }

    /// Current original reference address, scanning the existing inline store.
    /// Physical repetitions (such as table headers) do not mint another reference.
    pub fn note_reference(&self, source: &DocNoteSource) -> Result<DocAddress, DocNoteError> {
        if !self.owns_note_source(source) {
            return Err(DocNoteError::ForeignSource);
        }
        let mut sources = self.all_native_field_sources().into_iter().filter(|f| {
            f.source.kind() == DocFieldKind::NoteReference(source.id())
                && f.source.reference_target(self).is_some_and(|t| t.is_ok())
        });
        let first = sources.next().ok_or(DocNoteError::Orphan)?;
        if sources.next().is_some() {
            return Err(DocNoteError::MultipleReferences);
        }
        Ok(first.address)
    }
    /// First canonical note-story insertion point, independent of page fragments.
    pub fn note_start(&self, source: &DocNoteSource) -> Result<DocAddress, DocNoteError> {
        let paragraphs = self
            .note_paragraphs(source)
            .ok_or(DocNoteError::ForeignSource)?;
        let block = paragraphs
            .first()
            .ok_or(DocNoteError::InvalidSelection)?
            .id();
        Ok(DocAddress::Region {
            region: source.id().0,
            block,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
    }
    pub(super) fn note_identity(&self, id: DocNoteId) -> Option<std::rc::Rc<()>> {
        self.note_source(id).map(|s| s.source.native_identity())
    }
    /// Explicitly retire a scoped note and all its original reference markers.
    /// Call through the editor's closed note command for one input-safe Undo.
    /// Ordinary deletion of a marker alone retains its source as an orphan.
    pub fn remove_note(&mut self, source: &DocNoteSource) -> Result<bool, DocNoteError> {
        if !self.owns_note_source(source) {
            return Err(DocNoteError::ForeignSource);
        }
        let mut draft = self.clone();
        let objects: Vec<_> = draft
            .all_native_field_sources()
            .into_iter()
            .filter(|f| {
                f.source.kind() == DocFieldKind::NoteReference(source.id())
                    && f.source.reference_target(&draft).is_some_and(|t| t.is_ok())
            })
            .map(|f| f.object)
            .collect();
        for object in objects {
            let at = draft
                .all_native_field_sources()
                .into_iter()
                .find(|field| field.object == object && field.source.matches_note_source(source))
                .map(|field| field.address)
                .ok_or(DocNoteError::InvalidSelection)?;
            let end = match at {
                DocAddress::Document {
                    block,
                    pos,
                    affinity,
                } => DocAddress::Document {
                    block,
                    pos: BytePos(pos.0 + OBJECT_REPLACEMENT.len_utf8()),
                    affinity,
                },
                DocAddress::Cell {
                    table,
                    row,
                    col,
                    pos,
                    affinity,
                } => DocAddress::Cell {
                    table,
                    row,
                    col,
                    pos: BytePos(pos.0 + OBJECT_REPLACEMENT.len_utf8()),
                    affinity,
                },
                _ => return Err(DocNoteError::UnsupportedContext),
            };
            draft
                .edit_text(
                    DocSelection {
                        caret: end,
                        anchor: Some(at),
                    },
                    DocTextEdit::DeleteBackward,
                )
                .ok_or(DocNoteError::InvalidSelection)?;
        }
        draft.notes.entries.remove(&source.id());
        if !draft.remove_region(source.id().0) {
            return Err(DocNoteError::ForeignSource);
        }
        *self = draft;
        Ok(true)
    }
}

impl RichDocModel {
    // One disposable walk over original reference order. The accepted field
    // producer supplies its already derived first placements once per batch;
    // scalar queries stop at their original target. No persistent counter or
    // source-address index is introduced alongside the native model/page plan.
    pub(crate) fn note_numbers(
        &self,
        stop: Option<DocNoteId>,
        first: &mut impl FnMut(&NativeNoteReference) -> Option<(usize, Option<BlockId>)>,
    ) -> Result<BTreeMap<DocNoteId, (u32, NumberStyle)>, crate::DocNoteLayoutError> {
        let references = self.native_note_references()?;
        let mut counts = BTreeMap::<(u8, Option<BlockId>, Option<usize>), u32>::new();
        let mut values = BTreeMap::new();
        for reference in references {
            let id = reference.source.id();
            let Some((page, section)) = first(&reference) else {
                continue;
            };
            let (kind, policy) = match reference.kind {
                DocNoteKind::Footnote => (0, self.notes.policy.footnotes),
                DocNoteKind::Endnote => (1, self.notes.policy.endnotes),
            };
            let key = match policy.restart {
                DocNoteRestart::Continuous => (kind, None, None),
                DocNoteRestart::Section => (kind, section, None),
                DocNoteRestart::Page => (kind, None, Some(page)),
            };
            let number = match counts.get(&key) {
                None => policy.start,
                Some(previous) => previous
                    .checked_add(1)
                    .ok_or(crate::DocNoteLayoutError::CounterOverflow { note: id })?,
            };
            counts.insert(key, number);
            values.insert(id, (number, policy.style));
            if stop == Some(id) {
                break;
            }
        }
        Ok(values)
    }
    pub(crate) fn note_number(
        &self,
        id: DocNoteId,
        first: &mut impl FnMut(DocAddress) -> Option<(usize, Option<BlockId>)>,
    ) -> Option<(u32, NumberStyle)> {
        self.note_numbers(Some(id), &mut |reference| first(reference.key.address))
            .ok()?
            .get(&id)
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn body(m: &RichDocModel, pos: usize) -> DocSelection {
        DocSelection::new(DocAddress::Document {
            block: m.paragraph(0).id(),
            pos: BytePos(pos),
            affinity: Affinity::Downstream,
        })
    }
    fn content(text: &str) -> Vec<RegionParagraphContent> {
        vec![RegionParagraphContent::default()
            .with_text(StyledString::with_text(text, RichStyle::plain()))]
    }
    #[test]
    fn g259_original_note_splice_delete_orphan_and_native_restore_preserve_identity() {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "body");
        let at = body(&m, 1);
        let (end, source) = m
            .insert_note(at, DocNoteKind::Footnote, content("rich original note"))
            .unwrap();
        assert_eq!(m.note_kind(&source), Some(DocNoteKind::Footnote));
        assert_eq!(
            m.note_paragraphs(&source).unwrap()[0].text().as_str(),
            "rich original note"
        );
        assert_eq!(
            m.field_at_address(at.caret),
            Some(DocFieldKind::NoteReference(source.id()))
        );
        assert_eq!(m.note_reference(&source), Ok(at.caret));
        assert!(m.attach_note(body(&m, 0), &source).is_err());
        assert_eq!(
            m.set_page_region(
                PageRegionRole::Footer,
                Some(PageRegionBinding::new(source.id().0))
            ),
            Err(RegionError::UnsupportedStory)
        );
        assert!(!m.remove_region(source.id().0));
        let snapshot = m.clone();
        let selection = DocSelection {
            caret: end.caret,
            anchor: Some(at.caret),
        };
        m.edit_text(selection, DocTextEdit::DeleteBackward).unwrap();
        assert_eq!(m.full_text(), "body");
        assert_eq!(m.note_reference(&source), Err(DocNoteError::Orphan));
        assert_eq!(
            m.note_paragraphs(&source).unwrap()[0].text().as_str(),
            "rich original note"
        );
        let revision = m.version();
        m.restore(&snapshot);
        assert!(m.version() > revision);
        assert!(m.owns_note_source(&source));
        assert_eq!(m.note_reference(&source), Ok(at.caret));
        assert!(m.remove_note(&source).unwrap());
        assert_eq!(m.full_text(), "body");
        assert!(m.note_sources().is_empty());
        m.restore(&snapshot);
        assert_eq!(m.note_sources(), vec![source]);
    }
    #[test]
    fn g259_foreign_keys_invalid_nested_and_duplicate_attachment_never_publish() {
        let mut a = RichDocModel::new();
        let mut b = RichDocModel::new();
        let foreign = a.create_note(DocNoteKind::Endnote, content("A")).unwrap();
        let local = b.create_note(DocNoteKind::Footnote, content("B")).unwrap();
        assert_eq!(foreign.id(), local.id());
        assert_ne!(foreign, local);
        let revision = b.version();
        assert_eq!(
            b.attach_note(body(&b, 0), &foreign),
            Err(DocNoteError::ForeignSource)
        );
        assert_eq!(b.version(), revision);
        assert!(b
            .insert_field_selection(body(&b, 0), DocFieldKind::NoteReference(foreign.id()))
            .is_err());
        assert_eq!(b.version(), revision);
        let at = body(&b, 0);
        b.attach_note(at, &local).unwrap();
        let nested = b.paragraph(0).text().clone();
        let revision = b.version();
        assert_eq!(
            b.create_note(
                DocNoteKind::Footnote,
                vec![RegionParagraphContent::default().with_text(nested)]
            ),
            Err(DocNoteError::NestedNote)
        );
        assert_eq!(b.version(), revision);
        let mut policy = b.note_policy();
        policy.footnotes.start = 0;
        assert_eq!(b.set_note_policy(policy), Err(DocNoteError::InvalidPolicy));
        assert_eq!(b.version(), revision);
        let source = b.create_region(content("running source")).unwrap();
        let regional = DocSelection::new(DocAddress::Region {
            region: source,
            block: b.region(source).unwrap().paragraphs()[0].id(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        });
        let revision = b.version();
        assert!(b
            .insert_note(regional, DocNoteKind::Footnote, content("nested"))
            .is_err());
        assert_eq!(b.version(), revision);
    }
}

#[derive(Clone)]
pub(super) struct DocClipNote {
    source: DocNoteSource,
    kind: DocNoteKind,
    pub(in crate::rich_doc) content: Vec<RegionParagraphContent>,
    targets: Vec<anchors::DocClipAnchor>,
    version: u64,
}
impl RichDocModel {
    pub(super) fn capture_clip_notes(&self, slice: &mut DocClipSlice) {
        let mut payloads: Vec<_> = slice.objects.iter().map(|(_, p)| p.clone()).collect();
        for (range, block) in &slice.atomics {
            if let Some(table) = block.as_table() {
                story_edit::visit_table_clip_objects(table, range.start, |_, _, _, payload| {
                    payloads.push(payload.clone())
                });
            }
        }
        let mut sources = BTreeMap::new();
        for payload in payloads {
            let Some(field) = payload.downcast_ref::<fields::NativeFieldSource>() else {
                continue;
            };
            let DocFieldKind::NoteReference(id) = field.kind() else {
                continue;
            };
            let Some(source) = self.note_source(id) else {
                continue;
            };
            if !field.matches_note_source(&source) {
                continue;
            }
            sources.insert(id, source);
        }
        slice.notes = sources
            .into_values()
            .filter_map(|source| {
                let kind = self.note_kind(&source)?;
                let context = self.styles.portable_defaults();
                let content = self
                    .note_paragraphs(&source)?
                    .iter()
                    .map(|paragraph| {
                        let mut formatting = paragraph.formatting().clone();
                        if formatting.document_defaults.is_none() {
                            formatting.document_defaults = Some(context.clone());
                        }
                        RegionParagraphContent {
                            formatting,
                            text: paragraph.text().copied_source(),
                            props: paragraph.props(),
                        }
                    })
                    .collect();
                Some(DocClipNote {
                    version: self.region(source.id().0)?.version(),
                    targets: self.capture_region_targets(source.id().0),
                    source,
                    kind,
                    content,
                })
            })
            .collect();
    }
    pub(super) fn adopt_clip_notes(
        &mut self,
        slice: &DocClipSlice,
        origin: anchors::ClipOrigin,
        mapping: &mut Vec<anchors::TargetAdoption>,
    ) {
        let end = origin.start + slice.text.len();
        let inside = |model: &Self, address| {
            origin
                .story
                .offset(model, address)
                .is_some_and(|byte| byte >= origin.start && byte < end)
        };
        let mut adopted = Vec::new();
        for captured in &slice.notes {
            let fields = self.all_native_field_sources();
            let incoming: Vec<_> = fields
                .iter()
                .filter(|field| {
                    inside(self, field.address)
                        && field.source.matches_note_source(&captured.source)
                })
                .map(|field| (field.address, field.object))
                .collect();
            if incoming.is_empty() {
                continue;
            }
            let reusable = self.owns_note_source(&captured.source)
                && self
                    .region(captured.source.id().0)
                    .is_some_and(|region| region.version() == captured.version)
                && self.note_kind(&captured.source) == Some(captured.kind)
                && !fields.iter().any(|field| {
                    !inside(self, field.address)
                        && field.source.matches_note_source(&captured.source)
                });
            // A cut/move reuses its now-orphan original. An ordinary copy or
            // foreign paste adopts the full original graph once per reference.
            for (object_index, (address, object)) in incoming.into_iter().enumerate() {
                let reuse = reusable && object_index == 0;
                let source = if reuse {
                    captured.source.clone()
                } else {
                    match self.create_note(captured.kind, captured.content.clone()) {
                        Ok(source) => source,
                        // A captured note is valid by construction; a refusal here is a
                        // bug to report, never a reason to abort the whole paste.
                        Err(error) => {
                            log::warn!("rich doc paste: a captured note could not be re-created ({error}); its reference keeps the original source");
                            continue;
                        }
                    }
                };
                assert!(
                    self.object_at_address(address)
                        .is_some_and(|(id, _)| id == object),
                    "pasted original reference remains at its exact source slot"
                );
                if !reuse {
                    let current = self
                        .native_field_source_at(address)
                        .expect("native reference payload");
                    assert!(self.replace_native_reference_payload(
                        address,
                        std::rc::Rc::new(current.rebind_note(&source))
                    ));
                    mapping.extend(
                        self.adopt_region_targets(&captured.targets, source.id().0)
                            .expect("captured native note targets remain exact"),
                    );
                    adopted.push(source.id().0);
                }
            }
        }
        for region in adopted {
            self.remap_region_targets(region, mapping);
        }
    }
}

#[cfg(test)]
mod clipboard_tests {
    use super::*;
    fn at(m: &RichDocModel, pos: usize) -> DocAddress {
        DocAddress::Document {
            block: m.paragraph(0).id(),
            pos: BytePos(pos),
            affinity: Affinity::Downstream,
        }
    }
    fn fixture() -> (RichDocModel, DocNoteSource, DocClipSlice) {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "body");
        let target = at(&m, 0);
        let (_, source) = m
            .insert_note(
                DocSelection::new(target),
                DocNoteKind::Footnote,
                vec![RegionParagraphContent::default()
                    .with_text(StyledString::with_text("original note", RichStyle::plain()))],
            )
            .unwrap();
        let start = m.note_start(&source).unwrap();
        let anchor = m.create_bookmark("inside note", start).unwrap();
        m.insert_field_selection(
            DocSelection::new(start),
            DocFieldKind::PageReference(anchor),
        )
        .unwrap();
        let clip = m
            .slice_selection(DocSelection {
                caret: at(&m, OBJECT_REPLACEMENT.len_utf8()),
                anchor: Some(target),
            })
            .unwrap();
        assert!(clip.has_notes());
        (m, source, clip)
    }
    #[test]
    fn g259_partial_marker_copy_adopts_note_and_internal_targets_once_without_mutating_original() {
        let (mut m, original, clip) = fixture();
        let original_text = m.note_paragraphs(&original).unwrap()[0]
            .text()
            .as_str()
            .to_owned();
        let end = m.paragraph(0).len().0;
        m.paste_selection(DocSelection::new(at(&m, end)), &clip)
            .unwrap();
        assert_eq!(m.note_sources().len(), 2);
        let copied = m
            .note_sources()
            .into_iter()
            .find(|source| source != &original)
            .unwrap();
        assert_ne!(copied.id(), original.id());
        assert_eq!(
            m.note_paragraphs(&copied).unwrap()[0].text().as_str(),
            original_text
        );
        assert_ne!(
            m.note_paragraphs(&copied).unwrap()[0].id(),
            m.note_paragraphs(&original).unwrap()[0].id()
        );
        let inside = m.note_start(&copied).unwrap();
        assert!(
            matches!(m.field_reference_target(inside),Some(Ok(DocAddress::Region{region,..}))if region==copied.id().0)
        );
        assert!(m.note_reference(&copied).is_ok());
        assert!(m.note_reference(&original).is_ok());
        assert_eq!(
            m.note_paragraphs(&original).unwrap()[0].text().as_str(),
            original_text
        );
    }
    #[test]
    fn g259_foreign_clip_adopts_complete_note_graph_despite_equal_numeric_source_key() {
        let (_original, source, clip) = fixture();
        let mut destination = RichDocModel::new();
        let collision = destination
            .create_note(DocNoteKind::Endnote, Vec::new())
            .unwrap();
        assert_eq!(collision.id(), source.id());
        assert_ne!(collision, source);
        destination
            .paste_selection(DocSelection::new(at(&destination, 0)), &clip)
            .unwrap();
        let adopted = destination
            .note_sources()
            .into_iter()
            .find(|s| s != &collision)
            .unwrap();
        assert_ne!(adopted.id(), source.id());
        assert!(destination.note_reference(&adopted).is_ok());
        assert!(
            matches!(destination.field_reference_target(destination.note_start(&adopted).unwrap()),Some(Ok(DocAddress::Region{region,..}))if region==adopted.id().0)
        );
        assert_eq!(
            destination.note_reference(&collision),
            Err(DocNoteError::Orphan)
        );
    }
    #[test]
    fn g259_cut_move_reuses_only_an_unchanged_owned_orphan() {
        let (mut m, source, clip) = fixture();
        let start = at(&m, 0);
        let end = at(&m, OBJECT_REPLACEMENT.len_utf8());
        m.edit_text(
            DocSelection {
                caret: end,
                anchor: Some(start),
            },
            DocTextEdit::DeleteBackward,
        )
        .unwrap();
        assert_eq!(m.note_reference(&source), Err(DocNoteError::Orphan));
        m.paste_selection(DocSelection::new(at(&m, 2)), &clip)
            .unwrap();
        assert_eq!(m.note_sources(), vec![source.clone()]);
        assert_eq!(m.note_reference(&source), Ok(at(&m, 2)));
        let regional = m.note_start(&source).unwrap();
        let version = m.version();
        assert!(m
            .paste_selection(DocSelection::new(regional), &clip)
            .is_none());
        assert_eq!(m.version(), version);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoteReferenceOwner {
    Body {
        block: BlockId,
        byte: usize,
    },
    Cell {
        table: BlockId,
        row: usize,
        col: usize,
        paragraph: usize,
        byte: usize,
    },
}
#[derive(Clone)]
pub(crate) struct NativeNoteReference {
    pub(crate) source: DocNoteSource,
    pub(crate) kind: DocNoteKind,
    pub(crate) key: crate::doc_layout::fields::FieldSlotKey,
    pub(crate) payload: std::rc::Rc<dyn std::any::Any>,
    pub(crate) owner: NoteReferenceOwner,
}
#[cfg(test)]
thread_local! {
    /// How often [`RichDocModel::field_facts`] answered from what it kept.
    static FIELD_FACTS_KEPT: core::cell::Cell<u64> = const { core::cell::Cell::new(0) };
}

/// The two things page preparation asks of the whole document before it
/// looks at anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FieldFacts {
    /// Whether the note references are a valid set.
    pub(crate) notes: Result<(), crate::DocNoteLayoutError>,
    /// Whether the body or a prepared story holds a native field.
    pub(crate) prepared_fields: bool,
}

impl RichDocModel {
    /// [`FieldFacts`] of the document as it stands. Both are walks over every
    /// paragraph and cell, and every geometry query prepares pages, several
    /// times between two edits; so the answer is kept until the document's
    /// version moves. The note list itself is not kept.
    pub(crate) fn field_facts(&self) -> FieldFacts {
        let walk = || FieldFacts {
            notes: self.native_note_references().map(|_| ()),
            prepared_fields: !self.native_field_sources().is_empty(),
        };
        if let Some((version, facts)) = self.field_facts.get() {
            if version == self.version {
                #[cfg(test)]
                FIELD_FACTS_KEPT.with(|kept| kept.set(kept.get() + 1));
                // Every unit test checks the kept answer against the walk,
                // so an edit that left the version alone cannot hide.
                #[cfg(test)]
                assert_eq!(facts, walk(), "field facts kept past an edit");
                return facts;
            }
        }
        let facts = walk();
        self.field_facts.set(Some((self.version, facts)));
        facts
    }

    // One disposable semantic graph validation/derivation per preparation.
    // No address tracker, model clock or copied note text is retained here.
    pub(crate) fn native_note_references(
        &self,
    ) -> Result<Vec<NativeNoteReference>, crate::DocNoteLayoutError> {
        let mut seen = std::collections::BTreeSet::new();
        let mut result = Vec::new();
        for field in self.all_native_field_sources() {
            let DocFieldKind::NoteReference(note) = field.source.kind() else {
                continue;
            };
            let error = |reason| crate::DocNoteLayoutError::Source { note, reason };
            let source = self
                .note_source(note)
                .ok_or_else(|| error(DocNoteError::ForeignSource))?;
            if !field.source.matches_note_source(&source) {
                return Err(error(DocNoteError::ForeignSource));
            }
            if !seen.insert(note) {
                return Err(error(DocNoteError::MultipleReferences));
            }
            let resolved = self
                .resolve_address(field.address)
                .filter(|resolved| self.address_of(*resolved) == Some(field.address))
                .ok_or_else(|| error(DocNoteError::InvalidSelection))?;
            let owner = match resolved {
                ResolvedDocAddress::Document { caret, .. } => NoteReferenceOwner::Body {
                    block: self.block(caret.block).id(),
                    byte: caret.pos.0,
                },
                ResolvedDocAddress::Cell { caret, .. } => {
                    let table = self
                        .block(caret.block)
                        .as_table()
                        .ok_or_else(|| error(DocNoteError::InvalidSelection))?;
                    let cell = table.cell_or_default(caret.row, caret.col);
                    let (paragraph, byte) = cell.resolve_flat(caret.pos.0);
                    NoteReferenceOwner::Cell {
                        table: table.id(),
                        row: caret.row as usize,
                        col: caret.col as usize,
                        paragraph,
                        byte: byte.0,
                    }
                }
                _ => return Err(error(DocNoteError::UnsupportedContext)),
            };
            let kind = self
                .note_kind(&source)
                .ok_or_else(|| error(DocNoteError::ForeignSource))?;
            result.push(NativeNoteReference {
                source,
                kind,
                key: crate::doc_layout::fields::FieldSlotKey {
                    address: field.address,
                    object: field.object,
                },
                payload: field.payload,
                owner,
            });
        }
        Ok(result)
    }
    /// Distinct running and attached note originals eligible for native preparation.
    /// Retained orphan sources remain readable but have no physical occurrence.
    pub fn prepared_story_sources(&self) -> Vec<RegionId> {
        let mut sources = self.page_region_sources();
        if let Ok(notes) = self.native_note_references() {
            sources.extend(notes.into_iter().map(|r| r.source.id().0));
        }
        sources.sort_unstable();
        sources.dedup();
        sources
    }
}

#[cfg(test)]
mod field_facts_checks {
    use super::*;
    use crate::{Affinity, AnchorGravity, BytePos, DocCaret, DocSelection, ResolvedDocAddress};

    fn kept() -> u64 {
        FIELD_FACTS_KEPT.with(core::cell::Cell::get)
    }

    /// The facts are walked once per document version: asking again between
    /// edits answers from what was kept, and an edit, a restore and a clone
    /// each answer for their own content.
    #[test]
    fn field_facts_are_walked_once_a_version() {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "target");
        let before = kept();
        let plain = model.field_facts();
        assert_eq!(plain.notes, Ok(()));
        assert!(!plain.prepared_fields);
        assert_eq!(kept(), before, "the first answer is a walk");
        assert_eq!(model.field_facts(), plain);
        assert_eq!(model.field_facts(), plain);
        assert_eq!(kept(), before + 2, "asking again does not walk");

        let snapshot = model.clone();
        let at = model
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 0,
                    pos: BytePos(0),
                },
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let target = model.create_anchor(at, AnchorGravity::After).unwrap();
        model
            .insert_page_reference_selection(
                DocSelection {
                    caret: at,
                    anchor: None,
                },
                target,
                crate::DocPageReferenceDisplay::Relative,
                None,
            )
            .unwrap();
        let before = kept();
        assert!(model.field_facts().prepared_fields, "the edit is seen");
        assert_eq!(kept(), before, "an edit walks again");
        // The clone taken before the edit still answers for its own text.
        assert!(!snapshot.field_facts().prepared_fields);

        model.restore(&snapshot);
        let before = kept();
        assert!(!model.field_facts().prepared_fields, "the restore is seen");
        assert_eq!(kept(), before, "a restore walks again");
    }
}

#[cfg(test)]
mod numbering_walk_controls {
    use super::*;
    #[test]
    fn g259_native_counter_walk_visits_each_original_once_and_scalar_stops_at_target() {
        let mut model = RichDocModel::new();
        let mut originals = Vec::new();
        for _ in 0..200 {
            let at = DocSelection::new(DocAddress::Document {
                block: model.paragraph(0).id(),
                pos: model.paragraph(0).len(),
                affinity: Affinity::Downstream,
            });
            originals.push(
                model
                    .insert_note(at, DocNoteKind::Footnote, Vec::new())
                    .unwrap()
                    .1,
            );
        }
        let mut visits = 0;
        let values = model
            .note_numbers(None, &mut |_| {
                visits += 1;
                Some((0, None))
            })
            .unwrap();
        assert_eq!(visits, 200);
        assert_eq!(values.len(), 200);
        for (i, source) in originals.iter().enumerate() {
            assert_eq!(values[&source.id()].0, i as u32 + 1);
        }
        let mut visits = 0;
        let value = model
            .note_number(originals[100].id(), &mut |_| {
                visits += 1;
                Some((0, None))
            })
            .unwrap();
        assert_eq!(value.0, 101);
        assert_eq!(visits, 101);
    }
}
