//! P4.13 COVERAGE — POSITIVE-PATH correctness probe for the Grid widget's
//! NON-SPANNING single-cell child SIZE through the genuine production
//! `Runtime::layout` path.
//!
//! # What this covers that the prior suite does not
//!
//! `seam_p4_10_grid_widget_production_placement.rs` proves
//!   - all children land at their declared cell ORIGINS, and
//!   - a SPANNING header's WIDTH covers its 3-track range (~120px).
//!
//! Neither test asserts that a *non-spanning, single-cell* child's
//! resolved bounds **width AND height** equal its track dimensions when
//! the leaf's intrinsic size is SMALLER than the cell. That is the cell-
//! STRETCH contract: Taffy sizes an `Auto × Auto` grid item to fill its
//! cell, so a 10×10 leaf placed in an 80×40 cell must resolve to 80×40,
//! NOT to its 10×10 intrinsic size.
//!
//! # Seam
//!
//! ```text
//! Runtime::layout(viewport)
//!   -> layout_subtree_children
//!     -> Grid::__lay_out_children(ctx, arena, size)        (grid.rs L289)
//!         let _sizes = compute_child_layouts_from_arena(...) // DISCARDED L317
//!         lay_out_grid_with_rects_runtime(...)               // L319
//!           -> retired grid-builder `__compute_with_child_rects`
//!             -> openapp_layout::compute_grid_inner          (Taffy cell rects)
//!   -> zip(children, rects) -> child bounds = local_rect.size (runtime.rs ~L7830)
//! ```
//!
//! The pre-measured intrinsic `_sizes` are deliberately discarded; the
//! child's resolved bounds come from the Taffy CELL rect. So the resolved
//! size is the track size, independent of the leaf's tiny intrinsic.
//!
//! # Band-aid immunity
//!
//! The leaf is 10×10 and the cell is 80×40 — DISTINCT in BOTH dimensions,
//! and both distinct from each other. The probe asserts size ≈ (80, 40).
//!   - If the runtime instead used the discarded intrinsic `_sizes`, the
//!     size would be (10, 10) → FAIL.
//!   - If a single track dimension leaked the leaf's intrinsic (e.g. cell
//!     height fell back to 10 while width stretched), the per-dimension
//!     asserts catch it.
//!   - A 10×10 leaf cannot vacuously satisfy an (80, 40) assertion, and
//!     the asymmetric track (80 ≠ 40) means a square-cell bug is caught.
//!
//! GREEN if the cell genuinely stretches the leaf to the track size.
//!
//! Run (single named target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-widgets \
//!   --test probe_p413_cov_layout_grid_single_cell_child_size_tracks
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
/// back each child's ABSOLUTE rect from the runtime's `WidgetBounds`
/// sidecar, in `Grid::children(...)` declaration order.
fn production_child_rects(grid: impl FnOnce() -> Grid, viewport: Size) -> Vec<Rect> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(11).unwrap()));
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
                    .expect("grid child must have a bounds entry after Runtime::layout")
            })
            .collect()
    })
}

/// A single 10×10 leaf placed at cell (0,0) of a grid whose only column is
/// `Px(80)` and whose only row is `Px(40)`. The cell is asymmetric (80 ≠
/// 40) and STRICTLY LARGER than the leaf in both dimensions, so the
/// resolved bounds size discriminates "track-sized cell" (80×40) from
/// "intrinsic leaf" (10×10) — band-aid immune in both axes.
#[test]
fn grid_single_cell_child_resolves_to_track_size_not_intrinsic_via_production() {
    const TRACK_W: f32 = 80.0;
    const TRACK_H: f32 = 40.0;
    const LEAF_W: f32 = 10.0;
    const LEAF_H: f32 = 10.0;

    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(TRACK_W)])
                .rows(vec![GridTrack::Px(TRACK_H)])
                .child_at(0, 0, test_box(LEAF_W, LEAF_H))
        };
        production_child_rects(
            grid,
            Size {
                width: TRACK_W,
                height: TRACK_H,
            },
        )
    });

    assert_eq!(
        rects.len(),
        1,
        "grid must report exactly one child rect through the production path, got {}",
        rects.len()
    );

    let cell = rects[0];

    // Sanity: the lone cell anchors at the grid origin (0, 0). (Not the
    // load-bearing assertion — origin placement is already covered by the
    // seam_p4_10 production test — but a non-zero origin here would mean
    // the fixture is wrong, so keep it honest.)
    assert!(
        cell.origin.x.abs() < 0.5 && cell.origin.y.abs() < 0.5,
        "single-cell child must anchor at cell (0,0) origin (0,0), got ({}, {})",
        cell.origin.x,
        cell.origin.y
    );

    // LOAD-BEARING: width resolves to the COLUMN TRACK (80), not the 10px
    // leaf intrinsic. Only genuine cell-stretch through the Taffy grid
    // engine (with the discarded `_sizes` at grid.rs L317) greens this.
    assert!(
        (cell.size.width - TRACK_W).abs() < 1.0,
        "P4.13 cov (grid cell-stretch, width): a non-spanning {LEAF_W}×{LEAF_H} leaf placed in \
         a single Px({TRACK_W}) column must resolve to the TRACK width {TRACK_W} through the \
         production Runtime::layout -> Grid::__lay_out_children -> \
         retired grid-builder `__compute_with_child_rects` chain (the cell stretches the Auto×Auto leaf). \
         Its resolved width was {} — a value near the {LEAF_W}px intrinsic means the cell did \
         NOT size the child to its track (the discarded intrinsic `_sizes` leaked through, or \
         the cell collapsed to the leaf).",
        cell.size.width
    );

    // LOAD-BEARING: height resolves to the ROW TRACK (40), not the 10px
    // leaf intrinsic. The asymmetric track (40 ≠ 80) means a width-only
    // stretch (height falling back to intrinsic) is caught here.
    assert!(
        (cell.size.height - TRACK_H).abs() < 1.0,
        "P4.13 cov (grid cell-stretch, height): a non-spanning {LEAF_W}×{LEAF_H} leaf placed in \
         a single Px({TRACK_H}) row must resolve to the TRACK height {TRACK_H} through the \
         production grid layout (the cell stretches the Auto×Auto leaf). Its resolved height \
         was {} — a value near the {LEAF_H}px intrinsic means the row did NOT size the child to \
         its track.",
        cell.size.height
    );
}
