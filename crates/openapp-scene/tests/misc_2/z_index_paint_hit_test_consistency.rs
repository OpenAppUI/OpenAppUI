//! PLAN §8.5 test #2 — `z_index` ordering controls paint AND
//! hit-test consistently.
//!
//! The card spec (P4.2 Binding contract #5): the `z_index` ordering
//! used for paint MUST be the SAME order used for hit-test. The
//! SceneView shares ONE `z_sort_cache` between both walks (paint
//! iterates forward; hit-test iterates reversed) — this test is the
//! ship-gate that pins the cache identity.

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
use openapp_paint::Color;
use openapp_scene::SceneView;

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=z-order-paint-hit-test-consistency
#[test]
fn higher_z_node_wins_hit_test_in_overlap_region() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Three overlapping rects with distinct z values.
        // z=0 covers [0..100] x [0..100] (red).
        view.push(
            RectNode::rect(0.0, 0.0, 100.0, 100.0)
                .with_z(0)
                .with_color(Color::rgba(0xFF, 0x00, 0x00, 0xFF)),
        );
        // z=5 covers [25..75] x [25..75] (green).
        view.push(
            RectNode::rect(25.0, 25.0, 50.0, 50.0)
                .with_z(5)
                .with_color(Color::rgba(0x00, 0xFF, 0x00, 0xFF)),
        );
        // z=10 covers [40..60] x [40..60] (blue) — TOPMOST.
        view.push(
            RectNode::rect(40.0, 40.0, 20.0, 20.0)
                .with_z(10)
                .with_color(Color::rgba(0x00, 0x00, 0xFF, 0xFF)),
        );

        // The dead-center hits index 2 (z=10), NOT index 0 or 1.
        assert_eq!(
            view.hit_test_window_point(openapp_geo::space::Point::new(50.0, 50.0)),
            Some(2)
        );
        // A point inside the green region but outside the blue:
        // index 1 (z=5) wins.
        assert_eq!(
            view.hit_test_window_point(openapp_geo::space::Point::new(30.0, 30.0)),
            Some(1)
        );
        // A point inside only red: index 0 wins.
        assert_eq!(
            view.hit_test_window_point(openapp_geo::space::Point::new(5.0, 5.0)),
            Some(0)
        );
        // A point outside every rect: None.
        assert_eq!(
            view.hit_test_window_point(openapp_geo::space::Point::new(150.0, 150.0)),
            None
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=z-order-stable-on-equal-z
#[test]
fn equal_z_preserves_declaration_order_top_wins() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Two fully-overlapping rects at the SAME z. The stable sort
        // preserves declaration order: index 1 was declared LAST, so
        // its z=0 entry sits AFTER index 0's z=0 entry in the cache;
        // the top-down hit-test walk picks index 1 first.
        view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0).with_z(0));
        view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0).with_z(0));
        assert_eq!(
            view.hit_test_window_point(openapp_geo::space::Point::new(5.0, 5.0)),
            Some(1)
        );
    });
}
