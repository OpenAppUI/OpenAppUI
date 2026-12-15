//! §3.3 ROBUSTNESS — degenerate cardinality (n=0, n=1) edge cases for
//! `SceneView`: empty views hit-test to `None` and paint to a no-op;
//! single-node views behave like a bare rect; `node_count` tracks the
//! buffer across the whole lifecycle (arena registration is a no-op
//! under the canvas contract — the inline buffer is never drained).
//!
//! Every shipped test constructs a view with ≥1 node and never paints
//! an empty view. These edges are where off-by-one / empty-iterator
//! mistakes hide (an empty `z_sort_cache` walk, a `nodes.get(0)` on an
//! empty buffer, a `refresh_z_sort` that mis-handles `n == 0`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
use openapp_scene::{SceneView, Viewport};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=empty-view-hit-test-none
    /// An empty SceneView hit-tests every point to `None`, under any
    /// viewport (pan/zoom). No panic on the empty `z_sort_cache` walk.
    #[test]
    fn empty_view_hit_tests_to_none(
        px in -1000.0_f32..1000.0,
        py in -1000.0_f32..1000.0,
        zoom in 0.1_f32..10.0,
        dx in -500.0_f32..500.0,
        dy in -500.0_f32..500.0,
    ) {
        let hit = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.set_viewport(Viewport::IDENTITY.with_zoom(openapp_scene::Zoom::new(zoom)).with_pan(openapp_geo::space::Point::new (  dx,  dy )));
            view.hit_test_window_point(openapp_geo::space::Point::new (  px,  py ))
        });
        prop_assert_eq!(hit, None, "an empty SceneView hits nothing");
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=single-node-matches-bare-rect
    /// A single-node view (identity viewport, identity transform)
    /// hit-tests EXACTLY the half-open rect: inside → Some(0), outside →
    /// None. Cross-checked against the geo `Rect::contains` oracle for a
    /// random rect + random probe.
    #[test]
    fn single_node_matches_rect_contains_oracle(
        rx in -50.0_f32..50.0,
        ry in -50.0_f32..50.0,
        rw in 1.0_f32..100.0,
        rh in 1.0_f32..100.0,
        px in -150.0_f32..150.0,
        py in -150.0_f32..150.0,
    ) {
        use openapp_geo::Rect;
        let oracle = Rect::new(rx, ry, rw, rh).contains(openapp_geo::space::Point::new (  px,  py ));
        let hit = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.push(RectNode::rect(rx, ry, rw, rh));
            view.hit_test_window_point(openapp_geo::space::Point::new (  px,  py ))
        });
        if oracle {
            prop_assert_eq!(hit, Some(0), "point inside the rect must hit index 0");
        } else {
            prop_assert_eq!(hit, None, "point outside the rect must miss");
        }
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=node-count-tracks-pushes
    /// `node_count` equals the number of pushed nodes (pre-registration).
    #[test]
    fn node_count_tracks_pushes(count in 0_usize..40) {
        let got = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            for _ in 0..count {
                view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0));
            }
            view.node_count()
        });
        prop_assert_eq!(got, count);
    }
}

// ── Deterministic edge witnesses (cardinality boundaries) ─────────────

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=edge-witness; mechanism=empty-view-paint-is-noop
/// Painting an EMPTY SceneView over a real Skia surface is a no-op: the
/// pre-cleared white backdrop is untouched (no node draws, no panic on
/// the empty cache walk). Driven through `paint_scene_to_rgba` (the same
/// real-Skia probe the shipped pixel witnesses use). macOS-only because
/// the probe links the Skia raster backend.
#[test]
fn empty_view_paint_leaves_backdrop_untouched() {
    use common::{paint_scene_to_rgba, rgb_within, sample};
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        let buf = paint_scene_to_rgba(&view, 40, 40);
        // Every sampled pixel stays the pre-cleared white backdrop.
        for &(x, y) in &[(0u32, 0u32), (20, 20), (39, 39), (10, 30)] {
            let px = sample(&buf, x, y);
            assert!(
                rgb_within(px, [0xFF, 0xFF, 0xFF, 0xFF], 1),
                "empty SceneView paint must leave ({x},{y}) the white backdrop; got {px:?}"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=edge-witness; mechanism=node-count-survives-registration
/// `node_count` is unchanged by arena registration — the canvas
/// contract: `register_children` is a no-op, the inline buffer is the
/// sole node store, and no drained/second shape exists. (The historical
/// drain shape panicked on post-registration `push`/`set_nodes`; the
/// behavioral witnesses for the collapsed contract live in
/// `behav_scene_view_post_registration_edit.rs`.)
#[test]
fn node_count_survives_registration() {
    use openapp_widget::{Widget, WidgetArena};
    let count = on_main(|| {
        let mut view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0));
        view.push(RectNode::rect(20.0, 20.0, 10.0, 10.0));
        view.push(RectNode::rect(40.0, 40.0, 10.0, 10.0));
        let mut arena = WidgetArena::new();
        view.register_children(&mut arena);
        view.node_count()
    });
    assert_eq!(
        count, 3,
        "registration must not change node_count (inline buffer never drained)"
    );
}
