//! P4.13 COVERAGE — POSITIVE-PATH correctness probe for SIBLING-GRID
//! bounds ISOLATION through the genuine production `Runtime::layout` path.
//!
//! # What this covers that the prior suite does not
//!
//! Every existing grid test (`seam_p4_10_grid_widget_production_placement`,
//! `probe_p413_cov_layout_grid_single_cell_child_size_tracks`,
//! `probe_p413_cov_layout_grid_auto_track_intrinsic`, and the layout-crate
//! `seam_p4_10_red_grid_col_row_per_child_rects` family) drives ONE grid
//! as the arena ROOT. None places TWO sibling grids in the same tree, so
//! none exercises whether the grid path's synthetic-id / `widget_to_node`
//! sidecar collides ACROSS grids.
//!
//! That collision is the grid analogue of known defect B (synthetic-id
//! collision masked on simple trees, `flex_helper.rs synthetic_widget_id`
//! + shared `widget_to_node`) and defect E (bounds enumeration over
//! synthetic keys misses real flex-child bounds). The grid helper
//! (`grid_helper.rs lay_out_grid_with_rects_runtime`, L79-95) keeps the
//! sidecar ATTACHED (no `__bypass_sidecar()`), exactly like the flex
//! helper, and the runtime keys `widget_to_node` by the REAL child id —
//! so two grids whose children carry distinct real ids SHOULD resolve
//! to distinct, correct bounds. The L1/L6 known-defect probes cover the
//! flex/Column sidecar; grid was never tested for cross-instance leakage.
//!
//! # Seam (per grid, twice in one tree, under a Column root)
//!
//! ```text
//! Runtime::layout(viewport)
//!   -> layout_subtree (root = Column)
//!     -> layout_subtree_children
//!       -> Column::__lay_out_children -> two child rects (grid A above, B below)
//!       -> recurse into grid A at its placed rect:
//!            Grid::__lay_out_children -> grid_helper::lay_out_grid_with_rects_runtime
//!              -> GridBuilder::__compute_with_child_rects -> compute_grid_inner
//!            zip(Grid A::children, rects) -> A's 4 cell bounds (origin += A's offset)
//!       -> recurse into grid B at its placed rect (offset BELOW A):
//!            (same chain) -> B's 4 cell bounds (origin += B's offset)
//! ```
//!
//! Bounds are read via `bounds_for_test_support().get(real_child_id)` —
//! the per-real-id geometry path (defect E note: NOT
//! `bounds_snapshot_for_test`, which enumerates synthetic keys and would
//! miss the real flex/grid-child bounds).
//!
//! # Band-aid immunity / what would FAIL this
//!
//! Two grids, each 2×2 of `Px(50)` tracks, under a `Column` (gap 0). Grid
//! A is the first Column child (top); grid B the second (below A). The
//! probe asserts:
//!   1. All 8 real child ids resolve to a bounds entry (none missing).
//!   2. Every bounds rect is finite (no NaN/Inf origin or size).
//!   3. All 8 child ids are pairwise DISTINCT (no two share an id).
//!   4. No two distinct child ids resolve to the SAME bounds rect (no
//!      sidecar collision / stacking — defect B/E witness).
//!   5. Within EACH grid the 4 cells tile its own 2×2 grid: the local
//!      cell origins (relative to that grid's container offset) are
//!      exactly {(0,0),(50,0),(0,50),(50,50)}, each 50×50 — proving each
//!      grid placed ITS OWN children, not the other grid's.
//!   6. Grid B is translated strictly BELOW grid A by grid A's own
//!      RESOLVED container height, and the two grids' cell bands abut
//!      without overlapping. (NOTE: the Column flex pass sizes each grid
//!      to ~half the 400px viewport — ~200 tall — NOT to its 100px track
//!      content, so the offset is read from grid A's resolved bounds, not
//!      hard-coded; the cells themselves stay 50×50 at their cell origins.
//!      The cross-grid ISOLATION is the seam under test, not the grid's
//!      own height policy.)
//!
//! A sidecar that collided across grids (defect B-style) would either
//! drop one grid's children (FAIL #1), stack B's cells onto A's origins
//! (FAIL #4/#6), or scramble the per-grid cell sets (FAIL #5). A bounds
//! enumeration over synthetic keys (defect E) would miss the real child
//! ids (FAIL #1). GREEN means the grid sidecar is genuinely isolated
//! across sibling instances.
//!
//! Run (single named target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-widgets \
//!   --test probe_p413_cov_layout_grid_sibling_bounds_isolation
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
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{Column, Grid};

const TRACK: f32 = 50.0;
const GRID_W: f32 = 2.0 * TRACK; // 100
const GRID_H: f32 = 2.0 * TRACK; // 100

/// Build the canonical fixture: a `Column` root holding two sibling 2×2
/// `Px(50)` grids (gap 0, so each grid resolves to exactly 100×100). Each
/// grid's four children are declared in natural cell order so the
/// per-cell expectations below are unambiguous; the cross-grid isolation
/// (not the within-grid scramble — that is the seam_p4_10 test's job) is
/// what this probe discriminates.
fn build_two_sibling_grids() -> Column {
    let grid_a = Grid::new()
        .columns(vec![GridTrack::Px(TRACK), GridTrack::Px(TRACK)])
        .rows(vec![GridTrack::Px(TRACK), GridTrack::Px(TRACK)])
        .child_at(0, 0, test_box(10.0, 10.0))
        .child_at(1, 0, test_box(10.0, 10.0))
        .child_at(0, 1, test_box(10.0, 10.0))
        .child_at(1, 1, test_box(10.0, 10.0));
    let grid_b = Grid::new()
        .columns(vec![GridTrack::Px(TRACK), GridTrack::Px(TRACK)])
        .rows(vec![GridTrack::Px(TRACK), GridTrack::Px(TRACK)])
        .child_at(0, 0, test_box(10.0, 10.0))
        .child_at(1, 0, test_box(10.0, 10.0))
        .child_at(0, 1, test_box(10.0, 10.0))
        .child_at(1, 1, test_box(10.0, 10.0));

    Column::new().gap(0.0).child(grid_a).child(grid_b)
}

/// Read the direct children ids of `parent` from the arena, in
/// declaration order (the same order the runtime's positional zip uses).
fn child_ids_of(arena: &WidgetArena, parent: WidgetId) -> Vec<WidgetId> {
    let mut ids = Vec::new();
    arena
        .get(parent)
        .expect("parent present in arena")
        .children(&mut ids);
    ids
}

fn is_finite_rect(r: Rect) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
}

/// What the production layout returns for the fixture: each grid's four
/// real cell `(id, rect)` pairs, plus each grid CONTAINER's own resolved
/// bounds (so the cross-grid offset is checked against grid A's ACTUAL
/// resolved height — which the Column flex pass determines — not a
/// hard-coded guess).
struct Resolved {
    a_cells: Vec<(WidgetId, Rect)>,
    b_cells: Vec<(WidgetId, Rect)>,
    grid_a_rect: Rect,
    grid_b_rect: Rect,
}

#[test]
fn two_sibling_grids_keep_distinct_isolated_child_bounds_via_production() {
    let Resolved {
        a_cells,
        b_cells,
        grid_a_rect,
        grid_b_rect,
    } = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(413).unwrap()));
            let root = runtime.scope_run(build_two_sibling_grids);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(root_id);

            // Generous viewport: wide enough not to crush either grid's
            // width, tall enough to stack both grids plus slack.
            // Tightness is NOT under test here — cross-grid sidecar
            // isolation is.
            runtime.layout(Size {
                width: 400.0,
                height: 400.0,
            });

            // Root Column's two direct children are grid A then grid B.
            let grid_ids = child_ids_of(&runtime.arena(), root_id);
            assert_eq!(
                grid_ids.len(),
                2,
                "Column root must report exactly its two sibling grids, got {}",
                grid_ids.len()
            );
            let (grid_a_id, grid_b_id) = (grid_ids[0], grid_ids[1]);

            // Each grid's four real cell child ids.
            let a_ids = child_ids_of(&runtime.arena(), grid_a_id);
            let b_ids = child_ids_of(&runtime.arena(), grid_b_id);
            assert_eq!(
                a_ids.len(),
                4,
                "grid A must have 4 cell children, got {}",
                a_ids.len()
            );
            assert_eq!(
                b_ids.len(),
                4,
                "grid B must have 4 cell children, got {}",
                b_ids.len()
            );

            // Defect-E note: read geometry per REAL id via
            // bounds_for_test_support (NOT bounds_snapshot_for_test,
            // which enumerates synthetic keys).
            let bounds = runtime.bounds_for_test_support();
            let collect = |ids: &[WidgetId]| -> Vec<(WidgetId, Rect)> {
                ids.iter()
                    .map(|id| {
                        let r = bounds.get(*id).unwrap_or_else(|| {
                            panic!(
                                "real grid-child id {id:?} has NO bounds entry after \
                                 Runtime::layout — a sidecar that collided across the two \
                                 sibling grids (defect B) or a bounds enumeration over \
                                 synthetic keys (defect E) would drop it"
                            )
                        });
                        (*id, r)
                    })
                    .collect()
            };
            Resolved {
                a_cells: collect(&a_ids),
                b_cells: collect(&b_ids),
                grid_a_rect: bounds
                    .get(grid_a_id)
                    .expect("grid A container has a bounds entry"),
                grid_b_rect: bounds
                    .get(grid_b_id)
                    .expect("grid B container has a bounds entry"),
            }
        })
    });

    // ── #1 all 8 present (the .get above already panics if any missing) ──
    let all: Vec<(WidgetId, Rect)> = a_cells.iter().chain(b_cells.iter()).copied().collect();
    assert_eq!(all.len(), 8, "must have resolved all 8 grid-child bounds");

    // ── #2 every rect finite ──
    for (id, r) in &all {
        assert!(
            is_finite_rect(*r),
            "grid child {id:?} resolved to a non-finite bounds {r:?} (NaN/Inf)"
        );
    }

    // ── #3 all 8 child ids pairwise distinct ──
    for i in 0..all.len() {
        for j in (i + 1)..all.len() {
            assert_ne!(
                all[i].0, all[j].0,
                "two grid children share the SAME real id {:?} — the synthetic-id sidecar \
                 collided across the sibling grids (defect B)",
                all[i].0
            );
        }
    }

    // ── #4 no two DISTINCT child ids resolve to the SAME bounds rect ──
    // This is the core defect-B/E witness: a colliding sidecar would
    // stack one grid's cells onto the other's identical rects.
    for i in 0..all.len() {
        for j in (i + 1)..all.len() {
            let (id_a, ra) = all[i];
            let (id_b, rb) = all[j];
            let same = (ra.origin.x - rb.origin.x).abs() < 0.5
                && (ra.origin.y - rb.origin.y).abs() < 0.5
                && (ra.size.width - rb.size.width).abs() < 0.5
                && (ra.size.height - rb.size.height).abs() < 0.5;
            assert!(
                !same,
                "distinct grid children {id_a:?} and {id_b:?} resolved to the SAME bounds \
                 rect {ra:?} — the two sibling grids' sidecars collided and stacked their \
                 cells (defect B/E: synthetic-id collision / bounds aliasing)"
            );
        }
    }

    // Expected LOCAL cell origins for a 2×2 Px(50) grid (declaration
    // order: (0,0),(1,0),(0,1),(1,1)).
    let expected_local = [
        (0.0_f32, 0.0_f32),
        (TRACK, 0.0),
        (0.0, TRACK),
        (TRACK, TRACK),
    ];

    // Each grid CONTAINER's own offset is its bounds origin (the Column
    // places grid A on top at y=0 and grid B below it). The cells'
    // absolute origins are this offset plus the within-grid cell origin.
    let a_off_y = grid_a_rect.origin.y;
    let b_off_y = grid_b_rect.origin.y;

    // ── #6a grid A (first Column child) anchors at the top (y ≈ 0) ──
    assert!(
        a_off_y.abs() < 0.5,
        "grid A (first Column child) container must anchor at y≈0, its bounds origin.y \
         resolved to {a_off_y}"
    );
    // ── #6b grid B is translated strictly BELOW A, by exactly grid A's
    // OWN resolved height (whatever the Column flex pass sized it to —
    // here the two grids share the 400px height equally so A resolves to
    // ~200, not the 100px track content; the offset must track A's
    // resolved height, not its track sum). A B-offset near 0 would mean B
    // stacked ONTO A — the sidecar-collision failure this probe guards. ──
    assert!(
        b_off_y > a_off_y + GRID_H - 0.5,
        "grid B (second Column child) must be translated strictly BELOW grid A by at least \
         A's track content ({GRID_H}); its bounds origin.y resolved to {b_off_y} while A's \
         is {a_off_y}. A value near A's origin means B stacked onto A."
    );
    assert!(
        (b_off_y - (a_off_y + grid_a_rect.size.height)).abs() < 1.0,
        "grid B's offset must equal grid A's origin + grid A's RESOLVED height \
         ({} + {} = {}); it resolved to {b_off_y}. A mismatch means the Column did not \
         stack B below A's full resolved box (or B's container bounds leaked).",
        a_off_y,
        grid_a_rect.size.height,
        a_off_y + grid_a_rect.size.height
    );

    // The y-band each grid's CELLS occupy (its container's vertical
    // extent), used for the cross-grid disjointness check below.
    let a_band_bottom = grid_a_rect.origin.y + grid_a_rect.size.height;
    let b_band_top = grid_b_rect.origin.y;

    // ── #5 each grid tiled ITS OWN 2×2 cells at the expected local
    // origins, relative to that grid's own container offset. ──
    let check_grid = |label: &str, cells: &[(WidgetId, Rect)], off_y: f32| {
        for (k, (id, r)) in cells.iter().enumerate() {
            let (ex, ey) = expected_local[k];
            let local_x = r.origin.x; // both grids share Column's x origin (0)
            let local_y = r.origin.y - off_y;
            assert!(
                (local_x - ex).abs() < 0.5 && (local_y - ey).abs() < 0.5,
                "grid {label} cell #{k} (id {id:?}) must land at LOCAL cell origin \
                 ({ex}, {ey}) within its own grid (offset_y={off_y}); resolved to absolute \
                 {r:?} → local ({local_x}, {local_y}). A wrong cell here means this grid \
                 placed the OTHER grid's children or its sidecar leaked across instances."
            );
            // Each cell is a Px(50) track → 50×50.
            assert!(
                (r.size.width - TRACK).abs() < 1.0 && (r.size.height - TRACK).abs() < 1.0,
                "grid {label} cell #{k} (id {id:?}) must resolve to its {TRACK}×{TRACK} \
                 track size, got {:?}",
                r.size
            );
        }
    };
    check_grid("A", &a_cells, a_off_y);
    check_grid("B", &b_cells, b_off_y);

    // ── cross-grid disjointness on the y axis: every grid-A cell ends at
    // or above grid A's container bottom, and every grid-B cell starts at
    // or below grid B's container top — so the two grids' cell sets never
    // overlap vertically. (Grid B's top == grid A's bottom, asserted by
    // the offset checks above, so the bands abut without crossing.) ──
    for (id, r) in &a_cells {
        assert!(
            r.origin.y + r.size.height <= a_band_bottom + 0.5,
            "grid A cell {id:?} bottom (y={}) crosses past grid A's container bottom \
             ({a_band_bottom}) into grid B's band — the two grids overlap",
            r.origin.y + r.size.height
        );
    }
    for (id, r) in &b_cells {
        assert!(
            r.origin.y >= b_band_top - 0.5,
            "grid B cell {id:?} top (y={}) crosses up above grid B's container top \
             ({b_band_top}) into grid A's band — the two grids overlap",
            r.origin.y
        );
    }

    // Fixture x sanity: every CELL sits within the GRID_W (100) track band
    // on x (each grid's cells occupy x ∈ [0, 100), independent of the
    // container's resolved 400px flex width).
    for (id, r) in &all {
        assert!(
            r.origin.x >= -0.5 && r.origin.x + r.size.width <= GRID_W + 0.5,
            "grid cell {id:?} x-extent {:?} escapes the {GRID_W}-wide track band",
            (r.origin.x, r.origin.x + r.size.width)
        );
    }
}
