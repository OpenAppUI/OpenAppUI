//! Immutable native field semantics in the existing original inline-object store.
//! Page values and metrics belong to the accepted native preparation.
use super::*;
use std::{fmt, rc::Rc};

/// Semantic intent of one native inline field; never mutable rendered digits.
/// Page values are resolved from accepted preparation and current physical occurrences; the
/// original inline object retains only this semantic intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocFieldKind {
    /// The physical printed page containing this actual field occurrence.
    PageNumber,
    /// The number of pages in the accepted native print preparation.
    TotalPages,
    /// The printed page containing an existing registered native anchor.
    PageReference(AnchorId),
    /// Automatic mark referencing one scoped original footnote/endnote story.
    NoteReference(crate::DocNoteId),
}
/// Retained native number-picture intent. Default preserves the established
/// kind-specific behavior (printed PAGE/PAGEREF, decimal physical totals).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DocFieldNumberFormat {
    /// Preserve the field kind's historical default.
    #[default]
    Default,
    /// Use one existing native numeric picture.
    Fixed(NumberStyle),
    /// For an opted-in TotalPages source, inherit this actual occurrence's
    /// accepted printed section style while retaining the physical total.
    OccurrencePrintedStyle,
}
impl From<Option<NumberStyle>> for DocFieldNumberFormat {
    fn from(value: Option<NumberStyle>) -> Self {
        value.map_or(Self::Default, Self::Fixed)
    }
}
openapp_geo::reflexive_eq!(DocFieldNumberFormat);
/// Semantic presentation of the existing native page-reference field. Relative
/// display is resolved independently at each accepted physical occurrence, with
/// the same target provenance, printed counters and native field reservations.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DocPageReferenceDisplay {
    /// Show the target's printed page number using its native number picture.
    #[default]
    Number,
    /// Show localized above/below on the same physical page, otherwise a page phrase.
    Relative,
}
openapp_geo::reflexive_eq!(DocPageReferenceDisplay);

/// Retained interaction intent for one native page-reference field. Plain keeps
/// ordinary editing behavior. Hyperlink additionally permits native navigation,
/// accessibility activation and PDF links when the target has a valid placement.
/// The application continues to own file admission and external URL policy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DocFieldInteraction {
    /// Ordinary editable field, without navigation or PDF link annotation.
    #[default]
    Plain,
    /// Native navigation/AX activation and internal PDF destination link.
    Hyperlink,
}
/// Complete stored options of a native page reference. Apps map file switches
/// to this native value; the framework retains no file or URL policy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocPageReferenceOptions {
    /// Number or relative location display.
    pub display: DocPageReferenceDisplay,
    /// Native number picture; None follows the printed page format.
    pub number_format: Option<NumberStyle>,
    /// Explicit native activation intent; existing constructors default Plain.
    pub interaction: DocFieldInteraction,
}

impl DocPageReferenceOptions {
    /// This value with [`Self::display`] set to `display`.
    #[must_use]
    pub fn with_display(mut self, display: DocPageReferenceDisplay) -> Self {
        self.display = display;
        self
    }

    /// This value with [`Self::number_format`] set to `number_format`.
    #[must_use]
    pub fn with_number_format(mut self, number_format: Option<NumberStyle>) -> Self {
        self.number_format = number_format;
        self
    }

    /// This value with [`Self::interaction`] set to `interaction`.
    #[must_use]
    pub fn with_interaction(mut self, interaction: DocFieldInteraction) -> Self {
        self.interaction = interaction;
        self
    }
}
openapp_geo::reflexive_eq!(DocFieldInteraction);
openapp_geo::reflexive_eq!(DocPageReferenceOptions);
/// A source command refused before any native object/anchor identity is minted.
/// Invalid selections and unknown page-reference anchors are rejected before either an object
/// identity or a supporting anchor is allocated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldInsertError {
    /// Endpoints are invalid, clamped or unsupported by one native object splice.
    InvalidSelection,
    /// No current original anchor record has this document-scoped identity.
    UnknownReference,
    /// Composition or a live editor gesture owns input.
    InputBusy,
}
impl fmt::Display for FieldInsertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidSelection => "field requires one exact native text selection",
            Self::UnknownReference => "field reference anchor is not registered",
            Self::InputBusy => "field input is busy",
        })
    }
}
impl std::error::Error for FieldInsertError {}
openapp_geo::reflexive_eq!(DocFieldKind);
openapp_geo::reflexive_eq!(FieldInsertError);

/// One immutable payload, retained by the SAME existing ObjectId/clipboard.
/// Original record provenance prevents equal u64 anchors in another document
/// from impersonating the copied reference's actual original record.
#[derive(Clone, Debug)]
pub(crate) struct NativeFieldSource {
    kind: DocFieldKind,
    reference: Option<Rc<()>>,
    unresolved: Option<DocReferenceProvenance>,
    number_format: DocFieldNumberFormat,
    reference_display: DocPageReferenceDisplay,
    interaction: DocFieldInteraction,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NativeFieldReferenceError {
    Missing,
    Foreign,
    Detached,
}
impl NativeFieldSource {
    pub(in crate::rich_doc) fn stored_note(note: crate::DocNoteId, reference: Rc<()>) -> Self {
        Self {
            kind: DocFieldKind::NoteReference(note),
            reference: Some(reference),
            unresolved: None,
            number_format: Default::default(),
            reference_display: Default::default(),
            interaction: DocFieldInteraction::Hyperlink,
        }
    }

    pub(in crate::rich_doc) fn matches_note_source(&self, source: &crate::DocNoteSource) -> bool {
        self.kind == DocFieldKind::NoteReference(source.id())
            && self
                .reference
                .as_ref()
                .is_some_and(|identity| Rc::ptr_eq(identity, &source.source.native_identity()))
    }
    pub(in crate::rich_doc) fn rebind_note(&self, source: &crate::DocNoteSource) -> Self {
        let mut value = self.clone();
        value.kind = DocFieldKind::NoteReference(source.id());
        value.reference = Some(source.source.native_identity());
        value.unresolved = None;
        value
    }

    pub(crate) fn kind(&self) -> DocFieldKind {
        self.kind
    }
    pub(crate) fn number_format(&self) -> Option<NumberStyle> {
        match self.number_format {
            DocFieldNumberFormat::Fixed(style) => Some(style),
            _ => None,
        }
    }
    pub(crate) fn number_intent(&self) -> DocFieldNumberFormat {
        self.number_format
    }
    pub(in crate::rich_doc) fn restored_reference(
        id: AnchorId,
        reference: Option<Rc<()>>,
        unresolved: Option<DocReferenceProvenance>,
        number_format: Option<NumberStyle>,
    ) -> Self {
        Self {
            kind: DocFieldKind::PageReference(id),
            reference,
            unresolved,
            number_format: number_format.into(),
            reference_display: Default::default(),
            interaction: Default::default(),
        }
    }
    pub(in crate::rich_doc) fn with_interaction(mut self, value: DocFieldInteraction) -> Self {
        self.interaction = value;
        self
    }
    pub(crate) fn reference_display(&self) -> DocPageReferenceDisplay {
        self.reference_display
    }
    pub(in crate::rich_doc) fn with_reference_display(
        mut self,
        value: DocPageReferenceDisplay,
    ) -> Self {
        self.reference_display = value;
        self
    }
    pub(in crate::rich_doc) fn stored_target(
        &self,
        model: &RichDocModel,
    ) -> DocStoredReferenceTarget {
        let DocFieldKind::PageReference(id) = self.kind else {
            unreachable!("reference graph filters native reference fields");
        };
        match self.unresolved {
            Some(DocReferenceProvenance::Missing) => {
                return DocStoredReferenceTarget::Missing(id.get())
            }
            Some(DocReferenceProvenance::Foreign) => {
                return DocStoredReferenceTarget::Foreign(id.get())
            }
            None => {}
        }
        match model.anchors.reference_identity(id) {
            None => DocStoredReferenceTarget::Missing(id.get()),
            Some(current)
                if self
                    .reference
                    .as_ref()
                    .is_some_and(|source| Rc::ptr_eq(source, &current)) =>
            {
                DocStoredReferenceTarget::Anchor(id.get())
            }
            Some(_) => DocStoredReferenceTarget::Foreign(id.get()),
        }
    }
    // Rebind only a copied field whose original scoped record was captured in
    // this SAME immutable clipboard fragment. Equal numeric IDs are insufficient.
    pub(in crate::rich_doc) fn remap_copied_reference(
        &self,
        mapping: &[(AnchorId, Rc<()>, AnchorId, Rc<()>)],
    ) -> Option<Self> {
        let DocFieldKind::PageReference(id) = self.kind else {
            return None;
        };
        if self.unresolved.is_some() {
            return None;
        }
        let original = self.reference.as_ref()?;
        let (_, _, target, identity) = mapping
            .iter()
            .find(|(source, identity, _, _)| *source == id && Rc::ptr_eq(original, identity))?;
        let mut value = self.clone();
        value.kind = DocFieldKind::PageReference(*target);
        value.reference = Some(identity.clone());
        value.unresolved = None;
        Some(value)
    }
    /// Native ownership only; actual placement/unplaced/ambiguous failures stay
    /// in the final preparation. This never guesses or computes a page number.
    pub(crate) fn reference_target(
        &self,
        model: &RichDocModel,
    ) -> Option<Result<DocAddress, NativeFieldReferenceError>> {
        if let DocFieldKind::NoteReference(id) = self.kind {
            return Some((|| {
                let identity = model
                    .note_identity(id)
                    .ok_or(NativeFieldReferenceError::Missing)?;
                if !self
                    .reference
                    .as_ref()
                    .is_some_and(|stored| Rc::ptr_eq(stored, &identity))
                {
                    return Err(NativeFieldReferenceError::Foreign);
                }
                let source = model
                    .note_source(id)
                    .ok_or(NativeFieldReferenceError::Missing)?;
                model
                    .note_start(&source)
                    .map_err(|_| NativeFieldReferenceError::Detached)
            })());
        }
        let DocFieldKind::PageReference(id) = self.kind else {
            return None;
        };
        if let Some(provenance) = self.unresolved {
            return Some(Err(match provenance {
                DocReferenceProvenance::Missing => NativeFieldReferenceError::Missing,
                DocReferenceProvenance::Foreign => NativeFieldReferenceError::Foreign,
            }));
        }
        Some((|| {
            let current = model
                .anchors
                .reference_identity(id)
                .ok_or(NativeFieldReferenceError::Missing)?;
            if !self
                .reference
                .as_ref()
                .is_some_and(|original| Rc::ptr_eq(original, &current))
            {
                return Err(NativeFieldReferenceError::Foreign);
            }
            model
                .reference_target(id)
                .map_err(|_| NativeFieldReferenceError::Detached)
        })())
    }
}
/// One eligibility boundary for the existing native run vote/rewrite/sample
/// collector. Semantic field placeholders carry text style; ordinary objects
/// keep their existing exclusion and immutable payload identity.
pub(super) fn ordinary_object_positions(text: &StyledString) -> Vec<usize> {
    text.objects()
        .filter(|(_, _, payload)| !payload.is::<NativeFieldSource>())
        .map(|(_, byte, _)| byte.0)
        .collect()
}
/// Disposable original-source attribution for one native preparation request.
/// Uses existing DocAddress/ObjectId/payload identity; never a page instance.
pub(crate) struct NativeFieldSourceEntry {
    pub(crate) address: DocAddress,
    pub(crate) object: crate::ObjectId,
    pub(crate) payload: Rc<dyn std::any::Any>,
    pub(crate) source: NativeFieldSource,
}
impl NativeFieldSourceEntry {
    pub(crate) fn matches(
        &self,
        address: DocAddress,
        object: crate::ObjectId,
        payload: &Rc<dyn std::any::Any>,
    ) -> bool {
        self.address == address && self.object == object && Rc::ptr_eq(&self.payload, payload)
    }
}
fn collect_native_fields(
    text: &StyledString,
    address: impl Fn(BytePos) -> DocAddress,
    out: &mut Vec<NativeFieldSourceEntry>,
) {
    for (object, byte, payload) in text.objects() {
        let Some(source) = payload.downcast_ref::<NativeFieldSource>().cloned() else {
            continue;
        };
        out.push(NativeFieldSourceEntry {
            address: address(byte),
            object,
            payload,
            source,
        });
    }
}

impl RichDocModel {
    /// Insert a semantic field through the existing exact inline-object splice.
    /// A known detached anchor is permitted and remains explicitly unresolved.
    /// Unknown anchors refuse before allocating the immutable object payload.
    pub fn insert_field_selection(
        &mut self,
        selection: DocSelection,
        kind: DocFieldKind,
    ) -> Result<(DocSelection, crate::ObjectId), FieldInsertError> {
        self.insert_formatted_field_selection(selection, kind, None)
    }
    /// Insert a semantic field with an optional native number-picture override.
    /// PAGE/PAGEREF otherwise inherit their actual printed page counter format;
    /// NUMPAGES stays the physical total and defaults to decimal.
    pub fn insert_formatted_field_selection(
        &mut self,
        selection: DocSelection,
        kind: DocFieldKind,
        number_format: Option<NumberStyle>,
    ) -> Result<(DocSelection, crate::ObjectId), FieldInsertError> {
        self.insert_field_options(
            selection,
            kind,
            number_format,
            DocPageReferenceDisplay::Number,
        )
    }
    /// Insert the SAME native reference object with numeric or relative display.
    /// Its original anchor provenance remains scoped; labels and varying widths
    /// are derived by accepted preparation, never written into document text.
    pub fn insert_page_reference_selection(
        &mut self,
        selection: DocSelection,
        target: AnchorId,
        display: DocPageReferenceDisplay,
        number_format: Option<NumberStyle>,
    ) -> Result<(DocSelection, crate::ObjectId), FieldInsertError> {
        self.insert_page_reference_with_options(
            selection,
            target,
            DocPageReferenceOptions {
                display,
                number_format,
                interaction: Default::default(),
            },
        )
    }
    fn insert_field_options(
        &mut self,
        selection: DocSelection,
        kind: DocFieldKind,
        number_format: Option<NumberStyle>,
        reference_display: DocPageReferenceDisplay,
    ) -> Result<(DocSelection, crate::ObjectId), FieldInsertError> {
        let reference = match kind {
            DocFieldKind::PageReference(id) => Some(
                self.anchors
                    .reference_identity(id)
                    .ok_or(FieldInsertError::UnknownReference)?,
            ),
            // Note attachment requires its scoped original source, never a
            // copyable numeric key supplied through the generic field API.
            DocFieldKind::NoteReference(_) => return Err(FieldInsertError::InvalidSelection),
            _ => None,
        };
        self.insert_object_selection(
            selection,
            Rc::new(NativeFieldSource {
                kind,
                reference,
                unresolved: None,
                number_format: number_format.into(),
                reference_display,
                interaction: if matches!(kind, DocFieldKind::NoteReference(_)) {
                    DocFieldInteraction::Hyperlink
                } else {
                    Default::default()
                },
            }),
        )
        .ok_or(FieldInsertError::InvalidSelection)
    }
    /// Insert a reference with complete retained native options through the
    /// same source splice; target provenance is checked before allocation.
    pub fn insert_page_reference_with_options(
        &mut self,
        selection: DocSelection,
        target: AnchorId,
        options: DocPageReferenceOptions,
    ) -> Result<(DocSelection, crate::ObjectId), FieldInsertError> {
        let reference = Some(
            self.anchors
                .reference_identity(target)
                .ok_or(FieldInsertError::UnknownReference)?,
        );
        self.insert_object_selection(
            selection,
            Rc::new(NativeFieldSource {
                kind: DocFieldKind::PageReference(target),
                reference,
                unresolved: None,
                number_format: options.number_format.into(),
                reference_display: options.display,
                interaction: options.interaction,
            }),
        )
        .ok_or(FieldInsertError::InvalidSelection)
    }
    /// Whether this exact original semantic reference admits native activation.
    /// Notes and page references share retained proof and interaction intent;
    /// foreign, detached, plain and non-reference fields are not interactive.
    pub fn field_reference_is_interactive(&self, address: DocAddress) -> bool {
        self.native_field_source_at(address).is_some_and(|source| {
            source.interaction == DocFieldInteraction::Hyperlink
                && source
                    .reference_target(self)
                    .is_some_and(|target| target.is_ok())
        })
    }
    /// Complete stored source intent; None means another kind of object/field.
    pub fn page_reference_options(&self, address: DocAddress) -> Option<DocPageReferenceOptions> {
        let source = self.native_field_source_at(address)?;
        matches!(source.kind, DocFieldKind::PageReference(_)).then_some(DocPageReferenceOptions {
            display: source.reference_display,
            number_format: source.number_format(),
            interaction: source.interaction,
        })
    }
    /// Update the same immutable payload without replacing ObjectId or styles.
    pub fn set_page_reference_options(
        &mut self,
        address: DocAddress,
        options: DocPageReferenceOptions,
    ) -> Result<bool, FieldInsertError> {
        let previous = self
            .page_reference_options(address)
            .ok_or(FieldInsertError::InvalidSelection)?;
        if previous == options {
            return Ok(false);
        }
        let mut source = self
            .native_field_source_at(address)
            .ok_or(FieldInsertError::InvalidSelection)?;
        source.reference_display = options.display;
        source.number_format = options.number_format.into();
        source.interaction = options.interaction;
        self.replace_native_reference_payload(address, Rc::new(source))
            .then_some(true)
            .ok_or(FieldInsertError::InvalidSelection)
    }
    /// Change PAGE/NUMPAGES picture intent at an exact original object. The
    /// object identity and character source stay intact; ordinary payload edits
    /// continue to refuse semantic fields. Same-value requests are quiet.
    pub fn set_page_field_format(
        &mut self,
        address: DocAddress,
        object: crate::ObjectId,
        format: DocFieldNumberFormat,
    ) -> Result<bool, FieldInsertError> {
        let (id, payload) = self
            .object_at_address(address)
            .ok_or(FieldInsertError::InvalidSelection)?;
        if id != object {
            return Err(FieldInsertError::InvalidSelection);
        }
        let mut source = payload
            .downcast_ref::<NativeFieldSource>()
            .cloned()
            .ok_or(FieldInsertError::InvalidSelection)?;
        if !matches!(
            source.kind,
            DocFieldKind::PageNumber | DocFieldKind::TotalPages
        ) || (source.kind == DocFieldKind::PageNumber
            && format == DocFieldNumberFormat::OccurrencePrintedStyle)
        {
            return Err(FieldInsertError::InvalidSelection);
        }
        if source.number_format == format {
            return Ok(false);
        }
        source.number_format = format;
        self.replace_object_payload_in_story(address, id, Rc::new(source))
            .then_some(true)
            .ok_or(FieldInsertError::InvalidSelection)
    }
    /// Find a native semantic field by its original ObjectId. This scans the
    /// existing original source store and retains no second address tracker.
    pub fn native_field_address(&self, object: crate::ObjectId) -> Option<DocAddress> {
        self.all_native_field_sources()
            .into_iter()
            .find(|source| source.object == object)
            .map(|source| source.address)
    }
    /// Read the stored display option of an exact native reference source slot.
    /// Ordinary objects and PAGE/NUMPAGES have no page-reference display option.
    pub fn field_reference_display(&self, address: DocAddress) -> Option<DocPageReferenceDisplay> {
        let source = self.native_field_source_at(address)?;
        matches!(source.kind(), DocFieldKind::PageReference(_)).then(|| source.reference_display())
    }
    /// Change only a native reference's semantic display. Source ObjectId,
    /// styles, target provenance and anchor positions are retained; same-value
    /// requests are silent and ordinary/non-reference objects refuse intact.
    pub fn set_page_reference_display(
        &mut self,
        address: DocAddress,
        display: DocPageReferenceDisplay,
    ) -> Result<bool, FieldInsertError> {
        let source = self
            .native_field_source_at(address)
            .filter(|source| matches!(source.kind(), DocFieldKind::PageReference(_)))
            .ok_or(FieldInsertError::InvalidSelection)?;
        if source.reference_display() == display {
            return Ok(false);
        }
        self.replace_native_reference_payload(
            address,
            Rc::new(source.with_reference_display(display)),
        )
        .then_some(true)
        .ok_or(FieldInsertError::InvalidSelection)
    }
    /// Query the exact native placeholder; ordinary opaque objects return None.
    /// A query never replaces source bytes with resolved page digits.
    pub fn field_at_address(&self, address: DocAddress) -> Option<DocFieldKind> {
        self.native_field_source_at(address)
            .map(|source| source.kind())
    }
    /// Stored native number-picture intent; None also covers an ordinary object.
    pub fn field_number_format(&self, address: DocAddress) -> Option<NumberStyle> {
        self.native_field_source_at(address)?.number_format()
    }
    /// Immutable native PAGE/NUMPAGES payload for stored StyledString factories.
    /// Reference payloads use the target-graph factory to retain provenance.
    pub fn stored_field_payload(
        kind: DocFieldKind,
        number_format: Option<NumberStyle>,
    ) -> Result<Rc<dyn Any>, FieldInsertError> {
        if matches!(
            kind,
            DocFieldKind::PageReference(_) | DocFieldKind::NoteReference(_)
        ) {
            return Err(FieldInsertError::UnknownReference);
        }
        Ok(Rc::new(NativeFieldSource {
            kind,
            reference: None,
            unresolved: None,
            number_format: number_format.into(),
            reference_display: Default::default(),
            interaction: Default::default(),
        }))
    }
    /// Construct retained TotalPages number intent in the original native
    /// object payload. No rendered label, copied story or page ordinal is stored.
    pub fn stored_total_pages_payload(format: DocFieldNumberFormat) -> Rc<dyn Any> {
        Rc::new(NativeFieldSource {
            kind: DocFieldKind::TotalPages,
            reference: None,
            unresolved: None,
            number_format: format,
            reference_display: Default::default(),
            interaction: Default::default(),
        })
    }
    /// Insert an opted-in physical total using the existing native object splice.
    pub fn insert_total_pages_field(
        &mut self,
        selection: DocSelection,
        format: DocFieldNumberFormat,
    ) -> Result<(DocSelection, crate::ObjectId), FieldInsertError> {
        self.insert_object_selection(selection, Self::stored_total_pages_payload(format))
            .ok_or(FieldInsertError::InvalidSelection)
    }
    /// Read retained total intent; other field kinds return None.
    pub fn total_pages_format(&self, address: DocAddress) -> Option<DocFieldNumberFormat> {
        let source = self.native_field_source_at(address)?;
        (source.kind() == DocFieldKind::TotalPages).then_some(source.number_intent())
    }
    /// Resolve a reference field's original native target before navigation.
    /// This checks the retained record provenance; reading its bare AnchorId
    /// and calling reference_target could retarget a copied foreign payload.
    /// None means an ordinary object or a non-reference field. No page plan or
    /// model publication is needed for this exact native target query.
    pub fn field_reference_target(
        &self,
        address: DocAddress,
    ) -> Option<Result<DocAddress, ReferenceError>> {
        self.native_field_source_at(address)?
            .reference_target(self)
            .map(|target| {
                target.map_err(|error| match error {
                    NativeFieldReferenceError::Missing | NativeFieldReferenceError::Foreign => {
                        ReferenceError::UnknownTarget
                    }
                    NativeFieldReferenceError::Detached => ReferenceError::DetachedTarget,
                })
            })
    }
    /// Enumerate actual native source slots without materializing sparse cells
    /// or minting any document/object/anchor identity. Physical occurrences are
    /// resolved later from the SAME real carve, never from this source order.
    pub(crate) fn native_field_sources(&self) -> Vec<NativeFieldSourceEntry> {
        self.native_field_sources_in(&self.prepared_story_sources())
    }
    pub(in crate::rich_doc) fn all_native_field_sources(&self) -> Vec<NativeFieldSourceEntry> {
        self.native_field_sources_in(&self.all_region_sources())
    }
    fn native_field_sources_in(&self, regions: &[RegionId]) -> Vec<NativeFieldSourceEntry> {
        let mut out = Vec::new();
        for block in self.blocks() {
            match block {
                DocBlock::Paragraph(paragraph) => collect_native_fields(
                    paragraph.text(),
                    |pos| DocAddress::Document {
                        block: paragraph.id(),
                        pos,
                        affinity: crate::Affinity::Downstream,
                    },
                    &mut out,
                ),
                DocBlock::Table(table) => {
                    let mut cells = table.grid.occupied_cells();
                    cells.sort_by_key(|(at, _)| (at.row, at.col));
                    for (at, cell) in cells {
                        let (Some(row), Some(col)) = (table.row_id(at.row), table.col_id(at.col))
                        else {
                            continue;
                        };
                        let mut flat = 0;
                        for paragraph in &cell.paras {
                            collect_native_fields(
                                &paragraph.text,
                                |pos| DocAddress::Cell {
                                    table: table.id(),
                                    row,
                                    col,
                                    pos: BytePos(flat + pos.0),
                                    affinity: crate::Affinity::Downstream,
                                },
                                &mut out,
                            );
                            flat += paragraph.text.as_str().len() + 1;
                        }
                    }
                }
                _ => {}
            }
        }
        for &region in regions {
            let Some(source) = self.region(region) else {
                continue;
            };
            for paragraph in source.paragraphs() {
                collect_native_fields(
                    paragraph.text(),
                    |pos| DocAddress::Region {
                        region,
                        block: paragraph.id(),
                        pos,
                        affinity: crate::Affinity::Downstream,
                    },
                    &mut out,
                );
            }
        }
        out
    }
    pub(in crate::rich_doc) fn replace_native_reference_payload(
        &mut self,
        address: DocAddress,
        payload: Rc<dyn std::any::Any>,
    ) -> bool {
        let Some((object, old)) = self.object_at_address(address) else {
            return false;
        };
        if !old
            .downcast_ref::<NativeFieldSource>()
            .is_some_and(|source| {
                matches!(
                    source.kind(),
                    DocFieldKind::PageReference(_) | DocFieldKind::NoteReference(_)
                )
            })
        {
            return false;
        }
        self.replace_object_payload_in_story(address, object, payload)
    }

    /// A disposable immutable semantic snapshot for the one native preparer.
    /// Cloning original provenance allocates no identity, store or model clock.
    pub(crate) fn native_field_source_at(&self, address: DocAddress) -> Option<NativeFieldSource> {
        let (_, payload) = self.object_at_address(address)?;
        payload.downcast_ref::<NativeFieldSource>().cloned()
    }
}

#[cfg(test)]
mod tests;

/// Frozen copy/export input over the EXISTING native rich clipboard carrier.
/// Printed field labels come from its same accepted native page receipt; native
/// source text/ObjectIds/payload provenance and rich paste semantics are intact.
/// Capture under the model read, then release it BEFORE `transfer` callbacks.
#[derive(Clone, Debug)]
pub struct PreparedDocClip {
    slice: DocClipSlice,
    labels: Vec<(usize, String)>,
}
impl PreparedDocClip {
    /// The same original rich carrier; semantic fields remain native objects.
    pub fn slice(&self) -> &DocClipSlice {
        &self.slice
    }
    /// Retain this for in-process native rich paste, after producing transfer.
    pub fn into_slice(self) -> DocClipSlice {
        self.slice
    }
    /// Plain and HTML consume SAME frozen field labels and ordinary captions.
    /// Application describe runs only over this owned snapshot, never a live
    /// model/index/pages borrow. Native fields never invoke that opaque hook.
    pub fn transfer(
        &self,
        describe: impl FnMut(&Rc<dyn std::any::Any>) -> String,
    ) -> crate::TextTransfer {
        crate::TextTransfer::from_doc_slice_labels(&self.slice, &self.labels, describe)
    }
}
impl RichDocModel {
    /// Capture one source selection for field-aware plain/HTML copy/export and
    /// unchanged native rich paste. The optional page is an ACTUAL repeated
    /// source occurrence (cell/Region), never a viewport-derived page count.
    /// Body fields use their own original physical placement. A Region with
    /// no accepted occurrence context emits '?', never an invented page one.
    pub fn slice_selection_with_fields(
        &self,
        selection: DocSelection,
        fields: Option<&crate::PreparedDocFields>,
        occurrence_page: Option<usize>,
    ) -> Option<PreparedDocClip> {
        self.capture_selection_with_fields(selection, fields, occurrence_page, None)
    }
    /// Capture native labels at the exact repeated header/footer or cell-column
    /// occurrence. All source/rich clipboard ownership remains unchanged.
    pub fn slice_selection_with_fields_at(
        &self,
        selection: DocSelection,
        fields: Option<&crate::PreparedDocFields>,
        occurrence: Option<crate::DocFieldOccurrence>,
    ) -> Option<PreparedDocClip> {
        self.capture_selection_with_fields(selection, fields, None, occurrence)
    }
    fn capture_selection_with_fields(
        &self,
        selection: DocSelection,
        fields: Option<&crate::PreparedDocFields>,
        occurrence_page: Option<usize>,
        occurrence: Option<crate::DocFieldOccurrence>,
    ) -> Option<PreparedDocClip> {
        let fields = fields.filter(|fields| fields.is_for_source(self));
        let mut labels = Vec::new();
        let mut visit = |output, address, object, payload: &Rc<dyn std::any::Any>| {
            if !payload.is::<NativeFieldSource>() {
                return;
            }
            let prepared = fields.and_then(|fields| {
                if occurrence.is_some() {
                    fields.original_source_field(address, object, payload, occurrence)
                } else {
                    fields.original_source_field_on_page(address, object, payload, occurrence_page)
                }
            });
            let label = prepared.map_or_else(
                || crate::DocFieldValue::ContextUnavailable.label(),
                |field| field.label().to_owned(),
            );
            labels.push((output, label));
        };
        let slice = story_edit::copy_attributed(self, selection, Some(&mut visit))?;
        labels.sort_by_key(|(byte, _)| *byte);
        if labels.windows(2).any(|pair| pair[0].0 == pair[1].0)
            || labels.iter().any(|(byte, _)| {
                !slice
                    .text()
                    .get(*byte..)
                    .is_some_and(|text| text.starts_with(OBJECT_REPLACEMENT))
            })
        {
            return None;
        }
        Some(PreparedDocClip { slice, labels })
    }
}

impl RichDocModel {
    /// Same actual original paragraph's field identities, before temporary
    /// composition bytes exist. Cell offsets use the original flat paragraph
    /// prefix; no current-byte converter or temporary model is constructed.
    pub(crate) fn native_field_paragraph_sources(
        &self,
        address: DocAddress,
    ) -> Option<Vec<NativeFieldSourceEntry>> {
        let resolved = self.resolve_address(address)?;
        if self.address_of(resolved) != Some(address) {
            return None;
        }
        let mut sources = Vec::new();
        match resolved {
            ResolvedDocAddress::Document { caret, .. } => {
                let paragraph = self.block(caret.block).as_paragraph()?;
                collect_native_fields(
                    paragraph.text(),
                    |pos| DocAddress::Document {
                        block: paragraph.id(),
                        pos,
                        affinity: crate::Affinity::Downstream,
                    },
                    &mut sources,
                );
            }
            ResolvedDocAddress::Region {
                region, paragraph, ..
            } => {
                let paragraph = self.region(region)?.paragraphs().get(paragraph)?;
                collect_native_fields(
                    paragraph.text(),
                    |pos| DocAddress::Region {
                        region,
                        block: paragraph.id(),
                        pos,
                        affinity: crate::Affinity::Downstream,
                    },
                    &mut sources,
                );
            }
            ResolvedDocAddress::Cell { caret, .. } => {
                let table = self.block(caret.block).as_table()?;
                let (row, col) = (table.row_id(caret.row)?, table.col_id(caret.col)?);
                let cell = table.cell_or_default(caret.row, caret.col);
                let (paragraph, _) = cell.resolve_flat(caret.pos.0);
                let flat: usize = cell
                    .paras
                    .iter()
                    .take(paragraph)
                    .map(|p| p.text.as_str().len() + 1)
                    .sum();
                collect_native_fields(
                    &cell.paras.get(paragraph)?.text,
                    |pos| DocAddress::Cell {
                        table: table.id(),
                        row,
                        col,
                        pos: BytePos(flat + pos.0),
                        affinity: crate::Affinity::Downstream,
                    },
                    &mut sources,
                );
            }
            ResolvedDocAddress::Atomic { .. } => return None,
        }
        Some(sources)
    }
}

impl RichDocModel {
    pub(in crate::rich_doc) fn insert_note_reference(
        &mut self,
        selection: DocSelection,
        source: &crate::DocNoteSource,
    ) -> Result<(DocSelection, crate::ObjectId), FieldInsertError> {
        if !self.owns_note_source(source) {
            return Err(FieldInsertError::UnknownReference);
        }
        if matches!(selection.caret, DocAddress::Region { .. })
            || selection
                .anchor
                .is_some_and(|a| matches!(a, DocAddress::Region { .. }))
            || self.note_reference(source) != Err(crate::DocNoteError::Orphan)
        {
            return Err(FieldInsertError::InvalidSelection);
        }
        let reference = self
            .note_identity(source.id())
            .ok_or(FieldInsertError::UnknownReference)?;
        self.insert_object_selection(
            selection,
            Rc::new(NativeFieldSource::stored_note(source.id(), reference)),
        )
        .ok_or(FieldInsertError::InvalidSelection)
    }
}
