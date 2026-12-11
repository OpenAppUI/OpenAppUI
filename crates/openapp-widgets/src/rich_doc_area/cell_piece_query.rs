//! Original committed source and affinity projection.
use super::cell_piece_projection::CellParagraphProjection;
use super::*;

impl PagedSlice {
    pub(super) fn cell_rows<'a>(
        &'a self,
        entry: &'a BlockLayout,
    ) -> Option<super::cell_row_projection::CellRowProjections<'a>> {
        super::cell_row_projection::CellRowProjections::fragment(self.entry(entry), self)
    }
    fn original_cell_caret<'a>(
        &'a self,
        entry: &'a BlockLayout,
        addr: CellAddr,
        paragraph: usize,
        byte: usize,
        affinity: openapp_text::Affinity,
    ) -> Option<CellParagraphProjection<'a>> {
        let entry = self.entry(entry);
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return None;
        };
        let row = addr.row as usize;
        let source = rows.get(row)?.cells.get(addr.col as usize)?;
        if let Some(pieces) = self.table_pieces.as_ref().filter(|pieces| {
            self.table_rows
                .as_ref()
                .is_some_and(|range| range.contains(&row))
                || pieces
                    .iter()
                    .any(|piece| piece.cells.iter().any(|cell| cell.cell == addr))
        }) {
            for piece in pieces {
                for cell in piece.cells.iter().filter(|cell| cell.cell == addr) {
                    for window in cell
                        .paragraphs
                        .iter()
                        .filter(|window| window.paragraph == paragraph)
                    {
                        let (top, height) = cell.band.map_or((piece.top, piece.height), |band| {
                            (piece.top + band.top, band.height)
                        });
                        let projection =
                            CellParagraphProjection::piece(source, top, height, window)?;
                        if projection.owns_caret(byte, affinity) {
                            return Some(projection);
                        }
                    }
                }
            }
            // An explicitly empty piece is a finished neighbor, never a request
            // to replay that original cell's whole story on this destination.
            return None;
        }
        let section = self
            .table_sections(entry)
            .find(|section| section.original_rows.contains(&row))?;
        let projection = CellParagraphProjection::whole(
            source,
            section.source_y(rows[row].top),
            rows[row].height,
            paragraph,
        )?;
        projection.owns_caret(byte, affinity).then_some(projection)
    }
}

impl<S: Copy> PagedView<S> {
    /// A header-copy preference remains valid only when it owns THIS source
    /// byte and native affinity. A split body byte selects its source-disjoint
    /// piece instead of whichever page first mentions its original row.
    fn original_cell_caret<'a>(
        &'a self,
        entry: &'a BlockLayout,
        addr: CellAddr,
        paragraph: usize,
        byte: usize,
        affinity: openapp_text::Affinity,
    ) -> Option<(&'a PagedSlice, CellParagraphProjection<'a>)> {
        let primary = self.primary.get(&entry.id)?;
        let resolve = |slice: &'a PagedSlice| {
            if slice.block_index != primary.block_index {
                return None;
            }
            slice
                .original_cell_caret(entry, addr, paragraph, byte, affinity)
                .map(|projection| (slice, projection))
        };
        if let Some(at) = self
            .occurrence
            .filter(|at| at.table == entry.id && at.row == addr.row as usize)
        {
            if let Some(page) = self.pages.get(at.page) {
                if let Some(placed) = page
                    .slices
                    .iter()
                    .filter(|slice| slice.column == at.column)
                    .find_map(resolve)
                {
                    return Some(placed);
                }
            }
        }
        self.pages
            .iter()
            .flat_map(|page| &page.slices)
            .find_map(resolve)
    }
}

impl<S: Copy> DocViewTransform<S> {
    pub(super) fn cell_native_paragraph<'a>(
        &'a self,
        entry: &'a BlockLayout,
        addr: CellAddr,
        paragraph: usize,
        byte: usize,
        affinity: openapp_text::Affinity,
    ) -> Option<&'a LaidOutParagraph> {
        match self {
            Self::Paged(geometry) => geometry
                .original_cell_caret(entry, addr, paragraph, byte, affinity)
                .map(|(_, projection)| projection.shaped),
            Self::Continuous { .. } => {
                let BlockLayoutKind::Table(rows) = &entry.kind else {
                    return None;
                };
                Some(
                    &rows
                        .get(addr.row as usize)?
                        .cells
                        .get(addr.col as usize)?
                        .paras
                        .get(paragraph)?
                        .shaped,
                )
            }
        }
    }
    /// Native paragraph coordinates to its actual original-cell piece. The
    /// committed source selects the destination; native rects may subsequently
    /// come from the already prepared current-overlay owner at its own gate.
    pub(super) fn cell_paragraph_rect_to_view(
        &self,
        entry: &BlockLayout,
        addr: CellAddr,
        paragraph: usize,
        byte: usize,
        affinity: openapp_text::Affinity,
        native: Rect<Local>,
    ) -> Option<Rect<S>> {
        match self {
            Self::Paged(geometry) => {
                let (slice, projection) =
                    geometry.original_cell_caret(entry, addr, paragraph, byte, affinity)?;
                let column = geometry.slice_window_origin(slice)?;
                Some(projection.to_view(column, slice.col_top, entry.indent, native, geometry.zoom))
            }
            Self::Continuous { .. } => {
                let BlockLayoutKind::Table(rows) = &entry.kind else {
                    return None;
                };
                let row = rows.get(addr.row as usize)?;
                let cell = row.cells.get(addr.col as usize)?;
                let para = cell.paras.get(paragraph)?;
                // Preserve original continuous arithmetic. E's common original
                // alignment origin will extend this same path separately.
                let slot = self.entry_rect_to_view(
                    entry,
                    Rect::new(
                        cell.display_x(),
                        row.top,
                        cell.display_width(),
                        cell.display_height(row.height),
                    ),
                );
                let zoom = self.zoom();
                Some(Rect::new(
                    slot.origin.x
                        + (cell.content_insets().left + (para.indent + native.origin.x)) * zoom,
                    slot.origin.y
                        + (cell.content_insets().top
                            + (cell.content_origin + para.y + native.origin.y))
                            * zoom,
                    native.size.width * zoom,
                    native.size.height * zoom,
                ))
            }
        }
    }
}

impl<S: Copy> DocViewTransform<S> {
    /// The same source/affinity projection in the widget-local geometry frame
    /// consumed by caret publication and original-cell accessibility runs.
    pub(super) fn cell_paragraph_rect_to_local(
        &self,
        entry: &BlockLayout,
        addr: CellAddr,
        paragraph: usize,
        byte: usize,
        affinity: openapp_text::Affinity,
        native: Rect<Local>,
    ) -> Option<Rect<Local>> {
        let rect =
            self.cell_paragraph_rect_to_view(entry, addr, paragraph, byte, affinity, native)?;
        Some(Rect::new(
            rect.origin.x - self.bounds().origin.x,
            rect.origin.y - self.bounds().origin.y,
            rect.size.width,
            rect.size.height,
        ))
    }
}

impl<S: Copy> PagedView<S> {
    /// Current real destination only. The existing caller retains its separate
    /// strict press and total selection-drag policy for off-entry points.
    fn original_piece_destination<'a>(
        &'a self,
        entry: &'a BlockLayout,
        pos: Point<S>,
    ) -> Option<(
        &'a PagedSlice,
        Point<Local>,
        super::cell_row_projection::CellRowProjections<'a>,
    )> {
        let (_, _, _, slice) = self.resolve(pos)?;
        let primary = self.primary.get(&entry.id)?;
        if slice.block_index != primary.block_index || slice.table_pieces.is_none() {
            return None;
        }
        let origin = self.slice_window_origin(slice)?;
        let local = Point::new(
            (pos.x - origin.x) / self.zoom - entry.indent,
            (pos.y - origin.y - slice.col_top) / self.zoom,
        );
        let rows = slice.cell_rows(entry)?;
        Some((slice, local, rows))
    }

    /// A captured cell drag retains its ORIGINAL cell even when the pointer
    /// resolves to a different block, row, page gap or empty trailing column.
    /// Select from the same actual row-piece receipts rather than replaying
    /// the first page's whole-story inverse. This is a query, never a carve.
    fn original_cell_drag_destination<'a>(
        &'a self,
        entry: &'a BlockLayout,
        addr: CellAddr,
        pos: Point<S>,
    ) -> Option<(
        Point<Local>,
        super::cell_row_projection::CellProjection<'a>,
        (f32, f32),
    )> {
        let primary = self.primary.get(&entry.id)?;
        // Whole/continuous tables retain their existing inverse exactly.
        if !self
            .pages
            .iter()
            .flat_map(|page| &page.slices)
            .any(|slice| slice.block_index == primary.block_index && slice.table_pieces.is_some())
        {
            return None;
        }
        let mut best = None;
        let mut distance = (f32::INFINITY, f32::INFINITY);
        let mut edges = (f32::INFINITY, f32::NEG_INFINITY);
        for slice in self
            .pages
            .iter()
            .flat_map(|page| &page.slices)
            .filter(|slice| slice.block_index == primary.block_index)
        {
            let Some(origin) = self.slice_window_origin(slice) else {
                continue;
            };
            let Some(rows) = slice.cell_rows(entry) else {
                continue;
            };
            let Some(cell) = rows
                .flat_map(|row| row.cells())
                .find(|cell| cell.addr == addr)
            else {
                continue;
            };
            let slot = cell.slot();
            let Some(paper) = Some(slice.column_rect) else {
                continue;
            };
            let x = origin.x + (entry.indent + slot.origin.x) * self.zoom;
            let y = origin.y + slice.col_top + slot.origin.y * self.zoom;
            // Admission and nearest-band distance use actual physical paper.
            // True native source/caret/IME rectangles remain untrimmed.
            let left = x.max(origin.x);
            let right = (x + slot.size.width * self.zoom).min(origin.x + paper.size.width);
            let top = y.max(origin.y);
            let bottom = (y + slot.size.height * self.zoom).min(origin.y + paper.size.height);
            if right < left || bottom < top {
                continue;
            }
            edges.0 = edges.0.min(top);
            edges.1 = edges.1.max(bottom);
            let gap = |value: f32, start: f32, end: f32| {
                if value < start {
                    start - value
                } else if value > end {
                    value - end
                } else {
                    0.0
                }
            };
            let candidate = (gap(pos.y, top, bottom), gap(pos.x, left, right));
            if candidate < distance {
                distance = candidate;
                let local = Point::new(
                    (pos.x - origin.x) / self.zoom - entry.indent,
                    (pos.y - origin.y - slice.col_top) / self.zoom,
                );
                best = Some((local, cell));
            }
        }
        best.map(|(local, cell)| (local, cell, edges))
    }
}
impl<S: Copy> DocViewTransform<S> {
    /// Outer None delegates unchanged whole/continuous input to the old path;
    /// Some(None) is an actual piece-grid rejection, never a whole-row fallback.
    pub(super) fn cell_piece_addr(
        &self,
        entry: &BlockLayout,
        pos: Point<S>,
        direction: openapp_geo::LayoutDirection,
    ) -> Option<Option<CellAddr>> {
        let Self::Paged(geometry) = self else {
            return None;
        };
        let (slice, local, physical) = geometry.original_piece_destination(entry, pos)?;
        if local.y < 0.0 || local.y > slice.height / geometry.zoom + EDGE_SLOP {
            return Some(None);
        }
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return Some(None);
        };
        let physical: Vec<_> = physical.collect();
        for cell in physical
            .iter()
            .flat_map(|row| row.cells())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            if cell.slot().contains(local) {
                return Some(Some(cell.addr));
            }
        }
        if physical
            .iter()
            .flat_map(|row| row.cells())
            .any(|cell| cell.source.spacing != openapp_geo::Insets::default())
        {
            return Some(None);
        }
        let mut last = None;
        let mut chosen = None;
        for row in physical {
            if local.y < row.top + row.height {
                chosen = Some(row);
                break;
            }
            last = Some(row);
        }
        let Some(row) = chosen.or(last) else {
            return Some(None);
        };
        let Some(columns) = TableColumns::new(rows, direction) else {
            return Some(None);
        };
        Some(columns.col_at(local.x).map(|column| {
            rows[row.row].cells[column]
                .span
                .map_or(CellAddr::new(row.row as u32, column as u32), |span| {
                    span.anchor
                })
        }))
    }
    /// Published source windows supply the original joined-cell byte, retaining
    /// native affinity. A finished blank neighbor resolves its original end,
    /// whose caret forward projection remains on the piece that owns that byte.
    pub(super) fn cell_piece_placed(
        &self,
        entry: &BlockLayout,
        addr: CellAddr,
        pos: Point<S>,
    ) -> Option<Placed<usize>> {
        let Self::Paged(geometry) = self else {
            return None;
        };
        let (local, cell, (top, bottom)) =
            geometry.original_cell_drag_destination(entry, addr, pos)?;
        if pos.y < top {
            return Some(Placed::down(0));
        }
        if pos.y > bottom {
            let end = cell
                .source
                .paras
                .iter()
                .enumerate()
                .map(|(index, paragraph)| paragraph.shaped.text_byte_len() + usize::from(index > 0))
                .sum();
            return Some(Placed::down(end));
        }
        let mut first = None;
        let mut chosen = None;
        for paragraph in cell.paragraphs() {
            let top = paragraph.origin.y + paragraph.shaped.line_box(paragraph.lines.start).0;
            if first.is_none() {
                first = Some(paragraph);
            } else if top <= local.y {
                chosen = Some(paragraph);
            } else {
                break;
            }
        }
        let Some(paragraph) = chosen.or(first) else {
            let flat = cell
                .source
                .paras
                .iter()
                .enumerate()
                .map(|(i, p)| p.shaped.text_byte_len() + usize::from(i > 0))
                .sum();
            return Some(Placed::down(flat));
        };
        let (byte, affinity) = paragraph.hit(local)?;
        let start = cell.source.paras[..paragraph.paragraph]
            .iter()
            .map(|paragraph| paragraph.shaped.text_byte_len() + 1)
            .sum::<usize>();
        Some(Placed::new(start + byte, affinity))
    }
}

impl DocViewTransform<Committed> {
    /// Total inverse for the captured original cell. The nearest real fixed
    /// destination owns gaps/off-entry points; no first-page whole fallback.
    pub(super) fn current_cell_placed(
        &self,
        entry: &BlockLayout,
        prepared: &super::preedit_cache::PreparedPreeditParagraph,
        pos: Point<Committed>,
    ) -> Option<Placed<usize>> {
        let super::preedit_cache::PreparedPreeditScope::Cell(current) = &prepared.scope else {
            return None;
        };
        if current.block != entry.id {
            return None;
        }
        let mut best = None;
        let mut distance = (f32::INFINITY, f32::INFINITY);
        let mut edges = (f32::INFINITY, f32::NEG_INFINITY);
        match self {
            Self::Continuous { .. } => {
                let BlockLayoutKind::Table(rows) = &entry.kind else {
                    return None;
                };
                let row =
                    super::cell_row_projection::CellRowProjections::whole(rows, entry.table_rule)
                        .find(|row| row.row == current.addr.row as usize)?;
                let cell = row
                    .cells()
                    .find(|cell| cell.addr == current.addr)?
                    .with_source(&current.cell, None);
                best = Some((cell, self.entry_local_point(entry, pos), true));
            }
            Self::Paged(geometry) => {
                let block = geometry.primary.get(&entry.id)?.block_index;
                for slice in geometry
                    .pages
                    .iter()
                    .flat_map(|page| &page.slices)
                    .filter(|slice| slice.block_index == block)
                {
                    let Some(origin) = geometry.slice_window_origin(slice) else {
                        continue;
                    };
                    let Some(rows) = slice.cell_rows(entry) else {
                        continue;
                    };
                    let Some(mut cell) = rows
                        .flat_map(|row| row.cells())
                        .find(|cell| cell.addr == current.addr)
                    else {
                        continue;
                    };
                    let active = slice.table_overlay_at(
                        entry,
                        current.addr.row as usize,
                        geometry.occurrence,
                    );
                    if active {
                        let place = current.at(slice.page, slice.column)?;
                        cell = cell.with_source(&place.cell, Some(&place.paragraphs));
                    }
                    let slot = cell.slot();
                    let Some(paper) = Some(slice.column_rect) else {
                        continue;
                    };
                    let x = origin.x + (entry.indent + slot.origin.x) * geometry.zoom;
                    let y = origin.y + slice.col_top + slot.origin.y * geometry.zoom;
                    let left = x.max(origin.x);
                    let right =
                        (x + slot.size.width * geometry.zoom).min(origin.x + paper.size.width);
                    let top = y.max(origin.y);
                    let bottom =
                        (y + slot.size.height * geometry.zoom).min(origin.y + paper.size.height);
                    if right < left || bottom < top {
                        continue;
                    }
                    edges.0 = edges.0.min(top);
                    edges.1 = edges.1.max(bottom);
                    let gap = |value: f32, start: f32, end: f32| {
                        if value < start {
                            start - value
                        } else if value > end {
                            value - end
                        } else {
                            0.0
                        }
                    };
                    let candidate = (gap(pos.y, top, bottom), gap(pos.x, left, right));
                    if candidate < distance {
                        distance = candidate;
                        let local = Point::new(
                            (pos.x - origin.x) / geometry.zoom - entry.indent,
                            (pos.y - origin.y - slice.col_top) / geometry.zoom,
                        );
                        best = Some((cell, local, active));
                    }
                }
            }
        }
        let (cell, local, active) = best?;
        let boundary = if pos.y < edges.0 {
            Some(0)
        } else if pos.y > edges.1 {
            Some(
                cell.source
                    .paras
                    .iter()
                    .enumerate()
                    .map(|(index, paragraph)| {
                        paragraph.shaped.text_byte_len() + usize::from(index > 0)
                    })
                    .sum(),
            )
        } else {
            None
        };
        if let Some(byte) = boundary {
            return Some(Placed::down(if active {
                prepared.cell_byte_map()?.original_byte(byte)
            } else {
                byte
            }));
        }
        let mut first = None;
        let mut chosen = None;
        for paragraph in cell.paragraphs() {
            let top = paragraph.origin.y + paragraph.shaped.line_box(paragraph.lines.start).0;
            if first.is_none() {
                first = Some(paragraph);
            } else if top <= local.y {
                chosen = Some(paragraph);
            } else {
                break;
            }
        }
        let placed = if let Some(paragraph) = chosen.or(first) {
            let (byte, affinity) = paragraph.hit(local)?;
            let start = cell.source.paras[..paragraph.paragraph]
                .iter()
                .map(|paragraph| paragraph.shaped.text_byte_len() + 1)
                .sum::<usize>();
            Placed::new(start + byte, affinity)
        } else {
            let end = cell
                .source
                .paras
                .iter()
                .enumerate()
                .map(|(index, paragraph)| paragraph.shaped.text_byte_len() + usize::from(index > 0))
                .sum();
            Placed::down(end)
        };
        Some(if active {
            Placed::new(
                prepared.cell_byte_map()?.original_byte(placed.at),
                placed.affinity,
            )
        } else {
            placed
        })
    }
}

impl RichDocArea {
    /// Pointer classification uses its already resolved transform. Body
    /// composition retains the existing fixed paragraph destinations and maps
    /// native bytes through the SAME splice owner before exposing model input.
    pub(super) fn placed_at_point_in(
        &self,
        tx: &DocViewTransform,
        publication: &super::preedit_cache::PreeditPublication,
        pos: Point<Committed>,
    ) -> Option<Placed<DocCaret>> {
        let index = self.index.borrow();
        let hanging = if matches!(
            publication,
            super::preedit_cache::PreeditPublication::Committed
        ) {
            tx.hanging_text_at(&index, &self.model.borrow_untracked(), pos)
        } else {
            None
        };
        let (block, raw, entry) = hanging.or_else(|| {
            let (block, raw) = tx.hit(&index, pos)?;
            Some((block, raw, tx.entry_at_point(&index, block, pos)?))
        })?;
        let Some(committed) = entry.shaped() else {
            drop(index);
            return Some(Placed::down(self.model.borrow_untracked().clamp(
                DocCaret {
                    block,
                    pos: BytePos(0),
                },
            )));
        };
        let current = match publication {
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. }
                if matches!(
                    prepared.scope,
                    super::preedit_cache::PreparedPreeditScope::Body
                ) && self.session.body_caret().at.block == block =>
            {
                Some(prepared)
            }
            _ => None,
        };
        let shaped = match tx {
            DocViewTransform::Paged(_) => committed.as_ref(),
            _ => current.map_or(committed.as_ref(), |prepared| prepared.shaped.as_ref()),
        };
        let height = if current.is_some() {
            shaped.height()
        } else {
            entry.height
        };
        let local = Point::new(raw.x, raw.y.clamp(0.0, height.max(0.0)));
        let (byte, affinity) = openapp_text::hit_test_paragraph_placed(shaped, local);
        let byte = current.map_or(byte, |prepared| prepared.byte_map.original_byte(byte));
        Some(Placed::new(
            DocCaret {
                block,
                pos: BytePos(byte.min(committed.text_byte_len())),
            },
            affinity,
        ))
    }
}
