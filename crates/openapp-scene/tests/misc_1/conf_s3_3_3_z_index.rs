//! CONFORMANCE — `docs/ARCHITECTURE.md` §3.3 (SceneNode) — `z_index()`.
//!
//! §3.3 L564-565 asserts:
//!
//! > Z-order within the SceneView. Higher renders on top. Default 0.
//! > fn z_index(&self) -> i32 { 0 }
//!
//! And §3.3 L577 + §10.3 L4304 ("Sort nodes by z_index", "highest z_index
//! wins"): SceneView walks its nodes in z-order, painting bottom-up and
//! hit-testing top-down. Three CONFORMANT (GREEN) pins:
//!
//!  1. DEFAULT z_index is 0 — a node that does not override returns 0.
//!     (This is the one feature whose value is directly observable without
//!     a behavioral proxy: it's a pure trait-default getter.)
//!
//!  2. "Higher renders on top" — when two overlapping nodes have different
//!     z, the higher-z node's fill is the one painted at the overlap
//!     (real-Skia pixel readback).
//!
//!  3. "Higher hit-tests first" — at an overlap point, hit-test returns the
//!     index of the higher-z node.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_scene_to_rgba, rgb_within, sample, RectNode};
use openapp_paint::Color;
use openapp_scene::{SceneNode, SceneView};

const W: u32 = 64;
const H: u32 = 64;
const LOW: Color = Color::rgba(0xE0, 0x20, 0x20, 0xFF); // red, drawn first
const HIGH: Color = Color::rgba(0x20, 0x20, 0xE0, 0xFF); // blue, on top

// CONFORMANCE §3.3 L565 — z_index default value is 0.
#[test]
fn z_index_default_is_zero() {
    // RectNode::rect leaves z at the trait-default-equivalent 0; assert the
    // doc's literal default value via a node that does not set z.
    let node = RectNode::rect(0.0, 0.0, 10.0, 10.0);
    assert_eq!(
        SceneNode::z_index(&node),
        0,
        "§3.3 L565: z_index default must be 0."
    );
}

// CONFORMANCE §3.3 L565 — "Higher renders on top" (paint occlusion).
#[test]
fn higher_z_index_renders_on_top() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Two fully-overlapping rects at rect(10,10,30,30).
        // Declaration order: HIGH first, LOW second — so a stable z-sort
        // that ignored z and used declaration order would paint LOW last
        // (LOW on top). The doc says z wins: HIGH (z=10) must be on top.
        view.push(
            RectNode::rect(10.0, 10.0, 30.0, 30.0)
                .with_color(HIGH)
                .with_z(10),
        );
        view.push(
            RectNode::rect(10.0, 10.0, 30.0, 30.0)
                .with_color(LOW)
                .with_z(0),
        );

        let buf = paint_scene_to_rgba(&view, W, H);

        // At the overlap center (25,25), the HIGHER-z node's fill wins.
        let center = sample(&buf, 25, 25);
        assert!(
            rgb_within(center, [HIGH.r(), HIGH.g(), HIGH.b(), 0xFF], 3),
            "§3.3 L565: the higher-z node must render on top; overlap center (25,25) \
             should show the high-z fill {:?}, got {center:?}.",
            [HIGH.r(), HIGH.g(), HIGH.b()]
        );
    });
}

// CONFORMANCE §3.3 L565 / §10.3 — "Higher ... hit-tests first".
#[test]
fn higher_z_index_hit_tests_first() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // node 0: z=0, node 1: z=5 — fully overlapping.
        view.push(RectNode::rect(10.0, 10.0, 30.0, 30.0).with_z(0));
        view.push(RectNode::rect(10.0, 10.0, 30.0, 30.0).with_z(5));

        // At the overlap, the topmost (higher-z) node — index 1 — wins.
        assert_eq!(
            view.hit_test_window_point(openapp_geo::space::Point::new(25.0, 25.0)),
            Some(1),
            "§3.3 L565: hit-test must return the higher-z node at an overlap."
        );
    });
}
