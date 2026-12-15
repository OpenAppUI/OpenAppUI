//! INTENTIONAL RED — ARCHITECTURE §3.3 latent bug: a `SceneNode`'s per-node
//! affine LINEAR part (rotation / scale / skew — the `[a, b, c, d]` block) is
//! DROPPED at paint, while hit-test inverts the FULL transform. Paint and
//! hit-test therefore disagree for any node whose `scene_transform()` is not a
//! pure translation.
//!
//! # The gap (file:line)
//!
//! `SceneView::paint` (`crates/openapp-scene/src/scene_view.rs:404-411`)
//! composes the node onto the painter as:
//!
//! ```text
//!   ctx.painter.save();
//!   ctx.painter.translate(vp[4], vp[5]);   // viewport pan
//!   ctx.painter.scale(vp[0], vp[3]);       // viewport scale
//!   let nt = node_tx.as_array();
//!   ctx.painter.translate(nt[4], nt[5]);   // node transform — TRANSLATE ONLY
//!   node.paint(ctx, node_bounds);
//! ```
//!
//! It forwards ONLY `nt[4]` / `nt[5]` (the translation `e` / `f`). It NEVER
//! applies the linear block `nt[0..4]` = `[a, b, c, d]`. So a node that
//! rotates / scales / skews via `scene_transform()` paints as if it were
//! merely translated by its transform's translation column.
//!
//! The hit-test path (`scene_view.rs:461` and the `Widget::handle`
//! mirror at `:461-467`) inverts the FULL transform:
//!
//! ```text
//!   let node_tx_inv = node.scene_transform().invert()?;
//!   let local_point = node_tx_inv.transform_point(scene_point);
//!   if node.scene_hit_test(local_point) { ... }
//! ```
//!
//! So hit-test honors `[a, b, c, d]` but paint ignores it → the painted ink
//! and the clickable region occupy DIFFERENT screen rects. A user sees the
//! node in one place and has to click somewhere else.
//!
//! # Why RED at HEAD (for the RIGHT reason)
//!
//! These are real-Skia pixel readbacks (the `MockPainter` transform recorders
//! are no-ops — see `common/mod.rs` grounding note). At HEAD the node paints
//! at its translate-only (linear-dropped) position, so the assertion that the
//! node's ink appears at the FULL-transform-composed screen rect FAILS with a
//! pixel mismatch — a contract failure, not a compile error. Every symbol used
//! (`SceneView`, `RectNode::with_transform`, `Affine::scale` / `rotate` /
//! `compose`, `hit_test_window_point`) exists today.
//!
//! These will flip GREEN once `SceneView::paint` applies the full node
//! transform (e.g. `ctx.painter` gains a `concat`/`transform` of the whole
//! `node_tx`, or it forwards `[a, b, c, d]` alongside `[e, f]`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_scene_to_rgba, rgb_within, sample, RectNode};
use openapp_geo::space::Point;
use openapp_geo::Affine;
use openapp_paint::Color;
use openapp_scene::{SceneView, Viewport};

const W: u32 = 100;
const H: u32 = 100;
const FILL: Color = Color::rgba(0xC0, 0x20, 0x80, 0xFF);
const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

fn fill_rgba() -> [u8; 4] {
    [FILL.r(), FILL.g(), FILL.b(), 0xFF]
}

// ─────────────────────────────────────────────────────────────────────────
// CASE 1 — non-uniform SCALE in the node transform.
//
// viewport = IDENTITY.
// node scene_bounds = rect(10, 10, 10, 10)  → scene-local x∈[10,20], y∈[10,20].
// node_transform = scale(3, 1)              → [a=3, b=0, c=0, d=1, e=0, f=0].
//
// FULL-transform-composed screen rect (what paint SHOULD draw):
//   screen = viewport ∘ node_tx ∘ p = (3*x, y)
//   → x∈[30,60], y∈[10,20]; center (45, 15).
//
// HEAD (linear dropped) — paint applies only translate(e=0, f=0) = no-op,
// so the node paints at its RAW scene-local rect x∈[10,20], y∈[10,20];
// center (15, 15).
//
// The witness: the FULL-composed center (45,15) MUST be fill. At HEAD it is
// background (the node painted at (15,15) instead) → RED.
// ─────────────────────────────────────────────────────────────────────────

fn build_scale_view() -> crate::common::SceneFixture<RectNode> {
    let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
        SceneView::new(),
        openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
    );
    view.push(
        RectNode::rect(10.0, 10.0, 10.0, 10.0)
            .with_color(FILL)
            .with_transform(Affine::scale(3.0, 1.0)),
    );
    view.set_viewport(Viewport::IDENTITY);
    view
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=node-scale-linear-part-honored-at-paint
#[test]
fn scale_node_paints_at_full_transform_composed_rect() {
    on_main(|| {
        let view = build_scale_view();
        let buf = paint_scene_to_rgba(&view, W, H);

        // The FULL scale-composed screen center (45,15) MUST be fill.
        // RED at HEAD: paint dropped the scale, so the node is at (15,15).
        let composed_center = sample(&buf, 45, 15);
        assert!(
            rgb_within(composed_center, fill_rgba(), 3),
            "§3.3: a node with scene_transform=scale(3,1) must paint at the FULL-composed \
             screen center (45,15); got {composed_center:?} (expected ~{:?}). HEAD drops the \
             linear part [a,b,c,d] and paints the un-scaled rect at its raw scene-local center \
             (15,15) instead.",
            &fill_rgba()[..3]
        );

        // A point inside the WIDE composed rect but OUTSIDE the un-scaled
        // rect — e.g. (55,15), inside x∈[30,60] but well right of the raw
        // x∈[10,20] — must be fill. RED at HEAD (background there).
        let wide_right = sample(&buf, 55, 15);
        assert!(
            rgb_within(wide_right, fill_rgba(), 3),
            "§3.3: (55,15) lies inside the scale(3,1)-composed rect x∈[30,60] but outside the \
             un-scaled raw rect x∈[10,20]; it must be fill; got {wide_right:?}. HEAD's \
             linear-dropped paint leaves it background."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=paint-vs-hit-test-asymmetry-under-scale
#[test]
fn scale_node_hit_test_honors_linear_but_paint_does_not_asymmetry() {
    on_main(|| {
        let view = build_scale_view();

        // HIT-TEST honors the FULL transform: the screen point (45,15) —
        // the center of the scale-composed rect — inverse-maps through
        // scale(1/3,1) to scene-local (15,15) ∈ [10,20]² → HIT (Some(0)).
        // This is GREEN at HEAD (hit-test inverts the whole matrix).
        let hit_at_composed = view.hit_test_window_point(Point::new(45.0, 15.0));
        assert_eq!(
            hit_at_composed,
            Some(0),
            "§3.3 control: hit-test inverts the FULL node transform, so the scale-composed \
             screen center (45,15) MUST hit the node (Some(0)); got {hit_at_composed:?}. \
             (If this is None, the asymmetry premise is wrong.)"
        );

        // The PAINT side disagrees: read the painted pixel at that SAME
        // screen point. If paint honored the transform too, this would be
        // fill; at HEAD it is background → the ASYMMETRY is demonstrated
        // in one test (hit-test=hit, paint=empty at the identical pixel).
        let buf = paint_scene_to_rgba(&view, W, H);
        let painted_at_hit = sample(&buf, 45, 15);
        assert!(
            rgb_within(painted_at_hit, fill_rgba(), 3),
            "§3.3 ASYMMETRY: screen point (45,15) HIT-TESTS to the node (proven above) but the \
             PAINTED pixel there is {painted_at_hit:?}, not the node's fill {:?}. Paint dropped \
             the linear part of scene_transform while hit-test honored it — the ink and the \
             clickable region occupy different screen rects.",
            &fill_rgba()[..3]
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CASE 2 — ROTATION (90°) + translate in the node transform.
//
// viewport = IDENTITY.
// node scene_bounds = rect(10, 10, 10, 10).
// node_transform = translate(60,0) ∘ rotate(π/2)
//   rotate(π/2)            = [0, 1, -1, 0, 0, 0]   (maps (x,y) → (-y, x))
//   translate(60,0)∘rotate = [a=0, b=1, c=-1, d=0, e=60, f=0]
//
// FULL-transform-composed screen rect (what paint SHOULD draw):
//   p=(10,10) → rot (-10,10) → +60x (50,10)
//   p=(20,20) → rot (-20,20) → +60x (40,20)
//   → x∈[40,50], y∈[10,20]; center (45, 15).
//
// HEAD (linear dropped) — paint applies only translate(e=60, f=0), so the
// node paints at its raw scene-local rect SHIFTED by (60,0):
//   x∈[70,80], y∈[10,20]; center (75, 15).
//
// The witness: the FULL-composed center (45,15) MUST be fill, and the
// linear-dropped center (75,15) MUST be background. At HEAD it is inverted.
// ─────────────────────────────────────────────────────────────────────────

fn rotated_transform() -> Affine {
    Affine::translate(60.0, 0.0).compose(Affine::rotate(std::f32::consts::FRAC_PI_2))
}

fn build_rotated_view() -> crate::common::SceneFixture<RectNode> {
    let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
        SceneView::new(),
        openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
    );
    view.push(
        RectNode::rect(10.0, 10.0, 10.0, 10.0)
            .with_color(FILL)
            .with_transform(rotated_transform()),
    );
    view.set_viewport(Viewport::IDENTITY);
    view
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=node-rotation-linear-part-honored-at-paint
#[test]
fn rotated_node_paints_at_full_transform_composed_rect() {
    on_main(|| {
        let view = build_rotated_view();
        let buf = paint_scene_to_rgba(&view, W, H);

        // The FULL rotation-composed screen center (45,15) MUST be fill.
        // RED at HEAD: paint kept only translate(60,0) → node at (75,15).
        let composed_center = sample(&buf, 45, 15);
        assert!(
            rgb_within(composed_center, fill_rgba(), 3),
            "§3.3: a node with scene_transform = translate(60,0)∘rotate(90°) must paint at the \
             FULL-composed screen center (45,15); got {composed_center:?} (expected ~{:?}). HEAD \
             drops the rotation's linear part and paints only the translate(60,0) shift, landing \
             the rect at (75,15).",
            &fill_rgba()[..3]
        );

        // And the linear-DROPPED position (75,15) — where HEAD actually
        // paints — MUST be background once the bug is fixed. RED at HEAD
        // (the node IS there today).
        let dropped_center = sample(&buf, 75, 15);
        assert!(
            rgb_within(dropped_center, WHITE, 3),
            "§3.3: the linear-dropped screen center (75,15) — the translate-only position — must \
             be BACKGROUND; got {dropped_center:?}. HEAD paints the rect there because it forwards \
             only nt[4]/nt[5] and never the rotation block [a,b,c,d]."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=paint-vs-hit-test-asymmetry-under-rotation
#[test]
fn rotated_node_hit_test_honors_linear_but_paint_does_not_asymmetry() {
    on_main(|| {
        let view = build_rotated_view();

        // HIT-TEST honors the FULL transform. The rotation-composed screen
        // center (45,15) inverse-maps through the full matrix back into the
        // node's scene_bounds → HIT. GREEN at HEAD.
        let hit_at_composed = view.hit_test_window_point(Point::new(45.0, 15.0));
        assert_eq!(
            hit_at_composed,
            Some(0),
            "§3.3 control: hit-test inverts the FULL rotation transform, so the composed screen \
             center (45,15) MUST hit the node (Some(0)); got {hit_at_composed:?}."
        );

        // Conversely, the translate-only screen center (75,15) — where the
        // BUGGY paint draws — must NOT hit-test to the node (hit-test never
        // looks there). GREEN at HEAD; pins the asymmetry from the other
        // side: paint draws at (75,15) but clicks there miss.
        let hit_at_dropped = view.hit_test_window_point(Point::new(75.0, 15.0));
        assert_eq!(
            hit_at_dropped, None,
            "§3.3 control: the translate-only screen center (75,15) — where HEAD's linear-dropped \
             paint draws the node — must NOT hit-test to the node; got {hit_at_dropped:?}. So at \
             HEAD the node is PAINTED at (75,15) but is CLICKABLE only at (45,15): a full \
             paint↔hit-test divergence."
        );

        // The in-suite asymmetry: at the hit-test winner (45,15) the
        // painted pixel is background at HEAD → RED here is the bug.
        let buf = paint_scene_to_rgba(&view, W, H);
        let painted_at_hit = sample(&buf, 45, 15);
        assert!(
            rgb_within(painted_at_hit, fill_rgba(), 3),
            "§3.3 ASYMMETRY: screen point (45,15) HIT-TESTS to the rotated node but the PAINTED \
             pixel there is {painted_at_hit:?}, not the fill {:?}. Paint ignored the rotation; \
             hit-test honored it.",
            &fill_rgba()[..3]
        );
    });
}
