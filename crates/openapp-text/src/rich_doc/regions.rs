//! Shared native header/footer source content and document-owned role bindings.
//! Generated pages own prepared occurrences; this store owns editable content
//! exactly once and travels with the existing model/history snapshot.
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;

use super::{DocNoteId, DocParagraph, ParagraphProps, RichDocModel};
use crate::StyledString;
mod root_plan;
mod story;
pub use root_plan::{
    DocRootStoryBinding, DocRootStoryChoice, DocRootStoryPlan, DocStoryPlanError,
    DocStoryRetirement,
};
pub(super) use story::RegionStory;

/// Stable identity of a shared native page-region source in one document.
/// One identity can be reused by several header/footer bindings and physical occurrences without
/// copying the editable source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegionId(u64);
impl RegionId {
    /// The opaque identity value, suitable for stable application-side keys.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// The whole-document page role which selects shared source content.
/// Header and footer bindings choose content and placement separately while sharing the document's
/// original region sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRegionRole {
    /// Content above the body, positioned from the paper's top edge.
    Header,
    /// Content below the body, positioned from the paper's bottom edge.
    Footer,
}
impl PageRegionRole {
    fn index(self) -> usize {
        match self {
            Self::Header => 0,
            Self::Footer => 1,
        }
    }
}

/// Accepted physical occurrence class beside the one source-addressed selection. This distinguishes running-region occurrences from note fragments without duplicating original text or selection ownership.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocStoryOccurrence {
    /// A running source selected by the native header/footer binding.
    Running(PageRegionRole),
    /// One original native note window on this paper; no running binding exists.
    Note {
        /// Scoped model note key, validated against the accepted source.
        note: DocNoteId,
        /// Zero-based fragment ordinal on this paper.
        fragment: usize,
    },
}
/// A physical view hint beside the one native source-addressed selection.
/// Source, original paragraph/window and current preparation must validate it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct RegionOccurrenceHint {
    /// Zero-based generated physical page.
    pub page: usize,
    /// Actual running or note occurrence; notes never masquerade as a footer.
    pub occurrence: DocStoryOccurrence,
}
impl RegionOccurrenceHint {
    /// A running source occurrence on this physical page.
    pub fn new(page: usize, role: PageRegionRole) -> Self {
        Self {
            page,
            occurrence: DocStoryOccurrence::Running(role),
        }
    }
    /// One accepted original note fragment on this physical page.
    pub fn note(page: usize, note: DocNoteId, fragment: usize) -> Self {
        Self {
            page,
            occurrence: DocStoryOccurrence::Note { note, fragment },
        }
    }
    /// Running role when this occurrence is selected by a header/footer binding.
    pub fn running_role(self) -> Option<PageRegionRole> {
        match self.occurrence {
            DocStoryOccurrence::Running(role) => Some(role),
            DocStoryOccurrence::Note { .. } => None,
        }
    }
    /// Accepted note key and this paper's fragment ordinal.
    pub fn note_fragment(self) -> Option<(DocNoteId, usize)> {
        match self.occurrence {
            DocStoryOccurrence::Note { note, fragment } => Some((note, fragment)),
            _ => None,
        }
    }
}

/// How a running story affects the authored physical body edge.
/// This is native geometric intent. File-format sign conventions and import
/// admission remain with the caller; geometric margins stay nonnegative.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PageBodyBoundary {
    /// Grow the margin when running content plus its gap needs more space.
    #[default]
    Expand,
    /// Keep the authored margin even when running content overlaps body ink.
    Fixed,
}
openapp_geo::reflexive_eq!(PageBodyBoundary);

/// Authored placement in document points; content has its natural measured height.
/// Edge distance and body gap are validated before a binding changes; accepted content keeps its
/// naturally measured height.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct PageRegionSettings {
    /// Distance from the role's corresponding physical paper edge.
    pub edge_distance: f32,
    /// Minimum separation between the region's content and the document body.
    pub body_gap: f32,
    /// Optional override of the containing page setup's boundary policy.
    /// None inherits without discarding the page's retained fixed-edge intent.
    pub body_boundary: Option<PageBodyBoundary>,
}

impl PageRegionSettings {
    /// Retain a binding-specific body boundary, or inherit the page setup.
    #[must_use]
    pub fn with_body_boundary(mut self, value: Option<PageBodyBoundary>) -> Self {
        self.body_boundary = value;
        self
    }
    /// This value with [`Self::edge_distance`] set to `edge_distance`.
    #[must_use]
    pub fn with_edge_distance(mut self, edge_distance: f32) -> Self {
        self.edge_distance = edge_distance;
        self
    }

    /// This value with [`Self::body_gap`] set to `body_gap`.
    #[must_use]
    pub fn with_body_gap(mut self, body_gap: f32) -> Self {
        self.body_gap = body_gap;
        self
    }
}
impl Default for PageRegionSettings {
    fn default() -> Self {
        Self {
            edge_distance: 36.0,
            body_gap: 12.0,
            body_boundary: None,
        }
    }
}
impl PageRegionSettings {
    pub(super) fn valid(self) -> bool {
        self.edge_distance.is_finite()
            && self.edge_distance >= 0.0
            && self.body_gap.is_finite()
            && self.body_gap >= 0.0
            && (self.edge_distance + self.body_gap).is_finite()
    }
}

/// One role's choice of shared source and authored placement.
/// Multiple bindings may reference one original region, while each binding keeps its own validated
/// edge distance and body gap.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct PageRegionBinding {
    /// Native source; multiple roles can refer to the same content.
    pub region: RegionId,
    /// This role's placement, independent of any other binding to the source.
    pub settings: PageRegionSettings,
}

impl PageRegionBinding {
    /// A binding of `region` with the default placement settings.
    pub fn new(region: RegionId) -> Self {
        Self {
            region,
            settings: PageRegionSettings::default(),
        }
    }

    /// This value with [`Self::settings`] set to `settings`.
    #[must_use]
    pub fn with_settings(mut self, settings: PageRegionSettings) -> Self {
        self.settings = settings;
        self
    }
}

/// Physical page classes which can override the whole-document role binding.
/// Page zero is first and physically odd. Printed counter restarts/formats
/// do not change this physical occurrence classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRegionVariant {
    /// An explicit first-page choice takes precedence over parity.
    First,
    /// Printed odd pages: zero-based physical pages 0, 2, 4, ...
    Odd,
    /// Printed even pages: zero-based physical pages 1, 3, 5, ...
    Even,
}
impl PageRegionVariant {
    fn index(self) -> usize {
        match self {
            Self::First => 0,
            Self::Odd => 1,
            Self::Even => 2,
        }
    }
}
/// One native override preserves explicit blank intent independently of absence.
/// Inheritance falls back to the applicable binding, whereas an explicit blank suppresses content
/// even when a default source exists.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum PageRegionOverride {
    /// Fall through to parity (on the first page), then the default binding.
    #[default]
    Inherit,
    /// This physical role is explicitly empty, even if its default is bound.
    Blank,
    /// Reuse one existing original source with this variant's placement.
    Bound(PageRegionBinding),
}

/// Retained first/even class activation, independent of its latent binding.
/// None preserves legacy override-driven behavior. Explicit false disables a
/// class without discarding its source; true uses the class, including a blank
/// result when it has no associated source. Parity remains physical.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PageRegionActivation {
    /// Whether the section's first-page class is selected.
    pub first: Option<bool>,
    /// Whether physically even pages use the even class rather than ordinary roles.
    pub even: Option<bool>,
}
openapp_geo::reflexive_eq!(PageRegionActivation);

/// Owned initial/replacement content, without caller-supplied native identity.
/// The containing model allocates paragraph identities when inserting this owned text, formatting
/// and paragraph-property payload.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct RegionParagraphContent {
    /// Named paragraph defaults and explicit direct property intent.
    pub formatting: super::ParagraphFormatting,
    /// Existing native styled text, including inline-object payload identity.
    pub text: StyledString,
    /// Existing native paragraph properties, consumed by the shared layout.
    pub props: ParagraphProps,
}

impl RegionParagraphContent {
    /// This value with [`Self::formatting`] set to `formatting`.
    #[must_use]
    pub fn with_formatting(mut self, formatting: super::ParagraphFormatting) -> Self {
        self.formatting = formatting;
        self
    }

    /// This value with [`Self::text`] set to `text`.
    #[must_use]
    pub fn with_text(mut self, text: StyledString) -> Self {
        self.text = text;
        self
    }

    /// This value with [`Self::props`] set to `props`.
    #[must_use]
    pub fn with_props(mut self, props: ParagraphProps) -> Self {
        self.props = props;
        self
    }
}

/// Shared editable source; paragraphs use the document's global block allocator.
/// All mutation passes through the containing RichDocModel's native methods.
#[derive(Debug, Clone)]
pub struct DocRegion {
    id: RegionId,
    version: u64,
    identity: Rc<()>,
    paragraphs: Vec<DocParagraph>,
}
impl DocRegion {
    /// Stable source identity, independent of page occurrences and role bindings.
    pub fn id(&self) -> RegionId {
        self.id
    }
    /// Native revision of this source's current paragraph content.
    pub fn version(&self) -> u64 {
        self.version
    }
    /// Immutable native paragraphs; an empty input still creates one paragraph.
    pub fn paragraphs(&self) -> &[DocParagraph] {
        &self.paragraphs
    }
}

/// Why a native region operation was rejected without changing the document.
/// Missing sources, invalid placement settings and exhausted identities are refused before any
/// region content or binding is changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionError {
    /// The requested source no longer exists in this document.
    UnknownRegion,
    /// A note original cannot be rebound as a repeating header/footer story.
    UnsupportedStory,
    /// Edge distance or gap is non-finite, negative, or their sum is non-finite.
    InvalidSettings,
    /// The document's region identity space is exhausted.
    IdExhausted,
}
impl fmt::Display for RegionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnsupportedStory => "note source cannot become a page-region binding",
            Self::UnknownRegion => "page region source does not exist",
            Self::InvalidSettings => "page region settings must be finite and nonnegative",
            Self::IdExhausted => "document region identities exhausted",
        })
    }
}
impl std::error::Error for RegionError {}

#[derive(Debug, Clone, Default)]
pub(super) struct RegionStore {
    entries: BTreeMap<RegionId, DocRegion>,
    bindings: [Option<PageRegionBinding>; 2],
    overrides: [[PageRegionOverride; 2]; 3],
    activation: PageRegionActivation,
    next_id: u64,
}
impl RegionStore {
    /// Restore exact source/bindings while retaining the allocation highwater.
    pub(super) fn restore_from(&mut self, snapshot: &Self) {
        self.entries.clone_from(&snapshot.entries);
        self.bindings = snapshot.bindings;
        self.overrides = snapshot.overrides;
        self.activation = snapshot.activation;
        self.next_id = self.next_id.max(snapshot.next_id);
    }
}

impl RichDocModel {
    pub(super) fn touch_region_object(
        &mut self,
        region: RegionId,
        index: usize,
        id: crate::ObjectId,
    ) -> bool {
        let Some(source) = self.regions.entries.get_mut(&region) else {
            return false;
        };
        let Some(paragraph) = source.paragraphs.get_mut(index) else {
            return false;
        };
        if !paragraph.text.edit().touch_object(id) {
            return false;
        }
        self.touch_region_paragraph(region, index);
        true
    }

    pub(super) fn reorder_region_paragraphs(
        &mut self,
        region: RegionId,
        source: std::ops::Range<usize>,
        boundary: usize,
    ) -> bool {
        let Some(story) = self.regions.entries.get_mut(&region) else {
            return false;
        };
        let Some(moved) = super::block_movement::reorder(&mut story.paragraphs, source, boundary)
        else {
            return false;
        };
        for index in moved {
            self.touch_region_paragraph(region, index);
        }
        true
    }
    pub(super) fn touch_region_paragraph(&mut self, region: RegionId, index: usize) {
        self.version += 1;
        let version = self.version;
        let source = self
            .regions
            .entries
            .get_mut(&region)
            .expect("validated native source");
        source.version = version;
        source.paragraphs[index].version = version;
    }

    fn mint_region_content(
        &mut self,
        mut content: Vec<RegionParagraphContent>,
    ) -> Vec<DocParagraph> {
        if content.is_empty() {
            content.push(RegionParagraphContent::default());
        }
        // Both callers validated the native source/allocation before this
        // guaranteed replacement. One bank plan covers all reached carriers.
        let mut adoption = super::named_styles::StyleAdoption::new(&self.styles, &self.lists);
        for paragraph in &mut content {
            adoption.props(&mut paragraph.props);
            adoption.text(&mut paragraph.text);
            paragraph.formatting = adoption.formatting(&paragraph.formatting);
        }
        let paragraphs = content
            .into_iter()
            .map(|paragraph| {
                let mut native = self.mint_paragraph_with(paragraph.text, paragraph.props);
                native.formatting = paragraph.formatting;
                native
            })
            .collect();
        adoption.commit(self);
        paragraphs
    }

    /// Create shared native content without binding it to a header/footer role.
    /// Empty content creates one paragraph; the model supplies every identity.
    /// Combine creation/binding in the existing transaction for one Undo step.
    pub fn create_region(
        &mut self,
        content: Vec<RegionParagraphContent>,
    ) -> Result<RegionId, RegionError> {
        Self::validate_region_content(&content)?;
        let next = self
            .regions
            .next_id
            .checked_add(1)
            .ok_or(RegionError::IdExhausted)?;
        let id = RegionId(self.regions.next_id);
        let mut paragraphs = self.mint_region_content(content);
        self.version += 1;
        for paragraph in &mut paragraphs {
            paragraph.version = self.version;
        }
        self.regions.entries.insert(
            id,
            DocRegion {
                id,
                version: self.version,
                identity: Rc::new(()),
                paragraphs,
            },
        );
        self.regions.next_id = next;
        Ok(id)
    }
    pub(super) fn validate_region_content(
        content: &[RegionParagraphContent],
    ) -> Result<(), RegionError> {
        if content.iter().any(|p| {
            p.props
                .admitted(super::ParagraphAdmission::OriginalSource)
                .is_err()
                || p.text
                    .current_styles()
                    .any(|s| s.font_size.is_some_and(|v| !v.is_finite() || v <= 0.0))
        }) {
            return Err(RegionError::InvalidSettings);
        }
        if content
            .iter()
            .flat_map(|p| p.text.objects())
            .any(|(_, _, p)| {
                p.downcast_ref::<super::fields::NativeFieldSource>()
                    .is_some_and(|f| matches!(f.kind(), super::DocFieldKind::NoteReference(_)))
            })
        {
            return Err(RegionError::UnsupportedStory);
        }
        Ok(())
    }

    /// Opaque whole-content replacement, preserving the source identity/bindings.
    /// Replacement paragraphs receive fresh global identities in one mutation.
    /// Interactive identity-preserving editing uses the unified story adapter.
    pub fn replace_region_content(
        &mut self,
        region: RegionId,
        content: Vec<RegionParagraphContent>,
    ) -> Result<(), RegionError> {
        Self::validate_region_content(&content)?;
        let source = self
            .regions
            .entries
            .get(&region)
            .ok_or(RegionError::UnknownRegion)?;
        let retired: Vec<_> = source
            .paragraphs
            .iter()
            .map(|paragraph| paragraph.id())
            .collect();
        let identity = source.identity.clone();
        let mut paragraphs = self.mint_region_content(content);
        for block in retired {
            self.transform_anchors(super::AnchorChange::RemoveBlock(block));
        }
        self.version += 1;
        for paragraph in &mut paragraphs {
            paragraph.version = self.version;
        }
        self.regions.entries.insert(
            region,
            DocRegion {
                id: region,
                version: self.version,
                identity,
                paragraphs,
            },
        );
        Ok(())
    }

    /// Remove native source and all its role bindings in the same mutation.
    /// A missing source is a version-silent no-op.
    pub fn remove_region(&mut self, region: RegionId) -> bool {
        if self.notes.entries.contains_key(&DocNoteId(region)) {
            return false;
        }
        let Some(source) = self.regions.entries.get(&region) else {
            return false;
        };
        let retired: Vec<_> = source
            .paragraphs
            .iter()
            .map(|paragraph| paragraph.id())
            .collect();
        for block in retired {
            self.transform_anchors(super::AnchorChange::RemoveBlock(block));
        }
        self.regions.entries.remove(&region);
        for section in self.sections.entries.values_mut() {
            for choice in section
                .regions
                .iter_mut()
                .chain(section.region_variants.iter_mut().flatten())
            {
                if matches!(*choice,super::DocSectionRegionChoice::Bound(binding)if binding.region==region)
                {
                    *choice = super::DocSectionRegionChoice::Blank;
                }
            }
        }
        for binding in &mut self.regions.bindings {
            if binding.is_some_and(|binding| binding.region == region) {
                *binding = None;
            }
        }
        for variant in &mut self.regions.overrides {
            for choice in variant {
                if matches!(*choice, PageRegionOverride::Bound(binding) if binding.region == region)
                {
                    // Retiring an explicit source must not resurrect a default
                    // header/footer by turning explicit blank intent into inherit.
                    *choice = PageRegionOverride::Blank;
                }
            }
        }
        self.version += 1;
        true
    }

    /// Read shared source without exposing independently mutable content.
    pub fn region(&self, region: RegionId) -> Option<&DocRegion> {
        self.regions.entries.get(&region)
    }

    /// Read the whole-document role's native binding, if any.
    pub fn page_region(&self, role: PageRegionRole) -> Option<PageRegionBinding> {
        self.regions.bindings[role.index()]
    }

    pub(super) fn validate_page_region_binding(
        &self,
        binding: PageRegionBinding,
    ) -> Result<(), RegionError> {
        if self.notes.entries.contains_key(&DocNoteId(binding.region)) {
            return Err(RegionError::UnsupportedStory);
        }
        if !binding.settings.valid() {
            return Err(RegionError::InvalidSettings);
        }
        if !self.regions.entries.contains_key(&binding.region) {
            return Err(RegionError::UnknownRegion);
        }
        Ok(())
    }

    /// Read the authored choice for one physical variant and role.
    pub fn page_region_override(
        &self,
        variant: PageRegionVariant,
        role: PageRegionRole,
    ) -> PageRegionOverride {
        self.regions.overrides[variant.index()][role.index()]
    }

    /// Resolve one physical page's role without copying or mutating source text.
    /// First-page explicit Blank/Bound wins; Inherit falls through to parity.
    pub fn page_region_for_page(
        &self,
        role: PageRegionRole,
        page: usize,
    ) -> Option<PageRegionBinding> {
        Self::resolve_region_binding_in(
            &self.regions.bindings,
            &self.regions.overrides,
            self.regions.activation,
            role,
            page,
            page == 0,
        )
    }

    /// Enumerate every owned source, including unbound content needed by file factories.
    pub fn all_region_sources(&self) -> Vec<RegionId> {
        self.regions.entries.keys().copied().collect()
    }
    pub(super) fn replace_region_object_payload(
        &mut self,
        region: RegionId,
        paragraph: usize,
        object: crate::ObjectId,
        payload: std::rc::Rc<dyn std::any::Any>,
    ) -> bool {
        let Some(source) = self.regions.entries.get_mut(&region) else {
            return false;
        };
        let Some(paragraph_source) = source.paragraphs.get_mut(paragraph) else {
            return false;
        };
        if !paragraph_source
            .text
            .edit()
            .replace_object_payload(object, payload)
        {
            return false;
        }
        self.touch_region_paragraph(region, paragraph);
        true
    }
    /// Distinct configured native sources, including variant templates which
    /// have no occurrence on the currently generated physical pages.
    /// The existing binding store is the only authority; reads mint no identity.
    pub fn page_region_sources(&self) -> Vec<RegionId> {
        let mut sources = Vec::new();
        for role in [PageRegionRole::Header, PageRegionRole::Footer] {
            let slot = role.index();
            for binding in std::iter::once(self.regions.bindings[slot])
                .chain(
                    self.regions
                        .overrides
                        .iter()
                        .map(|choices| match choices[slot] {
                            PageRegionOverride::Bound(binding) => Some(binding),
                            _ => None,
                        }),
                )
                .flatten()
            {
                if !sources.contains(&binding.region) {
                    sources.push(binding.region);
                }
            }
        }
        for section in self.sections() {
            for choice in section
                .properties
                .regions
                .iter()
                .chain(section.properties.region_variants.iter().flatten())
            {
                if let super::DocSectionRegionChoice::Bound(binding) = choice
                    && !sources.contains(&binding.region)
                {
                    sources.push(binding.region);
                }
            }
        }
        sources
    }

    /// A value-only snapshot for this document's existing native preparation.
    pub(crate) fn page_region_bindings(
        &self,
    ) -> ([Option<PageRegionBinding>; 2], [[PageRegionOverride; 2]; 3]) {
        (self.regions.bindings, self.regions.overrides)
    }
    /// ONE physical-page selector shared by model queries and native preparation.
    /// Read the retained root policy for complete source factories.
    pub fn page_region_activation(&self) -> PageRegionActivation {
        self.regions.activation
    }
    /// Change activation without changing dormant source associations.
    pub fn set_page_region_activation(&mut self, value: PageRegionActivation) -> bool {
        if self.regions.activation == value {
            return false;
        }
        self.regions.activation = value;
        self.version += 1;
        true
    }
    pub(crate) fn resolve_region_binding_in(
        defaults: &[Option<PageRegionBinding>; 2],
        overrides: &[[PageRegionOverride; 2]; 3],
        activation: PageRegionActivation,
        role: PageRegionRole,
        page: usize,
        first: bool,
    ) -> Option<PageRegionBinding> {
        let slot = role.index();
        let explicit = |choice| match choice {
            PageRegionOverride::Inherit => None,
            PageRegionOverride::Blank => Some(None),
            PageRegionOverride::Bound(binding) => Some(Some(binding)),
        };
        if first && activation.first != Some(false) {
            if let Some(value) = explicit(overrides[0][slot]) {
                return value;
            }
            if activation.first == Some(true) {
                return None;
            }
        }
        if page % 2 == 1 && activation.even == Some(false) {
            return explicit(overrides[1][slot]).unwrap_or(defaults[slot]);
        }
        let parity = if page % 2 == 0 { 1 } else { 2 };
        explicit(overrides[parity][slot]).unwrap_or_else(|| {
            if parity == 2 && activation.even == Some(true) {
                None
            } else {
                defaults[slot]
            }
        })
    }

    /// Set one override through the containing model's single revision/history.
    /// Invalid source/settings and identical choices are version silent.
    pub fn set_page_region_override(
        &mut self,
        variant: PageRegionVariant,
        role: PageRegionRole,
        choice: PageRegionOverride,
    ) -> Result<bool, RegionError> {
        if let PageRegionOverride::Bound(binding) = choice {
            self.validate_page_region_binding(binding)?;
        }
        let current = &mut self.regions.overrides[variant.index()][role.index()];
        if *current == choice {
            return Ok(false);
        }
        *current = choice;
        self.version += 1;
        Ok(true)
    }

    /// Bind/unbind a role; true means changed, false means an identical binding.
    /// Settings/identity rejection occurs before any version or allocation change.
    /// Finite content/settings that exhaust measured page space remain native
    /// state and are reported by the separate current-revision layout result.
    pub fn set_page_region(
        &mut self,
        role: PageRegionRole,
        binding: Option<PageRegionBinding>,
    ) -> Result<bool, RegionError> {
        if let Some(value) = binding {
            self.validate_page_region_binding(value)?;
        }
        let current = &mut self.regions.bindings[role.index()];
        if *current == binding {
            return Ok(false);
        }
        *current = binding;
        self.version += 1;
        Ok(true)
    }

    /// Root restore calls this AFTER restoring source and re-stamping body.
    /// The SAME monotonic native counter prevents stale paragraph cache keys.
    pub(super) fn restamp_regions(&mut self) {
        for region in self.regions.entries.values_mut() {
            for paragraph in &mut region.paragraphs {
                self.version += 1;
                paragraph.version = self.version;
            }
            region.version = self.version;
        }
    }
}

impl RichDocModel {
    pub(super) fn region_has_character_references(&self, id: &super::CharacterStyleId) -> bool {
        self.regions
            .entries
            .values()
            .flat_map(|r| &r.paragraphs)
            .any(|p| {
                p.text
                    .current_styles()
                    .any(|s| s.named_style.as_ref().is_some_and(|b| b.id() == id))
            })
    }
    pub(super) fn refresh_region_character_references(
        &mut self,
        map: &impl Fn(&super::RichStyle) -> super::RichStyle,
    ) {
        for region in self.regions.entries.values_mut() {
            let mut changed = false;
            for p in &mut region.paragraphs {
                if p.text.edit().map_current_styles(map) {
                    p.version = self.version;
                    changed = true;
                }
            }
            if changed {
                region.version = self.version;
            }
        }
    }
}

impl RichDocModel {
    pub(super) fn region_has_paragraph_references(&self, id: &super::ParagraphStyleId) -> bool {
        self.regions
            .entries
            .values()
            .flat_map(|r| &r.paragraphs)
            .any(|p| {
                p.formatting
                    .named_style
                    .as_ref()
                    .is_some_and(|b| b.id() == id)
            })
    }
    pub(super) fn refresh_region_paragraph_references(
        &mut self,
        map: &impl Fn(&mut super::ParagraphFormatting) -> bool,
    ) {
        for region in self.regions.entries.values_mut() {
            let mut changed = false;
            for p in &mut region.paragraphs {
                if map(&mut p.formatting) {
                    p.version = self.version;
                    changed = true;
                }
            }
            if changed {
                region.version = self.version;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_identity_exhaustion_precedes_paragraph_minting_and_revision_change() {
        let mut model = RichDocModel::new();
        model.regions.next_id = u64::MAX;
        let before = (model.version, model.next_id);
        assert_eq!(
            model.create_region(Vec::new()),
            Err(RegionError::IdExhausted)
        );
        assert_eq!((model.version, model.next_id), before);
        assert!(model.regions.entries.is_empty());
        assert_eq!(model.regions.next_id, u64::MAX);
    }
}

#[cfg(test)]
mod variant_tests;

openapp_geo::reflexive_eq!(PageRegionVariant);
impl openapp_geo::MemoEq for PageRegionOverride {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Inherit, Self::Inherit) | (Self::Blank, Self::Blank) => true,
            (Self::Bound(a), Self::Bound(b)) => {
                a.region == b.region
                    && openapp_geo::MemoEq::memo_eq(
                        &a.settings.edge_distance,
                        &b.settings.edge_distance,
                    )
                    && openapp_geo::MemoEq::memo_eq(&a.settings.body_gap, &b.settings.body_gap)
            }
            _ => false,
        }
    }
}

impl RichDocModel {
    pub(super) fn set_inserted_region_object_style(
        &mut self,
        region: RegionId,
        paragraph: usize,
        pos: crate::BytePos,
        style: super::RichStyle,
    ) {
        use crate::StyledTextModel as _;
        self.regions
            .entries
            .get_mut(&region)
            .expect("new region object")
            .paragraphs[paragraph]
            .text
            .edit()
            .set_style(
                pos..crate::BytePos(pos.0 + crate::OBJECT_REPLACEMENT.len_utf8()),
                style,
            );
        self.touch_region_paragraph(region, paragraph);
    }
}

/// Scoped receipt of an original region source. Numeric identities from another
/// document cannot authorize cloning or binding. Native history retains this
/// receipt with the existing source record; retirement makes it unavailable.
#[derive(Clone, Debug)]
pub struct DocRegionSource {
    id: RegionId,
    identity: Rc<()>,
}
impl PartialEq for DocRegionSource {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && Rc::ptr_eq(&self.identity, &other.identity)
    }
}
impl Eq for DocRegionSource {}
impl DocRegionSource {
    pub(super) fn native_identity(&self) -> Rc<()> {
        self.identity.clone()
    }
    /// Existing native source key, independent of physical occurrences.
    pub fn id(&self) -> RegionId {
        self.id
    }
}
impl RichDocModel {
    /// Capture a scoped source receipt without minting another native identity.
    pub fn region_source(&self, id: RegionId) -> Option<DocRegionSource> {
        self.region(id).map(|source| DocRegionSource {
            id,
            identity: source.identity.clone(),
        })
    }
    pub(super) fn owns_region_source(&self, source: &DocRegionSource) -> bool {
        self.region(source.id)
            .is_some_and(|record| Rc::ptr_eq(&record.identity, &source.identity))
    }
}
