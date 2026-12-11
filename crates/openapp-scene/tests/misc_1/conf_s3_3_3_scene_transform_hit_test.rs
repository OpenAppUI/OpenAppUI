//! CONFORMANCE — `docs/ARCHITECTURE.md` §3.3 (SceneNode) — `scene_transform()`
//! default + HIT-TEST application.
//!
//! §3.3 L567-571 asserts:
//!
//! > Affine transform applied during paint and hit-test. Unlike
//! > `Widget::transform` (restricted to identity in v0.1 ...), SceneView
//! > owns transform-aware hit-testing internally, so node transforms are
//! > fully supported.
//! > fn scene_transform(&self) -> Affine { Affine::IDENTITY }
//!
//! Also §10.3 L4281-4282: "Fully supported inside SceneView (transform-
//! aware hit testing)".
//!
//! Two CONFORMANT (GREEN) pins (the HIT-TEST half of "applied during paint
//! AND hit-test" — the code DOES invert the full node transform at
//! hit-test time, scene_view.rs:286-293):
//!
//!  1. DEFAULT scene_transform is `Affine::IDENTITY`.
//!
//!  2. FULL-AFFINE hit-test — a node with a NON-translation transform
//!     (a 2× scale) is correctly hit-tested: a screen point that maps
//!     (via the inverse node transform) INTO the node's scene_bounds HITS,
//!     and a point that maps OUTSIDE misses. A hit-test that dropped the
//!     scale (applied only the translation) would route the wrong points.
//!
//! The PAINT half of the same "fully supported" claim is pinned RED
//! separately in `conf_s3_3_3_scene_transform_paint.rs`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
use openapp_geo::space::Point;
use openapp_geo::Affine;
use openapp_scene::{SceneNode, SceneView};

// CONFORMANCE §3.3 L571 — scene_transform default is Affine::IDENTITY.
#[test]
fn scene_transform_default_is_identity() {
    let node = RectNode::rect(0.0, 0.0, 10.0, 10.0); // no .with_transform
    assert!(
        node.scene_transform().is_identity(),
        "§3.3 L571: scene_transform default must be Affine::IDENTITY, got {:?}.",
        node.scene_transform().as_array()
    );
}

// CONFORMANCE §3.3 L567-570 / §10.3 L4281 — FULL affine honored at HIT-TEST.
#[test]
fn scene_transform_full_affine_is_applied_at_hit_test() {
    on_main(|| {
        // Node: scene_bounds rect(0,0,10,10), transform = scale(2,2).
        // The transform maps scene-local point p → 2·p in scene space.
        // A scene-local point inside bounds (e.g. (5,5)) maps to scene
        // (10,10); so a SCREEN/scene point (10,10) inverse-maps back to
        // local (5,5) which IS inside bounds → HIT.
        //
        // Identity viewport, so screen == scene space.
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0).with_transform(Affine::scale(2.0, 2.0)));

        // (10,10) inverse-scales to local (5,5) ∈ rect(0,0,10,10) → HIT.
        assert_eq!(
            view.hit_test_window_point(Point::new(10.0, 10.0)),
            Some(0),
            "§3.3 L567-570: hit-test must invert the FULL scene_transform (2× scale); \
             screen (10,10) → local (5,5) is inside scene_bounds and must HIT."
        );

        // (30,30) inverse-scales to local (15,15) — OUTSIDE rect(0,0,10,10)
        // (which is half-open [0,10)) → MISS. A hit-test that dropped the
        // scale would treat (30,30) as local (30,30) — also a miss — so we
        // need the discriminating point below.
        assert_eq!(
            view.hit_test_window_point(Point::new(30.0, 30.0)),
            None,
            "§3.3 L567-570: screen (30,30) → local (15,15) is outside scene_bounds → MISS."
        );

        // DISCRIMINATING point (18,18): with the full 2× scale it inverse-
        // maps to local (9,9) ∈ rect(0,0,10,10) → HIT. A hit-test that
        // DROPPED the scale (treated the transform as identity/translation-
        // only) would inverse-map (18,18) → local (18,18) which is OUTSIDE
        // the rect → MISS. So a HIT here proves the SCALE component is
        // honored, not just translation.
        assert_eq!(
            view.hit_test_window_point(Point::new(18.0, 18.0)),
            Some(0),
            "§3.3 L567-570: screen (18,18) → local (9,9) under the FULL 2× scale is inside \
             scene_bounds → HIT. A scale-dropping hit-test would inverse-map to (18,18) \
             (outside) and MISS — this point proves the linear part is applied."
        );
    });
}
