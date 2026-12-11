//! Actual noncovered physical rectangles partition collapsed merged edges.
use super::{collapse, paint_edge, projected_policy, BorderFrame, BorderInk, Edge, Outer};
use crate::rich_doc_area::content::*;
use openapp_text::{DocCellBorder, DocCellSide};
fn finite_sum(a: f32, b: f32) -> f32 {
    (f64::from(a) + f64::from(b)).min(f64::from(f32::MAX)) as f32
}
#[derive(Clone, Copy)]
struct Candidate {
    horizontal: bool,
    at: f32,
    start: f32,
    end: f32,
    border: DocCellBorder,
    first: bool,
    explicit: bool,
}
fn push(edges: &mut Vec<Candidate>, edge: Candidate) {
    if [edge.at, edge.start, edge.end]
        .iter()
        .all(|v| v.is_finite())
        && edge.end > edge.start
    {
        edges.push(edge);
    }
}
fn outer(edge: Candidate, left: f32, right: f32, height: f32, inset: f32) -> Option<Outer> {
    if edge.horizontal {
        if edge.at == inset {
            Some(Outer::Top)
        } else if edge.at == height - inset {
            Some(Outer::Bottom)
        } else {
            None
        }
    } else if edge.at == left + inset {
        Some(Outer::Left)
    } else if edge.at == right - inset {
        Some(Outer::Right)
    } else {
        None
    }
}
pub(super) fn paint(ctx: &mut impl BorderInk, frame: BorderFrame<'_>) {
    let grid = Rect::new(
        frame.origin.x + frame.grid_left,
        frame.origin.y,
        frame.width,
        frame.height,
    );
    let cells: Vec<_> = frame.visible.iter().flat_map(|row| row.cells()).collect();
    let top = cells
        .iter()
        .map(|cell| cell.row_top)
        .reduce(f32::min)
        .unwrap_or(0.0);
    let bottom = cells
        .iter()
        .map(|cell| finite_sum(cell.row_top, cell.row_height))
        .reduce(f32::max)
        .unwrap_or(0.0);
    let left = frame.grid_left;
    let right = left + frame.width;
    let separated = cells
        .iter()
        .any(|cell| cell.source.spacing != openapp_geo::Insets::default());
    let ordinary = !separated && cells.iter().all(|cell| cell.source.span.is_none());
    let edge_inset = if ordinary && frame.fragmented {
        frame.rule_width * 0.5
    } else {
        0.0
    };
    let inherited_base = !separated
        && cells.iter().all(|cell| {
            let slot = cell.slot();
            let edge = cell.source.props.borders;
            (slot.origin.y != top || edge.top == DocCellBorder::Inherit)
                && (slot.origin.y + slot.size.height != bottom
                    || edge.bottom == DocCellBorder::Inherit)
                && (slot.origin.x != left || edge.left == DocCellBorder::Inherit)
                && (slot.origin.x + slot.size.width != right
                    || edge.right == DocCellBorder::Inherit)
        });
    let mut edges = Vec::new();
    for cell in cells.iter().copied() {
        let rect = cell.slot();
        let x = rect.origin.x;
        let y = rect.origin.y;
        let x1 = x + rect.size.width;
        let y1 = finite_sum(y, rect.size.height);
        let mut borders = cell.source.props.borders;
        borders.top = projected_policy(cell, DocCellSide::Top).0;
        borders.bottom = projected_policy(cell, DocCellSide::Bottom).0;
        // Ordinary segment-only tables retain the existing regular painter's
        // boundary bands; span routes preserve their accepted geometry exactly.
        let vertical_start = if ordinary && y == top {
            edge_inset
        } else {
            y - frame.rule_width * 0.5
        };
        let vertical_end = if ordinary && y1 == bottom {
            frame.height - edge_inset
        } else {
            y1 + frame.rule_width * 0.5
        };
        for (side, horizontal, at, start, end, border, first) in [
            (
                DocCellSide::Top,
                true,
                if y == top {
                    edge_inset
                } else {
                    y - frame.rule_width * 0.5
                },
                x,
                x1,
                borders.top,
                false,
            ),
            (
                DocCellSide::Bottom,
                true,
                if y1 == bottom {
                    frame.height - edge_inset
                } else {
                    y1 + frame.rule_width * 0.5
                },
                x,
                x1,
                borders.bottom,
                true,
            ),
            (
                DocCellSide::Left,
                false,
                if ordinary && x == left {
                    x + edge_inset
                } else {
                    x
                },
                vertical_start,
                vertical_end,
                borders.left,
                false,
            ),
            (
                DocCellSide::Right,
                false,
                if ordinary && x1 == right {
                    x1 - edge_inset
                } else {
                    x1
                },
                vertical_start,
                vertical_end,
                borders.right,
                true,
            ),
        ] {
            let whole = Candidate {
                horizontal,
                at,
                start,
                end,
                border,
                first,
                explicit: false,
            };
            push(&mut edges, whole);
            for segment in cell
                .source
                .border_segments
                .iter()
                .filter(|segment| !segment.fallback_cut && segment.side == side)
            {
                if horizontal {
                    if let Some(unit) = frame
                        .rows
                        .get(cell.addr.row as usize)
                        .and_then(|row| row.cells.get(segment.slot as usize))
                    {
                        push(
                            &mut edges,
                            Candidate {
                                start: unit.x.max(start),
                                end: finite_sum(unit.x, unit.width).min(end),
                                border: segment.border,
                                explicit: true,
                                ..whole
                            },
                        );
                    }
                } else {
                    // Use actual physical row pieces, including repeated prefixes
                    // and empty minimum-height tails, never scaled source height.
                    for piece in frame
                        .visible
                        .iter()
                        .filter(|piece| piece.row == segment.slot as usize)
                    {
                        let a = if ordinary && piece.top == top {
                            edge_inset
                        } else {
                            piece.top - frame.rule_width * 0.5
                        };
                        let b = if ordinary && finite_sum(piece.top, piece.height) == bottom {
                            frame.height - edge_inset
                        } else {
                            finite_sum(piece.top, piece.height) + frame.rule_width * 0.5
                        };
                        push(
                            &mut edges,
                            Candidate {
                                start: a.max(start),
                                end: b.min(end),
                                border: segment.border,
                                explicit: true,
                                ..whole
                            },
                        );
                    }
                }
            }
        }
    }
    if separated {
        if let Some(cell) = cells.first() {
            let mut b = cell.source.table_borders;
            // Automatic physical cuts do not invent an authored table top or
            // bottom. Repeated original headers retain their real top edge;
            // cell-side/segment policies continue through the existing kernel.
            let begins = cells
                .iter()
                .any(|cell| cell.addr.row == 0 && cell.source_edges().0);
            let completes = cells.iter().any(|cell| {
                cell.addr.row as usize + cell.source.span.map_or(1, |span| span.rows as usize)
                    == frame.rows.len()
                    && cell.source_edges().1
            });
            if !begins {
                b.top = DocCellBorder::None;
            }
            if !completes {
                b.bottom = DocCellBorder::None;
            }
            for (horizontal, legacy, border, outer) in [
                (
                    true,
                    Rect::new(
                        grid.origin.x,
                        grid.origin.y,
                        grid.size.width,
                        frame.rule_width,
                    ),
                    b.top,
                    Outer::Top,
                ),
                (
                    true,
                    Rect::new(
                        grid.origin.x,
                        grid.origin.y + grid.size.height - frame.rule_width,
                        grid.size.width,
                        frame.rule_width,
                    ),
                    b.bottom,
                    Outer::Bottom,
                ),
                (
                    false,
                    Rect::new(
                        grid.origin.x,
                        grid.origin.y,
                        frame.rule_width,
                        grid.size.height,
                    ),
                    b.left,
                    Outer::Left,
                ),
                (
                    false,
                    Rect::new(
                        grid.origin.x + grid.size.width - frame.rule_width,
                        grid.origin.y,
                        frame.rule_width,
                        grid.size.height,
                    ),
                    b.right,
                    Outer::Right,
                ),
            ] {
                paint_edge(
                    ctx,
                    Edge {
                        legacy,
                        horizontal,
                        border,
                        outer: Some(outer),
                    },
                    grid,
                    frame.rule,
                );
            }
        }
    }
    // Interior-only overrides retain the exact inherited miter/corner raster.
    // A source override outside this physical fragment must not alter it.
    let inherited_outline = inherited_base
        && !edges.iter().any(|edge| {
            edge.explicit
                && edge.border != DocCellBorder::Inherit
                && outer(*edge, left, right, frame.height, edge_inset).is_some()
        });
    // All endpoints at one physical boundary partition T-junctions. Each
    // segment gets exactly the same Solid/None/Inherit and width resolver as
    // ordinary rows; equal widths choose its physical upper/left neighbor.
    edges.sort_by(|a, b| {
        if ordinary {
            b.horizontal.cmp(&a.horizontal)
        } else {
            a.horizontal.cmp(&b.horizontal)
        }
        .then(a.at.total_cmp(&b.at))
    });
    let mut cursor = 0;
    while cursor < edges.len() {
        let head = edges[cursor];
        let mut end = cursor + 1;
        while end < edges.len()
            && edges[end].horizontal == head.horizontal
            && edges[end].at == head.at
        {
            end += 1;
        }
        let group = &edges[cursor..end];
        let mut cuts: Vec<_> = group
            .iter()
            .flat_map(|edge| [edge.start, edge.end])
            .collect();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|a, b| a.to_bits() == b.to_bits());
        let mut resolved: Vec<(f32, f32, DocCellBorder)> = Vec::new();
        for span in cuts.windows(2) {
            let start = span[0];
            let finish = span[1];
            let mut covering: Vec<_> = group
                .iter()
                .filter(|edge| edge.start <= start && edge.end >= finish)
                .collect();
            if covering.is_empty() {
                continue;
            }
            if covering.iter().any(|edge| edge.explicit) {
                covering.retain(|edge| edge.explicit);
            }
            covering.sort_by_key(|edge| !edge.first);
            let border = covering
                .iter()
                .skip(1)
                .fold(covering[0].border, |border, edge| {
                    collapse(border, edge.border)
                });
            // A native ordinary grid paints uninterrupted inherited rules.
            // Partition endpoints must not introduce distant alpha seams.
            if ordinary
                && let Some(last) = resolved.last_mut()
                && last.1 == start
                && last.2 == border
            {
                last.1 = finish;
            } else {
                resolved.push((start, finish, border));
            }
        }
        for (start, finish, border) in resolved {
            let outer = outer(head, left, right, frame.height, edge_inset);
            if inherited_outline && outer.is_some() {
                continue;
            }
            let legacy = if head.horizontal {
                Rect::new(
                    frame.origin.x + start,
                    frame.origin.y + head.at - frame.rule_width * 0.5,
                    finish - start,
                    frame.rule_width,
                )
            } else {
                Rect::new(
                    frame.origin.x + head.at - frame.rule_width * 0.5,
                    frame.origin.y + start,
                    frame.rule_width,
                    finish - start,
                )
            };
            paint_edge(
                ctx,
                Edge {
                    legacy,
                    horizontal: head.horizontal,
                    border,
                    outer,
                },
                grid,
                frame.rule,
            );
        }
        cursor = end;
    }
    if inherited_outline {
        let inset = if frame.fragmented {
            frame.rule_width * 0.5
        } else {
            0.0
        };
        ctx.stroke_rect(
            Rect::new(
                grid.origin.x + inset,
                grid.origin.y + inset,
                (grid.size.width - 2.0 * inset).max(0.0),
                (grid.size.height - 2.0 * inset).max(0.0),
            ),
            &Paint::Solid(frame.rule),
            &Stroke::default().with_width(frame.rule_width),
        );
    }
}
