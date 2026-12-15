//! Prepared authored edges, sharing native and immutable snapshot table paint.
use super::*;
#[path = "span_borders.rs"]
mod span_borders;
use crate::rich_doc_area::cell_row_projection::CellRowProjection;
use openapp_text::{DocCellBorder, DocCellBorders, DocCellSide, TableCellLayout, TableRowLayout};

// Inputs have passed the model's one normalization boundary. Equal widths
// choose the physically upper/left input, independent of logical RTL order.
fn collapse(first: DocCellBorder, second: DocCellBorder) -> DocCellBorder {
    match (first, second) {
        (
            a @ DocCellBorder::Solid { width: aw, .. },
            b @ DocCellBorder::Solid { width: bw, .. },
        ) => {
            if aw >= bw {
                a
            } else {
                b
            }
        }
        (solid @ DocCellBorder::Solid { .. }, _) | (_, solid @ DocCellBorder::Solid { .. }) => {
            solid
        }
        (DocCellBorder::None, _) | (_, DocCellBorder::None) => DocCellBorder::None,
        (DocCellBorder::Inherit, DocCellBorder::Inherit) => DocCellBorder::Inherit,
    }
}

pub(super) fn has_authored_edges(
    rows: &[TableRowLayout],
    visible: &[CellRowProjection<'_>],
) -> bool {
    visible.iter().any(|piece| {
        rows[piece.row].cells.iter().any(|cell| {
            cell.props.borders != DocCellBorders::default()
                || !cell.border_segments.is_empty()
                || cell.spacing != openapp_geo::Insets::default()
        })
    })
}

enum Outer {
    Top,
    Bottom,
    Left,
    Right,
}
struct Edge {
    legacy: Rect<Committed>,
    horizontal: bool,
    border: DocCellBorder,
    outer: Option<Outer>,
}
fn paint_edge(ctx: &mut impl BorderInk, edge: Edge, grid: Rect<Committed>, rule: Color) {
    let (color, width) = match edge.border {
        DocCellBorder::None => return,
        DocCellBorder::Inherit => {
            ctx.fill_rect(edge.legacy, &Paint::Solid(rule));
            return;
        }
        DocCellBorder::Solid { color, width } => (color, width),
    };
    let mut rect = edge.legacy;
    if edge.horizontal {
        rect.origin.y += (rect.size.height - width) * 0.5;
        rect.size.height = width;
    } else {
        rect.origin.x += (rect.size.width - width) * 0.5;
        rect.size.width = width;
    }
    match edge.outer {
        Some(Outer::Top) => rect.origin.y = grid.origin.y,
        Some(Outer::Bottom) => rect.origin.y = grid.origin.y + grid.size.height - width,
        Some(Outer::Left) => rect.origin.x = grid.origin.x,
        Some(Outer::Right) => rect.origin.x = grid.origin.x + grid.size.width - width,
        None => {}
    }
    // Authored thickness remains cosmetic inside existing allocated geometry.
    // It changes neither wrap nor the border/padding/row height accounting.
    let left = rect.origin.x.max(grid.origin.x);
    let top = rect.origin.y.max(grid.origin.y);
    let right = (rect.origin.x + rect.size.width).min(grid.origin.x + grid.size.width);
    let bottom = (rect.origin.y + rect.size.height).min(grid.origin.y + grid.size.height);
    if right > left && bottom > top {
        ctx.fill_rect(
            Rect::new(left, top, right - left, bottom - top),
            &Paint::Solid(color),
        );
    }
}

pub(in crate::rich_doc_area) struct BorderFrame<'a> {
    pub(in crate::rich_doc_area) rows: &'a [TableRowLayout],
    pub(in crate::rich_doc_area) visible: &'a [CellRowProjection<'a>],
    pub(in crate::rich_doc_area) origin: Point<Committed>,
    pub(in crate::rich_doc_area) grid_left: f32,
    pub(in crate::rich_doc_area) width: f32,
    pub(in crate::rich_doc_area) height: f32,
    pub(in crate::rich_doc_area) fragmented: bool,
    pub(in crate::rich_doc_area) rule: Color,
    /// The grid-line width the rows were laid out with ([`openapp_text::BlockLayout::table_rule`]).
    pub(in crate::rich_doc_area) rule_width: f32,
}

// Ordinary cells cover exactly one original unit per side. Keep their existing
// paint order/bands when whole-cell decoration is present, resolving explicit
// receipts before the SAME collapsed-edge policy used by merged rectangles.
fn policy(cell: &TableCellLayout, side: DocCellSide) -> (DocCellBorder, bool) {
    if let Some(segment) = cell
        .border_segments
        .iter()
        .find(|segment| !segment.fallback_cut && segment.side == side)
    {
        return (segment.border, true);
    }
    let b = cell.props.borders;
    (
        match side {
            DocCellSide::Top => b.top,
            DocCellSide::Bottom => b.bottom,
            DocCellSide::Left => b.left,
            DocCellSide::Right => b.right,
        },
        false,
    )
}
fn projected_policy(
    cell: crate::rich_doc_area::cell_row_projection::CellProjection<'_>,
    side: DocCellSide,
) -> (DocCellBorder, bool) {
    let original = policy(cell.source, side);
    if original.1 {
        return original;
    }
    let (first, last) = cell.source_edges();
    if ((side == DocCellSide::Top && !first) || (side == DocCellSide::Bottom && !last))
        && cell
            .source
            .border_segments
            .iter()
            .any(|segment| segment.fallback_cut && segment.side == side)
    {
        (DocCellBorder::None, false)
    } else {
        original
    }
}
fn pair(first: (DocCellBorder, bool), second: (DocCellBorder, bool)) -> DocCellBorder {
    match (first.1, second.1) {
        (true, false) => first.0,
        (false, true) => second.0,
        _ => collapse(first.0, second.0),
    }
}

pub(super) fn paint_authored_edges(ctx: &mut PaintCtx<'_>, frame: BorderFrame<'_>) {
    emit_authored_edges(ctx, frame)
}
pub(in crate::rich_doc_area) fn emit_authored_edges(
    ctx: &mut impl BorderInk,
    frame: BorderFrame<'_>,
) {
    if frame
        .visible
        .iter()
        .flat_map(|row| row.cells())
        .any(|cell| {
            cell.source.span.is_some() || cell.source.spacing != openapp_geo::Insets::default()
        })
        || frame
            .visible
            .iter()
            .flat_map(|row| row.cells())
            .all(|cell| cell.source.props.borders == DocCellBorders::default())
    {
        span_borders::paint(ctx, frame);
        return;
    }
    let grid = Rect::new(
        frame.origin.x + frame.grid_left,
        frame.origin.y,
        frame.width,
        frame.height,
    );
    // This physical sequence is also the true repeated-prefix/body adjacency;
    // original row ordinal adjacency is deliberately not consulted at seams.
    // The paginator owns physical row heights and original identities. Reuse
    // its borrowed projection for repeated prefixes, whole rows and row pieces;
    // no original full-row height may stretch a continuation's side edges.
    let visible = frame.visible;
    // Preserve the exact original stroke (including its corner raster) when
    // only an interior edge is authored. Four flat side rectangles omit the
    // outside quarter of each inherited miter corner.
    let inherited_outline = visible.iter().enumerate().all(|(index, piece)| {
        let cells = &frame.rows[piece.row].cells;
        let left = cells.iter().min_by(|a, b| a.x.total_cmp(&b.x));
        let right = cells
            .iter()
            .max_by(|a, b| (a.x + a.width).total_cmp(&(b.x + b.width)));
        (index != 0
            || cells
                .iter()
                .all(|cell| matches!(policy(cell, DocCellSide::Top).0, DocCellBorder::Inherit)))
            && (index + 1 != visible.len()
                || cells.iter().all(|cell| {
                    matches!(policy(cell, DocCellSide::Bottom).0, DocCellBorder::Inherit)
                }))
            && left.is_none_or(|cell| {
                matches!(policy(cell, DocCellSide::Left).0, DocCellBorder::Inherit)
            })
            && right.is_none_or(|cell| {
                matches!(policy(cell, DocCellSide::Right).0, DocCellBorder::Inherit)
            })
    });
    let inset = if frame.fragmented {
        frame.rule_width * 0.5
    } else {
        0.0
    };
    for (index, piece) in visible.iter().enumerate() {
        let row = &frame.rows[piece.row];
        let mut physical: Vec<_> = row.cells.iter().collect();
        physical.sort_by(|a, b| a.x.total_cmp(&b.x));
        let y = frame.origin.y + piece.top;
        for (column, cell) in row.cells.iter().enumerate() {
            let projected = piece
                .cells()
                .find(|candidate| candidate.addr.col as usize == column)
                .expect("ordinary original projection");
            let upper = index.checked_sub(1).and_then(|i| {
                visible[i]
                    .cells()
                    .find(|candidate| candidate.addr.col as usize == column)
            });
            let border = upper.map_or(projected_policy(projected, DocCellSide::Top).0, |upper| {
                pair(
                    projected_policy(upper, DocCellSide::Bottom),
                    projected_policy(projected, DocCellSide::Top),
                )
            });
            let edge_y = if index == 0 {
                frame.origin.y + inset - frame.rule_width * 0.5
            } else {
                y - frame.rule_width
            };
            if index > 0 || !inherited_outline {
                paint_edge(
                    ctx,
                    Edge {
                        legacy: Rect::new(
                            frame.origin.x + cell.x,
                            edge_y,
                            cell.width,
                            frame.rule_width,
                        ),
                        horizontal: true,
                        border,
                        outer: (index == 0).then_some(Outer::Top),
                    },
                    grid,
                    frame.rule,
                );
            }
            if index + 1 == visible.len() && !inherited_outline {
                paint_edge(
                    ctx,
                    Edge {
                        legacy: Rect::new(
                            frame.origin.x + cell.x,
                            frame.origin.y + frame.height - inset - frame.rule_width * 0.5,
                            cell.width,
                            frame.rule_width,
                        ),
                        horizontal: true,
                        border: projected_policy(projected, DocCellSide::Bottom).0,
                        outer: Some(Outer::Bottom),
                    },
                    grid,
                    frame.rule,
                );
            }
        }
        for (column, cell) in physical.iter().enumerate() {
            let (edge_x, border) = if column == 0 {
                (
                    frame.origin.x + frame.grid_left + inset - frame.rule_width * 0.5,
                    policy(cell, DocCellSide::Left).0,
                )
            } else {
                let left = physical[column - 1];
                (
                    frame.origin.x + cell.x - frame.rule_width * 0.5,
                    pair(
                        policy(left, DocCellSide::Right),
                        policy(cell, DocCellSide::Left),
                    ),
                )
            };
            // Include the existing boundary bands so adjacent row segments do
            // not leave a one-pixel hole at horizontal borders.
            let edge_top = if index == 0 {
                frame.origin.y + inset
            } else {
                y - frame.rule_width * 0.5
            };
            let edge_bottom = if index + 1 == visible.len() {
                frame.origin.y + frame.height - inset
            } else {
                y + piece.height + frame.rule_width * 0.5
            };
            if column > 0 || !inherited_outline {
                paint_edge(
                    ctx,
                    Edge {
                        legacy: Rect::new(
                            edge_x,
                            edge_top,
                            frame.rule_width,
                            edge_bottom - edge_top,
                        ),
                        horizontal: false,
                        border,
                        outer: (column == 0).then_some(Outer::Left),
                    },
                    grid,
                    frame.rule,
                );
            }
            if column + 1 == physical.len() && !inherited_outline {
                paint_edge(
                    ctx,
                    Edge {
                        legacy: Rect::new(
                            frame.origin.x + frame.grid_left + frame.width
                                - inset
                                - frame.rule_width * 0.5,
                            edge_top,
                            frame.rule_width,
                            edge_bottom - edge_top,
                        ),
                        horizontal: false,
                        border: policy(cell, DocCellSide::Right).0,
                        outer: Some(Outer::Right),
                    },
                    grid,
                    frame.rule,
                );
            }
        }
    }
    if inherited_outline {
        ctx.stroke_rect(
            Rect::new(
                frame.origin.x + frame.grid_left + inset,
                frame.origin.y + inset,
                (frame.width - 2.0 * inset).max(0.0),
                (frame.height - 2.0 * inset).max(0.0),
            ),
            &Paint::Solid(frame.rule),
            &Stroke::default().with_width(frame.rule_width),
        );
    }
}

// Paint and read receipts share the exact conflict/merged-edge emitter.
pub(in crate::rich_doc_area) trait BorderInk {
    fn fill_rect(&mut self, rect: Rect<Committed>, paint: &Paint);
    fn stroke_rect(&mut self, rect: Rect<Committed>, paint: &Paint, stroke: &Stroke);
}
impl BorderInk for PaintCtx<'_> {
    fn fill_rect(&mut self, r: Rect<Committed>, p: &Paint) {
        self.painter.fill_rect(r, p)
    }
    fn stroke_rect(&mut self, r: Rect<Committed>, p: &Paint, s: &Stroke) {
        self.painter.stroke_rect(r, p, s)
    }
}
