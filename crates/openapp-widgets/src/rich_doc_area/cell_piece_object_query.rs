//! Inverse object placement through the same native window projection.
use super::cell_piece_projection::CellParagraphProjection;
use super::cell_row_projection::CellRowProjections;
use super::current_cell_overlay::PreparedCurrentCell;
use super::*;

/// Original cell/paragraph/object ordinal with its complete committed-view slot.
type CellPlaceholderPlacement = (CellAddr, usize, usize, Rect<Committed>);

impl DocViewTransform<Committed> {
    /// Outer None preserves the existing continuous/whole committed path.
    /// Some(None) is a real physical/native source-window rejection and may
    /// never fall back to a whole original cell or another page's hidden tail.
    pub(super) fn cell_piece_placeholder_at(
        &self,
        entry: &BlockLayout,
        pos: Point<Committed>,
        current: Option<&PreparedCurrentCell>,
    ) -> Option<Option<CellPlaceholderPlacement>> {
        let Self::Paged(geometry) = self else {
            let current = current.filter(|current| current.block == entry.id)?;
            if !self.bounds().contains(pos) {
                return Some(None);
            }
            let BlockLayoutKind::Table(rows) = &entry.kind else {
                return Some(None);
            };
            let origin = self.entry_window_origin(entry);
            for row in CellRowProjections::whole(rows, entry.table_rule)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
            {
                for cell in row.cells().collect::<Vec<_>>().into_iter().rev() {
                    let original = cell.source;
                    let cell = if cell.addr == current.addr {
                        cell.with_source(&current.cell, None)
                    } else {
                        cell
                    };
                    for projection in cell.paragraphs().collect::<Vec<_>>().into_iter().rev() {
                        for (ordinal, native) in projection
                            .shaped
                            .authored_placeholder_rects()
                            .into_iter()
                            .enumerate()
                            .rev()
                        {
                            let Some(native) = native else {
                                continue;
                            };
                            let rectangle = projection.to_view(origin, 0.0, 0.0, native, 1.0);
                            if rectangle.contains(pos) {
                                let id = cell
                                    .source
                                    .paras
                                    .get(projection.paragraph)?
                                    .object_ids
                                    .get(ordinal)?;
                                let original_ordinal = original
                                    .paras
                                    .get(projection.paragraph)?
                                    .object_ids
                                    .iter()
                                    .position(|source| source == id)?;
                                return Some(Some((
                                    cell.addr,
                                    projection.paragraph,
                                    original_ordinal,
                                    rectangle,
                                )));
                            }
                        }
                    }
                    let slot = cell.slot();
                    let slot = Rect::new(
                        origin.x + slot.origin.x,
                        origin.y + slot.origin.y,
                        slot.size.width,
                        slot.size.height,
                    );
                    if cell.source.props.fill.is_some_and(|color| color.a() == 255)
                        && slot.contains(pos)
                    {
                        return Some(None);
                    }
                }
            }
            return Some(None);
        };
        let block = geometry.primary.get(&entry.id)?.block_index;
        let current =
            current.filter(|current| current.block == entry.id && !current.placements.is_empty());
        if current.is_none()
            && !geometry
                .pages
                .iter()
                .flat_map(|page| &page.slices)
                .any(|slice| slice.block_index == block && slice.table_pieces.is_some())
        {
            return None;
        }
        if !self.bounds().contains(pos) {
            return Some(None);
        }
        let Some((page, _)) = geometry.page_at_window(pos) else {
            return Some(None);
        };

        for slice in geometry.pages[page]
            .slices
            .iter()
            .rev()
            .filter(|slice| slice.block_index == block)
        {
            let Some(column) = geometry.slice_window_origin(slice) else {
                continue;
            };
            let Some(column_rect) = Some(slice.column_rect) else {
                continue;
            };
            let parent = Rect::new(
                column.x,
                column.y + slice.col_top,
                column_rect.size.width,
                slice.height,
            );
            if !parent.contains(pos) {
                continue;
            }
            let Some(rows) = slice.cell_rows(entry) else {
                return Some(None);
            };
            // Match actual reverse row/cell/paragraph/object paint order,
            // retaining full callback bounds even when ink admission is clipped.
            for row in rows.collect::<Vec<_>>().into_iter().rev() {
                for cell in row.cells().collect::<Vec<_>>().into_iter().rev() {
                    let preview = current.filter(|current| {
                        current.addr == cell.addr
                            && slice.table_overlay_at(
                                entry,
                                cell.addr.row as usize,
                                geometry.occurrence,
                            )
                    });
                    let (source, projections) = if let Some(current) = preview {
                        let Some(place) = current.at(page, slice.column) else {
                            return Some(None);
                        };
                        let projections = place
                            .paragraphs
                            .iter()
                            .map(|window| {
                                CellParagraphProjection::piece(
                                    &place.cell,
                                    place.row_top,
                                    place.row_height,
                                    window,
                                )
                            })
                            .collect::<Option<Vec<_>>>();
                        let Some(projections) = projections else {
                            return Some(None);
                        };
                        (&place.cell, projections)
                    } else {
                        (cell.source, cell.paragraphs().collect::<Vec<_>>())
                    };
                    let table = Point::new(
                        column.x + entry.indent * geometry.zoom,
                        column.y + slice.col_top,
                    );
                    for projection in projections.into_iter().rev() {
                        // Whole committed copies retain the paint path's parent
                        // clip, including object ink which extends into padding.
                        if preview.is_some() || cell.windowed() {
                            let Some(clip) = projection.physical_clip(parent, table, geometry.zoom)
                            else {
                                continue;
                            };
                            if !clip.contains(pos) {
                                continue;
                            }
                        }
                        let Some(paragraph) = source.paras.get(projection.paragraph) else {
                            return Some(None);
                        };

                        for (ordinal, native) in projection
                            .shaped
                            .authored_placeholder_rects()
                            .into_iter()
                            .enumerate()
                            .rev()
                        {
                            let Some(native) = native else {
                                continue;
                            };
                            // Source membership precedes native box overlap.
                            // Original ordinals never compact across windows.
                            if paragraph
                                .object_bytes
                                .get(ordinal)
                                .is_none_or(|byte| !projection.owns_object_byte(*byte))
                            {
                                continue;
                            }
                            let full = projection.to_view(
                                column,
                                slice.col_top,
                                entry.indent,
                                native,
                                geometry.zoom,
                            );
                            if full.contains(pos) {
                                let id = paragraph.object_ids.get(ordinal)?;
                                let BlockLayoutKind::Table(originals) = &entry.kind else {
                                    return Some(None);
                                };
                                let ordinal = originals
                                    .get(cell.addr.row as usize)?
                                    .cells
                                    .get(cell.addr.col as usize)?
                                    .paras
                                    .get(projection.paragraph)?
                                    .object_ids
                                    .iter()
                                    .position(|original| original == id)?;
                                return Some(Some((
                                    cell.addr,
                                    projection.paragraph,
                                    ordinal,
                                    full,
                                )));
                            }
                        }
                    }
                    let slot = cell.slot();
                    let slot = Rect::new(
                        table.x + slot.origin.x * geometry.zoom,
                        table.y + slot.origin.y * geometry.zoom,
                        slot.size.width * geometry.zoom,
                        slot.size.height * geometry.zoom,
                    );
                    if source.props.fill.is_some_and(|color| color.a() == 255) && slot.contains(pos)
                    {
                        return Some(None);
                    }
                }
            }
        }
        Some(None)
    }
}
