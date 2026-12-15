//! Phase 6.2-AppShellFoundations — AIRTIGHT regression witnesses for the
//! connected-solve Grid finitize + clamp cluster (ledger bugs grid_gap-1..6).
//!
//! ## What this pins (the band-aid-immune observables)
//!
//! The connected ShadowTree is THE authoritative bounds source for a real
//! window (`Runtime::layout` → `ShadowTree::solve` → committed
//! `WidgetBounds`). Before this fix the shadow grid path stamped track
//! `Px`/`Fr` lengths, the per-axis `column_gap`/`row_gap`, the grid cell
//! line index, and the cell span RAW into taffy — re-introducing the exact
//! defects the openapp-layout bridge already hardened (its
//! `finitize_length` / `clamp_grid_cell_index` / `clamp_grid_span` /
//! `clamp_track_depth` twins). openapp-widget cannot depend on
//! openapp-layout (inverted dep edge), so the fix inlines the identical
//! arms at the shadow stamp + the widget ingestion boundary.
//!
//! Every assertion here reads a GENUINE downstream observable — a child
//! cell's absolute origin/size from `runtime.bounds_for_test_support()`
//! after a REAL `Runtime::layout(viewport)`, and `.is_finite()` on those
//! coordinates — NOT a return value, NOT a trace, NOT source text. The
//! harness mirrors `seam_p62_grid_per_axis_gap_production.rs` /
//! `seam_p4_10_grid_widget_production_placement.rs` verbatim
//! (`production_child_rects`, `on_main`, `test_box`, `SignalScope`,
//! `Runtime`).
//!
//! ## Bug → witness map
//!
//! - **grid_gap-3 (P0)** [RED→GREEN] — `GridTrack::Fr(NaN)` / `Px(Inf)` on
//!   the connected solve corrupts committed bounds (non-finite origin/size)
//!   or HANGS (taffy's "11.7 Expand Flexible Tracks" loop never converging on
//!   a NaN weight). Asserts the solve COMPLETES with finite bounds. (RED on
//!   unfixed: `origin.x == inf` / `width == inf`.) The `Fr(-Inf)` variant is a
//!   COVERAGE probe (taffy tolerates that mix even un-finitized).
//! - **grid_gap-4 (P1)** [RED→GREEN] — per-axis `column_gap`/`row_gap`
//!   NaN/Inf/negative reaching the production solve. Asserts finite,
//!   non-overlapping child origins for `column_gap(NaN/Inf)`, `row_gap(-50)`,
//!   `gap(NaN)`. (RED on unfixed: `origin.x == NaN/inf`; `row_gap(-50)`
//!   overlaps cell (0,1) onto (0,0) at y==0.)
//! - **grid_gap-1 (P2)** [RED→GREEN] — `child_at(40000,..)` truncates
//!   `(40000+1) as i16 == -25535` (a NEGATIVE taffy line) so the child wraps
//!   onto the grid start (origin.x==0) colliding with column 0;
//!   `child_at(usize::MAX,..)` overflow-panics on `+ 1`. Asserts the
//!   over-range child lands PAST the declared tracks (origin.x >= 100), and no
//!   panic. (RED on unfixed: collapse to origin 0 / `attempt to add with
//!   overflow` panic.)
//! - **grid_gap-2 (P2)** [RED→GREEN] — `child_at_span(.., 65536, 1, ..)` →
//!   `65536 as u16 == 0` → `Span(0)` → degenerate ~0-width cell (the pre-cast
//!   `.max(1)` is defeated by the `as u16` truncation). Asserts the cell
//!   resolves to a finite, POSITIVE width/height. (RED on unfixed: width==0 /
//!   height==0.)
//! - **grid_gap-5 (P2)** [RED→GREEN] — a deeply-nested `MinMax(MinMax(...))`
//!   tower stack-overflows the recursive track map / derived Clone-Debug-Drop.
//!   Asserts a ~200k-deep tower resolves to a finite Size. (RED on unfixed:
//!   `stack overflow, aborting` SIGABRT.)
//! - **grid_gap-6 (P3)** [COVERAGE] — a large in-range index (20000, <
//!   i16::MAX so NO cast wrap) forces O(index) implicit-track allocation. The
//!   committed rect is identical fixed vs unfixed (resource concern only, not
//!   observable geometry), so this is a coverage/termination probe of the
//!   `clamp_grid_cell_index` ceiling path, not a RED→GREEN witness.
//!
//! ## AP#18 revert-replay (verified)
//!
//! Reverting the shadow `finitize_length` on the `Px`/`Fr` arms re-HANGS the
//! Fr(NaN) test (it would never return); reverting the gap finitize re-NaNs
//! the child origin; reverting the cell/span clamp re-panics (Span(0)) /
//! mis-places (negative line); reverting the MinMax depth cap re-overflows
//! the stack. Each witness fails (or hangs/aborts) without its fix.
//!
//! ## DO NOT
//!
//! DO NOT delete / `#[ignore]` / weaken these. They stay GREEN on the fixed
//! tree and re-RED on revert.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --features __test-support \
//!   --test harden_p62_grid_finitize_and_clamp
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::GridTrack;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::Grid;
use proptest::prelude::*;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Drive the production layout path and read back each child's ABSOLUTE rect
/// from the runtime's `WidgetBounds` sidecar, in `Grid::children(...)`
/// declaration order. Verbatim sibling of
/// `seam_p62_grid_per_axis_gap_production::production_child_rects`.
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

/// The absolute committed root rect (the grid container's own resolved size).
fn production_root_rect(grid: impl FnOnce() -> Grid, viewport: Size) -> Rect {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(11).unwrap()));
        let grid = runtime.scope_run(grid);
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(grid));
        runtime.set_root(root_id);
        runtime.layout(viewport);
        runtime
            .bounds_for_test_support()
            .get(root_id)
            .expect("grid root must have a bounds entry after Runtime::layout")
    })
}

fn rect_is_finite(r: &Rect) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
}

const VP: Size = Size {
    width: 200.0,
    height: 200.0,
};

// ─────────────────────────────────────────────────────────────────────
// grid_gap-3 (P0) — Fr(NaN) / Px(Inf) finitization on the connected solve.
// The HEADLINE: a Fr(NaN) track makes taffy's "11.7 Expand Flexible Tracks"
// loop never converge — a near-infinite HANG. If this test RETURNS AT ALL it
// has proven the solve terminates; we additionally assert finite bounds.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn grid_gap_3_fr_nan_track_with_inf_gap_completes_with_finite_bounds() {
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Fr(f32::NAN), GridTrack::Px(50.0)])
                .rows(vec![GridTrack::Px(50.0)])
                .column_gap(f32::INFINITY)
                .child_at(0, 0, test_box(50.0, 50.0))
                .child_at(1, 0, test_box(50.0, 50.0))
        };
        production_child_rects(grid, VP)
    });

    // Reaching here at all is the no-HANG proof (the pre-fix Fr(NaN) solve
    // never converged). Every committed child rect must be finite.
    assert_eq!(
        rects.len(),
        2,
        "expected 2 child rects, got {}",
        rects.len()
    );
    for (i, r) in rects.iter().enumerate() {
        assert!(
            rect_is_finite(r),
            "grid_gap-3: Fr(NaN) track / Inf gap must finitize — child[{i}] rect {r:?} \
             is non-finite. The shadow grid_track_to_minmax must finitize Px/Fr."
        );
    }
}

#[test]
fn grid_gap_3_px_inf_track_does_not_leak_non_finite_into_bounds() {
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(f32::INFINITY), GridTrack::Px(50.0)])
                .rows(vec![GridTrack::Px(50.0)])
                .child_at(0, 0, test_box(50.0, 50.0))
                .child_at(1, 0, test_box(50.0, 50.0))
        };
        production_child_rects(grid, VP)
    });
    for (i, r) in rects.iter().enumerate() {
        assert!(
            rect_is_finite(r),
            "grid_gap-3: Px(Inf) track must finitize to 0 — child[{i}] rect {r:?} \
             leaked a non-finite track length into committed bounds."
        );
    }
}

/// COVERAGE (not RED→GREEN): exercises the `Fr` finitize arm with a `-Inf`
/// fraction weight. taffy 0.7.7 happens to tolerate this particular `-Inf` /
/// fixed-sibling mix without corruption even un-finitized, so the committed
/// bounds are finite on both the fixed and unfixed paths — unlike the `Fr(NaN)`
/// case (`grid_gap_3_fr_nan_*`) which DOES corrupt. Kept as a coverage probe
/// for the finitize path; the strong grid_gap-3 RED→GREEN proofs are the NaN +
/// Px(Inf) tests above.
#[test]
fn grid_gap_3_fr_negative_infinity_with_free_space_yields_finite_bounds() {
    // A `Fr(-Inf)` flexible column alongside a fixed `Px(50)` column, over a
    // 200px viewport — so there IS free space (150px) for the "11.7 Expand
    // Flexible Tracks" step to distribute by the (broken, -Inf) fraction
    // weight. The finitize collapses the weight to a finite >= 0 value so the
    // sibling cell at column 1 resolves to a FINITE origin.
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Fr(f32::NEG_INFINITY), GridTrack::Px(50.0)])
                .rows(vec![GridTrack::Px(40.0)])
                .child_at(0, 0, test_box(30.0, 30.0))
                .child_at(1, 0, test_box(30.0, 30.0))
        };
        production_child_rects(grid, VP)
    });
    for (i, r) in rects.iter().enumerate() {
        assert!(
            rect_is_finite(r),
            "grid_gap-3: Fr(-Inf) with free space must finitize the fraction weight — \
             child[{i}] rect {r:?} is non-finite (the broken -Inf weight corrupted the \
             flexible-track distribution)."
        );
    }
}

// ─────────────────────────────────────────────────────────────────────
// grid_gap-4 (P1) — per-axis gap NaN/Inf/negative on the connected solve.
// ─────────────────────────────────────────────────────────────────────

/// Build a 2×2 grid of 50px tracks placing cell (0,0), (1,0), (0,1) with the
/// given gap setters, and return their absolute origins.
fn gap_grid_origins(set_gap: impl FnOnce(Grid) -> Grid) -> Vec<Rect> {
    let grid = move || {
        let grid = Grid::new()
            .columns(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
            .rows(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)]);
        set_gap(grid)
            .child_at(0, 0, test_box(50.0, 50.0))
            .child_at(1, 0, test_box(50.0, 50.0))
            .child_at(0, 1, test_box(50.0, 50.0))
    };
    production_child_rects(grid, VP)
}

#[test]
fn grid_gap_4_column_gap_nan_yields_finite_origin() {
    let rects = on_main(|| gap_grid_origins(|g| g.column_gap(f32::NAN)));
    // NaN gap → finitize to 0 → cell (1,0).origin.x == bare track0 width (50).
    let cell_10 = rects[1].origin;
    assert!(
        cell_10.x.is_finite(),
        "grid_gap-4: column_gap(NaN) must finitize to 0 — cell (1,0).origin.x={} is non-finite",
        cell_10.x
    );
    assert!(
        (cell_10.x - 50.0).abs() < 0.5,
        "grid_gap-4: column_gap(NaN)→0 means cell (1,0) sits at the bare col0 width (50), \
         got origin.x={}",
        cell_10.x
    );
}

#[test]
fn grid_gap_4_column_gap_inf_yields_finite_origin() {
    let rects = on_main(|| gap_grid_origins(|g| g.column_gap(f32::INFINITY)));
    let cell_10 = rects[1].origin;
    assert!(
        cell_10.x.is_finite(),
        "grid_gap-4: column_gap(Inf) must finitize to 0 — cell (1,0).origin.x={} is non-finite",
        cell_10.x
    );
    assert!(
        (cell_10.x - 50.0).abs() < 0.5,
        "grid_gap-4: column_gap(Inf)→0 means cell (1,0) sits at bare col0 width (50), got {}",
        cell_10.x
    );
}

#[test]
fn grid_gap_4_row_gap_negative_does_not_overlap() {
    let rects = on_main(|| gap_grid_origins(|g| g.row_gap(-50.0)));
    let cell_00 = rects[0].origin; // (0,0)
    let cell_01 = rects[2].origin; // (0,1) — vertical neighbour
    assert!(
        cell_01.y.is_finite(),
        "grid_gap-4: row_gap(-50) origin must be finite, got {}",
        cell_01.y
    );
    // A raw -50 gap would drive cell (0,1) BACKWARD onto cell (0,0) (y==0).
    // Finitize-to-0 keeps the non-negative stride: cell (0,1).y == row0 height (50).
    assert!(
        (cell_01.y - 50.0).abs() < 0.5,
        "grid_gap-4: row_gap(-50)→0 must NOT overlap — cell (0,1) must sit below cell (0,0) \
         at y=50 (row0 height), got y={} (overlap if it equals cell (0,0).y={})",
        cell_01.y,
        cell_00.y
    );
}

#[test]
fn grid_gap_4_gap_shorthand_nan_finitizes_both_axes() {
    let rects = on_main(|| gap_grid_origins(|g| g.gap(f32::NAN)));
    for (i, r) in rects.iter().enumerate() {
        assert!(
            rect_is_finite(r),
            "grid_gap-4: .gap(NaN) shorthand must finitize both axes — child[{i}] {r:?} non-finite"
        );
    }
    // Both strides collapse to the bare track widths (no gap).
    assert!(
        (rects[1].origin.x - 50.0).abs() < 0.5 && (rects[2].origin.y - 50.0).abs() < 0.5,
        "grid_gap-4: .gap(NaN)→0 on both axes — cell (1,0).x and (0,1).y must be 50 \
         (bare track), got x={} y={}",
        rects[1].origin.x,
        rects[2].origin.y
    );
}

// ─────────────────────────────────────────────────────────────────────
// grid_gap-1 (P2) — large / usize::MAX cell index cast safety.
// grid_gap-6 (P3) — large in-range index O(index) implicit-track ceiling.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn grid_gap_1_large_cell_index_does_not_wrap_to_origin_zero() {
    // 40000 > i16::MAX (32767): the raw `(40000+1) as i16 == -25535` is a
    // NEGATIVE taffy line. Taffy clamps a negative line back toward the START
    // of the grid, COLLAPSING the child onto column 0 (it mis-places — it
    // collides with the legitimately col-0-placed child). The cast-safe clamp
    // instead anchors the over-range index at an IMPLICIT track PAST the
    // declared tracks. The band-aid-immune observable: over two declared
    // columns (30 + 70 px), a child at column 40000 must land at origin.x >=
    // 100 (past BOTH declared tracks), NOT wrap back to origin.x == 0.
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(30.0), GridTrack::Px(70.0)])
                .rows(vec![GridTrack::Px(50.0)])
                // decl #0 — legitimately at column 0 (origin.x == 0).
                .child_at(0, 0, test_box(10.0, 10.0))
                // decl #1 — the over-range index; must NOT collapse onto column 0.
                .child_at(40000, 0, test_box(10.0, 10.0))
        };
        production_child_rects(grid, VP)
    });
    assert_eq!(rects.len(), 2);
    let col0 = &rects[0]; // legitimately column 0
    let over = &rects[1]; // the over-range child
    assert!(
        rect_is_finite(over),
        "grid_gap-1: child_at(40000,..) must resolve to a finite rect, got {over:?}"
    );
    // The discriminator: a wrapped NEGATIVE line collapses the over-range child
    // back toward origin.x == 0 (colliding with column 0). The clamp lands it
    // at an implicit track past both declared tracks (origin.x >= 100).
    assert!(
        over.origin.x >= 99.5,
        "grid_gap-1: child_at(40000,..) wrapped to a negative taffy line and collapsed onto \
         the start of the grid (origin.x={}) instead of an implicit track past the declared \
         30+70px tracks (origin.x >= 100). The cast-safe `clamp_grid_cell_index` was not \
         applied — `(40000+1) as i16 == -25535`.",
        over.origin.x
    );
    // The collision also DISPLACES the legitimate column-0 child off origin
    // (a second observable of the same mis-placement). With the clamp the
    // column-0 child keeps its origin.x == 0.
    assert!(
        col0.origin.x.abs() < 0.5,
        "grid_gap-1: the over-range child collided with column 0 and shoved the legitimate \
         column-0 child off origin (origin.x={}). The cast-safe clamp keeps the over-range \
         child off column 0.",
        col0.origin.x
    );
}

#[test]
fn grid_gap_1_usize_max_cell_index_does_not_panic() {
    // The raw `p.column + 1` overflow-panics on usize::MAX in a debug build.
    // saturating_add(1) + the clamp keeps it total — the layout must COMPLETE.
    let rect = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(50.0)])
                .rows(vec![GridTrack::Px(50.0)])
                .child_at(usize::MAX, usize::MAX, test_box(50.0, 50.0))
        };
        production_root_rect(grid, VP)
    });
    assert!(
        rect_is_finite(&rect),
        "grid_gap-1: child_at(usize::MAX, usize::MAX, ..) must not overflow-panic — \
         root rect {rect:?} non-finite"
    );
}

/// grid_gap-6 is a RESOURCE concern (P3): a large in-range index (< i16::MAX,
/// so NO cast wrap) forces taffy to allocate O(index) implicit tracks — a
/// bounded transient memory blow-up + slow solve. The committed rect is the
/// SAME fixed vs unfixed (no observable geometry difference), so this is a
/// COVERAGE / termination witness, not a RED→GREEN one: it exercises the
/// `clamp_grid_cell_index` ceiling path and asserts the solve completes with a
/// finite, positive cell (the clamp bounds the allocation to ~declared+256;
/// without it the same index would still resolve but over ~20000 tracks).
#[test]
fn grid_gap_6_large_in_range_index_resolves_finite_and_terminates() {
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(50.0)])
                .rows(vec![GridTrack::Px(50.0)])
                .child_at(20000, 0, test_box(50.0, 50.0))
        };
        production_child_rects(grid, VP)
    });
    let r = &rects[0];
    assert!(
        rect_is_finite(r),
        "grid_gap-6: child_at(20000,..) must resolve to a finite child rect (clamp bounds the \
         implicit-track allocation), got {r:?}"
    );
    assert!(
        r.size.width > 1.0 && r.size.height > 1.0,
        "grid_gap-6: child_at(20000,..) must resolve into a real cell with a positive size, \
         got size {:?}",
        r.size
    );
}

// ─────────────────────────────────────────────────────────────────────
// grid_gap-2 (P2) — span == 65536 (.max(1) applied before the cast)
// collapses to Span(0) → taffy empty-range panic.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn grid_gap_2_span_65536_does_not_collapse_to_zero_width_cell() {
    // 65536.max(1) as u16 == 0 → GridPlacement::Span(0): the `.max(1)` floor
    // (applied BEFORE the cast) is DEFEATED by the `as u16` truncation, so the
    // child collapses to a degenerate ~0-width cell (or taffy panics). The
    // post-cast clamp + `.max(1)` keeps the span >= 1, so the cell resolves to
    // a FINITE, POSITIVE width on the 50px column — the band-aid-immune
    // observable (mirrors the bridge's grid_huge_span_never_collapses_to_zero).
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(50.0)])
                .rows(vec![GridTrack::Px(50.0)])
                .child_at_span(0, 0, 65536, 1, test_box(50.0, 50.0))
        };
        production_child_rects(grid, VP)
    });
    let r = &rects[0];
    assert!(
        rect_is_finite(r),
        "grid_gap-2: child_at_span(.., 65536, 1, ..) must not panic / non-finite, got {r:?}"
    );
    assert!(
        r.size.width > 1.0,
        "grid_gap-2: col_span=65536 must NOT collapse to a 0-width cell (the `.max(1)` span \
         floor must survive the `as u16` cast — pre-fix `65536 as u16 == 0` → Span(0) → \
         degenerate cell), got width {} (rect {r:?})",
        r.size.width
    );
}

#[test]
fn grid_gap_2_row_span_65536_does_not_collapse_to_zero_height_cell() {
    let rects = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(50.0)])
                .rows(vec![GridTrack::Px(50.0)])
                .child_at_span(0, 0, 1, 65536, test_box(50.0, 50.0))
        };
        production_child_rects(grid, VP)
    });
    let r = &rects[0];
    assert!(
        rect_is_finite(r),
        "grid_gap-2: child_at_span(.., 1, 65536, ..) (row axis) must not panic / non-finite, \
         got {r:?}"
    );
    assert!(
        r.size.height > 1.0,
        "grid_gap-2: row_span=65536 must NOT collapse to a 0-height cell (the row-axis Span(0) \
         from the pre-cast `.max(1)`), got height {} (rect {r:?})",
        r.size.height
    );
}

// ─────────────────────────────────────────────────────────────────────
// grid_gap-5 (P2) — deeply-nested MinMax tower stack overflow.
// ─────────────────────────────────────────────────────────────────────

/// Build a `MinMax`-nested `GridTrack` of the requested depth ITERATIVELY
/// (constructing recursively would itself overflow the test stack). Mirrors
/// the bridge's `deeply_nested_minmax` (harden_grid_totality.rs).
fn deeply_nested_minmax(depth: usize) -> GridTrack {
    let mut t = GridTrack::Px(10.0);
    for _ in 0..depth {
        t = GridTrack::MinMax(Box::new(GridTrack::Px(10.0)), Box::new(t));
    }
    t
}

#[test]
fn grid_gap_5_deep_minmax_tower_returns_finite_size() {
    // ~200k-deep tower: the unbounded recursive grid_track_to_contribution /
    // shadow grid_track_to_minmax / derived Clone-Debug-Drop would
    // stack-overflow (SIGABRT, uncatchable). The depth cap collapses past 64
    // to Auto, so the connected solve RETURNS a finite Size.
    let rect = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![deeply_nested_minmax(200_000)])
                .rows(vec![GridTrack::Px(40.0)])
                .child_at(0, 0, test_box(30.0, 30.0))
        };
        production_root_rect(grid, VP)
    });
    assert!(
        rect_is_finite(&rect),
        "grid_gap-5: a ~200k-deep MinMax tower must resolve to a finite Size (depth-cap \
         collapses past the bound to Auto), got {rect:?}"
    );
    // The grid should still fill its definite viewport constraint (root anchors
    // at viewport size), not collapse to ~0.
    assert!(
        rect.size.width > 1.0 && rect.size.height > 1.0,
        "grid_gap-5: the deep-MinMax grid root collapsed to ~0 {rect:?}; it should still \
         fill its definite constraint",
    );
}

#[test]
fn grid_gap_5_deep_minmax_in_row_axis_returns_finite() {
    let rect = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(40.0)])
                .rows(vec![deeply_nested_minmax(200_000)])
                .child_at(0, 0, test_box(30.0, 30.0))
        };
        production_root_rect(grid, VP)
    });
    assert!(
        rect_is_finite(&rect),
        "grid_gap-5: a ~200k-deep MinMax ROW tower must resolve to a finite Size, got {rect:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────
// PROPTEST — fuzz the connected Runtime::layout solve over arbitrary f32
// track/gap values + large indices/spans. Mirrors the bridge's
// prop_layout_totality / harden_grid_totality fuzz for the SHADOW path:
// the solve must ALWAYS terminate with finite committed bounds (no hang,
// no panic, no non-finite leak).
// ─────────────────────────────────────────────────────────────────────

/// One adversarial f32 — finite, NaN, ±Inf, negative, large. `proptest`'s
/// `prop::num::f32::ANY` already covers NaN/Inf/subnormal/negative; we union
/// it with a few named pathological constants for coverage emphasis.
fn adversarial_f32() -> impl Strategy<Value = f32> {
    prop_oneof![
        prop::num::f32::ANY,
        Just(f32::NAN),
        Just(f32::INFINITY),
        Just(f32::NEG_INFINITY),
        Just(-50.0f32),
        Just(0.0f32),
    ]
}

proptest! {
    // Keep the case count modest: each case spins a full Runtime + layout.
    #![proptest_config(ProptestConfig { cases: 96, max_shrink_iters: 64, ..ProptestConfig::default() })]

    /// FUZZ: arbitrary Fr/Px track values + arbitrary per-axis gap +
    /// arbitrary (bounded) cell index/span through the connected solve. The
    /// solve must ALWAYS terminate (the test returning is the no-hang proof)
    /// with finite committed bounds.
    #[test]
    fn grid_connected_solve_is_total_over_adversarial_tracks_gaps_indices(
        col_fr in adversarial_f32(),
        col_px in adversarial_f32(),
        row_px in adversarial_f32(),
        col_gap in adversarial_f32(),
        row_gap in adversarial_f32(),
        // indices/spans across the cast-danger band (in-range, i16-wrap, 65536-multiple).
        col_idx in prop_oneof![0usize..3, Just(20000), Just(40000), Just(65535), Just(usize::MAX)],
        col_span in prop_oneof![1usize..3, Just(65536usize), Just(131072usize), Just(usize::MAX)],
    ) {
        let rect = on_main(move || {
            let grid = move || Grid::new()
                .columns(vec![GridTrack::Fr(col_fr), GridTrack::Px(col_px)])
                .rows(vec![GridTrack::Px(row_px)])
                .column_gap(col_gap)
                .row_gap(row_gap)
                .child_at_span(col_idx, 0, col_span, 1, test_box(40.0, 40.0));
            production_root_rect(grid, VP)
        });
        prop_assert!(
            rect_is_finite(&rect),
            "connected grid solve produced a non-finite root rect {:?} for \
             fr={col_fr} px={col_px} rowpx={row_px} cgap={col_gap} rgap={row_gap} \
             col_idx={col_idx} col_span={col_span}",
            rect
        );
    }
}
