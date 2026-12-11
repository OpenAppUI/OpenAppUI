//! §3.3 ROBUSTNESS — a node with a SINGULAR per-node `scene_transform`
//! is SKIPPED by hit-test (never panics via `invert().unwrap()`), and a
//! singular VIEWPORT makes the whole scene non-hit-testable — both
//! without panicking, for ARBITRARY degenerate matrices interleaved with
//! valid nodes.
//!
//! # Contracts under test
//!
//! 1. **Per-node singular skip** (`scene_view.rs:286-290`,
//!    `:461-466`). `node.scene_transform().invert()` is `None` for a
//!    zero-determinant matrix → `continue`. The shipped deterministic
//!    witnesses pin a single `Affine::scale(0.0, 1.0)` case; this file
//!    fuzzes the full degenerate family (zero-scale on either/both
//!    axes, rank-1 collapse, near-EPSILON dets) AND interleaves valid
//!    nodes so the skip must be SELECTIVE (skip the degenerate, still
//!    hit the valid one).
//!
//! 2. **Singular viewport** (`scene_view.rs:271`). A viewport with a
//!    zero-determinant linear block returns `None` from `invert()` →
//!    `hit_test_window_point` returns `None` with no panic. Reachable
//!    only by bypassing the public clamp via the raw `set_viewport`
//!    path with an anisotropic/zero block (the clamp guards only `a`).
//!
//! 3. **No panic ever.** Every probe runs inside `on_main`'s
//!    `catch_unwind`; a panic would propagate and fail the test, so a
//!    clean `Option` return is itself the "did not panic" proof.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
use openapp_geo::space::Point;
use openapp_geo::Affine;
use openapp_scene::SceneView;
use proptest::prelude::*;

/// Strategy producing a SINGULAR (zero-determinant within EPSILON)
/// affine. Covers: zero x-scale, zero y-scale, both-zero, and a rank-1
/// collapse (rows linearly dependent).
fn singular_affine() -> impl Strategy<Value = Affine> {
    prop_oneof![
        // Zero x-scale (column collapse).
        (-100.0_f32..100.0, -100.0_f32..100.0, -100.0_f32..100.0)
            .prop_map(|(sy, e, f)| Affine::from_array([0.0, 0.0, 0.0, sy, e, f])),
        // Zero y-scale.
        (-100.0_f32..100.0, -100.0_f32..100.0, -100.0_f32..100.0)
            .prop_map(|(sx, e, f)| Affine::from_array([sx, 0.0, 0.0, 0.0, e, f])),
        // Both zero (full collapse to a point).
        (-100.0_f32..100.0, -100.0_f32..100.0)
            .prop_map(|(e, f)| Affine::from_array([0.0, 0.0, 0.0, 0.0, e, f])),
        // Rank-1: second row a scalar multiple of the first → det = 0.
        (0.5_f32..5.0, 0.5_f32..5.0, -50.0_f32..50.0, -50.0_f32..50.0).prop_map(|(a, c, e, f)| {
            // [a c; k*a k*c] has det a*(k*c) - c*(k*a) = 0.
            let k = 2.0_f32;
            Affine::from_array([a, k * a, c, k * c, e, f])
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=singular-node-transform-skipped-not-panicked
    /// A lone node with an arbitrary singular per-node transform is
    /// skipped: hit-test returns `None`, never panics.
    #[test]
    fn lone_singular_node_is_skipped_not_panicked(
        nt in singular_affine(),
        px in -200.0_f32..200.0,
        py in -200.0_f32..200.0,
    ) {
        // Confirm the strategy really produced a singular matrix (guard
        // against a degenerate-parameter combo that happened to be
        // invertible).
        prop_assume!(nt.invert().is_none());
        let hit = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.push(RectNode::rect(0.0, 0.0, 50.0, 50.0).with_transform(nt));
            view.hit_test_window_point(Point::new (  px,  py ))
        });
        prop_assert_eq!(
            hit,
            None,
            "a node with a singular scene_transform must be SKIPPED (None), \
             not panic via invert().unwrap()"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=singular-node-skipped-valid-node-still-hit
    /// A singular node interleaved with a VALID covering node: the
    /// degenerate node is skipped, the valid node is still hit. The
    /// valid node is declared with a HIGHER z so it would be visited
    /// FIRST in the top-down walk — proving the skip does not abort the
    /// whole walk, and that a degenerate node ahead of a valid one in
    /// the cache does not shadow it.
    #[test]
    fn singular_node_skipped_but_valid_node_still_hit(
        bad in singular_affine(),
        // Position of the singular node's z relative to the valid node.
        bad_z in -5_i32..=5,
    ) {
        prop_assume!(bad.invert().is_none());
        let hit = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            // Valid covering node at z = 0 (identity transform).
            view.push(RectNode::rect(0.0, 0.0, 50.0, 50.0).with_z(0));
            // Singular node, possibly higher z (visited first in the
            // reverse walk) — must be skipped.
            view.push(RectNode::rect(0.0, 0.0, 50.0, 50.0).with_z(bad_z).with_transform(bad));
            view.hit_test_window_point(Point::new (  25.0,  25.0 ))
        });
        prop_assert_eq!(
            hit,
            Some(0),
            "the singular node (index 1) must be skipped; the valid covering \
             node (index 0) is hit"
        );
    }

    // NOTE: the former `singular_viewport_returns_none_no_panic` test was
    // removed in the viewport collapse. It fed a singular viewport
    // (`d == 0`) via the raw `set_viewport(Affine)` path the old `a`-only
    // `clamp_zoom` didn't catch. `set_viewport` now takes a typed
    // [`openapp_scene::Viewport`], which is invertible by construction
    // (zoom >= ZOOM_MIN > 0) — a singular viewport is unrepresentable, and
    // the hit-test no longer has a singular-viewport branch to exercise.
    // The singular-NODE-transform skip above remains live (node transforms
    // are full affines and can still be singular).
}
