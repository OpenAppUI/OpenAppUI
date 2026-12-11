//! Phase 4.13 COVERAGE probe — **hit_test routes against REAL production
//! layout bounds**, end-to-end, to the correct leaf (POSITIVE-PATH /
//! correctness, GREEN-if-it-works).
//!
//! # Gap this fills
//!
//! Every existing hit-test test hand-places SYNTHETIC `WidgetBounds`:
//!   - `hit_test_proptest.rs` + `hit_test_deep_nesting_overlap_proptest.rs`
//!     build a tile-grid of hand-placed rects and feed them straight to
//!     `test_support::hit_test`; they never run a layout pass.
//!   - `seam_layout_to_bounds.rs` reads `bounds_for_test_support()` after a
//!     real layout but NEVER calls `hit_test`.
//!   - `tests/sa34_click_with_text_sibling.rs` dispatches a click at a
//!     HARDCODED `(50, 30)` and asserts a `Signal` side-effect — not the
//!     resolved hit-test PATH, and not at the leaf's REAL stored rect.
//!
//! NONE wire the rects produced by the production flex layout pass into
//! `test_support::hit_test`. This probe closes that loop: it drives a real
//! `Column` of two leaves through `Runtime::layout`, reads each leaf's REAL
//! stored rect via `bounds_for_test_support()`, and asserts that a probe
//! point at that rect's interior center hit-tests back to that exact leaf —
//! and that the sibling leaf's center does NOT double-claim it.
//!
//! # Seam
//!
//! Producer: the production flex layout pass
//! (`flex_helper.rs::lay_out_flex_with_rects_runtime`, invoked by
//! the connected solve's bounds-commit walk) populates `Runtime`'s `self.bounds`
//! sidecar, read via [`Runtime::bounds_for_test_support`]
//! (`runtime.rs` @ ~:6350 — keyed by REAL ids; NOT
//! `bounds_snapshot_for_test`, which per DEFECT E enumerates synthetic
//! `widget_to_node` keys and misses real flex-child bounds).
//!
//! Consumer: [`openapp_widget::test_support::hit_test`]
//! (`lib.rs` @ ~:374 → `crate::hit_test::hit_test`, `hit_test.rs` @ ~:134).
//! `hit_test` walks the arena's REAL children (`Widget::children`) and
//! looks each child's rect up by REAL id in the same `WidgetBounds`; the
//! returned `Vec<WidgetId>` path's `.last()` is the innermost hit.
//!
//! # What this probe pins (band-aid-immune observables)
//!
//! For the Column's two declared leaves L0 (`text`) and L1 (`button`):
//!   (1) the probe point at L0's stored-rect interior center hit-tests to a
//!       path whose `.last() == L0`;
//!   (2) the probe point at L1's stored-rect interior center hit-tests to a
//!       path whose `.last() == L1`;
//!   (3) the SIBLING's center does NOT resolve to the other leaf — i.e.
//!       hitting L0's center never yields a path ending at L1 and vice
//!       versa (no double-claim). Because the two leaves are stacked in
//!       DISJOINT vertical bands by the Column, this distinguishes a
//!       correct routing from any rect mix-up.
//!
//! These are real geometry observables on a SPECIFIC known tree (a Column
//! of two leaves), in scope per the targeted-correctness rule (NOT a
//! universal no-overlap invariant). A routing regression that handed a
//! point the wrong leaf's rect, dropped a leaf's bounds, or mis-walked the
//! arena children would FAIL (2)/(3) at a measured `WidgetId`, not at a
//! proxy.
//!
//! EXPECTED (correct behavior): each leaf-center hit-test path tail equals
//! the leaf whose REAL layout rect contains the point; sibling centers
//! resolve to distinct leaves (no double-claim) → GREEN. If it FAILS, a NEW
//! routing/bounds bug beyond the known set is surfaced — kept honest (RED),
//! not fixed/weakened/ignored.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Styled;
use openapp_widget::{test_support, Runtime, WidgetArena};
use openapp_widgets::{button, column, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// Same shape as `probe_p413_layout_sibling_id_distinctness.rs` /
// `tests/seam_layout_to_bounds.rs`: the Runtime + arena machinery is
// `!Send`/thread-affine, so every body runs on ONE dedicated worker
// thread.

use openapp_widgets_testkit::on_main;

/// Explicit font size so the `text` leaf has a comfortably non-degenerate
/// intrinsic height and the two leaves land in two clearly disjoint
/// vertical bands — a wrong-band probe point is then unambiguous.
const PROBE_FONT_SIZE: f32 = 20.0;

/// Roomy viewport so NO flex_shrink crush (DEFECT A) engages: the two
/// leaves simply stack with positive height. The only thing under test is
/// hit-test routing against the REAL stored rects, not an over-tall-column
/// crush.
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Interior-center point of a rect. `Rect::contains` is half-open
/// (`[origin, origin+size)`, `rect.rs:77`), so the exact center is safely
/// strictly inside on both axes for any positive-extent rect.
fn center_of(r: Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

/// Read a widget's REAL stored rect via the canonical accessor
/// (`bounds_for_test_support`, runtime.rs ~:6350 — NOT the corrupted
/// `bounds_snapshot_for_test`, DEFECT E). A missing entry / degenerate
/// rect is a precondition failure surfaced with a clear diagnostic so a
/// mis-wired setup never masquerades as a routing pass.
fn real_rect(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    let r = runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "[P4.13 cov hit-test-real-bounds] leaf {label} (real WidgetId={}) has \
                 NO entry in the WidgetBounds sidecar after Runtime::layout({VIEWPORT:?}). \
                 The Column flex rects-out path did not reach this leaf — see \
                 flex_helper.rs::lay_out_flex_with_rects_runtime + \
                 the connected solve. (Setup/precondition failure, not the \
                 routing assertion.)",
                id.raw().get(),
            )
        });
    assert!(
        r.size.width > 0.0 && r.size.height > 0.0,
        "[P4.13 cov hit-test-real-bounds] leaf {label} stored rect is degenerate \
         ({r:?}); its interior-center probe point would be meaningless. \
         (Setup/precondition failure.)"
    );
    r
}

/// Enumerate the Column's two DIRECT children (the leaves) in DECLARATION
/// order straight from the arena children walk — the same id list the
/// runtime traversal and `hit_test`'s arena walk consume.
fn child_leaves(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut ids);
    }
    ids
}

/// POSITIVE-PATH coverage probe — a point inside each leaf's REAL stored
/// rect hit-tests to THAT leaf, and the sibling's center never
/// double-claims it.
///
/// Tree (one `Runtime::layout`, roomy viewport):
///
/// ```text
/// Column
///  ├─ text("alpha")        ← L0
///  └─ button("Beta")       ← L1
/// ```
#[test]
fn hit_test_against_real_layout_bounds_routes_to_the_containing_leaf() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Producer's public API: a Column of two leaves (text +
            //    button), exactly the shape sa34 uses but here we assert
            //    the resolved hit-test PATH, not a Signal side-effect. ──
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let body = runtime.scope_run(|| {
                column()
                    .child(text("alpha").font_size(PROBE_FONT_SIZE))
                    .child(button("Beta"))
            });

            // ── Consumer's public API: Runtime::layout(roomy viewport). ─
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);
            runtime.layout(VIEWPORT);

            // ── Resolve the two leaf ids via the arena children walk. ──
            let leaves = child_leaves(&runtime.arena(), root_id);
            assert_eq!(
                leaves.len(),
                2,
                "precondition: the Column should register both declared leaves in the \
                 arena (post-SA32 register_children walk); found {}. Fix the SETUP, \
                 not the assertion.",
                leaves.len()
            );
            let (l0, l1) = (leaves[0], leaves[1]);
            assert_ne!(
                l0, l1,
                "precondition: the two declared leaves must have distinct real ids."
            );

            // ── REAL stored rects (canonical accessor). ────────────────
            let r0 = real_rect(&runtime, l0, "L0 text(\"alpha\")");
            let r1 = real_rect(&runtime, l1, "L1 button(\"Beta\")");

            // The two leaves must occupy DISJOINT vertical bands (the
            // Column stacks them L0-above-L1). Otherwise a center point
            // could legitimately fall inside both and "sibling does not
            // double-claim" could not distinguish a routing bug. This is a
            // real geometry expectation on THIS known tree, in scope per
            // the targeted-correctness rule.
            {
                let r0_bottom = r0.origin.y + r0.size.height;
                assert!(
                    r1.origin.y + 0.5 >= r0_bottom,
                    "[P4.13 cov hit-test-real-bounds] the two leaves must occupy \
                     disjoint vertical bands in the Column (L0 above L1): L0 bottom = \
                     {:.3} (origin.y {:.3} + height {:.3}) but L1 origin.y = {:.3}. If \
                     they overlap, the sibling-no-double-claim check cannot witness a \
                     routing bug — this is a containment-precondition failure.",
                    r0_bottom,
                    r0.origin.y,
                    r0.size.height,
                    r1.origin.y
                );
            }

            let c0 = center_of(r0);
            let c1 = center_of(r1);

            // ── (1) L0's center hit-tests to a path ending at L0. ──────
            let path0 = test_support::hit_test(
                &runtime.arena(),
                runtime.bounds_for_test_support(),
                root_id,
                c0,
            );
            assert_eq!(
                path0.last().copied(),
                Some(l0),
                "[P4.13 cov hit-test-real-bounds] probe point {c0:?} at L0 \
                 text(\"alpha\")'s REAL stored-rect interior center (rect {r0:?}) \
                 hit-tested to path {path0:?} whose tail is {:?}, expected L0 \
                 (WidgetId={}). hit_test should route a point inside a leaf's REAL \
                 production layout rect back to THAT leaf. A mismatch is a NEW \
                 routing/bounds bug beyond the known set.",
                path0.last().copied(),
                l0.raw().get(),
            );
            assert_eq!(
                path0.first().copied(),
                Some(root_id),
                "[P4.13 cov hit-test-real-bounds] L0 hit-test path {path0:?} should \
                 begin at the root Column (WidgetId={}); a path that skips the root \
                 means the arena walk is mis-rooted.",
                root_id.raw().get(),
            );

            // ── (2) L1's center hit-tests to a path ending at L1. ──────
            let path1 = test_support::hit_test(
                &runtime.arena(),
                runtime.bounds_for_test_support(),
                root_id,
                c1,
            );
            assert_eq!(
                path1.last().copied(),
                Some(l1),
                "[P4.13 cov hit-test-real-bounds] probe point {c1:?} at L1 \
                 button(\"Beta\")'s REAL stored-rect interior center (rect {r1:?}) \
                 hit-tested to path {path1:?} whose tail is {:?}, expected L1 \
                 (WidgetId={}). A mismatch is a NEW routing/bounds bug beyond the \
                 known set.",
                path1.last().copied(),
                l1.raw().get(),
            );
            assert_eq!(
                path1.first().copied(),
                Some(root_id),
                "[P4.13 cov hit-test-real-bounds] L1 hit-test path {path1:?} should \
                 begin at the root Column (WidgetId={}).",
                root_id.raw().get(),
            );

            // ── (3) No double-claim: each sibling's center must NOT
            //        resolve to the other leaf. ───────────────────────
            assert_ne!(
                path0.last().copied(),
                Some(l1),
                "[P4.13 cov hit-test-real-bounds] DOUBLE-CLAIM: L0's center {c0:?} \
                 (inside L0 rect {r0:?}) resolved to L1 (button, WidgetId={}) via path \
                 {path0:?}. The two leaves occupy disjoint vertical bands; a point in \
                 L0's band must never resolve to L1.",
                l1.raw().get(),
            );
            assert_ne!(
                path1.last().copied(),
                Some(l0),
                "[P4.13 cov hit-test-real-bounds] DOUBLE-CLAIM: L1's center {c1:?} \
                 (inside L1 rect {r1:?}) resolved to L0 (text, WidgetId={}) via path \
                 {path1:?}. A point in L1's band must never resolve to L0.",
                l0.raw().get(),
            );

            // ── Tie the two together: the two centers resolve to
            //    DISTINCT leaf tails (the pair partitions, no overlap). ─
            assert_ne!(
                path0.last().copied(),
                path1.last().copied(),
                "[P4.13 cov hit-test-real-bounds] the two leaf-center probes resolved \
                 to the SAME tail leaf (path0 {path0:?}, path1 {path1:?}); the two \
                 declared leaves must route to distinct ids."
            );
        });
    })
}
