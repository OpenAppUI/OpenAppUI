//! INTENTIONAL RED
//!
//! CONFORMANCE — `docs/ARCHITECTURE.md` §3.3 (SceneNode) — `scene_transform()`
//! MUST be FULLY applied at PAINT time.
//!
//! # Doc feature (the contract this test pins)
//!
//! §3.3 L567-571:
//!
//! > Affine transform applied during **paint** and hit-test. Unlike
//! > `Widget::transform` (restricted to identity in v0.1 ...), SceneView
//! > owns transform-aware hit-testing internally, so **node transforms are
//! > fully supported**.
//!
//! Reinforced at §3.3 L582 ("Per-item rotation / scaling / skew (transforms
//! beyond identity)" is a primary SceneNode use case) and §10.3 L4281-4282
//! ("Affine transform applied during paint and hit-test. **Fully supported
//! inside SceneView**").
//!
//! "Fully supported ... applied during paint" means ALL SIX affine
//! components — the linear block `[a,b,c,d]` (scale / rotation / shear) AND
//! the translation `[e,f]` — are composed onto the painter before the
//! node's `paint` body runs.
//!
//! # ARCHITECTURE.md ref
//!
//! §3.3 L567-571 + §3.3 L582 + §10.3 L4281-4282.
//!
//! # Code gap (file:line)
//!
//! `crates/openapp-scene/src/scene_view.rs:405-411` (the paint walk). The
//! node-transform composition applies ONLY the translation:
//!
//! ```ignore
//! // Apply node transform
//! let nt = node_tx.as_array();
//! ctx.painter.translate(nt[4], nt[5]);   // ← only [e, f]
//! // MISSING: ctx.painter.scale(nt[0], nt[3]) / rotate / shear → [a,b,c,d] dropped
//! ```
//!
//! Contrast the HIT-TEST path (scene_view.rs:286-293), which inverts the
//! FULL node transform via `node.scene_transform().invert()`. The result is
//! an asymmetry the doc forbids: hit-test honors scale/rotation, paint does
//! not. (Pinned GREEN by `conf_s3_3_3_scene_transform_hit_test.rs`.)
//!
//! # Why RED (the behavioral consequence)
//!
//! Node `scene_bounds = rect(0,0,10,10)`, `scene_transform = scale(2,2)`,
//! IDENTITY viewport. Per the doc, the node must paint at the FULL-affine
//! screen rect `[0..20]×[0..20]` (every local point doubled). The pixel at
//! the scaled-only-interior point (15,15) — which is INSIDE [0..20]² but
//! OUTSIDE the un-scaled [0..10]² — MUST be fill.
//!
//! Under the current (translation-only) paint, the node paints at the raw
//! `[0..10]×[0..10]` rect, so (15,15) is BACKGROUND → this assertion FAILS.
//! That assertion failure IS the scoreboard mark for the missing feature.
//!
//! # Greens when
//!
//! `SceneView::paint` composes the full node transform onto the painter —
//! e.g. after `translate(nt[4], nt[5])` it also applies the linear block
//! (`scale(nt[0], nt[3])` for the axis-aligned case, generally a full
//! `concat`/`set_matrix` of `viewport · node_transform`) — so a scaled
//! node paints at its forward-composed FULL-affine screen rect.
//!
//! # RED-for-the-right-reason
//!
//! This file COMPILES (all referenced symbols exist) and fails by
//! ASSERTION on a real-Skia pixel readback, never by a missing-symbol
//! compile error. The exact-signature compile-fail form is N/A here — no
//! doc symbol is absent; the gap is a behavioral one in an existing method.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_scene_to_rgba, rgb_within, sample, RectNode};
use openapp_geo::Affine;
use openapp_paint::Color;
use openapp_scene::SceneView;

const W: u32 = 64;
const H: u32 = 64;
const FILL: Color = Color::rgba(0xC0, 0x20, 0x80, 0xFF);

// CONFORMANCE §3.3 L567-571 / §10.3 L4281 — scene_transform FULLY applied
// (scale component) at PAINT. RED: scene_view.rs:405-411 applies only [e,f].
#[test]
fn scene_transform_scale_is_applied_at_paint_full_affine() {
    on_main(|| {
        // Node: scene-local rect(0,0,10,10), transform = scale(2,2).
        // Identity viewport (the default).
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(
            RectNode::rect(0.0, 0.0, 10.0, 10.0)
                .with_color(FILL)
                .with_transform(Affine::scale(2.0, 2.0)),
        );

        let buf = paint_scene_to_rgba(&view, W, H);

        // Per the doc, the node paints the FULL-affine screen rect
        // [0..20]×[0..20]. The DISCRIMINATING pixel (15,15) is inside
        // [0..20]² but OUTSIDE the un-scaled [0..10]² — it is fill ONLY
        // IF the scale component of scene_transform is applied at paint.
        let scaled_interior = sample(&buf, 15, 15);
        assert!(
            rgb_within(scaled_interior, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 3),
            "§3.3 L567-571 / §10.3 L4281 (RED): scene_transform must be FULLY applied at \
             paint. With transform=scale(2,2) the node must paint the screen rect [0..20]² \
             so the pixel (15,15) must be the fill {:?}; got {scaled_interior:?}. The current \
             paint (scene_view.rs:405-411) applies only the translation [e,f] and DROPS the \
             scale block [a,b,c,d], painting the node at the un-scaled [0..10]² rect — so \
             (15,15) is background. Greens when SceneView::paint composes the full node \
             transform onto the painter.",
            [FILL.r(), FILL.g(), FILL.b()]
        );

        // Cross-check: the un-scaled rect's far corner region IS fill under
        // BOTH behaviors (interior (5,5) is in both [0..10]² and [0..20]²),
        // so this is NOT load-bearing for the RED — it just confirms the
        // node painted SOMETHING (guards against a no-paint false-red).
        let common_interior = sample(&buf, 5, 5);
        assert!(
            rgb_within(common_interior, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 3),
            "sanity: (5,5) is inside the node fill under any correct compose; got \
             {common_interior:?} (if this is background the node failed to paint at all)."
        );
    });
}

// Second RED facet: ROTATION. §3.3 L582 names rotation a primary SceneNode
// use case and L567 says scene_transform is "applied during paint". A 90°
// rotation about the node center maps an ASYMMETRIC fill into rotated screen
// space; under the current translation-only paint the rotation is dropped
// and the fill lands at its un-rotated position. We pin a discriminating
// pixel that is fill ONLY under the rotated placement.
//
// Node: a wide-short rect bounds(20,28,24,8) (a 24×8 horizontal bar),
// scene_transform = rotate(90°) about its center (32,32). After a true 90°
// rotation the bar becomes a TALL-narrow vertical bar occupying roughly
// x∈[28,36], y∈[20,44]. The pixel (32,40) is inside the ROTATED vertical
// bar but OUTSIDE the un-rotated horizontal bar (whose y-extent is [28,36]).
#[test]
fn scene_transform_rotation_is_applied_at_paint() {
    on_main(|| {
        // rotate(90°) about center (32,32):
        //   T(32,32) · R(90°) · T(-32,-32)
        let cx = 32.0_f32;
        let cy = 32.0_f32;
        let rot = Affine::translate(cx, cy)
            .compose(Affine::rotate(std::f32::consts::FRAC_PI_2))
            .compose(Affine::translate(-cx, -cy));

        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(
            // Horizontal bar: x∈[20,44] (w=24), y∈[28,36] (h=8).
            RectNode::rect(20.0, 28.0, 24.0, 8.0)
                .with_color(FILL)
                .with_transform(rot),
        );

        let buf = paint_scene_to_rgba(&view, W, H);

        // (32,40): center-x, well below the un-rotated bar (y∈[28,36]) but
        // inside the ROTATED vertical bar (y≈[20,44]). Fill ONLY if the
        // rotation is applied at paint.
        let rotated_extent = sample(&buf, 32, 40);
        assert!(
            rgb_within(rotated_extent, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 3),
            "§3.3 L567/L582 (RED): a rotate(90°) scene_transform must be applied at paint, \
             turning the horizontal bar into a vertical bar; the pixel (32,40) lies in the \
             ROTATED extent but outside the un-rotated bar (y∈[28,36]) and must be fill {:?}; \
             got {rotated_extent:?}. The current paint drops the rotation (linear block) and \
             paints the bar un-rotated, so (32,40) is background. Greens when the full node \
             transform is composed onto the painter at paint time.",
            [FILL.r(), FILL.g(), FILL.b()]
        );

        // Sanity: the bar painted somewhere — its un-transformed center
        // (32,32) is the rotation pivot and is inside the bar under BOTH
        // behaviors, so it must be fill (guards a no-paint false-red).
        let pivot = sample(&buf, 32, 32);
        assert!(
            rgb_within(pivot, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 3),
            "sanity: the rotation pivot (32,32) is inside the bar under any correct paint; \
             got {pivot:?}."
        );
    });
}
