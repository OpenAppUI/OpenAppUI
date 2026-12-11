//! Mounted-only borrow of existing prepared page-region receipts.
use super::*;
use openapp_text::{
    DocAddress, DocRegion, PageRegionRole, RegionId, RegionOccurrenceHint, ResolvedDocAddress,
};

/// A short-lived borrow of this page's existing prepared shared source.
struct Occurrence<'a> {
    source: &'a DocRegion,
    hint: RegionOccurrenceHint,
    rect: Rect<Local>,
    hit_band: Rect<Local>,
    entries: &'a [openapp_text::BlockLayout],
    windows: Option<&'a [openapp_text::DocNoteLineWindow]>,
    page: Option<(&'a openapp_text::PageAssignment, PageSetup)>,
}
// The running footer's margin starts after the accepted note band, not at
// the body's footnote reservation. Read the same immutable native windows;
// this derives no second geometry owner or running-role note binding.
fn running_hit_body(page: &openapp_text::PageAssignment) -> Rect<Local> {
    let mut body = page.body_rect();
    let end = page
        .notes()
        .iter()
        .filter(|note| note.kind() == openapp_text::DocNoteKind::Footnote)
        .map(|note| note.rect().origin.y + note.rect().size.height)
        .fold(body.origin.y + body.size.height, f32::max);
    body.size.height = (end - body.origin.y).max(0.0);
    body
}
fn role_hit_band(
    setup: PageSetup,
    body: Rect<Local>,
    role: PageRegionRole,
    region: Rect<Local>,
) -> Rect<Local> {
    match role {
        PageRegionRole::Header => Rect::new(0.0, 0.0, setup.page_width, body.origin.y),
        PageRegionRole::Footer => {
            let top = (body.origin.y + body.size.height)
                .min(region.origin.y)
                .max(0.0);
            Rect::new(
                0.0,
                top,
                setup.page_width,
                (setup.page_height - top).max(0.0),
            )
        }
    }
}
// Pure projection through the existing outer byte map and native line walk.
// It does not shape, paginate or retain another current-story owner.
pub(super) fn note_current_lines(
    original: &BlockLayout,
    lines: std::ops::Range<usize>,
    prepared: &super::preedit_cache::PreparedPreeditParagraph,
) -> Option<std::ops::Range<usize>> {
    let shape = original.shaped()?;
    if lines.is_empty() || lines.end > shape.line_count() {
        return None;
    }
    let first = shape.line_range(lines.start).start;
    let end = shape.line_range(lines.end - 1).end;
    let marked = prepared.byte_map.marked_range();
    let replacement = prepared.byte_map.original_range();
    let owns_marked = first <= replacement.start && end >= replacement.end;
    let mut first = prepared
        .byte_map
        .current_byte(first)
        .unwrap_or(marked.start);
    let mut end = prepared.byte_map.current_byte(end).unwrap_or(marked.end);
    if owns_marked {
        first = first.min(marked.start);
        end = end.max(marked.end);
    }
    let a = openapp_text::doc_page_layout::native_caret_line(
        &prepared.shaped,
        first,
        openapp_text::Affinity::Downstream,
    )?;
    // A hard line break normalizes caret affinity downstream. Window ends
    // instead own their actual half-open native source bytes; using an end
    // caret here would incorrectly include the following physical page's line.
    let terminal_empty =
        shape.line_range(lines.end - 1).is_empty() && lines.end == shape.line_count();
    let b = if terminal_empty || end == first {
        openapp_text::doc_page_layout::native_caret_line(
            &prepared.shaped,
            end,
            openapp_text::Affinity::Downstream,
        )?
    } else {
        (0..prepared.shaped.line_count()).rev().find(|&line| {
            let bytes = prepared.shaped.line_range(line);
            bytes.start < end && bytes.end > first
        })?
    };
    (a <= b).then_some(a..b + 1)
}
pub(super) fn project_note_current_entries(
    entries: &[BlockLayout],
    note: &openapp_text::DocNoteFragment,
    prepared: &super::preedit_cache::PreparedPreeditParagraph,
) -> Option<Vec<BlockLayout>> {
    let super::preedit_cache::PreparedPreeditScope::Region(scope) = &prepared.scope else {
        return None;
    };
    let mut projected = scope.project_entries(entries, &prepared.shaped, &prepared.objects)?;
    if let Some(original) = entries.iter().find(|entry| entry.id == scope.paragraph) {
        let window = note.windows().iter().find(|w| w.block == original.id)?;
        let old = window.first_line..window.first_line + window.line_count;
        let current = note_current_lines(original, old.clone(), prepared)?;
        let delta =
            original.shaped()?.line_box(old.start).0 - prepared.shaped.line_box(current.start).0;
        projected
            .iter_mut()
            .find(|entry| entry.id == original.id)?
            .y += delta;
    }
    Some(projected)
}
impl<'a> Occurrence<'a> {
    fn new(
        model: &'a RichDocModel,
        pages: &'a DocPageLayout,
        source: RegionId,
        hint: RegionOccurrenceHint,
    ) -> Option<Self> {
        if pages.preparation_error().is_some() {
            return None;
        }
        let assignment = pages.pages().get(hint.page)?;
        let windows = if let Some((id, fragment)) = hint.note_fragment() {
            let note = assignment.notes().get(fragment)?;
            if note.source().id() != id || !model.owns_note_source(&note.source()) {
                return None;
            }
            Some(note.windows())
        } else {
            None
        };
        let (placed, rect, entries) = assignment.story_layout(hint)?;
        if placed != source {
            return None;
        }
        let source = model.region(source)?;
        if !entries.iter().all(|e| {
            source
                .paragraphs()
                .iter()
                .any(|p| e.id == p.id() && e.para_version == p.version())
                && matches!(e.kind, openapp_text::BlockLayoutKind::Paragraph(_))
        }) {
            return None;
        }
        let assignment = pages.pages().get(hint.page)?;
        let body = running_hit_body(assignment);
        let setup = assignment.page_setup().clone();
        // The real page-owned role extends across its paper margin band. This
        // includes an empty header and signed hanging text without inventing a
        // second carve or letting a click in BODY select a regional source.
        let hit_band = hint.running_role().map_or(
            Rect::new(0.0, rect.origin.y, setup.page_width, rect.size.height),
            |role| role_hit_band(setup.clone(), body, role, rect),
        );
        Some(Self {
            source,
            hint,
            rect,
            hit_band,
            entries,
            windows,
            page: Some((assignment, setup)),
        })
    }
    fn nearest(
        model: &'a RichDocModel,
        pages: &'a DocPageLayout,
        source: RegionId,
        hint: Option<RegionOccurrenceHint>,
    ) -> Option<Self> {
        if let Some(at) = hint {
            if let Some(current) = Self::new(model, pages, source, at) {
                return Some(current);
            }
        }
        let preferred = hint.unwrap_or(RegionOccurrenceHint::new(0, PageRegionRole::Header));
        // Prefer the same role on the closest surviving physical page. An
        // equally near earlier page wins; only then consider another role.
        pages
            .pages()
            .iter()
            .enumerate()
            .flat_map(|(page, assignment)| assignment.story_occurrences(page))
            .filter(|(id, _)| *id == source)
            .filter_map(|(_, at)| Self::new(model, pages, source, at))
            .min_by_key(|at| {
                (
                    at.hint.running_role() != preferred.running_role(),
                    at.hint.page.abs_diff(preferred.page),
                    at.hint.page,
                )
            })
    }
    fn at_address(
        model: &'a RichDocModel,
        pages: &'a DocPageLayout,
        address: DocAddress,
        hint: Option<RegionOccurrenceHint>,
    ) -> Option<Self> {
        let DocAddress::Region { region, .. } = address else {
            return None;
        };
        if let Some(hint) = hint
            && let Some(at) = Self::new(model, pages, region, hint)
            && at.caret(address, model, None).is_some()
        {
            return Some(at);
        }
        pages
            .pages()
            .iter()
            .enumerate()
            .flat_map(|(page, assignment)| assignment.story_occurrences(page))
            .filter(|(source, _)| *source == region)
            .filter_map(|(_, hint)| Self::new(model, pages, region, hint))
            .filter(|at| at.caret(address, model, None).is_some())
            .min_by_key(|at| {
                (
                    at.hint.page.abs_diff(hint.map_or(0, |hint| hint.page)),
                    at.hint.page,
                )
            })
    }
    fn lines(&self, entry: &BlockLayout) -> Option<std::ops::Range<usize>> {
        if let Some(windows) = self.windows {
            let window = windows.iter().find(|window| window.block == entry.id)?;
            return Some(window.first_line..window.first_line + window.line_count);
        }
        self.page.as_ref().map_or_else(
            || Some(0..entry.shaped()?.line_count()),
            |(page, _)| page.story_lines(self.hint, entry.id),
        )
    }
    fn hit(
        &self,
        model: &RichDocModel,
        point: Point<Local>,
        prepared: Option<&super::preedit_cache::PreparedPreeditParagraph>,
    ) -> Option<DocAddress> {
        if point.x < self.hit_band.origin.x
            || point.y < self.hit_band.origin.y
            || point.x >= self.hit_band.origin.x + self.hit_band.size.width
            || point.y >= self.hit_band.origin.y + self.hit_band.size.height
        {
            return None;
        }
        self.text_hit(model, point, prepared)
    }
    fn text_hit(
        &self,
        model: &RichDocModel,
        point: Point<Local>,
        prepared: Option<&super::preedit_cache::PreparedPreeditParagraph>,
    ) -> Option<DocAddress> {
        if !point.x.is_finite() || !point.y.is_finite() {
            return None;
        }
        let y = point.y - self.rect.origin.y;
        let (_index, entry) = self.entries.iter().enumerate().min_by(|(_, a), (_, b)| {
            let distance = |e: &openapp_text::BlockLayout| {
                if y < e.y {
                    e.y - y
                } else if y > e.y + e.height {
                    y - e.y - e.height
                } else {
                    0.0
                }
            };
            distance(a).total_cmp(&distance(b))
        })?;
        let openapp_text::BlockLayoutKind::Paragraph(shaped) = &entry.kind else {
            return None;
        };
        let lines = self.lines(entry)?;
        let top = shaped.line_box(lines.start).0;
        let (last, height) = shaped.line_box(lines.end - 1);
        let (byte, affinity) = openapp_text::hit_test_paragraph_placed(
            shaped,
            Point::new(
                point.x - self.rect.origin.x - entry.indent,
                (y - entry.y).clamp(top, last + height - f32::EPSILON),
            ),
        );
        let byte = if let Some(prepared) = prepared {
            let super::preedit_cache::PreparedPreeditScope::Region(scope) = &prepared.scope else {
                return None;
            };
            if scope.paragraph == entry.id {
                prepared.byte_map.original_byte(byte)
            } else {
                byte
            }
        } else {
            byte
        };
        model.address_of(ResolvedDocAddress::Region {
            region: self.source.id(),
            paragraph: self
                .source
                .paragraphs()
                .iter()
                .position(|p| p.id() == entry.id)?,
            pos: BytePos(byte),
            affinity,
        })
    }
    fn caret(
        &self,
        address: DocAddress,
        model: &RichDocModel,
        preview: Option<(&LaidOutParagraph, usize)>,
    ) -> Option<Rect<Local>> {
        let resolved @ ResolvedDocAddress::Region {
            region,
            paragraph,
            pos,
            affinity,
        } = model.resolve_address(address)?
        else {
            return None;
        };
        if region != self.source.id() || model.address_of(resolved) != Some(address) {
            return None;
        }
        let block = self.source.paragraphs().get(paragraph)?.id();
        let entry = self.entries.iter().find(|entry| entry.id == block)?;
        let openapp_text::BlockLayoutKind::Paragraph(committed) = &entry.kind else {
            return None;
        };
        let (shaped, pos, affinity) =
            preview.map_or((committed.as_ref(), pos, affinity), |(shape, byte)| {
                (
                    shape,
                    BytePos(byte.min(shape.text_byte_len())),
                    openapp_text::Affinity::Downstream,
                )
            });
        if preview.is_none()
            && let Some((page, _)) = &self.page
        {
            let lines = page.story_lines(self.hint, entry.id)?;
            openapp_text::doc_page_layout::native_caret_line_in_window(
                shaped,
                lines.start,
                lines.len(),
                pos.0,
                affinity,
            )?;
        }
        let rect = shaped.caret_rect_at(pos, affinity);
        let (top, height) = shaped
            .line_box_for_byte_at(pos, affinity)
            .unwrap_or((rect.origin.y, rect.size.height));
        Some(Rect::new(
            self.rect.origin.x + entry.indent + rect.origin.x,
            self.rect.origin.y + entry.y + top,
            rect.size.width,
            height,
        ))
    }
    fn selection(
        &self,
        model: &RichDocModel,
        selection: openapp_text::DocSelection,
        prepared: Option<&super::preedit_cache::PreparedPreeditParagraph>,
    ) -> Option<Vec<Rect<Local>>> {
        let endpoint = |address| {
            let resolved @ ResolvedDocAddress::Region {
                region,
                paragraph,
                pos,
                ..
            } = model.resolve_address(address)?
            else {
                return None;
            };
            (region == self.source.id() && model.address_of(resolved) == Some(address))
                .then_some((paragraph, pos.0))
        };
        let a = endpoint(selection.caret)?;
        let b = endpoint(selection.anchor.unwrap_or(selection.caret))?;
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        let mut rectangles = Vec::new();
        for paragraph in start.0..=end.0 {
            let block = self.source.paragraphs().get(paragraph)?.id();
            let entry = self.entries.iter().find(|entry| entry.id == block)?;
            let BlockLayoutKind::Paragraph(shape) = &entry.kind else {
                return None;
            };
            let lo = if paragraph == start.0 { start.1 } else { 0 };
            let hi = if paragraph == end.0 {
                end.1
            } else {
                self.source
                    .paragraphs()
                    .get(paragraph)?
                    .text()
                    .as_str()
                    .len()
            };
            let (lo, hi) = if let Some(prepared) = prepared {
                let super::preedit_cache::PreparedPreeditScope::Region(scope) = &prepared.scope
                else {
                    return None;
                };
                if scope.paragraph == entry.id {
                    (
                        prepared.byte_map.current_byte(lo)?,
                        prepared.byte_map.current_byte(hi)?,
                    )
                } else {
                    (lo, hi)
                }
            } else {
                (lo, hi)
            };
            let lines = self.lines(entry)?;
            let top = shape.line_box(lines.start).0;
            let (last, height) = shape.line_box(lines.end - 1);
            let (left, width) = self
                .page
                .as_ref()
                .map_or((self.rect.origin.x, self.rect.size.width), |(_, setup)| {
                    (0.0, setup.page_width)
                });
            let band = Rect::new(
                left,
                self.rect.origin.y + entry.y + top,
                width,
                last + height - top,
            );
            rectangles.extend(
                shape
                    .selection_rects(lo..hi)
                    .into_iter()
                    .filter_map(|rect| {
                        Rect::new(
                            self.rect.origin.x + entry.indent + rect.origin.x,
                            self.rect.origin.y + entry.y + rect.origin.y,
                            rect.size.width,
                            rect.size.height,
                        )
                        .intersection(band)
                    }),
            );
        }
        Some(rectangles)
    }
    fn run_geometry(
        &self,
        paragraph: usize,
        range: (usize, usize),
        text: &str,
        boundaries: &[usize],
        rtl: bool,
        preview: Option<&LaidOutParagraph>,
    ) -> crate::text_ax::RunGeometry {
        let Some(entry) = self
            .source
            .paragraphs()
            .get(paragraph)
            .and_then(|p| self.entries.iter().find(|entry| entry.id == p.id()))
        else {
            return crate::text_ax::RunGeometry::NONE;
        };
        let BlockLayoutKind::Paragraph(shape) = &entry.kind else {
            return crate::text_ax::RunGeometry::NONE;
        };
        let shape = preview.unwrap_or(shape.as_ref());
        if let Some(lines) = self.lines(entry) {
            if lines.is_empty() || lines.end > shape.line_count() {
                return crate::text_ax::RunGeometry::NONE;
            }
            let start = shape.line_range(lines.start).start;
            let end = shape.line_range(lines.end - 1).end;
            if range.0 < start || range.1 > end {
                return crate::text_ax::RunGeometry::NONE;
            }
        } else {
            return crate::text_ax::RunGeometry::NONE;
        }
        crate::text_ax::run_geometry_clipped(
            shape,
            range,
            text,
            boundaries,
            rtl,
            self.rect.origin.x + entry.indent,
            self.rect.origin.y + entry.y,
        )
    }
}

/// Borrow of one accepted current read plus ephemeral entry projection only.
/// It stores no model/cache/native owner; other physical copies remain original.
struct CurrentOccurrence<'a> {
    original: Occurrence<'a>,
    projected: Option<Vec<BlockLayout>>,
    windows: Option<Vec<openapp_text::DocNoteLineWindow>>,
    rect: Rect<Local>,
    hit_band: Rect<Local>,
    prepared: Option<&'a super::preedit_cache::PreparedPreeditParagraph>,
}
impl<'a> CurrentOccurrence<'a> {
    fn new(
        original: Occurrence<'a>,
        read: &'a super::preedit_cache::PreeditPublication,
    ) -> Option<Self> {
        if matches!(read, super::preedit_cache::PreeditPublication::Unavailable) {
            return None;
        }
        let prepared = match read {
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                match &prepared.scope {
                    super::preedit_cache::PreparedPreeditScope::Region(scope)
                        if scope.source == original.source.id()
                            && scope.occurrence == original.hint =>
                    {
                        Some(prepared.as_ref())
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        Self::from_prepared(original, prepared)
    }
    fn from_prepared(
        original: Occurrence<'a>,
        prepared: Option<&'a super::preedit_cache::PreparedPreeditParagraph>,
    ) -> Option<Self> {
        let mut rect = original.rect;
        let mut hit_band = original.hit_band;
        let projected = if let Some(prepared) = prepared {
            let super::preedit_cache::PreparedPreeditScope::Region(scope) = &prepared.scope else {
                return None;
            };
            if scope.source != original.source.id() || scope.occurrence != original.hint {
                return None;
            }
            let (page, setup) = original.page.clone()?;
            let input = scope.geometry_input_for_page(page, &prepared.shaped)?;
            let projected = input.project(page, setup.clone())?;
            rect = projected.story_layout(original.hint)?.1;
            hit_band = original.hint.running_role().map_or(
                Rect::new(0.0, rect.origin.y, setup.page_width, rect.size.height),
                |role| role_hit_band(setup, running_hit_body(&projected), role, rect),
            );
            Some(
                if let Some((id, fragment)) = original.hint.note_fragment() {
                    let note = page.notes().get(fragment)?;
                    if note.source().id() != id {
                        return None;
                    }
                    project_note_current_entries(original.entries, note, prepared)?
                } else {
                    scope.project_entries(original.entries, &prepared.shaped, &prepared.objects)?
                },
            )
        } else {
            None
        };
        let mut windows = original.windows.map(|windows| windows.to_vec());
        if let Some(prepared) = prepared
            && let Some(windows) = &mut windows
            && let super::preedit_cache::PreparedPreeditScope::Region(scope) = &prepared.scope
        {
            if let Some(window) = windows
                .iter_mut()
                .find(|window| window.block == scope.paragraph)
            {
                let original_entry = original
                    .entries
                    .iter()
                    .find(|entry| entry.id == window.block)?;
                let lines = note_current_lines(
                    original_entry,
                    window.first_line..window.first_line + window.line_count,
                    prepared,
                )?;
                window.first_line = lines.start;
                window.line_count = lines.len();
            }
        }
        Some(Self {
            original,
            projected,
            windows,
            rect,
            hit_band,
            prepared,
        })
    }
    fn occurrence(&self) -> Occurrence<'_> {
        Occurrence {
            source: self.original.source,
            hint: self.original.hint,
            rect: self.rect,
            hit_band: self.hit_band,
            entries: self.projected.as_deref().unwrap_or(self.original.entries),
            windows: self.windows.as_deref(),
            page: self.original.page.clone(),
        }
    }
}

/// The existing native IME adapter reads this exact prepared source receipt
/// without preparing or borrowing any second layout owner. Logical AT selection
/// remains available when this view prerequisite is absent.
pub(super) fn supports_region_composition(
    model: &RichDocModel,
    pages: &DocPageLayout,
    selection: openapp_text::DocSelection,
    hint: Option<RegionOccurrenceHint>,
) -> bool {
    let DocAddress::Region { .. } = selection.caret else {
        return false;
    };
    Occurrence::at_address(model, pages, selection.caret, hint)
        .is_some_and(|occurrence| occurrence.caret(selection.caret, model, None).is_some())
}

impl DocQueryCore<'_> {
    /// Both widget and handle call the SAME preparation and native geometry.
    pub(super) fn region_caret_geometry(
        &self,
        bounds: Rect<Committed>,
        address: DocAddress,
        hint: Option<RegionOccurrenceHint>,
        preview: Option<(&LaidOutParagraph, usize)>,
    ) -> Option<(Rect<Committed>, RegionOccurrenceHint)> {
        if !self.presentation.get().is_paged() {
            return None;
        }
        // Ordinary callers settle composition before this preparing door.
        // Current consumers use region_caret_geometry_prepared below.
        if preview.is_some() {
            return None;
        }
        self.sync_layout(bounds.size.width);
        let geometry = self.build_paged_geometry(bounds, self.presentation.get().page_gap());
        self.region_caret_geometry_prepared(address, hint, None, &geometry)
    }
    /// Pure native projection of the existing accepted receipt. No provider
    /// metadata, sync, reshape, pagination or geometry-cache repair is allowed.
    pub(super) fn region_caret_geometry_prepared(
        &self,
        address: DocAddress,
        hint: Option<RegionOccurrenceHint>,
        prepared: Option<(&super::preedit_cache::PreparedPreeditParagraph, usize)>,
        geometry: &PagedGeometry,
    ) -> Option<(Rect<Committed>, RegionOccurrenceHint)> {
        let model = self.model.borrow_untracked();
        let pages = self.page_layout.borrow();
        let DocAddress::Region { .. } = address else {
            return None;
        };
        let original = Occurrence::at_address(&model, &pages, address, hint)?;
        let current =
            CurrentOccurrence::from_prepared(original, prepared.map(|(prepared, _)| prepared))?;
        let occurrence = current.occurrence();
        let rect = occurrence.caret(
            address,
            &model,
            prepared.map(|(prepared, caret)| (prepared.shaped.as_ref(), caret)),
        )?;
        Some((
            geometry.native_page_rect_to_view(occurrence.hint.page, rect)?,
            occurrence.hint,
        ))
    }
    /// Actual current paper for paint/follow admission only. A valid native
    /// caret keeps its full geometry for the existing CaretView/runtime lift.
    pub(super) fn region_paper_geometry(
        &self,
        hint: RegionOccurrenceHint,
        geometry: &PagedGeometry,
    ) -> Option<Rect<Committed>> {
        if !self.presentation.get().is_paged() {
            return None;
        }
        geometry.paper_rect(hint.page)
    }
    // The same explicit context is supplied by common pointer/query owners.
    // Only the committed branch may use the existing preparing geometry door.
    fn with_region_geometry<T>(
        &self,
        bounds: Rect<Committed>,
        read: &super::preedit_cache::PreeditPublication,
        accepted: Option<&PagedGeometry>,
        query: impl FnOnce(&PagedGeometry) -> Option<T>,
    ) -> Option<T> {
        match read {
            super::preedit_cache::PreeditPublication::Committed => {
                if let Some(geometry) = accepted {
                    return query(geometry);
                }
                self.sync_layout(bounds.size.width);
                let geometry =
                    self.build_paged_geometry(bounds, self.presentation.get().page_gap());
                query(&geometry)
            }
            super::preedit_cache::PreeditPublication::Accepted { .. } => query(accepted?),
            super::preedit_cache::PreeditPublication::Unavailable => None,
        }
    }
    pub(super) fn region_hit(
        &self,
        bounds: Rect<Committed>,
        point: Point<Committed>,
        read: &super::preedit_cache::PreeditPublication,
        accepted: Option<&PagedGeometry>,
    ) -> Option<(DocAddress, RegionOccurrenceHint)> {
        if !point.x.is_finite() || !point.y.is_finite() || !self.presentation.get().is_paged() {
            return None;
        }
        self.with_region_geometry(bounds, read, accepted, |geometry| {
            let model = self.model.borrow_untracked();
            let pages = self.page_layout.borrow();
            if pages.preparation_error().is_some() {
                return None;
            }
            for (page, assignment) in pages.pages().iter().enumerate() {
                for (source, hint) in assignment.story_occurrences(page) {
                    let current = CurrentOccurrence::new(
                        Occurrence::new(&model, &pages, source, hint)?,
                        read,
                    )?;
                    let occurrence = current.occurrence();
                    let view = geometry.pages.get(page)?;
                    let native = Point::new(
                        (point.x - view.card_left) / geometry.zoom,
                        (point.y - geometry.card_top_window(page)) / geometry.zoom,
                    );
                    if let Some(address) = occurrence.hit(&model, native, current.prepared) {
                        return Some((address, hint));
                    }
                }
            }
            None
        })
    }
    /// Original object source attribution from the SAME projected native slot,
    /// clip, original ordinal/ID and accepted source-byte map as text/paint/AX.
    pub(super) fn region_object_at(
        &self,
        bounds: Rect<Committed>,
        point: Point<Committed>,
        read: &super::preedit_cache::PreeditPublication,
        accepted: Option<&PagedGeometry>,
    ) -> Option<(editing::ObjectHit, RegionOccurrenceHint)> {
        if !bounds.contains(point) || !self.presentation.get().is_paged() {
            return None;
        }
        self.with_region_geometry(bounds, read, accepted, |geometry| {
            let (page, _) = geometry.page_at_window(point)?;
            let model = self.model.borrow_untracked();
            let pages = self.page_layout.borrow();
            let setup = pages.pages().get(page)?.page_setup();
            let paper = geometry.native_page_rect_to_view(
                page,
                Rect::new(0.0, 0.0, setup.page_width, setup.page_height),
            )?;
            for (source, hint) in pages
                .pages()
                .get(page)?
                .story_occurrences(page)
                .into_iter()
                .rev()
            {
                let current =
                    CurrentOccurrence::new(Occurrence::new(&model, &pages, source, hint)?, read)?;
                let occurrence = current.occurrence();
                for entry in occurrence.entries.iter().rev() {
                    let BlockLayoutKind::Paragraph(shape) = &entry.kind else {
                        continue;
                    };
                    let paragraph = occurrence
                        .source
                        .paragraphs()
                        .iter()
                        .position(|p| p.id() == entry.id)?;
                    let original = occurrence.source.paragraphs().get(paragraph)?;
                    let band = Rect::new(
                        occurrence.rect.origin.x,
                        occurrence.rect.origin.y + entry.y,
                        occurrence.rect.size.width,
                        entry.height,
                    );
                    let native_bounds = super::content::paragraph_clip_bounds(
                        entry,
                        shape,
                        original.effective_props().indents,
                    );
                    let clip = super::content::paragraph_region_clip(
                        band,
                        setup.clone(),
                        original.effective_props().indents,
                        1.0,
                        native_bounds,
                    );
                    let Some(clip) = geometry
                        .native_page_rect_to_view(page, clip)
                        .and_then(|clip| clip.intersection(paper))
                        .and_then(|clip| clip.intersection(bounds))
                    else {
                        continue;
                    };
                    let origin = geometry
                        .native_page_rect_to_view(
                            page,
                            Rect::new(band.origin.x + entry.indent, band.origin.y, 0.0, 0.0),
                        )?
                        .origin;
                    let placement = query::ReservedPlacement {
                        origin,
                        zoom: geometry.zoom,
                        clip,
                    };
                    let Some((ordinal, rect)) = placement.hit(
                        &shape.authored_placeholder_rects(),
                        Point::new(0.0, 0.0),
                        point,
                    ) else {
                        continue;
                    };
                    let id = *entry.object_ids.get(ordinal)?;
                    let (model_id, byte, _) =
                        if current
                            .prepared
                            .is_some_and(|prepared| match &prepared.scope {
                                super::preedit_cache::PreparedPreeditScope::Region(scope) => {
                                    scope.paragraph == entry.id
                                }
                                _ => false,
                            })
                        {
                            original
                                .text()
                                .objects()
                                .find(|(source, _, _)| *source == id)?
                        } else {
                            original.text().objects().nth(ordinal)?
                        };
                    if id != model_id {
                        return None;
                    }
                    if let Some((page, _)) = &occurrence.page {
                        let lines = page.story_lines(hint, entry.id)?;
                        if openapp_text::doc_page_layout::native_caret_line_in_window(
                            shape,
                            lines.start,
                            lines.len(),
                            byte.0,
                            openapp_text::Affinity::Downstream,
                        )
                        .is_none()
                        {
                            continue;
                        }
                    }
                    // Native rectangles use the original object ordinal. For
                    // the active paragraph its native byte is admitted ONLY
                    // through the same outer splice map; model address stays original.
                    if let Some(prepared) = current.prepared {
                        if let super::preedit_cache::PreparedPreeditScope::Region(scope) =
                            &prepared.scope
                        {
                            if scope.paragraph == entry.id {
                                prepared.byte_map.current_byte(byte.0)?;
                            }
                        }
                    }
                    let address = model.address_of(ResolvedDocAddress::Region {
                        region: source,
                        paragraph,
                        pos: byte,
                        affinity: openapp_text::Affinity::Downstream,
                    })?;
                    return Some((
                        editing::ObjectHit {
                            block: None,
                            address,
                            id,
                            rect,
                        },
                        hint,
                    ));
                }
            }
            None
        })
    }
    pub(super) fn region_drag_hit(
        &self,
        bounds: Rect<Committed>,
        source: RegionId,
        hint: RegionOccurrenceHint,
        point: Point<Committed>,
        read: &super::preedit_cache::PreeditPublication,
        accepted: Option<&PagedGeometry>,
    ) -> Option<DocAddress> {
        if !point.x.is_finite() || !point.y.is_finite() || !self.presentation.get().is_paged() {
            return None;
        }
        self.with_region_geometry(bounds, read, accepted, |geometry| {
            let model = self.model.borrow_untracked();
            let pages = self.page_layout.borrow();
            let hint = if hint.note_fragment().is_some() {
                let requested = geometry
                    .page_at_window(point)
                    .map_or(hint.page, |(page, _)| page);
                pages
                    .pages()
                    .iter()
                    .enumerate()
                    .flat_map(|(page, assignment)| assignment.story_occurrences(page))
                    .filter(|(id, hint)| *id == source && hint.note_fragment().is_some())
                    .map(|(_, hint)| hint)
                    .min_by_key(|hint| (hint.page.abs_diff(requested), hint.page))?
            } else {
                hint
            };
            let current =
                CurrentOccurrence::new(Occurrence::new(&model, &pages, source, hint)?, read)?;
            let occurrence = current.occurrence();
            let page = geometry.pages.get(hint.page)?;
            occurrence.text_hit(
                &model,
                Point::new(
                    (point.x - page.card_left) / geometry.zoom,
                    (point.y - geometry.card_top_window(hint.page)) / geometry.zoom,
                ),
                current.prepared,
            )
        })
    }
    pub(super) fn region_selection_geometry(
        &self,
        bounds: Rect<Committed>,
        selection: openapp_text::DocSelection,
        hint: Option<RegionOccurrenceHint>,
        read: &super::preedit_cache::PreeditPublication,
        accepted: Option<&PagedGeometry>,
    ) -> Option<(Vec<Rect<Committed>>, RegionOccurrenceHint)> {
        if !self.presentation.get().is_paged() {
            return None;
        }
        self.with_region_geometry(bounds, read, accepted, |geometry| {
            let model = self.model.borrow_untracked();
            let pages = self.page_layout.borrow();
            let DocAddress::Region { region, .. } = selection.caret else {
                return None;
            };
            let active = Occurrence::at_address(&model, &pages, selection.caret, hint)?;
            let hint = active.hint;
            let occurrences = if hint.note_fragment().is_some() {
                pages
                    .pages()
                    .iter()
                    .enumerate()
                    .flat_map(|(page, assignment)| assignment.story_occurrences(page))
                    .filter(|(source, hint)| *source == region && hint.note_fragment().is_some())
                    .map(|(_, hint)| hint)
                    .collect()
            } else {
                vec![hint]
            };
            let mut rectangles = Vec::new();
            for at in occurrences {
                let current =
                    CurrentOccurrence::new(Occurrence::new(&model, &pages, region, at)?, read)?;
                let occurrence = current.occurrence();
                rectangles.extend(
                    occurrence
                        .selection(&model, selection, current.prepared)?
                        .into_iter()
                        .map(|rect| geometry.native_page_rect_to_view(at.page, rect))
                        .collect::<Option<Vec<_>>>()?,
                );
            }
            Some((rectangles, hint))
        })
    }
    /// Capture source/native inputs without application metadata callbacks.
    pub(super) fn capture_region_ax_projection(
        &self,
        request: RegionAxRequest,
        publication: &super::preedit_cache::PreeditPublication,
        accepted: Option<Rc<PagedGeometry>>,
    ) -> Option<RegionAxProjection> {
        if !self.presentation.get().is_paged() {
            return None;
        }
        let RegionAxRequest {
            bounds,
            source,
            hint,
            selected,
            preedit,
        } = request;
        let geometry = match publication {
            super::preedit_cache::PreeditPublication::Committed => match accepted {
                Some(geometry) => Some(geometry),
                None => bounds.map(|bounds| {
                    self.build_paged_geometry(bounds, self.presentation.get().page_gap())
                }),
            },
            super::preedit_cache::PreeditPublication::Accepted { .. } => accepted,
            super::preedit_cache::PreeditPublication::Unavailable => None,
        };
        let fields = match publication {
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                prepared.resources.fields.clone()
            }
            super::preedit_cache::PreeditPublication::Committed => {
                self.index.borrow().prepared_fields()
            }
            super::preedit_cache::PreeditPublication::Unavailable => None,
        };
        let (snapshot, placed) = {
            let model = self.model.borrow_untracked();
            let pages = self.page_layout.borrow();
            let placed = geometry
                .as_ref()
                .and_then(|_| {
                    selected
                        .and_then(|selection| {
                            Occurrence::at_address(&model, &pages, selection.caret, hint)
                        })
                        .or_else(|| Occurrence::nearest(&model, &pages, source, hint))
                })
                .and_then(|original| {
                    CurrentOccurrence::new(original, publication).map(|current| {
                        let occurrence = current.occurrence();
                        RegionAxPlacement {
                            hint: occurrence.hint,
                            rect: occurrence.rect,
                            entries: occurrence.entries.to_vec(),
                            windows: occurrence.windows.map(|windows| windows.to_vec()),
                        }
                    })
                });
            let occurrence = placed.as_ref().map(|placed| {
                openapp_text::DocFieldOccurrence::new(placed.hint.page)
                    .with_region_role(placed.hint.running_role())
            });
            let snapshot = super::region_source::RegionText::new(&model, source)?
                .ax_snapshot_with_fields(selected, fields.as_ref(), occurrence);
            (snapshot, placed)
        };
        let renderer = self.object_renderer.borrow().clone();
        let direction = self.index.borrow().window_direction();
        Some(RegionAxProjection {
            snapshot,
            placed,
            geometry,
            bounds,
            preedit,
            renderer,
            direction,
        })
    }
    /// One ordinary source selection query uses the SAME frozen projection.
    pub(super) fn region_ax_projection(
        &self,
        request: RegionAxRequest,
        publication: &super::preedit_cache::PreeditPublication,
        geometry: Option<Rc<PagedGeometry>>,
    ) -> Option<RegionAxOutput> {
        Some(
            self.capture_region_ax_projection(request, publication, geometry)?
                .publish(),
        )
    }
}

/// Disposable inputs to the existing Region AX projection, grouped by source.
pub(super) struct RegionAxRequest {
    pub(super) bounds: Option<Rect<Committed>>,
    pub(super) source: RegionId,
    pub(super) hint: Option<RegionOccurrenceHint>,
    pub(super) selected: Option<openapp_text::DocSelection>,
    pub(super) preedit: Option<super::region_source::RegionAxPreedit>,
}
pub(super) type RegionAxOutput = (
    openapp_a11y::AxTextContent,
    Vec<crate::text_ax::AxRunSpan>,
    Vec<openapp_a11y::AxTextHeading>,
    Option<(RegionOccurrenceHint, [f32; 4])>,
);
/// Frozen placement inputs for the same ephemeral original-source AX projection.
struct RegionAxPlacement {
    hint: RegionOccurrenceHint,
    rect: Rect<Local>,
    entries: Vec<BlockLayout>,
    windows: Option<Vec<openapp_text::DocNoteLineWindow>>,
}
/// One stack-scoped aggregate input: immutable original source, SAME native
/// paragraphs/placement and retained renderer binding. No cache/clock/model.
pub(super) struct RegionAxProjection {
    snapshot: super::region_source::RegionAxSnapshot,
    placed: Option<RegionAxPlacement>,
    geometry: Option<Rc<PagedGeometry>>,
    bounds: Option<Rect<Committed>>,
    preedit: Option<super::region_source::RegionAxPreedit>,
    renderer: Option<Rc<dyn DocObjectRenderer>>,
    direction: openapp_geo::LayoutDirection,
}
impl RegionAxProjection {
    pub(super) fn publish(self) -> RegionAxOutput {
        let occurrence = self.placed.as_ref().map(|placed| Occurrence {
            source: &self.snapshot.source,
            hint: placed.hint,
            rect: placed.rect,
            hit_band: placed.rect,
            entries: &placed.entries,
            windows: placed.windows.as_deref(),
            page: None,
        });
        let geometry = self.geometry.as_deref();
        let preedit = self.preedit.as_ref();
        let bounds = self.bounds;
        let (content, spans, headings) = self.snapshot.ax_content(
            occurrence.as_ref().map(|value| value.entries),
            self.direction,
            self.renderer.as_deref(),
            preedit,
            |paragraph, range, text, boundaries, rtl| {
                let (Some(geometry), Some(occurrence), Some(bounds)) =
                    (geometry, occurrence.as_ref(), bounds)
                else {
                    return crate::text_ax::RunGeometry::NONE;
                };
                let composing = preedit.filter(|preedit| preedit.paragraph == paragraph);
                if composing.is_some_and(|preedit| preedit.shaped.is_none()) {
                    return crate::text_ax::RunGeometry::NONE;
                }
                let geo = occurrence.run_geometry(
                    paragraph,
                    range,
                    text,
                    boundaries,
                    rtl,
                    composing.and_then(|preedit| preedit.shaped.as_deref()),
                );
                let (Some([x, y, w, h]), Some(positions), Some(widths)) =
                    (geo.bounds, geo.character_positions, geo.character_widths)
                else {
                    return crate::text_ax::RunGeometry::NONE;
                };
                let Some(rect) =
                    geometry.native_page_rect_to_view(occurrence.hint.page, Rect::new(x, y, w, h))
                else {
                    return crate::text_ax::RunGeometry::NONE;
                };
                crate::text_ax::RunGeometry {
                    bounds: Some([
                        rect.origin.x - bounds.origin.x,
                        rect.origin.y - bounds.origin.y,
                        rect.size.width,
                        rect.size.height,
                    ]),
                    character_positions: Some(
                        positions
                            .into_iter()
                            .map(|value| value * geometry.zoom)
                            .collect(),
                    ),
                    character_widths: Some(
                        widths
                            .into_iter()
                            .map(|value| value * geometry.zoom)
                            .collect(),
                    ),
                }
            },
        );
        let receipt = geometry.zip(occurrence.as_ref()).zip(bounds).and_then(
            |((geometry, occurrence), bounds)| {
                geometry
                    .native_page_rect_to_view(occurrence.hint.page, occurrence.rect)
                    .map(|rect| {
                        (
                            occurrence.hint,
                            [
                                rect.origin.x - bounds.origin.x,
                                rect.origin.y - bounds.origin.y,
                                rect.size.width,
                                rect.size.height,
                            ],
                        )
                    })
            },
        );
        (content, spans, headings, receipt)
    }
}

type RegionCaretView = ((Rect<Committed>, (f32, f32)), RegionOccurrenceHint);

impl RichDocAreaHandle {
    /// Delegate to the SAME common geometry owner. Accepted current reads
    /// never enter ordinary synchronization or resource callbacks here.
    pub(super) fn region_geometry_for_publication(
        &self,
        bounds: Rect<Committed>,
        read: &super::preedit_cache::PreeditPublication,
    ) -> Option<Rc<PagedGeometry>> {
        let tx = match read {
            super::preedit_cache::PreeditPublication::Committed => {
                self.query_core().view_tx(bounds)
            }
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                self.query_core().view_tx_for_preedit(bounds, prepared)?
            }
            super::preedit_cache::PreeditPublication::Unavailable => return None,
        };
        match tx {
            DocViewTransform::Paged(view) => Some(view.geometry),
            _ => None,
        }
    }
    /// Obtain geometry once and project the same admitted native caret.
    pub(super) fn region_caret_view_in(
        &self,
        bounds: Rect<Committed>,
        read: &super::preedit_cache::PreeditPublication,
    ) -> Option<RegionCaretView> {
        let geometry = self.region_geometry_for_publication(bounds, read)?;
        self.region_caret_view(read, Some(&geometry))
    }
    /// Current committed regional caret and scroll band. This read never writes
    /// session state; explicit cache preparation records an accepted fallback.
    pub(super) fn region_caret_view(
        &self,
        read: &super::preedit_cache::PreeditPublication,
        accepted_geometry: Option<&PagedGeometry>,
    ) -> Option<RegionCaretView> {
        let state = self.session.edit_state();
        let width = self.caret_width.get()? * self.query_core().view_zoom();
        let (mut rect, hint) = match read {
            super::preedit_cache::PreeditPublication::Committed => {
                self.query_core().region_caret_geometry_prepared(
                    state.selection.caret,
                    state.region_occurrence,
                    None,
                    accepted_geometry?,
                )?
            }
            super::preedit_cache::PreeditPublication::Accepted { prepared, caret } => {
                let super::preedit_cache::PreparedPreeditScope::Region(scope) = &prepared.scope
                else {
                    return None;
                };
                let DocAddress::Region { region, block, .. } = state.selection.caret else {
                    return None;
                };
                if scope.source != region || scope.paragraph != block {
                    return None;
                }
                self.query_core().region_caret_geometry_prepared(
                    state.selection.caret,
                    Some(scope.occurrence),
                    Some((prepared.as_ref(), *caret)),
                    accepted_geometry?,
                )?
            }
            super::preedit_cache::PreeditPublication::Unavailable => return None,
        };
        rect.size.width = width;
        let local = self.layout_bounds.to_local(rect.origin);
        let top = local.y + self.query_core().scroll_offset_y();
        let bottom = top + rect.size.height;
        Some(((rect, (top, bottom)), hint))
    }
}

// Intended addition INSIDE existing region_geometry module. No cache or clock.
#[derive(PartialEq)]
struct RegionNativeParagraph {
    id: BlockId,
    version: u64,
    native: RegionNativeRc,
    geometry: [u32; 3],
    transition: openapp_text::PreparedParagraphTransition,
    objects: Vec<openapp_text::ObjectId>,
}
struct RegionNativeRc(std::rc::Weak<LaidOutParagraph>);
impl PartialEq for RegionNativeRc {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Weak::ptr_eq(&self.0, &other.0)
    }
}
#[derive(PartialEq)]
pub(super) struct CurrentRegionNativeIdentity {
    source: RegionId,
    model_version: u64,
    pub(super) generation: u64,
    hint: RegionOccurrenceHint,
    band: [u32; 4],
    setup: openapp_text::PageSetup,
    // Exact current default/First/Odd/Even inputs, including current role selection.
    bindings: [Option<openapp_text::PageRegionBinding>; 2],
    overrides: [[openapp_text::PageRegionOverride; 2]; 3],
    paragraphs: Vec<RegionNativeParagraph>,
}
impl RichDocAreaHandle {
    // Pure reads from the SAME already accepted native page/source receipt.
    // No sync_layout, provider callbacks, native shape/measure or pagination.
    pub(super) fn current_region_native_identity(
        &self,
        address: DocAddress,
        hint: Option<RegionOccurrenceHint>,
    ) -> Option<(f32, CurrentRegionNativeIdentity)> {
        if !self.presentation.get().is_paged() {
            return None;
        }
        let model = self.model.try_borrow_untracked().ok()?;
        let pages = self.page_layout.try_borrow().ok()?;
        let resolved @ ResolvedDocAddress::Region { region, .. } =
            model.resolve_address(address)?
        else {
            return None;
        };
        if model.address_of(resolved) != Some(address) {
            return None;
        }
        let occurrence = Occurrence::at_address(&model, &pages, address, hint)?;
        if let Some(role) = occurrence.hint.running_role()
            && model
                .page_region_for_page(role, occurrence.hint.page)?
                .region
                != region
        {
            return None;
        }
        occurrence.caret(address, &model, None)?;
        let paragraphs = occurrence
            .entries
            .iter()
            .map(|entry| {
                let BlockLayoutKind::Paragraph(native) = &entry.kind else {
                    return None;
                };
                Some(RegionNativeParagraph {
                    id: entry.id,
                    version: entry.para_version,
                    native: RegionNativeRc(Rc::downgrade(native)),
                    geometry: [
                        entry.y.to_bits(),
                        entry.height.to_bits(),
                        entry.indent.to_bits(),
                    ],
                    transition: entry.transition,
                    objects: entry.object_ids.clone(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let rect = occurrence.rect;
        let width = rect.size.width;
        Some((
            width,
            CurrentRegionNativeIdentity {
                source: region,
                model_version: model.version(),
                generation: pages.prepared_generation(),
                hint: occurrence.hint,
                band: [
                    rect.origin.x.to_bits(),
                    rect.origin.y.to_bits(),
                    rect.size.width.to_bits(),
                    rect.size.height.to_bits(),
                ],
                setup: pages.setup(),
                bindings: [
                    model.page_region(PageRegionRole::Header),
                    model.page_region(PageRegionRole::Footer),
                ],
                overrides: [
                    openapp_text::PageRegionVariant::First,
                    openapp_text::PageRegionVariant::Odd,
                    openapp_text::PageRegionVariant::Even,
                ]
                .map(|variant| {
                    [PageRegionRole::Header, PageRegionRole::Footer]
                        .map(|role| model.page_region_override(variant, role))
                }),
                paragraphs,
            },
        ))
    }
}

// Region arm metadata INSIDE existing region_geometry; no native owner or map.
// Original/current byte conversion belongs solely to outer NativePreeditByteMap.
#[derive(Clone, Copy)]
pub(super) struct PreparedRegionPreedit {
    pub(super) source: RegionId,
    pub(super) paragraph: BlockId,
    pub(super) occurrence: RegionOccurrenceHint,
}
impl PreparedRegionPreedit {
    pub(super) fn from_identity(
        address: DocAddress,
        identity: &CurrentRegionNativeIdentity,
        native: &Rc<LaidOutParagraph>,
        objects: &[(ObjectId, usize)],
    ) -> Option<Self> {
        let DocAddress::Region { region, block, .. } = address else {
            return None;
        };
        if identity.source != region {
            return None;
        }
        let at = identity
            .paragraphs
            .iter()
            .position(|p| p.id == block && p.native.0.upgrade().is_some())?;
        let original = &identity.paragraphs[at];
        let height = native.height();
        let delta = height - f32::from_bits(original.geometry[1]);
        if !height.is_finite()
            || height < 0.0
            || !delta.is_finite()
            || !original_object_subset(&original.objects, objects, native)
            || identity
                .paragraphs
                .iter()
                .skip(at + 1)
                .any(|p| !(f32::from_bits(p.geometry[0]) + delta).is_finite())
        {
            return None;
        }
        Some(Self {
            source: region,
            paragraph: block,
            occurrence: identity.hint,
        })
    }
    /// A pure view transform of already resolved original paragraph receipts.
    /// Their shared transition/spacing/marker policy stays unchanged. Only the
    /// accepted paragraph's native height changes following source origins.
    /// This is not another stack, model, pagination or native preparation.
    pub(super) fn project_entries(
        &self,
        entries: &[BlockLayout],
        native: &Rc<LaidOutParagraph>,
        objects: &[(ObjectId, usize)],
    ) -> Option<Vec<BlockLayout>> {
        let at = entries
            .iter()
            .position(|entry| entry.id == self.paragraph)?;
        let original = &entries[at];
        let height = native.height();
        let delta = height - original.height;
        if !matches!(original.kind, BlockLayoutKind::Paragraph(_))
            || !height.is_finite()
            || height < 0.0
            || !delta.is_finite()
            || !original_object_subset(&original.object_ids, objects, native)
        {
            return None;
        }
        let mut projected = entries.to_vec();
        for (index, entry) in projected.iter_mut().enumerate() {
            if !matches!(entry.kind, BlockLayoutKind::Paragraph(_)) {
                return None;
            }
            if index == at {
                entry.kind = BlockLayoutKind::Paragraph(Rc::clone(native));
                entry.height = height;
                entry.object_ids = objects.iter().map(|(id, _)| *id).collect();
            } else if index > at {
                entry.y += delta;
            }
            if !entry.y.is_finite() || !entry.height.is_finite() || entry.height < 0.0 {
                return None;
            }
        }
        Some(projected)
    }
}

/// Scalar operand of the SAME paged geometry/cache owner. Native text remains
/// owned by the shared accepted preedit value; no page/model/epoch is minted.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct CurrentRegionGeometryInput {
    source: RegionId,
    pub(super) occurrence: RegionOccurrenceHint,
    height_bits: u32,
}
impl CurrentRegionGeometryInput {
    pub(super) fn project(
        self,
        page: &openapp_text::PageAssignment,
        setup: PageSetup,
    ) -> Option<openapp_text::PageAssignment> {
        if page.story_layout(self.occurrence)?.0 != self.source {
            return None;
        }
        if let Some(role) = self.occurrence.running_role() {
            page.with_provisional_region_height(
                setup,
                self.occurrence.page,
                role,
                f32::from_bits(self.height_bits),
            )
        } else {
            page.with_provisional_note_height(self.occurrence, f32::from_bits(self.height_bits))
        }
    }
}
impl PreparedRegionPreedit {
    pub(super) fn geometry_input_for_page(
        &self,
        page: &openapp_text::PageAssignment,
        native: &LaidOutParagraph,
    ) -> Option<CurrentRegionGeometryInput> {
        let (source, rect, entries) = page.story_layout(self.occurrence)?;
        if source != self.source {
            return None;
        }
        let original = entries.iter().find(|entry| entry.id == self.paragraph)?;
        let height = rect.size.height + native.height() - original.height;
        (height.is_finite() && height >= 0.0).then_some(CurrentRegionGeometryInput {
            source,
            occurrence: self.occurrence,
            height_bits: height.to_bits(),
        })
    }
}
fn original_object_subset(
    original: &[ObjectId],
    objects: &[(ObjectId, usize)],
    native: &LaidOutParagraph,
) -> bool {
    if native.placeholder_rects().len() != objects.len()
        || objects
            .iter()
            .any(|(_, byte)| *byte >= native.text_byte_len())
        || objects.windows(2).any(|pair| pair[0].1 >= pair[1].1)
    {
        return false;
    }
    let mut previous = None;
    for (id, _) in objects {
        let Some(ordinal) = original.iter().position(|original| original == id) else {
            return false;
        };
        if previous.is_some_and(|before| before >= ordinal) {
            return false;
        }
        previous = Some(ordinal);
    }
    true
}
