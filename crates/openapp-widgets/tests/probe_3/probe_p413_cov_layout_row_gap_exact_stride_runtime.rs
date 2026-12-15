//! **P4.13 coverage probe — Row `gap` separates child rects by EXACTLY
//! the gap amount through the PRODUCTION Runtime path (positive-path /
//! correctness; expected GREEN if the feature works).**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/row.rs` (`Row::__lay_out_children`) ->
//! `crates/openapp-widgets/src/flex_helper.rs`
//! (`lay_out_flex_with_rects_runtime`, ~:563), driven through the
//! production `Runtime::layout(viewport)` entry point
//! (`crates/openapp-widget/src/runtime.rs` ~:5357) with the production
//! tight root viewport. Per-child geometry is read back via the CORRECT
//! accessor `Runtime::bounds_for_test_support()` (runtime.rs ~:6350) —
//! the real `WidgetBounds` sidecar keyed by canonical arena ids, NOT the
//! corrupted `bounds_snapshot_for_test()` which enumerates synthetic keys
//! and misses real flex-child bounds (DEFECT E).
//!
//! # What this probe asserts (meaningful, band-aid-immune correctness)
//!
//! Lay out a `Row` of N intrinsic leaves (`button("...")` — a real
//! production widget; each non-spacer flex leaf gets a TIGHT
//! `min == max == intrinsic` constraint with `flex_grow = 0.0`
//! (`flex_helper.rs::constrain_child_for_flex`), so under a WIDE viewport
//! it neither grows nor shrinks and resolves to its intrinsic width) with
//! a configured `.gap(GAP)`. For every adjacent pair read from the
//! runtime bounds sidecar:
//!
//!   1. PER-PAIR STRIDE (LOAD-BEARING) — `next.origin.x -
//!      (prev.origin.x + prev.size.width)` is within EPS of the
//!      configured `GAP`. The inter-child main-axis spacing is EXACTLY
//!      the gap, not zero, not double, not the cross-axis value. It reads
//!      `prev.size.width` from the ACTUAL resolved rect, so it pins the
//!      SPACING and is immune to the host's font-dependent button width:
//!      whatever each button measures, the GAP between adjacent rects
//!      must equal the configured gap.
//!   2. FIRST-CHILD ORIGIN — `child[0].origin.x` within EPS of 0 (the row
//!      starts flush at the container's content-box origin; no phantom
//!      leading gap / inset).
//!   3. STRICT LEFT-TO-RIGHT — `next.origin.x > prev.origin.x` (children
//!      advance rightward; together with (1) this rules out a zero-gap
//!      stack or a reversed order).
//!
//! All three observables are measured Rect geometry pulled from the
//! runtime's real bounds sidecar after a full production `layout` walk —
//! NOT a return value, a trace, or a source grep.
//!
//! # EXPECTED vs would-be-RED
//!
//! - EXPECTED (correct behavior): for each adjacent pair the measured gap
//!   equals `GAP` exactly. This probe is GREEN when Row gap works.
//! - If a pair stride collapses to `0` (gap dropped), doubles, or the
//!   cross-axis gap leaks onto the main axis, this probe FAILS RED — a
//!   NEW bug beyond the known set. The RED would be honest and is NOT to
//!   be weakened or ignored.
//!
//! # Distinctness (DEDUP)
//!
//! - `openapp-layout/tests/taffy_bridge.rs::
//!   flex_row_three_children_yields_increasing_x_offsets` asserts a
//!   0/60/120 stride but at the `ctx.flex().compute_with_child_rects`
//!   bridge level (no Runtime, no arena, no bounds sidecar).
//! - `openapp-widgets/tests/column_row_layout.rs` asserts gap stride at
//!   the `lay_out_row`/`lay_out_column` __test-support helper level via
//!   `.child_rects()` (Column main-axis + Row cross-axis only) — again
//!   not the production Runtime rects-out path.
//! - `seam_p3_5_5_*` asserts apply right-of-cancel but NOT the exact gap.
//! - `seam_row_with_spacer_stays_within_parent_bounds.rs` drives Row
//!   through the production Runtime but asserts within-parent containment,
//!   NOT the exact inter-child gap.
//!
//! This probe is the FIRST to pin the exact Row main-axis gap stride
//! through `Runtime::layout` + `bounds_for_test_support` — the production
//! `__lay_out_children` -> `lay_out_flex_with_rects_runtime` rects-out
//! path. Mirrors the production-Runtime harness of probe T4
//! (`probe_p413_text_flex_rect_heights.rs`) and the row+spacer guard.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×layout; kind=correctness; mechanism=Row-of-N-intrinsic-
//! leaves-under-a-wide-viewport-must-place-each-child-at-a-main-axis-
//! gap-of-EXACTLY-the-configured-value-through-the-production-Runtime-
//! rects-out-path; P4.13 positive-path GREEN coverage probe`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{button, row};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// Configured Row gap between adjacent children (logical px). The
/// load-bearing quantity this probe pins: the inter-child main-axis
/// spacing MUST equal this exactly. A non-round value would still work;
/// 10 is chosen to read clearly in failure output and to be unmistakably
/// distinct from a dropped (0) or doubled (20) gap.
const GAP: f32 = 10.0;

/// Distinct button labels so each leaf is identifiable in failure output
/// and so adjacent widths differ (a uniform width could mask a stride
/// computed off the WRONG sibling). Three labels yield two adjacent
/// pairs.
const LABELS: &[&str] = &["Alpha", "Bravo Two", "Charlie Three Four"];

/// Wide viewport — far wider than any plausible total laid-out row width
/// (three short button labels + two 10 px gaps is well under 800 px on a
/// normal host) so Taffy has slack to spare and applies ZERO shrink
/// pressure. The gap stride is therefore the pure gap, not a shrink
/// artifact. Height is generous; the cross axis is irrelevant to the
/// main-axis stride under test.
const VIEWPORT: Size = Size {
    width: 1000.0,
    height: 200.0,
};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy
/// rounds to whole pixels by default, and successive rounded boundaries
/// can drift sub-pixel; a 1.0 px window absorbs that without ever
/// admitting a real gap regression (a dropped gap collapses the measured
/// spacing to ~0 — a 10 px miss; a doubled gap jumps it to ~20).
const EPS: f32 = 1.0;

/// Mint a per-test `Runtime` with a no-op repaint callback (seeded for
/// isolation under the shared singleton scope). Mirrors probe T4's
/// `make_runtime`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children, declaration
/// order). Used to locate the Button leaves in declaration order.
fn collect_descendants_preorder(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        collect_descendants_preorder(arena, child_id, out);
    }
}

/// Find every Button widget id in declaration order (the row's N leaves).
/// Mirrors `seam_row_with_spacer_stays_within_parent_bounds.rs::
/// find_button_ids_in_order`.
fn find_button_ids_in_order(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == "Button")
                .unwrap_or(false)
        })
        .collect()
}

/// Read a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support`, runtime.rs ~:6350 — NOT the corrupted
/// `bounds_snapshot_for_test`, DEFECT E). A missing entry is a
/// precondition failure (the rects-out path failed to reach the leaf),
/// surfaced with a clear diagnostic.
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov row-gap — Row leaf `{label}` (id {id_raw}) has NO entry \
                 in the WidgetBounds sidecar after Runtime::layout({VIEWPORT:?}). \
                 The Row flex rects-out path did not reach this widget — see \
                 flex_helper.rs::lay_out_flex_with_rects_runtime + \
                 row.rs::Row::__lay_out_children.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=layout × layout; kind=correctness; mechanism=Row-of-N-intrinsic-leaves-under-a-wide-viewport-must-place-each-child-at-a-main-axis-gap-of-EXACTLY-the-configured-value-through-the-production-Runtime-rects-out-path
#[test]
fn row_gap_separates_children_by_exactly_gap_through_production_runtime() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build a Row of N intrinsic Button leaves with a
            //    configured gap. Buttons are non-spacer flex leaves, so
            //    each gets a TIGHT min==max==intrinsic constraint
            //    (flex_grow=0.0) — under the wide viewport they neither
            //    grow nor shrink and resolve to their intrinsic width.
            let mut r = row().gap(GAP);
            let mut runtime = make_runtime(0x0413_C0DE);
            for label in LABELS {
                r = runtime.scope_run(|| r.child(button(*label)));
            }

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(r));
            runtime.set_root(root_id);
            // Production layout walk: tight root viewport ->
            // Row::__lay_out_children -> lay_out_flex_with_rects_runtime
            // -> bounds sidecar.
            runtime.layout(VIEWPORT);

            // ── Enumerate the N Button leaves in declaration order and
            //    pull each resolved rect from the real bounds sidecar.
            let leaf_ids = find_button_ids_in_order(&runtime.arena(), root_id);
            assert_eq!(
                leaf_ids.len(),
                LABELS.len(),
                "P4.13 cov row-gap — Row must enumerate {expected} Button leaves \
                 under Runtime::layout({VIEWPORT:?}); found {found}.",
                expected = LABELS.len(),
                found = leaf_ids.len(),
            );

            let rects: Vec<Rect> = leaf_ids
                .iter()
                .enumerate()
                .map(|(i, id)| bounds_of(&runtime, *id, LABELS[i]))
                .collect();

            // Width sanity: with a non-degenerate host font, each button
            // has a positive intrinsic width. If widths collapse to ~0
            // the gap stride is uninformative (every origin equals the
            // last), so guard the precondition with a clear message —
            // this is a host-capability precondition, NOT the observable.
            for (i, rect) in rects.iter().enumerate() {
                assert!(
                    rect.size.width > EPS,
                    "P4.13 cov row-gap PRECONDITION — Button leaf [{i}] {label:?} \
                     resolved to a ~zero width ({w}); the host font collection \
                     likely yields zero-advance glyphs, so the gap-stride observable \
                     cannot be witnessed. rect = {rect:?}",
                    label = LABELS[i],
                    w = rect.size.width,
                );
            }

            // ── OBSERVABLE 2 — first child starts flush at the
            //    container's content-box origin (no phantom leading gap /
            //    inset).
            assert!(
                rects[0].origin.x.abs() <= EPS,
                "P4.13 cov row-gap — first child origin.x must be ~0 (row flush at \
                 content-box origin), got {got}. rect[0] = {rect:?}",
                got = rects[0].origin.x,
                rect = rects[0],
            );

            // ── OBSERVABLE 1 (LOAD-BEARING) + OBSERVABLE 3 — every
            //    adjacent pair is separated on the main axis by EXACTLY
            //    the configured gap, and children advance strictly
            //    rightward. The measured gap reads prev.size.width from
            //    the actual resolved rect, so it pins the SPACING
            //    regardless of the host-dependent button width.
            for i in 0..rects.len() - 1 {
                let prev = rects[i];
                let next = rects[i + 1];

                // OBSERVABLE 3 — strictly left-to-right.
                assert!(
                    next.origin.x > prev.origin.x,
                    "P4.13 cov row-gap — Row children must advance rightward: leaf \
                     [{j}] {next_label:?} origin.x ({nx}) is not strictly greater \
                     than leaf [{i}] {prev_label:?} origin.x ({px}). \
                     prev = {prev:?}, next = {next:?}",
                    j = i + 1,
                    next_label = LABELS[i + 1],
                    prev_label = LABELS[i],
                    nx = next.origin.x,
                    px = prev.origin.x,
                );

                // OBSERVABLE 1 — exact gap.
                let measured_gap = next.origin.x - (prev.origin.x + prev.size.width);
                assert!(
                    (measured_gap - GAP).abs() <= EPS,
                    "P4.13 cov row-gap — Row gap stride WRONG between leaf [{i}] \
                     {prev_label:?} and leaf [{j}] {next_label:?}.\n\
                     \n\
                       configured gap   : {GAP} px\n\
                       measured gap     : {measured_gap} px  \
                       (= next.origin.x - (prev.origin.x + prev.size.width))\n\
                       leaf[{i}] rect    : {prev:?}\n\
                       leaf[{j}] rect    : {next:?}\n\
                       viewport         : {VIEWPORT:?}\n\
                     \n\
                     The production Row rects-out path \
                     (row.rs::Row::__lay_out_children -> \
                     flex_helper.rs::lay_out_flex_with_rects_runtime) must place \
                     adjacent children EXACTLY `gap` apart on the main axis. A \
                     measured gap of ~0 means the gap was dropped; a doubled value \
                     means it was applied twice; any other value means the \
                     cross-axis gap leaked or the stride is wrong.",
                    j = i + 1,
                    prev_label = LABELS[i],
                    next_label = LABELS[i + 1],
                );
            }
        });
    });
}
