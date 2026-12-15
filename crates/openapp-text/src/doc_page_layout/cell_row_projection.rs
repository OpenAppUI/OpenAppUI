//! Borrowed physical rows/cells over original source and published native windows.
use super::cell_piece_projection::CellParagraphProjection;
use super::{table_sections_for_fragment, TableFragmentView, TableSection};
use super::{TableCellPiece, TableParagraphPiece, TableRowPiece};
use crate::{BlockLayout, BlockLayoutKind};
use openapp_geo::space::{Local, Rect};
use openapp_model::CellAddr;

#[derive(Clone, Copy)]
/// One physical row band borrowing the original native cells and optional windows.
pub struct CellRowProjection<'a> {
    /// Original table row ordinal; a continuation does not allocate another source row.
    pub row: usize,
    /// Physical row top within the destination table fragment.
    pub top: f32,
    /// Physical row band height in this destination fragment.
    pub height: f32,
    rows: &'a [crate::TableRowLayout],
    piece: Option<&'a TableRowPiece>,
}
impl<'a> CellRowProjection<'a> {
    /// Iterate actual original cell projections, skipping covered merged slots.
    pub fn cells(self) -> CellProjections<'a> {
        CellProjections { row: self, next: 0 }
    }
}
/// Borrowed iterator over the actual original cells in a physical row.
pub struct CellProjections<'a> {
    row: CellRowProjection<'a>,
    next: usize,
}
#[derive(Clone, Copy)]
/// One original cell and its accepted physical band and source windows.
pub struct CellProjection<'a> {
    /// Original source-cell address; merged continuations retain their original owner.
    pub addr: CellAddr,
    /// Accepted native original cell layout, without another shape or model copy.
    pub source: &'a crate::TableCellLayout,
    /// Physical top of this original cell band in the destination fragment.
    pub row_top: f32,
    /// Physical height admitted for this original cell band.
    pub row_height: f32,
    windows: Option<&'a [TableParagraphPiece]>,
    source_edges: (bool, bool),
    source_y: f32,
}
impl<'a> Iterator for CellProjections<'a> {
    type Item = CellProjection<'a>;
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let index = self.next;
            self.next = self.next.checked_add(1)?;
            let (addr, windows, band) = if let Some(piece) = self.row.piece {
                let TableCellPiece {
                    cell,
                    paragraphs,
                    band,
                } = piece.cells.get(index)?;
                (*cell, Some(paragraphs.as_slice()), *band)
            } else {
                (
                    CellAddr::new(
                        u32::try_from(self.row.row).ok()?,
                        u32::try_from(index).ok()?,
                    ),
                    None,
                    None,
                )
            };
            let source = self
                .row
                .rows
                .get(addr.row as usize)?
                .cells
                .get(addr.col as usize)?;
            if source.is_covered() {
                continue;
            }
            let (row_top, row_height) = band.map_or(
                (self.row.top, source.display_height(self.row.height)),
                |band| (self.row.top + band.top, band.height),
            );
            // A partial ordinary slot keeps its actual physical row height.
            let row_height = if self.row.piece.is_some() && band.is_none() {
                self.row.height
            } else {
                row_height
            };
            let source_edges = band.map_or_else(
                || {
                    self.row
                        .piece
                        .map_or((true, true), |piece| (piece.first, piece.last))
                },
                |band| (band.first, band.last),
            );
            let source_y = band.map_or_else(
                || self.row.piece.map_or(0.0, |piece| piece.source_y),
                |band| band.source_y,
            );
            if !source_y.is_finite() || source_y < 0.0 {
                return None;
            }
            return Some(CellProjection {
                addr,
                source,
                row_top,
                row_height,
                windows,
                source_edges,
                source_y,
            });
        }
    }
}
impl<'a> CellProjection<'a> {
    /// Whether source-disjoint native paragraph windows constrain this cell.
    pub fn windowed(self) -> bool {
        self.windows.is_some()
    }
    /// Whether this native physical band begins and completes its original
    /// source cell/span. Repeated whole headers retain both source boundaries;
    /// internal row/span continuation cuts do not invent another perimeter.
    pub fn source_edges(self) -> (bool, bool) {
        self.source_edges
    }
    /// Use an accepted current source with the same physical projection and explicit windows.
    pub fn with_source(
        self,
        source: &'a crate::TableCellLayout,
        windows: Option<&'a [TableParagraphPiece]>,
    ) -> Self {
        Self {
            source,
            windows,
            ..self
        }
    }
    /// Read this original cell's physical allocation in fragment coordinates.
    pub fn slot(self) -> Rect<Local> {
        self.source
            .face_rect(self.row_top, self.row_height, self.source_edges)
    }
    /// Original cell-face origin translated by the native cumulative physical
    /// band height. Original spacing is applied once; clipping never reanchors it.
    pub fn shading_origin(self) -> openapp_geo::space::Point<Local> {
        openapp_geo::space::Point::new(
            self.source.display_x() + self.source.spacing.left,
            self.row_top - self.source_y + self.source.spacing.top,
        )
    }
    /// Iterate the accepted original native paragraph windows in paint order.
    pub fn paragraphs(self) -> CellParagraphProjections<'a> {
        CellParagraphProjections {
            cell: self,
            next: 0,
        }
    }
}
/// Borrowed iterator over included original paragraph projections for one cell.
pub struct CellParagraphProjections<'a> {
    cell: CellProjection<'a>,
    next: usize,
}
impl<'a> Iterator for CellParagraphProjections<'a> {
    type Item = CellParagraphProjection<'a>;
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let index = self.next;
            self.next = self.next.checked_add(1)?;
            let projection = if let Some(windows) = self.cell.windows {
                let window = windows.get(index)?;
                CellParagraphProjection::piece(
                    self.cell.source,
                    self.cell.row_top,
                    self.cell.row_height,
                    window,
                )
            } else {
                self.cell.source.paras.get(index)?;
                CellParagraphProjection::whole(
                    self.cell.source,
                    self.cell.row_top,
                    self.cell.row_height,
                    index,
                )
            };
            if projection.is_some() {
                return projection;
            }
        }
    }
}

/// One shared iterator for original rows, repeated prefixes and native continuation windows.
pub struct CellRowProjections<'a> {
    rows: &'a [crate::TableRowLayout],
    prefix: Option<TableSection>,
    prefix_next: usize,
    body: Option<TableSection>,
    body_next: usize,
    pieces: Option<std::slice::Iter<'a, TableRowPiece>>,
}
impl<'a> CellRowProjections<'a> {
    /// Read an accepted native or widget fragment through the same projection kernel.
    pub fn fragment(entry: &'a BlockLayout, slice: &'a impl TableFragmentView) -> Option<Self> {
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return None;
        };
        let mut sections = table_sections_for_fragment(entry, slice);
        let first = sections.next();
        let second = sections.next();
        let (prefix, body) = if second.is_some() {
            (first, second)
        } else {
            (None, first)
        };
        let prefix_next = prefix
            .as_ref()
            .map_or(0, |section| section.original_rows.start);
        let body_next = body
            .as_ref()
            .map_or(0, |section| section.original_rows.start);
        Some(Self {
            rows,
            prefix,
            prefix_next,
            body,
            body_next,
            pieces: slice.cell_pieces().map(|pieces| pieces.iter()),
        })
    }
    /// Read every original row with the complete-table translation.
    pub fn whole(rows: &'a [crate::TableRowLayout], rule: f32) -> Self {
        Self {
            rows,
            prefix: None,
            prefix_next: 0,
            body: Some(TableSection::whole(rows, rule)),
            body_next: 0,
            pieces: None,
        }
    }
    fn whole_row(&self, section: &TableSection, row: usize) -> Option<CellRowProjection<'a>> {
        let source = self.rows.get(row)?;
        Some(CellRowProjection {
            row,
            top: section.source_y(source.top),
            height: source.height,
            rows: self.rows,
            piece: None,
        })
    }
}
impl<'a> Iterator for CellRowProjections<'a> {
    type Item = CellRowProjection<'a>;
    fn next(&mut self) -> Option<Self::Item> {
        if let Some(prefix) = self.prefix.as_ref() {
            if self.prefix_next < prefix.original_rows.end {
                let row = self.prefix_next;
                self.prefix_next += 1;
                return self.whole_row(prefix, row);
            }
        }
        if let Some(pieces) = self.pieces.as_mut() {
            let piece = pieces.next()?;
            self.rows.get(piece.row)?;
            return Some(CellRowProjection {
                row: piece.row,
                top: piece.top,
                height: piece.height,
                rows: self.rows,
                piece: Some(piece),
            });
        }
        let body = self.body.as_ref()?;
        if self.body_next >= body.original_rows.end {
            return None;
        }
        let row = self.body_next;
        self.body_next += 1;
        self.whole_row(body, row)
    }
}
