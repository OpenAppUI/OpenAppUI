//! Data-only original unit-slot receipts on existing immutable cell layouts.
use crate::rich_doc::DocTable;
use crate::{Direction, DocCellBorder, DocCellSide};
use openapp_model::CellAddr;
/// One resolved sparse override on the perimeter of a canonical native cell.
/// Geometry stays in the existing row/column projections; no page keys/pixels
/// or model references are retained here.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PreparedCellBorderSegment {
    /// Physical perimeter side in this accepted native layout direction.
    pub side: DocCellSide,
    /// Original row ordinal for a vertical side, column for a horizontal side.
    pub slot: u32,
    /// Normalized explicit policy, above collapsed whole-side appearance.
    pub border: DocCellBorder,
    /// Lower fallback continuation metadata, not an authored segment override.
    /// At an internal physical cut this side is suppressed; explicit named/cell
    /// and addressed segment source retain their existing native precedence.
    pub fallback_cut: bool,
}
pub(super) fn prepare(
    table: &DocTable,
    address: CellAddr,
    direction: Direction,
) -> Vec<PreparedCellBorderSegment> {
    let mut result = Vec::new();
    let span = table.span_at(address);
    if span.is_some_and(|span| span.anchor != address) {
        return result;
    }
    let cuts = table.border_fallback_cut_sides(address, direction);
    for (side, field) in [
        (DocCellSide::Top, crate::DocCellStyleField::TopBorder),
        (DocCellSide::Bottom, crate::DocCellStyleField::BottomBorder),
    ] {
        if cuts.contains(field) {
            result.push(PreparedCellBorderSegment {
                side,
                slot: address.col,
                border: DocCellBorder::None,
                fallback_cut: true,
            });
        }
    }
    if !table.has_border_segments() {
        return result;
    }
    let rows = span.map_or(1, |span| span.rows);
    let cols = span.map_or(1, |span| span.cols);
    let row_end = address.row + rows;
    let col_end = address.col + cols;
    let mut add = |side, slot, unit| {
        if let Some(border) = table
            .border_segment(unit, side, direction.into())
            .and_then(|key| table.border_segment_policy(&key))
        {
            result.push(PreparedCellBorderSegment {
                side,
                slot,
                border,
                fallback_cut: false,
            });
        }
    };
    for column in address.col..col_end {
        add(DocCellSide::Top, column, CellAddr::new(address.row, column));
        add(
            DocCellSide::Bottom,
            column,
            CellAddr::new(row_end - 1, column),
        );
    }
    for row in address.row..row_end {
        let (left, right) = if direction == Direction::Ltr {
            (address.col, col_end - 1)
        } else {
            (col_end - 1, address.col)
        };
        add(DocCellSide::Left, row, CellAddr::new(row, left));
        add(DocCellSide::Right, row, CellAddr::new(row, right));
    }
    result
}
openapp_geo::memo_eq_fields!(PreparedCellBorderSegment {
    side,
    slot,
    border,
    fallback_cut
});
