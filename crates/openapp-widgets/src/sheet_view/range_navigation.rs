//! Retained-range traversal shared by grid keys and editor commit navigation.
use super::{CellEnabled, GridCell, SheetView};
use openapp_grid::engine::{AxisMetrics, CellDirection, CellRect, Selection2D};
use openapp_model::{CellAddr, CellContent, SparseGridModel};
/// Query bound for an opaque disabled-cell predicate; geometry jumps remain sparse.
const MAX_ELIGIBILITY_QUERIES: usize = 4096;
pub(super) fn target(
    model: &SparseGridModel<CellContent>,
    selection: &Selection2D,
    rows: &AxisMetrics,
    cols: &AxisMetrics,
    direction: CellDirection,
    enabled: Option<&CellEnabled>,
) -> Result<Option<GridCell>, ()> {
    let mut excluded = Vec::new();
    for span in model.spans() {
        let a = span.anchor;
        let last = super::span_last(span);
        if a.row < last.row {
            excluded.push(CellRect::new(
                (a.row as usize + 1) as u32,
                a.col,
                last.row,
                last.col,
            ));
        }
        if a.col < last.col {
            excluded.push(CellRect::new(
                a.row,
                (a.col as usize + 1) as u32,
                a.row,
                last.col,
            ));
        }
    }
    let mut progress = selection.clone();
    let start = selection.active();
    for _ in 0..MAX_ELIGIBILITY_QUERIES {
        let Some(next) = openapp_grid::engine::selection_target_excluding(
            &progress, rows, cols, direction, &excluded,
        ) else {
            return Ok(None);
        };
        if enabled.is_none_or(|f| {
            f(&super::CellRef {
                addr: CellAddr::new(next.row, next.col),
                model,
            })
        }) {
            return Ok(Some(next));
        }
        if next == start {
            return Ok(None);
        }
        progress.set_active_cell(next);
    }
    Err(())
}
pub(super) fn is_range(model: &SparseGridModel<CellContent>, selection: &Selection2D) -> bool {
    if !openapp_grid::engine::is_range(selection) {
        return false;
    }
    if let [rect] = selection.rects()
        && let Some(span) = model.span_at(CellAddr::new(
            selection.active().row,
            selection.active().col,
        ))
    {
        let last = super::span_last(span);
        if rect.r0 == span.anchor.row
            && rect.c0 == span.anchor.col
            && rect.r1 == Some(last.row)
            && rect.c1 == Some(last.col)
        {
            return false;
        }
    }
    true
}
impl SheetView {
    pub(super) fn traverse_range(&self, direction: CellDirection) {
        let mut selection = self.selection.peek();
        match target(
            &self.model,
            &selection,
            &self.rows.borrow(),
            &self.cols.borrow(),
            direction,
            self.cell_enabled.as_ref(),
        ) {
            Ok(Some(cell)) => {
                selection.set_active_cell(cell);
                self.publish_selection(selection);
                self.follow_active();
            }
            Ok(None) => {}
            Err(()) => self.navigation_exhausted.fire(()),
        }
    }
}
