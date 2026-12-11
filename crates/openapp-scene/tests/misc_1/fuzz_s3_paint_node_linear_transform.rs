//! §3.3 — FORWARD-compose paint must honor the FULL per-node
//! `scene_transform`, not just its translation.
//!
//! # The property
//!
//! For a node with a non-translation `scene_transform` (e.g. a uniform
//! SCALE), the FORWARD paint compose must place the node's fill at the
//! same screen region the INVERSE hit-test compose accepts. A node that
//! hit-tests over screen rect R must paint its fill inside R. This is
//! the paint↔hit-test consistency contract (PLAN §8.5 #2) generalized
//! to a node-linear transform.
//!
//! # ⚠️ KNOWN BUG (PR#14, branch arch-s3-test-hardening) — this test is
//! #[ignore]'d, NOT deleted, as a preserved repro.
//!
//! `SceneView::paint` (`scene_view.rs:404-420`) applies the per-node
//! transform with ONLY its translation:
//!
//!     ctx.painter.translate(nt[4], nt[5]);   // drops a,b,c,d
//!
//! while the CULL (`:384`) and the HIT-TEST (`:286`) use the FULL
//! `node_transform` (`viewport.compose(node_tx)` / `node_tx.invert()`).
//! So a node with a SCALE/ROTATE/SHEAR `scene_transform` hit-tests over
//! the correctly-transformed screen region but PAINTS at the
//! linear-part-dropped position/size. Paint and hit-test diverge.
//!
//! This is the exact bug the PR#14 RED pixel witnesses
//! (`tests/arch_s3_*.rs`, not in this tree) pin. This file is NOT a
//! duplicate of those witnesses — it is the property-test arm that
//! INDEPENDENTLY discovered the same defect, preserved per the
//! Stage-2 directive ("do NOT delete the test; mark it #[ignore] with a
//! clear FOUND BUG note and a one-line repro").
//!
//! # One-line repro (deterministic, in `repro_scale_node_transform`)
//!
//! node = rect(0,0,10,10) with scene_transform = scale(2,2), identity
//! viewport. Hit-test accepts screen [0,20)² (full scale applied);
//! paint deposits fill only over [0,10)² (scale dropped). The pixel at
//! (15,15) — inside the hit-test region, OUTSIDE the painted region —
//! is background instead of fill. Un-#[ignore] this test once the paint
//! compose applies the full node transform.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_scene_to_rgba, rgb_within, sample, RectNode};
use openapp_geo::space::Point;
use openapp_geo::Affine;
use openapp_paint::Color;
use openapp_scene::SceneView;

const W: u32 = 40;
const H: u32 = 40;
const FILL: Color = Color::rgba(0x20, 0x40, 0xC0, 0xFF);
const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=found-bug-repro; mechanism=paint-drops-node-transform-linear-part
//
// FOUND BUG (PR#14): SceneView::paint applies only the node transform's
// TRANSLATION (scene_view.rs:411 `painter.translate(nt[4], nt[5])`),
// dropping the linear (scale/rotate/shear) part — so a scaled node
// paints at the wrong size while hit-test uses the full transform.
// Repro: scale(2,2) node, identity viewport — fill should cover screen
// [0,20)² but only covers [0,10)². #[ignore]'d (preserved, not deleted)
// until the paint compose honors the full node transform.
#[test]
fn repro_scale_node_transform_paints_full_screen_region() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Node local rect [0,10)², scene_transform = scale(2,2). Under
        // the FULL forward compose the node occupies screen [0,20)².
        view.push(
            RectNode::rect(0.0, 0.0, 10.0, 10.0)
                .with_color(FILL)
                .with_transform(Affine::scale(2.0, 2.0)),
        );
        // Identity viewport: screen == scene.

        // Cross-check: hit-test DOES use the full transform — (15,15) is
        // inside the scaled screen region [0,20)² and hit-tests to the
        // node. (This half is correct today.)
        let hit = view.hit_test_window_point(Point::new(15.0, 15.0));
        assert_eq!(
            hit,
            Some(0),
            "hit-test correctly applies the full node scale: (15,15) is inside \
             the scaled screen region [0,20)²"
        );

        let buf = paint_scene_to_rgba(&view, W, H);
        // The pixel at (15,15) is inside the hit-test region but OUTSIDE
        // the linear-part-dropped paint region [0,10)². Paint↔hit-test
        // consistency REQUIRES it to be fill. Under the bug it is white.
        let inside_scaled = sample(&buf, 15, 15);
        assert!(
            rgb_within(inside_scaled, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 4),
            "paint↔hit-test consistency: (15,15) hit-tests to the node, so the \
             paint must deposit fill there too. Got {inside_scaled:?} \
             (expected ~{:?}). This is the PR#14 paint-drops-node-linear-part bug.",
            [FILL.r(), FILL.g(), FILL.b()]
        );
        // Belt-and-suspenders: the bottom-right of the scaled region
        // (18,18) must also be fill under the full compose.
        let far = sample(&buf, 18, 18);
        assert!(
            rgb_within(far, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 4),
            "(18,18) is inside the scaled screen region [0,20)² and must be fill; \
             got {far:?}"
        );
        let _ = WHITE; // referenced for documentation parity
    });
}
