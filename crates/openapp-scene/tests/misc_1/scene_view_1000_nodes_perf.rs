//! PLAN §8.5 test #3 — a `SceneView` with 1000 nodes does a bounded,
//! O(nodes) amount of work per pan frame and per paint frame (card `w5-67`
//! replaced its 60 fps / committed-baseline wall clocks with this).
//!
//! What a frame IS, pinned as work counted by the test node (`RectNode`'s
//! `z_index` / `scene_bounds` calls, see `common::take_node_calls`):
//!
//! - **exactly ONE z-sort per frame, one key read per node.** Every paint
//!   and hit test refreshes the permutation from live keys. Comparisons use
//!   the sampled keys, so `z_index` calls equal N, including on real paint.
//!   A second refresh or comparison-time key reads exceed this work budget.
//! - **one walk.** A paint frame cull-tests every node once (`scene_bounds`
//!   calls == N); a hit test walks top-down and stops at the hit (1 ..= N).

#[allow(unused_imports)]
use crate::common;

use common::paint_scene_to_rgba;
use common::{on_main, take_node_calls, RectNode};
use openapp_scene::SceneView;

const NODES: usize = 1000;

/// The 1000-node scene: small rects on a 32×32 grid, five z layers.
fn scene() -> crate::common::SceneFixture<RectNode> {
    let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
        SceneView::new(),
        openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
    );
    let mut idx: i32 = 0;
    for row in 0..32 {
        for col in 0..32 {
            if idx >= NODES as i32 {
                break;
            }
            let x = (col as f32) * 10.0;
            let y = (row as f32) * 10.0;
            view.push(RectNode::rect(x, y, 9.0, 9.0).with_z(idx % 5));
            idx += 1;
        }
    }
    assert_eq!(view.node_count(), NODES);
    view
}

/// One z-sort's key calls, measured in-process: the first hit test is one
/// refresh plus a walk, and the walk never reads `z_index`. The refresh
/// must sample exactly one key per node.
fn one_sort(view: &SceneView<RectNode>) -> u64 {
    let _ = take_node_calls();
    let _ = view.hit_test_window_point(openapp_geo::space::Point::new(0.0, 0.0));
    let (sort, _) = take_node_calls();
    assert_eq!(
        sort, NODES as u64,
        "each refresh reads each node z-index once"
    );
    sort
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=work-count; mechanism=1000-node pan + hit-test frames: each frame is exactly ONE z-sort (z_index key calls == one sort's, measured in-process) and a top-down hit walk of 1..=N scene_bounds reads (w5-67, replaced a 16 ms/frame wall clock)
#[test]
fn a_pan_frame_over_1000_nodes_is_one_sort_and_one_walk() {
    on_main(|| {
        let view = scene();
        let sort = one_sort(&view);
        for i in 0..60 {
            view.pan_by(1.0, 0.0);
            let p = openapp_geo::space::Point::new((i as f32) * 5.0, 50.0);
            let _ = view.hit_test_window_point(p);
            let (keys, visits) = take_node_calls();
            assert_eq!(
                keys, sort,
                "pan frame {i}: the frame did {keys} z-sort key calls; one sort is {sort} \
                 (v0.1 re-sorts once per hit test — more means a second sort)"
            );
            assert!(
                (1..=NODES as u64).contains(&visits),
                "pan frame {i}: the hit walk read {visits} node bounds (1..={NODES}: one \
                 top-down walk that stops at the hit)"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=work-count; mechanism=1000-node real-Skia PAINT frames through SceneView::paint: each frame is exactly ONE z-sort (key calls == one sort's) and cull-tests every node exactly once (scene_bounds reads == N) (w5-67, replaced a p99 against a committed toml baseline)
// Real-Skia paint — gated to the platform whose Skia raster backend the
// workspace ships.
#[test]
fn a_paint_frame_over_1000_nodes_is_one_sort_and_one_cull_per_node() {
    on_main(|| {
        let view = scene();
        let sort = one_sort(&view);
        for frame in 0..3 {
            let _ = paint_scene_to_rgba(&view, 400, 400);
            let (keys, visits) = take_node_calls();
            assert_eq!(
                keys, sort,
                "paint frame {frame}: {keys} z-sort key calls; one sort is {sort}"
            );
            assert_eq!(
                visits, NODES as u64,
                "paint frame {frame}: the paint walk read {visits} node bounds; it \
                 cull-tests each of the {NODES} nodes exactly once"
            );
        }
    });
}
