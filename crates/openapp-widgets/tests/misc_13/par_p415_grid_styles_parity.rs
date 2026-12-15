//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ AP#15 witness — GREEN PRESERVATION SEAM (is_red = false).         ║
//! ║ Phase 4.15 — container styles: grid (cards P4.15.7/8/9;          ║
//! ║ primary gate: P4.15.8 grid integration). This file is EXPECTED TO║
//! ║ PASS at authoring AND after every P4.15.8-family card: the gap is║
//! ║ a MECHANISM SWAP (per-leaf pre-measured `min_size` floor → in-   ║
//! ║ solve measure contexts on a connected taffy tree) whose contract ║
//! ║ is rect-IDENTICAL resolved geometry, so no behavioral RED exists ║
//! ║ — a preservation card has no "correct future output" differing   ║
//! ║ from today's. Mutation resistance comes from fixtures chosen so  ║
//! ║ the known failure modes of the swap each break an exact pin (see ║
//! ║ "Why this cannot green on accident" below).                      ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT re-pin the expected    ║
//! ║ rects to a diverged engine — a P4.15.8 candidate that turns ANY  ║
//! ║ fixture RED has diverged from the min_size-floor geometry and is ║
//! ║ the defect (unless an INDEX-recorded geometry-change ruling says ║
//! ║ otherwise). Registry: docs/build/phase4.15/INDEX.md              ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # The mechanism being preserved (file:line at the phase4.15 merge HEAD)
//!
//! Today's production grid chain:
//! `Runtime::layout` → `Grid::__lay_out_children`
//! (`crates/openapp-widgets/src/grid.rs:309-371`) → loose per-child
//! pre-measure (`flex_helper.rs:248` `compute_child_layouts_from_arena`)
//! → `grid_helper::lay_out_grid_with_rects_runtime` →
//! `GridBuilder::__compute_with_child_rects` → `compute_grid_inner`
//! (`crates/openapp-layout/src/layout_ctx.rs:920`), where
//!   - the pre-measured intrinsic is stamped as the leaf's taffy
//!     `min_size` floor ONLY on an intrinsic (Auto-max) axis
//!     (`grid_leaf_style`, layout_ctx.rs:1160-1210; per-span gate at
//!     :972-979 — implicit/out-of-range tracks count as intrinsic), and
//!   - the container is Start-packed on the inline axis
//!     (`justify_content = Start`, layout_ctx.rs:954) so taffy's "11.8
//!     Stretch auto Tracks" step cannot re-inflate a content-sized Auto
//!     column (the row/block axis is DELIBERATELY left at the stretch
//!     default — Auto rows still absorb leftover height; that asymmetry
//!     is part of today's contract and is pinned by the heights below).
//!
//! Phase 4.15 card P4.15.8 retires the floor: grid leaves become
//! Auto-sized nodes carrying real measure contexts, solved in-tree by
//! `compute_layout_with_measure` (one solve per pass after P4.15.13),
//! with persistent per-WidgetId styles contributed via the P4.15.7
//! `taffy_style_contribution` hook. The contract of that swap is BYTE-IDENTICAL
//! resolved geometry. This witness pins that geometry — per REAL arena
//! `WidgetId`, full `Rect` (origin AND size), through the genuine
//! production `Runtime::layout` path, read from the runtime's
//! `WidgetBounds` sidecar (`bounds_for_test_support()`) — the same
//! committed bounds paint, hit-testing, and accessibility consume. It
//! is NOT a return-value or trace proxy, and it is exactly the live
//! half the P4.15.5 shadow-parity harness compares against: shadow tree
//! diverging from live ⇒ harness RED; live itself drifting ⇒ THIS file
//! RED. At the P4.15.13 driver swap the same pins must still hold.
//!
//! # Why this cannot green on accident (per-fixture sensitivity)
//!
//! Each known P4.15.8 failure mode breaks an exact rect pin:
//! - **Lost content floor / lost measure** → `auto_px_tracks`: the Auto
//!   column collapses (70 → 0) or, with the Start-pack also lost,
//!   inflates (70 → 350). Both shift the Px sibling's origin too.
//! - **Start-packing regression** (justify_content back to Stretch) →
//!   `auto_px_tracks` Auto column re-inflates to 350 (the pre-P4.13
//!   RED observed in probe_p413_cov_layout_grid_auto_track_intrinsic).
//! - **Floor/measure stamped on an Fr axis** → `fr_split`: child A's
//!   content (150) exceeds its 100px `Fr(1)` cell; a stamped floor
//!   either overflows the leaf (100 → 150) or perturbs the 1:3 split
//!   via the min-content contribution. Today's floor is NOT stamped
//!   there (`grid_track_max_is_auto` = false for Fr) — pinned exact.
//! - **Floor/measure stamped on a Px axis** → `minmax_and_px_clamp`:
//!   child C's content (80) exceeds its `Px(50)` cell; a stamped floor
//!   overflows it (50 → 80). The `Px(20)` row likewise pins heights
//!   (20 → 30 if a row floor leaks). MinMax(min, Auto) pins both
//!   min-wins (90 > content 70) and content-wins (70 > min 40) arms.
//! - **Placement/span/gap regressions** (real-WidgetId keyed placements
//!   replacing the per-pass placement list) → `col_row_spans_with_gap`
//!   (spanned width 60+8+40 = 108, spanned height 30+8+30 = 68) and
//!   `autoplace_column0_successive_rows` (gap stride 26).
//! - **Implicit-track regression** → `out_of_range_implicit_tracks`:
//!   a child at column 2 of a 1-column grid rides taffy implicit
//!   Auto tracks, which DO take the content floor (the `None ⇒ true`
//!   arm of `span_is_intrinsic`, layout_ctx.rs:975).
//! - **Vacuity guards**: every fixture asserts the exact child count
//!   and `.expect`s a sidecar bounds entry per real arena WidgetId — a
//!   migration that stops committing grid-child bounds PANICS here, it
//!   does not pass. The root rect pin (= viewport) guards the
//!   container-node sizing (`style.size = Length(c.max)`,
//!   layout_ctx.rs:930-933).
//!
//! # DEDUP (why this file is not a duplicate)
//!
//! The p4.13 coverage probes (probe_p413_cov_layout_grid_*) each pin
//! ONE behavior, several deliberately loosely (the out-of-range probe
//! asserts only finite/non-degenerate; the MinMax probe lives at the
//! openapp-layout PRIMITIVE level with Fixed/Fixed bounds only; Fr
//! columns are covered only at the primitive level). This file is the
//! PARITY ACCEPTANCE GATE: one exact per-WidgetId rect matrix across
//! the full grid style surface — Auto+Px, Fr split, MinMax(min,Auto)
//! both arms, Px clamp, col/row spans, gap, autoplace, out-of-range
//! implicit tracks — through the production Runtime path, with
//! floor-sensitive OVERSIZED content children the probes lack.
//!
//! # AP#18 revert-replay note (preservation direction)
//!
//! This witness must be GREEN on the pre-P4.15.8 tree (this commit) AND
//! on every post-P4.15.8 tree. Replay direction: if a P4.15.8 candidate
//! turns any fixture RED, replay the candidate's diff against this
//! file — the diff is the divergence. If a TEST-side change is ever
//! needed to keep this green, that change IS a geometry change and
//! must be ruled on in docs/build/phase4.15/INDEX.md first.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/par_p415_grid_styles_parity/)'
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

/// Absolute tolerance for resolved geometry. Taffy resolves tracks in
/// `f32`; every fixture here lands on integral logical px in practice,
/// but a small epsilon keeps the pins robust to fractional rounding
/// without admitting a wrong track resolution (the smallest meaningful
/// divergence in the matrix is 6px — the autoplace gap stride).
const EPS: f32 = 0.5;

/// Shared viewport. Generous on both axes so no fixture is
/// space-constrained: Auto columns are free to size to content (or to
/// wrongly inflate, which the pins catch) and Fr columns split real
/// free space.
const VIEW_W: f32 = 400.0;
const VIEW_H: f32 = 200.0;

/// Rect literal shorthand for the expected pins.
fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// Drive the PRODUCTION layout path (`Runtime::layout` →
/// `Grid::__lay_out_children` → `compute_grid_inner`) for `grid` under
/// the shared viewport and read back:
///   - the grid root's own committed rect, and
///   - each child's `(WidgetId, Rect)` — the REAL arena id paired with
///     its RESOLVED ABSOLUTE rect from the runtime's `WidgetBounds`
///     sidecar (`bounds_for_test_support()`), in `Grid::children(...)`
///     declaration order (the `register_children` invariant keeps
///     declaration order parallel to placements).
///
/// This is the genuine committed-bounds observable — the geometry
/// paint/hit-testing consume — not a builder return value. After
/// P4.15.8/P4.15.13 the connected tree must commit the SAME rects to the
/// SAME sidecar under the SAME real WidgetIds, so this helper stays
/// wired with zero edits across the migration.
fn production_rects_by_id(grid: impl FnOnce() -> Grid) -> (Rect, Vec<(WidgetId, Rect)>) {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x414).unwrap()));
        let grid = runtime.scope_run(grid);
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(grid));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: VIEW_W,
            height: VIEW_H,
        });

        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("grid root present in arena")
            .children(&mut child_ids);

        let bounds = runtime.bounds_for_test_support();
        let root_rect = bounds
            .get(root_id)
            .expect("grid root must have a bounds entry after Runtime::layout");
        let per_id = child_ids
            .iter()
            .map(|id| {
                (
                    *id,
                    bounds.get(*id).expect(
                        "every grid child (a REAL arena WidgetId) must have a committed \
                         bounds entry in the WidgetBounds sidecar after Runtime::layout — \
                         a missing entry means the grid path stopped committing child \
                         bounds (vacuity guard)",
                    ),
                )
            })
            .collect();
        (root_rect, per_id)
    })
}

fn rect_close(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() <= EPS
        && (a.origin.y - b.origin.y).abs() <= EPS
        && (a.size.width - b.size.width).abs() <= EPS
        && (a.size.height - b.size.height).abs() <= EPS
}

/// Per-WidgetId exact-rect equality over one fixture. `expected` is in
/// declaration order, parallel to the ids the helper returned (the
/// runtime's positional `zip(child_ids, child_rects)` invariant).
/// Accumulates ALL divergences before failing so a P4.15.8 maker sees
/// the complete geometry diff in one run, keyed by real WidgetId.
fn assert_fixture(fixture: &str, got: &[(WidgetId, Rect)], expected: &[(&str, Rect)]) {
    assert_eq!(
        got.len(),
        expected.len(),
        "{fixture}: expected {} grid children with committed bounds, got {} — a dropped or \
         extra child means the placement list and the arena children desynced",
        expected.len(),
        got.len()
    );
    let mut diffs: Vec<String> = Vec::new();
    for ((id, got_rect), (label, want)) in got.iter().zip(expected.iter()) {
        if !rect_close(*got_rect, *want) {
            diffs.push(format!(
                "  {label} (WidgetId {}): expected x={} y={} w={} h={}, got x={} y={} w={} h={}",
                id.raw().get(),
                want.origin.x,
                want.origin.y,
                want.size.width,
                want.size.height,
                got_rect.origin.x,
                got_rect.origin.y,
                got_rect.size.width,
                got_rect.size.height,
            ));
        }
    }
    assert!(
        diffs.is_empty(),
        "{fixture}: resolved per-WidgetId geometry diverged from the min_size-floor \
         mechanism's pinned rects (the P4.15.8 in-solve measure must be rect-IDENTICAL):\n{}",
        diffs.join("\n")
    );
}

/// parity fixture 1 — the auto-track case: `columns [Auto, Px(50)]`,
/// `rows [Auto]`. A 70px content leaf in the Auto column, a 50px leaf
/// in the Px column.
///
/// Pins (today's floor mechanism, layout_ctx.rs:1160-1210 + :954):
/// - Auto column = content 70 (floor stamped; Start-pack keeps taffy's
///   auto-track stretch from re-inflating it to 350),
/// - Px column = 50 at x = 70 (tiled, not stacked),
/// - heights = 200: the Auto ROW still absorbs leftover height (the
///   block axis is deliberately left at the stretch default —
///   layout_ctx.rs:951-953) and both leaves stretch to the row. The
///   height pin is load-bearing: an accidental `align_content: Start`
///   in the persistent P4.15.7 container style would snap these to 30.
/// - root rect = viewport (container node sized to constraints.max).
#[test]
fn auto_px_tracks_per_widget_rects() {
    let (root_rect, got) = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Auto, GridTrack::Px(50.0)])
                .rows(vec![GridTrack::Auto])
                .child_at(0, 0, test_box(70.0, 30.0))
                .child_at(1, 0, test_box(50.0, 30.0))
        };
        production_rects_by_id(grid)
    });
    assert!(
        rect_close(root_rect, r(0.0, 0.0, VIEW_W, VIEW_H)),
        "auto_px_tracks: grid root must commit the viewport rect (container node = \
         constraints.max), got {root_rect:?}"
    );
    assert_fixture(
        "auto_px_tracks",
        &got,
        &[
            ("A: 70px content in Auto col", r(0.0, 0.0, 70.0, 200.0)),
            ("B: 50px content in Px(50) col", r(70.0, 0.0, 50.0, 200.0)),
        ],
    );
}

/// parity fixture 2 — Fr split, floor-on-Fr-axis sensitivity:
/// `columns [Fr(1), Fr(3)]`, `rows [Px(40)]` over the 400px viewport.
/// Child A's content (150px) deliberately EXCEEDS its 100px `Fr(1)`
/// cell: today the floor is NOT stamped on a flexible axis
/// (`grid_track_max_is_auto` = false for Fr, layout_ctx.rs:1261-1267),
/// so A clamps/stretches to the cell. An in-solve measure that reports
/// content on the Fr axis either overflows A (100 → 150) or perturbs
/// the 1:3 split via the min-content contribution — both break a pin.
/// The `Px(40)` row pins heights (no row floor: content is 10 < 40 and
/// the leaves stretch to the row track).
#[test]
fn fr_split_per_widget_rects() {
    let got = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Fr(1.0), GridTrack::Fr(3.0)])
                .rows(vec![GridTrack::Px(40.0)])
                .child_at(0, 0, test_box(150.0, 10.0))
                .child_at(1, 0, test_box(10.0, 10.0))
        };
        production_rects_by_id(grid).1
    });
    assert_fixture(
        "fr_split",
        &got,
        &[
            ("A: 150px content in Fr(1) cell", r(0.0, 0.0, 100.0, 40.0)),
            ("B: 10px content in Fr(3) cell", r(100.0, 0.0, 300.0, 40.0)),
        ],
    );
}

/// parity fixture 3 — MinMax both arms + Px clamp, floor-on-Px-axis
/// sensitivity: `columns [MinMax(Px(40), Auto), MinMax(Px(90), Auto),
/// Px(50)]`, `rows [Px(20)]`.
/// - col0 content-wins: MinMax(40, Auto) with 70px content → 70 (the
///   Auto max is intrinsic, so the floor IS stamped and beats min 40),
/// - col1 min-wins: MinMax(90, Auto) with 70px content → 90 (the leaf
///   stretches to the wider cell),
/// - col2 Px clamp: child C's content (80px) EXCEEDS its `Px(50)` cell;
///   today no floor is stamped on a fixed axis, so C stretches to 50.
///   A stamped floor/measure on the Px axis overflows it (50 → 80).
/// - the `Px(20)` row pins heights: every child's content height (30)
///   EXCEEDS the row, so a leaked row floor flips 20 → 30.
#[test]
fn minmax_and_px_clamp_per_widget_rects() {
    let got = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![
                    GridTrack::MinMax(Box::new(GridTrack::Px(40.0)), Box::new(GridTrack::Auto)),
                    GridTrack::MinMax(Box::new(GridTrack::Px(90.0)), Box::new(GridTrack::Auto)),
                    GridTrack::Px(50.0),
                ])
                .rows(vec![GridTrack::Px(20.0)])
                .child_at(0, 0, test_box(70.0, 30.0))
                .child_at(1, 0, test_box(70.0, 30.0))
                .child_at(2, 0, test_box(80.0, 30.0))
        };
        production_rects_by_id(grid).1
    });
    assert_fixture(
        "minmax_and_px_clamp",
        &got,
        &[
            ("A: content 70 wins over min 40", r(0.0, 0.0, 70.0, 20.0)),
            ("B: min 90 wins over content 70", r(70.0, 0.0, 90.0, 20.0)),
            (
                "C: 80px content clamped to Px(50)",
                r(160.0, 0.0, 50.0, 20.0),
            ),
        ],
    );
}

/// parity fixture 4 — col-span, row-span, and gap on both axes:
/// `columns [Px(60), Px(40), Px(20)]`, `rows [Px(30), Px(30)]`, gap 8.
/// - A spans cols 0-1 on row 0: width = 60 + 8 + 40 = 108 (the span
///   absorbs the in-span gap),
/// - B spans rows 0-1 in col 2: x = 60 + 8 + 40 + 8 = 116,
///   height = 30 + 8 + 30 = 68,
/// - C sits at (0, 1): y = 30 + 8 = 38.
/// Real-WidgetId keyed placements (P4.15.3/P4.15.8) must reproduce the
/// span → taffy `GridPlacement::Span(n)` translation exactly.
#[test]
fn col_row_spans_with_gap_per_widget_rects() {
    let got = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![
                    GridTrack::Px(60.0),
                    GridTrack::Px(40.0),
                    GridTrack::Px(20.0),
                ])
                .rows(vec![GridTrack::Px(30.0), GridTrack::Px(30.0)])
                .gap(8.0)
                .child_at_span(0, 0, 2, 1, test_box(10.0, 10.0))
                .child_at_span(2, 0, 1, 2, test_box(10.0, 10.0))
                .child_at(0, 1, test_box(10.0, 10.0))
        };
        production_rects_by_id(grid).1
    });
    assert_fixture(
        "col_row_spans_with_gap",
        &got,
        &[
            (
                "A: col-span 2 over Px(60)+gap+Px(40)",
                r(0.0, 0.0, 108.0, 30.0),
            ),
            ("B: row-span 2 in col 2", r(116.0, 0.0, 20.0, 68.0)),
            ("C: cell (0,1) below the row gap", r(0.0, 38.0, 60.0, 30.0)),
        ],
    );
}

/// parity fixture 5 — autoplace + gap stride: three `Grid::child(...)`
/// children autoplace at column 0 of successive rows (the widget's
/// implicit-next-cell rule, grid.rs:140-150), over `columns [Px(50)]`,
/// `rows [Px(20) × 3]`, gap 6 → y = 0, 26, 52.
#[test]
fn autoplace_column0_successive_rows_per_widget_rects() {
    let got = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(50.0)])
                .rows(vec![
                    GridTrack::Px(20.0),
                    GridTrack::Px(20.0),
                    GridTrack::Px(20.0),
                ])
                .gap(6.0)
                .child(test_box(10.0, 10.0))
                .child(test_box(10.0, 10.0))
                .child(test_box(10.0, 10.0))
        };
        production_rects_by_id(grid).1
    });
    assert_fixture(
        "autoplace_column0_successive_rows",
        &got,
        &[
            ("A: autoplaced (0,0)", r(0.0, 0.0, 50.0, 20.0)),
            ("B: autoplaced (0,1)", r(0.0, 26.0, 50.0, 20.0)),
            ("C: autoplaced (0,2)", r(0.0, 52.0, 50.0, 20.0)),
        ],
    );
}

/// parity fixture 6 — out-of-range cell → implicit tracks WITH the content
/// floor: `columns [Px(50)]`, `rows [Auto]`; child B declared at
/// column 2 of the 1-column grid rides taffy implicit Auto tracks.
/// The per-span intrinsic gate treats tracks past the declared list as
/// Auto-max (`None ⇒ true`, layout_ctx.rs:975), so B's 70px content
/// floor IS stamped: the empty implicit col 1 resolves to 0 and B's
/// implicit col 2 to its content 70 at x = 50 (tight against the
/// explicit Px(50) — the Start-pack keeps the implicit tracks from
/// inflating). Heights = 200 (Auto row stretch, as in fixture 1).
#[test]
fn out_of_range_implicit_tracks_per_widget_rects() {
    let got = on_main(|| {
        let grid = move || {
            Grid::new()
                .columns(vec![GridTrack::Px(50.0)])
                .rows(vec![GridTrack::Auto])
                .child_at(0, 0, test_box(50.0, 30.0))
                .child_at(2, 0, test_box(70.0, 30.0))
        };
        production_rects_by_id(grid).1
    });
    assert_fixture(
        "out_of_range_implicit_tracks",
        &got,
        &[
            ("A: explicit Px(50) col", r(0.0, 0.0, 50.0, 200.0)),
            (
                "B: implicit col 2, content floor 70",
                r(50.0, 0.0, 70.0, 200.0),
            ),
        ],
    );
}
