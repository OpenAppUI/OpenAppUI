//! Complete native target snapshots with explicit unresolved reference provenance.
use super::*;
use std::{
    any::Any,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};
/// Snapshot of one named or unnamed anchor, including its state and insertion gravity.
/// The file-local key connects records inside a DocTargetGraph; it is never a live
/// AnchorId. Remap attached document addresses before restoring the complete graph.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocStoredAnchor {
    /// Key used by reference records in this snapshot.
    pub key: u64,
    /// Attached exact address or explicit detached state; apps remap addresses before import.
    pub state: AnchorState,
    /// Original insertion gravity.
    pub gravity: AnchorGravity,
    /// Canonical bookmark name, or None for an unnamed native anchor.
    pub name: Option<String>,
}

impl DocStoredAnchor {
    /// An unnamed anchor record `key` in `state` with insertion `gravity`.
    pub fn new(key: u64, state: AnchorState, gravity: AnchorGravity) -> Self {
        Self {
            key,
            state,
            gravity,
            name: None,
        }
    }

    /// This value with [`Self::name`] set to `name`.
    #[must_use]
    pub fn with_name(mut self, name: Option<String>) -> Self {
        self.name = name;
        self
    }
}
/// Persisted target meaning for one native page-reference field. Anchor keys refer
/// to records in the same complete graph. Missing and Foreign preserve unavailable
/// provenance and cannot resolve accidentally when another record has the same number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocStoredReferenceTarget {
    /// A key in this same complete target graph.
    Anchor(u64),
    /// The original target is absent; equal numeric IDs must never resolve it.
    Missing(u64),
    /// The copied reference belongs to a different original target record.
    Foreign(u64),
}
/// Unavailable provenance carried by a stored native reference placeholder while
/// a file factory builds its content. Missing and Foreign remain explicit until the
/// complete target graph is restored; equal numeric anchor IDs do not bind them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocReferenceProvenance {
    /// The source graph no longer contains its target.
    Missing,
    /// The reference originated in another target scope.
    Foreign,
}
/// One existing native page-reference slot, addressed by its original inline object,
/// together with its persisted target meaning. File loaders remap the address using
/// native factory identities before passing every slot to complete graph restoration.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocStoredReference {
    /// Exact canonical original-object address, remapped with the loaded document.
    pub address: DocAddress,
    /// Registered graph key or explicit unavailable provenance.
    pub target: DocStoredReferenceTarget,
}

impl DocStoredReference {
    /// A reference field slot at `address` pointing at `target`.
    pub fn new(address: DocAddress, target: DocStoredReferenceTarget) -> Self {
        Self { address, target }
    }
}
/// Retained properties of one native section, keyed to the existing complete
/// anchor graph. The same point owns edit transforms and history; this record
/// adds geometry and shared-region choices without a second location registry.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DocStoredSection {
    /// Key of this boundary's point record in the SAME complete anchor graph.
    pub anchor: u64,
    /// Native section geometry and shared-region source choices. File factories
    /// remap region bindings through their existing original-source allocation.
    pub properties: crate::DocSectionProperties,
}

impl DocStoredSection {
    /// A section boundary at anchor key `anchor` with `properties`.
    pub fn new(anchor: u64, properties: crate::DocSectionProperties) -> Self {
        Self { anchor, properties }
    }
}
/// Complete section properties accompany the existing target and reference
/// snapshot. Addresses are carried once by the same graph's anchor records.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct DocTargetGraph {
    /// Every retained section, including detached boundaries recoverable by Undo.
    pub sections: Vec<DocStoredSection>,
    /// All named and unnamed records, including detached ones.
    pub anchors: Vec<DocStoredAnchor>,
    /// Every current native PageReference field slot exactly once.
    pub references: Vec<DocStoredReference>,
}

impl DocTargetGraph {
    /// This value with [`Self::sections`] set to `sections`.
    #[must_use]
    pub fn with_sections(mut self, sections: Vec<DocStoredSection>) -> Self {
        self.sections = sections;
        self
    }

    /// This value with [`Self::anchors`] set to `anchors`.
    #[must_use]
    pub fn with_anchors(mut self, anchors: Vec<DocStoredAnchor>) -> Self {
        self.anchors = anchors;
        self
    }

    /// This value with [`Self::references`] set to `references`.
    #[must_use]
    pub fn with_references(mut self, references: Vec<DocStoredReference>) -> Self {
        self.references = references;
        self
    }
}
/// Mapping returned after the complete target graph has been validated and restored.
/// Each file-local input key names a newly allocated native AnchorId. Use this map
/// for subsequent native operations instead of guessing identities from file ordinals.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocTargetMapping {
    /// Boundary keys map to actual newly scoped section identities.
    pub sections: BTreeMap<u64, crate::DocSectionId>,
    /// Input keys map to actual scoped records; no ordinal guesses are made.
    pub anchors: BTreeMap<u64, AnchorId>,
}
/// Reason a complete native target-graph restoration was refused. Invalid addresses,
/// names or reference coverage and exhausted identities leave content, allocation
/// and publication unchanged. InputBusy asks an editor to finish composition or gestures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocTargetGraphError {
    /// An attached target does not resolve exactly to surviving text.
    InvalidAddress,
    /// Two stored anchors share a key.
    DuplicateKey,
    /// A canonical bookmark name is empty or duplicated.
    InvalidName,
    /// A reference names no anchor key in this same graph.
    UnknownTargetKey,
    /// Reference slots are missing, duplicated, foreign, or not native reference fields.
    InvalidReferences,
    /// Section keys, boundary states, geometry or shared-region bindings are invalid.
    InvalidSections,
    /// Native anchor identity space is exhausted.
    IdExhausted,
    /// Finish live composition/gestures before restoring through an editor command.
    InputBusy,
}
impl std::fmt::Display for DocTargetGraphError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "native target graph refused: {self:?}")
    }
}
impl std::error::Error for DocTargetGraphError {}
fn address_key(a: DocAddress) -> (u8, u64, u64, u64, usize, bool) {
    match a {
        DocAddress::Document {
            block,
            pos,
            affinity,
        } => (
            0,
            block.0,
            0,
            0,
            pos.0,
            affinity == crate::Affinity::Downstream,
        ),
        DocAddress::Cell {
            table,
            row,
            col,
            pos,
            affinity,
        } => (
            1,
            table.0,
            row.get(),
            col.get(),
            pos.0,
            affinity == crate::Affinity::Downstream,
        ),
        DocAddress::Region {
            region,
            block,
            pos,
            affinity,
        } => (
            2,
            region.get(),
            block.0,
            0,
            pos.0,
            affinity == crate::Affinity::Downstream,
        ),
    }
}
impl RichDocModel {
    /// Capture all native anchors/bookmarks and every original reference field.
    /// This is read-only; missing and foreign payloads never become live by ID equality.
    pub fn target_graph(&self) -> DocTargetGraph {
        let anchors = self
            .anchors
            .entries
            .iter()
            .map(|(id, record)| DocStoredAnchor {
                key: id.get(),
                state: record.state,
                gravity: record.gravity,
                name: record.bookmark_name.clone(),
            })
            .collect();
        let references = self
            .all_native_field_sources()
            .into_iter()
            .filter_map(|entry| {
                matches!(entry.source.kind(), crate::DocFieldKind::PageReference(_)).then(|| {
                    DocStoredReference {
                        address: entry.address,
                        target: entry.source.stored_target(self),
                    }
                })
            })
            .collect();
        let sections = self
            .sections
            .entries
            .iter()
            .map(|(anchor, properties)| DocStoredSection {
                anchor: anchor.get(),
                properties: properties.clone(),
            })
            .collect();
        DocTargetGraph {
            anchors,
            references,
            sections,
        }
    }
    /// Owned immutable native placeholder for loading a reference before graph restore.
    /// It remains explicitly unresolved until an atomic target graph binds its slot.
    /// Insert this payload in the existing StyledString/object carrier; the final
    /// graph must include its canonical address with Anchor/Missing/Foreign intent.
    pub fn stored_page_reference_payload(
        key: u64,
        provenance: DocReferenceProvenance,
    ) -> Rc<dyn Any> {
        Self::stored_page_reference_payload_with_format(key, provenance, None)
    }
    /// Stored page-reference payload retaining its explicit native number picture.
    pub fn stored_page_reference_payload_with_format(
        key: u64,
        provenance: DocReferenceProvenance,
        number_format: Option<crate::NumberStyle>,
    ) -> Rc<dyn Any> {
        Self::stored_page_reference_payload_with_display(
            key,
            provenance,
            number_format,
            crate::DocPageReferenceDisplay::Number,
        )
    }
    /// Stored reference source retaining relative/numeric semantic intent and
    /// number picture before the complete native target graph binds its slot.
    /// The placeholder stays explicitly unresolved until that atomic restore.
    pub fn stored_page_reference_payload_with_display(
        key: u64,
        provenance: DocReferenceProvenance,
        number_format: Option<crate::NumberStyle>,
        display: crate::DocPageReferenceDisplay,
    ) -> Rc<dyn Any> {
        Self::stored_page_reference_payload_with_options(
            key,
            provenance,
            crate::DocPageReferenceOptions {
                display,
                number_format,
                interaction: Default::default(),
            },
        )
    }
    /// Stored source factory retaining complete page-reference intent. Target
    /// graph restoration rebinds provenance without changing these options.
    pub fn stored_page_reference_payload_with_options(
        key: u64,
        provenance: DocReferenceProvenance,
        options: crate::DocPageReferenceOptions,
    ) -> Rc<dyn Any> {
        Rc::new(
            crate::rich_doc::fields::NativeFieldSource::restored_reference(
                AnchorId(key),
                None,
                Some(provenance),
                options.number_format,
            )
            .with_reference_display(options.display)
            .with_interaction(options.interaction),
        )
    }

    /// Atomically replace the complete target graph of a loaded native document.
    /// Apps first remap attached target/field addresses using factory-returned IDs.
    /// All existing PageReference slots must be included; object identities/text/styles
    /// stay intact. New native anchor identities are returned for every stored key.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a validated imported anchor without a reference identity.
    pub fn restore_target_graph(
        &mut self,
        graph: &DocTargetGraph,
    ) -> Result<DocTargetMapping, DocTargetGraphError> {
        use DocTargetGraphError::*;
        let mut keys = BTreeSet::new();
        let mut names = BTreeSet::new();
        for anchor in &graph.anchors {
            if !keys.insert(anchor.key) {
                return Err(DuplicateKey);
            }
            if let Some(name) = &anchor.name {
                let name = name.trim();
                if name.is_empty() || !names.insert(name.to_owned()) {
                    return Err(InvalidName);
                }
            }
            match anchor.state {
                AnchorState::Attached(address) => {
                    let section_only=anchor.name.is_none()&&graph.sections.iter().any(|source|source.anchor==anchor.key)
                        &&!graph.references.iter().any(|field|matches!(field.target,DocStoredReferenceTarget::Anchor(key)if key==anchor.key));
                    if !(section_only && self.section_boundary_index(address).is_some()) {
                        self.ordered_bookmark_selection(address, address)
                            .map_err(|_| InvalidAddress)?;
                    }
                }
                AnchorState::Range { start, end, .. } => {
                    self.ordered_bookmark_selection(start, end)
                        .map_err(|_| InvalidAddress)?;
                }
                AnchorState::Detached => {}
            }
        }
        let mut section_keys = BTreeSet::new();
        let mut section_boundaries = BTreeSet::new();
        let mut sections = Vec::new();
        for source in &graph.sections {
            if !section_keys.insert(source.anchor) {
                return Err(InvalidSections);
            }
            let record = graph
                .anchors
                .iter()
                .find(|anchor| anchor.key == source.anchor)
                .ok_or(InvalidSections)?;
            match record.state {
                AnchorState::Attached(
                    address @ DocAddress::Document {
                        block,
                        pos: BytePos(0),
                        ..
                    },
                ) => {
                    if !section_boundaries.insert(block)
                        || self.section_boundary_index(address).is_none()
                    {
                        return Err(InvalidSections);
                    }
                }
                AnchorState::Detached => {}
                _ => return Err(InvalidSections),
            }
            sections.push((
                source.anchor,
                self.normalized_section(source.properties.clone())
                    .map_err(|_| InvalidSections)?,
            ));
        }
        let mut required = self
            .all_native_field_sources()
            .into_iter()
            .filter(|entry| matches!(entry.source.kind(), crate::DocFieldKind::PageReference(_)))
            .map(|entry| address_key(entry.address))
            .collect::<BTreeSet<_>>();
        if required.len() != graph.references.len() {
            return Err(InvalidReferences);
        }
        for field in &graph.references {
            if !required.remove(&address_key(field.address)) {
                return Err(InvalidReferences);
            }
            if let DocStoredReferenceTarget::Anchor(key) = field.target {
                if !keys.contains(&key) {
                    return Err(UnknownTargetKey);
                }
            }
        }
        if !required.is_empty() {
            return Err(InvalidReferences);
        }
        if graph.anchors.is_empty()
            && graph.references.is_empty()
            && self.anchors.entries.is_empty()
        {
            return Ok(DocTargetMapping::default());
        }
        let count = u64::try_from(graph.anchors.len()).map_err(|_| IdExhausted)?;
        self.anchors.next_id.checked_add(count).ok_or(IdExhausted)?;
        let mut draft = self.clone();
        let mut store = AnchorStore {
            entries: BTreeMap::new(),
            next_id: self.anchors.next_id,
        };
        let mut mapping = DocTargetMapping::default();
        for anchor in &graph.anchors {
            let id = AnchorId(store.next_id);
            store.next_id += 1;
            store.entries.insert(
                id,
                AnchorRecord {
                    identity: Rc::new(()),
                    state: anchor.state,
                    gravity: anchor.gravity,
                    bookmark_name: anchor.name.as_ref().map(|name| name.trim().to_owned()),
                },
            );
            mapping.anchors.insert(anchor.key, id);
        }
        draft.anchors = store;
        draft.sections.entries.clear();
        for (key, properties) in sections {
            let anchor = mapping.anchors[&key];
            let identity = draft
                .anchors
                .reference_identity(anchor)
                .expect("validated imported anchor");
            draft.sections.entries.insert(anchor, properties);
            mapping
                .sections
                .insert(key, crate::DocSectionId { anchor, identity });
        }
        for field in &graph.references {
            let (id, identity, unresolved) = match field.target {
                DocStoredReferenceTarget::Anchor(key) => {
                    let id = mapping.anchors[&key];
                    (id, draft.anchors.reference_identity(id), None)
                }
                DocStoredReferenceTarget::Missing(key) => {
                    (AnchorId(key), None, Some(DocReferenceProvenance::Missing))
                }
                DocStoredReferenceTarget::Foreign(key) => {
                    (AnchorId(key), None, Some(DocReferenceProvenance::Foreign))
                }
            };
            let format = draft.field_number_format(field.address);
            let options = draft
                .page_reference_options(field.address)
                .unwrap_or_default();
            let payload = Rc::new(
                crate::rich_doc::fields::NativeFieldSource::restored_reference(
                    id, identity, unresolved, format,
                )
                .with_reference_display(options.display)
                .with_interaction(options.interaction),
            );
            if !draft.replace_native_reference_payload(field.address, payload) {
                return Err(InvalidReferences);
            }
        }
        // A graph with anchors but no fields still changes the one model revision.
        self.restore(&draft);
        Ok(mapping)
    }
}

openapp_geo::reflexive_eq!(DocStoredAnchor);
openapp_geo::reflexive_eq!(DocStoredReferenceTarget);
openapp_geo::reflexive_eq!(DocReferenceProvenance);
openapp_geo::reflexive_eq!(DocStoredReference);
openapp_geo::memo_eq_fields!(DocStoredSection { anchor, properties });
impl openapp_geo::MemoEq for DocTargetGraph {
    fn memo_eq(&self, other: &Self) -> bool {
        openapp_geo::MemoEq::memo_eq(&self.anchors, &other.anchors)
            && openapp_geo::MemoEq::memo_eq(&self.references, &other.references)
            && openapp_geo::MemoEq::memo_eq(&self.sections, &other.sections)
    }
}
openapp_geo::reflexive_eq!(DocTargetMapping);
openapp_geo::reflexive_eq!(DocTargetGraphError);
