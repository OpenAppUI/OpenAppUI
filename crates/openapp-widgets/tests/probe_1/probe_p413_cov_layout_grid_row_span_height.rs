//! P4.13 COVERAGE — Grid ROW-SPAN child HEIGHT covers the declared row
//! track range (the cross-axis analogue of the existing COL-span WIDTH
//! coverage).
//!
//! # Gap this fills
//!
//! `seam_p4_10_grid_widget_production_placement.rs` already proves, through
//! the production `Runtime::layout` path, that a child declared with
//! `col_span 3` over three 40px columns resolves to a WIDTH of ~120 (the
//! full column track range). That is the MAIN-axis spanning witness.
//!
//! There is NO coverage of the CROSS axis: that a child declared with
//! `row_span N` over N row tracks resolves to a HEIGHT covering that row
//! range. The seam is symmetric in `grid_leaf_style`
//! (crates/openapp-layout/src/layout_ctx.rs L963-966):
//!
//! ```text
//! grid_row: taffy::Line {
//!     start: row_start,
//!     end: taffy::GridPlacement::Span(row_span.max(1) as u16),
//! },
//! ```
//!
//! but a symmetric seam is not symmetric COVERAGE — the row path is read
//! back through a different track-resolution axis in `compute_grid_inner`
//! and the runtime `__compute_with_child_rects` read-back, and nothing in
//! the suite asserts a resolved row-span HEIGHT.
//!
//! # What this asserts (band-aid-immune, non-vacuous)
//!
//! Production Grid, `columns=[Px(40)]`, `rows=[Px(40), Px(40)]`, one child
//! `child_at_span(0, 0, 1, 2, ...)` (anchored cell (col 0, row 0),
//! col_span 1, row_span 2). Driven through the genuine production layout
//! chain:
//!
//! ```text
//! Runtime::layout(viewport)
//!   -> Grid::__lay_out_children
//!     -> grid_helper::lay_out_grid_with_rects_runtime
//!       -> GridBuilder::__compute_with_child_rects
//!         -> openapp_layout::compute_grid_inner (applies row Span)
//!   -> bounds_for_test_support().get(child_id) -> absolute rect
//! ```
//!
//! Assert the resolved child rect read from the runtime's `WidgetBounds`
//! sidecar (NOT a parent-size proxy, NOT source text):
//!   * `bounds.size.height ≈ 80` (= 2 × 40) — covers BOTH row tracks.
//!   * `bounds.origin.y ≈ 0`   — anchored at row 0.
//!
//! These FAIL if the row span regresses: an unspanned single-cell child is
//! ~40 tall (not 80), and a child auto-flowed / anchored elsewhere would
//! not sit at y ≈ 0. The 80-vs-40 height discriminates a genuine
//! `GridPlacement::Span(2)` on the ROW axis from any single-track outcome,
//! so the assertion is not satisfiable by a placement-blind layout.
//!
//! Width is also pinned (~40, single column) so a probe that accidentally
//! spanned the wrong axis cannot green.
//!
//! GREEN if row Span is wired (symmetric to the green col-span test); a
//! RED here is a NEW row-axis spanning defect.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-widgets \
//!   --test probe_p413_cov_layout_grid_row_span_height
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use common::{on_main, test_box};
use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::GridTrack;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::Grid;

/// Drive the production layout path for `grid` under `viewport` and read
/// back each child's ABSOLUTE rect (root-relative) from the runtime's
/// `WidgetBounds` sidecar, in `Grid::children(...)` declaration order.
fn production_child_rects(grid: impl FnOnce() -> Grid, viewport: Size) -> Vec<Rect> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(7).unwrap()));
        let grid = runtime.scope_run(grid);
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(grid));
        runtime.set_root(root_id);
        runtime.layout(viewport);

        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("grid root present in arena")
            .children(&mut child_ids);

        let bounds = runtime.bounds_for_test_support();
        child_ids
            .iter()
            .map(|id| {
                bounds
                    .get(*id)
                    .expect("each grid child must have a bounds entry after Runtime::layout")
            })
            .collect()
    })
}

/// ROW-SPAN scenario (cross-axis analogue of the col-span WIDTH witness):
/// a 1-column × 2-row grid of fixed 40px tracks, one child spanning BOTH
/// rows of column 0 (`child_at_span(0, 0, 1, 2, ...)`).
///
/// WIRED: the child's resolved HEIGHT covers the 2 row tracks (≈ 80px,
/// anchored at y = 0), and its WIDTH stays at the single 40px column.
///
/// UNWIRED (row span discarded): the child would occupy a single 40px row
/// cell — height ≈ 40, not 80.
#[test]
fn probe_p413_grid_row_span_child_height_covers_row_track_range() {
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(40.0)])
                .rows(vec![GridTrack::Px(40.0), GridTrack::Px(40.0)])
                // column 0, row 0, col_span 1, row_span 2 — spans both rows.
                .child_at_span(0, 0, 1, 2, test_box(10.0, 10.0))
        };
        production_child_rects(
            grid,
            Size {
                width: 40.0,
                height: 80.0,
            },
        )
    });

    assert_eq!(
        rects.len(),
        1,
        "expected one row-spanning child rect, got {}",
        rects.len()
    );

    let child = rects[0];

    // Anchored at column 0, row 0 → origin (0, 0).
    assert!(
        child.origin.x.abs() < 0.5 && child.origin.y.abs() < 0.5,
        "P4.13 cov (row-span): the row-spanning child declared at cell (0,0) must anchor at \
         origin (0, 0), got ({}, {})",
        child.origin.x,
        child.origin.y
    );

    // HEIGHT must cover BOTH rows (2 × 40 = 80). A single-cell (unspanned)
    // child would be ~40 tall; only a genuine row_span 2 placement stretches
    // it across the row track range. This is the load-bearing assertion:
    // 80-vs-40 cannot be satisfied by a placement-blind / single-track
    // layout.
    assert!(
        (child.size.height - 80.0).abs() < 1.0,
        "P4.13 cov (ARCH §6.1 row spanning, cross-axis analogue of the green col-span WIDTH \
         witness): the child declared with row_span 2 over two 40px rows must cover the full \
         80px ROW track range through the production grid layout. Its resolved height was {} — \
         a single-cell height (~40) means the row Span was not applied as a Taffy \
         GridPlacement::Span on the ROW axis (grid_leaf_style grid_row, layout_ctx.rs).",
        child.size.height
    );

    // WIDTH must stay at the single 40px column — guards against an
    // accidental wrong-axis span greening the height assertion.
    assert!(
        (child.size.width - 40.0).abs() < 1.0,
        "P4.13 cov (row-span): the child spans rows only (col_span 1), so its width must \
         remain one 40px column, got {}. A wider width would mean the span leaked onto the \
         column axis.",
        child.size.width
    );
}
