//! Original span geometry, retaining the base column slots as their SSOT.
use super::{finite_add, TableCellLayout, TableRowLayout};
use crate::rich_doc::DocTable;
use openapp_model::CellAddr;

/// One immutable native receipt for an original merged source cell.
/// It preserves the original anchor and covered extents while physical pages
/// consume their own prepared row pieces without cloning the source story.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct PreparedCellSpan {
    /// Canonical original source cell; covered originals retain model data.
    pub anchor: CellAddr,
    /// Original row and column extents, never physical copy counts.
    pub rows: u32,
    /// Number of covered original columns.
    pub cols: u32,
    /// A covered original produces no duplicate native source or resource.
    pub covered: bool,
    /// Actual physical horizontal extent, including mirrored columns.
    pub x: f32,
    /// Full covered column width in the same original layout units.
    pub width: f32,
    /// Final covered original rows plus their internal border strides.
    pub height: f32,
}
impl TableCellLayout {
    /// Base columns remain unchanged; native content uses this span extent.
    pub fn display_x(&self) -> f32 {
        self.span.map_or(self.x, |span| span.x)
    }
    /// Full native width of this original merged anchor.
    pub fn display_width(&self) -> f32 {
        self.span.map_or(self.width, |span| span.width)
    }
    /// Full native span height, or the supplied original unmerged row height.
    pub fn display_height(&self, row_height: f32) -> f32 {
        self.span.map_or(row_height, |span| span.height)
    }
    /// Covered originals keep model/history data without a native paragraph.
    pub fn is_covered(&self) -> bool {
        self.span.is_some_and(|span| span.covered)
    }
}
pub(super) fn resolve(
    table: &DocTable,
    row: usize,
    col: usize,
    x: &[f32],
    width: &[f32],
) -> Option<PreparedCellSpan> {
    let addr = CellAddr::new(u32::try_from(row).ok()?, u32::try_from(col).ok()?);
    let span = table.span_at(addr)?;
    let first = span.anchor.col as usize;
    let end = first.checked_add(span.cols as usize)?;
    if span.rows == 0
        || span.cols == 0
        || end > width.len()
        || span.anchor.row.checked_add(span.rows)? > table.rows()
    {
        return None;
    }
    let physical_x = x.get(first..end)?.iter().copied().reduce(f32::min)?;
    let physical_width = width.get(first..end)?.iter().copied().fold(0.0, finite_add);
    Some(PreparedCellSpan {
        anchor: span.anchor,
        rows: span.rows,
        cols: span.cols,
        covered: span.anchor != addr,
        x: physical_x,
        width: physical_width,
        height: 0.0,
    })
}
fn covered_height(rows: &[TableRowLayout], first: usize, count: usize, rule: f32) -> f32 {
    rows[first..first + count]
        .iter()
        .enumerate()
        .fold(0.0, |height, (at, row)| {
            finite_add(
                height,
                finite_add(row.height, if at == 0 { 0.0 } else { rule }),
            )
        })
}
/// Monotone original-row constraints precede all final origins and positions.
/// `rule` is the index's one grid-line width ([`super::DocLayoutIndex::table_rule_width`]).
pub(super) fn finish(rows: &mut [TableRowLayout], rule: f32) -> f32 {
    let anchors: Vec<_> = rows
        .iter()
        .flat_map(|row| &row.cells)
        .filter_map(|cell| {
            cell.span
                .filter(|span| !span.covered && span.rows > 1)
                .map(|span| (span, finite_add(cell.content_height, cell.vertical_inset())))
        })
        .collect();
    for (span, content) in anchors {
        let first = span.anchor.row as usize;
        let count = span.rows as usize;
        let required = content;
        let actual = covered_height(rows, first, count, rule);
        if required > actual {
            let last = &mut rows[first + count - 1];
            last.height = finite_add(last.height, required - actual);
        }
    }
    let mut top = rule;
    for row in rows.iter_mut() {
        row.top = top;
        top = finite_add(top, finite_add(row.height, rule));
    }
    let heights: Vec<_> = rows.iter().map(|row| row.height).collect();
    for row in rows.iter_mut() {
        for cell in &mut row.cells {
            if let Some(span) = cell.span.as_mut() {
                let first = span.anchor.row as usize;
                let count = span.rows as usize;
                span.height = heights[first..first + count].iter().enumerate().fold(
                    0.0,
                    |height, (at, next)| {
                        finite_add(height, finite_add(*next, if at == 0 { 0.0 } else { rule }))
                    },
                );
            }
            cell.content_origin = super::current_cell_span::cell_content_origin(
                cell.display_height(row.height),
                cell.content_height,
                cell.props.vertical_align,
                cell.vertical_inset(),
            );
        }
    }
    top
}
