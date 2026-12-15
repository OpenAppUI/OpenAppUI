//! Current native windows over the same prepared paged geometry.
use super::cell_piece_projection::CellParagraphProjection;
use super::*;
use openapp_text::doc_page_layout::{
    CurrentCellDestination, CurrentCellTerminal, TableParagraphPiece,
};

#[derive(Clone)]
pub(super) struct CurrentCellPlacement {
    pub(super) page: usize,
    pub(super) column: u32,
    pub(super) row_top: f32,
    pub(super) row_height: f32,
    pub(super) repeated_prefix: bool,
    pub(super) paragraphs: Vec<TableParagraphPiece>,
    pub(super) cell: TableCellLayout,
}
/// Native source and its fixed destinations live beside the existing shape,
/// never in an independently keyed cache or a provisional document model.
pub(super) struct PreparedCurrentCell {
    pub(super) block: BlockId,
    pub(super) addr: CellAddr,
    pub(super) paragraph: usize,
    pub(super) cell: TableCellLayout,
    pub(super) placements: Vec<CurrentCellPlacement>,
}
impl PreparedCurrentCell {
    pub(super) fn whole(
        entry: &BlockLayout,
        addr: CellAddr,
        paragraph: usize,
        mut cell: TableCellLayout,
    ) -> Option<Self> {
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return None;
        };
        cell.prepare_content_origin(rows.get(addr.row as usize)?.height)?;
        Some(Self {
            block: entry.id,
            addr,
            paragraph,
            cell,
            placements: Vec::new(),
        })
    }
    /// Called only by the accepted provisional-preparation owner AFTER its
    /// ordinary committed resync. No query is permitted to call this planner.
    pub(super) fn prepare(
        entry: &BlockLayout,
        addr: CellAddr,
        paragraph: usize,
        mut cell: TableCellLayout,
        geometry: &PagedView,
        mut native: impl FnMut(
            &[(TableCellLayout, CurrentCellDestination)],
        ) -> Option<(
            openapp_text::doc_page_layout::CurrentCellWindows,
            Vec<TableCellLayout>,
        )>,
    ) -> Result<Self, openapp_text::PageRegionLayoutError> {
        let invalid = || openapp_text::PageRegionLayoutError::InvalidTableProgress {
            block: entry.id,
            row: addr.row as usize,
        };
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return Err(invalid());
        };
        cell.prepare_content_origin(rows.get(addr.row as usize).ok_or_else(invalid)?.height)
            .ok_or_else(invalid)?;
        cell.paras.get(paragraph).ok_or_else(invalid)?;
        let primary = geometry.primary.get(&entry.id).ok_or_else(invalid)?;
        let mut placements = Vec::new();
        let mut body = Vec::new();
        for slice in geometry
            .pages
            .iter()
            .flat_map(|page| &page.slices)
            .filter(|slice| slice.block_index == primary.block_index)
        {
            let rows = slice.cell_rows(entry).ok_or_else(invalid)?;
            let Some(projected) = rows
                .flat_map(|row| row.cells())
                .find(|cell| cell.addr == addr)
            else {
                continue;
            };
            let repeated_prefix = slice
                .repeated_table_rows
                .as_ref()
                .is_some_and(|rows| rows.contains(&(addr.row as usize)));
            // The current C1 carve has at most one band of this original row
            // per physical page/column. Refuse malformed duplicate receipts.
            if placements.iter().any(|place: &CurrentCellPlacement| {
                place.page == slice.page && place.column == slice.column
            }) {
                return Err(invalid());
            }
            let at = placements.len();
            placements.push(CurrentCellPlacement {
                page: slice.page,
                column: slice.column,
                row_top: projected.row_top,
                row_height: projected.row_height,
                repeated_prefix,
                paragraphs: Vec::new(),
                cell: projected.source.clone(),
            });
            if !repeated_prefix {
                body.push(at);
            }
        }
        let destinations: Vec<_> = body
            .iter()
            .map(|at| {
                (
                    placements[*at].cell.clone(),
                    CurrentCellDestination::new(placements[*at].row_height),
                )
            })
            .collect();
        let (prepared, sources) = native(&destinations).ok_or_else(invalid)?;
        if sources.len() != body.len() {
            return Err(invalid());
        }
        for (at, source) in body.iter().zip(sources) {
            placements[*at].cell = source;
        }
        if prepared.pieces.len() != body.len() {
            return Err(invalid());
        }
        for piece in prepared.pieces {
            let at = *body.get(piece.destination).ok_or_else(invalid)?;
            placements[at].paragraphs = piece.paragraphs;
        }
        if let CurrentCellTerminal::OverflowOnce { destination } = prepared.terminal {
            if destination.checked_add(1) != Some(body.len()) {
                return Err(invalid());
            }
        }
        for place in placements.iter_mut().filter(|place| place.repeated_prefix) {
            // A repeated header is an independent COPY of the original story,
            // never another consumer of the body cursor or another source row.
            let (copy, mut sources) = native(&[(
                place.cell.clone(),
                CurrentCellDestination::new(place.row_height),
            )])
            .ok_or_else(invalid)?;
            if sources.len() != 1 {
                return Err(invalid());
            }
            place.cell = sources.remove(0);
            let mut pieces = copy.pieces.into_iter();
            let only = pieces.next().ok_or_else(invalid)?;
            if pieces.next().is_some() {
                return Err(invalid());
            }
            place.paragraphs = only.paragraphs;
            if matches!(copy.terminal,CurrentCellTerminal::OverflowOnce {destination} if destination!=0)
            {
                return Err(invalid());
            }
        }
        Ok(Self {
            block: entry.id,
            addr,
            paragraph,
            cell,
            placements,
        })
    }
    pub(super) fn at(&self, page: usize, column: u32) -> Option<&CurrentCellPlacement> {
        self.placements
            .iter()
            .find(|place| place.page == page && place.column == column)
    }
    /// Current-native source ownership, not obsolete committed-byte endpoints.
    /// Full caret/IME/AX coordinates survive the separate physical ink clip.
    pub(super) fn paragraph_caret<'a>(
        &'a self,
        paragraph: usize,
        byte: usize,
        affinity: openapp_text::Affinity,
        preferred: Option<TablePresentation>,
    ) -> Option<(&'a CurrentCellPlacement, CellParagraphProjection<'a>)> {
        let resolve = |place: &'a CurrentCellPlacement| {
            place
                .paragraphs
                .iter()
                .filter(|window| window.paragraph == paragraph)
                .find_map(|window| {
                    let projection = CellParagraphProjection::piece(
                        &place.cell,
                        place.row_top,
                        place.row_height,
                        window,
                    )?;
                    projection
                        .owns_caret(byte, affinity)
                        .then_some((place, projection))
                })
        };
        if let Some(at) =
            preferred.filter(|at| at.table == self.block && at.row == self.addr.row as usize)
        {
            if let Some(found) = self.at(at.page, at.column).and_then(resolve) {
                return Some(found);
            }
        }
        self.placements
            .iter()
            .filter(|place| !place.repeated_prefix)
            .find_map(resolve)
    }
}
