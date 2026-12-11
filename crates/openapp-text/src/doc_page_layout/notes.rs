//! Accepted original-note fragments produced by the existing physical-page carve.
use super::*;
use crate::{DocNoteId, DocNoteKind, DocNoteSource};
use openapp_geo::space::{Local, Point, Rect};
use std::rc::Rc;

/// Why original note content could not be placed without loss or ambiguity. Layout returns this error instead of clipping source lines or silently moving an unplaceable fragment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocNoteLayoutError {
    /// The semantic original reference graph is invalid or unsupported.
    Source {
        /// Original note key, never a generated page identity.
        note: DocNoteId,
        /// Typed source/provenance refusal.
        reason: crate::DocNoteError,
    },
    /// The actual reference and minimum first note line cannot share fresh paper.
    NoUsableSpace {
        /// Actual zero-based physical page being prepared.
        page: usize,
        /// Original note whose visible source must be preserved.
        note: DocNoteId,
    },
    /// Actual original native note text produced nonfinite/unavailable metrics.
    InvalidMeasurement {
        /// Original source that cannot receive a valid native fragment.
        note: DocNoteId,
    },
    /// The retained positive counter and source order exceed native u32 values.
    CounterOverflow {
        /// Original note whose automatic number cannot be represented.
        note: DocNoteId,
    },
}
impl std::fmt::Display for DocNoteLayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Source { note, reason } => write!(f, "note {}: {reason}", note.get()),
            Self::NoUsableSpace { page, note } => write!(
                f,
                "note {} and its reference cannot fit physical page {}",
                note.get(),
                page.saturating_add(1)
            ),
            Self::InvalidMeasurement { note } => write!(
                f,
                "note {} has unavailable or nonfinite native metrics",
                note.get()
            ),
            Self::CounterOverflow { note } => {
                write!(f, "note {} automatic counter overflows", note.get())
            }
        }
    }
}
impl std::error::Error for DocNoteLayoutError {}
openapp_geo::reflexive_eq!(DocNoteLayoutError);

/// One original paragraph/line window accepted on a note's physical fragment.
/// Source bytes/identities remain native; this value never owns editable text.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocNoteLineWindow {
    /// Original paragraph identity in the one rich source store.
    pub block: crate::BlockId,
    /// Index in that original note's rich paragraph sequence.
    pub paragraph: usize,
    /// First visual line of the exact native shape used by this fragment.
    pub first_line: usize,
    /// Number of actual original native lines, always positive.
    pub line_count: usize,
}
/// Immutable native note mark retained from the common accepted field frame.
/// Drawing reads the existing shaped glyph resource; it cannot resolve counters,
/// run application callbacks or shape text again.
#[derive(Clone)]
pub struct DocNoteLabel {
    pub(super) glyph: Rc<crate::doc_layout::fields::PreparedFieldGlyph>,
    pub(super) origin: Point<Local>,
}
impl DocNoteLabel {
    /// Exact automatic native mark text from the accepted reference context.
    pub fn text(&self) -> &str {
        &self.glyph.label
    }
    /// Existing immutable native paragraph resource, if a backend is available.
    pub fn paragraph(&self) -> Option<&crate::LaidOutParagraph> {
        self.glyph.shape.as_deref()
    }
    /// Native paper-local origin of that same accepted glyph resource.
    pub fn origin(&self) -> Point<Local> {
        self.origin
    }
    /// Native semantic number/format, independent of its rendered glyphs.
    pub fn value(&self) -> crate::DocFieldValue {
        self.glyph.value
    }
}
/// Original note content accepted on this physical paper. Continuations retain
/// the same scoped source and line cursors, without copied document identities.
#[derive(Clone)]
pub struct DocNoteFragment {
    pub(super) source: DocNoteSource,
    pub(super) kind: DocNoteKind,
    pub(super) rect: Rect<Local>,
    pub(super) entries: Rc<[crate::BlockLayout]>,
    pub(super) windows: Vec<DocNoteLineWindow>,
    pub(super) first: bool,
    pub(super) last: bool,
    pub(super) label: Option<DocNoteLabel>,
    pub(super) mark_slot: Rect<Local>,
    pub(super) label_baseline: f32,
    pub(super) reference: crate::doc_layout::fields::FieldSlotKey,
    pub(super) reference_payload: Rc<dyn std::any::Any>,
    pub(super) separator: Option<(Point<Local>, Point<Local>, f32)>,
}
impl DocNoteFragment {
    /// Scoped original semantic source; no placement authority is minted.
    pub fn source(&self) -> DocNoteSource {
        self.source.clone()
    }
    /// Retained footnote/endnote class.
    pub fn kind(&self) -> DocNoteKind {
        self.kind
    }
    /// Accepted paper-local text band, distinct from header/footer geometry.
    pub fn rect(&self) -> Rect<Local> {
        self.rect
    }
    /// Actual immutable original native shapes used by these line windows.
    pub fn entries(&self) -> &[crate::BlockLayout] {
        &self.entries
    }
    /// Exact original line coverage, suitable for conservation/geometry checks.
    pub fn windows(&self) -> &[DocNoteLineWindow] {
        &self.windows
    }
    /// Whether this fragment begins the original note.
    pub fn is_first(&self) -> bool {
        self.first
    }
    /// Whether this fragment completes the original note.
    pub fn is_last(&self) -> bool {
        self.last
    }
    /// The first fragment's accepted native number mark.
    pub fn label(&self) -> Option<&DocNoteLabel> {
        self.label.as_ref()
    }
    /// Native vector separator endpoints and width; no raster image is stored.
    pub fn separator(&self) -> Option<(Point<Local>, Point<Local>, f32)> {
        self.separator
    }
    pub(crate) fn contains_line(&self, block: crate::BlockId, line: usize) -> bool {
        self.windows
            .iter()
            .any(|w| w.block == block && line >= w.first_line && line < w.first_line + w.line_count)
    }
}
impl std::fmt::Debug for DocNoteFragment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocNoteFragment")
            .field("source", &self.source)
            .field("rect", &self.rect)
            .field("windows", &self.windows)
            .field("first", &self.first)
            .field("last", &self.last)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct NoteCursor {
    pub(super) paragraph: usize,
    pub(super) line: usize,
}
#[derive(Clone)]
pub(super) struct NoteWindow {
    pub(super) entries: Rc<[crate::BlockLayout]>,
    pub(super) windows: Vec<DocNoteLineWindow>,
    pub(super) height: f32,
    pub(super) next: NoteCursor,
    pub(super) complete: bool,
}
/// Fit one original note source prefix through the exact native body carve.
/// Original shapes, field metrics, paragraph spacing and keep/split policy are
/// reused. The temporary internal page record is never published as a paper.
pub(super) fn fit_note_prefix(
    entries: &[crate::BlockLayout],
    cursor: NoteCursor,
    capacity: f32,
    block_gap: f32,
    note: DocNoteId,
    page: usize,
) -> Result<NoteWindow, DocNoteLayoutError> {
    if !capacity.is_finite() || capacity <= 0.0 {
        return Err(DocNoteLayoutError::NoUsableSpace { page, note });
    }
    if cursor.paragraph >= entries.len() {
        return Err(DocNoteLayoutError::InvalidMeasurement { note });
    }
    let setup = crate::PageSetup::default();
    let geometry = super::page_regions::CarveGeometry::fragment(capacity);
    let (pages, _) = DocPageLayout::carve_with_stop(
        entries,
        &setup,
        geometry,
        block_gap,
        cursor.paragraph,
        cursor.line,
        0,
        None,
        true,
        None,
    )
    .map_err(|_| DocNoteLayoutError::InvalidMeasurement { note })?;
    let accepted = pages
        .first()
        .ok_or(DocNoteLayoutError::InvalidMeasurement { note })?;
    let mut y = 0.0;
    let mut shapes = Vec::new();
    let mut windows = Vec::new();
    let mut next = cursor;
    for slice in &accepted.slices {
        let paragraph = entries
            .iter()
            .position(|entry| entry.id == slice.block)
            .ok_or(DocNoteLayoutError::InvalidMeasurement { note })?;
        let original = &entries[paragraph];
        let native = original
            .shaped()
            .ok_or(DocNoteLayoutError::InvalidMeasurement { note })?;
        if slice.line_count == 0 || slice.first_line + slice.line_count > native.line_count() {
            return Err(DocNoteLayoutError::InvalidMeasurement { note });
        }
        y = super::finite_add(y, slice.leading);
        let mut projected = original.clone();
        projected.y = y - native.line_box(slice.first_line).0;
        if slice.first_line > 0 {
            projected.marker = None;
        }
        shapes.push(projected);
        windows.push(DocNoteLineWindow {
            block: original.id,
            paragraph,
            first_line: slice.first_line,
            line_count: slice.line_count,
        });
        y = super::finite_add(y, super::finite_add(slice.height, slice.trailing));
        let end = slice.first_line + slice.line_count;
        next = if end == native.line_count() {
            NoteCursor {
                paragraph: paragraph + 1,
                line: 0,
            }
        } else {
            NoteCursor {
                paragraph,
                line: end,
            }
        };
    }
    if next == cursor || !y.is_finite() || y <= 0.0 {
        return Err(DocNoteLayoutError::InvalidMeasurement { note });
    }
    // The shared body fitter deliberately permits an oversized line. Notes
    // cannot overlap their accepted reference/body, so report that impossible
    // physical minimum instead of clipping or discarding any original line.
    if y > capacity + 0.5 {
        return Err(DocNoteLayoutError::NoUsableSpace { page, note });
    }
    Ok(NoteWindow {
        entries: shapes.into(),
        windows,
        height: y,
        next,
        complete: next.paragraph == entries.len(),
    })
}

openapp_geo::reflexive_eq!(DocNoteLineWindow);

use crate::doc_layout::PreparedNoteSource;
use std::collections::{BTreeSet, VecDeque};
#[derive(Clone)]
struct NoteProgress {
    data: PreparedNoteSource,
    cursor: NoteCursor,
}
#[derive(Clone)]
struct AcceptedNote {
    data: PreparedNoteSource,
    window: NoteWindow,
    first: bool,
    x: f32,
}
#[derive(Clone)]
pub(super) struct NoteFlow {
    sources: Vec<PreparedNoteSource>,
    policy: crate::DocNotePolicy,
    seen: BTreeSet<DocNoteId>,
    pending: VecDeque<NoteProgress>,
    endnotes: VecDeque<(DocNoteId, NoteCursor)>,
    current: Vec<AcceptedNote>,
    terminal: Vec<DocNoteFragment>,
    height: f32,
    bottom: f32,
    page: Option<usize>,
    pub(super) end_bottom: Option<f32>,
}
impl NoteFlow {
    pub(super) fn new(regions: &crate::doc_layout::RegionPreparation) -> Self {
        Self {
            sources: regions.notes.clone(),
            policy: regions.note_policy,
            seen: BTreeSet::new(),
            pending: VecDeque::new(),
            endnotes: VecDeque::new(),
            current: Vec::new(),
            terminal: Vec::new(),
            height: 0.0,
            bottom: 0.0,
            page: None,
            end_bottom: None,
        }
    }
    pub(super) fn update_sources(&mut self, regions: &crate::doc_layout::RegionPreparation) {
        self.sources = regions.notes.clone();
        self.policy = regions.note_policy;
    }
    pub(super) fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
    pub(super) fn has_endnotes(&self) -> bool {
        !self.endnotes.is_empty()
    }
    pub(super) fn has_current(&self) -> bool {
        !self.current.is_empty() || !self.terminal.is_empty()
    }
    pub(super) fn reserved(&self) -> f32 {
        self.height
    }
    pub(super) fn bottom(&self) -> f32 {
        self.bottom
    }
    fn header(&self) -> f32 {
        self.policy.layout.body_gap
            + self.policy.layout.separator_width
            + self.policy.layout.separator_gap
    }
    fn source(&self, id: DocNoteId) -> Result<PreparedNoteSource, DocNoteLayoutError> {
        self.sources
            .iter()
            .find(|s| s.reference.source.id() == id)
            .cloned()
            .ok_or(DocNoteLayoutError::InvalidMeasurement { note: id })
    }
    fn extra(
        data: &PreparedNoteSource,
        cursor: NoteCursor,
    ) -> Result<(f32, f32), DocNoteLayoutError> {
        if cursor != NoteCursor::default() {
            return Ok((0.0, 0.0));
        }
        let note = data.reference.source.id();
        let region = data
            .region
            .as_ref()
            .map_err(|_| DocNoteLayoutError::InvalidMeasurement { note })?;
        let para = region
            .entries
            .first()
            .and_then(|entry| entry.shaped())
            .ok_or(DocNoteLayoutError::InvalidMeasurement { note })?;
        let baseline = openapp_paint::Paragraph::first_baseline(para.as_ref())
            .ok_or(DocNoteLayoutError::InvalidMeasurement { note })?;
        let (top, height) = para.line_box(0);
        Ok((
            (data.mark.ascent - (baseline - top)).max(0.0),
            (data.mark.descent - (height - (baseline - top))).max(0.0),
        ))
    }
    fn minimum(data: &PreparedNoteSource, cursor: NoteCursor) -> Result<f32, DocNoteLayoutError> {
        let note = data.reference.source.id();
        let region = data
            .region
            .as_ref()
            .map_err(|_| DocNoteLayoutError::InvalidMeasurement { note })?;
        let para = region
            .entries
            .get(cursor.paragraph)
            .and_then(|entry| entry.shaped())
            .ok_or(DocNoteLayoutError::InvalidMeasurement { note })?;
        if cursor.line >= para.line_count() {
            return Err(DocNoteLayoutError::InvalidMeasurement { note });
        }
        let (a, b) = Self::extra(data, cursor)?;
        let height = para.line_box(cursor.line).1 + a + b;
        (height.is_finite() && height > 0.0)
            .then_some(height)
            .ok_or(DocNoteLayoutError::InvalidMeasurement { note })
    }
    fn fit(
        data: &PreparedNoteSource,
        cursor: NoteCursor,
        capacity: f32,
        gap: f32,
        page: usize,
    ) -> Result<NoteWindow, DocNoteLayoutError> {
        let note = data.reference.source.id();
        let region = data
            .region
            .as_ref()
            .map_err(|_| DocNoteLayoutError::InvalidMeasurement { note })?;
        let (before, after) = Self::extra(data, cursor)?;
        let mut window = fit_note_prefix(
            &region.entries,
            cursor,
            capacity - before - after,
            gap,
            note,
            page,
        )?;
        if before > 0.0 {
            let mut entries = window.entries.to_vec();
            for entry in &mut entries {
                entry.y += before;
            }
            window.entries = entries.into();
        }
        window.height += before + after;
        Ok(window)
    }
    pub(super) fn prepare(
        &mut self,
        page: usize,
        band: Rect<Local>,
        gap: f32,
    ) -> Result<(), DocNoteLayoutError> {
        if self.page == Some(page) {
            return Ok(());
        }
        self.page = Some(page);
        self.current.clear();
        self.terminal.clear();
        self.height = 0.0;
        self.bottom = band.origin.y + band.size.height;
        self.end_bottom = None;
        while let Some(progress) = self.pending.front().cloned() {
            let header = if self.current.is_empty() {
                self.header()
            } else {
                self.policy.layout.note_gap
            };
            let available = band.size.height - self.height - header;
            if Self::minimum(&progress.data, progress.cursor)? > available + 0.5 {
                if self.current.is_empty() {
                    return Err(DocNoteLayoutError::NoUsableSpace {
                        page,
                        note: progress.data.reference.source.id(),
                    });
                }
                break;
            }
            let window = Self::fit(&progress.data, progress.cursor, available, gap, page)?;
            self.pending.pop_front();
            self.height += header + window.height;
            if !window.complete {
                self.pending.push_front(NoteProgress {
                    data: progress.data.clone(),
                    cursor: window.next,
                });
            }
            self.current.push(AcceptedNote {
                data: progress.data,
                window: window.clone(),
                first: progress.cursor == NoteCursor::default(),
                x: band.origin.x,
            });
            if !window.complete {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn ids_for_body_lines(
        &self,
        block: crate::BlockId,
        shape: &crate::LaidOutParagraph,
        first: usize,
        end: usize,
    ) -> Vec<DocNoteId> {
        self.sources
            .iter()
            .filter_map(|data| match data.reference.owner {
                crate::rich_doc::NoteReferenceOwner::Body { block: owner, byte }
                    if owner == block =>
                {
                    super::native_caret_line(shape, byte, crate::Affinity::Downstream)
                        .filter(|line| *line >= first && *line < end)
                        .map(|_| data.reference.source.id())
                }
                _ => None,
            })
            .collect()
    }
    pub(super) fn body_has_references(&self, block: crate::BlockId) -> bool {
        self.sources.iter().any(|data|matches!(data.reference.owner,crate::rich_doc::NoteReferenceOwner::Body{block:owner,..}if owner==block))
    }
    pub(super) fn try_admit(
        &self,
        ids: &[DocNoteId],
        band: Rect<Local>,
        body_bottom: f32,
        gap: f32,
        page: usize,
    ) -> Result<Option<Self>, DocNoteLayoutError> {
        let mut next = self.clone();
        next.bottom = next.bottom.min(band.origin.y + band.size.height);
        let mut added = Vec::new();
        for id in ids {
            if next.seen.insert(*id) {
                let data = next.source(*id)?;
                if data.reference.kind == DocNoteKind::Endnote {
                    next.endnotes.push_back((*id, NoteCursor::default()));
                } else {
                    added.push(data);
                }
            }
        }
        if added.is_empty() {
            return Ok(Some(next));
        }
        let first_gap = if next.current.is_empty() {
            next.header()
        } else {
            next.policy.layout.note_gap
        };
        let minimums: Vec<_> = added
            .iter()
            .map(|data| Self::minimum(data, NoteCursor::default()))
            .collect::<Result<_, _>>()?;
        let needed = minimums.iter().sum::<f32>()
            + first_gap
            + next.policy.layout.note_gap * (added.len().saturating_sub(1) as f32);
        if !needed.is_finite() || needed > next.bottom - body_bottom - next.height + 0.5 {
            return Ok(None);
        }
        for (index, data) in added.into_iter().enumerate() {
            let before = if next.current.is_empty() {
                next.header()
            } else {
                next.policy.layout.note_gap
            };
            let later = minimums[index + 1..].iter().sum::<f32>()
                + next.policy.layout.note_gap * (minimums.len() - index - 1) as f32;
            let available = next.bottom - body_bottom - next.height - before - later;
            let window = match Self::fit(&data, NoteCursor::default(), available, gap, page) {
                Ok(window) => window,
                Err(DocNoteLayoutError::NoUsableSpace { .. }) => return Ok(None),
                Err(error) => return Err(error),
            };
            next.height += before + window.height;
            if !window.complete {
                next.pending.push_back(NoteProgress {
                    data: data.clone(),
                    cursor: window.next,
                });
            }
            next.current.push(AcceptedNote {
                data,
                window,
                first: true,
                x: band.origin.x,
            });
        }
        Ok(Some(next))
    }
    fn fragment(
        &self,
        accepted: &AcceptedNote,
        y: f32,
    ) -> Result<DocNoteFragment, DocNoteLayoutError> {
        let note = accepted.data.reference.source.id();
        let region = accepted
            .data
            .region
            .as_ref()
            .map_err(|_| DocNoteLayoutError::InvalidMeasurement { note })?;
        let prefix = accepted.data.mark.width + self.policy.layout.mark_gap;
        let rect = Rect::new(accepted.x + prefix, y, region.width, accepted.window.height);
        let first = accepted
            .window
            .entries
            .first()
            .ok_or(DocNoteLayoutError::InvalidMeasurement { note })?;
        let shape = first
            .shaped()
            .ok_or(DocNoteLayoutError::InvalidMeasurement { note })?;
        let baseline = y
            + first.y
            + openapp_paint::Paragraph::first_baseline(shape.as_ref())
                .ok_or(DocNoteLayoutError::InvalidMeasurement { note })?;
        Ok(DocNoteFragment {
            source: accepted.data.reference.source.clone(),
            kind: accepted.data.reference.kind,
            rect,
            entries: accepted.window.entries.clone(),
            windows: accepted.window.windows.clone(),
            first: accepted.first,
            last: accepted.window.complete,
            label: None,
            mark_slot: Rect::new(
                accepted.x,
                y,
                accepted.data.mark.width,
                accepted.window.height,
            ),
            label_baseline: baseline,
            reference: accepted.data.reference.key,
            reference_payload: accepted.data.reference.payload.clone(),
            separator: None,
        })
    }
    pub(super) fn finish(
        &mut self,
        band: Rect<Local>,
    ) -> Result<Vec<DocNoteFragment>, DocNoteLayoutError> {
        let mut result = std::mem::take(&mut self.terminal);
        let top = self.bottom - self.height;
        let mut y = top;
        for (index, accepted) in self.current.iter().enumerate() {
            y += if index == 0 {
                self.header()
            } else {
                self.policy.layout.note_gap
            };
            let mut fragment = self.fragment(accepted, y)?;
            if index == 0 && self.policy.layout.separator_width > 0.0 {
                let level =
                    top + self.policy.layout.body_gap + self.policy.layout.separator_width / 2.0;
                fragment.separator = Some((
                    Point::new(band.origin.x, level),
                    Point::new(
                        band.origin.x + self.policy.layout.separator_length.min(band.size.width),
                        level,
                    ),
                    self.policy.layout.separator_width,
                ));
            }
            y += accepted.window.height;
            result.push(fragment);
        }
        self.current.clear();
        self.height = 0.0;
        Ok(result)
    }
}

impl NoteFlow {
    pub(super) fn document_endnotes(&self) -> bool {
        self.policy.endnote_placement == crate::DocEndnotePlacement::Document
    }
    pub(super) fn first_endnote(&self) -> DocNoteId {
        self.endnotes.front().expect("pending endnote").0
    }
    pub(super) fn append_endnote(
        &mut self,
        band: Rect<Local>,
        used: f32,
        gap: f32,
        page: usize,
    ) -> Result<bool, DocNoteLayoutError> {
        let Some(&(id, cursor)) = self.endnotes.front() else {
            return Ok(false);
        };
        let data = self.source(id)?;
        let first = self.terminal.is_empty();
        let before = if first {
            self.header()
        } else {
            self.policy.layout.note_gap
        };
        let y = used.max(band.origin.y) + before;
        let capacity = self.bottom - self.height - y;
        if Self::minimum(&data, cursor)? > capacity + 0.5 {
            return Ok(false);
        }
        let window = Self::fit(&data, cursor, capacity, gap, page)?;
        let accepted = AcceptedNote {
            data,
            window: window.clone(),
            first: cursor == NoteCursor::default(),
            x: band.origin.x,
        };
        let mut fragment = self.fragment(&accepted, y)?;
        if first && self.policy.layout.separator_width > 0.0 {
            let level =
                y - self.policy.layout.separator_gap - self.policy.layout.separator_width / 2.0;
            fragment.separator = Some((
                Point::new(band.origin.x, level),
                Point::new(
                    band.origin.x + self.policy.layout.separator_length.min(band.size.width),
                    level,
                ),
                self.policy.layout.separator_width,
            ));
        }
        self.end_bottom = Some(y + window.height);
        self.terminal.push(fragment);
        self.endnotes.pop_front();
        if !window.complete {
            self.endnotes.push_front((id, window.next));
        }
        Ok(true)
    }
}

impl NoteFlow {
    pub(super) fn ids_for_table(
        &self,
        entry: &crate::BlockLayout,
        slice: &super::BlockSlice,
    ) -> Vec<DocNoteId> {
        let Some(rows) = super::CellRowProjections::fragment(entry, slice) else {
            return Vec::new();
        };
        let cells: Vec<_> = rows.flat_map(|row| row.cells()).collect();
        self.sources
            .iter()
            .filter_map(|data| match data.reference.owner {
                crate::rich_doc::NoteReferenceOwner::Cell {
                    table,
                    row,
                    col,
                    paragraph,
                    byte,
                } if table == entry.id => cells
                    .iter()
                    .filter(|cell| cell.addr.row as usize == row && cell.addr.col as usize == col)
                    .any(|cell| {
                        cell.paragraphs()
                            .any(|p| p.paragraph == paragraph && p.owns_object_byte(byte))
                    })
                    .then_some(data.reference.source.id()),
                _ => None,
            })
            .collect()
    }
    pub(super) fn minimum_table_reserve(
        &self,
        table: crate::BlockId,
        first: usize,
        end: usize,
    ) -> Result<f32, DocNoteLayoutError> {
        let mut reserve = 0.0;
        let mut count = 0;
        for data in &self.sources {
            if data.reference.kind == DocNoteKind::Footnote
                && !self.seen.contains(&data.reference.source.id())
                && matches!(data.reference.owner,crate::rich_doc::NoteReferenceOwner::Cell{table:owner,row,..}if owner==table&&row>=first&&row<end)
            {
                reserve += Self::minimum(data, NoteCursor::default())?;
                count += 1;
            }
        }
        if count > 0 {
            reserve += if self.current.is_empty() {
                self.header()
            } else {
                self.policy.layout.note_gap
            };
            reserve += self.policy.layout.note_gap * (count - 1) as f32;
        }
        Ok(reserve)
    }
}

#[cfg(all(test, feature = "skia"))]
mod native_controls {
    use super::*;
    use crate::{
        Affinity, BytePos, DocAddress, DocLayoutIndex, DocNoteKind, DocNoteRestart, DocSelection,
        PageSetup, RegionParagraphContent, RichDocModel, RichStyle, StyledString, TextStyle,
    };
    fn body(model: &RichDocModel, byte: usize) -> DocSelection {
        DocSelection::new(DocAddress::Document {
            block: model.paragraph(0).id(),
            pos: BytePos(byte),
            affinity: Affinity::Downstream,
        })
    }
    fn content(text: &str) -> Vec<RegionParagraphContent> {
        vec![RegionParagraphContent::default()
            .with_text(StyledString::with_text(text, RichStyle::plain()))]
    }
    fn setup(columns: u32) -> PageSetup {
        PageSetup::default()
            .with_page_width(300.0)
            .with_page_height(180.0)
            .with_margin_top(16.0)
            .with_margin_bottom(16.0)
            .with_margin_left(16.0)
            .with_margin_right(16.0)
            .with_column_count(columns)
    }
    fn prepare(model: &RichDocModel, setup: PageSetup) -> (DocLayoutIndex, DocPageLayout) {
        let mut index = DocLayoutIndex::new();
        index.set_block_gap(0.0);
        let mut pages = DocPageLayout::new();
        assert!(index
            .prepare_pages(
                model,
                &TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
                &mut pages,
                setup,
                None,
                None
            )
            .unwrap());
        (index, pages)
    }
    fn conservation(index: &DocLayoutIndex, pages: &DocPageLayout) {
        for source in &index.page_regions().notes {
            let original = source.region.as_ref().unwrap();
            let expected: Vec<_> = original
                .entries
                .iter()
                .flat_map(|entry| {
                    (0..entry.shaped().unwrap().line_count()).map(move |line| (entry.id, line))
                })
                .collect();
            let fragments: Vec<_> = pages
                .pages()
                .iter()
                .flat_map(|page| page.notes())
                .filter(|note| note.source() == source.reference.source)
                .collect();
            let actual: Vec<_> = fragments
                .iter()
                .flat_map(|note| {
                    note.windows().iter().flat_map(|w| {
                        (w.first_line..w.first_line + w.line_count).map(move |line| (w.block, line))
                    })
                })
                .collect();
            assert_eq!(
                actual, expected,
                "every original native note line appears exactly once in order"
            );
            assert_eq!(fragments.iter().filter(|note| note.is_first()).count(), 1);
            assert_eq!(fragments.iter().filter(|note| note.is_last()).count(), 1);
            assert!(fragments[0].label().is_some());
        }
        for page in pages.pages() {
            let mut bottom = page.body_rect().origin.y;
            for (slice, top) in page.placed_slices() {
                let column = page.slice_column_rect(slice).unwrap();
                bottom = bottom.max(column.origin.y + top + slice.height + slice.trailing);
                assert!(
                    top + slice.height + slice.trailing <= column.size.height + 0.6,
                    "original body never overlaps reserved notes"
                );
            }
            for note in page.notes() {
                assert!(
                    note.rect().origin.y + note.rect().size.height
                        <= page.page_setup().page_height - page.page_setup().margin_bottom + 0.6
                );
                if note.kind() == DocNoteKind::Footnote {
                    assert!(bottom <= note.rect().origin.y + 0.6);
                }
            }
        }
    }
    #[test]
    fn g259_native_footnote_continuations_conserve_original_lines_and_reserve_actual_paper() {
        for columns in [1, 2] {
            let mut model = RichDocModel::new();
            model.insert_text(
                crate::DocCaret::start(),
                "before reference and following native body text",
            );
            let text = (0..45)
                .map(|i| format!("original note line {i}"))
                .collect::<Vec<_>>()
                .join("\n");
            let at = body(&model, 7);
            let (_, source) = model
                .insert_note(at, DocNoteKind::Footnote, content(&text))
                .unwrap();
            let version = model.version();
            let (index, pages) = prepare(&model, setup(columns));
            assert!(pages.pages().len() > 2 && pages.pages().len() < 100);
            conservation(&index, &pages);
            assert_eq!(model.version(), version);
            assert_eq!(
                pages
                    .pages()
                    .iter()
                    .position(|page| page.notes().iter().any(|note| note.source() == source)),
                Some(0)
            );
            let first = pages.pages()[0]
                .notes()
                .iter()
                .find(|note| note.source() == source)
                .unwrap();
            assert_eq!(first.label().unwrap().text(), "1");
        }
    }
    #[test]
    fn g259_native_endnotes_follow_body_without_minting_footer_bindings() {
        let mut model = RichDocModel::new();
        model.insert_text(crate::DocCaret::start(), "native body");
        let at = body(&model, 6);
        let (_, source) = model
            .insert_note(
                at,
                DocNoteKind::Endnote,
                content("first endnote\nsecond line"),
            )
            .unwrap();
        let (index, pages) = prepare(&model, setup(1));
        conservation(&index, &pages);
        assert_eq!(pages.pages().len(), 1);
        assert!(model.page_region_sources().is_empty());
        let note = pages.pages()[0]
            .notes()
            .iter()
            .find(|note| note.source() == source)
            .unwrap();
        assert_eq!(note.kind(), DocNoteKind::Endnote);
        assert!(note.rect().origin.y > pages.pages()[0].body_rect().origin.y);
        assert_eq!(note.label().unwrap().text(), "1");
    }
    #[test]
    fn g259_native_multiple_references_keep_all_first_lines_and_resolve_counter_intent() {
        let mut model = RichDocModel::new();
        model.insert_text(crate::DocCaret::start(), "native body one two three");
        for byte in [0, 6, 12] {
            let at = body(&model, byte);
            model
                .insert_note(at, DocNoteKind::Footnote, content("original note"))
                .unwrap();
        }
        let mut policy = model.note_policy();
        policy.footnotes.start = 7;
        policy.footnotes.restart = DocNoteRestart::Continuous;
        model.set_note_policy(policy).unwrap();
        let (index, pages) = prepare(&model, setup(1));
        conservation(&index, &pages);
        let labels: Vec<_> = pages
            .pages()
            .iter()
            .flat_map(|page| page.notes())
            .filter_map(|note| note.label().map(|label| label.text().to_owned()))
            .collect();
        assert_eq!(labels, vec!["7", "8", "9"]);
    }
    #[test]
    fn g259_native_counter_overflow_is_typed_and_retires_prior_page_receipts() {
        let mut model = RichDocModel::new();
        let at = body(&model, 0);
        model
            .insert_note(at, DocNoteKind::Footnote, content("one"))
            .unwrap();
        let at = body(&model, 0);
        model
            .insert_note(at, DocNoteKind::Footnote, content("two"))
            .unwrap();
        let (mut index, mut pages) = prepare(&model, setup(1));
        let mut policy = model.note_policy();
        policy.footnotes.start = u32::MAX;
        model.set_note_policy(policy).unwrap();
        let result = index.prepare_pages(
            &model,
            &TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
            &mut pages,
            setup(1),
            None,
            None,
        );
        assert!(matches!(
            result,
            Err(crate::DocPreparationError::Layout(
                crate::PageRegionLayoutError::Notes(DocNoteLayoutError::CounterOverflow { .. })
            ))
        ));
        assert!(pages.pages().is_empty());
    }
    #[test]
    fn g259_impossible_note_minimum_refuses_and_first_page_only_reserve_can_advance() {
        let mut model = RichDocModel::new();
        let mut large = RichStyle::plain();
        large.font_size = Some(240.0);
        let at = body(&model, 0);
        model
            .insert_note(
                at,
                DocNoteKind::Footnote,
                vec![RegionParagraphContent::default()
                    .with_text(StyledString::with_text("large", large))],
            )
            .unwrap();
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        assert!(matches!(
            index.prepare_pages(
                &model,
                &TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
                &mut pages,
                setup(1),
                None,
                None
            ),
            Err(crate::DocPreparationError::Layout(
                crate::PageRegionLayoutError::Notes(DocNoteLayoutError::NoUsableSpace { .. })
            ))
        ));
        assert!(pages.pages().is_empty());
        let mut model = RichDocModel::new();
        let header = model.create_region(content("H\nH\nH\nH\nH\nH\nH")).unwrap();
        model
            .set_page_region_override(
                crate::PageRegionVariant::First,
                crate::PageRegionRole::Header,
                crate::PageRegionOverride::Bound(
                    crate::PageRegionBinding::new(header).with_settings(
                        crate::PageRegionSettings::default()
                            .with_edge_distance(0.0)
                            .with_body_gap(0.0),
                    ),
                ),
            )
            .unwrap();
        let mut style = RichStyle::plain();
        style.font_size = Some(28.0);
        let at = body(&model, 0);
        model
            .insert_note(
                at,
                DocNoteKind::Footnote,
                vec![RegionParagraphContent::default()
                    .with_text(StyledString::with_text("note", style))],
            )
            .unwrap();
        let (index, pages) = prepare(&model, setup(1));
        conservation(&index, &pages);
        assert!(pages.pages()[0].slices.is_empty());
        assert!(pages.pages()[0].notes().is_empty());
        assert!(!pages.pages()[1].notes().is_empty());
    }

    #[test]
    fn g259_native_table_and_repeated_header_references_place_one_original_note() {
        for merged in [false, true] {
            for in_header in [false, true] {
                let mut model = RichDocModel::new();
                let table = model.push_table(4, 2);
                let row = if in_header { 0 } else { 2 };
                let text = if in_header {
                    "cell line 00\ncell line 04".to_owned()
                } else {
                    (0..22)
                        .map(|i| format!("cell line {i:02}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                assert!(model.set_table_cell(
                    0,
                    openapp_model::CellAddr::new(row, 0),
                    crate::StyledParagraphCell::with_text_and_breaks(
                        &text,
                        RichStyle::plain(),
                        crate::DocStoredParagraphBreaks::Preserve
                    )
                ));
                assert!(model.set_table_header_rows(0, 1));
                if merged {
                    assert!(model.merge_table_cells(0, openapp_model::CellRect::new(2, 0, 3, 0)));
                }
                let byte = text.find("cell line 04").unwrap();
                let at = DocSelection::new(
                    model
                        .address_of(crate::ResolvedDocAddress::Cell {
                            caret: crate::CellCaret::new(0, row, 0, BytePos(byte)),
                            affinity: Affinity::Downstream,
                        })
                        .unwrap(),
                );
                let (_, note) = model
                    .insert_note(at, DocNoteKind::Footnote, content("original cell note"))
                    .unwrap();
                let (index, pages) = prepare(&model, setup(2));
                conservation(&index, &pages);
                let first = pages
                    .pages()
                    .iter()
                    .position(|p| p.notes().iter().any(|n| n.source() == note))
                    .unwrap();
                let mut reference_pages = Vec::new();
                for (page, assignment) in pages.pages().iter().enumerate() {
                    for slice in assignment.slices.iter().filter(|s| s.block == table) {
                        let entry = assignment.prepared_layout(slice).unwrap_or_else(|| {
                            index.entries().iter().find(|e| e.id == table).unwrap()
                        });
                        for cell in super::super::CellRowProjections::fragment(entry, slice)
                            .unwrap()
                            .flat_map(|row| row.cells())
                            .filter(|cell| cell.addr.row == row && cell.addr.col == 0)
                        {
                            if cell
                                .paragraphs()
                                .any(|p| p.paragraph == 0 && p.owns_object_byte(byte))
                            {
                                reference_pages.push(page);
                            }
                        }
                    }
                }
                assert_eq!(reference_pages.first(), Some(&first));
                if in_header {
                    assert!(
                        reference_pages.len() > 1,
                        "the original header reference is actually repeated by native table views"
                    );
                }
                assert_eq!(
                    pages
                        .pages()
                        .iter()
                        .flat_map(|p| p.notes())
                        .filter(|n| n.source() == note && n.is_first())
                        .count(),
                    1,
                    "repeated original cell views never create repeated notes"
                );
            }
        }
    }
    #[test]
    fn g259_section_endnotes_and_restart_use_actual_original_boundaries() {
        let mut model = RichDocModel::new();
        model.insert_text(crate::DocCaret::start(), "first section");
        model.push_paragraph("second section", RichStyle::plain());
        for index in 0..2 {
            let at = DocAddress::Document {
                block: model.paragraph(index).id(),
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            };
            model
                .create_section(
                    at,
                    crate::DocSectionProperties::default().with_page_setup(setup(1)),
                )
                .unwrap();
            model
                .insert_note(
                    DocSelection::new(at),
                    DocNoteKind::Endnote,
                    content(if index == 0 {
                        "first original endnote"
                    } else {
                        "second original endnote"
                    }),
                )
                .unwrap();
        }
        let mut policy = model.note_policy();
        policy.endnote_placement = crate::DocEndnotePlacement::Section;
        policy.endnotes.restart = DocNoteRestart::Section;
        model.set_note_policy(policy).unwrap();
        let (index, pages) = prepare(&model, setup(1));
        conservation(&index, &pages);
        let labels: Vec<_> = pages
            .pages()
            .iter()
            .flat_map(|p| p.notes())
            .filter_map(|n| n.label().map(|label| label.text()))
            .collect();
        assert_eq!(labels, vec!["1", "1"]);
        let placements: Vec<_> = pages
            .pages()
            .iter()
            .enumerate()
            .flat_map(|(page, p)| p.notes().iter().filter(|n| n.is_first()).map(move |_| page))
            .collect();
        assert!(placements[0] < placements[1]);
        policy.endnotes.restart = DocNoteRestart::Page;
        policy.endnote_placement = crate::DocEndnotePlacement::Document;
        model.set_note_policy(policy).unwrap();
        let (index, pages) = prepare(&model, setup(1));
        conservation(&index, &pages);
        let labels: Vec<_> = pages
            .pages()
            .iter()
            .flat_map(|p| p.notes())
            .filter_map(|n| n.label().map(|label| label.text()))
            .collect();
        assert_eq!(
            labels,
            vec!["1", "1"],
            "numbers follow original reference pages, not the final endnote paper"
        );
    }

    #[test]
    fn g259_relative_native_fields_keep_body_note_and_footer_reading_domains() {
        let mut model = RichDocModel::new();
        model.insert_text(crate::DocCaret::start(), "body target");
        let target = body(&model, 0).caret;
        let body_target = model.create_bookmark("body target", target).unwrap();
        let at = body(&model, model.paragraph(0).len().0);
        let (_, note) = model
            .insert_note(at, DocNoteKind::Footnote, content("note content"))
            .unwrap();
        let options = crate::DocPageReferenceOptions::default()
            .with_display(crate::DocPageReferenceDisplay::Relative);
        let note_at = model.note_start(&note).unwrap();
        let (_, above) = model
            .insert_page_reference_with_options(DocSelection::new(note_at), body_target, options)
            .unwrap();
        let note_target = model.create_bookmark("note target", note_at).unwrap();
        let body_at = body(&model, model.paragraph(0).len().0).caret;
        let (_, below) = model
            .insert_page_reference_with_options(DocSelection::new(body_at), note_target, options)
            .unwrap();
        let footer = model.create_region(content("footer")).unwrap();
        model
            .set_page_region(
                crate::PageRegionRole::Footer,
                Some(
                    crate::PageRegionBinding::new(footer).with_settings(
                        crate::PageRegionSettings::default()
                            .with_edge_distance(4.0)
                            .with_body_gap(2.0),
                    ),
                ),
            )
            .unwrap();
        let footer_at = DocAddress::Region {
            region: footer,
            block: model.region(footer).unwrap().paragraphs()[0].id(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        let (_, footer_ref) = model
            .insert_page_reference_with_options(DocSelection::new(footer_at), note_target, options)
            .unwrap();
        let (_, pages) = prepare(&model, setup(1));
        assert_eq!(pages.pages().len(), 1);
        let fields = pages.prepared_fields(0..1).unwrap();
        for (at, object, value) in [
            (note_at, above, crate::DocRelativePageValue::Above),
            (body_at, below, crate::DocRelativePageValue::Below),
            (footer_at, footer_ref, crate::DocRelativePageValue::Above),
        ] {
            let payload = model.object_at_address(at).unwrap().1;
            assert_eq!(
                fields
                    .first_original_field(at, object, &payload)
                    .unwrap()
                    .value(),
                crate::DocFieldValue::Relative(value)
            );
        }
    }
}
