//! P4.13 COVERAGE PROBE [layout/bounds] — a point provably OUTSIDE every
//! REAL laid-out rect returns the EMPTY hit-test path through a PRODUCTION
//! tree (the "hits nothing" contract on layout-produced root bounds, NOT a
//! synthetic root).
//!
//! # Seam under test
//!
//! `crates/openapp-widget/src/hit_test.rs` `visit` (re-derived on this
//! worktree @ ~:151) short-circuits at the root guard: `bounds.get(id)` ->
//! `if !rect.contains(point) { return false; }` (@ ~:158-165). The
//! crate-internal `hit_test` (@ ~:134) returns the empty `Vec` when the
//! root rect does not contain the point. That empty path is what the
//! runtime's spatial-event arms (`runtime.rs` ~:3022 / ~:3795 / ~:4132)
//! consume to drop the event to "nothing" — no widget claims an
//! out-of-bounds point.
//!
//! We reach the seam through the PUBLIC __test-support shim
//! `openapp_widget::test_support::hit_test(arena, bounds, root, point)`
//! (`lib.rs` ~:374), feeding it the REAL production-layout arena
//! (`Runtime::arena()`), the REAL canonical bounds store
//! (`Runtime::bounds_for_test_support()` ~:6350, keyed by REAL ids — NOT
//! the corrupted synthetic-key `bounds_snapshot_for_test`, Defect E), and
//! the REAL root id (`Runtime::root()`).
//!
//! # What's already covered — and the GAP this fills (DEDUP)
//!
//! The in-crate unit tests in `hit_test.rs`
//! (`single_leaf_outside_returns_empty`, `empty_tree_returns_empty_path`,
//! `single_leaf_inside_returns_root_only`, `boundary_point_is_excluded`,
//! `child_outside_parent_is_not_hit_tested`) all build a SYNTHETIC arena +
//! a hand-stuffed `WidgetBounds` map — they never run the layout pass, so
//! the rects are author-chosen, not layout-produced. No existing test
//! asserts the "hits nothing" contract on a rect that
//! `Runtime::layout(viewport)` actually produced and stored. The
//! cross-crate hit-test tests (`hit_test_proptest.rs`,
//! `seam_pseudo_state_hover_*`) drive synthetic tile-grids or in-band hits;
//! none asserts an out-of-bounds empty path on a production-laid-out root.
//! This probe is the first PRODUCTION-LAYOUT out-of-bounds witness.
//!
//! # What this probe asserts (meaningful, band-aid-immune)
//!
//! 1. NON-VACUITY GUARD: the production root rect read from
//!    `bounds_for_test_support()` is finite and has POSITIVE area, and a
//!    point at the root's CENTER hits SOMETHING (path non-empty, path[0] ==
//!    root). Without this, an all-zero / dropped root would make the
//!    out-of-bounds assertion trivially (and uninterestingly) true.
//! 2. OUT-OF-BOUNDS CONTRACT: a point at
//!    `(root.origin.x + root.size.width + 50, root.origin.y + root.size.height + 50)`
//!    — provably `>= root.origin.x + root.size.width` AND
//!    `>= root.origin.y + root.size.height`, i.e. outside the root's
//!    half-open `contains` on BOTH axes, and therefore outside EVERY child
//!    (children are AABB-contained within the root) — returns
//!    `hit_test(...).is_empty()`.
//! 3. A second far point in the bottom-right viewport gutter, well beyond
//!    the root's far corner, also returns empty (a point in clearly-empty
//!    space drops to nothing).
//!
//! This is NOT vacuous: assertion (1) proves the tree is genuinely laid out
//! AND hit-testable at its center before (2)/(3) prove the OUTSIDE point is
//! rejected. A regression where hit-test stopped short-circuiting on the
//! root rect (e.g. clamped the point into bounds, or returned `[root]` for
//! any point) would FAIL (2) and (3); a regression where layout dropped the
//! root rect would FAIL (1).
//!
//! # POSITIVE-PATH / GREEN-IF-CORRECT
//!
//! The "hits nothing" contract is the correct behavior, so this SHOULD be
//! GREEN. If an out-of-bounds point ever returns a non-empty path it
//! surfaces a NEW defect beyond the known set (a stray widget claiming an
//! out-of-bounds point): a valid band-aid-immune RED witness — record, do
//! NOT fix, do NOT weaken, do NOT `#[ignore]`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Styled;
use openapp_widget::{test_support, Runtime};
use openapp_widgets::{column, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// The Runtime + arena machinery is `!Send`/thread-affine, so every body
// runs on ONE dedicated worker thread — same shape as the sibling
// `probe_p413_cov_layout_relayout_real_id_determinism.rs`.

use openapp_widgets_testkit::on_main;

/// Comfortable font size so the Text leaves resolve to real, non-degenerate
/// intrinsic sizes under a roomy viewport (no Defect-A flex_shrink crush),
/// keeping the root rect a genuine positive-area target.
const PROBE_FONT_SIZE: f32 = 18.0;

/// PROBE — out-of-bounds point through a PRODUCTION-laid-out tree returns
/// the empty path.
///
/// Tree (one Runtime; `Runtime::layout` once, tight viewport):
///
/// ```text
/// Column [ text("alpha"), text("beta"), text("gamma") ]
/// ```
#[test]
fn probe_p413_point_outside_production_root_returns_empty_path() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Producer's public API: a small Column of Text leaves. ────
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let body = runtime.scope_run(|| {
                column()
                    .child(text("alpha").font_size(PROBE_FONT_SIZE))
                    .child(text("beta").font_size(PROBE_FONT_SIZE))
                    .child(text("gamma").font_size(PROBE_FONT_SIZE))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);

            // Roomy viewport so no flex_shrink crush (Defect A) degenerates
            // the root rect — the OUTSIDE assertion needs a genuine
            // positive-area root to be beyond.
            let viewport = Size {
                width: 800.0,
                height: 600.0,
            };

            // ── Drive the PRODUCTION layout pass. ────────────────────────
            runtime.layout(viewport);

            // Confirm the runtime's own root id matches what we set (the
            // canonical root the spatial-event arms hit-test against).
            let root = runtime
                .root()
                .expect("Runtime::root() is None after set_root + layout — SETUP error");
            assert_eq!(
                root, root_id,
                "Runtime::root() drifted from the id we inserted — SETUP error, fix the \
                 setup not the assertion"
            );

            // ── Read the REAL root rect from the canonical accessor. ─────
            let root_rect = runtime.bounds_for_test_support().get(root).expect(
                "root id has NO stored bounds after Runtime::layout — a missing root \
                         rect is itself a defect; surfaced as a precondition",
            );

            // ── NON-VACUITY GUARD (assertion 1): the root rect is finite,
            //    has positive area, AND a point at its CENTER hits SOMETHING
            //    rooted at the real root. This proves the tree is genuinely
            //    laid out + hit-testable before we prove the OUTSIDE point
            //    is rejected. ───────────────────────────────────────────
            assert!(
                root_rect.origin.x.is_finite()
                    && root_rect.origin.y.is_finite()
                    && root_rect.size.width.is_finite()
                    && root_rect.size.height.is_finite(),
                "production root rect is non-finite: {root_rect:?} — SETUP precondition"
            );
            assert!(
                root_rect.size.width > 0.0 && root_rect.size.height > 0.0,
                "production root rect has non-positive area: {root_rect:?} — the OUTSIDE \
                 assertion would be vacuous against a degenerate root. Under an 800x600 \
                 viewport the Column must resolve to positive area. Fix the SETUP."
            );

            let center = Point::new(
                root_rect.origin.x + root_rect.size.width / 2.0,
                root_rect.origin.y + root_rect.size.height / 2.0,
            );
            let center_path = test_support::hit_test(
                &runtime.arena(),
                runtime.bounds_for_test_support(),
                root,
                center,
            );
            assert!(
                !center_path.is_empty(),
                "NON-VACUITY GUARD FAILED: a point at the production root rect's CENTER \
                 ({center:?}) hit NOTHING. The tree is not hit-testable at its own center, so \
                 the OUTSIDE assertion below would be meaningless. (If this trips the probe is \
                 mis-wired or layout dropped the root — surfaced as a precondition.)"
            );
            assert_eq!(
                center_path[0], root,
                "NON-VACUITY GUARD: the hit path for the center point does not start at the \
                 real root id — the path root should be the laid-out root. Got {:?}",
                center_path
            );

            // ── OUT-OF-BOUNDS CONTRACT (assertion 2): a point past the
            //    root's far corner on BOTH axes is outside the half-open
            //    `contains` of the root, hence outside EVERY child (children
            //    are AABB-contained within the root). hit_test MUST return
            //    the empty path. ────────────────────────────────────────
            let outside_corner = Point::new(
                root_rect.origin.x + root_rect.size.width + 50.0,
                root_rect.origin.y + root_rect.size.height + 50.0,
            );
            // Sanity: the point is provably beyond the root on both axes
            // (half-open `contains` excludes `>= origin + size`).
            assert!(
                outside_corner.x >= root_rect.origin.x + root_rect.size.width
                    && outside_corner.y >= root_rect.origin.y + root_rect.size.height,
                "constructed OUTSIDE point {outside_corner:?} is not actually beyond the root \
                 rect {root_rect:?} — SETUP arithmetic error"
            );
            let outside_path = test_support::hit_test(
                &runtime.arena(),
                runtime.bounds_for_test_support(),
                root,
                outside_corner,
            );
            assert!(
                outside_path.is_empty(),
                "OUT-OF-BOUNDS CONTRACT VIOLATED: a point ({outside_corner:?}) provably outside \
                 the production root rect {root_rect:?} on BOTH axes returned a NON-empty \
                 hit-test path {outside_path:?}. A point outside every real laid-out rect must \
                 hit NOTHING (the spatial-event arm drops it to 'nothing'); a stray widget \
                 claiming an out-of-bounds point is a NEW defect beyond the known set. Record \
                 the RED witness; do NOT fix, do NOT weaken."
            );

            // ── OUT-OF-BOUNDS CONTRACT (assertion 3): a far point in the
            //    bottom-right viewport gutter, well beyond the root's far
            //    corner, also returns empty (clearly-empty space drops to
            //    nothing). Independent of the +50 offset above. ──────────
            let far_gutter = Point::new(
                root_rect.origin.x + root_rect.size.width * 4.0 + 1000.0,
                root_rect.origin.y + root_rect.size.height * 4.0 + 1000.0,
            );
            let far_path = test_support::hit_test(
                &runtime.arena(),
                runtime.bounds_for_test_support(),
                root,
                far_gutter,
            );
            assert!(
                far_path.is_empty(),
                "OUT-OF-BOUNDS CONTRACT VIOLATED: a far point ({far_gutter:?}) in the empty \
                 gutter well beyond the production root rect {root_rect:?} returned a non-empty \
                 hit-test path {far_path:?}. Clearly-empty space must hit NOTHING. Record the \
                 RED witness; do NOT fix, do NOT weaken."
            );
        });
    })
}
