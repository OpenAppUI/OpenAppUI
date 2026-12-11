//! **P4.13 coverage probe — Column `gap` is an ABSOLUTE separation
//! between adjacent siblings' main-axis (vertical) positions through the
//! PRODUCTION Runtime path (positive-path / correctness; expected GREEN
//! if the feature works).**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/column.rs` (`Column::__lay_out_children`)
//! -> `crates/openapp-widgets/src/flex_helper.rs`
//! (`lay_out_flex_with_rects_runtime`, ~:563) which threads
//! `FlexParams.gap` to Taffy `style.gap` (`openapp-layout/src/
//! layout_ctx.rs` ~:289-294), then reads Taffy's per-child location back
//! (layout_ctx.rs ~:610-626) and applies the runtime ABSOLUTE translate
//! (`crates/openapp-widget/src/runtime.rs` ~:7828-7832). Driven through
//! the production `Runtime::layout(viewport)` entry point (runtime.rs
//! ~:5357) with the production tight root viewport. Per-child geometry is
//! read back via the CORRECT accessor
//! `Runtime::bounds_for_test_support()` (runtime.rs ~:6350) — the real
//! `WidgetBounds` sidecar keyed by canonical arena ids, NOT the corrupted
//! `bounds_snapshot_for_test()` which enumerates synthetic keys and misses
//! real flex-child bounds (DEFECT E).
//!
//! # What this probe asserts (meaningful, band-aid-immune correctness)
//!
//! Lay out a `Column` of N intrinsic leaves (`button("...")` — a real
//! production widget; each non-spacer flex leaf gets a TIGHT
//! `min == max == intrinsic` constraint with `flex_grow = 0.0`
//! (`flex_helper.rs::constrain_child_for_flex`), so under a GENEROUS
//! viewport — tall enough that the summed child height + gaps fits with
//! slack to spare — it neither grows nor shrinks (no DEFECT-A crush) and
//! resolves to its intrinsic height) with a configured `.gap(GAP)`. The
//! absolute main-axis positions are read from the runtime bounds sidecar:
//!
//!   1. PER-PAIR ABSOLUTE SEPARATION (LOAD-BEARING) — for every adjacent
//!      pair `next.origin.y == prev.origin.y + prev.size.height + GAP`
//!      within EPS. The gap is EXACTLY inserted between siblings'
//!      ABSOLUTE main-axis positions: not zero, not double, not the
//!      cross-axis value. It reads `prev.origin.y` and `prev.size.height`
//!      from the ACTUAL resolved rects (absolute coordinates from the
//!      runtime translate), so it pins the absolute placement and is
//!      immune to the host's font-dependent button height: whatever each
//!      button measures, the next child's absolute top must equal the
//!      previous child's absolute bottom plus the configured gap.
//!   2. FIRST-CHILD ORIGIN — `child[0].origin.y` within EPS of 0 (the
//!      column starts flush at the container's content-box origin; no
//!      phantom leading gap / inset).
//!   3. STRICT TOP-TO-BOTTOM — `next.origin.y > prev.origin.y` (children
//!      advance downward; together with (1) this rules out a zero-gap
//!      stack or a reversed order).
//!
//! All three observables are measured Rect geometry pulled from the
//! runtime's real bounds sidecar after a full production `layout` walk —
//! NOT a return value, a trace, or a source grep.
//!
//! # EXPECTED vs would-be-RED
//!
//! - EXPECTED (correct behavior): for each adjacent pair the next child's
//!   absolute top equals the previous child's absolute bottom plus `GAP`
//!   exactly. This probe is GREEN when Column gap works at a generous
//!   viewport.
//! - If a pair separation collapses to `0` (gap dropped), doubles, drops
//!   the child height (heights crush — though at a generous viewport
//!   there is no shrink pressure so a crush here would be a NEW bug), or
//!   the cross-axis gap leaks onto the main axis, this probe FAILS RED —
//!   a NEW bug beyond the known set. The RED would be honest and is NOT
//!   to be weakened or ignored.
//!
//! # Distinctness (DEDUP)
//!
//! - `openapp-widgets/tests/column_row_layout.rs::
//!   column_lays_out_children_with_gap_and_alignment_start` asserts the
//!   Column gap stack (`child[i+1].origin.y == child[i].origin.y +
//!   child[i].size.height + gap`) BUT at the
//!   `Column::compute_with_child_rects_for_test` __test-support helper
//!   level via `lay_out_column` (`.child_rects()`) — LOCAL content-box
//!   rects from a stand-alone `LayoutCtx`, NOT the production
//!   `Runtime::layout` + arena + `bounds_for_test_support` ABSOLUTE
//!   bounds path with the runtime translate applied.
//! - `probe_p413_cov_layout_row_gap_exact_stride_runtime.rs` pins the
//!   exact gap through the production Runtime but on the ROW main axis
//!   (horizontal `origin.x` stride). This probe is the COLUMN (vertical
//!   `origin.y`) analogue.
//! - `probe_p413_text_flex_rect_heights.rs` (probe T4) drives a Column
//!   through the production Runtime + `bounds_for_test_support` but
//!   asserts only main-axis NON-overlap (`>=`) under a TIGHT crush
//!   viewport (RED) — it NEVER asserts the EXACT gap value, and never at
//!   a generous (no-crush) viewport.
//!
//! This probe is the FIRST to pin the exact Column main-axis ABSOLUTE
//! gap separation through `Runtime::layout` + `bounds_for_test_support`
//! at a generous viewport — the production `__lay_out_children` ->
//! `lay_out_flex_with_rects_runtime` rects-out path with the absolute
//! runtime translate applied. Mirrors the production-Runtime harness of
//! probe T4 and the Row-gap stride probe.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×layout; kind=correctness; mechanism=Column-of-N-intrinsic-
//! leaves-under-a-generous-viewport-must-place-each-child-at-an-absolute-
//! main-axis-top-of-EXACTLY-prev.bottom+gap-through-the-production-Runtime-
//! rects-out-path; P4.13 positive-path GREEN coverage probe`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{button, column};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Configured Column gap between adjacent children (logical px). The
/// load-bearing quantity this probe pins: the inter-child absolute
/// main-axis (vertical) separation MUST equal this exactly. 12 reads
/// clearly in failure output and is unmistakably distinct from a dropped
/// (0) or doubled (24) gap.
const GAP: f32 = 12.0;

/// Distinct button labels so each leaf is identifiable in failure output.
/// Three labels yield two adjacent pairs (two independent gap witnesses).
const LABELS: &[&str] = &["Alpha", "Bravo Two", "Charlie Three Four"];

/// Generous viewport — far TALLER than any plausible total laid-out
/// column height (three short buttons + two 12 px gaps is well under
/// 200 px on a normal host) so Taffy has vertical slack to spare and
/// applies ZERO shrink pressure (no DEFECT-A crush). The main-axis
/// separation is therefore the pure gap, not a shrink artifact. Width is
/// generous; the cross axis is irrelevant to the main-axis separation
/// under test.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 1000.0,
};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy
/// rounds to whole pixels by default, and successive rounded boundaries
/// can drift sub-pixel; a 1.0 px window absorbs that without ever
/// admitting a real gap regression (a dropped gap collapses the measured
/// separation to ~0 — a 12 px miss; a doubled gap jumps it to ~24).
const EPS: f32 = 1.0;

/// Mint a per-test `Runtime`. Mirrors the Row-gap probe's `make_runtime`.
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

/// Find every Button widget id in declaration order (the column's N
/// leaves). Mirrors the Row-gap probe's `find_button_ids_in_order`.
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
                "P4.13 cov column-gap — Column leaf `{label}` (id {id_raw}) has NO \
                 entry in the WidgetBounds sidecar after Runtime::layout({VIEWPORT:?}). \
                 The Column flex rects-out path did not reach this widget — see \
                 flex_helper.rs::lay_out_flex_with_rects_runtime + \
                 column.rs::Column::__lay_out_children.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=layout × layout; kind=correctness; mechanism=Column-of-N-intrinsic-leaves-under-a-generous-viewport-must-place-each-child-at-an-absolute-main-axis-top-of-EXACTLY-prev.bottom+gap-through-the-production-Runtime-rects-out-path
#[test]
fn column_gap_separates_children_by_exactly_gap_through_production_runtime() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build a Column of N intrinsic Button leaves with a
            //    configured gap. Buttons are non-spacer flex leaves, so
            //    each gets a TIGHT min==max==intrinsic constraint
            //    (flex_grow=0.0) — under the generous viewport they
            //    neither grow nor shrink and resolve to their intrinsic
            //    height.
            let mut col = column().gap(GAP);
            let mut runtime = make_runtime(0x0413_C01D);
            for label in LABELS {
                col = runtime.scope_run(|| col.child(button(*label)));
            }

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(col));
            runtime.set_root(root_id);
            // Production layout walk: tight root viewport ->
            // Column::__lay_out_children -> lay_out_flex_with_rects_runtime
            // -> runtime absolute translate -> bounds sidecar.
            runtime.layout(VIEWPORT);

            // ── Enumerate the N Button leaves in declaration order and
            //    pull each resolved (ABSOLUTE) rect from the real bounds
            //    sidecar.
            let leaf_ids = find_button_ids_in_order(&runtime.arena(), root_id);
            assert_eq!(
                leaf_ids.len(),
                LABELS.len(),
                "P4.13 cov column-gap — Column must enumerate {expected} Button \
                 leaves under Runtime::layout({VIEWPORT:?}); found {found}.",
                expected = LABELS.len(),
                found = leaf_ids.len(),
            );

            let rects: Vec<Rect> = leaf_ids
                .iter()
                .enumerate()
                .map(|(i, id)| bounds_of(&runtime, *id, LABELS[i]))
                .collect();

            // Height sanity: with a non-degenerate host font, each button
            // has a positive intrinsic height. If heights collapse to ~0
            // the separation observable is uninformative (every absolute
            // top would differ only by the gap), so guard the
            // precondition with a clear message — this is a
            // host-capability precondition, NOT the observable.
            for (i, rect) in rects.iter().enumerate() {
                assert!(
                    rect.size.height > EPS,
                    "P4.13 cov column-gap PRECONDITION — Button leaf [{i}] {label:?} \
                     resolved to a ~zero height ({h}); the host font collection \
                     likely yields zero-height glyphs, so the gap-separation \
                     observable cannot be witnessed. rect = {rect:?}",
                    label = LABELS[i],
                    h = rect.size.height,
                );
            }

            // ── OBSERVABLE 2 — first child starts flush at the
            //    container's content-box origin (no phantom leading gap /
            //    inset). This is an ABSOLUTE coordinate from the runtime
            //    translate.
            assert!(
                rects[0].origin.y.abs() <= EPS,
                "P4.13 cov column-gap — first child origin.y must be ~0 (column flush \
                 at content-box origin), got {got}. rect[0] = {rect:?}",
                got = rects[0].origin.y,
                rect = rects[0],
            );

            // ── OBSERVABLE 1 (LOAD-BEARING) + OBSERVABLE 3 — every
            //    adjacent pair's ABSOLUTE main-axis tops are separated by
            //    EXACTLY (prev child height + the configured gap), and
            //    children advance strictly downward. The check reads
            //    prev.origin.y + prev.size.height from the actual resolved
            //    ABSOLUTE rect, so it pins the SEPARATION regardless of
            //    the host-dependent button height.
            for i in 0..rects.len() - 1 {
                let prev = rects[i];
                let next = rects[i + 1];

                // OBSERVABLE 3 — strictly top-to-bottom.
                assert!(
                    next.origin.y > prev.origin.y,
                    "P4.13 cov column-gap — Column children must advance downward: \
                     leaf [{j}] {next_label:?} origin.y ({ny}) is not strictly \
                     greater than leaf [{i}] {prev_label:?} origin.y ({py}). \
                     prev = {prev:?}, next = {next:?}",
                    j = i + 1,
                    next_label = LABELS[i + 1],
                    prev_label = LABELS[i],
                    ny = next.origin.y,
                    py = prev.origin.y,
                );

                // OBSERVABLE 1 — exact ABSOLUTE separation:
                // next.origin.y == prev.origin.y + prev.size.height + GAP.
                let expected_next_top = prev.origin.y + prev.size.height + GAP;
                let separation = next.origin.y - (prev.origin.y + prev.size.height);
                assert!(
                    (next.origin.y - expected_next_top).abs() <= EPS,
                    "P4.13 cov column-gap — Column ABSOLUTE separation WRONG between \
                     leaf [{i}] {prev_label:?} and leaf [{j}] {next_label:?}.\n\
                     \n\
                       configured gap     : {GAP} px\n\
                       measured separation: {separation} px  \
                       (= next.origin.y - (prev.origin.y + prev.size.height))\n\
                       next.origin.y      : {ny} px\n\
                       expected next top  : {expected_next_top} px  \
                       (= prev.origin.y + prev.size.height + gap)\n\
                       leaf[{i}] rect      : {prev:?}\n\
                       leaf[{j}] rect      : {next:?}\n\
                       viewport (generous): {VIEWPORT:?}\n\
                     \n\
                     The production Column rects-out path \
                     (column.rs::Column::__lay_out_children -> \
                     flex_helper.rs::lay_out_flex_with_rects_runtime) + the runtime \
                     ABSOLUTE translate must place each adjacent child's absolute top \
                     EXACTLY `prev.bottom + gap`. A measured separation of ~0 means \
                     the gap was dropped; a doubled value means it was applied twice; \
                     any other value means the cross-axis gap leaked, a leaf height \
                     was crushed (no shrink pressure at this generous viewport — a \
                     crush here would be a NEW bug), or the absolute translate is \
                     wrong.",
                    j = i + 1,
                    prev_label = LABELS[i],
                    next_label = LABELS[i + 1],
                    ny = next.origin.y,
                );
            }
        });
    });
}
