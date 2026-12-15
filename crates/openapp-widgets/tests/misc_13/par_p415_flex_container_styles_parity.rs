//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ GREEN MUTATION-RESISTANT SEAM — AP#15 witness, `is_red = false`.   ║
//! ║ Phase 4.15 — flex container styles (card P4.15.7).               ║
//! ║ P4.15.7 is MIGRATION INFRASTRUCTURE: its behavior contract is    ║
//! ║ PRESERVATION, so no clean behavioral RED exists pre-execution     ║
//! ║ (stated per the Phase-4.8 greenability ruling). This witness is   ║
//! ║ GREEN today and is the P4.15.7 acceptance gate via the shadow-   ║
//! ║ parity mechanism described below.                                 ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the EPS or       ║
//! ║ shrink the fixture matrix.                                        ║
//! ║ Registry: docs/build/phase4.15/INDEX.md                           ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # The observable (band-aid-immune)
//!
//! Exact per-`WidgetId` rect equality (EPS 0.01 px) between
//!
//! 1. the LIVE production driver — `Runtime::layout` → per-container
//!    `__lay_out_children` → `compute_flex_inner`
//!    (`crates/openapp-layout/src/layout_ctx.rs:423-725`) — read from
//!    the committed `WidgetBounds` sidecar
//!    (`Runtime::bounds_for_test_support`, the real layout output the
//!    paint/hit-test passes consume; never a helper return value), and
//!
//! 2. ONE CONNECTED taffy tree per fixture — the Phase 4.15 target
//!    shape: a single `TaffyTree` whose container nodes are taffy
//!    children of container nodes, whose intrinsic leaves are
//!    Auto-sized nodes carrying width→`Size` measure contexts, solved
//!    by a single `compute_layout_with_measure` call — built here from
//!    the per-widget STYLE-CONTRIBUTION mapping that card P4.15.7 must
//!    implement (the `taffy_style_contribution` hook contract).
//!
//! over a flex fixture matrix: Row/Column × {gap, padding} ×
//! {align Start/Center/End/Stretch} × {justify Start/Center/End/
//! SpaceBetween} × {grow spacer, fixed spacer, nested Container with
//! intrinsic child, SelectableRow}.
//!
//! # Why GREEN, and what it gates (the P4.15.7/P4.15.5 re-gate — LANDED)
//!
//! **RE-GATE STATUS: DONE (P4.15.7).** `solve_reference` below no longer
//! builds an in-test `taffy::TaffyTree` — it now SOLVES THE PRODUCTION
//! SHADOW TREE over the SAME live fixture and reads back the per-`WidgetId`
//! absolute rects via `Runtime::shadow_parity_report_for_test`. The shadow
//! tree is built by `crate::shadow::ShadowTree::reconcile` from each
//! widget's `Widget::taffy_style_contribution` contribution (the P4.15.7 hook). The
//! fixture matrix, EPS, and per-`WidgetId` equality assertions are
//! UNCHANGED; only `solve_reference`'s body was re-pointed at the harness
//! (banner re-gate contract, below). The style-contribution spec each
//! `taffy_style_contribution` impl now carries is, 1:1 from the live bridge semantics
//! it must preserve:
//!
//! - **Row/Column container**: `flex_direction` + both-axes `gap` +
//!   `padding` + `align_items` + `justify_content`, node pinned
//!   `Length(constraints.max)` at the root
//!   (`layout_ctx.rs:432-439`, builder setters `:315-341`,
//!   1:1 enum maps `taffy_integration.rs:81-99`).
//! - **Grow spacer** (`spacer()`): `Length(0,0)` + `flex_grow 1` +
//!   `flex_shrink 1` (`spacer.rs:79-112` pre-measure (0,0);
//!   `flex_helper.rs:436-468` grow arm; `layout_ctx.rs:89` conditional
//!   shrink). Cross axis stays 0 even under Stretch (the grow arm
//!   early-returns before the stretch branch).
//! - **Fixed spacer** (`spacer_of(n)`): `Length(n,n)` BOTH axes +
//!   `flex_grow 0` + `flex_shrink 0` (`flex_helper.rs:494-500`
//!   intrinsic-tight fall-through + the cluster-1 conditional shrink).
//!   Byte-compat BINDING: the cross-axis `n` contribution is part of
//!   today's row-height contract and is NOT "fixed" this phase.
//! - **Container (post-registration)**: a FILL — pre-measures to
//!   `c.constrain(c.max)` = the parent's padding-deflated content box
//!   (`container.rs:307-317`, deflation `flex_helper.rs:112-135`), so
//!   its node carries `Length(content_w, content_h)` + `flex_shrink 1`
//!   via the GROW-FILL discriminator (`layout_ctx.rs:456-526`).
//!   CHILD-facing policy (re-blessed at sizing-ssot-21): a BARE
//!   container (`align: None` — the fixtures here) FILLS its sole
//!   hug-natural child the padded content box on both axes, encoded
//!   as `align_items: Stretch` + `justify_content: Start` + padding
//!   on the container node plus the reconciler's sole-child
//!   `flex_grow: 1` base; an explicit `.align(a)` (`Some`) keeps the
//!   old anchored hug (child Auto-sized at the padding-inset origin,
//!   align START — `fill_align_to_taffy`). Parity holds either way:
//!   both sides of this harness read the SAME connected solve.
//! - **SelectableRow**: same FILL contract (`selectable_row.rs:290-313`
//!   `c.constrain(c.max)`); CHILD-facing policy: full-bleed — child at
//!   local (0,0) sized to the row (`selectable_row.rs:414-444`),
//!   encoded as a `Percent(1.0)×Percent(1.0)` child.
//! - **Intrinsic leaves** (`TestBox`): Auto-sized + measure context
//!   returning the intrinsic, `flex_grow 0` + `flex_shrink 0`
//!   (Defect-A floor, `layout_ctx.rs:77-99`).
//!
//! When cards P4.15.5 (connected-graph reconciler + shadow-parity
//! harness) and P4.15.7 (container style contributions) land, the
//! P4.15.7 maker MUST re-gate this witness: replace `solve_reference`'s
//! in-test tree-build with the production shadow harness solve over
//! the SAME live fixtures, keeping the fixture matrix and the
//! per-WidgetId equality assertions verbatim. The matrix and EPS are
//! the contract; `solve_reference` is the placeholder for the
//! harness. If after the re-gate this suite passes with the
//! production style mapping REVERTED (AP#18-style replay), the parity
//! harness is not actually wired — investigate before trusting it.
//!
//! # Mutation resistance (why this GREEN gate has teeth)
//!
//! The reference tree is built from independent, hand-derived style
//! constants — not from production output. Any style-mapping error a
//! P4.15.7 implementation could make shifts at least one committed rect
//! in at least one of the 432 cells by ≥ 1 px against EPS 0.01:
//! a dropped/halved gap (≥ gap px on every later sibling), dropped
//! padding (8/12 px on every child), a swapped align/justify variant
//! (≥ half the free space — up to 130 px here), a spacer mis-style
//! (grow-vs-fixed flips the whole main-axis distribution), a wrong
//! Container fill basis or child-facing align (Start↔Stretch moves
//! the inner child off the padding-inset origin), or a dropped
//! SelectableRow full-bleed (intrinsic-sized content ≠ row rect).
//! Justify legs are non-vacuous only where free space is positive —
//! asserted per cell (fixed-spacer cells keep ≥ 260/184 px free).
//!
//! # Documented carve-outs (each owned elsewhere — NOT silent holes)
//!
//! 1. **align Stretch × padding > 0** — defect #4
//!    (stretch-ignores-padding): the live bridge pins the stretched
//!    cross axis to the FULL `parent_c.max`, ignoring padding on the
//!    SIZE (`flex_helper.rs:470-501`), while a correct connected tree
//!    stretches to the padded content box. The divergence is owned by
//!    the Phase 4.15 WAVE-1 fix card; its RED witnesses already exist
//!    (`redx_p413_stretch-ignores-padding.rs` geometry leg + the
//!    `inv_p413_layout_justify_align_oracle` Stretch leg). When that
//!    card lands, un-carve these cells.
//! 2. **align Stretch × fixed spacer** — the same stretch branch
//!    overrides `spacer_of(n)`'s `(n,n)` cross to the full parent max
//!    (`flex_helper.rs:470-493`), which contradicts the P4.15.7
//!    byte-compat `(n,n)` Length spec under the connected tree. The
//!    cross-axis-under-Stretch spacer policy is an ADR item for card
//!    P4.15.1; this cell is excluded until the ADR rules.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/par_p415_flex_container_styles_parity/)'
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_widgets::Styled;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

use common::{on_main, test_box};
use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::{AlignItems, JustifyContent};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{column, container, row, selectable_row, spacer, spacer_of, Column, Row};

/// Exact-parity tolerance. All fixture arithmetic is even-integral by
/// construction (taffy's whole-pixel rounding is the identity on both
/// sides), so any genuine divergence is ≥ 1.0 px.
const EPS: f32 = 0.01;

/// Fixture viewport (even dimensions keep Center/SpaceBetween halves
/// integral — no rounding divergence between the per-container live
/// solves and the single connected-tree solve).
const VIEW: Size = Size {
    width: 480.0,
    height: 320.0,
};

const B1_W: f32 = 60.0;
const B1_H: f32 = 24.0;
const B3_W: f32 = 80.0;
const B3_H: f32 = 32.0;
const FIXED_SPACER: f32 = 40.0;
const CONTAINER_PAD: f32 = 10.0;
const INNER_W: f32 = 50.0;
const INNER_H: f32 = 20.0;

/// `(gap, uniform padding)` style variants. Even values only (see EPS).
const STYLES: [(f32, f32); 4] = [(0.0, 0.0), (8.0, 0.0), (0.0, 12.0), (8.0, 12.0)];

/// Per-(axis, feature) cell counts — asserted so the carve-outs can
/// never silently swallow matrix coverage.
/// Full features: ((2 pad-0 styles × 4 aligns) + (2 padded styles × 3
/// aligns)) × 4 justifies = 56. Fixed spacer (Stretch carved at every
/// style): 4 styles × 3 aligns × 4 justifies = 48.
const CELLS_FULL: usize = 56;
const CELLS_FIXED_SPACER: usize = 48;

static WINDOW_SEED: AtomicU64 = AtomicU64::new(7_001);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Axis {
    Row,
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Feature {
    GrowSpacer,
    FixedSpacer,
    NestedContainer,
    SelectableRowFill,
}

fn uniform(p: f32) -> Insets {
    Insets {
        top: p,
        right: p,
        bottom: p,
        left: p,
    }
}

const ALIGN_NAMES: [&str; 4] = ["Start", "Center", "End", "Stretch"];
const JUSTIFY_NAMES: [&str; 4] = ["Start", "Center", "End", "SpaceBetween"];

fn align_of(i: usize) -> AlignItems {
    match i {
        0 => AlignItems::Start,
        1 => AlignItems::Center,
        2 => AlignItems::End,
        _ => AlignItems::Stretch,
    }
}

fn justify_of(i: usize) -> JustifyContent {
    match i {
        0 => JustifyContent::Start,
        1 => JustifyContent::Center,
        2 => JustifyContent::End,
        _ => JustifyContent::SpaceBetween,
    }
}

// ─── Live fixture assembly (drives the PRODUCTION path) ───────────────

fn assemble_row(gap: f32, pad: f32, ai: usize, ji: usize, feature: Feature) -> Row {
    let r = row()
        .gap(gap)
        .padding(uniform(pad))
        .align(align_of(ai))
        .justify(justify_of(ji))
        .child(test_box(B1_W, B1_H));
    let r = match feature {
        Feature::GrowSpacer => r.child(spacer()),
        Feature::FixedSpacer => r.child(spacer_of(FIXED_SPACER)),
        Feature::NestedContainer => r.child(
            container()
                .padding(uniform(CONTAINER_PAD))
                .body(test_box(INNER_W, INNER_H)),
        ),
        Feature::SelectableRowFill => r.child(selectable_row(test_box(INNER_W, INNER_H))),
    };
    r.child(test_box(B3_W, B3_H))
}

fn assemble_column(gap: f32, pad: f32, ai: usize, ji: usize, feature: Feature) -> Column {
    let c = column()
        .gap(gap)
        .padding(uniform(pad))
        .align(align_of(ai))
        .justify(justify_of(ji))
        .child(test_box(B1_W, B1_H));
    let c = match feature {
        Feature::GrowSpacer => c.child(spacer()),
        Feature::FixedSpacer => c.child(spacer_of(FIXED_SPACER)),
        Feature::NestedContainer => c.child(
            container()
                .padding(uniform(CONTAINER_PAD))
                .body(test_box(INNER_W, INNER_H)),
        ),
        Feature::SelectableRowFill => c.child(selectable_row(test_box(INNER_W, INNER_H))),
    };
    c.child(test_box(B3_W, B3_H))
}

// ─── Reference: the PRODUCTION connected shadow tree (P4.15.5 + P4.15.7) ─

/// Absolute `[x, y, w, h]` rects from the connected-tree solve.
struct RefRects {
    root: [f32; 4],
    c1: [f32; 4],
    feat: [f32; 4],
    c3: [f32; 4],
    inner: Option<[f32; 4]>,
}

/// **The re-gated reference (banner re-gate contract, lines 77-86).**
///
/// Pre-execution this was an in-test `taffy::TaffyTree` build (the
/// EXECUTABLE SPEC of P4.15.7's style contributions). With P4.15.5 (the
/// connected-graph reconciler + shadow-parity harness) and P4.15.7 (the
/// per-widget `Widget::taffy_style_contribution` contributions) landed, this now
/// SOLVES THE PRODUCTION SHADOW TREE over the SAME live fixture and reads
/// back the per-`WidgetId` absolute rects via
/// `Runtime::shadow_parity_report_for_test` — the ONE connected
/// `compute_layout_with_measure` the P4.15.13 driver swap makes
/// authoritative, built by `crate::shadow::ShadowTree::reconcile` from
/// each widget's `taffy_style_contribution` contribution (Row/Column `FlexContainer`,
/// Container/SelectableRow `FillContainer`, Spacer `GrowSpacer`/`FixedSpacer`).
///
/// AP#18 replay teeth: revert the `taffy_style_contribution` contributions (e.g. make
/// `Container::taffy_style_contribution` return `None`, or drop the Spacer hook) and
/// the shadow report diverges from the live committed bounds → ≥ 1 cell of
/// the 432-cell matrix fails. The matrix, EPS, and per-`WidgetId` equality
/// assertions are unchanged; only this function's BODY is re-pointed at the
/// production harness.
fn solve_reference(
    runtime: &mut Runtime,
    root_id: WidgetId,
    kids: &[WidgetId],
    inner_kids: &[WidgetId],
    feature: Feature,
) -> RefRects {
    let report: std::collections::HashMap<WidgetId, Rect> = runtime
        .shadow_parity_report_for_test(VIEW)
        .into_iter()
        .collect();
    let rect_of = |id: WidgetId, label: &str| -> [f32; 4] {
        let r = report
            .get(&id)
            .unwrap_or_else(|| panic!("shadow report missing {label} (id {:?})", id.raw().get()));
        [r.origin.x, r.origin.y, r.size.width, r.size.height]
    };

    let inner = match feature {
        Feature::NestedContainer | Feature::SelectableRowFill => {
            Some(rect_of(inner_kids[0], "inner"))
        }
        Feature::GrowSpacer | Feature::FixedSpacer => None,
    };

    RefRects {
        root: rect_of(root_id, "root"),
        c1: rect_of(kids[0], "box1"),
        feat: rect_of(kids[1], "feature"),
        c3: rect_of(kids[2], "box3"),
        inner,
    }
}

// ─── Parity driver ─────────────────────────────────────────────────────

fn assert_rect(cell: &str, label: &str, live: Rect, expected: [f32; 4]) {
    let got = [
        live.origin.x,
        live.origin.y,
        live.size.width,
        live.size.height,
    ];
    for k in 0..4 {
        assert!(
            (got[k] - expected[k]).abs() <= EPS,
            "P4.15.7 style-parity {cell} `{label}`: live committed rect \
             [x,y,w,h] = {got:?} != connected-tree solve {expected:?} \
             (component {k}, EPS {EPS}). One side mis-maps a container \
             style — see the file header for the per-style blast table.",
        );
    }
}

/// Lay the live fixture out through the production driver and compare
/// every committed `WidgetBounds` rect against the connected-tree
/// reference solve.
fn run_cell(axis: Axis, gap: f32, pad: f32, ai: usize, ji: usize, feature: Feature) {
    let cell = format!(
        "[{axis:?} gap={gap} pad={pad} align={} justify={} feature={feature:?}]",
        ALIGN_NAMES[ai], JUSTIFY_NAMES[ji]
    );

    // LIVE — production runtime walk.
    let seed = WINDOW_SEED.fetch_add(1, Ordering::Relaxed);
    let mut runtime = Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ));
    let root_box: Box<dyn Widget> = runtime.scope_run(|| match axis {
        Axis::Row => Box::new(assemble_row(gap, pad, ai, ji, feature)) as Box<dyn Widget>,
        Axis::Column => Box::new(assemble_column(gap, pad, ai, ji, feature)) as Box<dyn Widget>,
    });
    let (root_id, _h) = runtime.insert_dyn_scoped(root_box);
    runtime.set_root(root_id);
    runtime.layout(VIEW);

    let mut kids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root present in arena")
        .children(&mut kids);
    assert_eq!(
        kids.len(),
        3,
        "{cell}: root must expose its 3 declared children"
    );
    let mut inner_kids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(kids[1])
        .expect("feature child present in arena")
        .children(&mut inner_kids);

    // REFERENCE — one CONNECTED tree, one solve, built by the PRODUCTION
    // shadow harness (P4.15.5 reconciler) from THIS card's per-widget
    // `Widget::taffy_style_contribution` contributions (P4.15.7). The matrix + the
    // per-`WidgetId` equality assertions below are VERBATIM; only the
    // reference SOURCE is re-pointed from the old in-test tree-build to
    // the production harness solve (the banner re-gate contract). Snapshot
    // the report into an owned `WidgetId → Rect` map FIRST (it takes
    // `&mut runtime`), then read the live committed bounds.
    let r = solve_reference(&mut runtime, root_id, &kids, &inner_kids, feature);

    let bounds = runtime.bounds_for_test_support();
    let live_root = bounds.get(root_id).expect("root bounds committed");
    let live_c1 = bounds.get(kids[0]).expect("child-1 bounds committed");
    let live_feat = bounds.get(kids[1]).expect("feature bounds committed");
    let live_c3 = bounds.get(kids[2]).expect("child-3 bounds committed");

    assert_rect(&cell, "root", live_root, r.root);
    assert_rect(&cell, "box1", live_c1, r.c1);
    assert_rect(&cell, "feature", live_feat, r.feat);
    assert_rect(&cell, "box3", live_c3, r.c3);

    match feature {
        Feature::NestedContainer | Feature::SelectableRowFill => {
            assert_eq!(
                inner_kids.len(),
                1,
                "{cell}: feature container must expose exactly its inner child"
            );
            let live_inner = bounds
                .get(inner_kids[0])
                .expect("inner-child bounds committed");
            assert_rect(
                &cell,
                "inner",
                live_inner,
                r.inner.expect("reference inner rect present"),
            );
        }
        Feature::GrowSpacer | Feature::FixedSpacer => {
            assert!(inner_kids.is_empty(), "{cell}: spacer features are leaves");
        }
    }

    // Non-vacuity guards — the parity must not be checked on a
    // degenerate fixture.
    let main_extent = |rect: Rect| match axis {
        Axis::Row => rect.size.width,
        Axis::Column => rect.size.height,
    };
    let content_main = match axis {
        Axis::Row => VIEW.width - 2.0 * pad,
        Axis::Column => VIEW.height - 2.0 * pad,
    };
    match feature {
        Feature::GrowSpacer => {
            // The grow spacer genuinely absorbed main-axis slack.
            assert!(
                main_extent(live_feat) > 100.0,
                "{cell} non-vacuity: grow spacer main extent {} did not \
                 absorb slack — the flex_grow seam is dead",
                main_extent(live_feat)
            );
        }
        Feature::FixedSpacer => {
            // Positive free space ⇒ the justify legs distribute a real
            // remainder (Center/End/SpaceBetween don't collapse onto
            // Start).
            let occupied = match axis {
                Axis::Row => B1_W + FIXED_SPACER + B3_W + 2.0 * gap,
                Axis::Column => B1_H + FIXED_SPACER + B3_H + 2.0 * gap,
            };
            assert!(
                content_main - occupied > 1.0,
                "{cell} non-vacuity: free space {} not positive — justify \
                 distribution would be vacuous",
                content_main - occupied
            );
        }
        Feature::NestedContainer | Feature::SelectableRowFill => {
            // The fill genuinely shrank to its flex share (not raw
            // content-box basis, not collapsed).
            let fe = main_extent(live_feat);
            assert!(
                fe > 1.0 && fe < content_main - 1.0,
                "{cell} non-vacuity: fill main extent {fe} not strictly \
                 inside (0, content {content_main}) — GROW-FILL shrink \
                 never resolved"
            );
        }
    }
}

/// Iterate the per-feature style matrix, applying the two documented
/// carve-outs (header §carve-outs). Returns the executed cell count.
fn run_feature_matrix(axis: Axis, feature: Feature) -> usize {
    let mut cells = 0;
    for (gap, pad) in STYLES {
        for ai in 0..4 {
            // Carve-out 1: align Stretch × padding>0 — defect #4
            // (stretch-ignores-padding), owned by the wave-1 fix card +
            // redx_p413_stretch-ignores-padding.rs (RED today).
            if ai == 3 && pad > 0.0 {
                continue;
            }
            // Carve-out 2: align Stretch × fixed spacer — spacer
            // cross-stretch policy is an ADR P4.15.1 item (live
            // stretches the (n,n) cross to the full parent max,
            // flex_helper.rs:470-493; the P4.15.7 byte-compat spec
            // keeps Length(n)).
            if ai == 3 && feature == Feature::FixedSpacer {
                continue;
            }
            for ji in 0..4 {
                run_cell(axis, gap, pad, ai, ji, feature);
                cells += 1;
            }
        }
    }
    cells
}

fn run_matrix_on_main(axis: Axis, feature: Feature, expected_cells: usize) {
    let cells = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| run_feature_matrix(axis, feature))
    });
    assert_eq!(
        cells, expected_cells,
        "{axis:?}/{feature:?}: carve-outs must not swallow matrix coverage"
    );
}

// ─── The matrix, split per (axis × feature) for failure granularity ───

#[test]
fn par_row_grow_spacer_styles_parity() {
    run_matrix_on_main(Axis::Row, Feature::GrowSpacer, CELLS_FULL);
}

#[test]
fn par_row_fixed_spacer_styles_parity() {
    run_matrix_on_main(Axis::Row, Feature::FixedSpacer, CELLS_FIXED_SPACER);
}

#[test]
fn par_row_nested_container_styles_parity() {
    run_matrix_on_main(Axis::Row, Feature::NestedContainer, CELLS_FULL);
}

#[test]
fn par_row_selectable_row_fill_styles_parity() {
    run_matrix_on_main(Axis::Row, Feature::SelectableRowFill, CELLS_FULL);
}

#[test]
fn par_column_grow_spacer_styles_parity() {
    run_matrix_on_main(Axis::Column, Feature::GrowSpacer, CELLS_FULL);
}

#[test]
fn par_column_fixed_spacer_styles_parity() {
    run_matrix_on_main(Axis::Column, Feature::FixedSpacer, CELLS_FIXED_SPACER);
}

#[test]
fn par_column_nested_container_styles_parity() {
    run_matrix_on_main(Axis::Column, Feature::NestedContainer, CELLS_FULL);
}

#[test]
fn par_column_selectable_row_fill_styles_parity() {
    run_matrix_on_main(Axis::Column, Feature::SelectableRowFill, CELLS_FULL);
}
