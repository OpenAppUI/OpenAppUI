//! Page-owned immutable occurrence geometry over shared native source content.
use super::{DocLayoutIndex, DocPageLayout, PageAssignment};
use crate::doc_layout::{BlockLayout, RegionPreparation};
use crate::{PageRegionRole, PageSetup, RegionId};
use openapp_geo::space::{Local, Rect};
use std::rc::{Rc, Weak};

/// A current native page cannot be prepared without losing region/body content.
/// Callers must handle the refusal before publishing geometry; an old page list is not a substitute
/// for a failed current preparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRegionLayoutError {
    /// Native notes could not be placed without dropping/overlapping source.
    Notes(crate::DocNoteLayoutError),
    /// Low-level pagination lacks the field-aware print preparation request.
    /// Use `DocLayoutIndex::prepare_pages` for a source containing fields.
    FieldPreparationRequired,
    /// A native source-position continuation could not be shaped exactly.
    InvalidParagraphContinuation {
        /// Original body paragraph, never a generated page identity.
        block: crate::BlockId,
        /// Exact UTF-8 continuation byte in that paragraph.
        byte: usize,
    },

    /// Invalid or inconsistent prepared table progress prevents publication.
    InvalidTableProgress {
        /// Original table block; no copied page/cell identity is created.
        block: crate::BlockId,
        /// Original zero-based row whose prepared progress is invalid.
        row: usize,
    },

    /// A selected source produced nonfinite native metrics or placement.
    NonFiniteRegionMeasurement {
        /// Zero-based generated page being prepared.
        page: usize,
        /// Shared native source whose measurement failed.
        region: RegionId,
    },
    /// Finite accepted source/settings leave no positive body height.
    NoUsableBody {
        /// Zero-based generated page being prepared.
        page: usize,
    },
}
openapp_geo::reflexive_eq!(PageRegionLayoutError);

impl std::fmt::Display for PageRegionLayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Notes(error) => std::fmt::Display::fmt(error, f),
            Self::InvalidParagraphContinuation { block, byte } => write!(
                f,
                "paragraph {:?} cannot continue at original byte {}",
                block, byte
            ),
            Self::FieldPreparationRequired => {
                f.write_str("native fields require DocLayoutIndex::prepare_pages")
            }
            Self::InvalidTableProgress { block, row } => write!(
                f,
                "table {:?} row {} cannot advance prepared content",
                block,
                row.saturating_add(1)
            ),

            Self::NonFiniteRegionMeasurement { page, .. } => write!(
                f,
                "page {} has non-finite header/footer content",
                page.saturating_add(1)
            ),
            Self::NoUsableBody { page } => {
                write!(f, "page {} has no usable body area", page.saturating_add(1))
            }
        }
    }
}
impl std::error::Error for PageRegionLayoutError {}
#[derive(Clone)]
pub(super) struct RegionOccurrence {
    pub(super) region: RegionId,
    settings: crate::PageRegionSettings,
    pub(super) rect: Rect<Local>,
    pub(super) entries: Rc<[BlockLayout]>,
}
#[derive(Debug, Clone)]
pub(super) struct PageRegionGeometry {
    pub(super) setup: PageSetup,
    pub(super) body: Rect<Local>,
    pub(super) columns: Vec<Rect<Local>>,
    pub(super) occurrences: [Option<RegionOccurrence>; 2],
}
// Original selected binding and native height. This transient input is shared
// by committed preparation and the same geometry-only provisional projection.
#[derive(Clone)]
struct RegionGeometryInput {
    binding: crate::PageRegionBinding,
    height: f32,
    entries: Rc<[BlockLayout]>,
}
impl PageRegionGeometry {
    fn prepare_section(
        regions: &RegionPreparation,
        setup: PageSetup,
        page: usize,
        first: usize,
    ) -> Result<Self, PageRegionLayoutError> {
        let mut inputs = [None, None];
        for (slot, role) in [PageRegionRole::Header, PageRegionRole::Footer]
            .into_iter()
            .enumerate()
        {
            let Some(binding) = regions.binding_at_section(page, first, role) else {
                continue;
            };
            let source = regions
                .sources
                .get(&binding.region)
                .and_then(|source| source.as_ref().ok())
                .ok_or(PageRegionLayoutError::NonFiniteRegionMeasurement {
                    page,
                    region: binding.region,
                })?;
            inputs[slot] = Some(RegionGeometryInput {
                binding,
                height: source.height,
                entries: Rc::clone(&source.entries),
            });
        }
        Self::from_inputs(setup, page, inputs, false)
    }
    fn frame_on_paper(paper: &Self, setup: PageSetup, page: usize) -> Option<Self> {
        Self::frame_on_paper_in_context(paper, setup, page, false)
    }
    fn frame_on_paper_in_context(
        paper: &Self,
        mut setup: PageSetup,
        page: usize,
        provisional: bool,
    ) -> Option<Self> {
        setup.page_width = paper.setup.page_width;
        setup.page_height = paper.setup.page_height;
        if setup.clone().normalized().as_ref() != Some(&setup) {
            return None;
        }
        let inputs = std::array::from_fn(|slot| {
            paper.occurrences[slot]
                .as_ref()
                .map(|occurrence| RegionGeometryInput {
                    binding: crate::PageRegionBinding {
                        region: occurrence.region,
                        settings: occurrence.settings,
                    },
                    height: occurrence.rect.size.height,
                    entries: Rc::clone(&occurrence.entries),
                })
        });
        Self::from_inputs(setup, page, inputs, provisional).ok()
    }
    fn from_inputs(
        setup: PageSetup,
        page: usize,
        inputs: [Option<RegionGeometryInput>; 2],
        provisional: bool,
    ) -> Result<Self, PageRegionLayoutError> {
        let mut top = setup.margin_top;
        let mut bottom = setup.page_height - setup.margin_bottom;
        let mut occurrences = [None, None];
        for (slot, input) in inputs.into_iter().enumerate() {
            let Some(input) = input else {
                continue;
            };
            let binding = input.binding;
            let height = input.height;
            let role = if slot == 0 {
                PageRegionRole::Header
            } else {
                PageRegionRole::Footer
            };
            let y = match role {
                PageRegionRole::Header => binding.settings.edge_distance,
                PageRegionRole::Footer => {
                    setup.page_height - binding.settings.edge_distance - height
                }
            };
            let reserve = match role {
                PageRegionRole::Header => y + height + binding.settings.body_gap,
                PageRegionRole::Footer => y - binding.settings.body_gap,
            };
            if !height.is_finite() || height < 0.0 || !y.is_finite() || !reserve.is_finite() {
                return Err(PageRegionLayoutError::NonFiniteRegionMeasurement {
                    page,
                    region: binding.region,
                });
            }
            let policy = binding.settings.body_boundary.unwrap_or(match role {
                PageRegionRole::Header => setup.header_body_boundary,
                PageRegionRole::Footer => setup.footer_body_boundary,
            });
            if policy == crate::PageBodyBoundary::Expand {
                match role {
                    PageRegionRole::Header => top = top.max(reserve),
                    PageRegionRole::Footer => bottom = bottom.min(reserve),
                }
            }
            occurrences[slot] = Some(RegionOccurrence {
                region: binding.region,
                settings: binding.settings,
                rect: Rect::new(setup.margin_left, y, setup.content_width(), height),
                entries: input.entries,
            });
        }
        if !top.is_finite() || !bottom.is_finite() || (!provisional && bottom <= top) {
            return Err(PageRegionLayoutError::NoUsableBody { page });
        }
        // Provisional text may temporarily occupy the paper. Its fixed body
        // destinations become explicitly clipped empty; commit still uses the
        // same strict NoUsableBody failure instead of accepting lost content.
        let body = Rect::new(
            setup.margin_left,
            top,
            setup.content_width(),
            (bottom - top).max(0.0),
        );
        let columns = (0..setup.effective_column_count())
            .map(|column| {
                let mut rect = setup.column_rect(column).expect("authored column count");
                rect.origin.y = top;
                rect.size.height = body.size.height;
                rect
            })
            .collect();
        Ok(Self {
            setup,
            body,
            columns,
            occurrences,
        })
    }
}

// BlockLayout intentionally has no Debug requirement; retain only native IDs
// and geometry in this derived page receipt's diagnostic representation.
impl std::fmt::Debug for RegionOccurrence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegionOccurrence")
            .field("region", &self.region)
            .field("rect", &self.rect)
            .field("paragraph_count", &self.entries.len())
            .finish()
    }
}

// Exact source identities, not hashed glyphs, model clocks or allocation epochs.
#[derive(Debug, Clone)]
pub(super) struct RegionGeometryKey {
    activation: crate::PageRegionActivation,
    bindings: [Option<crate::PageRegionBinding>; 2],
    overrides: [[crate::PageRegionOverride; 2]; 3],
    shapes: Vec<(RegionId, Option<Weak<[BlockLayout]>>)>,
}
impl RegionGeometryKey {
    fn of(regions: &RegionPreparation) -> Self {
        Self {
            activation: regions.activation,
            bindings: regions.bindings,
            overrides: regions.overrides,
            shapes: regions
                .sources
                .iter()
                .map(|(&id, source)| {
                    (
                        id,
                        source
                            .as_ref()
                            .ok()
                            .map(|source| Rc::downgrade(&source.entries)),
                    )
                })
                .collect(),
        }
    }
}
impl PartialEq for RegionGeometryKey {
    fn eq(&self, other: &Self) -> bool {
        self.activation == other.activation
            && self.bindings == other.bindings
            && self.overrides == other.overrides
            && self.shapes.len() == other.shapes.len()
            && self
                .shapes
                .iter()
                .zip(&other.shapes)
                .all(|((id, a), (other_id, b))| {
                    id == other_id
                        && match (a, b) {
                            (Some(a), Some(b)) => Weak::ptr_eq(a, b),
                            (None, None) => true,
                            _ => false,
                        }
                })
    }
}

impl PageAssignment {
    /// True only for native paper inserted to satisfy an odd/even section break.
    /// This paper remains in physical counts and output ranges even when its
    /// section explicitly suppresses header/footer occurrences.
    pub fn is_automatic_padding(&self) -> bool {
        self.automatic_padding
    }
    pub(crate) fn numbering_section(
        &self,
        slice: Option<&super::BlockSlice>,
    ) -> Option<crate::BlockId> {
        if let Some(slice) = slice
            && let Some(index) = self
                .slices
                .iter()
                .position(|item| std::ptr::eq(item, slice))
        {
            return self
                .frames
                .iter()
                .find(|frame| index >= frame.start && index < frame.end)
                .map_or(self.section, |frame| frame.section);
        }
        self.section
    }
    /// Project one selected region height through the same canonical margin,
    /// paper-edge and body-gap policy without preparing native text or carving
    /// any new physical page. Original slices, table progress, source identities
    /// and native paragraph references are retained in the returned view.
    ///
    /// This is geometry-only provisional state: callers supply the original
    /// setup/page ordinal and pair the view with their accepted current native
    /// paragraph. The committed page remains unchanged. A temporary exhausted
    /// body has zero visible height; ordinary committed preparation still
    /// returns `NoUsableBody`. Invalid height or an unbound role returns `None`.
    pub fn with_provisional_region_height(
        &self,
        setup: PageSetup,
        page: usize,
        role: PageRegionRole,
        height: f32,
    ) -> Option<Self> {
        if !height.is_finite() || height < 0.0 {
            return None;
        }
        let geometry = self.geometry.as_ref()?;
        let mut inputs = std::array::from_fn(|slot| {
            geometry.occurrences[slot]
                .as_ref()
                .map(|occurrence| RegionGeometryInput {
                    binding: crate::PageRegionBinding {
                        region: occurrence.region,
                        settings: occurrence.settings,
                    },
                    height: occurrence.rect.size.height,
                    entries: Rc::clone(&occurrence.entries),
                })
        });
        let slot = match role {
            PageRegionRole::Header => 0,
            PageRegionRole::Footer => 1,
        };
        inputs[slot].as_mut()?.height = height;
        let mut projected = self.clone();
        let mut paper = PageRegionGeometry::from_inputs(setup, page, inputs, true).ok()?;
        let note_limit = if self
            .notes
            .iter()
            .any(|note| note.kind() == crate::DocNoteKind::Footnote)
        {
            geometry.body.origin.y + geometry.body.size.height
        } else {
            f32::MAX
        };
        paper.body.size.height = (note_limit.min(paper.body.origin.y + paper.body.size.height)
            - paper.body.origin.y)
            .max(0.0);
        for column in &mut paper.columns {
            column.size.height =
                (note_limit.min(column.origin.y + column.size.height) - column.origin.y).max(0.0);
        }
        let delta = paper.body.origin.y - geometry.body.origin.y;
        for frame in &mut projected.frames {
            let mut current = PageRegionGeometry::frame_on_paper_in_context(
                &paper,
                frame.geometry.setup.clone(),
                page,
                true,
            )?;
            let top = frame.geometry.body.origin.y + delta;
            let bottom = (frame.geometry.body.origin.y + frame.geometry.body.size.height + delta)
                .min(current.body.origin.y + current.body.size.height)
                .min(note_limit);
            if !top.is_finite() || !bottom.is_finite() {
                return None;
            }
            current.body.origin.y = top;
            current.body.size.height = (bottom - top).max(0.0);
            for column in &mut current.columns {
                column.origin.y = top;
                column.size.height = current.body.size.height;
            }
            frame.geometry = current;
        }
        projected.geometry = Some(paper);
        Some(projected)
    }
    /// Physical paper dimensions of this immutable generated page.
    ///
    /// # Panics
    ///
    /// If the page carries no prepared geometry (a page the layout never published).
    pub fn page_setup(&self) -> &PageSetup {
        &self.geometry.as_ref().expect("prepared page").setup
    }
    /// Exact destination for a slice, including a section interval sharing
    /// this physical paper. The slice must belong to this assignment.
    pub fn slice_column_rect(&self, slice: &super::BlockSlice) -> Option<Rect<Local>> {
        let index = self
            .slices
            .iter()
            .position(|candidate| std::ptr::eq(candidate, slice))?;
        self.frames
            .iter()
            .find(|frame| index >= frame.start && index < frame.end)
            .and_then(|frame| frame.geometry.columns.get(slice.column as usize).copied())
            .or_else(|| self.column_rect(slice.column))
    }
    /// Authored native frame setup for this original slice. Shared-page paper
    /// dimensions remain those of the physical page until the next paper.
    pub fn slice_page_setup(&self, slice: &super::BlockSlice) -> Option<&PageSetup> {
        let index = self
            .slices
            .iter()
            .position(|candidate| std::ptr::eq(candidate, slice))?;
        self.frames
            .iter()
            .find(|frame| index >= frame.start && index < frame.end)
            .map(|frame| &frame.geometry.setup)
            .or_else(|| self.geometry.as_ref().map(|geometry| &geometry.setup))
    }
    /// Actual prepared body band in paper-local document points.
    ///
    /// # Panics
    ///
    /// If the page carries no prepared geometry (a page the layout never published).
    pub fn body_rect(&self) -> Rect<Local> {
        self.geometry
            .as_ref()
            .expect("published page has prepared geometry")
            .body
    }
    /// Actual prepared body column; independent of authored margin recomputation.
    ///
    /// # Panics
    ///
    /// If the page carries no prepared geometry (a page the layout never published).
    pub fn column_rect(&self, column: u32) -> Option<Rect<Local>> {
        self.geometry
            .as_ref()
            .expect("published page has prepared geometry")
            .columns
            .get(column as usize)
            .copied()
    }
    /// The accepted original running/note source described by this view hint.
    /// The caller still validates source versions against its current model.
    pub fn story_layout(
        &self,
        hint: crate::RegionOccurrenceHint,
    ) -> Option<(RegionId, Rect<Local>, &[BlockLayout])> {
        if let Some(role) = hint.running_role() {
            return self.region_layout(role);
        }
        let (id, fragment) = hint.note_fragment()?;
        let note = self.notes.get(fragment)?;
        (note.source().id() == id).then(|| (note.source().region_id(), note.rect(), note.entries()))
    }
    /// Geometry-only projection of an accepted native note preedit. Original
    /// pages/body slices and source windows stay fixed until native commit.
    /// Paper clipping may hide provisional overflow; commit repaginates fully.
    pub fn with_provisional_note_height(
        &self,
        hint: crate::RegionOccurrenceHint,
        height: f32,
    ) -> Option<Self> {
        if !height.is_finite() || height < 0.0 {
            return None;
        }
        let (id, fragment) = hint.note_fragment()?;
        let mut projected = self.clone();
        let note = projected.notes.get_mut(fragment)?;
        if note.source.id() != id {
            return None;
        }
        note.rect.size.height = height;
        Some(projected)
    }
    /// All actual story hints on this paper, in native running/note order.
    pub fn story_occurrences(&self, page: usize) -> Vec<(RegionId, crate::RegionOccurrenceHint)> {
        let mut result = Vec::new();
        for role in [PageRegionRole::Header, PageRegionRole::Footer] {
            if let Some((source, _, _)) = self.region_layout(role) {
                result.push((source, crate::RegionOccurrenceHint::new(page, role)));
            }
        }
        result.extend(self.notes.iter().enumerate().map(|(fragment, note)| {
            (
                note.source().region_id(),
                crate::RegionOccurrenceHint::note(page, note.source().id(), fragment),
            )
        }));
        result
    }
    /// Original native lines included in a note occurrence. Running paragraphs
    /// retain their complete source; absent/mismatched note windows are refused.
    pub fn story_lines(
        &self,
        hint: crate::RegionOccurrenceHint,
        block: crate::BlockId,
    ) -> Option<std::ops::Range<usize>> {
        let (_, _, entries) = self.story_layout(hint)?;
        let entry = entries.iter().find(|entry| entry.id == block)?;
        if let Some((_, fragment)) = hint.note_fragment() {
            let window = self
                .notes
                .get(fragment)?
                .windows()
                .iter()
                .find(|window| window.block == block)?;
            return Some(window.first_line..window.first_line + window.line_count);
        }
        Some(0..entry.shaped()?.line_count())
    }
    /// This page's immutable occurrence of the one shared native region source.
    ///
    /// # Panics
    ///
    /// If the page carries no prepared geometry (a page the layout never published).
    pub fn region_layout(
        &self,
        role: PageRegionRole,
    ) -> Option<(RegionId, Rect<Local>, &[BlockLayout])> {
        let slot = match role {
            PageRegionRole::Header => 0,
            PageRegionRole::Footer => 1,
        };
        let occurrence = self
            .geometry
            .as_ref()
            .expect("published page has prepared geometry")
            .occurrences[slot]
            .as_ref()?;
        Some((
            occurrence.region,
            occurrence.rect,
            occurrence.entries.as_ref(),
        ))
    }
}
impl DocPageLayout {
    /// Current typed failure; an earlier successful page list is never current.
    pub fn preparation_error(&self) -> Option<&crate::doc_layout::DocPreparationError> {
        self.preparation_error.as_ref()
    }
    // Typed hard failure and unavailable admission both retire ALL old live
    // pages/field glyphs. The existing page owner remains the only error/cache
    // owner. None is unavailable context, not successful empty pagination.
    pub(crate) fn refuse_current_preparation(
        &mut self,
        error: Option<crate::doc_layout::DocPreparationError>,
    ) {
        if self.preparation_error != error
            || self.cached
            || !self.pages.is_empty()
            || self.field_frame.is_some()
        {
            self.advance_prepared_generation();
        }
        self.preparation_error = error;
        self.pages.clear();
        self.fingerprint.clear();
        self.cached = false;
        self.region_key = None;
        self.field_frame = None;
    }
    pub(crate) fn field_frame_shared(
        &self,
    ) -> Option<std::rc::Rc<crate::doc_layout::fields::PreparedFieldFrame>> {
        self.field_frame.clone()
    }
    pub(crate) fn field_frame_identity(
        &self,
    ) -> Option<std::rc::Weak<crate::doc_layout::fields::PreparedFieldFrame>> {
        self.field_frame.as_ref().map(std::rc::Rc::downgrade)
    }

    pub(crate) fn accept_field_frame(
        &mut self,
        frame: std::rc::Rc<crate::doc_layout::fields::PreparedFieldFrame>,
    ) {
        if self
            .field_frame
            .as_ref()
            .is_none_or(|old| !std::rc::Rc::ptr_eq(old, &frame))
        {
            self.preparation_token = super::DocPreparationToken(std::sync::Arc::new(()));
        }
        for page in &mut self.pages {
            for note in &mut page.notes {
                if note.first
                    && let Some(glyph) = frame.note_label(note.reference, &note.reference_payload)
                {
                    let baseline = glyph
                        .shape
                        .as_ref()
                        .and_then(|shape| openapp_paint::Paragraph::first_baseline(shape.as_ref()));
                    if let Some(baseline) = baseline {
                        let origin = openapp_geo::space::Point::new(
                            note.mark_slot.origin.x + note.mark_slot.size.width
                                - glyph.metrics.width,
                            note.label_baseline - baseline,
                        );
                        note.label = Some(super::notes::DocNoteLabel { glyph, origin });
                    }
                }
            }
        }
        self.field_frame = Some(frame);
    }
    /// Derived prepared-cache identity, separate from native source/history.
    /// Consumers must disable reuse at saturation.
    pub fn prepared_generation(&self) -> u64 {
        self.prepared_generation
    }
    pub(super) fn advance_prepared_generation(&mut self) {
        self.prepared_generation = self.prepared_generation.saturating_add(1);
        self.preparation_token = super::DocPreparationToken(std::sync::Arc::new(()));
    }
    /// Carve an already prepared field-free native index. Existing low-level
    /// geometry callers may deliberately shape at another width. A source with
    /// fields requires `DocLayoutIndex::prepare_pages`, which owns native glyph
    /// reservation and the whole print request. Refusal retires old pages.
    pub fn try_paginate(
        &mut self,
        index: &DocLayoutIndex,
        setup: PageSetup,
    ) -> Result<(), PageRegionLayoutError> {
        if index.requires_field_print_preparation() {
            let error = PageRegionLayoutError::FieldPreparationRequired;
            self.refuse_current_preparation(Some(error.into()));
            return Err(error);
        }
        self.paginate_prepared_native(index, setup)
    }
    /// SAME existing native carve, also called by its field fixed-point owner.
    pub(crate) fn paginate_prepared_native(
        &mut self,
        index: &DocLayoutIndex,
        setup: PageSetup,
    ) -> Result<(), PageRegionLayoutError> {
        self.field_frame = None;
        let key = RegionGeometryKey::of(index.page_regions());
        let changed = self.region_key.as_ref() != Some(&key) || self.setup != setup;
        if changed {
            self.cached = false;
        }
        let rebuilt = match self.paginate_body(index, setup) {
            Ok(rebuilt) => rebuilt,
            Err(error) => {
                if self.preparation_error != Some(error.into())
                    || self.cached
                    || !self.pages.is_empty()
                {
                    self.advance_prepared_generation();
                }
                self.preparation_error = Some(error.into());
                self.pages.clear();
                self.fingerprint.clear();
                self.cached = false;
                self.region_key = None;
                return Err(error);
            }
        };
        if rebuilt {
            self.advance_prepared_generation();
        }
        self.region_key = Some(key);
        self.preparation_error = None;
        Ok(())
    }
}

/// One transient current-page geometry receipt used by the existing carve.
/// It prepares a successor only when content or a real empty page needs it.
/// Nothing persists beyond that carve except each PageAssignment's geometry.
pub(super) trait NativeFlowPreparation {
    fn source(
        &mut self,
        block: crate::BlockId,
        window: &crate::doc_layout::NativeFlowWindow,
        width: f32,
    ) -> Option<Rc<BlockLayout>>;
}
impl<F> NativeFlowPreparation for F
where
    F: FnMut(crate::BlockId, &crate::doc_layout::NativeFlowWindow, f32) -> Option<Rc<BlockLayout>>,
{
    fn source(
        &mut self,
        block: crate::BlockId,
        window: &crate::doc_layout::NativeFlowWindow,
        width: f32,
    ) -> Option<Rc<BlockLayout>> {
        self(block, window, width)
    }
}
#[derive(Debug, Clone)]
pub(super) struct FrameInterval {
    section: Option<crate::BlockId>,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) geometry: PageRegionGeometry,
}
pub(super) struct NoteLineTrial<'a> {
    pub(super) block: crate::BlockId,
    pub(super) shape: &'a crate::LaidOutParagraph,
    pub(super) lines: std::ops::Range<usize>,
    pub(super) column: u32,
    pub(super) slices: &'a [super::BlockSlice],
    pub(super) leading: f32,
    pub(super) height: f32,
    pub(super) page: usize,
}
pub(super) struct CarveGeometry<'a> {
    pub(super) flow: Option<&'a mut dyn NativeFlowPreparation>,
    sections: &'a [crate::doc_layout::PreparedSection],
    active_section: Option<usize>,
    section_first_page: usize,
    paper: Option<(usize, PageRegionGeometry)>,
    frames: Vec<FrameInterval>,
    frame_start: usize,
    flow_layouts: Vec<(crate::BlockId, u32, usize, usize, Rc<BlockLayout>)>,
    native: Option<(&'a RegionPreparation, PageSetup)>,
    paper_section: Option<crate::BlockId>,
    padding: bool,
    first_page: usize,
    current: Option<(usize, PageRegionGeometry)>,
    fixed_height: f32,
    pub(super) block_gap: f32,
    prefix_limit: Option<usize>,
    pub(super) notes: Option<super::notes::NoteFlow>,
}
impl<'a> CarveGeometry<'a> {
    pub(super) fn native(
        regions: &'a RegionPreparation,
        setup: PageSetup,
        first_page: usize,
    ) -> Self {
        Self {
            paper_section: None,
            padding: false,
            flow: None,
            sections: &[],
            active_section: None,
            section_first_page: 0,
            paper: None,
            frames: Vec::new(),
            frame_start: 0,
            flow_layouts: Vec::new(),
            native: Some((regions, setup)),
            first_page,
            current: None,
            fixed_height: 0.0,
            block_gap: 0.0,
            prefix_limit: None,
            notes: (!regions.notes.is_empty()).then(|| super::notes::NoteFlow::new(regions)),
        }
    }
    #[cfg(test)]
    pub(super) fn fixed(height: f32) -> Self {
        Self {
            paper_section: None,
            padding: false,
            flow: None,
            sections: &[],
            active_section: None,
            section_first_page: 0,
            paper: None,
            frames: Vec::new(),
            frame_start: 0,
            flow_layouts: Vec::new(),
            native: None,
            first_page: 0,
            current: None,
            fixed_height: height,
            block_gap: 0.0,
            prefix_limit: None,
            notes: None,
        }
    }
    pub(super) fn with_sections(
        mut self,
        sections: &'a [crate::doc_layout::PreparedSection],
    ) -> Self {
        self.sections = sections;
        self
    }
    fn active_inputs(&self) -> Option<(&RegionPreparation, &PageSetup)> {
        self.active_section
            .map(|index| (&self.sections[index].regions, &self.sections[index].setup))
            .or_else(|| {
                self.native
                    .as_ref()
                    .map(|(regions, setup)| (*regions, setup))
            })
    }
    fn close_frame(&mut self, end: usize) {
        if end > self.frame_start
            && let Some((_, geometry)) = &self.current
        {
            self.frames.push(FrameInterval {
                start: self.frame_start,
                end,
                section: self.active_section.map(|index| self.sections[index].block),
                geometry: geometry.clone(),
            });
        }
        self.frame_start = end;
    }
    // Stateless original-story fitting through the SAME carve. Only the first
    // accepted page window is requested; no parallel page owner is retained.
    pub(super) fn fragment(height: f32) -> Self {
        Self {
            paper_section: None,
            padding: false,
            flow: None,
            sections: &[],
            active_section: None,
            section_first_page: 0,
            paper: None,
            frames: Vec::new(),
            frame_start: 0,
            flow_layouts: Vec::new(),
            native: None,
            first_page: 0,
            current: None,
            fixed_height: height,
            block_gap: 0.0,
            prefix_limit: Some(1),
            notes: None,
        }
    }
    pub(super) fn prefix_done(&self, pages: usize) -> bool {
        self.prefix_limit.is_some_and(|limit| pages >= limit)
    }
    pub(super) fn section_at(
        &self,
        block: crate::BlockId,
    ) -> Option<(usize, crate::DocSectionBreak)> {
        self.sections
            .iter()
            .enumerate()
            .find(|(_, section)| section.block == block)
            .map(|(index, section)| (index, section.break_kind))
    }
    pub(super) fn activate_section(&mut self, index: usize, local_page: usize) {
        if self.active_section != Some(index) {
            self.section_first_page = self.physical_page(local_page);
        }
        self.active_section = Some(index);
        if let Some(notes) = &mut self.notes {
            notes.update_sources(&self.sections[index].regions);
        }
        self.current = None;
    }
    pub(super) fn column_count(&self, fallback: u32) -> u32 {
        self.active_inputs()
            .map_or(fallback, |(_, setup)| setup.effective_column_count())
    }
    pub(super) fn current_bottom(&mut self, page: usize) -> Result<f32, PageRegionLayoutError> {
        self.prepare(page)?;
        Ok(self
            .current
            .as_ref()
            .map_or(self.fixed_height, |(_, g)| {
                g.body.origin.y + g.body.size.height
            })
            .min(
                self.notes
                    .as_ref()
                    .map_or(f32::MAX, |n| n.bottom() - n.reserved()),
            ))
    }
    pub(super) fn current_column_right(
        &mut self,
        column: u32,
        page: usize,
    ) -> Result<f32, PageRegionLayoutError> {
        self.prepare(page)?;
        Ok(self
            .current
            .as_ref()
            .and_then(|(_, g)| g.columns.get(column as usize))
            .map_or(f32::MAX, |rect| rect.origin.x + rect.size.width))
    }
    pub(super) fn section_column_left(&self, section: usize, column: u32) -> Option<f32> {
        let (page, paper) = self.paper.as_ref()?;
        PageRegionGeometry::frame_on_paper(paper, self.sections.get(section)?.setup.clone(), *page)?
            .columns
            .get(column as usize)
            .map(|rect| rect.origin.x)
    }
    pub(super) fn section_fits_shared_paper(&self, section: usize, top: f32) -> bool {
        self.paper
            .as_ref()
            .and_then(|(page, paper)| {
                PageRegionGeometry::frame_on_paper(
                    paper,
                    self.sections.get(section)?.setup.clone(),
                    *page,
                )
            })
            .is_some_and(|geometry| top < geometry.body.origin.y + geometry.body.size.height)
    }
    pub(super) fn first_content_after_blank(&mut self, local_page: usize) {
        if !self.active_section.is_some_and(|index| {
            self.sections[index].first_region_page == crate::DocSectionFirstRegionPage::FirstPaper
        }) {
            self.section_first_page = self.physical_page(local_page.saturating_add(1));
        }
        self.current = None;
    }
    pub(super) fn flow_width(
        &mut self,
        column: u32,
        local_page: usize,
    ) -> Result<Option<f32>, PageRegionLayoutError> {
        if self.flow.is_none() {
            return Ok(None);
        }
        self.prepare(local_page)?;
        Ok(self
            .current
            .as_ref()
            .and_then(|(_, page)| page.columns.get(column as usize))
            .map(|rect| rect.size.width))
    }
    pub(super) fn used_bottom(&self, slices: &[super::BlockSlice]) -> f32 {
        let Some((_, geometry)) = &self.current else {
            return 0.0;
        };
        let mut used = geometry.body.origin.y;
        for (start, end, g) in self
            .frames
            .iter()
            .map(|f| (f.start, f.end, &f.geometry))
            .chain(std::iter::once((self.frame_start, slices.len(), geometry)))
        {
            let mut offsets = std::collections::BTreeMap::<u32, f32>::new();
            for slice in &slices[start..end] {
                let y = offsets.entry(slice.column).or_default();
                *y = super::finite_add(
                    *y,
                    super::finite_add(
                        slice.leading,
                        super::finite_add(slice.height, slice.trailing),
                    ),
                );
            }
            used = used.max(g.body.origin.y + offsets.values().copied().fold(0.0, f32::max));
        }
        used.max(
            self.notes
                .as_ref()
                .and_then(|n| n.end_bottom)
                .unwrap_or(0.0),
        )
    }
    pub(super) fn begin_interval(
        &mut self,
        index: usize,
        local_page: usize,
        end: usize,
        top: Option<f32>,
    ) -> Result<(), PageRegionLayoutError> {
        self.close_frame(end);
        self.activate_section(index, local_page);
        self.prepare(local_page)?;
        if let Some(top) = top
            && let Some((_, geometry)) = &mut self.current
        {
            let bottom = geometry.body.origin.y + geometry.body.size.height;
            geometry.body.origin.y = geometry.body.origin.y.max(top);
            geometry.body.size.height = (bottom - geometry.body.origin.y).max(0.0);
            for column in &mut geometry.columns {
                column.origin.y = geometry.body.origin.y;
                column.size.height = geometry.body.size.height;
            }
        }
        Ok(())
    }
    pub(super) fn with_flow(mut self, flow: &'a mut dyn NativeFlowPreparation) -> Self {
        self.flow = Some(flow);
        self
    }
    pub(super) fn flow_paragraph(
        &mut self,
        block: crate::BlockId,
        start: usize,
        column: u32,
        local_page: usize,
    ) -> Result<Option<Rc<BlockLayout>>, PageRegionLayoutError> {
        self.flow_source(
            block,
            &crate::doc_layout::NativeFlowWindow::Paragraph(start),
            column,
            local_page,
        )
    }
    pub(super) fn flow_source(
        &mut self,
        block: crate::BlockId,
        window: &crate::doc_layout::NativeFlowWindow,
        column: u32,
        local_page: usize,
    ) -> Result<Option<Rc<BlockLayout>>, PageRegionLayoutError> {
        if self.flow.is_none() {
            return Ok(None);
        }
        self.prepare(local_page)?;
        let start = match window {
            crate::doc_layout::NativeFlowWindow::Paragraph(start) => *start,
            _ => 0,
        };
        let width = self
            .current
            .as_ref()
            .and_then(|(_, page)| page.columns.get(column as usize))
            .map(|rect| rect.size.width)
            .ok_or(PageRegionLayoutError::InvalidParagraphContinuation { block, byte: start })?;
        self.flow
            .as_deref_mut()
            .expect("native flow")
            .source(block, window, width)
            .map(Some)
            .ok_or(PageRegionLayoutError::InvalidParagraphContinuation { block, byte: start })
    }
    pub(super) fn record_flow_layout(
        &mut self,
        slice: &super::BlockSlice,
        layout: Option<&Rc<BlockLayout>>,
    ) {
        if let Some(layout) = layout {
            self.flow_layouts.push((
                slice.block,
                slice.column,
                slice.first_line,
                slice.source_start,
                Rc::clone(layout),
            ));
        }
    }
    pub(super) fn physical_page(&self, local_page: usize) -> usize {
        self.first_page + local_page
    }
    fn prepare(&mut self, local_page: usize) -> Result<(), PageRegionLayoutError> {
        let physical = self.physical_page(local_page);
        if self
            .current
            .as_ref()
            .is_none_or(|(page, _)| *page != physical)
        {
            let Some((regions, setup)) = self.active_inputs() else {
                return Ok(());
            };
            let mut setup = setup.clone();
            // A shared-page interval uses this paper's physical size. The
            // section's authored paper size takes effect on its next paper.
            if let Some((page, paper)) = &self.paper
                && *page == physical
            {
                setup.page_width = paper.setup.page_width;
                setup.page_height = paper.setup.page_height;
            }
            let geometry = if let Some((page, paper)) = &self.paper
                && *page == physical
            {
                PageRegionGeometry::frame_on_paper(paper, setup, physical)
                    .ok_or(PageRegionLayoutError::NoUsableBody { page: physical })?
            } else if self.padding
                && self.active_section.is_some_and(|index| {
                    self.sections[index].blank_regions
                        == crate::DocSectionBlankRegions::SuppressAutomaticPadding
                })
            {
                PageRegionGeometry::from_inputs(setup, physical, [None, None], false)?
            } else {
                PageRegionGeometry::prepare_section(
                    regions,
                    setup,
                    physical,
                    self.section_first_page,
                )?
            };
            if self
                .paper
                .as_ref()
                .is_none_or(|(page, _)| *page != physical)
            {
                self.paper = Some((physical, geometry.clone()));
                self.paper_section = self.active_section.map(|index| self.sections[index].block);
            }
            if !self.padding
                && let Some(notes) = &mut self.notes
            {
                notes.prepare(physical, geometry.body, self.block_gap)?;
            }
            self.current = Some((physical, geometry));
        }
        Ok(())
    }
    // First/parity choices are already shaped by RegionPreparation. Inspecting
    // these potential geometries invokes no measurement, paint or field callback.
    // Invalid future geometry remains an error only if that page is reached.
    pub(super) fn has_note_content(&self) -> bool {
        self.notes.as_ref().is_some_and(|n| n.has_current())
    }
    pub(super) fn note_references(&self, block: crate::BlockId) -> bool {
        self.notes
            .as_ref()
            .is_some_and(|n| n.body_has_references(block))
    }
    pub(super) fn admit_note_lines(
        &mut self,
        trial: NoteLineTrial<'_>,
    ) -> Result<bool, PageRegionLayoutError> {
        let NoteLineTrial {
            block,
            shape,
            lines,
            column,
            slices,
            leading,
            height,
            page,
        } = trial;
        self.prepare(page)?;
        let Some(notes) = &self.notes else {
            return Ok(true);
        };
        let Some((_, g)) = &self.current else {
            return Ok(true);
        };
        let offset = slices[self.frame_start..]
            .iter()
            .filter(|s| s.column == column)
            .fold(0.0, |y, s| {
                super::finite_add(
                    y,
                    super::finite_add(s.leading, super::finite_add(s.height, s.trailing)),
                )
            });
        let bottom = self
            .used_bottom(slices)
            .max(g.body.origin.y + offset + leading + height);
        let ids = notes.ids_for_body_lines(block, shape, lines.start, lines.end);
        let Some(next) = notes.try_admit(
            &ids,
            g.body,
            bottom,
            self.block_gap,
            self.physical_page(page),
        )?
        else {
            return Ok(false);
        };
        if bottom > next.bottom() - next.reserved() + 0.5 {
            return Ok(false);
        }
        self.notes = Some(next);
        Ok(true)
    }
    pub(super) fn minimum_table_note_reserve(
        &self,
        table: crate::BlockId,
        first: usize,
        end: usize,
    ) -> Result<f32, PageRegionLayoutError> {
        self.notes.as_ref().map_or(Ok(0.0), |n| {
            n.minimum_table_reserve(table, first, end)
                .map_err(Into::into)
        })
    }
    pub(super) fn admit_table_notes(
        &mut self,
        entry: &crate::BlockLayout,
        slice: &super::BlockSlice,
        slices: &[super::BlockSlice],
        page: usize,
        gap: f32,
    ) -> Result<bool, PageRegionLayoutError> {
        self.prepare(page)?;
        let Some(notes) = &self.notes else {
            return Ok(true);
        };
        let Some((_, g)) = &self.current else {
            return Ok(true);
        };
        let offset = slices[self.frame_start..]
            .iter()
            .filter(|s| s.column == slice.column)
            .fold(0.0, |y, s| {
                super::finite_add(
                    y,
                    super::finite_add(s.leading, super::finite_add(s.height, s.trailing)),
                )
            });
        let bottom = self
            .used_bottom(slices)
            .max(g.body.origin.y + offset + slice.leading + slice.height);
        let ids = notes.ids_for_table(entry, slice);
        let Some(next) = notes.try_admit(&ids, g.body, bottom, gap, self.physical_page(page))?
        else {
            return Ok(false);
        };
        if bottom > next.bottom() - next.reserved() + 0.5 {
            return Ok(false);
        }
        self.notes = Some(next);
        Ok(true)
    }
    pub(super) fn flush_notes(
        &mut self,
        section: bool,
        slices: &mut Vec<super::BlockSlice>,
        progress: &mut super::TablePageProgress,
        pages: &mut Vec<PageAssignment>,
        gap: f32,
    ) -> Result<(), PageRegionLayoutError> {
        // Drain original continuation cursors; every accepted window advances.
        if self.notes.as_ref().is_some_and(|n| n.has_pending()) {
            if !slices.is_empty() || self.has_note_content() {
                self.finish(
                    PageAssignment::new(std::mem::take(slices), gap, std::mem::take(progress)),
                    pages,
                )?;
            }
            while self.notes.as_ref().is_some_and(|n| n.has_pending()) {
                self.prepare(pages.len())?;
                if self.notes.as_ref().is_some_and(|n| n.has_pending()) {
                    self.finish(
                        PageAssignment::new(Vec::new(), gap, super::TablePageProgress::default()),
                        pages,
                    )?;
                }
            }
        }
        if section && self.notes.as_ref().is_none_or(|n| n.document_endnotes()) {
            return Ok(());
        }
        while self.notes.as_ref().is_some_and(|n| n.has_endnotes()) {
            self.prepare(pages.len())?;
            let band = self.current.as_ref().expect("native note geometry").1.body;
            let used = self.used_bottom(slices);
            let physical = self.physical_page(pages.len());
            let advanced = self
                .notes
                .as_mut()
                .expect("note flow")
                .append_endnote(band, used, gap, physical)?;
            if !advanced || self.notes.as_ref().is_some_and(|n| n.has_endnotes()) {
                if slices.is_empty() && !self.has_note_content() {
                    return Err(crate::DocNoteLayoutError::NoUsableSpace {
                        page: physical,
                        note: self.notes.as_ref().expect("note flow").first_endnote(),
                    }
                    .into());
                }
                self.finish(
                    PageAssignment::new(std::mem::take(slices), gap, std::mem::take(progress)),
                    pages,
                )?;
            }
        }
        Ok(())
    }
    pub(super) fn maximum_fresh_height(&self, local_page: usize) -> f32 {
        let Some((regions, setup)) = self.active_inputs() else {
            return self.fixed_height;
        };
        (0..3)
            .filter_map(|offset| self.physical_page(local_page).checked_add(offset))
            .filter_map(|page| {
                PageRegionGeometry::prepare_section(
                    regions,
                    setup.clone(),
                    page,
                    self.section_first_page,
                )
                .ok()
            })
            .map(|geometry| geometry.body.size.height)
            .reduce(f32::max)
            .unwrap_or_else(|| {
                self.current
                    .as_ref()
                    .map_or(0.0, |(_, geometry)| geometry.body.size.height)
            })
    }
    pub(super) fn height(&mut self, local_page: usize) -> Result<f32, PageRegionLayoutError> {
        self.prepare(local_page)?;
        Ok(self
            .current
            .as_ref()
            .map_or(self.fixed_height, |(_, geometry)| {
                let bottom = (geometry.body.origin.y + geometry.body.size.height).min(
                    self.notes
                        .as_ref()
                        .map_or(f32::MAX, |n| n.bottom() - n.reserved()),
                );
                (bottom - geometry.body.origin.y).max(0.0)
            }))
    }
    pub(super) fn finish_padding(
        &mut self,
        mut page: PageAssignment,
        pages: &mut Vec<PageAssignment>,
    ) -> Result<(), PageRegionLayoutError> {
        page.automatic_padding = true;
        self.padding = true;
        self.current = None;
        let result = self.finish(page, pages);
        self.padding = false;
        result
    }
    pub(super) fn finish(
        &mut self,
        mut page: PageAssignment,
        pages: &mut Vec<PageAssignment>,
    ) -> Result<(), PageRegionLayoutError> {
        self.prepare(pages.len())?;
        self.close_frame(page.slices.len());
        page.geometry = self
            .paper
            .as_ref()
            .map(|(_, geometry)| geometry.clone())
            .or_else(|| self.current.as_ref().map(|(_, geometry)| geometry.clone()));
        if !self.padding
            && let Some(notes) = &mut self.notes
            && let Some((_, current)) = &self.current
        {
            let bottom = notes.bottom() - notes.reserved();
            page.notes = notes.finish(current.body)?;
            for geometry in page
                .geometry
                .iter_mut()
                .chain(self.frames.iter_mut().map(|f| &mut f.geometry))
            {
                geometry.body.size.height = (bottom
                    .min(geometry.body.origin.y + geometry.body.size.height)
                    - geometry.body.origin.y)
                    .max(0.0);
                for column in &mut geometry.columns {
                    column.size.height = (bottom.min(column.origin.y + column.size.height)
                        - column.origin.y)
                        .max(0.0);
                }
            }
        }
        page.section = self.paper_section;
        page.frames = std::mem::take(&mut self.frames);
        self.frame_start = 0;
        page.prepared_layouts = std::mem::take(&mut self.flow_layouts);
        pages.push(page);
        Ok(())
    }
}

impl PageAssignment {
    /// Exact paper-local cosmetic rule bands from accepted native section
    /// frames. Continuous sections stop at the following interval; gutters of
    /// zero width and single-column/blank pages produce no ink. Strokes clip to
    /// the gutter and never consume authored column width.
    pub fn column_rule_bands(&self) -> Vec<(Rect<Local>, openapp_paint::Color)> {
        let frames: Vec<_> = if self.frames.is_empty() {
            self.geometry.iter().collect()
        } else {
            self.frames.iter().map(|f| &f.geometry).collect()
        };
        let mut bands = Vec::new();
        if self.slices.is_empty() {
            return bands;
        }
        for (at, g) in frames.iter().enumerate() {
            let Some(rule) = g.setup.column_rule else {
                continue;
            };
            let top = g.body.origin.y;
            let bottom = (g.body.origin.y + g.body.size.height).min(
                frames
                    .get(at + 1)
                    .map_or(f32::MAX, |next| next.body.origin.y),
            );
            if bottom <= top {
                continue;
            }
            for pair in g.columns.windows(2) {
                let left = pair[0].origin.x + pair[0].size.width;
                let right = pair[1].origin.x;
                let width = rule.width.min((right - left).max(0.0));
                if width <= 0.0 {
                    continue;
                }
                bands.push((
                    Rect::new((left + right - width) * 0.5, top, width, bottom - top),
                    rule.color,
                ));
            }
        }
        bands
    }
}

impl From<crate::DocNoteLayoutError> for PageRegionLayoutError {
    fn from(error: crate::DocNoteLayoutError) -> Self {
        Self::Notes(error)
    }
}

#[cfg(test)]
mod g256_boundary_controls {
    use super::*;
    use crate::{PageBodyBoundary, PageRegionBinding, PageRegionSettings, RichDocModel};
    fn input(height: f32, policy: Option<PageBodyBoundary>) -> RegionGeometryInput {
        let mut m = RichDocModel::new();
        let region = m.create_region(Vec::new()).unwrap();
        RegionGeometryInput {
            binding: PageRegionBinding::new(region).with_settings(
                PageRegionSettings::default()
                    .with_edge_distance(20.0)
                    .with_body_gap(10.0)
                    .with_body_boundary(policy),
            ),
            height,
            entries: Rc::from([]),
        }
    }
    #[test]
    fn g256_fixed_and_expanding_edges_share_committed_and_provisional_geometry() {
        for header in [PageBodyBoundary::Expand, PageBodyBoundary::Fixed] {
            for footer in [PageBodyBoundary::Expand, PageBodyBoundary::Fixed] {
                let setup = PageSetup::default().with_body_boundaries(header, footer);
                let empty =
                    PageRegionGeometry::from_inputs(setup.clone(), 0, [None, None], false).unwrap();
                assert_eq!(empty.setup.header_body_boundary, header);
                assert_eq!(empty.body.origin.y, 72.0);
                for height in [1.0, 100.0, 240.0] {
                    let inputs = [Some(input(height, None)), Some(input(height, None))];
                    let committed =
                        PageRegionGeometry::from_inputs(setup.clone(), 0, inputs.clone(), false)
                            .unwrap();
                    let provisional =
                        PageRegionGeometry::from_inputs(setup.clone(), 0, inputs, true).unwrap();
                    let top = if header == PageBodyBoundary::Fixed {
                        72.0
                    } else {
                        72.0_f32.max(30.0 + height)
                    };
                    let bottom = if footer == PageBodyBoundary::Fixed {
                        720.0
                    } else {
                        720.0_f32.min(762.0 - height)
                    };
                    assert_eq!(committed.body, Rect::new(72.0, top, 468.0, bottom - top));
                    assert_eq!(committed.body, provisional.body);
                    assert_eq!(committed.columns[0], committed.body);
                    assert_eq!(
                        committed.occurrences[0].as_ref().unwrap().rect.origin.y,
                        20.0
                    );
                    assert_eq!(
                        committed.occurrences[1].as_ref().unwrap().rect.origin.y,
                        772.0 - height
                    );
                }
            }
        }
    }
    #[test]
    fn g256_binding_override_and_exhaustion_preserve_fixed_margin_intent() {
        let setup = PageSetup::default()
            .with_body_boundaries(PageBodyBoundary::Fixed, PageBodyBoundary::Fixed);
        let binding = Some(input(100.0, Some(PageBodyBoundary::Expand)));
        let view =
            PageRegionGeometry::from_inputs(setup.clone(), 3, [binding, None], false).unwrap();
        assert_eq!(view.body.origin.y, 130.0);
        let exhausted = [Some(input(800.0, Some(PageBodyBoundary::Expand))), None];
        assert!(matches!(
            PageRegionGeometry::from_inputs(setup.clone(), 3, exhausted.clone(), false),
            Err(PageRegionLayoutError::NoUsableBody { page: 3 })
        ));
        assert_eq!(
            PageRegionGeometry::from_inputs(setup.clone(), 3, exhausted, true)
                .unwrap()
                .body
                .size
                .height,
            0.0
        );
        let overlap = PageRegionGeometry::from_inputs(
            setup.clone(),
            3,
            [Some(input(800.0, None)), None],
            false,
        )
        .unwrap();
        assert_eq!(overlap.body.origin.y, 72.0);
        assert_eq!(overlap.body.size.height, 648.0);
        assert_eq!(overlap.setup, setup);
        assert!(matches!(
            PageRegionGeometry::from_inputs(setup, 0, [Some(input(f32::NAN, None)), None], false),
            Err(PageRegionLayoutError::NonFiniteRegionMeasurement { .. })
        ));
    }
}
