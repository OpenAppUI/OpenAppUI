//! Native field value/glyph/slot policy for the existing document preparer.
//! The existing preparer owns the accepted native field/page receipt.
use crate::rich_doc::{NativeFieldReferenceError, NativeFieldSource};
use crate::{
    Direction, DocAddress, DocFieldKind, LaidOutParagraph, ObjectId, ObjectMeasureCtx,
    RichDocModel, TextLayoutEngine,
};
use openapp_paint::Paragraph as _;
use std::{num::NonZeroUsize, rc::Rc};

/// One actual occurrence in the accepted native page plan. Header and footer
/// roles distinguish repeated running uses of the same region source on one page;
/// body, original-cell and note fragments use None, with original identity
/// retained by their source address. This value owns no page or source index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocFieldOccurrence {
    /// Zero-based original physical page, before thumbnail/export range slicing.
    pub page: usize,
    /// Exact running-region role; body, cell and note occurrences use None.
    pub region_role: Option<crate::PageRegionRole>,
    /// Logical body/table column; absent in running regions and notes.
    pub column: Option<u32>,
}

impl DocFieldOccurrence {
    /// An occurrence on physical page `page` in the native body flow, with no logical column.
    pub fn new(page: usize) -> Self {
        Self {
            page,
            region_role: None,
            column: None,
        }
    }

    /// This value with [`Self::region_role`] set to `region_role`.
    #[must_use]
    pub fn with_region_role(mut self, region_role: Option<crate::PageRegionRole>) -> Self {
        self.region_role = region_role;
        self
    }

    /// This value with [`Self::column`] set to `column`.
    #[must_use]
    pub fn with_column(mut self, column: Option<u32>) -> Self {
        self.column = column;
        self
    }
}
impl DocFieldOccurrence {
    fn order(self) -> (usize, u8) {
        (
            self.page,
            match self.region_role {
                Some(crate::PageRegionRole::Header) => 0,
                None => 1,
                Some(crate::PageRegionRole::Footer) => 2,
            },
        )
    }
}
/// Semantic relative result from the SAME accepted native field preparation.
/// Same-page ordering uses source reading order at the actual occurrence;
/// other-page results retain native printed values and number-format intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocRelativePageValue {
    /// The target is earlier, or coincident, on the same physical page.
    Above,
    /// The target is later on the same physical page.
    Below,
    /// The target is on a different physical page with this printed counter.
    OnPage {
        /// Zero-capable value after native printed-number restarts.
        number: u32,
        /// Existing native number picture, including bounded Roman fallback.
        style: crate::NumberStyle,
    },
}
/// Frozen localization recipe consumed by the existing native field preparer.
/// Applications use their current translator once before preparation; all
/// drawing, clipboard, accessibility and PDF consume the accepted glyph label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocFieldLabels {
    above: String,
    below: String,
    on_page: String,
}
impl Default for DocFieldLabels {
    fn default() -> Self {
        Self {
            above: "above".into(),
            below: "below".into(),
            on_page: "on page {page}".into(),
        }
    }
}
impl DocFieldLabels {
    /// Construct single-line labels and an on-page phrase containing exactly
    /// one literal {page} slot. Invalid/empty labels or paragraph breaks refuse;
    /// numbers are supplied later by the existing shared native formatter.
    pub fn new(
        above: impl Into<String>,
        below: impl Into<String>,
        on_page: impl Into<String>,
    ) -> Option<Self> {
        let value = Self {
            above: above.into(),
            below: below.into(),
            on_page: on_page.into(),
        };
        if [&value.above, &value.below, &value.on_page]
            .iter()
            .any(|s| s.trim().is_empty() || s.contains(crate::is_hard_break))
            || value.on_page.matches("{page}").count() != 1
        {
            return None;
        }
        Some(value)
    }
}
openapp_geo::reflexive_eq!(DocFieldOccurrence);
openapp_geo::reflexive_eq!(DocRelativePageValue);
openapp_geo::reflexive_eq!(DocFieldLabels);

/// A semantic failure of an otherwise valid native page-reference field.
/// It distinguishes a missing or foreign anchor from a deleted story or an attached target without
/// a printed occurrence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocFieldUnresolvedReason {
    /// The original anchor record is absent from this document.
    Missing,
    /// The retained reference belongs to another original anchor record.
    Foreign,
    /// The original anchor survives but its text story was removed.
    Detached,
    /// The attached original target has no actual printed placement.
    Unplaced,
}
/// Current-request meaning; unavailable print context never invents a page.
/// Resolved values refer to accepted physical pages; unresolved references and unavailable print
/// context retain an explicit question mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocFieldValue {
    /// A one-based physical page or total from the accepted print request.
    Page(NonZeroUsize),
    /// A native printed counter, independent of its physical occurrence index.
    PrintedPage {
        /// Zero-capable printed value after source-boundary restart policy.
        number: u32,
        /// Native printed format; Auto means decimal for page fields.
        style: crate::NumberStyle,
    },
    /// Automatic note mark from accepted original reference order and policy.
    NoteNumber {
        /// Positive native note counter value.
        number: u32,
        /// Existing native numeric picture.
        style: crate::NumberStyle,
    },
    /// Relative location resolved for this exact physical source occurrence.
    Relative(DocRelativePageValue),
    /// An unresolved original reference; displayed as an explicit '?'.
    Unresolved(DocFieldUnresolvedReason),
    /// This view has no accepted physical context; displayed as '?'.
    ContextUnavailable,
}
impl DocFieldValue {
    /// Printed decimal value or the explicit unavailable/unresolved marker.
    pub fn label(self) -> String {
        self.label_with(&DocFieldLabels::default())
    }
    /// Format semantic values with one frozen localized phrase recipe. The
    /// actual preparer captures this exact label; consumers read that receipt.
    pub fn label_with(self, labels: &DocFieldLabels) -> String {
        match self {
            Self::Page(page) => page.to_string(),
            Self::PrintedPage { number, style } | Self::NoteNumber { number, style } => {
                super::counter_label(number, style)
            }
            Self::Relative(DocRelativePageValue::Above) => labels.above.clone(),
            Self::Relative(DocRelativePageValue::Below) => labels.below.clone(),
            Self::Relative(DocRelativePageValue::OnPage { number, style }) => labels
                .on_page
                .replace("{page}", &super::counter_label(number, style)),
            _ => "?".to_owned(),
        }
    }
    /// Explanation for the existing atomic accessibility text run, if any.
    pub fn accessibility_reason(self) -> Option<&'static str> {
        match self {
            Self::Page(_)
            | Self::PrintedPage { .. }
            | Self::NoteNumber { .. }
            | Self::Relative(_) => None,
            Self::ContextUnavailable => Some("Page information unavailable in this view"),
            Self::Unresolved(reason) => Some(match reason {
                DocFieldUnresolvedReason::Missing => "Page reference target no longer exists",
                DocFieldUnresolvedReason::Foreign => "Page reference belongs to another document",
                DocFieldUnresolvedReason::Detached => "Page reference target is detached",
                DocFieldUnresolvedReason::Unplaced => {
                    "Page reference target has no physical placement"
                }
            }),
        }
    }
}
/// Hard errors prevent publication of an old or partially prepared page list.
/// Invalid glyph metrics or an exhausted preparation work limit reject the batch instead of
/// exposing partially updated page fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldPreparationError {
    /// The actual native field glyph had invalid metrics.
    NonFiniteMetrics {
        /// The original field source whose glyph was rejected.
        address: DocAddress,
    },
    /// Whole-batch reservation growth did not reach an accepted fixed point.
    WorkLimit {
        /// Number of complete native preparation/carve passes attempted.
        passes: u32,
    },
}
impl std::fmt::Display for FieldPreparationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonFiniteMetrics { .. } => f.write_str("field has non-finite native metrics"),
            Self::WorkLimit { passes } => {
                write!(f, "field preparation did not converge in {passes} passes")
            }
        }
    }
}
impl std::error::Error for FieldPreparationError {}

/// The accepted preparation has one current typed failure owner. Unresolved
/// references and unavailable physical context remain per-field values above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocPreparationError {
    /// Original typed native page/region/body-carve failure.
    Layout(crate::PageRegionLayoutError),
    /// Native field metrics or bounded convergence failure.
    Fields(FieldPreparationError),
}
impl std::fmt::Display for DocPreparationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Layout(error) => std::fmt::Display::fmt(error, f),
            Self::Fields(error) => std::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for DocPreparationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Layout(error) => Some(error),
            Self::Fields(error) => Some(error),
        }
    }
}
openapp_geo::reflexive_eq!(DocFieldUnresolvedReason);
openapp_geo::reflexive_eq!(DocFieldValue);
openapp_geo::reflexive_eq!(FieldPreparationError);
openapp_geo::reflexive_eq!(DocPreparationError);

impl From<crate::PageRegionLayoutError> for DocPreparationError {
    fn from(error: crate::PageRegionLayoutError) -> Self {
        Self::Layout(error)
    }
}
impl From<FieldPreparationError> for DocPreparationError {
    fn from(error: FieldPreparationError) -> Self {
        Self::Fields(error)
    }
}

/// One exact existing source slot, never a payload-only or occurrence identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FieldSlotKey {
    pub(crate) address: DocAddress,
    pub(crate) object: ObjectId,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FieldMetrics {
    pub(crate) width: f32,
    pub(crate) ascent: f32,
    pub(crate) descent: f32,
}
impl FieldMetrics {
    const ZERO: Self = Self {
        width: 0.0,
        ascent: 0.0,
        descent: 0.0,
    };
    fn valid(self) -> bool {
        [self.width, self.ascent, self.descent]
            .into_iter()
            .all(|n| n.is_finite() && n >= 0.0)
            && (self.ascent + self.descent).is_finite()
    }
    fn union(self, other: Self) -> Self {
        Self {
            width: self.width.max(other.width),
            ascent: self.ascent.max(other.ascent),
            descent: self.descent.max(other.descent),
        }
    }
    pub(crate) fn size(self) -> openapp_geo::Size {
        openapp_geo::Size {
            width: self.width,
            height: self.ascent + self.descent,
        }
    }
    /// Existing InlineObject baseline_offset is measured UP from box bottom.
    pub(crate) fn baseline_offset(self) -> f32 {
        self.descent
    }
}
/// Immutable native glyph record/label for one actual accepted occurrence.
/// An unavailable backend retains the typed '?' semantic without fake metrics.
pub(crate) struct PreparedFieldGlyph {
    pub(crate) value: DocFieldValue,
    pub(crate) label: String,
    pub(crate) shape: Option<Rc<LaidOutParagraph>>,
    pub(crate) metrics: FieldMetrics,
    source_style: PreparedFieldSourceStyle,
}
impl PreparedFieldGlyph {
    pub(crate) fn prepare(
        engine: &TextLayoutEngine,
        key: FieldSlotKey,
        value: DocFieldValue,
        context: &ObjectMeasureCtx,
        run: &crate::ResolvedRunStyle,
        fallback: Direction,
    ) -> Result<Self, FieldPreparationError> {
        Self::prepare_label(engine, key, value, value.label(), context, run, fallback)
    }
    fn prepare_localized(
        engine: &TextLayoutEngine,
        key: FieldSlotKey,
        value: DocFieldValue,
        labels: &DocFieldLabels,
        context: &ObjectMeasureCtx,
        run: &crate::ResolvedRunStyle,
        fallback: Direction,
    ) -> Result<Self, FieldPreparationError> {
        Self::prepare_label(
            engine,
            key,
            value,
            value.label_with(labels),
            context,
            run,
            fallback,
        )
    }
    fn prepare_label(
        engine: &TextLayoutEngine,
        key: FieldSlotKey,
        value: DocFieldValue,
        label: String,
        context: &ObjectMeasureCtx,
        run: &crate::ResolvedRunStyle,
        fallback: Direction,
    ) -> Result<Self, FieldPreparationError> {
        // Same effective font/family/color/decoration context as its original
        // character. The existing styled fold additionally owns script size,
        // baseline shift and source-run metadata; never duplicate its constants
        // or flatten a superscript field to ordinary-size TextStyle glyphs.
        let style = crate::TextStyle {
            align: crate::TextAlign::Start,
            ..context.style.clone()
        };
        let items = [crate::StyledLayoutItem::Text {
            text: label.clone(),
            style: run.clone(),
        }];
        let shape = engine.layout_styled_items(&items, &style, f32::INFINITY, fallback.into());
        let size = shape.intrinsic_size();
        // A missing backend baseline may be context-unavailable. Actual bad
        // native metrics remain a hard typed error even when no baseline was
        // returned; never turn NaN/infinity into a fabricated zero reservation.
        if !size.width.is_finite()
            || !size.height.is_finite()
            || size.width < 0.0
            || size.height < 0.0
        {
            return Err(FieldPreparationError::NonFiniteMetrics {
                address: key.address,
            });
        }
        let Some(baseline) = shape.first_baseline() else {
            return Ok(Self {
                value: DocFieldValue::ContextUnavailable,
                label: "?".to_owned(),
                shape: None,
                metrics: FieldMetrics::ZERO,
                source_style: PreparedFieldSourceStyle {
                    context: context.clone(),
                    run: run.clone(),
                    other_contexts: Vec::new(),
                },
            });
        };
        // Native script baselines can lie outside the glyph paragraph's
        // reported height. Reserve its actual envelope around that baseline;
        // a finite negative extent is empty, not an invalid native metric.
        if !baseline.is_finite() {
            return Err(FieldPreparationError::NonFiniteMetrics {
                address: key.address,
            });
        }
        let metrics = FieldMetrics {
            width: size.width,
            ascent: baseline.max(0.0),
            descent: (size.height - baseline).max(0.0),
        };
        if !metrics.valid() || shape.line_count() != 1 {
            return Err(FieldPreparationError::NonFiniteMetrics {
                address: key.address,
            });
        }
        Ok(Self {
            value,
            label,
            shape: Some(Rc::new(shape)),
            metrics,
            source_style: PreparedFieldSourceStyle {
                context: context.clone(),
                run: run.clone(),
                other_contexts: Vec::new(),
            },
        })
    }
    /// The common fragment painter receives an existing reserved object rect.
    /// Keep the final slot; place narrower native digits inside it, on baseline.
    pub(crate) fn origin(
        &self,
        slot: openapp_geo::space::Rect<openapp_geo::space::Local>,
        reserved: FieldMetrics,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Local>> {
        if !reserved.valid()
            || reserved.width < self.metrics.width
            || reserved.ascent < self.metrics.ascent
            || reserved.descent < self.metrics.descent
        {
            return None;
        }
        let x = slot.origin.x + (reserved.width - self.metrics.width);
        let native_baseline = self.shape.as_ref()?.first_baseline()?;
        let y = slot.origin.y + reserved.ascent - native_baseline;
        (x.is_finite() && y.is_finite()).then_some(openapp_geo::space::Point::new(x, y))
    }
}

/// Resolve through the actual existing fragment map supplied by the owning
/// preparation. Its callback chooses FIRST physical placement and native
/// affinity, including repeated cell/header occurrences. No new anchor index.
fn resolve_value_in_section(
    model: &RichDocModel,
    source: &NativeFieldSource,
    physical_page: Option<usize>,
    section: Option<crate::BlockId>,
    total_pages: Option<NonZeroUsize>,
    mut first: impl FnMut(DocAddress) -> Option<(usize, Option<crate::BlockId>)>,
) -> DocFieldValue {
    let Some((page, total)) = physical_page
        .zip(total_pages)
        .filter(|(page, total)| *page < total.get())
    else {
        return DocFieldValue::ContextUnavailable;
    };
    match source.kind() {
        DocFieldKind::NoteReference(id) => model.note_number(id, &mut first).map_or(
            DocFieldValue::Unresolved(DocFieldUnresolvedReason::Unplaced),
            |(number, style)| DocFieldValue::NoteNumber {
                number,
                style: source.number_format().unwrap_or(style),
            },
        ),
        DocFieldKind::PageNumber => {
            model.section_printed_page_value(page, source.number_format(), section, |a| {
                first(a).map(|v| v.0)
            })
        }
        DocFieldKind::TotalPages => {
            let style = match source.number_intent() {
                crate::DocFieldNumberFormat::Default => return DocFieldValue::Page(total),
                crate::DocFieldNumberFormat::Fixed(style) => style,
                crate::DocFieldNumberFormat::OccurrencePrintedStyle => {
                    model.occurrence_number_style(page, section, |a| first(a).map(|v| v.0))
                }
            };
            u32::try_from(total.get())
                .ok()
                .map_or(DocFieldValue::ContextUnavailable, |number| {
                    DocFieldValue::PrintedPage { number, style }
                })
        }
        DocFieldKind::PageReference(_) => {
            let target = match source.reference_target(model) {
                Some(Ok(target)) => target,
                Some(Err(error)) => {
                    return DocFieldValue::Unresolved(match error {
                        NativeFieldReferenceError::Missing => DocFieldUnresolvedReason::Missing,
                        NativeFieldReferenceError::Foreign => DocFieldUnresolvedReason::Foreign,
                        NativeFieldReferenceError::Detached => DocFieldUnresolvedReason::Detached,
                    })
                }
                None => return DocFieldValue::ContextUnavailable,
            };
            match first(target).filter(|(page, _)| *page < total.get()) {
                Some((target_page, target_section)) => model.section_printed_page_value(
                    target_page,
                    source.number_format(),
                    target_section,
                    |a| first(a).map(|v| v.0),
                ),
                None => DocFieldValue::Unresolved(DocFieldUnresolvedReason::Unplaced),
            }
        }
    }
}

/// Ephemeral query result over accepted native geometry, never another index.
#[derive(Clone)]
pub(crate) struct NativeFieldPlacement {
    section: Option<crate::BlockId>,
    occurrence: DocFieldOccurrence,
    is_note: bool,
    fragment: usize,
    y: f32,
    wrap_width: Option<f32>,
    page_point: openapp_geo::space::Point<openapp_geo::space::Local>,
    source_order: (usize, u32, u32, usize),
}
impl NativeFieldPlacement {
    fn compare(&self, other: &Self) -> std::cmp::Ordering {
        let order = |p: &Self| {
            let (page, rank) = p.occurrence.order();
            (
                page,
                if p.is_note {
                    2
                } else if rank == 2 {
                    3
                } else {
                    rank
                },
            )
        };
        order(self)
            .cmp(&order(other))
            .then_with(|| self.occurrence.column.cmp(&other.occurrence.column))
            .then_with(|| self.fragment.cmp(&other.fragment))
            .then_with(|| self.y.total_cmp(&other.y))
            .then_with(|| self.source_order.cmp(&other.source_order))
    }
}
fn resolve_occurrence_value(
    model: &RichDocModel,
    source: &NativeFieldSource,
    field: &NativeFieldPlacement,
    total: NonZeroUsize,
    placements: &mut impl FnMut(DocAddress) -> Option<Vec<NativeFieldPlacement>>,
) -> DocFieldValue {
    // The established numeric resolver owns unresolved provenance and printed
    // counter semantics. Relative mode changes only an already resolved value.
    let value = resolve_value_in_section(
        model,
        source,
        Some(field.occurrence.page),
        field.section,
        Some(total),
        |target| {
            placements(target)?
                .into_iter()
                .min_by(|a, b| a.compare(b))
                .map(|p| (p.occurrence.page, p.section))
        },
    );
    if source.reference_display() != crate::DocPageReferenceDisplay::Relative {
        return value;
    }
    if !matches!(
        value,
        DocFieldValue::Page(_) | DocFieldValue::PrintedPage { .. }
    ) {
        return value;
    }
    let Some(Ok(target)) = source.reference_target(model) else {
        return value;
    };
    let Some(target) = placements(target).and_then(|p| p.into_iter().min_by(|a, b| a.compare(b)))
    else {
        return DocFieldValue::ContextUnavailable;
    };
    if target.occurrence.page == field.occurrence.page {
        return DocFieldValue::Relative(if target.compare(field).is_le() {
            DocRelativePageValue::Above
        } else {
            DocRelativePageValue::Below
        });
    }
    match value {
        DocFieldValue::PrintedPage { number, style } => {
            DocFieldValue::Relative(DocRelativePageValue::OnPage { number, style })
        }
        DocFieldValue::Page(number) => {
            u32::try_from(number.get())
                .ok()
                .map_or(DocFieldValue::ContextUnavailable, |number| {
                    DocFieldValue::Relative(DocRelativePageValue::OnPage {
                        number,
                        style: crate::NumberStyle::Decimal,
                    })
                })
        }
        _ => value,
    }
}

/// Frozen measurement input for ONE ordinary native prepare/carve pass.
/// The accepted frame stays in the existing derived resource context; a new
/// input context starts canonical zero slots rather than reusing grown history.
#[derive(Clone, PartialEq)]
pub(crate) struct FieldSlotFrame {
    slots: Vec<(FieldSlotKey, FieldMetrics)>,
}
impl FieldSlotFrame {
    pub(crate) fn for_model(
        model: &RichDocModel,
    ) -> Option<(Self, Vec<crate::rich_doc::NativeFieldSourceEntry>)> {
        let sources = model.native_field_sources();
        let frame = Self::canonical(sources.iter().map(|entry| FieldSlotKey {
            address: entry.address,
            object: entry.object,
        }))?;
        Some((frame, sources))
    }
    pub(crate) fn canonical(keys: impl IntoIterator<Item = FieldSlotKey>) -> Option<Self> {
        let mut slots = Vec::new();
        for key in keys {
            if slots.iter().any(|(old, _)| *old == key) {
                return None;
            }
            slots.push((key, FieldMetrics::ZERO));
        }
        Some(Self { slots })
    }
    pub(super) fn source_addresses(&self) -> impl Iterator<Item = DocAddress> + '_ {
        self.slots.iter().map(|(key, _)| key.address)
    }
    pub(crate) fn metrics(&self, key: FieldSlotKey) -> Option<FieldMetrics> {
        self.slots
            .iter()
            .find(|(old, _)| *old == key)
            .map(|(_, metrics)| *metrics)
    }
    /// Batch ONLY after the entire real carve. The original frame is immutable,
    /// including when a late record is unknown or has invalid native metrics.
    /// Unknown source attribution is per-field context-unavailable to the caller.
    pub(crate) fn grow(
        &self,
        observed: &[(FieldSlotKey, FieldMetrics)],
    ) -> Option<Result<(Self, bool), FieldPreparationError>> {
        let mut slots = self.slots.clone();
        let mut changed = false;
        for &(key, metrics) in observed {
            if !metrics.valid() {
                return Some(Err(FieldPreparationError::NonFiniteMetrics {
                    address: key.address,
                }));
            }
            let (_, slot) = slots.iter_mut().find(|(old, _)| *old == key)?;
            let next = slot.union(metrics);
            changed |= *slot != next;
            *slot = next;
        }
        Some(Ok((Self { slots }, changed)))
    }
}

/// A derived value for one actual carved occurrence of one exact source slot.
/// The same original may occur in repeated rows/regions; source identity stays
/// original, while physical_page belongs solely to this accepted preparation.
#[derive(Clone)]
pub(crate) struct PreparedFieldOccurrence {
    pub(crate) key: FieldSlotKey,
    payload: Rc<dyn std::any::Any>,
    pub(crate) physical_page: Option<usize>,
    region_role: Option<crate::PageRegionRole>,
    column: Option<u32>,
    pub(crate) glyph: Rc<PreparedFieldGlyph>,
    pub(crate) reserved: FieldMetrics,
    destination: Option<PreparedDocDestination>,
}
impl PreparedFieldOccurrence {
    pub(crate) fn from_original(
        source: &crate::rich_doc::NativeFieldSourceEntry,
        occurrence: DocFieldOccurrence,
        glyph: Rc<PreparedFieldGlyph>,
        reserved: FieldMetrics,
    ) -> Self {
        Self {
            key: FieldSlotKey {
                address: source.address,
                object: source.object,
            },
            payload: Rc::clone(&source.payload),
            physical_page: Some(occurrence.page),
            region_role: occurrence.region_role,
            column: occurrence.column,
            glyph,
            reserved,
            destination: None,
        }
    }
    fn matches(
        &self,
        key: FieldSlotKey,
        payload: &Rc<dyn std::any::Any>,
        physical_page: usize,
    ) -> bool {
        self.key == key
            && self.physical_page == Some(physical_page)
            && Rc::ptr_eq(&self.payload, payload)
    }
    fn matches_occurrence(
        &self,
        key: FieldSlotKey,
        payload: &Rc<dyn std::any::Any>,
        occurrence: DocFieldOccurrence,
    ) -> bool {
        self.matches(key, payload, occurrence.page)
            && self.region_role == occurrence.region_role
            && self.column == occurrence.column
    }
}

/// Frozen field receipt of the existing accepted native source preparation.
/// A physical page plan shares this SAME immutable value; continuous views
/// retain native body/cell '?' glyphs without a physical page count.
/// No reactive model, layout owner, renderer callback, anchor index or cache.
/// Paint, AX, copy and export consume the same already resolved native glyph.
#[derive(Clone)]
pub(crate) struct PreparedFieldFrame {
    source_version: u64,
    total_pages: Option<NonZeroUsize>,
    occurrences: Vec<PreparedFieldOccurrence>,
}
impl std::fmt::Debug for PreparedFieldFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedFieldFrame")
            .field("total_pages", &self.total_pages)
            .field("occurrences", &self.occurrences.len())
            .finish_non_exhaustive()
    }
}
impl PreparedFieldFrame {
    pub(crate) fn accept(
        source_version: u64,
        total_pages: Option<NonZeroUsize>,
        occurrences: Vec<PreparedFieldOccurrence>,
    ) -> Option<Self> {
        // Admission is atomic. A partially fitting or invalid native receipt
        // must never escape merely because earlier occurrences were valid.
        if occurrences.iter().any(|field| {
            !match (total_pages, field.physical_page) {
                (Some(total), Some(page)) => page < total.get(),
                (None, None) => field.glyph.value == DocFieldValue::ContextUnavailable,
                _ => false,
            } || field.destination.is_some_and(|d| {
                total_pages.is_none_or(|total| d.page >= total.get())
                    || !d.point.x.is_finite()
                    || !d.point.y.is_finite()
            }) || !field.reserved.valid()
                || !field.glyph.metrics.valid()
                || field.reserved.width < field.glyph.metrics.width
                || field.reserved.ascent < field.glyph.metrics.ascent
                || field.reserved.descent < field.glyph.metrics.descent
        }) {
            return None;
        }
        Some(Self {
            source_version,
            total_pages,
            occurrences,
        })
    }
    pub(crate) fn total_pages(&self) -> Option<NonZeroUsize> {
        self.total_pages
    }
    pub(crate) fn note_label(
        &self,
        key: FieldSlotKey,
        payload: &Rc<dyn std::any::Any>,
    ) -> Option<Rc<PreparedFieldGlyph>> {
        self.occurrences
            .iter()
            .filter(|field| field.key == key && Rc::ptr_eq(&field.payload, payload))
            .min_by_key(|field| field.physical_page)
            .map(|field| Rc::clone(&field.glyph))
    }
    pub(crate) fn original_occurrence(
        &self,
        key: FieldSlotKey,
        payload: &Rc<dyn std::any::Any>,
        physical_page: usize,
    ) -> Option<&PreparedFieldOccurrence> {
        let mut matches = self
            .occurrences
            .iter()
            .filter(|field| field.matches(key, payload, physical_page));
        let first = matches.next()?;
        // Legacy page-only callers may resolve identical numeric/relative labels,
        // but never receive the wrong header/footer meaning on an ambiguous page.
        matches
            .all(|field| {
                field.glyph.value == first.glyph.value && field.glyph.label == first.glyph.label
            })
            .then_some(first)
    }
    /// A thumbnail/export range retains only its own actual glyphs and source
    /// payloads. Physical numbers and whole-plan total are deliberately frozen;
    /// a local snapshot page zero is translated by its existing page_start.
    pub(crate) fn for_page_range(&self, range: std::ops::Range<usize>) -> Self {
        Self {
            source_version: self.source_version,
            total_pages: self.total_pages,
            occurrences: self
                .occurrences
                .iter()
                .filter(|field| {
                    field
                        .physical_page
                        .is_some_and(|page| range.contains(&page))
                })
                .cloned()
                .collect(),
        }
    }
}

/// Completed output of one ACTUAL native source prepare plus full page carve.
/// The existing DocLayoutIndex/DocPageLayout remain the only mutable owners;
/// this receipt contains only glyphs from real placed original occurrences.
pub(crate) struct FieldCarvePass {
    pub(crate) total_pages: NonZeroUsize,
    pub(crate) occurrences: Vec<PreparedFieldOccurrence>,
}
const FIELD_PREPARATION_PASS_LIMIT: u32 = 64;

/// One common bounded fixed-point policy for DocLayoutIndex::prepare_pages.
/// The caller owns ONE stable native resource context for the WHOLE request.
/// Its closure rebuilds affected field-bearing native source receipts from
/// `slots`, then completes the SAME existing carve before producing glyphs.
/// It must not start a new resource request/clear ordinary MAX object measures
/// between passes. Only the existing outer owner publishes the accepted plan.
///
/// None means exact original attribution/admission was unavailable; it cannot
/// authorize an old field frame or an opaque renderer fallback. Typed native
/// layout/field errors propagate for the outer owner to clear its prior view.
pub(crate) fn prepare_field_passes(
    model: &RichDocModel,
    mut carve: impl FnMut(
        &FieldSlotFrame,
        &[crate::rich_doc::NativeFieldSourceEntry],
    ) -> Option<Result<FieldCarvePass, DocPreparationError>>,
) -> Option<Result<Rc<PreparedFieldFrame>, DocPreparationError>> {
    let (mut slots, sources) = FieldSlotFrame::for_model(model)?;
    for _pass in 1..=FIELD_PREPARATION_PASS_LIMIT {
        let completed = match carve(&slots, &sources)? {
            Ok(value) => value,
            Err(error) => return Some(Err(error)),
        };
        // No independent observed-metrics authority: these are the SAME
        // actual glyph records later frozen for native paint/AX/copy/export.
        for field in &completed.occurrences {
            if !sources
                .iter()
                .any(|source| source.matches(field.key.address, field.key.object, &field.payload))
                || slots.metrics(field.key) != Some(field.reserved)
            {
                return None;
            }
        }
        let observed: Vec<_> = completed
            .occurrences
            .iter()
            .map(|field| (field.key, field.glyph.metrics))
            .collect();
        let (next, changed) = match slots.grow(&observed)? {
            Ok(value) => value,
            Err(error) => return Some(Err(error.into())),
        };
        if !changed {
            // No resizing after carve. Every accepted glyph already fits the
            // exact immutable slots that produced THIS native physical plan.
            return PreparedFieldFrame::accept(
                model.version(),
                Some(completed.total_pages),
                completed.occurrences,
            )
            .map(|frame| Ok(Rc::new(frame)));
        }
        // Discard the intermediate glyph receipt. The ordinary owner reuses
        // unaffected native sources and re-carves using the grown whole batch.
        slots = next;
    }
    Some(Err(FieldPreparationError::WorkLimit {
        passes: FIELD_PREPARATION_PASS_LIMIT,
    }
    .into()))
}

/// Captured while the SAME native object placeholder receives its fully folded
/// style. This is disposable request input, not a source model or shape cache.
/// One source style may serve repeated physical occurrences of that original.
#[derive(Clone)]
pub(crate) struct PreparedFieldSourceStyle {
    context: ObjectMeasureCtx,
    run: crate::ResolvedRunStyle,
    // Same original source/run; only actual native wrap context can vary.
    other_contexts: Vec<ObjectMeasureCtx>,
}
impl PreparedFieldSourceStyle {
    fn agrees(&self, context: &ObjectMeasureCtx, run: &crate::ResolvedRunStyle) -> bool {
        self.context.style == context.style
            && self.run == *run
            && (self.context.avail_width == context.avail_width
                || self.other_contexts.iter().any(|old| {
                    old.avail_width == context.avail_width && old.style == context.style
                }))
    }
    fn context_for_width(&self, width: Option<f32>) -> Option<&ObjectMeasureCtx> {
        width.map_or(Some(&self.context), |width| {
            std::iter::once(&self.context)
                .chain(self.other_contexts.iter())
                .find(|context| context.avail_width == width)
        })
    }
}

/// Add a paragraph-local native placeholder byte to its ACTUAL source origin.
/// Cells supply their existing newline-joined paragraph prefix. Body/Region
/// supply original paragraph zero. Affinity for source slots is canonical;
/// anchor affinity remains owned by the original reference target separately.
fn field_source_address(mut origin: DocAddress, local: crate::BytePos) -> Option<DocAddress> {
    let (pos, affinity) = match &mut origin {
        DocAddress::Document { pos, affinity, .. }
        | DocAddress::Cell { pos, affinity, .. }
        | DocAddress::Region { pos, affinity, .. } => (pos, affinity),
    };
    pos.0 = pos.0.checked_add(local.0)?;
    *affinity = crate::Affinity::Downstream;
    Some(origin)
}

/// One lexical actual-native source-measure pass. Every semantic field is
/// intercepted before the ordinary object cache, including refused attribution.
/// None is reserved ONLY for ordinary opaque objects; a field cannot fall back
/// to application measure/baseline/describe merely because context is missing.
/// The owning request checks availability before publishing any page receipt.
pub(super) struct FieldMeasureInput<'a> {
    pub(super) object: ObjectId,
    pub(super) local: crate::BytePos,
    pub(super) payload: &'a Rc<dyn std::any::Any>,
    pub(super) context: &'a ObjectMeasureCtx,
    pub(super) run: &'a crate::ResolvedRunStyle,
}
enum FieldMeasureMode<'a> {
    Paged {
        slots: &'a FieldSlotFrame,
        styles: &'a mut [Option<PreparedFieldSourceStyle>],
    },
    Unpaged {
        occurrences: &'a mut Vec<PreparedFieldOccurrence>,
    },
}
pub(crate) struct FieldMeasurePass<'a> {
    sources: &'a [crate::rich_doc::NativeFieldSourceEntry],
    mode: FieldMeasureMode<'a>,
    unavailable: bool,
    error: Option<FieldPreparationError>,
}
impl<'a> FieldMeasurePass<'a> {
    pub(crate) fn new(
        slots: &'a FieldSlotFrame,
        sources: &'a [crate::rich_doc::NativeFieldSourceEntry],
        styles: &'a mut [Option<PreparedFieldSourceStyle>],
    ) -> Option<Self> {
        (styles.len() == sources.len()).then_some(Self {
            sources,
            mode: FieldMeasureMode::Paged { slots, styles },
            unavailable: false,
            error: None,
        })
    }
    fn unpaged(
        sources: &'a [crate::rich_doc::NativeFieldSourceEntry],
        occurrences: &'a mut Vec<PreparedFieldOccurrence>,
    ) -> Self {
        Self {
            sources,
            mode: FieldMeasureMode::Unpaged { occurrences },
            unavailable: false,
            error: None,
        }
    }
    pub(super) fn note_mark_metrics(&self, note: crate::DocNoteId) -> FieldMetrics {
        let Some(source) = self
            .sources
            .iter()
            .find(|source| source.source.kind() == DocFieldKind::NoteReference(note))
        else {
            return FieldMetrics::ZERO;
        };
        self.slot_frame()
            .and_then(|slots| {
                slots.metrics(FieldSlotKey {
                    address: source.address,
                    object: source.object,
                })
            })
            .unwrap_or(FieldMetrics::ZERO)
    }
    pub(crate) fn available(&self) -> bool {
        !self.unavailable
    }
    pub(super) fn slot_frame(&self) -> Option<&FieldSlotFrame> {
        match &self.mode {
            FieldMeasureMode::Paged { slots, .. } => Some(slots),
            FieldMeasureMode::Unpaged { .. } => None,
        }
    }
    /// Equality inputs for the existing shape owner, not a generation clock.
    pub(super) fn sources_needing_shape(
        &self,
        previous: Option<&FieldSlotFrame>,
    ) -> Vec<DocAddress> {
        match &self.mode {
            FieldMeasureMode::Paged { slots, styles } => self
                .sources
                .iter()
                .enumerate()
                .filter_map(|(index, source)| {
                    let key = FieldSlotKey {
                        address: source.address,
                        object: source.object,
                    };
                    (styles[index].is_none()
                        || previous.and_then(|old| old.metrics(key)) != slots.metrics(key))
                    .then_some(source.address)
                })
                .collect(),
            // On a changed unpaged request the native '?' metrics are prepared
            // through this SAME source measure seam. Unchanged requests reuse
            // the existing accepted frame before entering this method.
            FieldMeasureMode::Unpaged { .. } => {
                self.sources.iter().map(|source| source.address).collect()
            }
        }
    }
    pub(super) fn measure(
        &mut self,
        origin: Option<DocAddress>,
        input: FieldMeasureInput<'_>,
        engine: &TextLayoutEngine,
        fallback: Direction,
    ) -> Option<crate::inline_object::TransientObjectMetrics> {
        let FieldMeasureInput {
            object,
            local,
            payload,
            context,
            run,
        } = input;
        if !payload.is::<NativeFieldSource>() {
            return None;
        }
        let zero = (
            openapp_geo::Size {
                width: 0.0,
                height: 0.0,
            },
            Some(0.0),
        );
        let matched = origin
            .and_then(|origin| field_source_address(origin, local))
            .and_then(|address| {
                self.sources
                    .iter()
                    .position(|source| source.matches(address, object, payload))
            });
        let Some(index) = matched else {
            self.unavailable = true;
            return Some(zero);
        };
        let source = &self.sources[index];
        let key = FieldSlotKey {
            address: source.address,
            object,
        };
        match &mut self.mode {
            FieldMeasureMode::Paged { slots, styles } => {
                let Some(metrics) = slots.metrics(key).filter(|metrics| metrics.valid()) else {
                    self.unavailable = true;
                    return Some(zero);
                };
                match &mut styles[index] {
                    Some(previous)
                        if previous.context.style != context.style || previous.run != *run =>
                    {
                        self.unavailable = true
                    }
                    Some(previous) => {
                        if !previous.agrees(context, run) {
                            previous.other_contexts.push(context.clone());
                        }
                    }
                    None => {
                        styles[index] = Some(PreparedFieldSourceStyle {
                            context: context.clone(),
                            run: run.clone(),
                            other_contexts: Vec::new(),
                        })
                    }
                }
                Some((metrics.size(), Some(metrics.baseline_offset())))
            }
            FieldMeasureMode::Unpaged { occurrences } => {
                // Continuous presentation has no header/footer occurrence or
                // Region editing/AX surface. Those potential sources keep a
                // zero placeholder, bypass opaque hooks, and cannot fail the
                // visible body/cell request by shaping an unused field glyph.
                if matches!(source.address, DocAddress::Region { .. }) {
                    return Some(zero);
                }
                // No physical setup/count/page is inferred from viewport wrap.
                // This is an actual native glyph producer, never paint/AX.
                let glyph = match PreparedFieldGlyph::prepare(
                    engine,
                    key,
                    DocFieldValue::ContextUnavailable,
                    context,
                    run,
                    fallback,
                ) {
                    Ok(glyph) => Rc::new(glyph),
                    Err(error) => {
                        self.error = Some(error);
                        self.unavailable = true;
                        return Some(zero);
                    }
                };
                if occurrences.iter().any(|old| old.key == key) {
                    self.unavailable = true;
                    return Some(zero);
                }
                let reserved = glyph.metrics;
                occurrences.push(PreparedFieldOccurrence {
                    key,
                    payload: Rc::clone(payload),
                    physical_page: None,
                    region_role: None,
                    column: None,
                    glyph,
                    reserved,
                    destination: None,
                });
                Some((reserved.size(), Some(reserved.baseline_offset())))
            }
        }
    }
}

/// Complete glyph records ONLY after the actual native full-plan carve. The
/// caller enumerates original source indices and physical pages from existing
/// fragment geometry; this function neither builds another map nor guesses a
/// source's page from enumeration order. Missing style/source/page attribution
/// refuses atomically. Repeated occurrences use the same source style and may
/// resolve to different PageNumber glyphs while sharing one reserved slot.
pub(crate) struct FieldOccurrenceInputs<'a> {
    engine: &'a TextLayoutEngine,
    model: &'a RichDocModel,
    slots: &'a FieldSlotFrame,
    sources: &'a [crate::rich_doc::NativeFieldSourceEntry],
    styles: &'a [Option<PreparedFieldSourceStyle>],
    total_pages: NonZeroUsize,
    fallback: Direction,
    labels: &'a DocFieldLabels,
}
pub(crate) fn prepare_actual_field_occurrences(
    inputs: FieldOccurrenceInputs<'_>,
    placements: impl IntoIterator<Item = (usize, NativeFieldPlacement)>,
    mut placements_for: impl FnMut(DocAddress) -> Option<Vec<NativeFieldPlacement>>,
) -> Option<Result<FieldCarvePass, DocPreparationError>> {
    let FieldOccurrenceInputs {
        engine,
        model,
        slots,
        sources,
        styles,
        total_pages,
        fallback,
        labels,
    } = inputs;
    if styles.len() != sources.len() {
        return None;
    }
    let placements: Vec<_> = placements.into_iter().collect();
    let note_values = if sources
        .iter()
        .any(|source| matches!(source.source.kind(), DocFieldKind::NoteReference(_)))
    {
        let mut first =
            std::collections::BTreeMap::<crate::DocNoteId, &NativeFieldPlacement>::new();
        for (index, placement) in &placements {
            let source = sources.get(*index)?;
            if let DocFieldKind::NoteReference(id) = source.source.kind() {
                first
                    .entry(id)
                    .and_modify(|previous| {
                        if placement.compare(previous).is_lt() {
                            *previous = placement;
                        }
                    })
                    .or_insert(placement);
            }
        }
        match model.note_numbers(None, &mut |reference| {
            first
                .get(&reference.source.id())
                .map(|placed| (placed.occurrence.page, placed.section))
        }) {
            Ok(values) => Some(values),
            Err(error) => return Some(Err(crate::PageRegionLayoutError::from(error).into())),
        }
    } else {
        None
    };
    let mut occurrences = Vec::new();
    for (index, placement) in placements {
        let occurrence = placement.occurrence;
        let physical_page = occurrence.page;
        if physical_page >= total_pages.get() {
            return None;
        }
        let source = sources.get(index)?;
        let style = styles.get(index)?.as_ref()?;
        let context = style.context_for_width(placement.wrap_width)?;
        let key = FieldSlotKey {
            address: source.address,
            object: source.object,
        };
        let reserved = slots.metrics(key)?;
        if occurrences.iter().any(|old: &PreparedFieldOccurrence| {
            old.matches_occurrence(key, &source.payload, occurrence)
        }) {
            continue;
        }
        let value = if let DocFieldKind::NoteReference(id) = source.source.kind() {
            note_values.as_ref()?.get(&id).map_or(
                DocFieldValue::Unresolved(DocFieldUnresolvedReason::Unplaced),
                |&(number, style)| DocFieldValue::NoteNumber {
                    number,
                    style: source.source.number_format().unwrap_or(style),
                },
            )
        } else {
            resolve_occurrence_value(
                model,
                &source.source,
                &placement,
                total_pages,
                &mut placements_for,
            )
        };
        if let DocFieldKind::NoteReference(note) = source.source.kind()
            && !matches!(value, DocFieldValue::NoteNumber { .. })
        {
            return Some(Err(crate::PageRegionLayoutError::from(
                crate::DocNoteLayoutError::CounterOverflow { note },
            )
            .into()));
        }
        let glyph = match PreparedFieldGlyph::prepare_localized(
            engine, key, value, labels, context, &style.run, fallback,
        ) {
            Ok(glyph) => Rc::new(glyph),
            Err(error) => return Some(Err(error.into())),
        };
        let mut field = PreparedFieldOccurrence::from_original(source, occurrence, glyph, reserved);
        if model.field_reference_is_interactive(source.address)
            && let Some(Ok(target)) = source.source.reference_target(model)
            && let Some(placed) = placements_for(target)
            && let [target] = placed.as_slice()
        {
            field.destination = Some(PreparedDocDestination {
                key: openapp_paint::PdfDestination::in_document(index as u64),
                page: target.occurrence.page,
                point: target.page_point,
            });
        }
        occurrences.push(field);
    }
    Some(Ok(FieldCarvePass {
        total_pages,
        occurrences,
    }))
}

/// Query the one accepted native fragment map using the SAME cell projection
/// as painting/hit/selection. No model mirror, layout pass or placement index.
fn actual_source_placements(
    model: &RichDocModel,
    index: &super::DocLayoutIndex,
    pages: &crate::DocPageLayout,
    address: DocAddress,
) -> Option<Vec<NativeFieldPlacement>> {
    use crate::doc_page_layout::{native_caret_line, CellRowProjections};
    use crate::{Affinity, PageRegionRole, ResolvedDocAddress};
    let resolved = model.resolve_address(address)?;
    if model.address_of(resolved) != Some(address) {
        return None;
    }
    let mut found = Vec::new();
    match resolved {
        ResolvedDocAddress::Region {
            region,
            paragraph,
            pos,
            affinity,
        } => {
            let block = model.region(region)?.paragraphs().get(paragraph)?.id();
            for (page, assignment) in pages.pages().iter().enumerate() {
                for (fragment, note) in assignment.notes().iter().enumerate().filter(|(_, note)| {
                    note.source().region_id() == region && model.owns_note_source(&note.source())
                }) {
                    for entry in note.entries().iter().filter(|entry| entry.id == block) {
                        let shape = entry.shaped()?;
                        let line = native_caret_line(shape, pos.0, affinity)?;
                        if !note.contains_line(block, line) {
                            continue;
                        }
                        let rect = note.rect();
                        let caret = shape.caret_rect_at(pos, affinity);
                        found.push(NativeFieldPlacement {
                            is_note: true,
                            section: assignment.numbering_section(None),
                            wrap_width: Some(shape.prepared_wrap_width()),
                            occurrence: DocFieldOccurrence {
                                page,
                                region_role: None,
                                column: None,
                            },
                            fragment,
                            y: rect.origin.y + entry.y + shape.line_box(line).0,
                            page_point: openapp_geo::space::Point::new(
                                rect.origin.x + entry.indent + caret.origin.x,
                                rect.origin.y + entry.y + caret.origin.y,
                            ),
                            source_order: (paragraph, 0, 0, pos.0),
                        });
                    }
                }
                for role in [PageRegionRole::Header, PageRegionRole::Footer] {
                    let Some((source, rect, entries)) = assignment.region_layout(role) else {
                        continue;
                    };
                    if source != region {
                        continue;
                    }
                    for (fragment, entry) in entries
                        .iter()
                        .enumerate()
                        .filter(|(_, entry)| entry.id == block)
                    {
                        let shape = entry.shaped()?;
                        let line = native_caret_line(shape, pos.0, affinity)?;
                        found.push(NativeFieldPlacement {
                            is_note: false,
                            section: assignment.numbering_section(None),
                            wrap_width: Some(shape.prepared_wrap_width()),
                            occurrence: DocFieldOccurrence {
                                page,
                                region_role: Some(role),
                                column: None,
                            },
                            fragment,
                            y: shape.line_box(line).0,
                            page_point: {
                                let caret = shape.caret_rect_at(pos, affinity);
                                openapp_geo::space::Point::new(
                                    rect.origin.x + entry.indent + caret.origin.x,
                                    rect.origin.y + entry.y + caret.origin.y,
                                )
                            },
                            source_order: (paragraph, 0, 0, pos.0),
                        });
                    }
                }
            }
        }
        ResolvedDocAddress::Document { caret, affinity } => {
            let original = model.block(caret.block).id();
            let entry = index.entries().iter().find(|entry| entry.id == original)?;
            for (page, assignment) in pages.pages().iter().enumerate() {
                for (fragment, (slice, top)) in assignment
                    .placed_slices()
                    .enumerate()
                    .filter(|(_, (slice, _))| slice.block == original)
                {
                    let entry = assignment.prepared_layout(slice).unwrap_or(entry);
                    let shape = entry.shaped()?;
                    let Some(line) = crate::doc_page_layout::native_caret_line_in_window(
                        shape,
                        slice.first_line,
                        slice.line_count,
                        caret.pos.0,
                        affinity,
                    ) else {
                        continue;
                    };
                    found.push(NativeFieldPlacement {
                        is_note: false,
                        section: assignment.numbering_section(Some(slice)),
                        wrap_width: Some(shape.prepared_wrap_width()),
                        occurrence: DocFieldOccurrence {
                            page,
                            region_role: None,
                            column: Some(slice.column),
                        },
                        fragment,
                        y: shape.line_box(line).0,
                        page_point: {
                            let native = shape.caret_rect_at(caret.pos, affinity);
                            let column = assignment.slice_column_rect(slice)?;
                            openapp_geo::space::Point::new(
                                column.origin.x + entry.indent + native.origin.x,
                                column.origin.y + top + native.origin.y
                                    - shape.line_box(slice.first_line).0,
                            )
                        },
                        source_order: (caret.block, 0, 0, caret.pos.0),
                    });
                }
            }
        }
        ResolvedDocAddress::Cell { caret, affinity } => {
            let table = model.block(caret.block).as_table()?;
            let source = table.cell_or_default(caret.row, caret.col);
            let (paragraph, local) = source.resolve_flat(caret.pos.0);
            let entry = index
                .entries()
                .iter()
                .find(|entry| entry.id == table.id())?;
            for (page, assignment) in pages.pages().iter().enumerate() {
                for (fragment, (slice, top)) in assignment
                    .placed_slices()
                    .enumerate()
                    .filter(|(_, (slice, _))| slice.block == table.id())
                {
                    let entry = assignment.prepared_layout(slice).unwrap_or(entry);
                    let rows = CellRowProjections::fragment(entry, slice)?;
                    for cell in rows
                        .flat_map(|row| row.cells())
                        .filter(|cell| cell.addr.row == caret.row && cell.addr.col == caret.col)
                    {
                        for projection in cell
                            .paragraphs()
                            .filter(|p| p.paragraph == paragraph && p.owns_caret(local.0, affinity))
                        {
                            let line = native_caret_line(projection.shaped, local.0, affinity)?;
                            found.push(NativeFieldPlacement {
                                is_note: false,
                                section: assignment.numbering_section(Some(slice)),
                                wrap_width: Some(projection.shaped.prepared_wrap_width()),
                                occurrence: DocFieldOccurrence {
                                    page,
                                    region_role: None,
                                    column: Some(slice.column),
                                },
                                fragment,
                                y: projection.origin.y + projection.shaped.line_box(line).0,
                                page_point: {
                                    let native = projection.shaped.caret_rect_at(local, affinity);
                                    let column = assignment.slice_column_rect(slice)?;
                                    let rect = projection.to_view(
                                        column.origin,
                                        top,
                                        entry.indent,
                                        native,
                                        1.0,
                                    );
                                    openapp_geo::space::Point::new(rect.origin.x, rect.origin.y)
                                },
                                source_order: (caret.block, caret.row, caret.col, caret.pos.0),
                            });
                        }
                    }
                }
            }
        }
        ResolvedDocAddress::Atomic { block, affinity } => {
            let original = model.block(block).id();
            for (page, assignment) in pages.pages().iter().enumerate() {
                for (fragment, (slice, top)) in assignment
                    .placed_slices()
                    .enumerate()
                    .filter(|(_, (slice, _))| slice.block == original)
                {
                    found.push(NativeFieldPlacement {
                        is_note: false,
                        section: assignment.numbering_section(Some(slice)),
                        wrap_width: None,
                        occurrence: DocFieldOccurrence {
                            page,
                            region_role: None,
                            column: Some(slice.column),
                        },
                        fragment,
                        y: if affinity == Affinity::Upstream {
                            slice.height
                        } else {
                            0.0
                        },
                        page_point: {
                            let column = assignment.slice_column_rect(slice)?;
                            openapp_geo::space::Point::new(
                                column.origin.x,
                                column.origin.y
                                    + top
                                    + if affinity == Affinity::Upstream {
                                        slice.height
                                    } else {
                                        0.0
                                    },
                            )
                        },
                        source_order: (block, 0, 0, 0),
                    });
                }
            }
            let retained = if affinity == Affinity::Upstream {
                found.pop()
            } else {
                found.into_iter().next()
            };
            return Some(retained.into_iter().collect());
        }
    }
    Some(found)
}

/// Exact inputs of the EXISTING native preparation owner. A changed request
/// starts at canonical zero. The Weak checks the accepted page receipt without
/// owning a second plan; renderer/font/prepared MAX always disables reuse.
#[derive(Clone, PartialEq)]
struct FieldPreparationInputs {
    model_version: u64,
    base: crate::TextStyle,
    setup: Option<crate::PageSetup>,
    width: f32,
    region_width: f32,
    has_fields: bool,
    table_rule: f32,
    labels: DocFieldLabels,
    gap: f32,
    direction: Direction,
    resources: super::resources::ResourceContext,
}
pub(super) struct FieldPreparationKey {
    inputs: FieldPreparationInputs,
    frame: std::rc::Weak<PreparedFieldFrame>,
}
impl FieldPreparationKey {
    // Callback-free equality of the ACTUAL existing source owner, not merely
    // remembered request arguments. Resource/provisional invalidation may clear
    // original entries/base while leaving a frozen old page value available.
    fn source_current(&self, index: &crate::DocLayoutIndex) -> bool {
        index.field_labels == self.inputs.labels
            && index.resources == self.inputs.resources
            && index.base.as_ref() == Some(&self.inputs.base)
            && index.table_rule == self.inputs.table_rule
            && index.laid_table_rule == self.inputs.table_rule
            && index.width == self.inputs.width
            && index.block_gap == self.inputs.gap
            && index.stacked_gap == self.inputs.gap
            && index.window_direction == self.inputs.direction
            && index
                .field_frame
                .as_ref()
                .is_some_and(|frame| std::rc::Weak::ptr_eq(&self.frame, &Rc::downgrade(frame)))
    }
    fn current(
        &self,
        inputs: &FieldPreparationInputs,
        pages: &crate::DocPageLayout,
        index: &crate::DocLayoutIndex,
    ) -> bool {
        inputs.resources.reusable()
            && pages.prepared_generation() != u64::MAX
            && self.source_current(index)
            && self.inputs == *inputs
            && pages
                .field_frame_identity()
                .is_some_and(|frame| std::rc::Weak::ptr_eq(&self.frame, &frame))
    }
}

impl super::DocLayoutIndex {
    /// Prepare original native text, current page reserves and field glyphs as
    /// one accepted physical page request. `Ok(true)` publishes current pages;
    /// `Ok(false)` has no accepted native/source context and retires old pages.
    /// Typed hard layout/field errors also retire every prior live page/glyph.
    /// Unresolved references remain per-field values, not hard preparation errors.
    ///
    /// This producer owns bounded field convergence. Page/paint/AX/copy/export
    /// consumers only read its accepted immutable receipts and never resolve or
    /// reshape field labels themselves. Pass the actual print request setup;
    /// viewport dimensions are not an alternative physical page context.
    pub fn prepare_pages(
        &mut self,
        model: &RichDocModel,
        base: &crate::TextStyle,
        pages: &mut crate::DocPageLayout,
        setup: crate::PageSetup,
        embeds: Option<&dyn super::DocEmbedRenderer>,
        objects: Option<&dyn super::DocObjectRenderer>,
    ) -> Result<bool, DocPreparationError> {
        self.prepare_native_field_pages(model, base, pages, setup, embeds, objects)
            .transpose()
            .map(|ready| ready.is_some())
    }

    /// Concrete request producer for the existing native source index and page
    /// owner, behind the same public native preparation door.
    /// None is unavailable native/source attribution; Some(Err) is typed hard
    /// failure. Both retire every prior live page/glyph receipt atomically.
    ///
    /// Synchronize resource providers ONCE. The bounded loop only revisits the
    /// same internal source preparer and original carve with whole-batch grown
    /// slots; ordinary MAX object measures are never cleared between passes.
    pub(super) fn prepare_native_field_pages(
        &mut self,
        model: &RichDocModel,
        base: &crate::TextStyle,
        pages: &mut crate::DocPageLayout,
        setup: crate::PageSetup,
        embeds: Option<&dyn super::DocEmbedRenderer>,
        objects: Option<&dyn super::DocObjectRenderer>,
    ) -> Option<Result<(), DocPreparationError>> {
        let facts = model.field_facts();
        if let Err(error) = facts.notes {
            pages.refuse_current_preparation(Some(
                crate::PageRegionLayoutError::Notes(error).into(),
            ));
            return Some(Err(crate::PageRegionLayoutError::Notes(error).into()));
        }
        self.sync_resources(Some(objects), Some(embeds));
        let inputs = FieldPreparationInputs {
            model_version: model.version(),
            base: base.clone(),
            setup: Some(setup.clone()),
            width: setup.column_width(),
            region_width: setup.content_width(),
            has_fields: facts.prepared_fields,
            table_rule: self.table_rule,
            labels: self.field_labels.clone(),
            gap: self.block_gap,
            direction: self.window_direction,
            resources: self.resources,
        };
        if self
            .field_request
            .as_ref()
            .is_some_and(|key| key.current(&inputs, pages, self))
        {
            return Some(Ok(()));
        }
        self.field_request = Some(FieldPreparationKey {
            inputs: inputs.clone(),
            frame: std::rc::Weak::new(),
        });
        self.field_frame = None;
        self.field_error = None;
        let mut styles: Vec<Option<PreparedFieldSourceStyle>> = Vec::new();
        let mut initialized = false;
        let labels = self.field_labels.clone();
        let accepted = prepare_field_passes(model, |slots, sources| {
            if !initialized {
                styles.resize_with(sources.len(), || None);
                initialized = true;
            }
            {
                let mut measure = FieldMeasurePass::new(slots, sources, &mut styles)?;
                self.relayout_native_sources_in_context(
                    model,
                    base,
                    super::NativeSourceInputs {
                        width: setup.column_width(),
                        region_width: setup.content_width(),
                        embeds,
                        objects,
                        fields: Some(&mut measure),
                    },
                );
                if !measure.available() {
                    return None;
                }
                if !matches!(setup.columns, crate::PageColumns::Equal)
                    || !model.sections().is_empty()
                {
                    let entries = self.entries.clone();
                    let regions = self.regions.clone();
                    let gap = self.block_gap;
                    let sections =
                        self.prepare_flow_sections(model, base, objects, Some(&mut measure));
                    let mut table_shapes = std::collections::HashMap::<
                        (crate::BlockId, u32),
                        Rc<super::BlockLayout>,
                    >::new();
                    let mut flow = |block, window: &super::NativeFlowWindow, width: f32| {
                        if let super::NativeFlowWindow::Table(windows) = window {
                            let key = (block, width.to_bits());
                            let full = if let Some(shape) = table_shapes.get(&key) {
                                Rc::clone(shape)
                            } else {
                                let shape = self.prepare_flow_source(
                                    model,
                                    base,
                                    block,
                                    (&super::NativeFlowWindow::Table(Vec::new()), width),
                                    (objects, embeds),
                                    Some(&mut measure),
                                )?;
                                table_shapes.insert(key, Rc::clone(&shape));
                                shape
                            };
                            self.prepare_flow_table_windows(
                                model,
                                base,
                                &full,
                                windows,
                                objects,
                                Some(&mut measure),
                            )
                        } else {
                            self.prepare_flow_source(
                                model,
                                base,
                                block,
                                (window, width),
                                (objects, embeds),
                                Some(&mut measure),
                            )
                        }
                    };
                    if let Err(error) = pages.paginate_flow_sources(
                        &entries,
                        &regions,
                        setup.clone(),
                        gap,
                        &sections,
                        &mut flow,
                    ) {
                        return Some(Err(error.into()));
                    }
                    if !measure.available() {
                        return None;
                    }
                } else if let Err(error) = pages.paginate_prepared_native(self, setup.clone()) {
                    return Some(Err(error.into()));
                }
            }
            let total_pages = NonZeroUsize::new(pages.pages().len())?;
            let mut placements = Vec::new();
            for (index, source) in sources.iter().enumerate() {
                for placement in actual_source_placements(model, self, pages, source.address)? {
                    placements.push((index, placement));
                }
            }
            let mut target_unavailable = false;
            let completed = prepare_actual_field_occurrences(
                FieldOccurrenceInputs {
                    engine: &self.engine,
                    model,
                    slots,
                    sources,
                    styles: &styles,
                    total_pages,
                    fallback: self.window_direction,
                    labels: &labels,
                },
                placements,
                |target| match actual_source_placements(model, self, pages, target) {
                    Some(placed) => Some(placed),
                    None => {
                        target_unavailable = true;
                        None
                    }
                },
            );
            if target_unavailable {
                None
            } else {
                completed
            }
        });
        match accepted {
            Some(Ok(frame)) => {
                self.field_request = Some(FieldPreparationKey {
                    inputs,
                    frame: Rc::downgrade(&frame),
                });
                self.field_frame = Some(Rc::clone(&frame));
                pages.accept_field_frame(frame);
                Some(Ok(()))
            }
            Some(Err(error)) => {
                self.field_frame = None;
                self.field_error = match error {
                    DocPreparationError::Fields(error) => Some(error),
                    DocPreparationError::Layout(_) => None,
                };
                pages.refuse_current_preparation(Some(error));
                Some(Err(error))
            }
            None => {
                self.field_frame = None;
                pages.refuse_current_preparation(None);
                None
            }
        }
    }
}

/// Destination proven by the same accepted native field/page preparation.
/// Repeated or unplaced targets have no destination; no physical page is guessed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreparedDocDestination {
    key: openapp_paint::PdfDestination,
    page: usize,
    point: openapp_geo::space::Point<openapp_geo::space::Local>,
}
impl PreparedDocDestination {
    /// Opaque name within this accepted export document.
    pub fn key(self) -> openapp_paint::PdfDestination {
        self.key
    }
    /// Original physical page index.
    pub fn page(self) -> usize {
        self.page
    }
    /// True-size native point within that physical page.
    pub fn point(self) -> openapp_geo::space::Point<openapp_geo::space::Local> {
        self.point
    }
}
/// One immutable glyph and optional destination from accepted preparation.
/// The glyph and reservation belong to this physical field occurrence; painting
/// reuses that accepted native shape. A destination is present only for an authored
/// hyperlink whose original target resolves to one unambiguous export placement.
#[derive(Clone)]
pub struct PreparedDocField {
    glyph: Rc<PreparedFieldGlyph>,
    reserved: FieldMetrics,
    destination: Option<PreparedDocDestination>,
}
impl PreparedDocField {
    /// Accepted same-document link destination, when explicitly authored and unambiguous.
    pub fn destination(&self) -> Option<PreparedDocDestination> {
        self.destination
    }
    /// Resolved semantic value of this actual physical occurrence.
    pub fn value(&self) -> DocFieldValue {
        self.glyph.value
    }
    /// Frozen printed digits or the explicit unresolved marker.
    pub fn label(&self) -> &str {
        &self.glyph.label
    }
    /// Explanation attached to the existing single AX TextRun, when unresolved.
    pub fn accessibility_reason(&self) -> Option<&'static str> {
        self.glyph.value.accessibility_reason()
    }
    /// SAME native glyph paragraph retained by preparation, not reshaped text.
    pub fn paragraph(&self) -> Option<&Rc<LaidOutParagraph>> {
        self.glyph.shape.as_ref()
    }
    /// Native glyph origin relative to its original reserved placeholder box.
    /// Narrow digits align inside the accepted slot and keep its baseline.
    pub fn offset(&self) -> Option<openapp_geo::space::Point<openapp_geo::space::Local>> {
        let size = self.reserved.size();
        self.glyph.origin(
            openapp_geo::space::Rect::new(0.0, 0.0, size.width, size.height),
            self.reserved,
        )
    }
}

/// Immutable field projection of an already accepted native preparation.
/// Continuous source projections explicitly have no physical page count.
/// Retains only that range's actual glyph/source payload receipts. Physical
/// page indices and whole-document total remain those of the original plan,
/// so a one-page thumbnail never renumbers its printed content to page one.
#[derive(Clone)]
pub struct PreparedDocFields {
    frame: Rc<PreparedFieldFrame>,
    owner: std::rc::Weak<PreparedFieldFrame>,
    range: Option<std::ops::Range<usize>>,
}
impl PartialEq for PreparedDocFields {
    fn eq(&self, other: &Self) -> bool {
        self.same_preparation(other)
    }
}
impl Eq for PreparedDocFields {}
impl PreparedDocFields {
    /// Equality of the exact accepted immutable owner and requested physical
    /// range. Stable across pure reads, including MAX; a fresh preparing
    /// request replaces the owner. This is NOT current-view/resource admission.
    pub fn same_preparation(&self, other: &Self) -> bool {
        std::rc::Weak::ptr_eq(&self.owner, &other.owner) && self.range == other.range
    }
    /// Check the original model revision recorded by this immutable receipt.
    /// Exact source/object/payload identity is still checked by `original_field`.
    /// This is not live resource/view admission: current view consumers obtain
    /// this projection from their SAME checked current preparation owner.
    pub fn is_for_source(&self, model: &RichDocModel) -> bool {
        self.frame.source_version == model.version()
    }
    /// Whole accepted physical document total; None in an unpaged source view.
    /// A viewport never supplies a guessed physical count.
    pub fn total_pages(&self) -> Option<NonZeroUsize> {
        self.frame.total_pages()
    }
    /// Fingerprint of frozen resolved labels and native reserved slots in this accepted range.
    /// Pair with the original block versions and native resource/base-style
    /// inputs for paint reuse; this is neither a live model revision nor a
    /// standalone shaping key. The range owner already contains only its
    /// actual physical occurrences, preserving original page numbers.
    pub fn resolved_text_fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut fingerprint = std::collections::hash_map::DefaultHasher::new();
        for field in &self.frame.occurrences {
            std::mem::discriminant(&field.key.address).hash(&mut fingerprint);
            match field.key.address {
                DocAddress::Region {
                    region,
                    block,
                    pos,
                    affinity,
                } => {
                    region.hash(&mut fingerprint);
                    block.hash(&mut fingerprint);
                    pos.0.hash(&mut fingerprint);
                    (affinity as u8).hash(&mut fingerprint);
                }
                DocAddress::Document {
                    block,
                    pos,
                    affinity,
                } => {
                    block.hash(&mut fingerprint);
                    pos.0.hash(&mut fingerprint);
                    (affinity as u8).hash(&mut fingerprint);
                }
                DocAddress::Cell {
                    table,
                    row,
                    col,
                    pos,
                    affinity,
                } => {
                    table.hash(&mut fingerprint);
                    row.hash(&mut fingerprint);
                    col.hash(&mut fingerprint);
                    pos.0.hash(&mut fingerprint);
                    (affinity as u8).hash(&mut fingerprint);
                }
            }
            if let Some(destination) = field.destination {
                destination.key.hash(&mut fingerprint);
                destination.page.hash(&mut fingerprint);
                destination.point.x.to_bits().hash(&mut fingerprint);
                destination.point.y.to_bits().hash(&mut fingerprint);
            }
            field.key.object.hash(&mut fingerprint);
            field.physical_page.hash(&mut fingerprint);
            field.column.hash(&mut fingerprint);
            field
                .region_role
                .map(|role| match role {
                    crate::PageRegionRole::Header => 0_u8,
                    crate::PageRegionRole::Footer => 2,
                })
                .hash(&mut fingerprint);
            field.glyph.label.hash(&mut fingerprint);
            // The same label may be right-aligned in a wider accepted slot
            // (for example a shared header's reservation across more pages).
            // The native painter consumes all three reserved metrics.
            let FieldMetrics {
                width,
                ascent,
                descent,
            } = field.reserved;
            for value in [width, ascent, descent] {
                value.to_bits().hash(&mut fingerprint);
            }
        }
        fingerprint.finish()
    }
    /// Visit native link destinations included in this frozen physical range.
    /// Duplicate field occurrences share a single destination emission.
    pub fn for_each_destination(&self, mut visit: impl FnMut(PreparedDocDestination)) {
        let mut emitted = std::collections::HashSet::new();
        for field in &self.frame.occurrences {
            if let Some(destination) = field.destination
                && self
                    .range
                    .as_ref()
                    .is_none_or(|range| range.contains(&destination.page))
                && emitted.insert(destination.key)
            {
                visit(destination);
            }
        }
    }
    /// Visit the already shaped glyph paragraphs retained by this accepted
    /// physical range, for export font/glyph diagnostics. No model, shaping,
    /// provider callback or native preparation is consulted by this read.
    pub fn for_each_paragraph(&self, mut visit: impl FnMut(&LaidOutParagraph)) {
        for field in &self.frame.occurrences {
            if let Some(shape) = field.glyph.shape.as_deref() {
                visit(shape);
            }
        }
    }

    /// Read a logical source caption from the accepted frame. An exact hint
    /// chooses repeated cell/header/footer labels. A field omitted from the
    /// active cell piece uses its first actual printed placement; shared regions
    /// require their occurrence context. Painting uses the strict exact lookup.
    pub fn original_source_field(
        &self,
        address: DocAddress,
        object: ObjectId,
        payload: &Rc<dyn std::any::Any>,
        occurrence: Option<DocFieldOccurrence>,
    ) -> Option<PreparedDocField> {
        self.source_field_context(address, object, payload, occurrence, None)
    }
    pub(crate) fn original_source_field_on_page(
        &self,
        address: DocAddress,
        object: ObjectId,
        payload: &Rc<dyn std::any::Any>,
        page: Option<usize>,
    ) -> Option<PreparedDocField> {
        self.source_field_context(address, object, payload, None, page)
    }
    // One source-caption policy for native rich copy and widget accessibility.
    // The page-only compatibility query refuses actual relative ambiguity;
    // a field absent from that page retains its own first physical placement.
    fn source_field_context(
        &self,
        address: DocAddress,
        object: ObjectId,
        payload: &Rc<dyn std::any::Any>,
        occurrence: Option<DocFieldOccurrence>,
        page: Option<usize>,
    ) -> Option<PreparedDocField> {
        if matches!(address, DocAddress::Document { .. }) {
            return self.first_original_field(address, object, payload);
        }
        let found = match (occurrence, page) {
            (Some(at), _) => self.original_field_at(address, object, payload, at),
            (None, Some(page)) => self.original_field(address, object, payload, page),
            (None, None) => None,
        };
        if found.is_some() {
            return found;
        }
        match address {
            DocAddress::Cell { .. } => {
                if occurrence.is_none()
                    && page.is_some_and(|page| {
                        self.frame.occurrences.iter().any(|field| {
                            field.matches(FieldSlotKey { address, object }, payload, page)
                        })
                    })
                {
                    return None;
                }
                self.first_original_field(address, object, payload)
            }
            DocAddress::Region { .. } if occurrence.is_none() && page.is_none() => {
                self.unpaged_original_field(address, object, payload)
            }
            _ => None,
        }
    }

    /// FIRST actual occurrence of one exact original source slot within this
    /// frozen physical range. Logical body/cell source projections use this
    /// without consulting a viewport or constructing another placement index.
    /// A particular repeated Region/page view uses `original_field` instead.
    pub fn first_original_field(
        &self,
        address: DocAddress,
        object: ObjectId,
        payload: &Rc<dyn std::any::Any>,
    ) -> Option<PreparedDocField> {
        let key = FieldSlotKey { address, object };
        let found = self
            .frame
            .occurrences
            .iter()
            .filter(|field| field.key == key && Rc::ptr_eq(&field.payload, payload))
            .min_by_key(|field| field.physical_page)?;
        Some(PreparedDocField {
            glyph: Rc::clone(&found.glyph),
            reserved: found.reserved,
            destination: found.destination.filter(|d| {
                self.range
                    .as_ref()
                    .is_none_or(|range| range.contains(&d.page))
            }),
        })
    }
    /// Exact native '?' glyph for a view with no physical print context.
    /// Never returns a physical-plan field or invents a page-zero occurrence.
    pub fn unpaged_original_field(
        &self,
        address: DocAddress,
        object: ObjectId,
        payload: &Rc<dyn std::any::Any>,
    ) -> Option<PreparedDocField> {
        if self.frame.total_pages.is_some() {
            return None;
        }
        let key = FieldSlotKey { address, object };
        let found = self.frame.occurrences.iter().find(|field| {
            field.key == key && field.physical_page.is_none() && Rc::ptr_eq(&field.payload, payload)
        })?;
        Some(PreparedDocField {
            glyph: Rc::clone(&found.glyph),
            reserved: found.reserved,
            destination: found.destination.filter(|d| {
                self.range
                    .as_ref()
                    .is_none_or(|range| range.contains(&d.page))
            }),
        })
    }
    /// Read an accepted field at its exact original page, role and logical
    /// column. Repeated sources can have different relative labels on one page.
    pub fn original_field_at(
        &self,
        address: DocAddress,
        object: ObjectId,
        payload: &Rc<dyn std::any::Any>,
        occurrence: DocFieldOccurrence,
    ) -> Option<PreparedDocField> {
        let found = self.frame.occurrences.iter().find(|field| {
            field.matches_occurrence(FieldSlotKey { address, object }, payload, occurrence)
        })?;
        Some(PreparedDocField {
            glyph: Rc::clone(&found.glyph),
            reserved: found.reserved,
            destination: found.destination.filter(|d| {
                self.range
                    .as_ref()
                    .is_none_or(|range| range.contains(&d.page))
            }),
        })
    }
    /// Exact original source/object/payload and ORIGINAL physical page lookup.
    /// Source addresses use Downstream at the original placeholder UTF8 byte;
    /// selection/anchor affinity continues to belong to its own caret query.
    pub fn original_field(
        &self,
        address: DocAddress,
        object: ObjectId,
        payload: &Rc<dyn std::any::Any>,
        physical_page: usize,
    ) -> Option<PreparedDocField> {
        let found = self.frame.original_occurrence(
            FieldSlotKey { address, object },
            payload,
            physical_page,
        )?;
        Some(PreparedDocField {
            glyph: Rc::clone(&found.glyph),
            reserved: found.reserved,
            destination: found.destination.filter(|d| {
                self.range
                    .as_ref()
                    .is_none_or(|range| range.contains(&d.page))
            }),
        })
    }
}
impl crate::DocPageLayout {
    /// Freeze only the requested ORIGINAL physical page range from the same
    /// accepted preparation. None means no accepted native field context.
    /// No model/preparer/provider access is performed by this pure consumer.
    pub fn prepared_fields(&self, range: std::ops::Range<usize>) -> Option<PreparedDocFields> {
        let accepted = self.field_frame_shared()?;
        let total = accepted.total_pages()?.get();
        let start = range.start.min(total);
        let end = range.end.min(total).max(start);
        let range = start..end;
        let owner = Rc::downgrade(&accepted);
        let frame = if range == (0..total) {
            accepted
        } else {
            Rc::new(accepted.for_page_range(range.clone()))
        };
        Some(PreparedDocFields {
            frame,
            owner,
            range: Some(range),
        })
    }
}

mod preedit;
pub use preedit::{DocPreeditFieldObjects, PreparedDocFieldInputs};

mod unpaged;

impl crate::DocLayoutIndex {
    /// The existing accepted source request records whether native field
    /// sources exist, including unplaced Region sources with no '?' glyph.
    pub(crate) fn requires_field_print_preparation(&self) -> bool {
        self.field_request
            .as_ref()
            .is_some_and(|key| key.inputs.has_fields)
            || self.field_error.is_some()
    }
}

#[cfg(all(test, feature = "skia"))]
mod fingerprint_tests {
    use super::*;
    // SEAM-TEST-TAXONOMY: cell=TEXT×FrozenFieldPaintInputs; kind=regression; mechanism=an accepted native glyph's reserved slot shifts its actual output origin without changing its label or original source
    #[test]
    fn resolved_field_fingerprint_tracks_an_accepted_reservation_that_moves_native_ink() {
        let mut model = RichDocModel::new();
        let address = DocAddress::Document {
            block: model.block(0).id(),
            pos: crate::BytePos(0),
            affinity: crate::Affinity::Downstream,
        };
        model
            .insert_field_selection(
                crate::DocSelection {
                    caret: address,
                    anchor: None,
                },
                crate::DocFieldKind::PageNumber,
            )
            .unwrap();
        let base = crate::TextStyle::plain(18.0, openapp_paint::Color::rgb(0, 0, 0));
        let mut index = crate::DocLayoutIndex::new();
        let mut pages = crate::DocPageLayout::new();
        assert!(index
            .prepare_pages(&model, &base, &mut pages, model.page_setup(), None, None)
            .unwrap());
        let before = pages
            .prepared_fields(0..1)
            .expect("actual native physical fields");
        assert_eq!(before.frame.occurrences.len(), 1);
        let original = &before.frame.occurrences[0];
        assert!(
            openapp_paint::Paragraph::first_baseline(
                original.glyph.shape.as_ref().unwrap().as_ref()
            )
            .unwrap()
                > 0.0,
            "real native glyph precondition"
        );
        let field_before = PreparedDocField {
            glyph: Rc::clone(&original.glyph),
            reserved: original.reserved,
            destination: original.destination,
        };
        let mut occurrences = before.frame.occurrences.clone();
        occurrences[0].reserved.width += 8.0;
        let frame = Rc::new(
            PreparedFieldFrame::accept(
                before.frame.source_version,
                before.frame.total_pages,
                occurrences,
            )
            .expect("a wider native reservation is admitted without changing the glyph or source"),
        );
        let field_after = PreparedDocField {
            glyph: Rc::clone(&frame.occurrences[0].glyph),
            reserved: frame.occurrences[0].reserved,
            destination: frame.occurrences[0].destination,
        };
        let after = PreparedDocFields {
            owner: Rc::downgrade(&frame),
            frame,
            range: before.range.clone(),
        };
        assert_eq!(field_before.label(), field_after.label());
        assert!(Rc::ptr_eq(
            field_before.paragraph().unwrap(),
            field_after.paragraph().unwrap()
        ));
        assert!(
            (field_after.offset().unwrap().x - field_before.offset().unwrap().x - 8.0).abs()
                < 0.001,
            "the existing native field painter really moves its glyph within the accepted slot"
        );
        assert_ne!(before.resolved_text_fingerprint(),after.resolved_text_fingerprint(),
            "same source, label and glyph with different real paint origins cannot share a paint-input fingerprint");
    }
}

#[cfg(all(test, feature = "skia"))]
mod cowriter_relative;

/// One physical page's native printed value. This is a value projection of the
/// accepted preparation, including automatic padding; it invents no address.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocPrintedPage {
    /// Zero-based physical ordinal, independent of its printed label.
    pub page: usize,
    /// The same counter value/formatter used by PAGE and PAGEREF.
    pub value: DocFieldValue,
    /// Native parity padding has no fabricated source position.
    pub automatic_padding: bool,
}
impl crate::DocPageLayout {
    /// Resolve every accepted physical page through the single native counter
    /// owner. Call only with the model/index that produced this preparation.
    /// Unaccepted/failed preparation refuses. Duplicate labels remain distinct.
    pub fn printed_pages(
        &self,
        model: &RichDocModel,
        index: &super::DocLayoutIndex,
    ) -> Option<Vec<DocPrintedPage>> {
        if self.pages().is_empty() || self.preparation_error().is_some() {
            return None;
        }
        let fields = index.prepared_fields()?;
        if !fields.is_for_source(model)
            || !self
                .field_frame_identity()
                .is_some_and(|frame| std::rc::Weak::ptr_eq(&frame, &fields.owner))
        {
            return None;
        }
        let mut first_pages = Vec::<(DocAddress, Option<usize>)>::new();
        let mut first = |address| {
            if let Some((_, page)) = first_pages.iter().find(|(at, _)| *at == address) {
                return *page;
            }
            let page = actual_source_placements(model, index, self, address)
                .and_then(|places| places.into_iter().map(|p| p.occurrence.page).min());
            first_pages.push((address, page));
            page
        };
        Some(
            self.pages()
                .iter()
                .enumerate()
                .map(|(page, assignment)| DocPrintedPage {
                    page,
                    automatic_padding: assignment.is_automatic_padding(),
                    value: model.section_printed_page_value(
                        page,
                        None,
                        assignment.numbering_section(None),
                        &mut first,
                    ),
                })
                .collect(),
        )
    }
}

impl PreparedDocFields {
    /// Visit actual accepted generated-label occurrences in native physical
    /// order. Labels are read-only; source address/object and occurrence remain
    /// separate identities. No provider, layout or shaping is run by this read.
    pub fn for_each_label(
        &self,
        mut visit: impl FnMut(DocAddress, ObjectId, DocFieldOccurrence, PreparedDocField),
    ) {
        for field in &self.frame.occurrences {
            let Some(page) = field.physical_page else {
                continue;
            };
            if self
                .range
                .as_ref()
                .is_some_and(|range| !range.contains(&page))
            {
                continue;
            }
            visit(
                field.key.address,
                field.key.object,
                DocFieldOccurrence {
                    page,
                    region_role: field.region_role,
                    column: field.column,
                },
                PreparedDocField {
                    glyph: Rc::clone(&field.glyph),
                    reserved: field.reserved,
                    destination: field.destination,
                },
            );
        }
    }
}
impl crate::DocPageLayout {
    /// Project a same-paragraph original range through each actual accepted
    /// physical fragment. Returns paper-local native selection rectangles with
    /// exact occurrence provenance, including repeated cells and regions.
    pub fn source_selection_rects(
        &self,
        model: &RichDocModel,
        index: &super::DocLayoutIndex,
        selection: crate::DocSelection,
    ) -> Option<
        Vec<(
            DocFieldOccurrence,
            openapp_geo::space::Rect<openapp_geo::space::Local>,
        )>,
    > {
        use crate::doc_page_layout::CellRowProjections;
        use crate::ResolvedDocAddress;
        let fields = index.prepared_fields()?;
        if !fields.is_for_source(model)
            || !self
                .field_frame_identity()
                .is_some_and(|frame| std::rc::Weak::ptr_eq(&frame, &fields.owner))
        {
            return None;
        }
        let end = model.resolve_address(selection.caret)?;
        let start = model.resolve_address(selection.anchor?)?;
        let mut out = Vec::new();
        match (start, end) {
            (
                ResolvedDocAddress::Document { caret: a, .. },
                ResolvedDocAddress::Document { caret: b, .. },
            ) if a.block == b.block => {
                let original = index.entries().get(a.block)?;
                for (page, assignment) in self.pages().iter().enumerate() {
                    for (slice, top) in assignment
                        .placed_slices()
                        .filter(|(s, _)| s.block == original.id)
                    {
                        let entry = assignment.prepared_layout(slice).unwrap_or(original);
                        let shape = entry.shaped()?;
                        let col = assignment.slice_column_rect(slice)?;
                        if slice.line_count == 0 {
                            continue;
                        }
                        let range = a.pos.0.max(shape.line_range(slice.first_line).start)
                            ..b.pos.0.min(
                                shape
                                    .line_range(slice.first_line + slice.line_count - 1)
                                    .end,
                            );
                        if range.start >= range.end {
                            continue;
                        }
                        for rect in shape.selection_rects(range) {
                            out.push((
                                DocFieldOccurrence {
                                    page,
                                    region_role: None,
                                    column: Some(slice.column),
                                },
                                openapp_geo::space::Rect::new(
                                    col.origin.x + entry.indent + rect.origin.x,
                                    col.origin.y + top + rect.origin.y
                                        - shape.line_box(slice.first_line).0,
                                    rect.size.width,
                                    rect.size.height,
                                ),
                            ));
                        }
                    }
                }
            }
            (
                ResolvedDocAddress::Cell { caret: a, .. },
                ResolvedDocAddress::Cell { caret: b, .. },
            ) if (a.block, a.row, a.col) == (b.block, b.row, b.col) => {
                let source = model
                    .block(a.block)
                    .as_table()?
                    .cell_or_default(a.row, a.col);
                let (pa, lo) = source.resolve_flat(a.pos.0);
                let (pb, hi) = source.resolve_flat(b.pos.0);
                if pa != pb {
                    return None;
                }
                let original = index.entries().get(a.block)?;
                for (page, assignment) in self.pages().iter().enumerate() {
                    for (slice, top) in assignment
                        .placed_slices()
                        .filter(|(s, _)| s.block == original.id)
                    {
                        let entry = assignment.prepared_layout(slice).unwrap_or(original);
                        let col = assignment.slice_column_rect(slice)?;
                        for cell in CellRowProjections::fragment(entry, slice)?
                            .flat_map(|r| r.cells())
                            .filter(|c| c.addr.row == a.row && c.addr.col == a.col)
                        {
                            for p in cell.paragraphs().filter(|p| p.paragraph == pa) {
                                let range = lo.0.max(p.bytes.start)..hi.0.min(p.bytes.end);
                                if range.start >= range.end {
                                    continue;
                                }
                                for rect in p.shaped.selection_rects(range) {
                                    let Some((clip_top, clip_bottom)) = p.vertical_clip else {
                                        continue;
                                    };
                                    let rect = p.to_view(col.origin, top, entry.indent, rect, 1.0);
                                    let clip = openapp_geo::space::Rect::new(
                                        col.origin.x,
                                        col.origin.y + top + clip_top,
                                        col.size.width,
                                        clip_bottom - clip_top,
                                    );
                                    if let Some(rect) = rect.intersection(clip) {
                                        out.push((
                                            DocFieldOccurrence {
                                                page,
                                                region_role: None,
                                                column: Some(slice.column),
                                            },
                                            rect,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            (
                ResolvedDocAddress::Region {
                    region: a,
                    paragraph: pa,
                    pos: lo,
                    ..
                },
                ResolvedDocAddress::Region {
                    region: b,
                    paragraph: pb,
                    pos: hi,
                    ..
                },
            ) if a == b && pa == pb => {
                let block = model.region(a)?.paragraphs().get(pa)?.id();
                // The accepted story receipt already owns both running slots
                // and original note windows. Find must use that same placement,
                // rather than treating every original region as a header/footer.
                for (page, assignment) in self.pages().iter().enumerate() {
                    for (source, hint) in assignment.story_occurrences(page) {
                        if source != a {
                            continue;
                        }
                        let (_, slot, entries) = assignment.story_layout(hint)?;
                        for entry in entries.iter().filter(|entry| entry.id == block) {
                            let shape = entry.shaped()?;
                            let lines = assignment.story_lines(hint, block)?;
                            if lines.is_empty() {
                                continue;
                            }
                            let range = lo.0.max(shape.line_range(lines.start).start)
                                ..hi.0.min(shape.line_range(lines.end - 1).end);
                            if range.start >= range.end {
                                continue;
                            }
                            for rect in shape.selection_rects(range) {
                                out.push((
                                    DocFieldOccurrence {
                                        page,
                                        region_role: hint.running_role(),
                                        column: None,
                                    },
                                    openapp_geo::space::Rect::new(
                                        slot.origin.x + entry.indent + rect.origin.x,
                                        slot.origin.y + entry.y + rect.origin.y,
                                        rect.size.width,
                                        rect.size.height,
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
            _ => return None,
        }
        Some(out)
    }
}

impl DocPrintedPage {
    /// Construct a value projection; this does not grant live view authority.
    pub fn new(page: usize, value: DocFieldValue, automatic_padding: bool) -> Self {
        Self {
            page,
            value,
            automatic_padding,
        }
    }
}

openapp_geo::reflexive_eq!(DocPrintedPage);
