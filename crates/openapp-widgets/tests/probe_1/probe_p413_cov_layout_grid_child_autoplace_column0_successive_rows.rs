//! P4.13 COVERAGE — POSITIVE-PATH correctness probe for the convenience
//! [`openapp_widgets::Grid::child`] AUTO-PLACEMENT path.
//!
//! # Gap this fills (DEDUP audit)
//!
//! Every existing Grid test exercises EXPLICIT cells via
//! `child_at` / `child_at_span`:
//!   - `seam_p4_10_grid_widget_production_placement.rs` (scrambled
//!     `child_at` cells + `child_at_span`),
//!   - `probe_p413_cov_layout_grid_auto_track_intrinsic.rs`,
//!   - `probe_p413_cov_layout_grid_single_cell_child_size_tracks.rs`
//!     (both `child_at`),
//!   - the layout-crate `gap`/`fr`/`minmax` probes drive the
//!     `GridBuilder` primitive with explicit ids.
//! NONE call the convenience `.child(...)` builder. The implicit cell-walk
//! it performs — `column = 0`, `row = self.inline_children.len()` (one
//! child per successive row), see `grid.rs` L140-150 — is entirely
//! untested at the WIDGET layer through the production layout path.
//!
//! # Seam under test
//!
//! `Grid::child` (grid.rs L140-150) pushes each appended child at
//! `column = 0`, `row = <current child count>`, span 1×1. So three
//! successive `.child(...)` calls declare cells (0,0), (0,1), (0,2). Over
//! three 30px row tracks and one 30px column track, those resolve to
//! absolute origins (0, 0), (0, 30), (0, 60).
//!
//! # Assertion (meaningful, band-aid-immune)
//!
//! Drives the GENUINE production path
//!   Runtime::layout -> layout_subtree_children
//!     -> Grid::__lay_out_children -> grid_helper::lay_out_grid_with_rects_runtime
//!       -> GridBuilder::__compute_with_child_rects -> compute_grid_inner
//!   -> zip(Grid::children(...), child_rects) -> per-child absolute bounds
//! and reads each child's RESOLVED ABSOLUTE rect from the runtime's
//! `WidgetBounds` sidecar (`bounds_for_test_support`) — the real layout
//! output, not a test-only stub, not source text, not the parent size.
//!
//! child #i must land at origin ≈ (0, i*30) — column 0, row i. This is NOT
//! vacuous: if the implicit row index regressed (e.g. all children fell to
//! row 0, or the column index drifted off 0, or the rows collapsed) the
//! distinct successive-row y origins would not hold and the probe REDs.
//!
//! # Expected outcome
//!
//! GREEN — auto-place is column-0 / successive-rows. NB: a 1-column grid
//! populated by `.child()` in natural order happens to match Taffy
//! grid auto-flow's own walk, so this probe is a POSITIVE-PATH oracle that
//! the convenience builder's declared cells are honored end-to-end (it is
//! not a discriminator against auto-flow; the scrambled `child_at` seam
//! covers that). If it FAILS, a NEW bug in the `.child()` row-walk (or the
//! single-column track resolution) has surfaced — keep it RED, do not fix.
//!
//! Run (single named target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-widgets \
//!   --test probe_p413_cov_layout_grid_child_autoplace_column0_successive_rows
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
/// `WidgetBounds` sidecar, in `Grid::children(...)` declaration order
/// (the same order the `.child(...)` calls appended them in).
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

/// One 30px column track; three 30px row tracks.
const TRACK: f32 = 30.0;

/// Three children appended via the convenience `.child(...)` builder must
/// auto-place at column 0 of successive rows: child #i at origin
/// (0, i*30). Driven through the real `Runtime::layout` production path.
#[test]
fn grid_child_autoplace_lands_each_child_at_column0_of_successive_rows() {
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(TRACK)])
                .rows(vec![
                    GridTrack::Px(TRACK),
                    GridTrack::Px(TRACK),
                    GridTrack::Px(TRACK),
                ])
                // CONVENIENCE auto-place: no explicit cell. Each call implies
                // column 0, next row (grid.rs L140-150).
                .child(test_box(TRACK, TRACK)) // -> cell (0,0) -> origin (0,  0)
                .child(test_box(TRACK, TRACK)) // -> cell (0,1) -> origin (0, 30)
                .child(test_box(TRACK, TRACK))
        }; // -> cell (0,2) -> origin (0, 60)
        production_child_rects(
            grid,
            Size {
                width: TRACK,
                height: TRACK * 3.0,
            },
        )
    });

    assert_eq!(
        rects.len(),
        3,
        "grid must report 3 auto-placed child rects through the production path, got {}",
        rects.len()
    );

    for (i, r) in rects.iter().enumerate() {
        let exp_x = 0.0_f32;
        let exp_y = i as f32 * TRACK;
        assert!(
            (r.origin.x - exp_x).abs() < 0.5 && (r.origin.y - exp_y).abs() < 0.5,
            "P4.13 cov (grid.rs L140-150 `.child` auto-place): child #{i} appended via the \
             convenience `.child(...)` builder must auto-place at column 0 of successive row \
             {i} — origin ({exp_x}, {exp_y}) — through the production Runtime::layout -> \
             Grid::__lay_out_children -> compute_grid_inner chain. It resolved to ({}, {}). \
             A wrong y means the implicit row index (row = inline_children.len()) regressed; \
             a nonzero x means the implicit column-0 anchor drifted.",
            r.origin.x,
            r.origin.y
        );
    }

    // The three rows must be DISTINCT and STRICTLY INCREASING in y (no
    // collapse to a single row, no reordering) — a meaningful observable
    // that a regressed/constant row index would violate.
    assert!(
        rects[0].origin.y < rects[1].origin.y && rects[1].origin.y < rects[2].origin.y,
        "auto-placed children must occupy successive (strictly increasing-y) rows; got \
         y = [{}, {}, {}]",
        rects[0].origin.y,
        rects[1].origin.y,
        rects[2].origin.y
    );

    // And every child must sit in column 0 (x == 0): the auto-place column
    // anchor, distinct from the row walk above.
    for (i, r) in rects.iter().enumerate() {
        assert!(
            r.origin.x.abs() < 0.5,
            "auto-placed child #{i} must anchor at column 0 (x == 0), got x = {}",
            r.origin.x
        );
    }
}
