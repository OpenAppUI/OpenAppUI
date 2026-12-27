//! **Post-registration node-set edits work — the canvas contract.**
//!
//! `SceneView<N>` is a CANVAS: a leaf at the arena layer (the
//! `ListView`/`Tree`/`VirtualList` idiom) whose inline `Vec<N>` buffer is
//! the sole, permanent node store. Arena registration must NOT change the
//! widget's behavior: `set_nodes` / `push` keep working, paint keeps
//! rendering the inline buffer under the viewport transform, and the
//! arena gains ZERO nodes per scene node.
//!
//! Pre-fix, `Widget::register_children` DRAINED the inline buffer into
//! the arena (`insert_dyn` per node), leaving a second, broken shape:
//! `set_nodes`/`push` PANICKED ("post-arena-registration"), the inline
//! paint/hit-test walked an empty buffer, and the runtime painted the
//! drained nodes at their layout rects with no viewport/z-order/cull.
//! These witnesses pin the collapse of that two-shape design — they are
//! RED at the drain-shape HEAD and green only when the inline buffer
//! survives registration.
//!
//! # Observables (band-aid-immune)
//!
//! - REAL-Skia pixel readback via `common::paint_scene_to_rgba` (the
//!   P4.9.10 probe): the post-registration `set_nodes` re-render is
//!   asserted on actual framebuffer bytes, not on `node_count`.
//! - `hit_test_window_point` for the `push` arm (the same permutation
//!   paint walks — PLAN §8.5 #2).
//! - `Widget::children` emptiness for the leaf contract (the exact
//!   assertion `ListView` documents at `list_view.rs:495`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_scene_to_rgba, rgb_within, sample, RectNode};
use openapp_geo::space::Point;
use openapp_geo::WidgetId;
use openapp_paint::Color;
use openapp_scene::SceneView;
use openapp_widget::{Widget, WidgetArena};

const RED: [u8; 4] = [0xFF, 0x00, 0x00, 0xFF];
const BLUE: [u8; 4] = [0x00, 0x00, 0xFF, 0xFF];
const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

/// Drive arena registration the way the runtime does (insert_dyn calls
/// `register_children`), but keep ownership of the view so the test can
/// keep editing + painting it (the `cov_s3_mutant_kills.rs:246` idiom).
fn register(view: &mut SceneView<RectNode>) -> WidgetArena {
    let mut arena = WidgetArena::new();
    view.register_children(&mut arena);
    arena
}

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=behavioral-witness; mechanism=post-registration-set_nodes-rerenders-pixels
/// `set_nodes` AFTER arena registration must (a) not panic and (b) take
/// effect: the next paint renders the NEW node set — old node's pixels
/// gone, new node's pixels present — verified on a real Skia framebuffer.
#[test]
fn set_nodes_after_registration_rerenders_new_nodes() {
    on_main(|| {
        let mut view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Frame 1 content: a red rect at (5,5)-(25,25).
        view.push(RectNode::rect(5.0, 5.0, 20.0, 20.0));
        let _arena = register(&mut view);

        // Sanity: frame 1 paints the red node (the canvas contract —
        // registration must not blank the inline render path).
        let buf = paint_scene_to_rgba(&view, 60, 60);
        assert!(
            rgb_within(sample(&buf, 10, 10), RED, 1),
            "post-registration paint must still render the inline buffer; \
             (10,10) should be the red node, got {:?}",
            sample(&buf, 10, 10)
        );

        // THE EDIT: replace the node set post-registration. Pre-fix this
        // panics ("post-arena-registration"); post-fix it must just work.
        view.set_nodes(vec![
            RectNode::rect(35.0, 35.0, 20.0, 20.0).with_color(Color::rgba(0x00, 0x00, 0xFF, 0xFF))
        ]);

        // Frame 2: the OLD red node is gone, the NEW blue node renders.
        let buf = paint_scene_to_rgba(&view, 60, 60);
        assert!(
            rgb_within(sample(&buf, 10, 10), WHITE, 1),
            "after set_nodes the old red node must be gone at (10,10); got {:?}",
            sample(&buf, 10, 10)
        );
        assert!(
            rgb_within(sample(&buf, 45, 45), BLUE, 1),
            "after set_nodes the new blue node must render at (45,45); got {:?}",
            sample(&buf, 45, 45)
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=behavioral-witness; mechanism=post-registration-push-appends-and-hits
/// `push` AFTER arena registration must append to the live node set: the
/// pushed node is hit-testable (and therefore paintable — same z-sort
/// permutation, PLAN §8.5 #2) on the next frame.
#[test]
fn push_after_registration_appends_to_live_node_set() {
    on_main(|| {
        let mut view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0));
        let _arena = register(&mut view);

        // Pre-fix this panics; post-fix the node joins the scene.
        view.push(RectNode::rect(50.0, 50.0, 10.0, 10.0));

        assert_eq!(view.node_count(), 2, "push post-registration must append");
        assert_eq!(
            view.hit_test_window_point(Point::new(55.0, 55.0)),
            Some(1),
            "the post-registration pushed node must be hit-testable at its rect"
        );
        // The original node is still live too.
        assert_eq!(
            view.hit_test_window_point(Point::new(5.0, 5.0)),
            Some(0),
            "the pre-registration node must remain hit-testable"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=contract-pin; mechanism=scene-view-is-arena-leaf
/// The leaf-at-the-arena-layer contract (the `ListView`/`Tree` idiom):
/// registering a populated SceneView contributes ZERO arena nodes and
/// `Widget::children` stays empty — scene nodes are canvas content, not
/// arena citizens. (An embedded-interactive-widget host is the widget
/// tree's job — see `openapp-widgets`' `scene_embedded_caret_dispatch_seam.rs` for the
/// container-mounted witness of that capability.)
#[test]
fn registration_is_leaf_shaped_children_stay_empty() {
    on_main(|| {
        let mut view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0));
        view.push(RectNode::rect(20.0, 0.0, 10.0, 10.0));
        let _arena = register(&mut view);

        let mut out: Vec<WidgetId> = Vec::new();
        view.children(&mut out);
        assert!(
            out.is_empty(),
            "SceneView is a leaf at the arena layer: children() must stay \
             empty post-registration (scene nodes never enter the arena); \
             got {} ids",
            out.len()
        );
        // The inline buffer is untouched by registration.
        assert_eq!(
            view.node_count(),
            2,
            "registration must not drain the inline node buffer"
        );
    });
}
