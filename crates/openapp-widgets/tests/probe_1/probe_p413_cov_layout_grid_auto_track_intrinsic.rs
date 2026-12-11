//! Phase 4.13 COVERAGE-COMPLETION probe — POSITIVE-PATH correctness.
//!
//! DIMENSION: layout / measure — Grid `GridTrack::Auto` column-track sizing
//! through the GENUINE PRODUCTION Runtime path.
//!
//! CASE: a 1-row grid with `columns = [Auto, Px(50)]` and one child per
//! column. An `Auto` column is specified by CSS / `grid_track_to_minmax`
//! (layout_ctx.rs ~L1023) to size to its INTRINSIC content. The sibling
//! `Px(50)` column is fixed at 50. This probe pins what the `Auto` column
//! TRACK actually resolves to — content-sized vs collapsed — read from the
//! child's RESOLVED ABSOLUTE bounds after `Runtime::layout`.
//!
//! ── Why this gap is real (DEDUP) ──
//! A worktree-wide grep shows `GridTrack::Auto` is NEVER used as a *column*
//! track anywhere in the test suite, and is NEVER exercised through the
//! production Runtime Grid-widget path:
//!   - `seam_p4_10_grid_widget_production_placement.rs` (this crate) drives
//!     the production Runtime path but uses `Px`-ONLY tracks — it pins cell
//!     ORIGINS for fixed tracks, never what an `Auto` track resolves to.
//!   - `crates/openapp-layout/tests/misc_3/seam_p4_10_red_grid_col_row_per_child_rects.rs`
//!     and `seam_gate_6_grid_per_child_rects.rs` use `Px`-only tracks at the
//!     PRIMITIVE (`GridBuilder`) level.
//!   - `crates/openapp-layout/tests/misc_2/probe_p413_cov_layout_grid_fr_columns_split_half.rs`
//!     (the sibling 4.13 probe) covers `Fr` COLUMNS at the PRIMITIVE
//!     `GridBuilder::__compute_with_child_rects` level — proportional
//!     free-space split, not intrinsic-content `Auto` sizing, and not the
//!     production Runtime widget path. It declares `rows(&[Auto])` only as
//!     scenery (a single Auto ROW), never asserting what that Auto track
//!     resolves to.
//! So the `GridTrack::Auto` arm of `grid_track_to_minmax` — `minmax(Auto,
//! Auto)`, the intrinsic-content track — is wholly UNCOVERED for what it
//! TRACKS, and entirely uncovered through production. This probe fills that
//! gap from the positive (correctness) side.
//!
//! ── Observable (meaningful, band-aid-immune) ──
//! Drive the PRODUCTION layout path (Runtime::layout + `__lay_out_children`)
//! for a `Grid` with `columns = [Auto, Px(50)]`, a `TestBox(70, 30)` content
//! leaf in the Auto column (col 0) and a `TestBox(50, 30)` in the Px column
//! (col 1), over a generous viewport. Read each child's RESOLVED ABSOLUTE
//! rect from the runtime's `WidgetBounds` sidecar
//! (`bounds_for_test_support().get(id)`) — the real layout-engine output,
//! not a test helper, not source text, not the parent Size.
//!
//! The assertions are real downstream geometry:
//!   - the `Px(50)` sibling's resolved width ≈ 50 (the fixed track is
//!     unaffected — the discriminating control),
//!   - the `Auto`-column child's resolved width is > 0 AND tracks the
//!     intrinsic content (≈ the 70px leaf), i.e. the Auto column sizes to
//!     content,
//!   - the two children have DISTINCT origins (the Px column starts to the
//!     right of the content-sized Auto column, not stacked at x≈0).
//! Each would FAIL if the Auto track collapsed to zero, if it fell back to
//! the fixed sibling's width, or if the read-back lost the resolved width —
//! so the assertion is band-aid-immune and non-vacuous.
//!
//! ── Outcome contract ──
//! GREEN if `Auto` track sizing genuinely tracks intrinsic content. If it
//! FAILS that is a VALID RED witness of coverage-surfaced v0.1 behavior
//! (DO NOT fix / weaken / `#[ignore]`).
//!
//! OBSERVED at authoring (RED): the Auto column does NOT track the 70px
//! intrinsic content. The grid leaf carries no Taffy node context, so
//! `crate::measure::flex_grid_measure` reports `Size::ZERO` — the
//! `minmax(Auto, Auto)` track has a ZERO content floor and an `Auto` MAX
//! that, under a definite available space with free space left over, GROWS
//! to absorb ALL the leftover container width. With a 400px viewport and a
//! fixed 50px sibling, the Auto column resolved to 400 − 50 = 350px (and
//! the child filled the full 200px viewport height), NOT the 70px content.
//! So in v0.1 a grid `Auto` column behaves as "fill remaining free space"
//! (akin to `1fr`), NOT "size to intrinsic content" — the measure-less
//! grid leaf erases the intrinsic-content signal an `Auto` track is
//! specified to track. This is the coverage-surfaced divergence; it stays
//! RED (band-aid-immune) until grid leaves carry a real measure context.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-widgets \
//!   --test probe_p413_cov_layout_grid_auto_track_intrinsic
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
/// sidecar, in `Grid::children(...)` declaration order. Mirrors the
/// `production_child_rects` helper in
/// `seam_p4_10_grid_widget_production_placement.rs`.
fn production_child_rects(grid: impl FnOnce() -> Grid, viewport: Size) -> Vec<Rect> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(13).unwrap()));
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

/// Absolute tolerance for resolved track geometry. Taffy resolves grid
/// tracks in `f32`; a `Px(50)` track lands on exact 50.0 and an intrinsic
/// `TestBox(70, ..)` on 70.0 in practice, but a small epsilon keeps the
/// assertion robust to fractional rounding without admitting a wrong size.
const EPS: f32 = 0.5;

/// POSITIVE-PATH: an `Auto` column sizes to its intrinsic content, distinct
/// from a sibling fixed `Px(50)` column. The content leaf is 70px wide; the
/// fixed sibling is 50px. Through the production Runtime path the Auto
/// column should resolve to ~70 (content) and the Px column to ~50, with
/// the Px child starting to the right of the (non-zero-width) Auto column.
#[test]
fn grid_auto_column_tracks_intrinsic_content_distinct_from_fixed_sibling() {
    // Generous viewport so the grid is not space-constrained — the Auto
    // track is free to grow to content, the Px track is fixed at 50.
    const VIEW_W: f32 = 400.0;
    const VIEW_H: f32 = 200.0;
    // The content leaf in the Auto column. Its intrinsic 70px width is
    // what a content-sized Auto track must resolve to.
    const CONTENT_W: f32 = 70.0;
    const FIXED_W: f32 = 50.0;
    const CELL_H: f32 = 30.0;

    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                // Column 0 = Auto (sizes to content); column 1 = fixed 50px.
                .columns(vec![GridTrack::Auto, GridTrack::Px(FIXED_W)])
                // A single Auto row so the children size to their content row.
                .rows(vec![GridTrack::Auto])
                // decl #0 -> Auto column (col 0), a 70px-wide content leaf.
                .child_at(0, 0, test_box(CONTENT_W, CELL_H))
                // decl #1 -> Px(50) column (col 1), a 50px content leaf.
                .child_at(1, 0, test_box(FIXED_W, CELL_H))
        };
        production_child_rects(
            grid,
            Size {
                width: VIEW_W,
                height: VIEW_H,
            },
        )
    });

    assert_eq!(
        rects.len(),
        2,
        "grid must report 2 child rects through the production path, got {}",
        rects.len()
    );

    let auto_child = rects[0]; // Auto column (col 0)
    let fixed_child = rects[1]; // Px(50) column (col 1)

    // ── Control: the fixed Px(50) sibling track is unaffected. ──
    // This is the discriminating control: whatever happens to the Auto
    // track, the explicit fixed track must stay 50. If THIS fails the grid
    // track-sizing is broken in a different (non-Auto) way.
    assert!(
        (fixed_child.size.width - FIXED_W).abs() <= EPS,
        "the Px({FIXED_W}) sibling column must resolve to exactly {FIXED_W}px through the \
         production Grid layout, got width {} (rect {fixed_child:?})",
        fixed_child.size.width
    );

    // ── Core correctness: the Auto column sizes to its intrinsic content. ──
    // A content-sized Auto track must (a) be non-zero and (b) track the
    // 70px content leaf — NOT collapse to 0 (the v0.1 measure-less ZERO),
    // NOT fall back to the 50px fixed sibling.
    assert!(
        auto_child.size.width > EPS,
        "the Auto column must size to its intrinsic content (>0), got width {} (rect \
         {auto_child:?}). A 0-width Auto column is the v0.1 measure-LESS collapse: the grid \
         leaf carries no Taffy node context, so flex_grid_measure reports Size::ZERO and the \
         minmax(Auto, Auto) track resolves to that zero intrinsic.",
        auto_child.size.width
    );
    assert!(
        (auto_child.size.width - CONTENT_W).abs() <= EPS,
        "the Auto column must track its intrinsic content width (~{CONTENT_W}px content leaf), \
         got width {} (rect {auto_child:?}). A value of ~{FIXED_W} would mean it took the \
         fixed sibling's width; ~0 would mean it collapsed (measure-less).",
        auto_child.size.width
    );

    // ── Placement: the two columns are DISTINCT, contiguous, in order. ──
    // The Auto child anchors at x≈0; the Px child starts to the RIGHT of
    // the content-sized Auto column (at ~CONTENT_W), proving the Auto track
    // carried real extent that pushed the Px column over — not stacked at
    // x≈0 (which a zero-width Auto track would produce).
    assert!(
        auto_child.origin.x.abs() <= EPS,
        "the Auto-column child must anchor at the grid origin x≈0, got {} (rect {auto_child:?})",
        auto_child.origin.x
    );
    assert!(
        (fixed_child.origin.x - CONTENT_W).abs() <= EPS,
        "the Px-column child must start at the right edge of the content-sized Auto column \
         (x≈{CONTENT_W}), got {} (rect {fixed_child:?}). x≈0 means the Auto column collapsed \
         to zero width and the columns are stacked, not tiled.",
        fixed_child.origin.x
    );
    assert!(
        (auto_child.origin.x - fixed_child.origin.x).abs() > EPS,
        "the two columns must have DISTINCT origins (x {} vs {}); identical origins mean the \
         Auto column carried no extent and the cells collapsed onto each other",
        auto_child.origin.x,
        fixed_child.origin.x
    );
}
