//! Exact accepted native identity in the shared preedit key.
use super::*;
use std::rc::Weak;

struct NativeParagraph(Weak<LaidOutParagraph>);
impl PartialEq for NativeParagraph {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.0, &other.0)
    }
}
#[derive(PartialEq)]
struct ParagraphIdentity {
    native: NativeParagraph,
    origin: [u32; 2],
    transition: openapp_text::PreparedParagraphTransition,
    marker: Option<(String, NativeParagraph)>,
    objects: Vec<openapp_text::ObjectId>,
    object_bytes: Vec<usize>,
}
#[derive(PartialEq)]
struct FixedGeometry {
    page: usize,
    column: u32,
    column_rect: [u32; 4],
    placement: [u32; 4],
    native_lines: (usize, usize),
    source_start: usize,
    paper: [u32; 2],
    native: Vec<NativeParagraph>,
    body: Option<std::ops::Range<usize>>,
    prefix: Option<std::ops::Range<usize>>,
    row_piece: Option<openapp_text::doc_page_layout::TableRowPiece>,
}
fn capture_slice(
    page: usize,
    assignment: &openapp_text::PageAssignment,
    slice: &openapp_text::doc_page_layout::BlockSlice,
    top: f32,
    native: Vec<NativeParagraph>,
    row_piece: Option<openapp_text::doc_page_layout::TableRowPiece>,
) -> Option<FixedGeometry> {
    let column = assignment.slice_column_rect(slice)?;
    Some(FixedGeometry {
        page,
        column: slice.column,
        column_rect: [
            column.origin.x.to_bits(),
            column.origin.y.to_bits(),
            column.size.width.to_bits(),
            column.size.height.to_bits(),
        ],
        placement: [
            top.to_bits(),
            slice.leading.to_bits(),
            slice.trailing.to_bits(),
            slice.height.to_bits(),
        ],
        native_lines: (slice.first_line, slice.line_count),
        source_start: slice.source_start,
        paper: [
            assignment.page_setup().page_width.to_bits(),
            assignment.page_setup().page_height.to_bits(),
        ],
        native,
        body: slice.table_rows.clone(),
        prefix: slice.repeated_table_rows.clone(),
        row_piece,
    })
}

/// Exact common page/column/window identity; native paragraph selection and
/// cell membership remain the caller's specialized policy.
fn capture_saturated(
    generation: Option<u64>,
    pages: &RefCell<DocPageLayout>,
    entry: &BlockLayout,
    mut contents: impl FnMut(
        &openapp_text::PageAssignment,
        &openapp_text::doc_page_layout::BlockSlice,
    ) -> Result<
        Option<(
            Vec<NativeParagraph>,
            Option<openapp_text::doc_page_layout::TableRowPiece>,
        )>,
        (),
    >,
) -> Option<Vec<FixedGeometry>> {
    if generation != Some(u64::MAX) {
        return Some(Vec::new());
    }
    let pages = pages.borrow();
    if pages.preparation_error().is_some() {
        return None;
    }
    let mut result = Vec::new();
    for (page, assignment) in pages.pages().iter().enumerate() {
        for (slice, top) in assignment
            .placed_slices()
            .filter(|(slice, _)| slice.block == entry.id)
        {
            let Some((native, row_piece)) = contents(assignment, slice).ok()? else {
                continue;
            };
            result.push(capture_slice(
                page, assignment, slice, top, native, row_piece,
            )?);
        }
    }
    (!result.is_empty()).then_some(result)
}
#[derive(PartialEq)]
pub(super) struct CurrentCellIdentity {
    block: BlockId,
    addr: CellAddr,
    entry: [u32; 2],
    row: [u32; 2],
    cell: [u32; 4],
    span: Option<[u32; 8]>,
    props: openapp_text::DocCellProps,
    paragraphs: Vec<ParagraphIdentity>,
    // Normal paged equality uses the existing accepted generation. If it is
    // saturated, exact actual public column/placement/row receipts supplement
    // it; equality of MAX is never used as an external freshness proof.
    saturated_geometry: Vec<FixedGeometry>,
}
impl RichDocAreaHandle {
    /// Pure read of actual accepted native publications; never native sync,
    /// shape, measure, style folding, pagination or a new geometry clock.
    pub(super) fn current_cell_native_identity(
        &self,
        block: usize,
        addr: CellAddr,
        generation: Option<u64>,
    ) -> Option<CurrentCellIdentity> {
        let index = self.index.borrow();
        let entry = index.entries().get(block)?;
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return None;
        };
        let row = rows.get(addr.row as usize)?;
        let cell = row.cells.get(addr.col as usize)?;
        let paragraphs =
            cell.paras
                .iter()
                .map(|paragraph| ParagraphIdentity {
                    native: NativeParagraph(Rc::downgrade(&paragraph.shaped)),
                    origin: [paragraph.y.to_bits(), paragraph.indent.to_bits()],
                    transition: paragraph.transition,
                    marker: paragraph.marker.as_ref().map(|(text, native)| {
                        (text.clone(), NativeParagraph(Rc::downgrade(native)))
                    }),
                    objects: paragraph.object_ids.clone(),
                    object_bytes: paragraph.object_bytes.clone(),
                })
                .collect();
        let saturated_geometry =
            capture_saturated(generation, &self.page_layout, entry, |assignment, slice| {
                let wanted = addr.row as usize;
                if !slice.table_pieces.as_ref().is_some_and(|pieces| {
                    pieces
                        .iter()
                        .any(|piece| piece.cells.iter().any(|cell| cell.cell == addr))
                }) && !slice
                    .table_rows
                    .as_ref()
                    .is_some_and(|rows| rows.contains(&wanted))
                    && !slice
                        .repeated_table_rows
                        .as_ref()
                        .is_some_and(|rows| rows.contains(&wanted))
                {
                    return Ok(None);
                }
                let BlockLayoutKind::Table(rows) =
                    &assignment.prepared_layout(slice).unwrap_or(entry).kind
                else {
                    return Err(());
                };
                let cell = rows
                    .get(addr.row as usize)
                    .and_then(|row| row.cells.get(addr.col as usize))
                    .ok_or(())?;
                Ok(Some((
                    cell.paras
                        .iter()
                        .map(|paragraph| NativeParagraph(Rc::downgrade(&paragraph.shaped)))
                        .collect(),
                    slice.table_pieces.as_ref().and_then(|pieces| {
                        pieces
                            .iter()
                            .find(|piece| piece.cells.iter().any(|cell| cell.cell == addr))
                            .cloned()
                    }),
                )))
            })?;
        Some(CurrentCellIdentity {
            block: entry.id,
            addr,
            entry: [entry.y.to_bits(), entry.indent.to_bits()],
            row: [row.top.to_bits(), row.height.to_bits()],
            cell: [
                cell.x.to_bits(),
                cell.width.to_bits(),
                cell.content_height.to_bits(),
                cell.content_origin.to_bits(),
            ],
            span: cell.span.map(|span| {
                [
                    span.anchor.row,
                    span.anchor.col,
                    span.rows,
                    span.cols,
                    u32::from(span.covered),
                    span.x.to_bits(),
                    span.width.to_bits(),
                    span.height.to_bits(),
                ]
            }),
            props: cell.props,
            paragraphs,
            saturated_geometry,
        })
    }
}

/// Exact body native publication in the SAME existing preedit cache key.
/// A reused source version/MAX generation cannot stand in for actual geometry.
#[derive(PartialEq)]
pub(super) struct CurrentBodyNativeIdentity {
    block: BlockId,
    native: NativeParagraph,
    origin: [u32; 3],
    transition: openapp_text::PreparedParagraphTransition,
    marker: Option<(String, NativeParagraph)>,
    objects: Vec<openapp_text::ObjectId>,
    layout: [u32; 2],
    saturated_geometry: Vec<FixedGeometry>,
}
impl RichDocAreaHandle {
    pub(super) fn current_body_native_identity(
        &self,
        block: usize,
        generation: Option<u64>,
    ) -> Option<CurrentBodyNativeIdentity> {
        let index = self.index.borrow();
        let entry = index.entries().get(block)?;
        let native = entry.shaped()?;
        let saturated_geometry =
            capture_saturated(generation, &self.page_layout, entry, |assignment, slice| {
                Ok(Some((
                    assignment
                        .prepared_layout(slice)
                        .unwrap_or(entry)
                        .shaped()
                        .map(|shape| vec![NativeParagraph(Rc::downgrade(shape))])
                        .unwrap_or_default(),
                    None,
                )))
            })?;
        Some(CurrentBodyNativeIdentity {
            block: entry.id,
            native: NativeParagraph(Rc::downgrade(native)),
            origin: [
                entry.y.to_bits(),
                entry.height.to_bits(),
                entry.indent.to_bits(),
            ],
            transition: entry.transition,
            marker: entry
                .marker
                .as_ref()
                .map(|(text, native)| (text.clone(), NativeParagraph(Rc::downgrade(native)))),
            objects: entry.object_ids.clone(),
            layout: [index.layout_width().to_bits(), index.block_gap().to_bits()],
            saturated_geometry,
        })
    }
}

#[cfg(test)]
mod capture_tests {
    use super::*;
    fn prepare() -> (DocLayoutIndex, RefCell<DocPageLayout>) {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "é🙂 native source");
        let mut index = DocLayoutIndex::new();
        index.relayout_with_renderers(
            &model,
            &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            model.page_setup().column_width(),
            None,
            None,
        );
        let mut pages = DocPageLayout::new();
        pages.try_paginate(&index, model.page_setup()).unwrap();
        (index, RefCell::new(pages))
    }
    fn capture(index: &DocLayoutIndex, pages: &RefCell<DocPageLayout>) -> Vec<FixedGeometry> {
        let entry = &index.entries()[0];
        capture_saturated(Some(u64::MAX), pages, entry, |assignment, slice| {
            let shape = assignment
                .prepared_layout(slice)
                .unwrap_or(entry)
                .shaped()
                .unwrap();
            Ok(Some((vec![NativeParagraph(Rc::downgrade(shape))], None)))
        })
        .unwrap()
    }
    #[test]
    fn saturated_identity_tracks_native_pointer_placement_and_source_window() {
        crate::test_worker::on_main(|| {
            let (index, pages) = prepare();
            let baseline = capture(&index, &pages);
            assert!(baseline == capture(&index, &pages));
            let mut assignment = pages.borrow().pages()[0].clone();
            let shape = index.entries()[0].shaped().unwrap();
            let receipt = |assignment: &openapp_text::PageAssignment, top| {
                capture_slice(
                    0,
                    assignment,
                    &assignment.slices[0],
                    top,
                    vec![NativeParagraph(Rc::downgrade(shape))],
                    None,
                )
                .unwrap()
            };
            let first = receipt(&assignment, 0.0);
            let detached = assignment.slices[0].clone();
            assert!(
                capture_slice(
                    0,
                    &assignment,
                    &detached,
                    0.0,
                    vec![NativeParagraph(Rc::downgrade(shape))],
                    None
                )
                .is_none(),
                "detached slices are not accepted page receipts"
            );
            assignment.slices[0].source_start += 1;
            assert!(
                first != receipt(&assignment, 0.0),
                "source byte windows invalidate even at MAX"
            );
            assignment.slices[0].source_start -= 1;
            assert!(
                first != receipt(&assignment, 1.0),
                "actual placement invalidates even at MAX"
            );
            let (other_index, other_pages) = prepare();
            assert!(
                baseline != capture(&other_index, &other_pages),
                "identical metrics cannot replace native paragraph identity"
            );
        });
    }
    #[test]
    fn ordinary_generation_does_not_borrow_page_layout_or_require_receipts() {
        crate::test_worker::on_main(|| {
            let (index, pages) = prepare();
            let _busy = pages.borrow_mut();
            let result = capture_saturated(Some(7), &pages, &index.entries()[0], |_, _| {
                panic!("ordinary generation")
            });
            assert!(result.is_some_and(|result| result.is_empty()));
        });
    }
}
