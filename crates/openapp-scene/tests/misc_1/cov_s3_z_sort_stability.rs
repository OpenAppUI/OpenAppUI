//! §3.3 ROBUSTNESS — the z-sort permutation is a STABLE sort by
//! `z_index()`, and paint (forward iter) + hit-test (reverse iter) walk
//! the SAME permutation (PLAN §8.5 #2 ship-gate, `scene_view.rs:301-314`).
//!
//! # Contracts under test
//!
//! 1. **Stable tie-break.** Nodes with equal `z_index` preserve
//!    DECLARATION order. Consequently, among the topmost-z nodes that
//!    all cover a point, hit-test (which walks `cache.iter().rev()`)
//!    returns the LAST-declared one with the max z. The shipped
//!    `higher_z_wins_overlap_hit_test` unit test pins a single 2-node
//!    case + a re-sort frame; this file fuzzes arbitrary z-value
//!    multisets with many ties and arbitrary stacking.
//!
//! 2. **Top-down hit-test = highest z wins.** Over a random stack of
//!    fully-overlapping nodes, the hit index is exactly the node the
//!    stable sort places last (highest z, latest declaration on a tie).
//!
//! 3. **Cache invalidation across frames.** `set_nodes` clears the
//!    cache; the next hit-test re-sorts. Repeated `set_nodes` with
//!    different z-multisets must each produce the correct winner.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
use openapp_scene::SceneView;
use proptest::prelude::*;

/// Reference oracle: given the z-values in declaration order, the index
/// the stable top-down hit-test must return for a point covered by ALL
/// nodes. That is the LAST index achieving the maximum z (stable sort
/// ascending → reverse walk visits the highest-z, latest-declared first).
fn expected_winner(zs: &[i32]) -> usize {
    let max = *zs.iter().max().unwrap();
    // Last index with the max z.
    zs.iter()
        .enumerate()
        .rev()
        .find(|&(_, &z)| z == max)
        .map(|(i, _)| i)
        .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=stable-z-sort-topmost-hit
    /// Over a random stack of fully-overlapping nodes with arbitrary
    /// z-values (many ties), the top-down hit returns the stable-sort
    /// winner: the last-declared node achieving the maximum z.
    #[test]
    fn topmost_hit_is_stable_sort_winner(
        // z-values constrained to a small range so ties are FREQUENT.
        zs in prop::collection::vec(-3_i32..=3, 1..20),
    ) {
        let want = expected_winner(&zs);
        let got = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            // All nodes cover the SAME rect so every node is a candidate
            // for the hit point (25,25).
            for &z in &zs {
                view.push(RectNode::rect(0.0, 0.0, 50.0, 50.0).with_z(z));
            }
            view.hit_test_window_point(openapp_geo::space::Point::new (  25.0,  25.0 ))
        });
        prop_assert_eq!(
            got,
            Some(want),
            "top-down hit must return the last-declared node with the max z \
             (stable sort): z-values implied winner index {}",
            want
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=set-nodes-reinvalidates-z-cache
    /// `set_nodes` invalidates the z-sort cache; the next hit-test on a
    /// DIFFERENT z-multiset returns the new winner. Two successive
    /// node-sets, each with its own oracle.
    #[test]
    fn set_nodes_reinvalidates_z_cache_across_frames(
        zs_a in prop::collection::vec(-3_i32..=3, 1..12),
        zs_b in prop::collection::vec(-3_i32..=3, 1..12),
    ) {
        let want_a = expected_winner(&zs_a);
        let want_b = expected_winner(&zs_b);
        let (got_a, got_b) = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            for &z in &zs_a {
                view.push(RectNode::rect(0.0, 0.0, 50.0, 50.0).with_z(z));
            }
            let a = view.hit_test_window_point(openapp_geo::space::Point::new (  25.0,  25.0 ));

            // Frame 2: replace the whole node set; cache must re-sort.
            let nodes_b: Vec<RectNode> = zs_b
                .iter()
                .map(|&z| RectNode::rect(0.0, 0.0, 50.0, 50.0).with_z(z))
                .collect();
            view.set_nodes(nodes_b);
            let b = view.hit_test_window_point(openapp_geo::space::Point::new (  25.0,  25.0 ));
            (a, b)
        });
        prop_assert_eq!(got_a, Some(want_a), "frame 1 winner");
        prop_assert_eq!(got_b, Some(want_b), "frame 2 winner (after set_nodes re-sort)");
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=partial-overlap-z-respected
    /// Partial-overlap stacking: a high-z node that does NOT cover the
    /// probe point must be passed over in favor of the highest-z node
    /// that DOES cover it. Pins that hit-test consults `scene_hit_test`,
    /// not merely the topmost cache entry.
    #[test]
    fn highest_covering_node_wins_over_higher_non_covering(
        // Lower node: large, covers the probe. Upper node: small, offset
        // so it does NOT cover the probe, but has a HIGHER z.
        upper_z in 1_i32..10,
    ) {
        // Probe at (5,5). Lower covers [0,50)². Upper covers [30,40)² —
        // higher z but does not contain (5,5).
        let got = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.push(RectNode::rect(0.0, 0.0, 50.0, 50.0).with_z(0));      // index 0, covers
            view.push(RectNode::rect(30.0, 30.0, 10.0, 10.0).with_z(upper_z)); // index 1, higher z, misses
            view.hit_test_window_point(openapp_geo::space::Point::new (  5.0,  5.0 ))
        });
        prop_assert_eq!(
            got,
            Some(0),
            "the higher-z node does not cover (5,5); the lower covering node \
             (index 0) must win"
        );
    }
}

/// Interior z changes must be observed without replacing the node list, and
/// equal keys must still use declaration order after those changes.
#[test]
fn interior_z_changes_refresh_the_order_and_preserve_ties() {
    on_main(|| {
        use openapp_geo::space::{Committed, Local, Rect};
        use openapp_scene::SceneNode;
        use openapp_widget::{LocalPaintCtx, PaintCtx, Renderable, Widget};
        use std::{cell::Cell, rc::Rc};
        struct LiveNode {
            z: Rc<Cell<i32>>,
        }
        impl Renderable for LiveNode {
            fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
        }
        impl Widget for LiveNode {
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
        }
        impl SceneNode for LiveNode {
            fn scene_bounds(&self) -> Rect<Local> {
                Rect::new(0., 0., 50., 50.)
            }
            fn z_index(&self) -> i32 {
                self.z.get()
            }
            fn paint_scene(&self, _: &mut LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
        }
        let first = Rc::new(Cell::new(0));
        let second = Rc::new(Cell::new(1));
        let view = crate::common::SceneFixture::new(
            SceneView::with_nodes(vec![
                LiveNode { z: first.clone() },
                LiveNode { z: second.clone() },
            ]),
            Rect::new(0., 0., 100., 100.),
        );
        let point = openapp_geo::space::Point::new(5., 5.);
        assert_eq!(view.hit_test_window_point(point), Some(1));
        first.set(2);
        assert_eq!(view.hit_test_window_point(point), Some(0));
        second.set(2);
        assert_eq!(view.hit_test_window_point(point), Some(1));
        first.set(i32::MIN);
        second.set(i32::MAX);
        assert_eq!(view.hit_test_window_point(point), Some(1));
    });
}
