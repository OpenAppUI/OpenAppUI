//! Section properties belong to the existing native document and anchor graph.
//! Source edits transform the same anchors; model/history snapshots retain all
//! properties. No section owns another body, input session or paginator.
use super::*;
use std::{
    collections::BTreeMap,
    hash::{Hash, Hasher},
    rc::Rc,
};

/// Scoped identity of a native section boundary. It refers to the existing
/// native anchor record, never an application file or physical-page ordinal.
#[derive(Clone, Debug)]
pub struct DocSectionId {
    pub(super) anchor: AnchorId,
    pub(super) identity: Rc<()>,
}
impl PartialEq for DocSectionId {
    fn eq(&self, other: &Self) -> bool {
        self.anchor == other.anchor && Rc::ptr_eq(&self.identity, &other.identity)
    }
}
impl Eq for DocSectionId {}
impl Hash for DocSectionId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.anchor.hash(state);
        Rc::as_ptr(&self.identity).hash(state);
    }
}
impl DocSectionId {
    /// Opaque original anchor key, for stable UI keys and complete graph capture.
    pub fn get(&self) -> u64 {
        self.anchor.get()
    }
}
/// Native flow transition at an anchored section boundary.
///
/// Used by [`DocSectionProperties`] to request physical page or column movement,
/// including the blank paper required by odd/even parity. Printed numbering is
/// independent of this transition. The boundary stays attached to original
/// block source, so native edits and history move or restore its anchor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocSectionBreak {
    /// Start at the next available physical page.
    #[default]
    NextPage,
    /// Start on the next physically odd page, retaining any required blank page.
    OddPage,
    /// Start on the next physically even page, retaining any required blank page.
    EvenPage,
    /// Continue on the current physical paper in a new section frame interval.
    Continuous,
    /// Continue at the next available column destination.
    NextColumn,
}
/// A section's shared native region choice. Content identity remains owned
/// by the model's region store; this value retains only binding intent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DocSectionRegionChoice {
    /// Link to the previous section's same role/variant. Optional settings
    /// replace placement while the content link remains live.
    Previous {
        /// Optional local placement; absence retains the linked placement.
        settings: Option<PageRegionSettings>,
    },
    /// Fall through to this section's parity/default choice. Valid for
    /// variant entries; a default-role entry cannot fall through to itself.
    Default,
    /// Explicitly suppress this role, independently of inherited content.
    Blank,
    /// Bind an existing shared source with section-local placement.
    Bound(PageRegionBinding),
}
/// Value instruction at a section's first actual body placement. Printed
/// numbering never manufactures physical paper or changes physical parity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocSectionCounterStart {
    /// Continue the preceding native counter dynamically, including front matter.
    #[default]
    Continue,
    /// Explicit zero-capable printed value on this section's first content page.
    Restart(u32),
}
/// Opted-in section counter instruction, independent of legacy paragraph starts.
/// Later section intervals on shared paper retain their own value/style, while
/// region occurrences use the section which owns that physical paper.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocSectionNumbering {
    /// Continue or explicitly restart at this original section boundary.
    pub start: DocSectionCounterStart,
    /// Existing bounded native number format; Auto is decimal here.
    pub style: NumberStyle,
}
/// Region policy for paper inserted by an odd/even section transition.
/// Suppression retains physical page counts, parity and export ranges; only
/// header/footer occurrences on automatic padding disappear. Explicit page
/// breaks keep their ordinary region bindings. The choice is retained in
/// [DocSectionProperties] and defaults to preserving existing behavior.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocSectionBlankRegions {
    /// Preserve historical native first/parity region behavior.
    #[default]
    Preserve,
    /// Keep physical padding paper/counts, without header/footer occurrences.
    SuppressAutomaticPadding,
}
/// Which section paper consumes its first-page region occurrence. This is
/// independent of whether automatic padding prints region ink or a counter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocSectionFirstRegionPage {
    /// Preserve native behavior: the first actual content paper owns it.
    #[default]
    FirstContent,
    /// Automatic transition padding consumes it even when its ink is suppressed.
    FirstPaper,
}
openapp_geo::reflexive_eq!(DocSectionFirstRegionPage);
/// Retained native source for one section. Word units, admission, package
/// relationships and form presets remain in the application adapter.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DocSectionProperties {
    /// How native body flow enters this section.
    pub break_kind: DocSectionBreak,
    /// Optional section counter intent. Absence adds no instruction; before
    /// opt-in the legacy paragraph counter rules remain unchanged. Once opted
    /// in, section instructions own numbering instead of paragraph restarts.
    pub page_numbering: Option<DocSectionNumbering>,
    /// Explicit region policy for automatic odd/even transition padding.
    pub blank_regions: DocSectionBlankRegions,
    /// First-page occurrence context, independently of blank-paper suppression.
    pub first_region_page: DocSectionFirstRegionPage,
    /// Activation independently retained from first/even bound/linked choices.
    pub region_activation: PageRegionActivation,
    /// Authored paper, margins and equal/explicit column geometry.
    pub page_setup: PageSetup,
    /// Default header/footer choices, in that order. Previous links to the
    /// preceding section's same role; Blank remains distinct from absence.
    pub regions: [DocSectionRegionChoice; 2],
    /// First/odd/even header/footer choices, in that order. First is relative
    /// to this section; parity remains physical and ignores counter restarts.
    pub region_variants: [[DocSectionRegionChoice; 2]; 3],
}

impl DocSectionProperties {
    /// This value with [`Self::break_kind`] set to `break_kind`.
    #[must_use]
    pub fn with_break_kind(mut self, break_kind: DocSectionBreak) -> Self {
        self.break_kind = break_kind;
        self
    }

    /// This value with [`Self::page_setup`] set to `page_setup`.
    #[must_use]
    pub fn with_page_setup(mut self, page_setup: PageSetup) -> Self {
        self.page_setup = page_setup;
        self
    }

    /// This value with [`Self::regions`] set to `regions`.
    #[must_use]
    pub fn with_regions(mut self, regions: [DocSectionRegionChoice; 2]) -> Self {
        self.regions = regions;
        self
    }

    /// This value with [`Self::region_variants`] set to `region_variants`.
    #[must_use]
    pub fn with_region_variants(
        mut self,
        region_variants: [[DocSectionRegionChoice; 2]; 3],
    ) -> Self {
        self.region_variants = region_variants;
        self
    }
}
impl Default for DocSectionProperties {
    fn default() -> Self {
        Self {
            break_kind: DocSectionBreak::NextPage,
            page_numbering: None,
            blank_regions: Default::default(),
            first_region_page: Default::default(),
            region_activation: Default::default(),
            page_setup: PageSetup::default(),
            regions: [DocSectionRegionChoice::Previous { settings: None }; 2],
            region_variants: [[DocSectionRegionChoice::Default; 2]; 3],
        }
    }
}
/// Readback of one current anchored section boundary and its authored properties.
///
/// The [`DocSectionId`] belongs to the native model's anchor scope, and `start`
/// names an exact surviving body block boundary. `properties` retains native
/// page geometry and region-binding choices. Changing this readback value does
/// not publish an edit; use the existing native section commands to do so.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DocSectionSource {
    /// Scoped native identity, retained across native history snapshots.
    pub id: DocSectionId,
    /// Exact leading boundary of a surviving original body block.
    pub start: DocAddress,
    /// Source geometry and shared-region choices for this section.
    pub properties: DocSectionProperties,
}
/// Atomic refusal of a native section source or property operation.
///
/// Invalid boundary, geometry or region input leaves the model source unchanged.
/// [`Self::UnknownSection`] also covers foreign or retired scoped identities;
/// [`Self::InputBusy`] requires native composition or a pointer gesture to finish
/// before the command can publish. File-format admission and diagnostics belong
/// to the consuming application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocSectionError {
    /// The boundary is not an exact original body block boundary.
    InvalidBoundary,
    /// Paper/column geometry is nonfinite, empty or outside the native budget.
    InvalidGeometry,
    /// A shared region identity or its placement is invalid.
    InvalidRegion,
    /// The section is foreign, removed or detached by a body edit.
    UnknownSection,
    /// Another section already begins at this exact original boundary.
    DuplicateBoundary,
    /// Finish native composition or a pointer gesture before publication.
    InputBusy,
    /// The existing native anchor allocator refused the boundary.
    AnchorUnavailable,
}
impl std::fmt::Display for DocSectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidBoundary => "the section boundary is not a body paragraph start",
            Self::InvalidGeometry => "the paper or column geometry is invalid",
            Self::InvalidRegion => "a page region or its placement is invalid",
            Self::UnknownSection => "the section is foreign, removed or detached",
            Self::DuplicateBoundary => "another section already begins at this boundary",
            Self::InputBusy => "finish composition or pointer input first",
            Self::AnchorUnavailable => "no anchor is available for the section boundary",
        })
    }
}
impl std::error::Error for DocSectionError {}
#[derive(Clone, Debug, Default)]
pub(super) struct SectionStore {
    pub(super) entries: BTreeMap<AnchorId, DocSectionProperties>,
}
impl RichDocModel {
    pub(super) fn normalized_section(
        &self,
        mut value: DocSectionProperties,
    ) -> Result<DocSectionProperties, DocSectionError> {
        value.page_setup = value
            .page_setup
            .normalized()
            .ok_or(DocSectionError::InvalidGeometry)?;
        if value.regions.contains(&DocSectionRegionChoice::Default) {
            return Err(DocSectionError::InvalidRegion);
        }
        for choice in value
            .regions
            .iter()
            .chain(value.region_variants.iter().flatten())
        {
            if let DocSectionRegionChoice::Previous {
                settings: Some(settings),
            } = choice
                && !settings.valid()
            {
                return Err(DocSectionError::InvalidRegion);
            }
            if let DocSectionRegionChoice::Bound(binding) = choice {
                self.validate_page_region_binding(*binding)
                    .map_err(|_| DocSectionError::InvalidRegion)?;
            }
        }
        Ok(value)
    }
    // Section boundaries use the SAME native graph but are not text anchors.
    // An atomic block has only a leading boundary (Downstream), never a caret.
    pub(super) fn section_boundary_index(&self, start: DocAddress) -> Option<usize> {
        let DocAddress::Document {
            pos: BytePos(0), ..
        } = start
        else {
            return None;
        };
        let resolved = self.resolve_address(start)?;
        if self.address_of(resolved) != Some(start) {
            return None;
        }
        match resolved {
            ResolvedDocAddress::Document { caret, .. } => Some(caret.block),
            ResolvedDocAddress::Atomic {
                block,
                affinity: Affinity::Downstream,
            } => Some(block),
            _ => None,
        }
    }
    fn section_start(&self, anchor: AnchorId) -> Option<DocAddress> {
        let AnchorState::Attached(start) = self.anchor(anchor)? else {
            return None;
        };
        self.section_boundary_index(start)?;
        Some(start)
    }
    fn owns_section(&self, id: &DocSectionId) -> bool {
        self.sections.entries.contains_key(&id.anchor)
            && self
                .anchors
                .reference_identity(id.anchor)
                .is_some_and(|record| Rc::ptr_eq(&record, &id.identity))
            && self.section_start(id.anchor).is_some()
    }
    /// Current section boundaries in original body order, excluding detached
    /// records. The default global setup applies before the first boundary.
    pub fn sections(&self) -> Vec<DocSectionSource> {
        let mut values: Vec<_> = self
            .sections
            .entries
            .iter()
            .filter_map(|(&anchor, properties)| {
                let start = self.section_start(anchor)?;
                let identity = self.anchors.reference_identity(anchor)?;
                let index = self.section_boundary_index(start)?;
                Some((
                    index,
                    DocSectionSource {
                        id: DocSectionId { anchor, identity },
                        start,
                        properties: properties.clone(),
                    },
                ))
            })
            .collect();
        values.sort_by_key(|(block, _)| *block);
        values.into_iter().map(|(_, source)| source).collect()
    }
    /// Retain a section at an existing exact body block boundary. No text,
    /// selection, pending typing or application file metadata is manufactured.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a start address that resolves once and not the second time.
    pub fn create_section(
        &mut self,
        start: DocAddress,
        value: DocSectionProperties,
    ) -> Result<DocSectionId, DocSectionError> {
        let value = self.normalized_section(value)?;
        self.section_boundary_index(start)
            .ok_or(DocSectionError::InvalidBoundary)?;
        if self.sections().iter().any(|section|matches!((section.start,start),(DocAddress::Document{block:a,..},DocAddress::Document{block:b,..})if a==b)){return Err(DocSectionError::DuplicateBoundary);}
        let anchor = self
            .create_section_anchor(start)
            .map_err(|_| DocSectionError::AnchorUnavailable)?;
        let identity = self
            .anchors
            .reference_identity(anchor)
            .expect("new original anchor");
        self.sections.entries.insert(anchor, value);
        Ok(DocSectionId { anchor, identity })
    }
    /// Replace one scoped section's properties atomically. An identical write
    /// is quiet; unknown/detached identities cannot bind by numeric equality.
    pub fn set_section_properties(
        &mut self,
        id: &DocSectionId,
        value: DocSectionProperties,
    ) -> Result<bool, DocSectionError> {
        if !self.owns_section(id) {
            return Err(DocSectionError::UnknownSection);
        }
        let value = self.normalized_section(value)?;
        if self.sections.entries.get(&id.anchor) == Some(&value) {
            return Ok(false);
        }
        self.sections.entries.insert(id.anchor, value);
        self.version += 1;
        Ok(true)
    }
    /// Remove a section boundary without removing its original body text or
    /// shared region sources. Native Undo restores the same source identity.
    pub fn remove_section(&mut self, id: &DocSectionId) -> Result<bool, DocSectionError> {
        if !self.owns_section(id) {
            return Err(DocSectionError::UnknownSection);
        }
        // Removing geometry must not invalidate another legitimate use of the
        // same original graph point (for example a restored named reference).
        let graph = self.target_graph();
        let retained=graph.anchors.iter().any(|a|a.key==id.get()&&a.name.is_some())
            ||graph.references.iter().any(|field|matches!(field.target,DocStoredReferenceTarget::Anchor(key)if key==id.get()));
        self.sections.entries.remove(&id.anchor);
        if retained {
            self.version += 1;
        } else {
            self.remove_anchor(id.anchor);
        }
        Ok(true)
    }
}

/// Derived source bindings, shared by native preparation and clipboard capture.
pub(crate) struct ResolvedSectionSource {
    pub(crate) source: DocSectionSource,
    pub(crate) bindings: [Option<PageRegionBinding>; 2],
    pub(crate) overrides: [[PageRegionOverride; 2]; 3],
}
#[derive(Clone, Debug)]
pub(super) struct DocClipSection {
    pub(super) offset: usize,
    pub(super) properties: DocSectionProperties,
}
#[derive(Clone, Debug)]
pub(super) struct DocClipSectionRegion {
    pub(super) source: RegionId,
    pub(super) content: Vec<RegionParagraphContent>,
}
impl RichDocModel {
    pub(crate) fn resolved_section_sources(&self) -> Vec<ResolvedSectionSource> {
        use DocSectionRegionChoice as Choice;
        let (mut bindings, mut overrides) = self.page_region_bindings();
        let mut result = Vec::new();
        let resolve = |choice: Choice, old: Option<PageRegionBinding>| match choice {
            Choice::Previous { settings } => old.map(|mut binding| {
                if let Some(settings) = settings {
                    binding.settings = settings;
                }
                binding
            }),
            Choice::Bound(binding) => Some(binding),
            Choice::Blank | Choice::Default => None,
        };
        for source in self.sections() {
            let mut next_bindings = [None, None];
            let mut next_overrides = [[PageRegionOverride::Inherit; 2]; 3];
            for slot in 0..2 {
                next_bindings[slot] = resolve(source.properties.regions[slot], bindings[slot]);
                for variant in 0..3 {
                    next_overrides[variant][slot] = match source.properties.region_variants[variant]
                        [slot]
                    {
                        Choice::Default => PageRegionOverride::Inherit,
                        Choice::Previous { settings } => {
                            let old = match overrides[variant][slot] {
                                PageRegionOverride::Inherit => {
                                    if (variant == 0
                                        && source.properties.region_activation.first.is_some())
                                        || (variant == 2
                                            && source.properties.region_activation.even.is_some())
                                    {
                                        None
                                    } else {
                                        bindings[slot]
                                    }
                                }
                                PageRegionOverride::Blank => None,
                                PageRegionOverride::Bound(binding) => Some(binding),
                            };
                            resolve(Choice::Previous { settings }, old)
                                .map_or(PageRegionOverride::Blank, PageRegionOverride::Bound)
                        }
                        choice => resolve(choice, None)
                            .map_or(PageRegionOverride::Blank, PageRegionOverride::Bound),
                    };
                }
            }
            bindings = next_bindings;
            overrides = next_overrides;
            result.push(ResolvedSectionSource {
                source,
                bindings,
                overrides,
            });
        }
        result
    }
    /// Split at an exact body source position using the existing native
    /// paragraph splice, then start a section at its right-hand paragraph.
    /// Invalid source/geometry or anchor exhaustion leaves the model unchanged.
    /// At an existing paragraph start this creates only the anchored instruction.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a validated source position that no longer resolves.
    pub fn split_section(
        &mut self,
        at: DocAddress,
        value: DocSectionProperties,
    ) -> Result<(DocSectionId, DocAddress), DocSectionError> {
        let value = self.normalized_section(value)?;
        let Some(ResolvedDocAddress::Document { caret, .. }) = self.resolve_address(at) else {
            return Err(DocSectionError::InvalidBoundary);
        };
        if self.address_of(self.resolve_address(at).expect("resolved exact source")) != Some(at) {
            return Err(DocSectionError::InvalidBoundary);
        }
        let mut draft = self.clone();
        let caret = if caret.pos == BytePos(0) {
            caret
        } else {
            draft.split_paragraph(caret)
        };
        let boundary = draft
            .address_of(ResolvedDocAddress::Document {
                caret,
                affinity: Affinity::Downstream,
            })
            .ok_or(DocSectionError::InvalidBoundary)?;
        let id = draft.create_section(boundary, value)?;
        *self = draft;
        Ok((id, boundary))
    }
}

impl RichDocModel {
    pub(super) fn capture_clip_sections(&self, selection: DocSelection, slice: &mut DocClipSlice) {
        use DocSectionRegionChoice as Choice;
        let Some(origin) = self.clip_origin(selection) else {
            return;
        };
        if !matches!(origin.story, anchors::ClipStory::Body) {
            return;
        }
        for resolved in self.resolved_section_sources() {
            let Some(offset) = origin
                .story
                .offset(self, resolved.source.start)
                .and_then(|byte| byte.checked_sub(origin.start))
            else {
                continue;
            };
            let Some(index) = self.section_boundary_index(resolved.source.start) else {
                continue;
            };
            if offset >= slice.text.len()
                || self.block_flat_text_len(index) > slice.text.len() - offset
            {
                continue;
            }
            let mut properties = resolved.source.properties;
            // A link outside the copied graph cannot rebind to a recipient's
            // accidental previous source. Capture its effective native binding;
            // links between copied sections remain explicit live links.
            if slice.sections.is_empty() {
                for slot in 0..2 {
                    if matches!(properties.regions[slot], Choice::Previous { .. }) {
                        properties.regions[slot] =
                            resolved.bindings[slot].map_or(Choice::Blank, Choice::Bound);
                    }
                    for variant in 0..3 {
                        if matches!(
                            properties.region_variants[variant][slot],
                            Choice::Previous { .. }
                        ) {
                            properties.region_variants[variant][slot] =
                                match resolved.overrides[variant][slot] {
                                    PageRegionOverride::Bound(binding) => Choice::Bound(binding),
                                    PageRegionOverride::Blank => Choice::Blank,
                                    PageRegionOverride::Inherit => Choice::Default,
                                };
                        }
                    }
                }
            }
            slice.sections.push(DocClipSection { offset, properties });
        }
        let mut regions = std::collections::BTreeSet::new();
        for section in &slice.sections {
            for choice in section
                .properties
                .regions
                .iter()
                .chain(section.properties.region_variants.iter().flatten())
            {
                if let Choice::Bound(binding) = choice {
                    regions.insert(binding.region);
                }
            }
        }
        for source in regions {
            let region = self.region(source).expect("captured current region");
            let content = region
                .paragraphs()
                .iter()
                .map(|paragraph| RegionParagraphContent {
                    formatting: paragraph.formatting().clone(),
                    text: paragraph.text().clone(),
                    props: paragraph.props(),
                })
                .collect();
            slice
                .section_regions
                .push(DocClipSectionRegion { source, content });
        }
    }
    pub(super) fn adopt_clip_sections(
        &mut self,
        slice: &DocClipSlice,
        origin: anchors::ClipOrigin,
        mapping: &[(AnchorId, Rc<()>, AnchorId, Rc<()>)],
    ) {
        if slice.sections.is_empty() {
            return;
        }
        assert!(
            matches!(origin.story, anchors::ClipStory::Body),
            "section instructions stay in the body story"
        );
        let mut regions = std::collections::BTreeMap::new();
        for source in &slice.section_regions {
            regions.insert(
                source.source,
                self.create_region(source.content.clone())
                    .expect("owned native clipboard source"),
            );
        }
        for section in &slice.sections {
            let flat = origin.start + section.offset;
            let (block, local) = self.flat_block_at(flat);
            let start = if local == 0 && self.blocks[block].is_atomic() {
                DocAddress::Document {
                    block: self.blocks[block].id(),
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                }
            } else {
                origin
                    .story
                    .address(self, flat, Affinity::Downstream)
                    .expect("copied original section boundary")
            };
            let mut properties = section.properties.clone();
            for choice in properties
                .regions
                .iter_mut()
                .chain(properties.region_variants.iter_mut().flatten())
            {
                if let DocSectionRegionChoice::Bound(binding) = choice {
                    binding.region = regions[&binding.region];
                }
            }
            if let Some(existing) = self
                .sections()
                .into_iter()
                .find(|source| source.start == start)
            {
                self.set_section_properties(&existing.id, properties)
                    .expect("validated copied section");
            } else {
                self.create_section(start, properties)
                    .expect("native body splice retains section boundary");
            }
        }
        // Same canonical target remap as body clipboard fields, applied only
        // to newly adopted region stories. Foreign references remain foreign.
        if !mapping.is_empty() {
            for field in self.all_native_field_sources() {
                if matches!(field.address,DocAddress::Region{region,..}if regions.values().any(|value|*value==region))
                    && let Some(source) = field.source.remap_copied_reference(mapping)
                {
                    assert!(self.replace_native_reference_payload(field.address, Rc::new(source)));
                }
            }
        }
    }
}

openapp_geo::reflexive_eq!(DocSectionCounterStart);
openapp_geo::reflexive_eq!(DocSectionNumbering);
openapp_geo::reflexive_eq!(DocSectionBlankRegions);

/// Closed source instruction for one section-story authoring plan. Each entry
/// produces one source, explicitly shared by bindings to that plan-local index.
#[derive(Clone, Debug)]
pub enum DocSectionStorySource {
    /// Fresh caller-authored original paragraphs, adopted atomically with all
    /// bindings. The existing region factory owns style/object identities;
    /// PAGE/NUMPAGES fields use the native stored-field factories. Target-bearing
    /// page/note references refuse; use scoped Clone to translate existing targets.
    Authored(Vec<RegionParagraphContent>),
    /// Create a fresh empty native story with its own paragraph identity.
    Blank,
    /// Clone one scoped story, reminting paragraph/object/internal target IDs.
    /// Intentional same-document external references retain their original target.
    Clone(DocRegionSource),
    /// Bind the existing scoped source without copying it.
    Existing(DocRegionSource),
}
/// One exact section role/variant binding in a closed authoring plan. Appearance,
/// relationship naming and choice of source remain application policy.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DocSectionStoryBinding {
    /// Existing scoped native section boundary.
    pub section: DocSectionId,
    /// Header or footer slot.
    pub role: PageRegionRole,
    /// None selects the default; Some selects first/odd/even explicitly.
    pub variant: Option<PageRegionVariant>,
    /// Index into the plan's sources; explicit reuse shares native content.
    pub source: usize,
    /// Validated native edge placement for this binding.
    pub settings: PageRegionSettings,
}
/// Atomic section-story creation and binding, published through the existing
/// native property transaction. Invalid/foreign/duplicate inputs allocate nothing.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct DocSectionStoryPlan {
    /// Closed source instructions. Every entry must have at least one binding.
    pub sources: Vec<DocSectionStorySource>,
    /// Unique exact section/role/variant targets.
    pub bindings: Vec<DocSectionStoryBinding>,
}
impl RichDocModel {
    /// Author all requested stories/bindings atomically. Source content, style
    /// families and target adoption use existing native owners. An identical
    /// Existing-only plan is quiet; Blank/Clone always creates a new identity.
    ///
    /// # Panics
    /// Panics if an already validated region or section cannot be resolved in
    /// the private draft, or a freshly authored region is missing. Such a panic
    /// indicates an internal identity invariant violation; invalid caller plans
    /// are rejected before these lookups.
    pub fn author_section_stories(
        &mut self,
        plan: DocSectionStoryPlan,
    ) -> Result<Vec<DocRegionSource>, DocSectionError> {
        for source in &plan.sources {
            if let DocSectionStorySource::Clone(source) | DocSectionStorySource::Existing(source) =
                source
                && !self.owns_region_source(source)
            {
                return Err(DocSectionError::InvalidRegion);
            }
        }
        for (index, binding) in plan.bindings.iter().enumerate() {
            if !self.owns_section(&binding.section) {
                return Err(DocSectionError::UnknownSection);
            }
            if binding.source >= plan.sources.len() || !binding.settings.valid() {
                return Err(DocSectionError::InvalidRegion);
            }
            if plan.bindings[..index].iter().any(|other| {
                other.section == binding.section
                    && other.role == binding.role
                    && other.variant == binding.variant
            }) {
                return Err(DocSectionError::InvalidRegion);
            }
        }
        if (0..plan.sources.len())
            .any(|source| !plan.bindings.iter().any(|binding| binding.source == source))
        {
            return Err(DocSectionError::InvalidRegion);
        }
        let mut draft = self.clone();
        let sources = draft.author_story_sources(plan.sources)?;
        for binding in plan.bindings {
            let mut properties = draft
                .sections
                .entries
                .get(&binding.section.anchor)
                .expect("validated original section")
                .clone();
            let role = match binding.role {
                PageRegionRole::Header => 0,
                PageRegionRole::Footer => 1,
            };
            let choice = DocSectionRegionChoice::Bound(PageRegionBinding {
                region: sources[binding.source].id(),
                settings: binding.settings,
            });
            match binding.variant {
                None => properties.regions[role] = choice,
                Some(variant) => {
                    properties.region_variants[match variant {
                        PageRegionVariant::First => 0,
                        PageRegionVariant::Odd => 1,
                        PageRegionVariant::Even => 2,
                    }][role] = choice
                }
            }
            draft.set_section_properties(&binding.section, properties)?;
        }
        *self = draft;
        Ok(sources)
    }
}

impl DocSectionStoryBinding {
    /// Construct this retained input from its complete explicit source values.
    /// Validation remains with the existing receiving model or renderer.
    pub fn new(
        section: DocSectionId,
        role: PageRegionRole,
        variant: Option<PageRegionVariant>,
        source: usize,
        settings: PageRegionSettings,
    ) -> Self {
        Self {
            section,
            role,
            variant,
            source,
            settings,
        }
    }
}

impl RichDocModel {
    // Shared by root and section plans; one style/object/target adoption path.
    pub(super) fn author_story_sources(
        &mut self,
        instructions: Vec<DocSectionStorySource>,
    ) -> Result<Vec<DocRegionSource>, DocSectionError> {
        for source in &instructions {
            if let DocSectionStorySource::Authored(content) = source {
                Self::validate_region_content(content)
                    .map_err(|_| DocSectionError::InvalidRegion)?;
                // Authored preset packets have no target map. Target-bearing fields
                // must use the existing scoped Clone path, which translates targets.
                if content
                    .iter()
                    .flat_map(|p| p.text.objects())
                    .any(|(_, _, p)| {
                        p.downcast_ref::<super::fields::NativeFieldSource>()
                            .is_some_and(|f| {
                                matches!(f.kind(), super::DocFieldKind::PageReference(_))
                            })
                    })
                {
                    return Err(DocSectionError::InvalidRegion);
                }
            }
        }
        let mut sources = Vec::new();
        for source in instructions {
            let region = match source {
                DocSectionStorySource::Authored(mut content) => {
                    for paragraph in &mut content {
                        paragraph.text = paragraph.text.copied_source();
                    }
                    self.create_region(content)
                        .map_err(|_| DocSectionError::InvalidRegion)?
                }
                DocSectionStorySource::Existing(source) => source.id(),
                DocSectionStorySource::Blank => self
                    .create_region(Vec::new())
                    .map_err(|_| DocSectionError::InvalidRegion)?,
                DocSectionStorySource::Clone(source) => {
                    let content = self
                        .region(source.id())
                        .expect("validated scoped source")
                        .paragraphs()
                        .iter()
                        .map(|paragraph| RegionParagraphContent {
                            text: paragraph.text().copied_source(),
                            props: paragraph.props(),
                            formatting: paragraph.formatting().clone(),
                        })
                        .collect();
                    let region = self
                        .create_region(content)
                        .map_err(|_| DocSectionError::InvalidRegion)?;
                    self.clone_region_targets(source.id(), region)
                        .map_err(|_| DocSectionError::AnchorUnavailable)?;
                    region
                }
            };
            sources.push(
                self.region_source(region)
                    .expect("authored original source"),
            );
        }
        Ok(sources)
    }
}
