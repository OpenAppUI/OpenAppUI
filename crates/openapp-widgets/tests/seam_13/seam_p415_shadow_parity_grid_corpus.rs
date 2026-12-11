//! GREEN MUTATION-RESISTANT SEAM — Phase 4.15 card P4.15.8 (grid
//! integration). The per-card GRID corpus extension of the P4.15.5
//! shadow-parity harness (`seam_p415_shadow_parity_harness.rs`), added as
//! its OWN file per the binding INDEX §Wave-3 overlap rule (per-card
//! corpus file, NO harness-core edits).
//!
//! **is_red = false BY DESIGN** (Phase-4.8 greenability ruling, SAYING
//! SO). P4.15.8 is a shadow-side MECHANISM SWAP whose contract is
//! rect-IDENTICAL resolved geometry, so there is no behavioral RED: the
//! shadow grid geometry is CORRECT on BOTH the bridge and the connected
//! tree (unlike the G1/G3 text cases where the OLD driver is wrong by
//! construction). There are therefore **NO expected-divergence ledger
//! entries for grid** — every grid widget's shadow absolute rect must
//! equal its committed `WidgetBounds` rect within tolerance.
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the tolerance or
//! shrink the fixture matrix.
//! Registry: docs/build/phase4.15/INDEX.md.
//!
//! ## The two producers (the P4.15.5 harness pattern, grid corpus)
//!
//! - **Producer A (authoritative):** `Runtime::layout(viewport)` — the
//!   (formerly live) per-container grid driver (retired at P4.15.14-a:
//!   `Grid::__lay_out_children` →
//!   `grid_helper::lay_out_grid_with_rects_runtime` →
//!   `GridBuilder::__compute_with_child_rects` → `compute_grid_inner`,
//!   `layout_ctx.rs:920`), per-widget rects read from the committed
//!   `WidgetBounds` via `bounds_snapshot_for_test()`.
//! - **Producer B (the shadow):** the per-window CONNECTED
//!   `taffy::TaffyTree`, reconciled by `crate::shadow::ShadowTree` with
//!   grid styles sourced from the `Grid::taffy_style_contribution`
//!   `GridContainer` contribution (P4.15.8) — `display: Grid` + tracks +
//!   gap + the inline-axis Start-pack on the container node, and each
//!   child's `grid_column` / `grid_row` placement + per-axis `min_size`
//!   content floor (Auto-max axes only, the SWAP sourcing the floor from
//!   the child's measure context). One `compute_layout_with_measure` on
//!   the shadow root, then an absolute-rect accumulation walk — the exact
//!   solve shape the P4.15.13 driver swap makes authoritative.
//!
//! ## What this pins (placement + span + auto-track + the per-axis gate)
//!
//! Six grid fixtures mirror the live `par_p415_grid_styles_parity`
//! matrix (Auto+Px, Fr split, MinMax(min,Auto) both arms + Px clamp,
//! col/row spans + gap, autoplace, out-of-range implicit tracks) and
//! assert per-`WidgetId` shadow == committed. The load-bearing one is
//! the **Fr-split fixture**: a 150px-content child in a 100px `Fr(1)`
//! cell must CLAMP to 100 on the shadow tree — a candidate that lets the
//! measure context impose content on the Fr axis overflows it to 150
//! (the exact pre-card divergence P4.15.8 closes via the per-axis
//! intrinsic gate).
//!
//! ## Mutation resistance (three negative controls)
//!
//! Corrupting one shadow grid style must break parity:
//! 1. **Drop the Start-pack** (`justify_content: Stretch`) → the Auto
//!    column re-inflates (70 → 350), localized at the grid root.
//! 2. **Mis-map a track** (widen a `Px` column) → the child in that
//!    column / its successors shift.
//! 3. **Stamp a floor on an Fr axis** (give the Fr-cell child a
//!    `min_size` content floor) → that child overflows its cell.
//!
//! A comparator that is hardwired-empty, drops a channel, or inflates
//! the tolerance fails these. Healing (a full reconcile re-stamps the
//! style from `taffy_style_contribution`) restores parity.
//!
//! Runs with: `-p openapp-widget --features __test-support`.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_geo::WidgetId;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::GridTrack;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::{container, spacer, Grid};

// ── Singleton worker (per Phase-1 thread-affinity routing) ────────────

use openapp_widgets_testkit::on_main;

const VIEW: Size = Size {
    width: 400.0,
    height: 200.0,
};

/// Whole-px grid arithmetic on both producers; 0.5px absorbs fractional
/// taffy rounding without masking a real track divergence (the smallest
/// meaningful divergence in the matrix is the 6px autoplace gap stride —
/// well above 0.5).
const TOLERANCE_PX: f32 = 0.5;

// ── Fixtures (mirror par_p415_grid_styles_parity) ─────────────────────

fn fx_auto_px() -> Grid {
    Grid::new()
        .columns(vec![GridTrack::Auto, GridTrack::Px(50.0)])
        .rows(vec![GridTrack::Auto])
        .child_at(0, 0, test_box(70.0, 30.0))
        .child_at(1, 0, test_box(50.0, 30.0))
}

fn fx_fr_split() -> Grid {
    Grid::new()
        .columns(vec![GridTrack::Fr(1.0), GridTrack::Fr(3.0)])
        .rows(vec![GridTrack::Px(40.0)])
        .child_at(0, 0, test_box(150.0, 10.0))
        .child_at(1, 0, test_box(10.0, 10.0))
}

fn fx_minmax_px() -> Grid {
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
}

fn fx_spans_gap() -> Grid {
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
}

fn fx_autoplace() -> Grid {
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
}

fn fx_implicit() -> Grid {
    Grid::new()
        .columns(vec![GridTrack::Px(50.0)])
        .rows(vec![GridTrack::Auto])
        .child_at(0, 0, test_box(50.0, 30.0))
        .child_at(2, 0, test_box(70.0, 30.0))
}

// ── P4.15.13 fix1 — DIAGONAL-PLACEMENT coverage hole closers ───────────
//
// Every fixture above places its children only in ROW 0 (or, for the span
// fixture, column 0 / row 1) and — critically — uses bare `TestBox`
// leaves, whose `taffy_style_contribution()` is `None`. A `None`-contribution grid
// child ALWAYS takes the `None if grid_child.is_some()` reconciler arm,
// which DID stamp `grid_column` / `grid_row`. So the corpus never
// exercised a grid child that carries its OWN `TaffyStyleContribution`
// (a `Container`'s `FillContainer`) AT A `(col>0,row>0)` cell — the exact
// path the swap regressed: such a child fell through to the generic
// `Some(contrib)` arm, which stamped NO placement, so taffy auto-flowed it
// to the origin (cell (0,0)). These two fixtures place CONTAINER children
// (carrying a contribution) on the diagonal of a WINDOW-ROOT grid, the
// configuration the RED pixel probe
// (`probe_p413_cov_layout_grid_diagonal_cells_paint_separate_quadrants`)
// uses. The legs pin the child's committed + shadow rect to the EXACT,
// independently-computed cell rect (see `assert_diagonal_cell`): with the
// bug present the contributing container auto-flows to the origin cell
// (0,0) and both rects collapse there, so each leg is RED-without-the-fix /
// GREEN-with-it and mutation-resistant (a placement corruption in either
// producer moves the child off its cell and fails the absolute assertion).

/// An opaque-leaf-free `Container` (carries `FillContainer` — its OWN
/// `taffy_style_contribution` contribution) wrapping a flex `spacer()`. Used as a
/// CONTRIBUTING grid child (unlike the bare `TestBox` leaves above) so the
/// fixtures exercise the `Some(contrib) if grid_child.is_some()` reconciler
/// path. NO background — the corpus reads geometry, not pixels.
fn container_cell() -> openapp_widgets::Container {
    container().body(spacer())
}

/// 2×2 fixed `Px(50)` grid with a single CONTAINER child explicitly placed
/// at the bottom-right diagonal cell `(1,1)`. The Px cell fully determines
/// the child's rect = [50,50]×[50,100) regardless of intrinsic content, so
/// the absolute-cell assertion is deterministic. With the diagonal-placement
/// bug the container auto-flows to cell (0,0) = [0,0]×[0,50).
fn fx_diagonal_container_1_1() -> Grid {
    Grid::new()
        .columns(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
        .rows(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
        .child_at(1, 1, container_cell())
}

/// 3×3 fixed `Px` grid with a CONTAINER child placed at the ASYMMETRIC
/// `(col=2, row=1)` cell — both indices > 0 but unequal (so a bug that
/// merely swapped or mirrored col/row would still be caught). The cell is
/// fully fixed-track so the child rect is deterministic; the diagonal bug
/// collapses it to the origin cell (0,0).
fn fx_diagonal_container_col_row() -> Grid {
    Grid::new()
        .columns(vec![
            GridTrack::Px(40.0),
            GridTrack::Px(60.0),
            GridTrack::Px(50.0),
        ])
        .rows(vec![
            GridTrack::Px(30.0),
            GridTrack::Px(20.0),
            GridTrack::Px(25.0),
        ])
        .child_at(2, 1, container_cell())
}

// ── Comparator ─────────────────────────────────────────────────────────

#[derive(Debug)]
#[allow(dead_code)] // fields exist for the {:#?} failure dump
struct Divergence {
    widget: u64,
    committed: Rect,
    shadow: Option<Rect>,
    max_drift_px: f32,
}

fn drift(a: Rect, b: Rect) -> f32 {
    (a.origin.x - b.origin.x)
        .abs()
        .max((a.origin.y - b.origin.y).abs())
        .max((a.size.width - b.size.width).abs())
        .max((a.size.height - b.size.height).abs())
}

/// Per-widget shadow-vs-committed compare over the FULL committed bounds
/// map (Producer A). Empty == parity. A committed widget with NO shadow
/// node is an infinite-drift divergence (a reconciler that drops a grid
/// subtree cannot pass by omission).
fn parity_report(
    committed: &HashMap<WidgetId, Rect>,
    shadow: &HashMap<WidgetId, Rect>,
    tolerance: f32,
) -> Vec<Divergence> {
    let mut report = Vec::new();
    let mut ids: Vec<WidgetId> = committed.keys().copied().collect();
    ids.sort_by_key(|w| w.raw().get());
    for wid in ids {
        let c = committed[&wid];
        match shadow.get(&wid) {
            None => report.push(Divergence {
                widget: wid.raw().get(),
                committed: c,
                shadow: None,
                max_drift_px: f32::INFINITY,
            }),
            Some(s) => {
                let d = drift(c, *s);
                if d > tolerance {
                    report.push(Divergence {
                        widget: wid.raw().get(),
                        committed: c,
                        shadow: Some(*s),
                        max_drift_px: d,
                    });
                }
            }
        }
    }
    report
}

/// Build the grid, run ONE real production layout pass, snapshot the live
/// committed bounds for the grid root + every child, then reconcile +
/// solve the production shadow tree and snapshot its absolute rects.
/// Returns `(committed, shadow, root_id, child_ids)`.
fn layout_live_and_shadow(
    runtime: &mut Runtime,
    build: impl FnOnce() -> Grid,
) -> (
    HashMap<WidgetId, Rect>,
    HashMap<WidgetId, Rect>,
    WidgetId,
    Vec<WidgetId>,
) {
    let grid = runtime.scope_run(build);
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(grid));
    runtime.set_root(root_id);
    runtime.layout(VIEW);

    let mut child_ids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("grid root present in arena")
        .children(&mut child_ids);

    let committed: HashMap<WidgetId, Rect> = {
        let b = runtime.bounds_for_test_support();
        let mut m = HashMap::new();
        m.insert(root_id, b.get(root_id).expect("grid root bounds committed"));
        for k in &child_ids {
            m.insert(*k, b.get(*k).expect("grid child bounds committed"));
        }
        m
    };

    let shadow: HashMap<WidgetId, Rect> = runtime
        .shadow_parity_report_for_test(VIEW)
        .into_iter()
        .collect();

    (committed, shadow, root_id, child_ids)
}

fn assert_grid_parity(name: &str, make: impl Fn() -> Grid + Send + 'static) {
    let label = name.to_string();
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4158_0001).unwrap()));
            let (committed, shadow, _root, child_ids) = layout_live_and_shadow(&mut runtime, &make);

            // Non-vacuity: the fixture committed the root + every child.
            assert!(
                !child_ids.is_empty(),
                "{label}: fixture must have grid children (vacuity guard)"
            );
            assert_eq!(
                committed.len(),
                child_ids.len() + 1,
                "{label}: committed bounds must cover the grid root + every \
                 child (a missing entry desyncs placements vs arena children)"
            );

            let report = parity_report(&committed, &shadow, TOLERANCE_PX);
            assert!(
                report.is_empty(),
                "{label}: the connected shadow grid solve must match the live \
                 driver's committed WidgetBounds within {TOLERANCE_PX}px \
                 (placement + span + auto-track; NO expected-divergence for \
                 grid). Diverged:\n{report:#?}\n\
                 (Producer A = Runtime::layout / compute_grid_inner; \
                 Producer B = one compute_layout_with_measure on the \
                 connected shadow root, grid style from Grid::taffy_style_contribution.)"
            );
        });
    });
}

// ── Parity legs ────────────────────────────────────────────────────────

#[test]
fn grid_auto_px_tracks_shadow_matches_live() {
    assert_grid_parity("auto_px", fx_auto_px);
}

#[test]
fn grid_fr_split_shadow_matches_live() {
    // The load-bearing per-axis-gate leg: the 150px child must CLAMP to
    // its 100px Fr(1) cell on the shadow tree (no floor on the Fr axis).
    assert_grid_parity("fr_split", fx_fr_split);
}

#[test]
fn grid_minmax_and_px_clamp_shadow_matches_live() {
    assert_grid_parity("minmax_and_px_clamp", fx_minmax_px);
}

#[test]
fn grid_col_row_spans_with_gap_shadow_matches_live() {
    assert_grid_parity("col_row_spans_with_gap", fx_spans_gap);
}

#[test]
fn grid_autoplace_shadow_matches_live() {
    assert_grid_parity("autoplace", fx_autoplace);
}

#[test]
fn grid_out_of_range_implicit_tracks_shadow_matches_live() {
    assert_grid_parity("out_of_range_implicit", fx_implicit);
}

// ── P4.15.13 fix1 — diagonal-placement legs (coverage hole) ────────────
//
// IMPORTANT — why these legs assert an ABSOLUTE cell rect, not just
// shadow==committed parity. After the P4.15.13 driver swap the committed
// `WidgetBounds` (Producer A) are DERIVED FROM the connected shadow solve.
// A placement bug that corrupts the shadow uniformly therefore corrupts
// BOTH producers identically, so a pure shadow-vs-committed parity leg is
// BLIND to it (the existing positive legs lean on the negative controls
// for their mutation resistance). The diagonal regression is exactly such
// a swap-uniform bug. So each diagonal leg pins the contributing child's
// committed AND shadow rect to the EXACT, independently-computed cell rect:
// with the bug present the container auto-flows to the origin cell (0,0)
// and BOTH rects diverge from the expected cell → RED; corrupting the
// placement (in either producer) moves the child off its cell → RED. This
// is the band-aid-immune form the council mandated.

/// Read the single CONTAINING grid-child's committed + shadow rect from a
/// fixture and assert both equal `expect_cell` (within `TOLERANCE_PX`). The
/// fixture must have EXACTLY one grid child (the diagonal container) so the
/// child id is unambiguous.
fn assert_diagonal_cell(name: &str, make: impl Fn() -> Grid + Send + 'static, expect_cell: Rect) {
    let label = name.to_string();
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4158_0020).unwrap()));
            let (committed, shadow, _root, child_ids) = layout_live_and_shadow(&mut runtime, &make);

            assert_eq!(
                child_ids.len(),
                1,
                "{label}: diagonal fixture must have exactly ONE grid child \
                 (the placed container) so its id is unambiguous"
            );
            let child = child_ids[0];

            let c = committed[&child];
            let s = shadow
                .get(&child)
                .copied()
                .unwrap_or_else(|| panic!("{label}: diagonal child has no shadow node"));

            // The COMMITTED rect (post-swap = the shadow's committed output)
            // must land on the explicit cell — NOT collapse to the origin
            // cell (0,0). This is the leg that catches the swap-uniform
            // diagonal-placement regression: with the bug the contributing
            // container auto-flows to (0,0) and this fails.
            assert!(
                drift(c, expect_cell) <= TOLERANCE_PX,
                "{label}: the diagonally-placed CONTAINER child's committed \
                 rect must equal its grid cell {expect_cell:?}; got {c:?}. A \
                 rect at the origin cell means the contributing grid child \
                 lost its grid_column/grid_row and auto-flowed to (0,0) — the \
                 P4.15.13 swap diagonal-placement regression."
            );
            // The SHADOW rect must agree (catches a placement corruption
            // applied to the shadow style only).
            assert!(
                drift(s, expect_cell) <= TOLERANCE_PX,
                "{label}: the diagonally-placed container's SHADOW rect must \
                 equal its grid cell {expect_cell:?}; got {s:?}."
            );
        });
    });
}

#[test]
fn grid_diagonal_contributing_child_1_1_lands_on_its_cell() {
    // A CONTAINER child (carries its own FillContainer contribution, unlike
    // the bare-leaf fixtures above) explicitly placed at the bottom-right
    // diagonal cell (1,1) of a window-root 2×2 Px(50) grid must land at the
    // cell rect [50,50]×[50,100), NOT collapse to the origin. With the swap
    // regression the contributing child takes the placement-less
    // `Some(contrib)` reconciler arm and auto-flows to cell (0,0).
    assert_diagonal_cell(
        "diagonal_container_1_1",
        fx_diagonal_container_1_1,
        openapp_geo::space::Rect::new(50.0, 50.0, 50.0, 50.0),
    );
}

#[test]
fn grid_diagonal_contributing_child_col_row_lands_on_its_cell() {
    // The asymmetric `(col=2, row=1)` companion — both > 0, unequal — so a
    // bug that mirrors/swaps the axes is ALSO caught. Tracks cols
    // [40,60,50] rows [30,20,25]: cell (2,1) = x 100..150, y 30..50 →
    // [100,30]×[50,20).
    assert_diagonal_cell(
        "diagonal_container_col_row",
        fx_diagonal_container_col_row,
        openapp_geo::space::Rect::new(100.0, 30.0, 50.0, 20.0),
    );
}

// ── Negative controls (mutation resistance) ──────────────────────────
//
// Each corrupts ONE shadow grid style with a real production mutation
// (`corrupt_shadow_style_for_test`) and asserts the comparator localizes
// the break. The corruption is applied AFTER a reconcile (which sources
// the style from `taffy_style_contribution`), then a bare `shadow_solve_for_test` is
// run so the corrupt style is not re-healed by another reconcile — the
// harness-core sequencing (`reconcile` re-stamps from the hook).

/// Snapshot the shadow absolute rects WITHOUT a reconcile (so a prior
/// corruption persists) — bare solve + read.
fn shadow_after_bare_solve(runtime: &mut Runtime) -> HashMap<WidgetId, Rect> {
    runtime.root_layout_for_test(VIEW, openapp_widget::RootLayoutTestStep::Finish);
    runtime
        .shadow_absolute_rects_for_test()
        .into_iter()
        .collect()
}

#[test]
fn negative_control_drop_start_pack_breaks_parity() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4158_0010).unwrap()));
            let (committed, shadow, root, _kids) = layout_live_and_shadow(&mut runtime, fx_auto_px);
            assert!(
                parity_report(&committed, &shadow, TOLERANCE_PX).is_empty(),
                "precondition: auto_px parity empty before corruption"
            );

            // Drop the inline-axis Start-pack: a Grid container with
            // `justify_content: Stretch` lets taffy's "11.8 Stretch auto
            // Tracks" step re-inflate the content-sized Auto column from
            // 70 to the full leftover width (350) — the pre-P4.13 RED.
            let corrupt = taffy::Style {
                display: taffy::Display::Grid,
                size: taffy::Size {
                    width: taffy::Dimension::length(VIEW.width),
                    height: taffy::Dimension::length(VIEW.height),
                },
                grid_template_columns: vec![
                    taffy::GridTemplateComponent::Single(taffy::MinMax {
                        min: taffy::MinTrackSizingFunction::auto(),
                        max: taffy::MaxTrackSizingFunction::auto(),
                    }),
                    taffy::GridTemplateComponent::Single(taffy::MinMax {
                        min: taffy::MinTrackSizingFunction::length(50.0),
                        max: taffy::MaxTrackSizingFunction::length(50.0),
                    }),
                ],
                grid_template_rows: vec![taffy::GridTemplateComponent::Single(taffy::MinMax {
                    min: taffy::MinTrackSizingFunction::auto(),
                    max: taffy::MaxTrackSizingFunction::auto(),
                })],
                // The corruption: stretch instead of Start.
                justify_content: Some(taffy::AlignContent::STRETCH),
                ..Default::default()
            };
            runtime.corrupt_shadow_style_for_test(root, corrupt);
            let shadow2 = shadow_after_bare_solve(&mut runtime);
            let report = parity_report(&committed, &shadow2, TOLERANCE_PX);
            assert!(
                !report.is_empty(),
                "comparator must detect the dropped Start-pack: the Auto \
                 column re-inflates on the shadow tree but the report stayed \
                 EMPTY — the harness cannot gate the Start-pack"
            );

            // Heal: a full reconcile re-stamps the genuine style from
            // Grid::taffy_style_contribution → parity restored.
            let healed: HashMap<WidgetId, Rect> = runtime
                .shadow_parity_report_for_test(VIEW)
                .into_iter()
                .collect();
            assert!(
                parity_report(&committed, &healed, TOLERANCE_PX).is_empty(),
                "reconcile (style re-stamp from taffy_style_contribution) must restore parity"
            );
        });
    });
}

#[test]
fn negative_control_mismapped_track_breaks_parity() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4158_0011).unwrap()));
            let (committed, shadow, root, _kids) = layout_live_and_shadow(&mut runtime, fx_auto_px);
            assert!(
                parity_report(&committed, &shadow, TOLERANCE_PX).is_empty(),
                "precondition: auto_px parity empty before corruption"
            );

            // Mis-map the Px(50) second column to Px(120): the second
            // child no longer lands at x=70 with width 50.
            let corrupt = taffy::Style {
                display: taffy::Display::Grid,
                size: taffy::Size {
                    width: taffy::Dimension::length(VIEW.width),
                    height: taffy::Dimension::length(VIEW.height),
                },
                grid_template_columns: vec![
                    taffy::GridTemplateComponent::Single(taffy::MinMax {
                        min: taffy::MinTrackSizingFunction::auto(),
                        max: taffy::MaxTrackSizingFunction::auto(),
                    }),
                    taffy::GridTemplateComponent::Single(taffy::MinMax {
                        min: taffy::MinTrackSizingFunction::length(120.0),
                        max: taffy::MaxTrackSizingFunction::length(120.0),
                    }),
                ],
                grid_template_rows: vec![taffy::GridTemplateComponent::Single(taffy::MinMax {
                    min: taffy::MinTrackSizingFunction::auto(),
                    max: taffy::MaxTrackSizingFunction::auto(),
                })],
                justify_content: Some(taffy::AlignContent::START),
                ..Default::default()
            };
            runtime.corrupt_shadow_style_for_test(root, corrupt);
            let shadow2 = shadow_after_bare_solve(&mut runtime);
            assert!(
                !parity_report(&committed, &shadow2, TOLERANCE_PX).is_empty(),
                "comparator must detect a mis-mapped track (Px(50)→Px(120)): \
                 the second column child shifts but the report stayed EMPTY"
            );
        });
    });
}

#[test]
fn negative_control_floor_on_fr_axis_breaks_parity() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4158_0012).unwrap()));
            let (committed, shadow, _root, kids) =
                layout_live_and_shadow(&mut runtime, fx_fr_split);
            assert!(
                parity_report(&committed, &shadow, TOLERANCE_PX).is_empty(),
                "precondition: fr_split parity empty before corruption"
            );

            // Stamp a 150px content `min_size` floor on the Fr(1)-cell
            // child (kids[0]) — exactly the per-axis-gate violation
            // P4.15.8 prevents: a floor on a flexible axis overflows the
            // leaf past its 100px cell (100 → 150).
            use taffy::style_helpers::TaffyGridLine;
            let corrupt = taffy::Style {
                size: taffy::Size {
                    width: taffy::Dimension::auto(),
                    height: taffy::Dimension::auto(),
                },
                min_size: taffy::Size {
                    width: taffy::LengthPercentageAuto::length(150.0),
                    height: taffy::LengthPercentageAuto::auto(),
                },
                grid_column: taffy::Line {
                    start: taffy::GridPlacement::from_line_index(1),
                    end: taffy::GridPlacement::Span(1),
                },
                grid_row: taffy::Line {
                    start: taffy::GridPlacement::from_line_index(1),
                    end: taffy::GridPlacement::Span(1),
                },
                ..Default::default()
            };
            runtime.corrupt_shadow_style_for_test(kids[0], corrupt);
            let shadow2 = shadow_after_bare_solve(&mut runtime);
            let report = parity_report(&committed, &shadow2, TOLERANCE_PX);
            assert!(
                report.iter().any(|d| d.widget == kids[0].raw().get()),
                "comparator must detect (and localize) a content floor stamped \
                 on the Fr axis: the child overflows its 100px cell to 150px \
                 but the report did not flag it; got:\n{report:#?}"
            );
        });
    });
}

// ── Intrinsic-leaf fixture (mirrors the `par_p415_grid_styles_parity`
//    `test_box`: an Auto-sized leaf carrying a width→Size measure
//    context returning its fixed intrinsic — the SWAP's content source).

use openapp_widget::{PaintCtx, Renderable, Widget};

struct TestBox {
    w: f32,
    h: f32,
}

impl Renderable for TestBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for TestBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TestBox"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (w, h) = (self.w, self.h);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

fn test_box(w: f32, h: f32) -> TestBox {
    TestBox { w, h }
}
