//! PLAN §8.5 test #1 — `scene_hit_test` correctness under viewport
//! zoom + pan.
//!
//! Proptest invariant: for any scene-local rect, any (pan, zoom)
//! viewport in the [`zoom_min()`, `zoom_max()`] range, and any scene-local
//! point inside the rect's interior, the SAME point after forward-
//! transforming into screen space MUST hit-test as the rect's index.
//! Conversely, a scene-local point strictly outside the rect MUST
//! NOT hit-test as the rect after the same forward transform.
//!
//! The round-trip is the ship-gate: the inverse-transform path inside
//! `SceneView::hit_test_window_point` is correct iff it cancels the
//! forward transform.

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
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

/// Forward-transform a scene-local point into screen space using the
/// SAME viewport composition `SceneView` applies in reverse for hit-
/// test. Mirrors the inverse path: viewport_inv on the screen point,
/// then node_inv on the scene point. Forward = node_tx on local then
/// viewport on scene.
fn forward(
    viewport: Affine,
    scene_local: openapp_geo::space::Point<openapp_geo::space::Local>,
) -> openapp_geo::space::Point<openapp_geo::space::Local> {
    // node_transform is identity for these tests.
    viewport.transform_point(scene_local)
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=viewport-round-trip-hit-test
    #[test]
    fn hit_inside_rect_round_trips_through_viewport(
        // Rect that lives reasonably close to origin so float drift is
        // well-bounded across the zoom range.
        rx in -50.0_f32..50.0,
        ry in -50.0_f32..50.0,
        rw in 1.0_f32..200.0,
        rh in 1.0_f32..200.0,
        // Pan: a wide range (the framework supports arbitrary pan).
        dx in -1000.0_f32..1000.0,
        dy in -1000.0_f32..1000.0,
        // Zoom within the public-API-enforced range.
        zoom in (zoom_min() + 0.001)..(zoom_max() - 0.001),
        // Bias-from-edge: pick an interior point of the rect by
        // sampling each coordinate at a fractional offset INSIDE
        // (0.0, 1.0) — strictly excludes the boundary.
        u in 0.01_f32..0.99,
        v in 0.01_f32..0.99,
    ) {
        let (hit_inside, hit_outside) = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.push(RectNode::rect(rx, ry, rw, rh));
            // Pan + zoom viewport.
            view.set_viewport(
                Viewport::IDENTITY
                    .with_zoom(openapp_scene::Zoom::new(zoom))
                    .with_pan(openapp_geo::space::Point::new (  dx,  dy )),
            );

            // Pick an interior scene-local point.
            let scene_pt = openapp_geo::space::Point::new (
                 rx + u * rw,
                 ry + v * rh,
            );
            // Forward-transform into screen space.
            let screen_pt = forward(view.viewport_peek().to_affine(), scene_pt);
            let hit_in = view.hit_test_window_point(view.committed_point(screen_pt));

            // And a strictly-outside scene point (1.5 units beyond
            // the far corner times rw scale; comfortably outside).
            let scene_out = openapp_geo::space::Point::new (
                 rx + rw + 1.0 + rw * 2.0,
                 ry + rh + 1.0 + rh * 2.0,
            );
            let screen_out = forward(view.viewport_peek().to_affine(), scene_out);
            let hit_out = view.hit_test_window_point(view.committed_point(screen_out));

            (hit_in, hit_out)
        });
        prop_assert_eq!(hit_inside, Some(0));
        prop_assert_eq!(hit_outside, None);
    }
}

/// PLAN §8.5 #1 boundary + degenerate semantics — deterministic
/// witnesses the proptest above CANNOT reach.
///
/// The proptest only samples the STRICT interior (`u, v in 0.01..0.99`)
/// and a far-outside point, under non-singular uniform viewports
/// (`zoom in (zoom_min()+.001, zoom_max()-.001)`). The exact right/bottom
/// edge is never sampled, so flipping `Rect::contains` from half-open
/// (`p.x < origin.x + width`, rect.rs:79,81) to closed (`<=`) leaves
/// every `prop_assert_eq` GREEN; and a singular per-node transform is
/// never constructed, so the `None => continue` skip in
/// `hit_test_window_point` (scene_view.rs:286-290) is never exercised.
///
/// These deterministic witnesses pin both documented contracts:
///
/// 1. **Half-open hit-test value contract** (ARCHITECTURE.md §10.2 +
///    rect.rs:77-82: top/left INCLUSIVE, bottom/right EXCLUSIVE). The
///    right-edge `== None` assertion FAILS under a closed-`contains`
///    perturbation; the bare round-trip proptest stays green.
/// 2. **Per-node singular transform is SKIPPED, not panicked**
///    (scene_view.rs:286-290: `node.scene_transform().invert()` is
///    `None` for a zero-determinant transform → `continue`). Removing
///    that guard would make the code `invert().unwrap()` and panic on
///    the degenerate node; this witness pins the skip.
#[test]
fn hit_test_boundary_and_degenerate_semantics() {
    // ── (1) Half-open edge witness — identity viewport ───────────
    let (tl, right_edge, bottom_edge, just_inside, far) = on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0));
        // Identity viewport: screen point == scene point.
        view.set_viewport(Viewport::IDENTITY);
        (
            // Top-left corner is INCLUDED.
            view.hit_test_window_point(openapp_geo::space::Point::new(0.0, 0.0)),
            // Right edge x == 10 (== origin.x + width) is EXCLUDED.
            view.hit_test_window_point(openapp_geo::space::Point::new(10.0, 5.0)),
            // Bottom edge y == 10 (== origin.y + height) is EXCLUDED.
            view.hit_test_window_point(openapp_geo::space::Point::new(5.0, 10.0)),
            // A point just inside the half-open rect IS hit.
            view.hit_test_window_point(openapp_geo::space::Point::new(9.999, 5.0)),
            // Far outside.
            view.hit_test_window_point(openapp_geo::space::Point::new(100.0, 100.0)),
        )
    });
    assert_eq!(
        tl,
        Some(0),
        "[PLAN §8.5 #1] top-left corner (0,0) MUST hit — half-open \
         Rect::contains includes the top/left edge (rect.rs:78,80)."
    );
    assert_eq!(
        right_edge, None,
        "[PLAN §8.5 #1] right edge x==10 (==origin.x+width) MUST NOT hit \
         — Rect::contains is HALF-OPEN, right edge EXCLUSIVE \
         (rect.rs:79). A closed `<=` contains would return Some(0) and \
         FAIL this — the boundary case the interior-only proptest cannot \
         reach."
    );
    assert_eq!(
        bottom_edge, None,
        "[PLAN §8.5 #1] bottom edge y==10 (==origin.y+height) MUST NOT \
         hit — half-open contains, bottom edge EXCLUSIVE (rect.rs:81)."
    );
    assert_eq!(
        just_inside,
        Some(0),
        "[PLAN §8.5 #1] a point just inside the half-open rect MUST hit."
    );
    assert_eq!(
        far, None,
        "[PLAN §8.5 #1] a far-outside point MUST NOT hit."
    );

    // ── (2) Per-node singular transform witness ──────────────────
    //
    // A node with a zero-determinant `scene_transform` (here
    // `Affine::scale(0.0, 1.0)`: det = 0*1 - 0*0 = 0, |det| <= EPSILON,
    // so `invert()` is None) is DEGENERATE. `hit_test_window_point`
    // SKIPS it (`None => continue`, scene_view.rs:290) rather than
    // panicking. Identity viewport so the screen point maps straight to
    // scene space. With the skip removed, the code would
    // `invert().unwrap()` and panic — so a clean `None` return both
    // pins the skip AND proves no panic occurred.
    let singular_hit = on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0).with_transform(Affine::scale(0.0, 1.0)));
        view.set_viewport(Viewport::IDENTITY);
        view.hit_test_window_point(openapp_geo::space::Point::new(5.0, 5.0))
    });
    assert_eq!(
        singular_hit, None,
        "[scene_view.rs:286-290] a node with a singular (zero-\
         determinant) scene_transform MUST be SKIPPED by \
         hit_test_window_point (returns None), NOT panic via \
         invert().unwrap(). Removing the `None => continue` guard makes \
         this panic; a non-degenerate path would mis-route the hit."
    );
}
