//! Original-row sections and a query-scoped physical presentation choice.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TableOccurrence {
    pub(super) table: BlockId,
    pub(super) row: openapp_text::RowId,
    pub(super) page: usize,
    pub(super) column: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TablePresentation {
    pub(super) table: BlockId,
    pub(super) row: usize,
    pub(super) page: usize,
    pub(super) column: u32,
}
/// A copied current choice beside the SAME immutable cached geometry Rc.
/// No mutable presentation state lives in the geometry cache.
pub(super) struct PagedView<S = Committed> {
    pub(super) geometry: Rc<PagedGeometry<S>>,
    pub(super) occurrence: Option<TablePresentation>,
}
impl<S> std::ops::Deref for PagedView<S> {
    type Target = PagedGeometry<S>;
    fn deref(&self) -> &Self::Target {
        &self.geometry
    }
}
impl<S: Copy> PagedView<S> {
    pub(super) fn table_projection_for_row(
        &self,
        entry: &BlockLayout,
        row: usize,
    ) -> Option<(&PagedSlice, TableSection)> {
        let preferred = self
            .occurrence
            .filter(|at| at.table == entry.id && at.row == row)
            .and_then(|at| {
                self.pages.get(at.page)?.slices.iter().find(|slice| {
                    slice.column == at.column
                        && self
                            .primary
                            .get(&entry.id)
                            .is_some_and(|first| first.block_index == slice.block_index)
                        && slice
                            .table_sections(entry)
                            .any(|section| section.original_rows.contains(&row))
                })
            });
        let slice = preferred.or_else(|| self.geometry.table_fragment_for_row(entry, row))?;
        let section = slice
            .table_sections(entry)
            .find(|section| section.original_rows.contains(&row))?;
        Some((slice, section))
    }
}
pub(super) use openapp_text::doc_page_layout::TableSection;
impl openapp_text::doc_page_layout::TableFragmentView for PagedSlice {
    fn original_rows(&self) -> Option<&std::ops::Range<usize>> {
        self.table_rows.as_ref()
    }
    fn repeated_rows(&self) -> Option<&std::ops::Range<usize>> {
        self.repeated_table_rows.as_ref()
    }
    fn cell_pieces(&self) -> Option<&[openapp_text::doc_page_layout::TableRowPiece]> {
        self.table_pieces.as_deref()
    }
}
impl PagedSlice {
    /// At most two actual sections in paint order. Original assignments stay unique.
    pub(super) fn table_sections(
        &self,
        entry: &BlockLayout,
    ) -> impl DoubleEndedIterator<Item = TableSection> {
        openapp_text::doc_page_layout::table_sections_for_fragment(self.entry(entry), self)
    }
    /// Shared borders use the later painted body section; raw drag points
    /// outside the fragment retain an unclamped nearest-section inverse.
    pub(super) fn table_section_at(&self, entry: &BlockLayout, y: f32) -> Option<TableSection> {
        self.table_sections(entry)
            .rev()
            .find(|section| y >= section.fragment_top && y <= section.fragment_top + section.height)
            .or_else(|| {
                if y < 0.0 {
                    self.table_sections(entry).next()
                } else {
                    self.table_sections(entry).next_back()
                }
            })
    }
    pub(super) fn table_overlay_at(
        &self,
        entry: &BlockLayout,
        row: usize,
        preferred: Option<TablePresentation>,
    ) -> bool {
        if let Some(at) = preferred.filter(|at| at.table == entry.id && at.row == row) {
            at.page == self.page && at.column == self.column
        } else {
            self.table_rows
                .as_ref()
                .is_some_and(|rows| rows.contains(&row))
                || self.table_pieces.as_ref().is_some_and(|pieces| {
                    pieces
                        .iter()
                        .any(|piece| piece.cells.iter().any(|cell| cell.cell.row as usize == row))
                })
        }
    }
}
