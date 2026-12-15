//! **P4.13 coverage probe — a production `Row`'s DECLARATION ORDER maps
//! to SPATIAL ORDER: child[i].origin.x is strictly increasing across the
//! row's `children()` declaration walk AND each child sits at or beyond
//! its predecessor's right edge (monotone left-to-right, no main-axis
//! reordering / stacking). Positive-path / correctness — expected GREEN
//! if the feature works.**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/row.rs`:
//!   - `Row::register_children` (~:282) drains the inline child buffer in
//!     DECLARATION order into `child_ids`.
//!   - `Row::children` (~:271) re-emits `child_ids` in that same
//!     declaration order — the canonical arena traversal order.
//!   - `Row::__lay_out_children` (~:295) -> `flex_helper`'s rects-out walk,
//!     driven through the production `Runtime::layout(viewport)` entry
//!     point (`crates/openapp-widget/src/runtime.rs` ~:5357) with the
//!     production tight root viewport. Per-child geometry is read back via
//!     the CORRECT accessor `Runtime::bounds_for_test_support()`
//!     (runtime.rs ~:6350) — the real `WidgetBounds` sidecar keyed by
//!     canonical arena ids, NOT the corrupted `bounds_snapshot_for_test()`
//!     which enumerates synthetic keys and misses real flex-child bounds
//!     (DEFECT E).
//!
//! # What this probe asserts (meaningful, band-aid-immune correctness)
//!
//! Lay out a `Row` of THREE distinctly-labeled `Text` children with NO
//! gap configured (default). The row's direct `children()` are walked in
//! DECLARATION order (the literal order they were `.child(...)`-ed) and
//! each resolved rect is pulled from the runtime bounds sidecar. Then:
//!
//!   1. STRICT MONOTONE ORIGIN (LOAD-BEARING) — for every adjacent pair
//!      `next.origin.x > prev.origin.x`. Declaration index `i` therefore
//!      maps to left-to-right rank `i`: the i-th declared child is the
//!      i-th from the left. This FAILS if children stack at a shared
//!      origin (DEFECT-D-style total overlap) or if the declaration order
//!      is reversed / permuted by the flex placement walk.
//!   2. NO MAIN-AXIS OVERLAP / NO REORDER — `next.origin.x >=
//!      prev.origin.x + prev.size.width - EPS`: each child sits at or
//!      beyond its predecessor's RIGHT EDGE. With no gap configured the
//!      ideal is flush (`next.origin.x == prev right edge`); the `>=`
//!      tolerance band rules out the two failure modes that (1) alone
//!      would miss — children that advance rightward but still OVERLAP
//!      their predecessor's ink box (origin increases yet sits inside the
//!      prior rect).
//!   3. FIRST-CHILD ORIGIN — `child[0].origin.x` within EPS of 0 (the row
//!      starts flush at the container's content-box origin; no phantom
//!      leading inset).
//!
//! Assertions (1)+(2) together are the precise statement "declaration
//! order == spatial order, monotone, non-overlapping" — derived from the
//! canonical `Widget::children` declaration walk (NOT a type-filtered
//! subset) read against the production-layout bounds sidecar.
//!
//! # EXPECTED vs would-be-RED
//!
//! - EXPECTED (correct behavior): origin.x[0] < origin.x[1] < origin.x[2],
//!   each child to the right of its predecessor's right edge. GREEN when
//!   Row placement preserves declaration order.
//! - If origins stack (all ~equal), reverse, or a child overlaps its
//!   predecessor's right edge, this probe FAILS RED — a NEW bug beyond the
//!   known set. The RED would be honest and is NOT to be weakened or
//!   ignored.
//!
//! # Distinctness (DEDUP)
//!
//! - `openapp-widget/tests/children_traversal.rs` proves `children()`
//!   returns ids in declaration order, but only for a STUB container —
//!   NO bounds, NO spatial order, no Runtime layout. It pins the id-list
//!   order; it does NOT connect declaration order to resolved geometry.
//! - `probe_p413_layout_spacer_within_parent.rs` (L5) reads each Button's
//!   bounds but asserts only within-parent containment + intrinsic width,
//!   NOT monotone origin ordering across declaration order.
//! - `probe_p413_cov_layout_row_gap_exact_stride_runtime.rs` asserts a
//!   strict left-to-right stride, but (a) for `Button` children collected
//!   via a TYPE FILTER (`type_name() == "Button"`), not the raw
//!   `children()` declaration walk, and (b) with a configured `.gap(GAP)`
//!   — it pins the GAP value. This probe instead drives `Text` children,
//!   walks the canonical `children()` declaration order directly (no type
//!   filter), and uses NO gap so the observable is purely
//!   declaration-index == spatial-rank + non-overlap, independent of any
//!   gap amount.
//!
//! This probe is the FIRST to assert declaration-order == spatial-order
//! for a production `Row` of `Text` children, read from the
//! `Runtime::layout` + `bounds_for_test_support` path via the canonical
//! `Widget::children` declaration walk.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×layout; kind=correctness; mechanism=production-Row-of-3-
//! Text-children-walked-in-children-declaration-order-must-place-each-
//! child-at-a-strictly-increasing-origin.x-at-or-beyond-the-predecessor-
//! right-edge-through-Runtime::layout+bounds_for_test_support; P4.13
//! positive-path GREEN coverage probe`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{row, text};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Three distinctly-labeled Text children, of DIFFERENT lengths, in a
/// fixed declaration order. Distinct labels make each child identifiable
/// in failure output; differing lengths mean a stride/origin computed off
/// the WRONG sibling cannot vacuously satisfy the monotone assertion.
const LABELS: &[&str] = &["Alpha", "Bravo Two", "Charlie Three Four"];

/// Wide viewport — far wider than the three short Text labels laid flush
/// (well under 800 px on a normal host) so Taffy has slack to spare and
/// applies ZERO shrink pressure. Each child resolves to its intrinsic
/// width; the placement is the pure declaration-order placement, not a
/// shrink artifact. The cross axis is irrelevant to the main-axis order.
const VIEWPORT: Size = Size {
    width: 1000.0,
    height: 200.0,
};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy
/// rounds to whole pixels by default; successive rounded boundaries can
/// drift sub-pixel. A 1.0 px window absorbs that without admitting a real
/// regression: stacking collapses the per-pair origin delta to ~0 and an
/// overlap pushes `next.origin.x` a full glyph-width INSIDE the prior
/// rect — both far exceed 1 px against the tens-of-px intrinsic widths.
const EPS: f32 = 1.0;

/// Mint a per-test `Runtime` with a no-op repaint callback (seeded for
/// isolation under the shared singleton scope).
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Read a widget's resolved rect from the CORRECT accessor
/// (`bounds_for_test_support`, runtime.rs ~:6350 — NOT the corrupted
/// `bounds_snapshot_for_test`, DEFECT E). A missing entry is a
/// precondition failure (the rects-out path failed to reach the leaf),
/// surfaced with a clear diagnostic so a RED here is a genuine
/// missing-bounds defect rather than a silent skip.
fn bounds_of(runtime: &Runtime, arena: &WidgetArena, id: WidgetId, decl_index: usize) -> Rect {
    let kind = arena
        .get(id)
        .map(|w| w.type_name())
        .unwrap_or("<unresolved>");
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov row-decl-order — Row child #{decl_index} (id {id_raw}, \
                 kind `{kind}`) has NO entry in the WidgetBounds sidecar after \
                 Runtime::layout({VIEWPORT:?}). The Row flex rects-out path did \
                 not reach this widget — see row.rs::Row::__lay_out_children + \
                 the flex_helper rects-out walk.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=layout × layout; kind=correctness; mechanism=production-Row-of-3-Text-children-walked-in-children-declaration-order-must-place-each-child-at-strictly-increasing-origin.x-at-or-beyond-predecessor-right-edge
#[test]
fn row_declaration_order_maps_to_spatial_order_through_production_runtime() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build a Row of THREE Text children in a fixed declaration
            //    order with NO gap configured (default). Text leaves
            //    register no children of their own, so the Row's direct
            //    `children()` ARE exactly these three Text ids in
            //    declaration order.
            let mut runtime = make_runtime(0x0413_D0DE);
            let r = runtime.scope_run(|| {
                row()
                    .child(text(LABELS[0]))
                    .child(text(LABELS[1]))
                    .child(text(LABELS[2]))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(r));
            runtime.set_root(root_id);
            // Production layout walk: tight root viewport ->
            // Row::__lay_out_children -> flex rects-out -> bounds sidecar.
            runtime.layout(VIEWPORT);

            // ── Walk the Row's DIRECT children in DECLARATION order via
            //    the canonical `Widget::children` accessor (NOT a type
            //    filter, NOT a recursive descent — these are the direct
            //    Text leaves). This is the literal declaration order the
            //    `.child(...)` calls produced.
            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root Row id resolves immediately after layout")
                .children(&mut child_ids);

            assert_eq!(
                child_ids.len(),
                LABELS.len(),
                "P4.13 cov row-decl-order — Row::children must report {expected} \
                 child ids in declaration order under Runtime::layout({VIEWPORT:?}); \
                 found {found}. (row.rs::Row::children re-emits child_ids in \
                 register_children declaration order.)",
                expected = LABELS.len(),
                found = child_ids.len(),
            );

            // Confirm every child is a Text widget (the declaration shape),
            // so the walk is exercising the Text-in-Row path and not some
            // injected synthetic node.
            for (i, id) in child_ids.iter().enumerate() {
                let kind = runtime
                    .arena()
                    .get(*id)
                    .map(|w| w.type_name())
                    .unwrap_or("<unresolved>");
                assert_eq!(
                    kind,
                    "Text",
                    "P4.13 cov row-decl-order — Row child #{i} expected to be a \
                     `Text` (declared `text({label:?})`), but resolved kind is \
                     `{kind}`. The declaration walk picked up an unexpected node.",
                    label = LABELS[i],
                );
            }

            // ── Pull each resolved rect from the real bounds sidecar in
            //    declaration order.
            let rects: Vec<Rect> = child_ids
                .iter()
                .enumerate()
                .map(|(i, id)| bounds_of(&runtime, &runtime.arena(), *id, i))
                .collect();

            // Width precondition: with a non-degenerate host font each Text
            // child has a positive intrinsic width. If widths collapse to
            // ~0 the non-overlap observable is uninformative (a zero-width
            // rect's right edge equals its origin), so guard it with a
            // clear message — a host-capability precondition, NOT the
            // observable under test.
            for (i, rect) in rects.iter().enumerate() {
                assert!(
                    rect.size.width > EPS,
                    "P4.13 cov row-decl-order PRECONDITION — Text child #{i} \
                     {label:?} resolved to a ~zero width ({w}); the host font \
                     collection likely yields zero-advance glyphs, so the \
                     declaration-order / non-overlap observable cannot be \
                     witnessed. rect = {rect:?}",
                    label = LABELS[i],
                    w = rect.size.width,
                );
            }

            // ── OBSERVABLE 3 — first child starts flush at the container's
            //    content-box origin (no phantom leading inset).
            assert!(
                rects[0].origin.x.abs() <= EPS,
                "P4.13 cov row-decl-order — first declared child origin.x must be \
                 ~0 (row flush at content-box origin), got {got}. rect[0] = {rect:?}",
                got = rects[0].origin.x,
                rect = rects[0],
            );

            // ── OBSERVABLE 1 (LOAD-BEARING) + OBSERVABLE 2 — for every
            //    adjacent declaration pair: strictly increasing origin.x
            //    (declaration index == left-to-right rank) AND the next
            //    child sits at or beyond the predecessor's right edge
            //    (no main-axis overlap / no reorder).
            for i in 0..rects.len() - 1 {
                let prev = rects[i];
                let next = rects[i + 1];
                let prev_right = prev.origin.x + prev.size.width;

                // OBSERVABLE 1 — strictly increasing origin.x: the i-th
                // declared child is the i-th from the left. Stacking (all
                // origins ~equal) or a reordered placement FAILS here.
                assert!(
                    next.origin.x > prev.origin.x + EPS,
                    "P4.13 cov row-decl-order — declaration index must map to \
                     left-to-right rank: child #{j} {next_label:?} origin.x ({nx}) \
                     is NOT strictly greater than child #{i} {prev_label:?} \
                     origin.x ({px}).\n\
                     \n\
                       child[{i}] {prev_label:?} rect : {prev:?}\n\
                       child[{j}] {next_label:?} rect : {next:?}\n\
                       viewport                       : {VIEWPORT:?}\n\
                     \n\
                     A ~equal origin means the declared children STACKED at a \
                     shared x (total-overlap / DEFECT-D shape); a smaller origin \
                     means the declaration order was reversed or permuted by the \
                     Row placement walk. The i-th declared child MUST be the i-th \
                     from the left.",
                    j = i + 1,
                    prev_label = LABELS[i],
                    next_label = LABELS[i + 1],
                    nx = next.origin.x,
                    px = prev.origin.x,
                );

                // OBSERVABLE 2 — no main-axis overlap: the next child's
                // origin sits at or beyond the predecessor's RIGHT EDGE.
                // With no gap the ideal is flush; the >= band rules out a
                // child that advances rightward yet still overlaps the
                // prior rect's ink box (origin up but inside prev).
                assert!(
                    next.origin.x >= prev_right - EPS,
                    "P4.13 cov row-decl-order — child #{j} {next_label:?} OVERLAPS \
                     its predecessor on the main axis: origin.x ({nx}) is LEFT of \
                     child #{i} {prev_label:?}'s right edge ({pr}).\n\
                     \n\
                       child[{i}] {prev_label:?} rect       : {prev:?}\n\
                       child[{i}] right edge               : {pr} px \
                       (= origin.x + width)\n\
                       child[{j}] {next_label:?} rect       : {next:?}\n\
                       overlap                             : {overlap} px\n\
                       viewport                            : {VIEWPORT:?}\n\
                     \n\
                     Declaration order maps to spatial order only if each child \
                     sits to the RIGHT of its predecessor's right edge (flush \
                     with no gap configured). A child whose origin falls inside \
                     the prior rect is a main-axis overlap — the Row placement \
                     walk failed to advance the cursor past the prior child.",
                    j = i + 1,
                    prev_label = LABELS[i],
                    next_label = LABELS[i + 1],
                    nx = next.origin.x,
                    pr = prev_right,
                    overlap = prev_right - next.origin.x,
                );
            }
        });
    });
}
