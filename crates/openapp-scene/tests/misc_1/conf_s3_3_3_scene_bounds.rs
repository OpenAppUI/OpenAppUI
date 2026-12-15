//! CONFORMANCE — `docs/ARCHITECTURE.md` §3.3 (SceneNode) — `scene_bounds()`.
//!
//! §3.3 L552-556 asserts the contract for `fn scene_bounds(&self) -> Rect`:
//!
//! > Bounds in scene-local coordinates. Distinct from `Widget::layout`
//! > because scene nodes don't participate in constraint-based layout —
//! > they declare their position explicitly. The SceneView calls this
//! > to position the node and pass `bounds` into `Widget::paint`.
//!
//! And §3.3 L577: "`SceneView<N: SceneNode>` walks its node list in
//! z-order, calls `node.paint(ctx, node.scene_bounds())`".
//!
//! This is a CONFORMANT (GREEN) pin: under the identity viewport, a node
//! whose `scene_bounds` is `rect(20,20,20,20)` MUST paint exactly at the
//! scene-local rect `[20..40]×[20..40]` (scene-local == screen pixels when
//! the viewport is identity), and NOT at the origin. The proof reads back
//! real Skia pixels (the `MockPainter` transform recorders are no-ops and
//! cannot witness placement — see common/mod.rs §"Why a direct-paint
//! probe"). The assertion is a genuine behavioral check of the doc
//! contract, not a rubber-stamp: it samples a point that is fill ONLY IF
//! `scene_bounds` is honored as the paint position.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_scene_to_rgba, rgb_within, sample, RectNode};
use openapp_paint::Color;
use openapp_scene::SceneView;

const W: u32 = 64;
const H: u32 = 64;
const FILL: Color = Color::rgba(0x10, 0x90, 0xE0, 0xFF);
const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

// CONFORMANCE §3.3 L552-556 + L577 — scene_bounds positions the node.
#[test]
fn scene_bounds_positions_the_node_at_its_declared_rect() {
    on_main(|| {
        // Identity viewport (the default): scene-local == screen pixels.
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RectNode::rect(20.0, 20.0, 20.0, 20.0).with_color(FILL));

        let buf = paint_scene_to_rgba(&view, W, H);

        // Center of the declared rect [20..40]² is (30,30) — MUST be fill.
        let center = sample(&buf, 30, 30);
        assert!(
            rgb_within(center, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 3),
            "§3.3: SceneView must paint the node at its declared scene_bounds \
             rect(20,20,20,20); center (30,30) should be fill, got {center:?}."
        );

        // The origin (5,5) — OUTSIDE the declared rect — MUST be background.
        // This is the load-bearing half: a SceneView that ignored
        // scene_bounds and painted at the origin would fail here.
        let origin = sample(&buf, 5, 5);
        assert!(
            rgb_within(origin, WHITE, 3),
            "§3.3: the node must NOT paint outside its declared scene_bounds; \
             (5,5) is outside rect(20,20,20,20) and must be background, got {origin:?}."
        );

        // Just inside the declared rect's top-left corner (21,21) is fill;
        // just outside (17,17) is background — brackets the placement.
        let inside_tl = sample(&buf, 21, 21);
        assert!(
            rgb_within(inside_tl, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 3),
            "§3.3: (21,21) just inside scene_bounds top-left must be fill, got {inside_tl:?}."
        );
        let outside_tl = sample(&buf, 17, 17);
        assert!(
            rgb_within(outside_tl, WHITE, 3),
            "§3.3: (17,17) just outside scene_bounds top-left must be background, got {outside_tl:?}."
        );
    });
}
