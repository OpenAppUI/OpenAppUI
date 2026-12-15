//! Shared immutable projection of accepted original table fragments.
use super::{BlockSlice, TableRowPiece};
pub use crate::__private::TableFragmentView;
use crate::{BlockLayout, BlockLayoutKind};
use openapp_geo::{
    space::{Local, Point, Rect},
    Size,
};
use std::ops::Range;
impl TableFragmentView for BlockSlice {
    fn original_rows(&self) -> Option<&Range<usize>> {
        self.table_rows.as_ref()
    }
    fn repeated_rows(&self) -> Option<&Range<usize>> {
        self.repeated_table_rows.as_ref()
    }
    fn cell_pieces(&self) -> Option<&[TableRowPiece]> {
        self.table_pieces.as_deref()
    }
}
/// Bottom border of the engine-owned original row bands.
pub fn table_grid_bottom(rows: &[crate::TableRowLayout], rule: f32) -> f32 {
    rows.last().map_or(0.0, |row| row.top + row.height + rule)
}
#[derive(Clone, Debug)]
/// A borrowed fragment section translating original row bands to physical space.
pub struct TableSection {
    /// Original half-open row membership represented by this section.
    pub original_rows: std::ops::Range<usize>,
    source_top: f32,
    /// Section top in the destination table fragment.
    pub fragment_top: f32,
    /// Border-charged physical section height.
    pub height: f32,
}
impl TableSection {
    /// View the complete original table without a continuation translation.
    pub fn whole(rows: &[crate::TableRowLayout], rule: f32) -> Self {
        Self {
            original_rows: 0..rows.len(),
            source_top: 0.0,
            fragment_top: 0.0,
            height: table_grid_bottom(rows, rule),
        }
    }
    /// Translate an original table y into this destination fragment.
    pub fn source_y(&self, original: f32) -> f32 {
        self.fragment_top + original - self.source_top
    }
    /// Invert this fragment translation back to original table y.
    pub fn original_y(&self, fragment: f32) -> f32 {
        self.source_top + fragment - self.fragment_top
    }
    /// Project an original local rectangle through a prepared column and zoom.
    pub fn project<S: Copy>(
        &self,
        column: Point<S>,
        slice_top: f32,
        indent: f32,
        rect: Rect<Local>,
        zoom: f32,
    ) -> Rect<S> {
        Rect {
            origin: Point::new(
                column.x + (indent + rect.origin.x) * zoom,
                column.y + slice_top + self.source_y(rect.origin.y) * zoom,
            ),
            size: Size {
                width: rect.size.width * zoom,
                height: rect.size.height * zoom,
            },
        }
    }
}

/// At most two accepted sections in paint order, retaining unique original assignments.
pub fn table_sections_for_fragment(
    entry: &BlockLayout,
    view: &impl TableFragmentView,
) -> core::iter::Flatten<core::array::IntoIter<Option<TableSection>, 2>> {
    let rule = entry.table_rule;
    let sections = match (&entry.kind, view.original_rows()) {
        (BlockLayoutKind::Table(rows), Some(assigned)) => {
            let end = assigned.end.min(rows.len());
            let start = assigned.start.min(end);
            let source_top = rows.get(start).map_or(0.0, |row| row.top - rule);
            let prefix = view
                .repeated_rows()
                .filter(|prefix| {
                    prefix.start == 0 && prefix.end > 0 && prefix.end <= start && start < end
                })
                .and_then(|prefix| {
                    rows.get(prefix.end - 1).map(|last| {
                        let top = rows[0].top - rule;
                        TableSection {
                            original_rows: prefix.clone(),
                            source_top: top,
                            fragment_top: 0.0,
                            height: last.top + last.height + rule - top,
                        }
                    })
                });
            let fragment_top = prefix.as_ref().map_or(0.0, |prefix| prefix.height - rule);
            let height = rows
                .get(end.wrapping_sub(1))
                .filter(|_| start < end)
                .map_or(0.0, |last| last.top + last.height + rule - source_top);
            [
                prefix,
                Some(TableSection {
                    original_rows: start..end,
                    source_top,
                    fragment_top,
                    height,
                }),
            ]
        }
        _ => [None, None],
    };
    sections.into_iter().flatten()
}
