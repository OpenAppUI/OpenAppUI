//! Phase 4.13 COVERAGE-COMPLETION probe — POSITIVE-PATH correctness.
//!
//! DIMENSION: layout / layout — an EMPTY `Grid` (column + row tracks
//! DEFINED, but ZERO children) laid out through the GENUINE PRODUCTION
//! `Runtime::layout` path.
//!
//! CASE: a `Grid` with `columns = [Px(50), Px(50)]` and `rows = [Px(40)]`
//! but NO `child*` calls. This exercises the two empty-grid fallbacks the
//! prior suite never reaches:
//!   - `Grid::__lay_out_children` early-return on empty `child_ids`
//!     (grid.rs L304-306 → `Vec::new()`), and
//!   - `Grid::layout`'s `!self.child_ids.is_empty() && has_arena` guard
//!     short-circuiting to `c.constrain(c.max)` (grid.rs L214-228) because
//!     `child_ids` IS empty — the grid resolves to the constrained max
//!     WITHOUT driving the Taffy grid builder.
//!
//! ── Why this gap is real (DEDUP) ──
//! A worktree-wide scan of the existing grid suite — `seam_p4_10_grid_*`,
//! `seam_gate_6_grid_per_child_rects`, `probe_p413_cov_layout_grid_*`
//! (single-cell, auto-track, fr-columns, minmax, gap, row-span,
//! gap-row-origins) — shows EVERY grid test supplies at least one child
//! (and so always takes the populated `lay_out_grid_with_rects_runtime`
//! branch). NONE constructs a grid with tracks-but-no-children, so neither
//! empty-grid fallback (the `child_ids.is_empty()` arms in both `layout`
//! and `__lay_out_children`) has any coverage. This probe fills that gap
//! from the positive (robustness/correctness) side.
//!
//! ── Seam ──
//! ```text
//! Runtime::layout(viewport)
//!   -> layout_subtree(root = empty Grid)
//!        Grid::layout: child_ids.is_empty() -> c.constrain(c.max)   (grid.rs L228)
//!        bounds.insert(root_id, Rect(0,0,viewport))                 (runtime.rs L7638)
//!   -> layout_subtree_children
//!        Grid::__lay_out_children: child_ids.is_empty() -> Vec::new() (grid.rs L304-306)
//!   Grid::children(out) -> out stays empty                          (grid.rs L256-261)
//! ```
//!
//! ── Observable (meaningful, band-aid-immune) ──
//! Drive the PRODUCTION layout path for an empty `Grid` over a definite
//! viewport, then read the runtime's `WidgetBounds` sidecar
//! (`bounds_for_test_support()`) — the real layout-engine output:
//!   - the layout pass COMPLETES (the call returns; a panic in either
//!     empty-grid arm would abort the test → the whole test is the
//!     no-panic witness),
//!   - the root grid HAS a bounds entry, and it is FINITE and resolves to
//!     the constrained max == the viewport (the `c.constrain(c.max)`
//!     fallback), distinct in BOTH dimensions so a collapsed/NaN/zero size
//!     is caught,
//!   - the grid reports ZERO children, so there are ZERO child bounds.
//!
//! Each assertion would FAIL on a real regression:
//!   - a non-finite or zero root size means the empty-grid fallback
//!     produced a degenerate size instead of `constrain(max)`;
//!   - a width != height (50 row of 40-track choice: viewport is 130×90,
//!     asymmetric) check defeats a square-collapse;
//!   - a non-empty children list / any child bounds means the empty grid
//!     fabricated a phantom child rect.
//! The viewport is asymmetric (130 ≠ 90) so a width/height swap or a
//! single-axis collapse cannot vacuously satisfy it.
//!
//! ── Outcome contract ──
//! GREEN if the empty grid resolves to a finite constrained-max size with
//! no children and no panic (the correct robustness behavior). If it FAILS
//! that is a VALID RED witness of coverage-surfaced v0.1 behavior — DO NOT
//! fix / weaken / `#[ignore]`.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-widgets \
//!   --test probe_p413_cov_layout_grid_empty_zero_children_finite_root
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use common::on_main;
use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::GridTrack;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::Grid;

/// Drive the production layout path for an empty `grid` under `viewport`
/// and return `(root_rect, child_count)` read from the runtime's
/// `WidgetBounds` sidecar. Mirrors the `production_child_rects` harness in
/// the sibling grid probes (`probe_p413_cov_layout_grid_single_cell_*`),
/// but reads back the ROOT bounds + child count rather than per-child
/// rects, since the empty grid has no children to read.
fn production_root_and_child_count(grid: Grid, viewport: Size) -> (Rect, usize) {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(17).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(grid));
        runtime.set_root(root_id);

        // The whole point: this must NOT panic for an empty grid. Both
        // empty-grid fallbacks (Grid::layout's constrain(max) short-circuit
        // and Grid::__lay_out_children's `Vec::new()` early-return) run
        // inside this call.
        runtime.layout(viewport);

        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("empty grid root present in arena")
            .children(&mut child_ids);

        let bounds = runtime.bounds_for_test_support();
        let root_rect = bounds
            .get(root_id)
            .expect("empty grid root must still have a bounds entry after Runtime::layout");

        (root_rect, child_ids.len())
    })
}

/// POSITIVE-PATH: a grid with tracks defined but ZERO children lays out
/// without panic, the root resolves to the finite constrained-max
/// (viewport) size, and there are zero child bounds.
#[test]
fn empty_grid_resolves_to_finite_constrained_max_with_no_children() {
    // Asymmetric viewport (130 ≠ 90) so a width/height swap or a
    // single-axis collapse cannot vacuously satisfy the size assertion.
    const VIEW_W: f32 = 130.0;
    const VIEW_H: f32 = 90.0;
    const EPS: f32 = 0.5;

    let (root_rect, child_count) = on_main(|| {
        // Tracks DEFINED, but NO children added — the empty-grid case.
        let grid = Grid::new()
            .columns(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
            .rows(vec![GridTrack::Px(40.0)])
            .gap(10.0);
        production_root_and_child_count(
            grid,
            Size {
                width: VIEW_W,
                height: VIEW_H,
            },
        )
    });

    // ── No phantom children. ──
    // The grid declared no children, so `children(...)` must yield none,
    // and there must be no child bounds. A non-zero count means the empty
    // grid fabricated a phantom child (e.g. an off-by-one in the inline
    // drain) — band-aid-immune: 0 children cannot vacuously satisfy a
    // "> 0" expectation, and the exact == 0 catches any leak.
    assert_eq!(
        child_count, 0,
        "P4.13 cov (empty grid, no children): a Grid with tracks but ZERO child* calls must \
         report exactly 0 children through the production path, got {child_count}"
    );

    // ── Root bounds are FINITE. ──
    // Defeats a NaN/Inf size leaking out of the empty-grid fallback (e.g.
    // if the fallback had tried to divide tracks among zero children).
    assert!(
        root_rect.origin.x.is_finite()
            && root_rect.origin.y.is_finite()
            && root_rect.size.width.is_finite()
            && root_rect.size.height.is_finite(),
        "P4.13 cov (empty grid, finite): empty-grid root bounds must be finite, got {root_rect:?}"
    );

    // ── Root resolves to the constrained MAX (== viewport). ──
    // LOAD-BEARING: the `Grid::layout` empty-grid arm returns
    // `c.constrain(c.max)`; with a tight root viewport constraint
    // (min == max == viewport) that is exactly the viewport size. The
    // asymmetric viewport (130 ≠ 90) means a square-collapse or an
    // axis-swap is caught, and a zero/degenerate size fails the width/
    // height checks below.
    assert!(
        (root_rect.size.width - VIEW_W).abs() <= EPS,
        "P4.13 cov (empty grid, width): empty-grid root must resolve to the constrained-max \
         width {VIEW_W} (the `c.constrain(c.max)` fallback under the tight root viewport), got \
         {} (rect {root_rect:?})",
        root_rect.size.width
    );
    assert!(
        (root_rect.size.height - VIEW_H).abs() <= EPS,
        "P4.13 cov (empty grid, height): empty-grid root must resolve to the constrained-max \
         height {VIEW_H} (the `c.constrain(c.max)` fallback under the tight root viewport), got \
         {} (rect {root_rect:?})",
        root_rect.size.height
    );

    // Sanity: the root anchors at the viewport origin (0, 0). Not the
    // load-bearing assertion (origin placement of the root is trivial),
    // but a non-zero origin here would mean the fixture is wrong.
    assert!(
        root_rect.origin.x.abs() <= EPS && root_rect.origin.y.abs() <= EPS,
        "empty-grid root must anchor at viewport origin (0, 0), got ({}, {})",
        root_rect.origin.x,
        root_rect.origin.y
    );
}
