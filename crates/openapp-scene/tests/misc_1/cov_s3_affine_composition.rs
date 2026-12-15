//! §3.3 ROBUSTNESS — `SceneView::hit_test_window_point` forward/inverse
//! composition round-trip under RANDOM affine viewport + per-node
//! transforms (translation + uniform/anisotropic scale + rotation +
//! shear), random pan, and random interior sample points.
//!
//! # Why this file (breadth, not the PR#14 RED gap)
//!
//! The shipped proptests
//! (`scene_hit_test_viewport_proptest.rs`,
//! `scene_transform_round_trip_proptest.rs`) only ever feed
//! TRANSLATION-only or UNIFORM-SCALE-only per-node transforms, and a
//! uniform pan+scale viewport. The HIT-TEST path inverts the FULL
//! per-node `Affine` (`scene_view.rs:286`), so it is provably correct
//! under rotation + shear + anisotropy too — but no test exercises
//! that. This file closes that breadth gap with a single round-trip
//! invariant over the full affine group:
//!
//!   For any non-singular per-node transform `nt`, any non-singular
//!   viewport `vp`, and any point `local` strictly inside the node's
//!   scene-local bounds, the screen point
//!     screen = (vp ∘ nt).transform_point(local)
//!   MUST hit-test back to that node.
//!
//! This is the INVERSE leg of the §10.3 compose. It catches a dropped
//! `node_tx` from the hit-test compose, a viewport/node swap in the
//! hit-test compose, or a sign error in `Affine::invert`'s
//! linear-inverse / translation-inverse terms — independent of the
//! paint path.
//!
//! # Relationship to the KNOWN PR#14 paint-vs-hit-test bug
//!
//! The PR#14 bug lives in the PAINT path (`scene_view.rs:404-420`
//! applies only the node-transform TRANSLATION via
//! `painter.translate(nt[4], nt[5])`, dropping the node's linear part).
//! This file drives ONLY `hit_test_window_point` — it does NOT paint —
//! so it is independent of the paint bug and stays GREEN.

#![forbid(unsafe_code)]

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

/// Build a per-node `Affine` from primitive components: a rotation, an
/// anisotropic scale, a shear, and a translation, composed in a fixed
/// order. The composition is `translate ∘ shear ∘ scale ∘ rotate`,
/// which spans a broad, generically-non-singular slice of the affine
/// group. The caller is responsible for keeping the scale factors away
/// from zero so the result is invertible.
fn node_affine(theta: f32, sx: f32, sy: f32, shear: f32, tx: f32, ty: f32) -> Affine {
    let rotate = Affine::rotate(theta);
    let scale = Affine::scale(sx, sy);
    let shear_m = Affine::from_array([1.0, 0.0, shear, 1.0, 0.0, 0.0]);
    let translate = Affine::translate(tx, ty);
    translate.compose(shear_m).compose(scale).compose(rotate)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=full-affine-hit-test-inverse-round-trip
    /// Round-trip: a strictly-interior node-local point forward-composed
    /// through `vp ∘ nt` must hit-test back to the node, for ARBITRARY
    /// non-singular `nt` (rotation + anisotropic scale + shear +
    /// translation) under a uniform pan+zoom viewport.
    #[test]
    fn interior_point_round_trips_under_full_affine_node_transform(
        rw in 8.0_f32..60.0,
        rh in 8.0_f32..60.0,
        // Per-node transform components. Scale factors bounded away from
        // 0 (|s| in [0.4, 4.0], either sign) so `nt` is non-singular.
        theta in -std::f32::consts::PI..std::f32::consts::PI,
        sx_mag in 0.4_f32..4.0,
        sy_mag in 0.4_f32..4.0,
        sx_neg in any::<bool>(),
        sy_neg in any::<bool>(),
        shear in -1.5_f32..1.5,
        ntx in -150.0_f32..150.0,
        nty in -150.0_f32..150.0,
        // Viewport pan + uniform zoom (public-API shape).
        vtx in -400.0_f32..400.0,
        vty in -400.0_f32..400.0,
        zoom in (zoom_min() + 0.05)..(zoom_max() - 0.05),
        // Bias well into the interior so float drift never crosses the
        // half-open boundary after the inverse round-trip.
        u in 0.15_f32..0.85,
        v in 0.15_f32..0.85,
    ) {
        let sx = if sx_neg { -sx_mag } else { sx_mag };
        let sy = if sy_neg { -sy_mag } else { sy_mag };
        let nt = node_affine(theta, sx, sy, shear, ntx, nty);

        // Pre-flight: ensure the composed node transform is genuinely
        // invertible (det away from EPSILON). If a pathological
        // component combination produced a near-singular matrix, skip —
        // the SUT's documented contract is to SKIP singular nodes, not
        // to round-trip them.
        prop_assume!(nt.invert().is_some());

        let hit = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.push(RectNode::rect(0.0, 0.0, rw, rh).with_transform(nt));
            let vp = Viewport::IDENTITY
                .with_zoom(openapp_scene::Zoom::new(zoom))
                .with_pan(Point::new (  vtx,  vty ));
            view.set_viewport(vp);

            // Interior node-local point.
            let local = Point::new (  u * rw,  v * rh );
            // Forward compose EXACTLY as §10.3 specifies: viewport ∘ node.
            let screen = view.viewport_peek().to_affine().compose(nt).transform_point(local);
            view.hit_test_window_point(screen)
        });
        prop_assert_eq!(
            hit,
            Some(0),
            "an interior point forward-composed through vp∘nt must hit-test \
             back to the node for ANY non-singular node transform (rotation \
             + anisotropic scale + shear + translation)"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=exterior-point-misses-under-full-affine
    /// The contrapositive: a point that is forward-composed from a
    /// scene-local position FAR outside the node bounds must NOT hit the
    /// node. Guards against an over-permissive hit-test (e.g. a node
    /// transform dropped from the compose so the whole plane "hits").
    #[test]
    fn exterior_point_misses_under_full_affine_node_transform(
        rw in 8.0_f32..60.0,
        rh in 8.0_f32..60.0,
        theta in -std::f32::consts::PI..std::f32::consts::PI,
        sx_mag in 0.5_f32..3.0,
        sy_mag in 0.5_f32..3.0,
        shear in -1.0_f32..1.0,
        ntx in -100.0_f32..100.0,
        nty in -100.0_f32..100.0,
        vtx in -300.0_f32..300.0,
        vty in -300.0_f32..300.0,
        zoom in (zoom_min() + 0.1)..(zoom_max() - 0.1),
    ) {
        let nt = node_affine(theta, sx_mag, sy_mag, shear, ntx, nty);
        prop_assume!(nt.invert().is_some());

        let hit = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.push(RectNode::rect(0.0, 0.0, rw, rh).with_transform(nt));
            let vp = Viewport::IDENTITY
                .with_zoom(openapp_scene::Zoom::new(zoom))
                .with_pan(Point::new (  vtx,  vty ));
            view.set_viewport(vp);

            // A node-local point well past the far corner (3× the
            // dimension beyond, plus a constant margin) maps to a scene
            // position comfortably outside the rect regardless of the
            // transform's orientation.
            let local = Point::new (
                 rw + 3.0 * rw + 50.0,
                 rh + 3.0 * rh + 50.0,
            );
            let screen = view.viewport_peek().to_affine().compose(nt).transform_point(local);
            view.hit_test_window_point(screen)
        });
        prop_assert_eq!(
            hit,
            None,
            "a node-local point far outside the rect bounds must NOT hit the \
             node after forward compose + inverse hit-test"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=viewport-screen-point-round-trip-full-similarity
    /// Viewport-only round trip over the FULL 4-DOF similarity space —
    /// random zoom (in-band), pan, AND rotation — with an identity-
    /// transform node. This drives the viewport-inverse leg
    /// (`Viewport::screen_to_scene` via `SceneView::hit_test_window_point`)
    /// across the entire space a [`Viewport`] can represent, including the
    /// rotation DOF the old pan+zoom helpers couldn't reach. (The previous
    /// version fed an arbitrary *anisotropic* `Affine` to exercise the
    /// clamp's read-back; anisotropy is now unrepresentable, so this
    /// instead covers the conformal-but-rotated case directly.)
    #[test]
    fn full_similarity_viewport_screen_point_round_trips(
        rx in -40.0_f32..40.0,
        ry in -40.0_f32..40.0,
        rw in 10.0_f32..80.0,
        rh in 10.0_f32..80.0,
        zoom in (zoom_min() + 0.1)..(zoom_max() - 0.1),
        rot in -std::f32::consts::PI..std::f32::consts::PI,
        e in -200.0_f32..200.0,
        f in -200.0_f32..200.0,
        u in 0.2_f32..0.8,
        v in 0.2_f32..0.8,
    ) {
        let (hit, far) = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.push(RectNode::rect(rx, ry, rw, rh));
            view.set_viewport(
                Viewport::IDENTITY
                    .with_zoom(openapp_scene::Zoom::new(zoom))
                    .with_rotation(rot)
                    .with_pan(Point::new (  e,  f )),
            );

            let scene = Point::new (  rx + u * rw,  ry + v * rh );
            let screen = view.viewport_peek().to_affine().transform_point(scene);
            let hit = view.hit_test_window_point(screen);

            let scene_far = Point::new (
                 rx + rw + 5.0 + rw * 3.0,
                 ry + rh + 5.0 + rh * 3.0,
            );
            let screen_far = view.viewport_peek().to_affine().transform_point(scene_far);
            let far = view.hit_test_window_point(screen_far);
            (hit, far)
        });
        prop_assert_eq!(hit, Some(0), "interior scene point round-trips through the similarity viewport");
        prop_assert_eq!(far, None, "far-outside scene point misses through the similarity viewport");
    }
}
