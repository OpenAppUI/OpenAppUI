//! P4.13 COVERAGE — POSITIVE-PATH correctness probe for the Grid widget's
//! declaration-order ↔ placement parallelism through the genuine production
//! `Runtime::layout` path, made detectable by ASYMMETRIC track widths.
//!
//! # What this covers that the prior suite does not
//!
//! `seam_p4_10_grid_widget_production_placement.rs` scrambles the declared
//! cells, but it uses a UNIFORM 50px × 50px track grid. With uniform
//! tracks a zip MIS-PAIRING (rect[i] landing on the wrong declared child)
//! would still hand every child a plausible 50×50 size; only the ORIGINS
//! differ, and the seam test does indeed catch origin swaps. But it never
//! exercises the case where the per-child WIDTH is the discriminator.
//!
//! `probe_p413_cov_layout_grid_single_cell_child_size_tracks.rs` asserts a
//! single non-spanning child stretches to its asymmetric 80×40 cell — but
//! with only ONE child a zip mis-pairing is impossible to observe.
//!
//! This probe combines BOTH ideas to pin the load-bearing invariant the
//! `Grid::children()` extend order (grid.rs L256-261) and the parallel
//! `child_ids` / `placements` arrays (grid.rs L273-287) exist to uphold:
//! the runtime's positional `zip(children, child_rects)` must land each
//! resolved cell rect on the child that DECLARED that cell. With ASYMMETRIC
//! column widths the resolved WIDTH (not just the origin) becomes a unique
//! fingerprint of which cell a child was placed in, so a parallel-array or
//! children()-order desync produces a child whose width belongs to the
//! WRONG column.
//!
//! # Fixture
//!
//! columns = [Px(20), Px(80)]   (asymmetric — col 0 narrow, col 1 wide)
//! rows    = [Px(40)]
//! children declared SCRAMBLED so declaration index ≠ column index:
//!   decl #0 -> cell (column 1, row 0)  → wide  col → origin.x≈20, width≈80
//!   decl #1 -> cell (column 0, row 0)  → narrow col → origin.x≈0,  width≈20
//!
//! Each leaf is a tiny 5×5 `test_box`; the cell stretches it, so its
//! resolved WIDTH is the TRACK width of the cell it was actually placed in.
//!
//! # Seam
//!
//! ```text
//! Runtime::layout(viewport)
//!   -> layout_subtree_children
//!     -> Grid::__lay_out_children(ctx, arena, size)        (grid.rs L289)
//!       -> grid_helper::lay_out_grid_with_rects_runtime
//!         -> retired grid-builder `__compute_with_child_rects`
//!           -> openapp_layout::compute_grid_inner          (Taffy cell rects)
//!   -> zip(Grid::children(...), child_rects) -> per-child absolute bounds
//! ```
//!
//! `Grid::children()` extends `child_ids` in declaration order; the runtime
//! zips that exact order against the rect vector returned by
//! `__lay_out_children` (whose rects come back in `placements[]` order —
//! the SAME declaration order). The asymmetric tracks make any desync of
//! these two parallel orderings observable as a mismatched WIDTH.
//!
//! # Band-aid immunity / what each assertion catches
//!
//! - decl #0 (declared in the WIDE column) must resolve to width ≈ 80 AND
//!   origin.x ≈ 20. If the zip handed it col 0's rect, its width would be
//!   ~20 and its origin.x ~0 → FAIL.
//! - decl #1 (declared in the NARROW column) must resolve to width ≈ 20 AND
//!   origin.x ≈ 0. A swap gives width ~80 / origin.x ~20 → FAIL.
//! - The two widths must be DISTINCT (20 ≠ 80) and SUM to the total track
//!   span (~100), proving neither collapsed and they didn't both grab the
//!   same column.
//! - A 5×5 leaf cannot vacuously satisfy a width-80 assertion; uniform-
//!   track tests cannot catch a mis-zip; a single-child test cannot catch a
//!   mis-zip. This combination is the unique discriminator.
//!
//! GREEN if the production grid zip is order-correct and the asymmetric
//! tracks land on the correctly-paired children. If it FAILS the parallel
//! ordering between `children()` and the placement/rect vectors has
//! desynced — a NEW witness; keep the RED honest (do not fix).
//!
//! Run (single named target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-widgets \
//!   --test probe_p413_cov_layout_grid_asymmetric_track_zip_pairs_declared_child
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
/// sidecar, in `Grid::children(...)` declaration order (the SAME order the
/// placements were declared in, which is exactly the order the runtime's
/// positional zip relies on).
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

/// Asymmetric two-column grid (`[Px(20), Px(80)]`) with children declared
/// in an order whose declaration index does NOT match its column index, so
/// the resolved WIDTH becomes a fingerprint of correct zip pairing.
#[test]
fn grid_asymmetric_track_zip_lands_each_rect_on_its_declared_child_via_production() {
    const NARROW_W: f32 = 20.0;
    const WIDE_W: f32 = 80.0;
    const ROW_H: f32 = 40.0;
    const LEAF: f32 = 5.0; // strictly smaller than either track in both axes

    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(NARROW_W), GridTrack::Px(WIDE_W)])
                .rows(vec![GridTrack::Px(ROW_H)])
                // SCRAMBLED: declaration index != column index.
                .child_at(1, 0, test_box(LEAF, LEAF)) // decl #0 -> WIDE col (1,0)
                .child_at(0, 0, test_box(LEAF, LEAF))
        }; // decl #1 -> NARROW col (0,0)
        production_child_rects(
            grid,
            Size {
                width: NARROW_W + WIDE_W, // 100
                height: ROW_H,
            },
        )
    });

    assert_eq!(
        rects.len(),
        2,
        "grid must report exactly two child rects through the production path, got {}",
        rects.len()
    );

    let decl0 = rects[0]; // declared in the WIDE column (1,0)
    let decl1 = rects[1]; // declared in the NARROW column (0,0)

    // LOAD-BEARING: decl #0 was declared in the WIDE column. The cell at
    // column 1 begins at x = 20 (after the 20px narrow track) and is 80
    // wide. If the zip mis-paired it with the narrow column's rect, its
    // width would be ~20 and its origin.x ~0.
    assert!(
        (decl0.size.width - WIDE_W).abs() < 1.0,
        "P4.13 cov (grid asymmetric zip): decl #0 declared at the WIDE column (1,0) of \
         columns=[Px({NARROW_W}),Px({WIDE_W})] must resolve to the WIDE track width {WIDE_W} \
         through the production Runtime::layout -> Grid::__lay_out_children -> \
         retired grid-builder `__compute_with_child_rects` zip. Its resolved width was {} — a value near \
         {NARROW_W} means the rect for the NARROW column was zipped onto this child (children() \
         order desynced from the placement/rect vectors).",
        decl0.size.width
    );
    assert!(
        (decl0.origin.x - NARROW_W).abs() < 1.0,
        "P4.13 cov (grid asymmetric zip): decl #0 (WIDE column 1) must anchor at x = {NARROW_W} \
         (after the {NARROW_W}px narrow track). Its origin.x was {} — origin.x near 0 means it \
         received the narrow column's cell rect (mis-zipped).",
        decl0.origin.x
    );

    // LOAD-BEARING: decl #1 was declared in the NARROW column. The cell at
    // column 0 begins at x = 0 and is 20 wide. A swap gives width ~80 /
    // origin.x ~20.
    assert!(
        (decl1.size.width - NARROW_W).abs() < 1.0,
        "P4.13 cov (grid asymmetric zip): decl #1 declared at the NARROW column (0,0) must \
         resolve to the NARROW track width {NARROW_W} through the production grid zip. Its \
         resolved width was {} — a value near {WIDE_W} means the WIDE column's rect was zipped \
         onto this child (parallel-array / children()-order desync).",
        decl1.size.width
    );
    assert!(
        decl1.origin.x.abs() < 1.0,
        "P4.13 cov (grid asymmetric zip): decl #1 (NARROW column 0) must anchor at x = 0. Its \
         origin.x was {} — origin.x near {NARROW_W} means it received the wide column's cell \
         rect (mis-zipped).",
        decl1.origin.x
    );

    // CROSS-CHECK: the two resolved widths must be DISTINCT and their sum
    // must cover the full track span (~100). This catches a degenerate case
    // where BOTH children somehow received the same column's rect (both ~80
    // or both ~20), which the per-child asserts above would each still flag,
    // but this makes the "they land on DIFFERENT, complementary cells"
    // invariant explicit.
    let total = decl0.size.width + decl1.size.width;
    assert!(
        (total - (NARROW_W + WIDE_W)).abs() < 1.5,
        "P4.13 cov (grid asymmetric zip): the two children must occupy the two DISTINCT columns, \
         so their widths must sum to the full track span {} (got {} + {} = {}). A different sum \
         means both grabbed the same column or a track collapsed.",
        NARROW_W + WIDE_W,
        decl0.size.width,
        decl1.size.width,
        total
    );
    assert!(
        (decl0.size.width - decl1.size.width).abs() > 1.0,
        "P4.13 cov (grid asymmetric zip): the two children's resolved widths must be DISTINCT \
         (one wide, one narrow) — got {} and {}. Equal widths mean the asymmetric tracks did not \
         differentiate the cells, defeating the discriminator.",
        decl0.size.width,
        decl1.size.width
    );

    // Both children share the single row → same origin.y (≈ 0) and the row
    // track height (≈ 40). Keeps the fixture honest; not the discriminator.
    for (label, r) in [("decl #0", decl0), ("decl #1", decl1)] {
        assert!(
            r.origin.y.abs() < 1.0,
            "{label} must anchor at row 0 origin.y = 0, got {}",
            r.origin.y
        );
        assert!(
            (r.size.height - ROW_H).abs() < 1.0,
            "{label} must resolve to the single row track height {ROW_H}, got {}",
            r.size.height
        );
    }
}
