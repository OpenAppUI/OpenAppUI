//! **P4.13 coverage probe — Horizontal nested x-accumulation:
//! `Row > Row > leaf` — the deep leaf's ABSOLUTE x equals the
//! accumulated x-offsets (positive-path / correctness; expected GREEN if
//! the feature works).**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/row.rs` (`Row::__lay_out_children`, ~:295)
//! -> `crates/openapp-widgets/src/flex_helper.rs`
//! (`lay_out_flex_with_rects_runtime`) -> `compute_flex_inner` per-child
//! `location.x` read-back, driven through the PRODUCTION
//! `Runtime::layout(viewport)` entry point. The accumulation under test is
//! `crates/openapp-widget/src/runtime.rs` ~:7830:
//!
//! ```ignore
//! let child_origin = Point::new(origin.x + local_rect.origin.x, origin.y + local_rect.origin.y);
//! layout_subtree_at_known_rect(.., child_origin, local_rect.size);
//! ```
//!
//! When an inner `Row` is itself a flex child of an outer `Row`, the inner
//! Row's own children are placed via a SECOND application of the same
//! translate-by-local-origin recursion. A leaf two levels deep therefore
//! has absolute x = `outer.origin.x` + `inner_row_local.origin.x`
//! + `inner_leaf_local.origin.x`. This probe pins that COMPOSITION end to
//! end on the real bounds sidecar.
//!
//! Per-child geometry is read back via the CORRECT accessor
//! `Runtime::bounds_for_test_support()` — the real `WidgetBounds` sidecar
//! keyed by canonical arena ids, NOT the corrupted
//! `bounds_snapshot_for_test()` which enumerates synthetic keys and misses
//! real flex-child bounds (DEFECT E).
//!
//! # What this probe asserts (meaningful, band-aid-immune correctness)
//!
//! Build `Row(gap Go){ leafA = button(WIDE), innerRow(gap Gi){ leafB =
//! button, leafC = button } }` at a generous viewport (so no shrink
//! pressure; every leaf resolves to its intrinsic width). Read the three
//! leaf rects from the production bounds sidecar and assert:
//!
//!   1. OUTER COMPOSITION (LOAD-BEARING) — `leafB.origin.x` (absolute)
//!      == `leafA.origin.x + leafA.width + Go`. The inner Row's first
//!      child is offset rightward by the OUTER sibling's resolved width
//!      plus the OUTER gap. It reads `leafA.width` from the ACTUAL
//!      resolved rect, so it is immune to the host's font-dependent button
//!      width: whatever leafA measures, leafB starts one outer-sibling +
//!      one outer-gap to its right.
//!   2. INNER COMPOSITION (LOAD-BEARING) — `leafC.origin.x` ==
//!      `leafB.origin.x + leafB.width + Gi`. The inner Row's local x-offset
//!      (its own gap) composes ON TOP of the outer allocation: the second
//!      inner leaf sits one inner-leaf-width + one INNER gap past the
//!      first inner leaf. Pins that the inner gap is applied in addition
//!      to the outer offset, not instead of it.
//!   3. STRICTLY INCREASING / NO RESET (non-vacuous guard) —
//!      `leafA.origin.x < leafB.origin.x < leafC.origin.x`, and the deep
//!      leaves are NOT reset to the root origin: `leafB.origin.x` is
//!      strictly greater than `leafA.origin.x` by MORE than leafA's width
//!      (i.e. leafB does not overlap leafA / restart at 0). This is what
//!      makes (1)/(2) non-vacuous: a buggy nested path that dropped the
//!      outer offset and placed the inner Row's children at the ROOT
//!      origin (the "origin-stacking" failure mode, cf. Defect D /
//!      probe L2) would leave leafB.origin.x ≈ 0 and FAIL here.
//!
//! All observables are measured Rect geometry pulled from the runtime's
//! real bounds sidecar after a full production `layout` walk — NOT a
//! return value, a trace, or a source grep.
//!
//! # EXPECTED vs would-be-RED
//!
//! - EXPECTED (correct behavior): the deep leaf absolute x = outer-sibling
//!   width + outer gap + inner local x; strictly increasing across the
//!   nested row chain, never reset to the root origin. GREEN when nested
//!   Row x-accumulation works.
//! - If the inner Row's children restart at x≈0 (outer offset dropped),
//!   or the inner gap leaks/doubles, or the offsets fail to compose, this
//!   probe FAILS RED — a NEW bug beyond the known set. The RED would be
//!   honest and is NOT to be weakened or ignored.
//!
//! # Distinctness (DEDUP)
//!
//! - `seam_taffy_quirks_1_spacer_pre_measure_horizontal_flex.rs` is a
//!   single FLAT Row (Spacer slack, one level) — no nesting.
//! - `seam_taffy_quirks_5_min_max_content_nested_flex.rs` is Row>Column
//!   but stops at the inner Column's bounds (asserts inner-Column width
//!   `<=` intrinsic + Column-B right-of-Column-A); it never reads a leaf
//!   two levels deep nor checks the absolute-x ACCUMULATION onto a leaf.
//! - `probe_p413_cov_layout_row_gap_exact_stride_runtime.rs` pins the
//!   exact gap stride within ONE flat Row — no nesting, no composition of
//!   an inner local x-offset onto an outer allocation.
//! - `probe_p413_layout_no_origin_stacking.rs` (L2) witnesses the
//!   release-stub total-overlap defect at a different seam; it does not
//!   assert the positive nested-Row x accumulation arithmetic.
//!
//! This probe is the FIRST to compose `Row > Row` x-offset accumulation
//! down to a LEAF through the production Runtime rects-out path — the
//! x-axis sibling of the deep-nest gap. Mirrors the production-Runtime
//! harness of the row-gap stride probe.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout × layout; kind=correctness; mechanism=nested-Row>Row>leaf-
//! deep-leaf-absolute-x-equals-outer-sibling-width-plus-outer-gap-plus-
//! inner-local-x-through-the-production-Runtime-rects-out-translate-by-
//! local-origin-recursion; P4.13 positive-path GREEN coverage probe`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{button, row};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Outer Row gap (logical px) — separates leafA from the inner Row. A
/// distinct round value (12) that is unmistakable against the INNER gap
/// (7) and against a dropped (0) or doubled offset, so a failure message
/// reads clearly.
const GAP_OUTER: f32 = 12.0;

/// Inner Row gap (logical px) — separates leafB from leafC. Deliberately
/// DIFFERENT from the outer gap so the two compose-arithmetic assertions
/// cannot be satisfied by accidentally using the wrong gap.
const GAP_INNER: f32 = 7.0;

/// Distinct button labels so each leaf is identifiable in failure output
/// and so leafA's width differs from the inner leaves' (a uniform width
/// could mask an accumulation computed off the WRONG sibling). leafA's
/// label is deliberately the WIDEST so its resolved width is the dominant
/// term in the outer offset.
const LABEL_A: &str = "Outer Wide Leaf A";
const LABEL_B: &str = "Bee";
const LABEL_C: &str = "Cee Three";

/// Generous viewport — far wider than any plausible total laid-out row
/// (one wide button + two short buttons + two gaps is well under 1200 px
/// on a normal host) so Taffy has slack to spare and applies ZERO shrink
/// pressure. Every leaf therefore resolves to its intrinsic width and the
/// x-offsets are the pure accumulation, not a shrink artifact.
const VIEWPORT: Size = Size {
    width: 1400.0,
    height: 200.0,
};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy
/// rounds to whole pixels by default and successive rounded boundaries
/// (two levels of translate-by-local-origin here) can drift sub-pixel; a
/// 1.5 px window absorbs that without ever admitting a real accumulation
/// regression (a dropped outer offset collapses leafB.origin.x by leafA's
/// width + GAP_OUTER ≫ 1.5 px; a dropped inner gap misses by GAP_INNER =
/// 7 px).
const EPS: f32 = 1.5;

/// Mint a per-test `Runtime` (seeded for isolation under the shared
/// singleton scope).
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Read a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support` — NOT the corrupted
/// `bounds_snapshot_for_test`, DEFECT E). A missing entry is a
/// precondition failure (the rects-out path failed to reach the leaf),
/// surfaced with a clear diagnostic.
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov nested-row-x — leaf `{label}` (id {id_raw}) has NO entry \
                 in the WidgetBounds sidecar after Runtime::layout({VIEWPORT:?}). \
                 The nested-Row flex rects-out path did not reach this widget — see \
                 row.rs::Row::__lay_out_children + \
                 flex_helper.rs::lay_out_flex_with_rects_runtime + \
                 runtime.rs child_origin translate-by-local-origin recursion.",
                id_raw = id.raw().get(),
            )
        })
}

/// Direct children of `parent` via the canonical `Widget::children` walk,
/// in declaration order.
fn children_of(arena: &WidgetArena, parent: WidgetId) -> Vec<WidgetId> {
    let mut out: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(parent) {
        widget.children(&mut out);
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=layout × layout; kind=correctness; mechanism=nested-Row>Row>leaf-deep-leaf-absolute-x-equals-outer-sibling-width-plus-outer-gap-plus-inner-local-x-through-the-production-Runtime-rects-out-translate-by-local-origin-recursion
#[test]
fn nested_row_deep_leaf_absolute_x_accumulates_outer_offset_plus_inner_local() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build Row(gap Go){ leafA, innerRow(gap Gi){ leafB, leafC } }
            //    All leaves are real production Button widgets (non-spacer
            //    flex leaves): each gets a TIGHT min==max==intrinsic
            //    constraint (flex_grow=0.0), so under the generous viewport
            //    none grows or shrinks and each resolves to its intrinsic
            //    width.
            let mut runtime = make_runtime(0x0413_2EED);
            let outer = runtime.scope_run(|| {
                row().gap(GAP_OUTER).child(button(LABEL_A)).child(
                    row()
                        .gap(GAP_INNER)
                        .child(button(LABEL_B))
                        .child(button(LABEL_C)),
                )
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(outer));
            runtime.set_root(root_id);
            // Production layout walk: tight root viewport ->
            // Row::__lay_out_children -> lay_out_flex_with_rects_runtime ->
            // translate-by-local-origin recursion -> bounds sidecar.
            runtime.layout(VIEWPORT);

            // ── Resolve the tree by STRUCTURE (not a flat button filter),
            //    so leafA (a direct child of the outer Row) is
            //    distinguished from leafB/leafC (children of the inner
            //    Row). outer.children == [leafA_button, inner_row];
            //    inner_row.children == [leafB, leafC].
            let outer_children = children_of(&runtime.arena(), root_id);
            assert_eq!(
                outer_children.len(),
                2,
                "P4.13 cov nested-row-x SETUP — outer Row must register exactly 2 \
                 children (leafA button + inner Row); found {}. If this trips the \
                 probe is mis-wired — fix the SETUP, not the assertion.",
                outer_children.len(),
            );

            let leaf_a_id = outer_children[0];
            let inner_row_id = outer_children[1];

            // Sanity: child[0] is the leaf Button, child[1] is the inner
            // Row (not the other way around). Pins declaration order so the
            // accumulation math references the correct widgets.
            assert_eq!(
                runtime.arena().get(leaf_a_id).map(|w| w.type_name()),
                Some("Button"),
                "P4.13 cov nested-row-x SETUP — outer Row child[0] must be the \
                 leafA Button; got type_name {:?}.",
                runtime.arena().get(leaf_a_id).map(|w| w.type_name()),
            );
            assert_eq!(
                runtime.arena().get(inner_row_id).map(|w| w.type_name()),
                Some("Row"),
                "P4.13 cov nested-row-x SETUP — outer Row child[1] must be the \
                 inner Row; got type_name {:?}.",
                runtime.arena().get(inner_row_id).map(|w| w.type_name()),
            );

            let inner_children = children_of(&runtime.arena(), inner_row_id);
            assert_eq!(
                inner_children.len(),
                2,
                "P4.13 cov nested-row-x SETUP — inner Row must register exactly 2 \
                 leaf Buttons (leafB + leafC); found {}.",
                inner_children.len(),
            );
            let leaf_b_id = inner_children[0];
            let leaf_c_id = inner_children[1];

            // ── Pull the three leaf rects from the real bounds sidecar.
            let leaf_a = bounds_of(&runtime, leaf_a_id, LABEL_A);
            let leaf_b = bounds_of(&runtime, leaf_b_id, LABEL_B);
            let leaf_c = bounds_of(&runtime, leaf_c_id, LABEL_C);

            // Width sanity (host-capability precondition, NOT the
            // observable): with a non-degenerate host font each button has
            // a positive intrinsic width. If widths collapse to ~0 the
            // accumulation is uninformative (every origin coincides).
            for (label, rect) in [(LABEL_A, leaf_a), (LABEL_B, leaf_b), (LABEL_C, leaf_c)] {
                assert!(
                    rect.size.width > EPS,
                    "P4.13 cov nested-row-x PRECONDITION — leaf {label:?} resolved \
                     to a ~zero width ({w}); the host font collection likely yields \
                     zero-advance glyphs, so the x-accumulation observable cannot be \
                     witnessed. rect = {rect:?}",
                    w = rect.size.width,
                );
            }

            // ── OBSERVABLE 3a (non-vacuous guard) — the deep leaves are
            //    NOT reset to the root origin. The inner Row's first leaf
            //    must sit well to the RIGHT of leafA's right edge (origin-
            //    stacking / restart-at-0 would put leafB.origin.x ≈ 0,
            //    BELOW leafA's right edge). This is what makes the exact-
            //    composition assertions below non-trivial.
            let leaf_a_right = leaf_a.origin.x + leaf_a.size.width;
            assert!(
                leaf_b.origin.x >= leaf_a_right - EPS,
                "P4.13 cov nested-row-x — inner Row's first leaf RESET toward the \
                 root origin: leafB.origin.x ({bx}) is NOT to the right of leafA's \
                 right edge ({a_right} = leafA.origin.x {ax} + leafA.width {aw}). \
                 The nested rects-out path dropped the OUTER offset (origin-stacking \
                 failure mode). leafA = {leaf_a:?}, leafB = {leaf_b:?}.",
                bx = leaf_b.origin.x,
                a_right = leaf_a_right,
                ax = leaf_a.origin.x,
                aw = leaf_a.size.width,
            );

            // ── OBSERVABLE 3b (non-vacuous guard) — strictly increasing
            //    across the nested chain.
            assert!(
                leaf_a.origin.x < leaf_b.origin.x && leaf_b.origin.x < leaf_c.origin.x,
                "P4.13 cov nested-row-x — leaf x-origins must strictly increase \
                 across the nested Row>Row chain (leafA < leafB < leafC). Got \
                 leafA.x = {ax}, leafB.x = {bx}, leafC.x = {cx}.",
                ax = leaf_a.origin.x,
                bx = leaf_b.origin.x,
                cx = leaf_c.origin.x,
            );

            // ── OBSERVABLE 1 (LOAD-BEARING) — OUTER composition.
            //    leafB.origin.x == leafA.origin.x + leafA.width + GAP_OUTER.
            //    The inner Row's first child is offset by the outer
            //    sibling's resolved width plus the outer gap. Reads
            //    leafA.width from the actual rect, so it is immune to the
            //    host's font-dependent button width.
            let expected_leaf_b_x = leaf_a.origin.x + leaf_a.size.width + GAP_OUTER;
            assert!(
                (leaf_b.origin.x - expected_leaf_b_x).abs() <= EPS,
                "P4.13 cov nested-row-x — OUTER composition WRONG.\n\
                 \n\
                   leafB.origin.x (measured) : {bx} px\n\
                   expected                  : {exp} px  \
                     (= leafA.origin.x {ax} + leafA.width {aw} + GAP_OUTER {GAP_OUTER})\n\
                   leafA rect                : {leaf_a:?}\n\
                   leafB rect                : {leaf_b:?}\n\
                   viewport                  : {VIEWPORT:?}\n\
                 \n\
                 The inner Row's first leaf must be offset rightward by the OUTER \
                 sibling's resolved width PLUS the OUTER gap. A measured x near 0 \
                 means the outer offset was dropped (the inner Row's children \
                 restarted at the root origin); any other miss means the outer \
                 allocation did not compose into the inner Row's child placement. \
                 Seam: runtime.rs child_origin translate-by-local-origin recursion \
                 (~:7830) applied per nesting level.",
                bx = leaf_b.origin.x,
                exp = expected_leaf_b_x,
                ax = leaf_a.origin.x,
                aw = leaf_a.size.width,
            );

            // ── OBSERVABLE 2 (LOAD-BEARING) — INNER composition.
            //    leafC.origin.x == leafB.origin.x + leafB.width + GAP_INNER.
            //    The inner Row's own local x-offset (its gap) composes ON
            //    TOP of the outer allocation — leafC sits one inner-leaf
            //    width + one INNER gap past leafB. Uses GAP_INNER (7),
            //    distinct from GAP_OUTER (12), so this cannot be satisfied
            //    by the wrong gap.
            let expected_leaf_c_x = leaf_b.origin.x + leaf_b.size.width + GAP_INNER;
            assert!(
                (leaf_c.origin.x - expected_leaf_c_x).abs() <= EPS,
                "P4.13 cov nested-row-x — INNER composition WRONG.\n\
                 \n\
                   leafC.origin.x (measured) : {cx} px\n\
                   expected                  : {exp} px  \
                     (= leafB.origin.x {bx} + leafB.width {bw} + GAP_INNER {GAP_INNER})\n\
                   leafB rect                : {leaf_b:?}\n\
                   leafC rect                : {leaf_c:?}\n\
                   viewport                  : {VIEWPORT:?}\n\
                 \n\
                 The inner Row's local gap must be applied IN ADDITION to the outer \
                 offset (the offsets compose). A measured stride of ~0 means the \
                 inner gap was dropped; the OUTER gap value ({GAP_OUTER}) instead of \
                 {GAP_INNER} means the wrong gap leaked; any other miss means the \
                 inner Row's local x-offset did not compose onto the outer \
                 allocation.",
                cx = leaf_c.origin.x,
                exp = expected_leaf_c_x,
                bx = leaf_b.origin.x,
                bw = leaf_b.size.width,
            );
        });
    });
}
