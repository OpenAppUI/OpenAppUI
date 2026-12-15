//! P4.13 COVERAGE — Grid out-of-range CELL index resolves to a finite,
//! non-NaN rect (Taffy implicit-track behavior) without panicking.
//!
//! # Gap this fills
//!
//! `grid_leaf_style` (crates/openapp-layout/src/layout_ctx.rs L947-967)
//! emits the leaf's `grid_column` line-index UNCONDITIONALLY from the
//! declared cell:
//!
//! ```text
//! let col_start = taffy::GridPlacement::from_line_index((column + 1) as i16);
//! ...
//! grid_column: taffy::Line {
//!     start: col_start,
//!     end: taffy::GridPlacement::Span(col_span.max(1) as u16),
//! },
//! ```
//!
//! It never clamps `column` against the number of declared column tracks.
//! So a child declared at `column = 5` of a 2-column grid emits line index
//! 6 — well beyond the two explicit tracks. Taffy's grid algorithm is
//! specified to handle this by AUTO-CREATING implicit tracks (CSS Grid
//! "implicit grid" behavior); the placement is legal, not an error.
//!
//! Every existing grid geometry test places children WITHIN the declared
//! track count:
//!   * `seam_p4_10_grid_widget_production_placement.rs` — col_span over the
//!     declared tracks only.
//!   * `probe_p413_cov_layout_grid_*` (auto / fr / minmax / gap / span /
//!     single-cell) — all in-range cells.
//!   * `crates/openapp-layout/tests/misc_2/seam_gate_6_grid_per_child_rects.rs`,
//!     `seam_p4_10_red_grid_col_row_per_child_rects.rs` — in-range.
//! Nothing exercises an OUT-OF-RANGE cell index. This is the robustness /
//! implicit-track gap.
//!
//! # What this asserts (band-aid-immune, non-vacuous)
//!
//! Production Grid, `columns = [Px(50), Px(50)]`, `rows = [Px(50)]`, one
//! child declared at `child_at(5, 0, ...)` (column 5 — beyond the 2 defined
//! columns). Driven through the genuine production layout chain:
//!
//! ```text
//! Runtime::layout(viewport)
//!   -> Grid::__lay_out_children
//!     -> grid_helper::lay_out_grid_with_rects_runtime
//!       -> GridBuilder::__compute_with_child_rects
//!         -> openapp_layout::compute_grid_inner (emits line index 6)
//!   -> bounds_for_test_support().get(child_id) -> absolute rect
//! ```
//!
//! Assertions on the resolved child rect read from the runtime's
//! `WidgetBounds` sidecar (NOT a parent-size proxy, NOT source text):
//!   1. NO PANIC — the whole production layout drive runs to completion.
//!      `on_main` propagates any panic from Taffy / the read-back as a test
//!      failure, so reaching the assertions at all already proves the
//!      out-of-range placement did not crash the grid algorithm.
//!   2. The child HAS a bounds entry after layout (it was placed, not
//!      dropped).
//!   3. Every component of the rect is FINITE — `origin.{x,y}` and
//!      `size.{width,height}` are neither NaN nor ±inf.
//!   4. The rect is NON-DEGENERATE: a width and height > 0. An out-of-range
//!      child that silently collapsed to a zero rect would be a different
//!      (still-suspect) outcome; a real implicit `Px(50)`-cloned track
//!      gives it a positive extent.
//!   5. POSITIVE-PATH discriminator (band-aid-immune): the child is placed
//!      to the RIGHT of the two explicit 50px columns — `origin.x ≥ 100`
//!      (the two defined tracks occupy x ∈ [0, 100)). A layout that ignored
//!      the out-of-range index and stacked the child at x ≈ 0 (i.e. treated
//!      column 5 as column 0) would FAIL this — so the assertion is not
//!      satisfiable by a placement-blind / clamp-to-zero implementation. It
//!      proves the implicit tracks were genuinely created AT the requested
//!      line, not folded back into the explicit grid.
//!
//! EXPECTED (correct CSS-Grid / Taffy behavior): finite, non-degenerate
//! rect anchored beyond the explicit tracks; no panic; no NaN. GREEN if
//! implicit tracks work. A RED here is a NEW robustness defect (panic,
//! NaN/inf, dropped child, or clamp-to-origin) beyond the known set.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-widgets \
//!   --test probe_p413_cov_layout_grid_out_of_range_cell_implicit_track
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
///
/// Any panic inside the layout drive (e.g. a Taffy crash on the
/// out-of-range cell) propagates through `on_main` and fails the test.
fn production_child_rects(grid: impl FnOnce() -> Grid, viewport: Size) -> Vec<Rect> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9).unwrap()));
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

/// OUT-OF-RANGE cell scenario: a 2-column × 1-row grid of fixed 50px
/// tracks, one child declared at `column 5` (beyond the 2 defined columns).
///
/// WIRED (Taffy implicit tracks): the child resolves to a finite,
/// non-degenerate rect placed to the right of the two explicit tracks
/// (origin.x ≥ 100), without panicking.
///
/// BROKEN: a panic, a NaN/inf component, a dropped child (no bounds entry),
/// or a clamp-to-origin (origin.x ≈ 0, treating col 5 as col 0).
#[test]
fn probe_p413_grid_out_of_range_cell_resolves_finite_beyond_explicit_tracks() {
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
                .rows(vec![GridTrack::Px(50.0)])
                // column 5 — well beyond the two declared columns. Taffy is
                // specified to auto-create implicit tracks up to line index 6.
                .child_at(5, 0, test_box(10.0, 10.0))
        };
        // Viewport intentionally wide enough to hold the implicit tracks.
        production_child_rects(
            grid,
            Size {
                width: 400.0,
                height: 50.0,
            },
        )
    });

    // (2) The out-of-range child was placed, not dropped.
    assert_eq!(
        rects.len(),
        1,
        "P4.13 cov (out-of-range cell): expected the single out-of-range child to be placed and \
         get a bounds entry, got {} rects",
        rects.len()
    );

    let child = rects[0];

    // (3) Every rect component must be FINITE — no NaN, no ±inf. An
    // implicit-track miscalculation classically surfaces as a NaN/inf
    // dimension.
    assert!(
        child.origin.x.is_finite()
            && child.origin.y.is_finite()
            && child.size.width.is_finite()
            && child.size.height.is_finite(),
        "P4.13 cov (out-of-range cell): the child's resolved rect must be finite (no NaN / inf) — \
         a child at column 5 of a 2-column grid resolves via Taffy implicit tracks. Got \
         origin=({}, {}), size=({} x {}).",
        child.origin.x,
        child.origin.y,
        child.size.width,
        child.size.height
    );

    // (4) Non-degenerate: the implicit track gives the child a positive
    // extent (an implicit track clones the explicit fixed-track behavior →
    // ~50px here, but we assert only > 0 to stay robust to implicit-track
    // sizing policy).
    assert!(
        child.size.width > 0.0 && child.size.height > 0.0,
        "P4.13 cov (out-of-range cell): the out-of-range child must occupy a non-degenerate cell \
         (width and height > 0), got {} x {}. A zero-area rect would mean the implicit track was \
         not materialized.",
        child.size.width,
        child.size.height
    );

    // (5) POSITIVE-PATH discriminator (band-aid-immune): the child sits to
    // the RIGHT of the two explicit 50px columns. Those occupy x ∈ [0, 100);
    // a column-5 placement must land at or beyond x = 100. A layout that
    // silently clamped the out-of-range index to 0 (stacking the child at
    // the origin) would FAIL this — so it cannot be satisfied by a
    // placement-blind / clamp-to-zero implementation.
    assert!(
        child.origin.x >= 100.0 - 0.5,
        "P4.13 cov (ARCH §6.1 implicit tracks): a child declared at column 5 of a 2×50px-column \
         grid must be placed to the right of the two explicit tracks (origin.x ≥ 100), proving \
         the implicit tracks were created AT the requested line index 6 rather than folded back \
         to column 0. Got origin.x = {}. A value near 0 means the out-of-range index was \
         clamped/ignored (grid_leaf_style col_start, layout_ctx.rs L952).",
        child.origin.x
    );
}
