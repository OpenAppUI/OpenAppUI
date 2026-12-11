//! P4.10.14 (architectural_debt Entry 14) — PRODUCTION-PATH witness for
//! the Grid widget's col/row cell placement + spanning.
//!
//! This is the band-aid-immune sibling of
//! `crates/openapp-layout/tests/misc_3/seam_p4_10_red_grid_col_row_per_child_rects.rs`.
//! That layout-crate witness drives the `GridBuilder` *primitive*
//! directly and reads the resolved Taffy node. This one drives the
//! GENUINE PRODUCTION layout path — the same entry point a real
//! grid-laying widget hits in a running app:
//!
//! ```text
//! Runtime::layout(viewport)
//!   -> layout_subtree
//!     -> layout_subtree_children
//!       -> Grid::__lay_out_children(ctx, arena, size)   (Widget hook)
//!         -> grid_helper::lay_out_grid_with_rects_runtime
//!           -> retired grid-builder `__compute_with_child_rects`
//!             -> openapp_layout::compute_grid_inner       (applies col/row
//!                                                          + span placement)
//!   -> zip(Grid::children(...), child_rects) -> per-child absolute bounds
//! ```
//!
//! The assertion is on each child's RESOLVED ABSOLUTE RECT, read from the
//! runtime's per-window `WidgetBounds` sidecar after `Runtime::layout` —
//! the real layout-engine output, NOT a test-only helper, NOT source
//! text, NOT the parent size. Only genuinely applying the declared
//! `(column, row)` (and span) as Taffy grid placements through the
//! production `Grid::__lay_out_children` chain lands the children in
//! their cells and greens this.
//!
//! # AP#15 band-aid-immune / AP#18 revert-replay
//!
//! Reverting the layout-crate wiring (restoring the `_col`/`_row` discard
//! in `compute_grid_inner`) makes Taffy auto-flow every child to the
//! origin, so the distinct-cell asserts here FAIL — this witness re-REDs.
//! Reverting the widget consumer (`Grid::__lay_out_children` /
//! `grid_helper`) makes the production path return no rects, so the
//! runtime falls back to placing children at the parent origin and the
//! distinct-cell asserts FAIL. The witness greens only when BOTH the
//! primitive placement AND the production consumer are genuinely wired.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-widgets \
//!   --test seam_p4_10_grid_widget_production_placement
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use common::{on_main, test_box};
use openapp_geo::{Size, WidgetId};
use openapp_layout::GridTrack;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::Grid;

/// Drive the production layout path for `grid` under `viewport` and read
/// back each child's ABSOLUTE rect (root-relative) from the runtime's
/// `WidgetBounds` sidecar, in `Grid::children(...)` declaration order
/// (the same order the placements were declared in).
fn production_child_rects(
    grid: impl FnOnce() -> Grid,
    viewport: Size,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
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

/// CANONICAL DISCRIMINATING SCENARIO (driven end-to-end through the real
/// `Runtime::layout` production path): a 2×2 grid of fixed 50px tracks
/// with four children declared in a SCRAMBLED cell order.
///
/// **Why scrambled, not natural order.** A 2×2 grid populated in natural
/// declaration order — (0,0),(1,0),(0,1),(1,1) — is NOT a discriminator:
/// Taffy's grid AUTO-FLOW already walks declared children into successive
/// cells in exactly that order, so the four children land in those four
/// cells WITHOUT any placement wiring (the layout-crate witness header
/// documents this). To force a separation between "cells honored" and
/// "cells auto-flowed", the children are declared in an order that does
/// NOT match auto-flow's walk:
///   decl #0 -> cell (1,1)   decl #1 -> cell (0,0)
///   decl #2 -> cell (1,0)   decl #3 -> cell (0,1)
/// Auto-flow (cell discarded) would place them by DECLARATION INDEX:
///   #0->(0,0) #1->(1,0) #2->(0,1) #3->(1,1).
/// Honored placement puts each at its DECLARED cell. The two outcomes
/// disagree on every child, so only genuine placement greens this.
#[test]
fn seam_grid_widget_places_children_in_declared_cells_via_production_layout() {
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
                .rows(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
                // SCRAMBLED declaration order (see rustdoc) — declaration
                // order matches `Grid::children(...)` for the runtime zip.
                .child_at(1, 1, test_box(50.0, 50.0)) // decl #0 -> (1,1) origin (50,50)
                .child_at(0, 0, test_box(50.0, 50.0)) // decl #1 -> (0,0) origin (0,0)
                .child_at(1, 0, test_box(50.0, 50.0)) // decl #2 -> (1,0) origin (50,0)
                .child_at(0, 1, test_box(50.0, 50.0))
        }; // decl #3 -> (0,1) origin (0,50)
        production_child_rects(
            grid,
            Size {
                width: 100.0,
                height: 100.0,
            },
        )
    });

    assert_eq!(
        rects.len(),
        4,
        "grid must report 4 child rects through the production path, got {}",
        rects.len()
    );

    // Expected origin per DECLARATION INDEX (honored placement). These
    // DIFFER from the auto-flow result on every child, so a passing run
    // proves the declared cell is genuinely applied — not auto-flowed.
    let expected = [
        (50.0_f32, 50.0_f32), // decl #0 declared at (1,1)
        (0.0, 0.0),           // decl #1 declared at (0,0)
        (50.0, 0.0),          // decl #2 declared at (1,0)
        (0.0, 50.0),          // decl #3 declared at (0,1)
    ];
    // The auto-flow (unwired) origins, for the failure message contrast.
    let autoflow = [(0.0_f32, 0.0_f32), (50.0, 0.0), (0.0, 50.0), (50.0, 50.0)];
    for (i, (exp_x, exp_y)) in expected.iter().enumerate() {
        let r = rects[i];
        assert!(
            (r.origin.x - *exp_x).abs() < 0.5 && (r.origin.y - *exp_y).abs() < 0.5,
            "P4.10.14 (ARCH §6.1): grid child #{i} (scrambled fixture) must land at its \
             DECLARED cell origin ({exp_x}, {exp_y}) through the production \
             Runtime::layout -> Grid::__lay_out_children -> \
             retired grid-builder `__compute_with_child_rects` chain. It resolved to ({}, {}). The \
             auto-flow (cell-discarded) origin for this declaration index is {:?}; \
             resolving there means the col/row placement is discarded in \
             compute_grid_inner (or the Grid consumer is unwired). Grid is still \
             placement-blind in production.",
            r.origin.x,
            r.origin.y,
            autoflow[i]
        );
    }

    // The four cells must also be DISTINCT (no collapse).
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            let a = rects[i].origin;
            let b = rects[j].origin;
            assert!(
                (a.x - b.x).abs() > 0.5 || (a.y - b.y).abs() > 0.5,
                "grid children #{i} and #{j} share origin ({}, {}) — cells are not \
                 distinct, placement is not honored in production",
                a.x,
                a.y
            );
        }
    }
}

/// SPANNING SCENARIO (driven through the production path): a 3-column ×
/// 2-row grid of 40px tracks. A header child spans all 3 columns of row 0
/// (`child_at_span(0, 0, 3, 1, ...)`); a body child sits in cell (1, 1).
///
/// WIRED: the header's resolved WIDTH covers 3 tracks (≈ 120px, anchored
/// at x = 0); the body lands at cell (1,1) origin (40, 40).
///
/// UNWIRED (no span / no placement): the header would occupy a single
/// 40px cell and/or auto-flow, and the body would not land at (40, 40).
#[test]
fn seam_grid_widget_spanning_child_covers_declared_track_range_via_production_layout() {
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![
                    GridTrack::Px(40.0),
                    GridTrack::Px(40.0),
                    GridTrack::Px(40.0),
                ])
                .rows(vec![GridTrack::Px(40.0), GridTrack::Px(40.0)])
                // header: row 0, spans all 3 columns (ARCH §6.1 `0, 0..3`,
                // expressed column-first with an explicit span).
                .child_at_span(0, 0, 3, 1, test_box(10.0, 10.0))
                // body: single cell (column 1, row 1).
                .child_at(1, 1, test_box(10.0, 10.0))
        };
        production_child_rects(
            grid,
            Size {
                width: 120.0,
                height: 80.0,
            },
        )
    });

    assert_eq!(
        rects.len(),
        2,
        "expected header + body rects, got {}",
        rects.len()
    );

    let header = rects[0];
    let body = rects[1];

    // Header anchored at column 0, row 0 → origin (0, 0).
    assert!(
        header.origin.x.abs() < 0.5 && header.origin.y.abs() < 0.5,
        "P4.10.14: spanning header must anchor at cell (0,0) origin (0,0), got ({}, {})",
        header.origin.x,
        header.origin.y
    );

    // Header WIDTH must cover all 3 columns (3 × 40 = 120). A single-cell
    // (unspanned) header would be ~40 wide; only a genuine col-span 3
    // placement stretches it across the track range. (Allow a small
    // tolerance for sub-pixel track resolution.)
    assert!(
        (header.size.width - 120.0).abs() < 1.0,
        "P4.10.14 (ARCH §6.1 spanning): the header declared with col_span 3 over three \
         40px columns must cover the full 120px track range through the production grid \
         layout. Its resolved width was {} — a single-cell width (~40) means the span \
         was not applied as a Taffy GridPlacement::Span.",
        header.size.width
    );

    // Body must land in cell (1, 1): origin (40, 40).
    assert!(
        (body.origin.x - 40.0).abs() < 0.5 && (body.origin.y - 40.0).abs() < 0.5,
        "P4.10.14: body child declared at cell (1,1) of a 40px-track grid must land at \
         origin (40, 40) through the production path, got ({}, {})",
        body.origin.x,
        body.origin.y
    );
}
