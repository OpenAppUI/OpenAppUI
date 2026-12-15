//! Canonical original native object membership before sparse payload acquisition.
use crate::rich_doc_area::cell_piece_projection::CellParagraphProjection;
use openapp_text::{doc_page_layout::TableRowPiece, TableRowLayout};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

/// Existing resource containers retain original row/column/paragraph indices.
/// Only these original object ordinals may acquire payload Rcs. Omitted slots
/// have no resource entry; an INCLUDED slot with missing payload stays present
/// and keeps the legitimate fallback path.
pub(super) struct CellObjectMembership {
    ordinals: HashMap<(usize, usize, usize), HashSet<usize>>,
    body_lines: HashSet<(usize, usize, usize, usize)>,
}
impl CellObjectMembership {
    pub(super) fn new() -> Self {
        Self {
            ordinals: HashMap::new(),
            body_lines: HashSet::new(),
        }
    }
    pub(super) fn includes(
        &self,
        row: usize,
        column: usize,
        paragraph: usize,
        ordinal: usize,
    ) -> bool {
        self.ordinals
            .get(&(row, column, paragraph))
            .is_some_and(|set| set.contains(&ordinal))
    }
    /// Union membership across the actual supplied page list. A frozen page
    /// subset must not widen a partial row into all of its original payloads.
    pub(super) fn add_slice(
        &mut self,
        rows: &[TableRowLayout],
        body: Option<&Range<usize>>,
        prefix: Option<&Range<usize>>,
        pieces: Option<&[TableRowPiece]>,
    ) -> Option<()> {
        let body = body?;
        if body.start > body.end || body.end > rows.len() {
            return None;
        }
        if let Some(prefix) = prefix {
            if prefix.start != 0 || prefix.end > body.start {
                return None;
            }
            self.add_whole_rows(rows, prefix)?;
        }
        if let Some(pieces) = pieces {
            if pieces.len() != body.len() {
                return None;
            }
            let mut expected = HashSet::new();
            for row in body.clone() {
                for (column, cell) in rows[row].cells.iter().enumerate() {
                    expected.insert(cell.span.map_or(
                        openapp_model::CellAddr::new(row as u32, column as u32),
                        |span| span.anchor,
                    ));
                }
            }
            let mut actual = HashSet::new();
            for (expected_row, piece) in body.clone().zip(pieces) {
                if piece.row != expected_row
                    || !piece.source_y.is_finite()
                    || piece.source_y < 0.0
                    || !piece.top.is_finite()
                    || !piece.height.is_finite()
                    || piece.top < 0.0
                    || piece.height < 0.0
                {
                    return None;
                }
                for cell in &piece.cells {
                    let row = cell.cell.row as usize;
                    let column = cell.cell.col as usize;
                    if !actual.insert(cell.cell) {
                        return None;
                    }
                    let source = rows.get(row)?.cells.get(column)?;
                    if source.is_covered() {
                        return None;
                    }
                    let (top, height) = if let Some(band) = cell.band {
                        let span = source.span.filter(|span| {
                            !span.covered && span.rows > 1 && span.anchor == cell.cell
                        })?;
                        let stop = (span.anchor.row as usize).checked_add(span.rows as usize)?;
                        let mut intersect = pieces
                            .iter()
                            .filter(|piece| piece.row >= row && piece.row < stop);
                        let first = intersect.next()?;
                        let last = intersect.next_back().unwrap_or(first);
                        let bottom = (f64::from(last.top) + f64::from(last.height))
                            .min(f64::from(f32::MAX)) as f32;
                        let extent = bottom - first.top;
                        if !band.source_y.is_finite()
                            || band.source_y < 0.0
                            || piece.row != first.row
                            || band.top.to_bits() != 0.0_f32.to_bits()
                            || !band.height.is_finite()
                            || band.height < 0.0
                            || band.height.to_bits() != extent.to_bits()
                        {
                            return None;
                        }
                        (piece.top + band.top, band.height)
                    } else {
                        if row != piece.row || source.span.is_some_and(|span| span.rows > 1) {
                            return None;
                        }
                        (piece.top, piece.height)
                    };
                    let mut previous: Option<(usize, usize)> = None;
                    for window in &cell.paragraphs {
                        if window.line_count == 0
                            || window.destination_y < 0.0
                            || previous.is_some_and(|(paragraph, end)| {
                                window.paragraph < paragraph
                                    || (window.paragraph == paragraph && window.first_line < end)
                            })
                        {
                            return None;
                        }
                        // One shared projection validates native/physical input
                        // for paint, inverse queries and sparse acquisition.
                        let projection =
                            CellParagraphProjection::piece(source, top, height, window)?;
                        let paragraph = source.paras.get(window.paragraph)?;
                        if paragraph.object_bytes.len() != paragraph.object_ids.len() {
                            return None;
                        }
                        let end = window.first_line.checked_add(window.line_count)?;
                        if end > paragraph.shaped.line_count() {
                            return None;
                        }
                        for line in window.first_line..end {
                            if !self
                                .body_lines
                                .insert((row, column, window.paragraph, line))
                            {
                                return None;
                            }
                        }
                        previous = Some((window.paragraph, end));
                        for (ordinal, byte) in paragraph.object_bytes.iter().enumerate() {
                            // Native published line ranges, not slot-box overlap,
                            // determine original object source membership.
                            if projection.owns_object_byte(*byte) {
                                self.ordinals
                                    .entry((row, column, window.paragraph))
                                    .or_default()
                                    .insert(ordinal);
                            }
                        }
                    }
                }
            }
            if expected != actual {
                return None;
            }
        } else {
            self.add_whole_rows(rows, body)?;
        }
        Some(())
    }
    fn add_whole_rows(&mut self, rows: &[TableRowLayout], range: &Range<usize>) -> Option<()> {
        if range.start > range.end || range.end > rows.len() {
            return None;
        }
        for row in range.clone() {
            for (column, cell) in rows[row].cells.iter().enumerate() {
                for (paragraph, source) in cell.paras.iter().enumerate() {
                    self.ordinals
                        .entry((row, column, paragraph))
                        .or_default()
                        .extend(0..source.object_ids.len());
                }
            }
        }
        Some(())
    }
}

impl CellObjectMembership {
    pub(super) fn replace_current_cell(
        &mut self,
        addr: openapp_model::CellAddr,
        original: &openapp_text::TableCellLayout,
        cell: &openapp_text::TableCellLayout,
        place: &crate::rich_doc_area::current_cell_overlay::CurrentCellPlacement,
    ) -> Option<()> {
        let mut selected = HashMap::<(usize, usize, usize), HashSet<usize>>::new();
        let mut previous: Option<(usize, usize)> = None;
        for window in &place.paragraphs {
            if previous.is_some_and(|(paragraph, end)| {
                window.paragraph < paragraph
                    || (window.paragraph == paragraph && window.first_line < end)
            }) {
                return None;
            }
            let projection =
                CellParagraphProjection::piece(cell, place.row_top, place.row_height, window)?;
            let paragraph = cell.paras.get(window.paragraph)?;
            if paragraph.object_ids.len() != paragraph.object_bytes.len() {
                return None;
            }
            previous = Some((
                window.paragraph,
                window.first_line.checked_add(window.line_count)?,
            ));
            for (ordinal, byte) in paragraph.object_bytes.iter().enumerate() {
                if projection.owns_object_byte(*byte) {
                    selected
                        .entry((addr.row as usize, addr.col as usize, window.paragraph))
                        .or_default()
                        .insert(
                            original
                                .paras
                                .get(window.paragraph)?
                                .object_ids
                                .iter()
                                .position(|id| Some(id) == paragraph.object_ids.get(ordinal))?,
                        );
                }
            }
        }
        // An explicit completed blank selects no native object, even when
        // original committed windows on that destination contained objects.
        self.ordinals.retain(|(row, column, _), _| {
            *row != addr.row as usize || *column != addr.col as usize
        });
        self.ordinals.extend(selected);
        Some(())
    }
}
