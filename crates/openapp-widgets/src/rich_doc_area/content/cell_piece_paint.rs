//! One native cell source/window painter shared by committed and live content.
use super::*;
use crate::rich_doc_area::cell_row_projection::CellProjection;
use crate::rich_doc_area::preedit_cache::PreparedPreeditParagraph;

pub(super) struct PiecePaint<'a> {
    pub(super) spelling: Option<(&'a [openapp_text::MisspelledSpan], usize)>,
    pub(super) cell: CellProjection<'a>,
    pub(super) table: Point<Committed>,
    pub(super) parent_clip: Rect<Committed>,
    pub(super) slot: Rect<Committed>,
    pub(super) block: usize,
    pub(super) overlay: bool,
    pub(super) preedit: Option<&'a PreparedPreeditParagraph>,
    pub(super) clip_to_row: bool,
}

pub(super) fn paint_cell_piece(
    ctx: &mut PaintCtx<'_>,
    frame: PiecePaint<'_>,
    inputs: &ContentPaintInputs<'_>,
) {
    let cell = frame.cell;
    let addr = cell.addr;
    let source = cell.source;
    let editing = inputs.in_cell_edit.map(|(addr, _)| addr);
    let selection = inputs
        .in_cell_edit
        .and_then(|(_, selection)| selection)
        .filter(|_| frame.overlay && editing == Some(addr));
    let highlighted = frame.overlay
        && selection.is_none()
        && (editing == Some(addr)
            || (editing.is_none()
                && inputs
                    .cell_selection
                    .is_some_and(|selected| selected.contains(addr))));
    if highlighted {
        ctx.painter
            .fill_rect(frame.slot, &Paint::Solid(inputs.theme.selection));
    }
    let find = inputs
        .find_cell_band
        .filter(|(block, row, column, _, _)| {
            frame.overlay && *block == frame.block && *row == addr.row && *column == addr.col
        })
        .map(|(_, _, _, lo, hi)| (lo, hi));
    let byte_map = frame
        .preedit
        .and_then(PreparedPreeditParagraph::cell_byte_map);
    // Source bands exclude the inserted marked string. Its own underline is
    // emitted from the same accepted paragraph, not a second delta-y overlay.
    let current_ranges = |range: Option<(usize, usize)>| {
        range.map_or([None, None], |(lo, hi)| {
            byte_map.map_or_else(|| [Some(lo..hi), None], |map| map.current_ranges(lo..hi))
        })
    };
    let selected = current_ranges(selection);
    let found = current_ranges(find);
    for projection in cell.paragraphs() {
        let clip = if frame.clip_to_row {
            let Some(clip) = projection.physical_clip(frame.parent_clip, frame.table, 1.0) else {
                continue;
            };
            Some(clip)
        } else {
            None
        };
        let paragraph = &source.paras[projection.paragraph];
        let flat_start = source.paras[..projection.paragraph]
            .iter()
            .map(|paragraph| paragraph.shaped.text_byte_len() + 1)
            .sum::<usize>();
        let len = paragraph.shaped.text_byte_len();
        let local_ranges = |ranges: &[Option<core::ops::Range<usize>>; 2]| {
            ranges
                .iter()
                .flatten()
                .filter_map(|range| {
                    let lo = range.start.saturating_sub(flat_start).min(len);
                    let hi = range.end.saturating_sub(flat_start).min(len);
                    (lo < hi).then_some(lo..hi)
                })
                .collect::<Vec<_>>()
        };
        let selection = local_ranges(&selected);
        let origin = Point::new(
            frame.table.x + projection.origin.x,
            frame.table.y + projection.origin.y,
        );
        ctx.painter.save();
        if let Some(clip) = clip {
            ctx.painter.clip_rect(clip);
        }
        for range in &selection {
            crate::editor::paint_editing_layers(
                ctx,
                crate::editor::EditingLayer::Selection(
                    &paragraph.shaped,
                    range.clone(),
                    origin,
                    inputs.theme.selection,
                ),
            );
        }
        for range in local_ranges(&found) {
            crate::editor::paint_editing_layers(
                ctx,
                crate::editor::EditingLayer::Band(
                    &paragraph.shaped,
                    range,
                    origin,
                    inputs.theme.find_highlight,
                ),
            );
        }
        if projection.includes_marker() {
            paint_list_marker(
                ctx,
                paragraph.marker.as_ref(),
                Point::new(
                    paragraph_marker_x(
                        frame.table.x + source.display_x() + source.content_insets().left,
                        paragraph.marker_origin_x(),
                    ),
                    origin.y,
                ),
            );
        }
        paint_native_lines(ctx, projection.shaped, origin, projection.lines.clone());
        paint_links_in_range(
            ctx,
            projection.shaped,
            origin,
            inputs
                .resources
                .cell_links(addr.row as usize, addr.col as usize, projection.paragraph),
            Some(projection.bytes.clone()),
        );
        let objects = inputs.resources.cell_objects(
            addr.row as usize,
            addr.col as usize,
            projection.paragraph,
        );
        // Membership gates callbacks independently of raster clipping, even
        // for a resource owner containing a union of several physical pages.
        let included = objects.iter().filter(|object| {
            paragraph
                .object_bytes
                .get(object.ordinal)
                .is_some_and(|byte| projection.owns_object_byte(*byte))
        });
        let outline_selection = (selection.len() == 1).then(|| selection[0].clone());
        let _ = paint_object_placeholders(
            ctx,
            origin,
            inputs,
            included,
            projection.shaped,
            outline_selection,
            false,
        );
        if let Some(prepared) = frame.preedit {
            let crate::rich_doc_area::preedit_cache::PreparedPreeditScope::Cell(current) =
                &prepared.scope
            else {
                unreachable!("cell painter accepts only a prepared cell")
            };
            if projection.paragraph == current.paragraph {
                crate::editor::paint_editing_layers(
                    ctx,
                    crate::editor::EditingLayer::Preedit(
                        projection.shaped,
                        origin,
                        prepared.byte_map.marked_range(),
                        inputs.theme.foreground,
                    ),
                );
            }
        }
        if frame.preedit.is_none() {
            if let Some((spans, start)) = frame.spelling {
                super::paint_spelling(
                    ctx,
                    projection.shaped,
                    origin,
                    spans,
                    start + flat_start,
                    inputs.theme.background,
                );
            }
        }
        ctx.painter.restore();
    }
}
