//! **P4.13 coverage probe — a production `Column` places its declared
//! children TOP-TO-BOTTOM in DECLARATION ORDER (positive-path /
//! correctness; expected GREEN if the feature works).**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/column.rs`
//! (`Column::children` → `self.child_ids` in DECLARATION order, ~:388;
//! `Column::register_children`, ~:402; `Column::__lay_out_children`)
//! → `crates/openapp-widgets/src/flex_helper.rs`
//! (`lay_out_flex_with_rects_runtime`, ~:563) which threads each child
//! through the Taffy flex column and reads the per-child location back
//! (`openapp-layout/src/layout_ctx.rs` ~:610-626), then the runtime
//! applies the ABSOLUTE translate (`crates/openapp-widget/src/runtime.rs`
//! ~:7828-7832). Driven through the production `Runtime::layout(viewport)`
//! entry point (runtime.rs ~:5357) with the production tight root
//! viewport. Per-child geometry is read back via the CORRECT accessor
//! `Runtime::bounds_for_test_support()` (runtime.rs ~:6350) — the real
//! `WidgetBounds` sidecar keyed by canonical arena ids, NOT the corrupted
//! `bounds_snapshot_for_test()` which enumerates synthetic keys and misses
//! real flex-child bounds (DEFECT E).
//!
//! # What this probe asserts (meaningful, band-aid-immune correctness)
//!
//! Lay out a `Column` of N `test_box` leaves with DISTINCT intrinsic
//! heights, each with a DISTINCT cross-axis width — under a GENEROUS
//! viewport (taller and wider than any plausible laid-out extent, so
//! Taffy has slack to spare and applies ZERO shrink pressure: every box
//! resolves to its EXACT pinned (w, h), no DEFECT-A crush). The Column's
//! direct children are enumerated in DECLARATION order straight from the
//! seam under test (`Column::children` → `child_ids`), and each resolved
//! ABSOLUTE rect is pulled from the runtime bounds sidecar:
//!
//!   1. STRICT TOP-TO-BOTTOM (LOAD-BEARING) — `origin.y` is STRICTLY
//!      INCREASING across declaration index: `y[0] < y[1] < y[2] < …`.
//!      Declaration index `i` ⇒ spatial rank `i` (no reorder).
//!   2. NO MAIN-AXIS OVERLAP — for every adjacent pair `next.origin.y >=
//!      prev.origin.y + prev.size.height` (within EPS): child `i+1` starts
//!      at or below the BOTTOM of child `i` (the specific known children
//!      do not stack/overlap on the main axis).
//!   3. DECLARATION ↔ RECT IDENTITY (anti-permutation, LOAD-BEARING) —
//!      because every box has a DISTINCT pinned height, the resolved rect
//!      height at declaration index `i` MUST equal that box's declared
//!      height `HEIGHTS[i]`. This pins that the rect read back at
//!      declaration slot `i` is in fact the box DECLARED at slot `i` — a
//!      reorder (or a scrambled id↔rect mapping) that nonetheless produced
//!      a monotone-`y` stack would still trip this because the heights
//!      would no longer line up with the declaration sequence.
//!   4. FIRST-CHILD ORIGIN — `child[0].origin.y` within EPS of 0 (the
//!      column starts flush at the container's content-box origin; no
//!      phantom leading inset).
//!
//! All observables are measured Rect geometry pulled from the runtime's
//! real bounds sidecar after a full production `layout` walk — NOT a
//! return value, a trace, or a source grep.
//!
//! # Why DISTINCT heights (band-aid-immunity)
//!
//! If every leaf were identical, ANY child order would yield the same
//! monotone-`y` stack — an order-blind layout would pass vacuously. With
//! distinct heights AND observable (3) pinning height[i] == HEIGHTS[i],
//! the ONLY arrangement that satisfies all four observables is the true
//! declaration order placed top-to-bottom. A permuted layout shifts at
//! least one height out of its declared slot (observable 3) and/or
//! reverses a `y` pair (observable 1).
//!
//! # EXPECTED vs would-be-RED
//!
//! - EXPECTED (correct behavior): declaration index == top-to-bottom
//!   rank; `y[0] < y[1] < y[2]`; height[i] == HEIGHTS[i]; no overlap.
//!   This probe is GREEN when Column declaration-order placement works at
//!   a generous viewport.
//! - If children are reordered, a `y` pair reverses, a leaf height is
//!   crushed (no shrink pressure at this generous viewport — a crush here
//!   would be a NEW bug), siblings overlap on the main axis (DEFECT-A
//!   amplifier / DEFECT-D total-overlap stub), or the id↔rect mapping is
//!   scrambled (DEFECT B/E flavor), this probe FAILS RED — a NEW or known
//!   defect surfaced through a positive-path correctness probe. The RED
//!   is honest and is NOT to be weakened or ignored.
//!
//! # Distinctness (DEDUP)
//!
//! - `probe_p413_cov_layout_column_gap_exact_separation_runtime.rs` pins
//!   the EXACT inter-child gap stride (`next.origin.y == prev.origin.y +
//!   prev.size.height + GAP`) on a Column of `button` leaves WITH a
//!   `.gap()`. This probe asserts a DIFFERENT observable: the
//!   DECLARATION-ORDER ↔ SPATIAL-RANK mapping (with distinct heights
//!   pinning identity) on a NO-GAP Column of `test_box` leaves. It does
//!   NOT assert any gap value; it asserts ORDERING + IDENTITY.
//! - `probe_p413_text_flex_rect_heights.rs` (probe T4) drives a Column of
//!   Text leaves under a TIGHT (over-tall) crush viewport and asserts
//!   height-preserved + main-axis non-overlap (RED defect carrier). It
//!   never asserts declaration-order ↔ spatial-rank, never uses distinct
//!   pinned heights to pin identity, and runs under a CRUSH (not generous)
//!   viewport.
//! - `column_row_layout.rs` asserts the gap stack at the
//!   `compute_with_child_rects_for_test` LOCAL helper level, NOT through
//!   `Runtime::layout` + `bounds_for_test_support` ABSOLUTE bounds, and
//!   focuses on gap/alignment rather than declaration-order identity.
//!
//! This probe is the FIRST GREEN positive-path probe to pin that a
//! working Column's DECLARATION INDEX equals its TOP-TO-BOTTOM SPATIAL
//! RANK (declaration order preserved, heights mapped to their declared
//! slots) through the production `Runtime::layout` +
//! `bounds_for_test_support` path.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×layout; kind=correctness; mechanism=Column-of-N-distinct-
//! height-test_box-leaves-under-a-generous-viewport-must-place-each-child-
//! at-a-strictly-increasing-non-overlapping-main-axis-top-in-declaration-
//! order-with-height[i]==declared-through-the-production-Runtime-rects-out-
//! path; P4.13 positive-path GREEN coverage probe`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::column;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// DISTINCT intrinsic heights (logical px), one per declared child, in
/// DECLARATION order. Distinct so a reorder permutes the resolved-rect
/// heights and trips observable (3); chosen well apart (20 / 35 / 50 / 65)
/// so any swap is unmistakable in failure output. Summed (170) + the
/// (zero) gaps fit the generous viewport with huge slack → no shrink.
const HEIGHTS: &[f32] = &[20.0, 35.0, 50.0, 65.0];

/// DISTINCT cross-axis widths (logical px), one per child. Not load-bearing
/// for the main-axis ordering observable, but distinct so the boxes are not
/// degenerate clones and the failure output unambiguously identifies each.
const WIDTHS: &[f32] = &[40.0, 60.0, 80.0, 100.0];

/// Generous viewport — far TALLER than the summed child height (170 px)
/// and WIDER than any child width, so Taffy has vertical slack to spare and
/// applies ZERO shrink pressure (no DEFECT-A crush). Each box therefore
/// resolves to its EXACT pinned (w, h); the main-axis stack is the pure
/// declaration-order placement, not a shrink artifact.
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 1200.0,
};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy
/// rounds to whole pixels by default; a 1.0 px window absorbs sub-pixel
/// boundary drift without ever admitting a real ordering/height regression
/// (the heights are >= 15 px apart; a reorder or crush moves a value by
/// far more than 1 px).
const EPS: f32 = 1.0;

/// Mint a per-test `Runtime`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Read a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support`, runtime.rs ~:6350 — NOT the corrupted
/// `bounds_snapshot_for_test`, DEFECT E). A missing entry is a
/// precondition failure (the rects-out path failed to reach the leaf),
/// surfaced with a clear diagnostic.
fn bounds_of(runtime: &Runtime, id: WidgetId, decl_index: usize) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov column-decl-order — Column declared child [{decl_index}] \
                 (id {id_raw}) has NO entry in the WidgetBounds sidecar after \
                 Runtime::layout({VIEWPORT:?}). The Column flex rects-out path did \
                 not reach this widget — see \
                 flex_helper.rs::lay_out_flex_with_rects_runtime + \
                 column.rs::Column::__lay_out_children.",
                id_raw = id.raw().get(),
            )
        })
}

/// Enumerate the Column's DIRECT children in DECLARATION order straight
/// from the seam under test (`Column::children` → `self.child_ids`,
/// column.rs ~:388). This is the canonical declaration-order id list the
/// runtime traversal itself consumes — index `i` here is the child
/// DECLARED at builder slot `i`.
fn column_children_in_declaration_order(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut ids);
    }
    ids
}

// SEAM-TEST-TAXONOMY: cell=layout × layout; kind=correctness; mechanism=Column-of-N-distinct-height-test_box-leaves-under-a-generous-viewport-must-place-each-child-at-a-strictly-increasing-non-overlapping-main-axis-top-in-declaration-order-with-height[i]==declared-through-the-production-Runtime-rects-out-path
#[test]
fn column_places_declared_children_top_to_bottom_in_declaration_order() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build a NO-GAP Column of N test_box leaves with DISTINCT
            //    intrinsic heights (and distinct widths) in declaration
            //    order. test_box reports its fixed size from `layout`
            //    (`c.constrain((w, h))`); under the generous viewport it
            //    neither grows nor shrinks and resolves to its exact
            //    pinned (w, h). No `.gap()` — this probe is about ORDER,
            //    orthogonal to the gap-stride probe.
            assert_eq!(
                HEIGHTS.len(),
                WIDTHS.len(),
                "P4.13 cov column-decl-order TEST-FIXTURE — HEIGHTS and WIDTHS \
                 must be the same length."
            );
            let mut col = column();
            let mut runtime = make_runtime(0x0413_C0DE);
            for i in 0..HEIGHTS.len() {
                col = runtime.scope_run(|| col.child(test_box(WIDTHS[i], HEIGHTS[i])));
            }

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(col));
            runtime.set_root(root_id);
            // Production layout walk: tight root viewport ->
            // Column::__lay_out_children -> lay_out_flex_with_rects_runtime
            // -> runtime absolute translate -> bounds sidecar.
            runtime.layout(VIEWPORT);

            // ── Enumerate the N children in DECLARATION order from the
            //    seam under test, and pull each resolved (ABSOLUTE) rect.
            let decl_ids = column_children_in_declaration_order(&runtime.arena(), root_id);
            assert_eq!(
                decl_ids.len(),
                HEIGHTS.len(),
                "P4.13 cov column-decl-order — Column::children must report \
                 {expected} declared children in declaration order after \
                 Runtime::layout({VIEWPORT:?}); found {found}. (If 0, the children \
                 were not registered into the arena — see \
                 Column::register_children.)",
                expected = HEIGHTS.len(),
                found = decl_ids.len(),
            );

            // sibling-id distinctness (guards DEFECT B synthetic-id
            // collision masking — every declared child must be a DISTINCT
            // arena id, else the rects below alias).
            for a in 0..decl_ids.len() {
                for b in (a + 1)..decl_ids.len() {
                    assert_ne!(
                        decl_ids[a],
                        decl_ids[b],
                        "P4.13 cov column-decl-order — declared children [{a}] and \
                         [{b}] share the same arena id ({id}); their bounds would \
                         alias and the ordering observable would be meaningless \
                         (DEFECT B synthetic-id collision).",
                        id = decl_ids[a].raw().get(),
                    );
                }
            }

            let rects: Vec<Rect> = decl_ids
                .iter()
                .enumerate()
                .map(|(i, id)| bounds_of(&runtime, *id, i))
                .collect();

            // ── OBSERVABLE 3 (LOAD-BEARING, anti-permutation) — the rect
            //    at declaration slot `i` has the DECLARED height
            //    HEIGHTS[i]. Because the heights are distinct, this pins
            //    that the id↔rect read at slot `i` is the box DECLARED at
            //    slot `i` (no scrambled mapping), and that no leaf was
            //    crushed at the generous viewport. Checked first so the
            //    ordering assertions below are known to be about the true
            //    declared boxes in their declared slots.
            for (i, rect) in rects.iter().enumerate() {
                assert!(
                    (rect.size.height - HEIGHTS[i]).abs() <= EPS,
                    "P4.13 cov column-decl-order — declared child [{i}] resolved to \
                     the WRONG height.\n\
                     \n\
                       declared height : {declared} px  (HEIGHTS[{i}])\n\
                       measured height : {measured} px\n\
                       rect            : {rect:?}\n\
                       viewport        : {VIEWPORT:?}\n\
                     \n\
                     Either the declaration↔rect mapping is scrambled (the rect at \
                     declaration slot {i} belongs to a DIFFERENT declared box — a \
                     reorder or a synthetic-id/DEFECT-E mismatch), or the leaf was \
                     crushed (no shrink pressure at this generous viewport — a crush \
                     here would be a NEW bug). With distinct pinned heights the rect \
                     at slot {i} MUST measure HEIGHTS[{i}].",
                    declared = HEIGHTS[i],
                    measured = rect.size.height,
                );
            }

            // ── OBSERVABLE 4 — first child starts flush at the container's
            //    content-box origin (no phantom leading inset). ABSOLUTE
            //    coordinate from the runtime translate.
            assert!(
                rects[0].origin.y.abs() <= EPS,
                "P4.13 cov column-decl-order — first declared child origin.y must be \
                 ~0 (column flush at content-box origin), got {got}. rect[0] = \
                 {rect:?}",
                got = rects[0].origin.y,
                rect = rects[0],
            );

            // ── OBSERVABLE 1 (LOAD-BEARING) + OBSERVABLE 2 — across
            //    DECLARATION index the main-axis tops are STRICTLY
            //    INCREASING (declaration index == top-to-bottom rank, no
            //    reorder), AND no adjacent pair overlaps on the main axis
            //    (next starts at or below prev's bottom).
            for i in 0..rects.len() - 1 {
                let prev = rects[i];
                let next = rects[i + 1];

                // OBSERVABLE 1 — strictly increasing origin.y in
                // declaration order.
                assert!(
                    next.origin.y > prev.origin.y + EPS,
                    "P4.13 cov column-decl-order — declared children are NOT in \
                     top-to-bottom declaration order.\n\
                     \n\
                       declared child [{i}] origin.y : {py} px\n\
                       declared child [{j}] origin.y : {ny} px  (must be STRICTLY \
                       greater)\n\
                       child [{i}] rect : {prev:?}\n\
                       child [{j}] rect : {next:?}\n\
                       viewport         : {VIEWPORT:?}\n\
                     \n\
                     Declaration index must equal top-to-bottom spatial rank: \
                     child[{j}] (declared AFTER child[{i}]) must sit strictly BELOW \
                     it. A non-increasing origin.y means the production Column \
                     rects-out path \
                     (column.rs::Column::__lay_out_children -> \
                     flex_helper.rs::lay_out_flex_with_rects_runtime) reordered the \
                     children, stacked them at the same top, or reversed the \
                     declaration order.",
                    j = i + 1,
                    py = prev.origin.y,
                    ny = next.origin.y,
                );

                // OBSERVABLE 2 — no main-axis overlap of the specific
                // known children (next top at or below prev bottom).
                let prev_bottom = prev.origin.y + prev.size.height;
                assert!(
                    next.origin.y >= prev_bottom - EPS,
                    "P4.13 cov column-decl-order — declared children OVERLAP on the \
                     main axis.\n\
                     \n\
                       declared child [{i}] bottom : {prev_bottom} px  \
                       (= origin.y {py} + height {ph})\n\
                       declared child [{j}] top    : {ny} px  (must be >= \
                       child[{i}] bottom)\n\
                       overlap                     : {overlap} px\n\
                       child [{i}] rect : {prev:?}\n\
                       child [{j}] rect : {next:?}\n\
                       viewport         : {VIEWPORT:?}\n\
                     \n\
                     The specific known children must not overlap on the main axis: \
                     child[{j}]'s top must be at or below child[{i}]'s bottom. An \
                     overlap means the rects-out path stacked siblings under one \
                     another (DEFECT-A amplifier / DEFECT-D total-overlap stub) — at \
                     this generous viewport (no crush) that would be a NEW bug.",
                    j = i + 1,
                    py = prev.origin.y,
                    ph = prev.size.height,
                    ny = next.origin.y,
                    overlap = prev_bottom - next.origin.y,
                );
            }
        });
    });
}
