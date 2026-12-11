//! Deterministic layout math for the Signal Graph dependency
//! render.
//!
//! Mirrors the flame's `flame_graph_layout.rs` split: the paint file
//! (`signal_graph.rs`) owns the draw + the painted-geometry record; this file
//! owns the pure placement math (so it is unit-testable and the paint stays a
//! thin record-and-draw loop).
//!
//! # Layout shape — layered columns by dependency depth
//!
//! Nodes are placed in COLUMNS by their dependency depth over the directed edge
//! set `A → B` (B's write fired inside the span A's write fired in):
//!   - a node with NO incoming edge is column 0 (a root cause),
//!   - a node's column = `1 + max(column of its edge sources)`, computed by a
//!     bounded longest-path over the edge set, cycle-guarded (a reactive cycle
//!     caps at [`MAX_LAYER`]).
//!
//! Within a column, node rects stack vertically, evenly spaced, area-filling
//! the viz height until the readable row floor requires vertical scrolling;
//! columns span the viz width with padding. Node order within a
//! column is the input (first-appearance) order — stable input ⇒ stable golden
//! for SG-3.
//!
//! # Determinism
//!
//! The placement is a pure function of the (already-bounded) `nodes` / `edges`
//! input order; no clock, no hashing-order dependence (column membership is
//! gathered in first-appearance order). So a stable model ⇒ a stable layout ⇒ a
//! stable golden.

use openapp_geo::space::{Committed, Point, Rect};

/// Minimum node rect width (logical px). A node rect is never narrower — the
/// witness asserts each painted rect is non-degenerate.
pub(super) const MIN_NODE_W: f32 = 24.0;

/// The smallest a tiled node rect may shrink to when a column /
/// horizontal layer is over-full. Non-degenerate (> 1px, the layout witness floor) so a
/// very dense graph still tiles WITHOUT overlap rather than stacking chips —
/// never wider than the node's own slot, so tiles stay inside the box.
pub(super) const MIN_TILE: f32 = 2.0;

/// Minimum node rect height (logical px). Mirrors the flame's
/// `CLASSIC_MIN_ROW_H` legibility floor.
pub(super) const MIN_NODE_H: f32 = 18.0;

/// Maximum node rect height (logical px) — the area-fill clamp upper bound
/// (mirror the flame `CLASSIC_MAX_ROW_H`).
pub(super) const MAX_NODE_H: f32 = 64.0;

/// Maximum node rect width (logical px) — keeps a single-node column from
/// ballooning to the full column slot when there is room for a label but not
/// the whole width.
pub(super) const MAX_NODE_W: f32 = 220.0;

/// Cycle / runaway-depth cap on the dependency-depth longest-path. A reactive
/// cycle (A→B→A) would otherwise loop; the layered column is capped here.
pub(super) const MAX_LAYER: usize = 32;

/// Horizontal gutter between a column's right edge and the next column's left.
const COLUMN_GUTTER: f32 = 12.0;

/// Vertical gutter between stacked node rects within a column.
const ROW_GUTTER: f32 = 8.0;

/// Inner padding from the viz box edges (matches the pane's text `PADDING`).
const VIZ_PADDING: f32 = 8.0;

/// One laid-out node: the placement the paint loop draws + records.
#[derive(Debug, Clone)]
pub(super) struct LaidNode {
    /// The signal id this rect belongs to (carried so the paint loop records
    /// the right [`super::PaintedSignalNode::signal_id`]).
    pub signal_id: u64,
    /// The placed rect, inside the viz box, non-degenerate.
    pub rect: Rect<Committed>,
}

/// The deterministic layout result: a placed rect per input node, in input
/// (first-appearance) order.
#[derive(Debug, Clone, Default)]
pub(super) struct GraphLayout {
    pub nodes: Vec<LaidNode>,
}

impl GraphLayout {
    /// The center of the placed rect for `signal_id`, if it was laid out — the
    /// edge connector anchors `start`/`end` at the two nodes' centers (both
    /// centers lie strictly inside their non-degenerate rects, so the witness's
    /// `start ∈ from.rect` / `end ∈ to.rect` holds).
    pub(super) fn center_of(&self, signal_id: u64) -> Option<Point<Committed>> {
        self.nodes
            .iter()
            .find(|n| n.signal_id == signal_id)
            .map(|n| {
                Point::new(
                    n.rect.origin.x + n.rect.size.width / 2.0,
                    n.rect.origin.y + n.rect.size.height / 2.0,
                )
            })
    }
}

/// Compute the dependency-depth COLUMN of each node id.
///
/// Column 0 = a node with no incoming edge (a root cause); a node's column is
/// `1 + max(column of its edge sources)`, by a bounded longest-path relaxation
/// over the directed edge set, cycle-guarded (each node's column is capped at
/// [`MAX_LAYER`], so a reactive cycle terminates).
///
/// `node_ids` is the model's first-appearance order; `edges` is the directed
/// `(from, to)` set. Returns `column[node_id]`. Unknown edge endpoints (an edge
/// to/from a node not in `node_ids`, which the bounded model can produce) are
/// ignored for column assignment.
fn compute_columns(
    node_ids: &[u64],
    edges: &[(u64, u64)],
) -> std::collections::HashMap<u64, usize> {
    let id_set: std::collections::HashSet<u64> = node_ids.iter().copied().collect();
    // Incoming-edge sources per node (only edges between known nodes).
    let mut sources: std::collections::HashMap<u64, Vec<u64>> = std::collections::HashMap::new();
    for &(from, to) in edges {
        if from != to && id_set.contains(&from) && id_set.contains(&to) {
            sources.entry(to).or_default().push(from);
        }
    }
    // Initialize every node at column 0.
    let mut column: std::collections::HashMap<u64, usize> =
        node_ids.iter().map(|&id| (id, 0usize)).collect();
    // Longest-path relaxation, bounded by MAX_LAYER passes (a DAG settles in
    // ≤ depth passes; a cycle is capped by MAX_LAYER so it terminates).
    for _pass in 0..MAX_LAYER {
        let mut changed = false;
        for &id in node_ids {
            let want = sources
                .get(&id)
                .map(|srcs| {
                    srcs.iter()
                        .map(|s| column.get(s).copied().unwrap_or(0) + 1)
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0)
                .min(MAX_LAYER);
            if want > *column.get(&id).unwrap_or(&0) {
                column.insert(id, want);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    column
}

/// Lay the nodes out into the viz box `bounds`, layered by dependency depth.
///
/// `node_ids` is the model's first-appearance order; `edges` the directed pairs
/// (already deduped + direction-resolved by SG-2a — consumed verbatim). Each
/// placed rect is non-degenerate (≥ [`MIN_NODE_W`] × [`MIN_NODE_H`]) and inside
/// `bounds`. Nodes in the same column stack vertically, evenly spaced; columns
/// span the viz width.
// The mounted pane supplies its declared owner-label heights; this wrapper
// keeps the pure-layout controls only.
#[cfg(test)]
pub(super) fn layout_graph(
    node_ids: &[u64],
    edges: &[(u64, u64)],
    bounds: Rect<Committed>,
) -> GraphLayout {
    layout_graph_with_heights(node_ids, edges, bounds, &std::collections::HashMap::new())
}
/// The same column placement with declared label row floors; geometry and
/// scroll extent consume this exact function, not a paint-only adjustment.
pub(super) fn layout_graph_with_heights(
    node_ids: &[u64],
    edges: &[(u64, u64)],
    bounds: Rect<Committed>,
    minimum_heights: &std::collections::HashMap<u64, f32>,
) -> GraphLayout {
    if node_ids.is_empty() {
        return GraphLayout::default();
    }

    let viz_x = bounds.origin.x + VIZ_PADDING;
    let viz_y = bounds.origin.y + VIZ_PADDING;
    let viz_w = (bounds.size.width - 2.0 * VIZ_PADDING).max(MIN_NODE_W);
    let viz_h = (bounds.size.height - 2.0 * VIZ_PADDING).max(MIN_NODE_H);

    let column = compute_columns(node_ids, edges);

    // Gather node ids per column in first-appearance order (deterministic).
    let max_col = node_ids
        .iter()
        .map(|id| column.get(id).copied().unwrap_or(0))
        .max()
        .unwrap_or(0);
    let n_cols = max_col + 1;
    let mut cols: Vec<Vec<u64>> = vec![Vec::new(); n_cols];
    for &id in node_ids {
        let c = column.get(&id).copied().unwrap_or(0);
        cols[c].push(id);
    }

    // du-10 (V5) — NON-OVERLAPPING TILING. Each column gets an even horizontal
    // SLOT (`col_step = viz_w / n_cols`); the node rect is left-anchored in its
    // slot and one gutter narrower, so a node's right edge (`col_x + node_w`)
    // never reaches the next slot's left edge. The pre-du-10 layout instead
    // clamped an over-marching `col_x` to a shared `max_x`, STACKING every
    // deep-column node onto the same x — overlapping chips whose labels painted
    // on top of one another (the Signal-Graph illegibility defect). The same
    // slot discipline applies per-row within a column, so no two node rects can
    // intersect regardless of node / column count, and every rect stays inside
    // the viz box.
    let col_step = viz_w / n_cols as f32;
    // The legibility floor never exceeds the node's own slot: a slot narrower
    // than `MIN_TILE` (a very deep graph in a very narrow pane) gives its node
    // the whole slot, so a tile is inside its slot — and the last slot ends at
    // the viz right edge — BY CONSTRUCTION (w5-68: a 2px floor in a 1.42px
    // slot ran the last column past the box).
    let node_w = (col_step - COLUMN_GUTTER).clamp(MIN_TILE.min(col_step), MAX_NODE_W);

    let mut laid: Vec<LaidNode> = Vec::with_capacity(node_ids.len());
    for (col_idx, ids) in cols.iter().enumerate() {
        if ids.is_empty() {
            continue;
        }
        let col_x = viz_x + col_idx as f32 * col_step;
        let rows = ids.len();
        let row_step = viz_h / rows as f32;
        let mut y = viz_y;
        for &id in ids {
            // Each owner list has its own floor. A shared signal's many
            // readers cannot expand an unrelated, short node in this column.
            let minimum = minimum_heights
                .get(&id)
                .copied()
                .unwrap_or(MIN_NODE_H)
                .max(MIN_NODE_H);
            let node_h = (row_step - ROW_GUTTER).clamp(minimum, MAX_NODE_H.max(minimum));
            laid.push(LaidNode {
                signal_id: id,
                rect: Rect {
                    origin: Point::new(col_x, y),
                    size: openapp_geo::Size {
                        width: node_w,
                        height: node_h,
                    },
                },
            });
            y += row_step.max(node_h + ROW_GUTTER);
        }
    }

    GraphLayout { nodes: laid }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_shared_reader_label_keeps_its_own_height_without_expanding_neighbouring_nodes() {
        let ids = [1, 2, 3];
        let bounds = Rect::<Committed>::new(0.0, 0.0, 600.0, 160.0);
        let floors = std::collections::HashMap::from([(1, 36.0), (2, 500.0), (3, 36.0)]);
        let layout = super::layout_graph_with_heights(&ids, &[], bounds, &floors);
        assert_eq!(layout.nodes.len(), 3);
        assert!(
            layout.nodes[0].rect.size.height <= super::MAX_NODE_H,
            "a neighbouring shared label cannot hide a short node's glyphs"
        );
        assert_eq!(
            layout.nodes[1].rect.size.height, 500.0,
            "all actual shared readers retain their declared rows"
        );
        assert!(layout.nodes[2].rect.size.height <= super::MAX_NODE_H);
        for pair in layout.nodes.windows(2) {
            assert!(
                pair[0].rect.origin.y + pair[0].rect.size.height < pair[1].rect.origin.y,
                "readable rows never overlap"
            );
        }
        assert!(
            layout.nodes.last().unwrap().rect.origin.y > bounds.size.height,
            "declared rows remain scrollable"
        );
    }

    #[test]
    fn dense_columns_keep_readable_rows_and_overflow_for_scrolling() {
        let ids: Vec<_> = (1..=40).collect();
        let bounds = Rect::<Committed>::new(0.0, 0.0, 600.0, 160.0);
        let layout = super::layout_graph(&ids, &[], bounds);
        assert_eq!(layout.nodes.len(), ids.len());
        for pair in layout.nodes.windows(2) {
            assert!(pair[0].rect.size.height >= super::MIN_NODE_H);
            assert!(pair[0].rect.origin.y + pair[0].rect.size.height < pair[1].rect.origin.y);
        }
        let last = layout.nodes.last().unwrap().rect;
        assert!(
            last.origin.y + last.size.height > bounds.size.height,
            "dense readable graph must expose a scrollable extent, not crush text"
        );
    }

    use super::*;

    fn bounds() -> Rect<Committed> {
        Rect::new(0.0, 0.0, 800.0, 600.0)
    }

    #[test]
    fn one_rect_per_node_non_degenerate_in_bounds() {
        let ids = vec![1u64, 2, 3, 4, 5];
        let layout = layout_graph(&ids, &[], bounds());
        assert_eq!(layout.nodes.len(), ids.len());
        let b = bounds();
        for n in &layout.nodes {
            assert!(n.rect.size.width > 1.0 && n.rect.size.height > 1.0);
            assert!(n.rect.origin.x >= b.origin.x - 0.5);
            assert!(n.rect.origin.y >= b.origin.y - 0.5);
            assert!(n.rect.origin.x + n.rect.size.width <= b.origin.x + b.size.width + 0.5);
            assert!(n.rect.origin.y + n.rect.size.height <= b.origin.y + b.size.height + 0.5);
        }
    }

    #[test]
    fn edge_pushes_target_to_a_later_column() {
        // A → B ⇒ B is one column right of A (depends-on depth).
        let ids = vec![10u64, 20];
        let cols = compute_columns(&ids, &[(10, 20)]);
        assert_eq!(cols[&10], 0);
        assert_eq!(cols[&20], 1);
    }

    #[test]
    fn cycle_terminates_under_max_layer() {
        // A reactive cycle must not loop forever; columns are capped.
        let ids = vec![1u64, 2];
        let cols = compute_columns(&ids, &[(1, 2), (2, 1)]);
        assert!(cols[&1] <= MAX_LAYER);
        assert!(cols[&2] <= MAX_LAYER);
    }

    #[test]
    fn center_lies_inside_its_rect() {
        let ids = vec![7u64];
        let layout = layout_graph(&ids, &[], bounds());
        let c = layout.center_of(7).expect("node 7 laid out");
        let r = layout.nodes[0].rect;
        assert!(c.x > r.origin.x && c.x < r.origin.x + r.size.width);
        assert!(c.y > r.origin.y && c.y < r.origin.y + r.size.height);
    }

    // ────────────────────────────────────────────────────────────────────
    // [fix61][SIGNALGRAPH] horizontal in-bounds clamp (mirror the vertical
    // `max_y` pin at the bottom of `layout_graph`). RED at HEAD: `col_x`
    // (`viz_x + col_idx * (col_slot_w + COLUMN_GUTTER)`) advances ≥ MIN_NODE_W
    // + COLUMN_GUTTER per column with NO upper bound, so a deeply-layered
    // graph in a narrow pane paints node rects whose RIGHT edge runs past the
    // viz box right edge — the bug the vertical axis is already pinned against.
    // ────────────────────────────────────────────────────────────────────

    /// The viz box right edge for a given `bounds` (mirrors the math inside
    /// `layout_graph`): `bounds.origin.x + bounds.width - VIZ_PADDING`, but never
    /// narrower than the `MIN_NODE_W`-floored viz width (degenerate panes).
    fn viz_right(b: Rect<Committed>) -> f32 {
        let viz_x = b.origin.x + VIZ_PADDING;
        let viz_w = (b.size.width - 2.0 * VIZ_PADDING).max(MIN_NODE_W);
        viz_x + viz_w
    }

    fn viz_left(b: Rect<Committed>) -> f32 {
        b.origin.x + VIZ_PADDING
    }

    /// Build a depth-`n` dependency CHAIN `1→2→…→n` so the layered layout
    /// produces `n` distinct columns (the multi-column case the overflow needs).
    fn chain(n: u64) -> (Vec<u64>, Vec<(u64, u64)>) {
        let ids: Vec<u64> = (1..=n).collect();
        let edges: Vec<(u64, u64)> = (1..n).map(|i| (i, i + 1)).collect();
        (ids, edges)
    }

    /// Assert EVERY laid rect sits horizontally inside the viz box of `b`
    /// (left edge ≥ viz left, right edge ≤ viz right). 0.5px slack mirrors the
    /// paint-witness tolerance.
    fn assert_all_in_bounds_x(layout: &GraphLayout, b: Rect<Committed>) {
        let right = viz_right(b);
        let left = viz_left(b);
        for n in &layout.nodes {
            let node_left = n.rect.origin.x;
            let node_right = n.rect.origin.x + n.rect.size.width;
            assert!(
                node_left >= left - 0.5,
                "[fix61][SIGNALGRAPH] node {} left edge {node_left} < viz left \
                 {left} (rect {:?}, bounds {:?})",
                n.signal_id,
                n.rect,
                b
            );
            assert!(
                node_right <= right + 0.5,
                "[fix61][SIGNALGRAPH] node {} RIGHT edge {node_right} overflows \
                 viz right {right} — horizontal axis is unclamped (col_x has no \
                 upper bound) while the vertical axis IS pinned. rect {:?}, \
                 bounds {:?}",
                n.signal_id,
                n.rect,
                b
            );
        }
    }

    /// THE BUG, headline repro: 10 signals chained into a NARROW 200×600 pane.
    /// Many columns × MIN_NODE_W-floored slots ⇒ `col_x` marches off the right
    /// edge. Every rect's right edge MUST be ≤ the viz right.
    #[test]
    fn chained_nodes_in_narrow_pane_stay_within_right_edge() {
        let narrow = Rect::new(0.0, 0.0, 200.0, 600.0);
        let (ids, edges) = chain(10);
        let layout = layout_graph(&ids, &edges, narrow);
        assert_eq!(layout.nodes.len(), ids.len(), "every input node laid out");
        assert_all_in_bounds_x(&layout, narrow);
    }

    /// EDGE: a NON-zero origin pane (the viz box is offset). The right edge is
    /// `origin.x + width - padding`, not just `width`; an absolute clamp that
    /// forgot the origin would slip here.
    #[test]
    fn chained_nodes_in_offset_narrow_pane_stay_within_right_edge() {
        let offset = Rect::new(120.0, 40.0, 220.0, 480.0);
        let (ids, edges) = chain(12);
        let layout = layout_graph(&ids, &edges, offset);
        assert_all_in_bounds_x(&layout, offset);
        // left edge of the first column must also still honor the viz left.
        let leftmost = layout
            .nodes
            .iter()
            .map(|n| n.rect.origin.x)
            .fold(f32::INFINITY, f32::min);
        assert!(leftmost >= viz_left(offset) - 0.5);
    }

    /// EDGE: 1 column (no chain). col_x = viz_x, must NOT be over-clamped (a
    /// naïve clamp could shove the sole column or mangle its width). Sibling of
    /// the vertical pin which leaves a single row at viz_y.
    #[test]
    fn single_column_unaffected_by_horizontal_clamp() {
        let narrow = Rect::new(0.0, 0.0, 200.0, 600.0);
        let ids = vec![1u64, 2, 3]; // no edges ⇒ all column 0
        let layout = layout_graph(&ids, &[], narrow);
        assert_eq!(layout.nodes.len(), 3);
        assert_all_in_bounds_x(&layout, narrow);
        // every rect is left-anchored at the viz left in the single column.
        for n in &layout.nodes {
            assert!(
                (n.rect.origin.x - viz_left(narrow)).abs() < 0.5,
                "single column rect should be at viz left, got {:?}",
                n.rect
            );
        }
    }

    /// EDGE: exactly-fits — a chain whose columns fit the WIDE pane without
    /// clamping. The clamp must be a no-op here (no rect was overflowing), so
    /// the natural `col_x` is preserved (not pinned to the right edge).
    #[test]
    fn wide_pane_columns_keep_natural_x_no_overclamp() {
        let wide = Rect::new(0.0, 0.0, 1600.0, 600.0);
        let (ids, edges) = chain(3);
        let layout = layout_graph(&ids, &edges, wide);
        assert_all_in_bounds_x(&layout, wide);
        // 3 columns spread across 1600px: the 3 distinct columns must have 3
        // DISTINCT x-origins (not all collapsed onto the right edge by an
        // over-eager clamp).
        let mut xs: Vec<f32> = layout.nodes.iter().map(|n| n.rect.origin.x).collect();
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        xs.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        assert_eq!(
            xs.len(),
            3,
            "wide pane must keep 3 distinct column x-origins (no over-clamp), got {xs:?}"
        );
    }

    /// EDGE: a VERY deep chain that exceeds MAX_LAYER, in a narrow pane — the
    /// worst-case column count. Still every rect right edge ≤ viz right.
    #[test]
    fn very_deep_chain_in_narrow_pane_stays_in_bounds() {
        let narrow = Rect::new(0.0, 0.0, 150.0, 800.0);
        let (ids, edges) = chain((MAX_LAYER as u64) + 8);
        let layout = layout_graph(&ids, &edges, narrow);
        assert_all_in_bounds_x(&layout, narrow);
    }

    /// The case `prop_chained_rects_never_overflow_right_edge` found:
    /// 31 columns in a 60px pane give each column a 1.42px slot, but the node
    /// width was floored at `MIN_TILE` (2px) — WIDER than its slot — so the
    /// last column's rect ran 0.58px past the viz right edge. Pinned here
    /// deterministically (the proptest seed file is not committed).
    #[test]
    fn a_slot_narrower_than_min_tile_keeps_its_node_inside_the_box() {
        let tiny = Rect::new(0.0, 0.0, 60.0, 600.0);
        let (ids, edges) = chain(31);
        let layout = layout_graph(&ids, &edges, tiny);
        assert_eq!(layout.nodes.len(), ids.len(), "every input node laid out");
        assert_all_in_bounds_x(&layout, tiny);
        // Tiles never overlap: each node's right edge is at or before the next
        // column's left edge.
        let mut xs: Vec<(f32, f32)> = layout
            .nodes
            .iter()
            .map(|n| (n.rect.origin.x, n.rect.origin.x + n.rect.size.width))
            .collect();
        xs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        for pair in xs.windows(2) {
            assert!(
                pair[0].1 <= pair[1].0 + 1e-3,
                "adjacent columns overlap: {pair:?}"
            );
        }
    }

    /// Property: for any modest chain depth × any plausible pane width, EVERY
    /// rect's right edge stays ≤ viz right and its left ≥ viz left (the two-axis
    /// in-bounds contract, horizontal half). Covers COLUMN_GUTTER accounting at
    /// many widths the hand-rolled arms can't enumerate.
    #[test]
    fn prop_chained_rects_never_overflow_right_edge() {
        use proptest::prelude::*;
        proptest!(|(depth in 1u64..40, w in 60.0f32..2000.0, x0 in 0.0f32..300.0)| {
            let b = Rect::new(x0, 0.0, w, 600.0);
            let (ids, edges) = chain(depth);
            let layout = layout_graph(&ids, &edges, b);
            let right = viz_right(b);
            let left = viz_left(b);
            for n in &layout.nodes {
                let nr = n.rect.origin.x + n.rect.size.width;
                prop_assert!(
                    nr <= right + 0.5,
                    "node {} right {nr} > viz right {right} (w={w}, x0={x0}, depth={depth})",
                    n.signal_id
                );
                prop_assert!(
                    n.rect.origin.x >= left - 0.5,
                    "node {} left {} < viz left {left}",
                    n.signal_id,
                    n.rect.origin.x
                );
            }
        });
    }
}
