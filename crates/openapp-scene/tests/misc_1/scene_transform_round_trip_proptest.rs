//! PLAN §8.5 test #5 — Custom `scene_transform()` round-trips through
//! hit-test.
//!
//! Proptest invariant: for any node with a non-identity
//! `scene_transform`, a point inside the node's local-bounds rect
//! transformed FORWARD through `scene_transform` AND THEN through the
//! viewport must hit-test back to that node when the SceneView's
//! `hit_test_window_point` inverts both transforms.

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
use openapp_geo::space::Point;
use openapp_geo::Affine;
use openapp_scene::{SceneView, Viewport, ZoomBounds};

/// The stock zoom floor — `ZoomBounds::default().min()`; was the `zoom_min()`
/// constant (card api-tuning-consts).
fn zoom_min() -> f32 {
    ZoomBounds::default().min()
}
/// The stock zoom ceiling — `ZoomBounds::default().max()`; was `zoom_max()`.
fn zoom_max() -> f32 {
    ZoomBounds::default().max()
}
use proptest::prelude::*;

proptest! {
    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=scene-transform-round-trip
    #[test]
    fn scene_transform_with_translation_round_trips(
        // A small rect anchored near origin.
        rw in 5.0_f32..50.0,
        rh in 5.0_f32..50.0,
        // Per-node translation.
        ntx in -200.0_f32..200.0,
        nty in -200.0_f32..200.0,
        // Viewport pan + zoom.
        vtx in -500.0_f32..500.0,
        vty in -500.0_f32..500.0,
        zoom in (zoom_min() + 0.05)..(zoom_max() - 0.05),
        // Interior fractional offset.
        u in 0.05_f32..0.95,
        v in 0.05_f32..0.95,
    ) {
        let hit = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            // Rect at local origin so the per-node translation is
            // the entire position contribution. (When node bounds
            // origin is non-zero AND `scene_transform` is non-
            // identity, the forward composition is
            //   screen = viewport · node_tx · scene_local
            // — the bounds offset rides INSIDE `scene_local` which
            // the node-side hit-test wraps.)
            view.push(
                RectNode::rect(0.0, 0.0, rw, rh)
                    .with_transform(Affine::translate(ntx, nty)),
            );
            view.set_viewport(
                Viewport::IDENTITY
                    .with_zoom(openapp_scene::Zoom::new(zoom))
                    .with_pan(Point::new (  vtx,  vty )),
            );

            // Pick an interior node-local point.
            let local = Point::new (
                 u * rw,
                 v * rh,
            );
            // Forward: node_tx then viewport.
            let scene = Affine::translate(ntx, nty).transform_point(local);
            let screen = view.viewport_peek().to_affine().transform_point(scene);

            view.hit_test_window_point(screen)
        });
        prop_assert_eq!(hit, Some(0));
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=scene-transform-scale-round-trip
    #[test]
    fn scene_transform_with_scale_round_trips(
        rw in 5.0_f32..50.0,
        rh in 5.0_f32..50.0,
        // Per-node uniform scale (well inside non-degenerate range).
        ns in 0.5_f32..3.0,
        // Viewport zoom.
        zoom in (zoom_min() + 0.1)..(zoom_max() - 0.1),
        u in 0.05_f32..0.95,
        v in 0.05_f32..0.95,
    ) {
        let hit = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.push(
                RectNode::rect(0.0, 0.0, rw, rh)
                    .with_transform(Affine::scale(ns, ns)),
            );
            view.set_viewport(Viewport::IDENTITY.with_zoom(openapp_scene::Zoom::new(zoom)));

            let local = Point::new (
                 u * rw,
                 v * rh,
            );
            let scene = Affine::scale(ns, ns).transform_point(local);
            let screen = view.viewport_peek().to_affine().transform_point(scene);

            view.hit_test_window_point(screen)
        });
        prop_assert_eq!(hit, Some(0));
    }
}

// ───────────────────────────────────────────────────────────────────────────
// Deterministic witnesses pinning the documented SKIP + half-open-contains
// invariants the proptests above never reach (they sample strictly
// non-singular per-node scale + strictly interior u,v).
// ───────────────────────────────────────────────────────────────────────────

/// Singular per-node `scene_transform` ⇒ the node is SKIPPED, not
/// panicked. ARCH §10.2 L4016-4018 + scene_view.rs:286-290
/// (`node.scene_transform().invert()` → `None => continue`). A node with
/// `Affine::scale(0.0, 1.0)` has determinant `0` (≤ `EPSILON = 1e-6`) so
/// its transform is non-invertible; hit-test must skip it and return
/// `None`. Removing the `None => continue` guard (so `invert().unwrap()`
/// panics) makes this test FAIL instead of staying green — the proptests
/// above never feed a singular per-node transform, so they cannot pin
/// the skip branch.
// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=skip-branch-witness; mechanism=singular-per-node-transform-skipped-not-panicked
#[test]
fn singular_per_node_transform_is_skipped_not_panicked() {
    let hit = on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0).with_transform(Affine::scale(0.0, 1.0)));
        // Identity viewport (the default). The node's transform is
        // singular ⇒ `invert()` is `None` ⇒ the node is skipped.
        view.hit_test_window_point(Point::new(5.0, 5.0))
    });
    assert_eq!(
        hit, None,
        "a node with a singular per-node scene_transform must be SKIPPED \
         (None => continue), never panic via invert().unwrap()"
    );
}

/// Half-open `Rect::contains` (right/bottom EXCLUSIVE) + degenerate
/// zero-size bounds always miss. ARCH §10.2 L4016-4018 + rect.rs:77-82.
/// Under a translation-only per-node transform with the default identity
/// viewport, scene-x == screen-x. Flipping `Rect::contains` from `<` to
/// `<=` (closed) makes the right-edge / zero-size cases HIT, failing
/// these assertions; the interior round-trip proptests above stay green
/// because they never sample the edge or a zero-size rect.
// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=half-open-contains-witness; mechanism=right-edge-excluded-zero-size-misses
#[test]
fn half_open_contains_edge_and_zero_size_miss() {
    let (right_edge, left_edge, zero_size) = on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Rect occupies scene-x [100, 110) after the translation.
        view.push(
            RectNode::rect(0.0, 0.0, 10.0, 10.0).with_transform(Affine::translate(100.0, 0.0)),
        );
        let right_edge = view.hit_test_window_point(Point::new(110.0, 5.0));
        let left_edge = view.hit_test_window_point(Point::new(100.0, 5.0));

        let zview: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        zview.push(RectNode::rect(50.0, 50.0, 0.0, 0.0));
        let zero_size = zview.hit_test_window_point(Point::new(50.0, 50.0));
        (right_edge, left_edge, zero_size)
    });
    assert_eq!(
        right_edge, None,
        "right edge x=110 is EXCLUDED under half-open Rect::contains (110 < 110 is false)"
    );
    assert_eq!(
        left_edge,
        Some(0),
        "left edge x=100 is INCLUDED under half-open Rect::contains (100 >= 100)"
    );
    assert_eq!(
        zero_size, None,
        "a zero-size rect never contains any point (50 < 50+0 is false)"
    );
}
