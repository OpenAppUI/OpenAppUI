//! **Phase 4.9 — P4.9.10 gap sv-10: the FORWARD viewport×scene_transform
//! compose paints at the right screen position.**
//!
//! The inverse compose (hit-test) is proptested
//! (`scene_hit_test_viewport_proptest.rs`); the FORWARD compose in the
//! paint walk (`scene_view.rs:377-394` — `save` → `translate(vp.e,vp.f)`
//! → `scale(vp.a,vp.d)` → `translate(nt.e,nt.f)` → `node.paint` →
//! `restore`) is NEVER pixel-verified. A rotated/scaled node could
//! render at the wrong screen position while hit-test stays correct.
//! This witness pins the forward compose as SCREEN GEOMETRY: with a
//! non-identity viewport (pan + scale) AND a non-identity
//! `scene_transform`, a node whose `scene_bounds` is at scene-local
//! origin MUST paint at the forward-composed screen rect, and the
//! un-composed (scene-local) rect position MUST be background.
//!
//! # The forward-compose math the witness pins
//!
//! A scene-local point `p` composes to screen as
//!   screen = viewport ∘ node_transform ∘ p
//!          = ( vp.e + vp.a*(p.x + nt.e), vp.f + vp.d*(p.y + nt.f) )
//! (matching the painter call order in `SceneView::paint`).
//!
//! With viewport `[a=2, d=2, e=8, f=8]` and node_transform
//! `translate(10,10)`, a node with local bounds `rect(0,0,10,10)`:
//!   local (0,0)  → node (10,10) → scaled (20,20) → translated (28,28)
//!   local (10,10)→ node (20,20) → scaled (40,40) → translated (48,48)
//! so the node paints the screen rect [28..48]×[28..48]. The
//! un-composed scene-local rect [0..10]×[0..10] must be background.
//!
//! # Real-Skia readback (grounding note)
//!
//! `MockPainter::translate`/`scale` are NO-OP recorders — they cannot
//! witness the composed matrix. This witness reads back real pixels via
//! the scene-paint probe (`common::paint_scene_to_rgba`).
//!
//! # RED-on-disk-first (AP#15)
//!
//! NO (present-but-unwitnessed): the forward compose paints correctly
//! today; the load-bearing proof is the AP#18 mutation arm
//! (`forward_compose_drop_scale_mutation_moves_the_painted_rect`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_scene_to_rgba, rgb_within, sample, RectNode};
use openapp_geo::space::Point;
use openapp_geo::Affine;
use openapp_paint::Color;
use openapp_scene::{SceneView, Viewport};

const W: u32 = 80;
const H: u32 = 80;
const FILL: Color = Color::rgba(0xC0, 0x20, 0x80, 0xFF);
const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

// Viewport: zoom 2, pan (8,8). Zoom 2.0 is inside [ZOOM_MIN, ZOOM_MAX].
fn viewport() -> Viewport {
    Viewport::IDENTITY
        .with_zoom(openapp_scene::Zoom::new(2.0))
        .with_pan(Point::new(8.0, 8.0))
}

fn build_view() -> crate::common::SceneFixture<RectNode> {
    let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
        SceneView::new(),
        openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
    );
    // Node: scene-local rect at origin, node_transform = translate(10,10).
    view.push(
        RectNode::rect(0.0, 0.0, 10.0, 10.0)
            .with_color(FILL)
            .with_transform(Affine::translate(10.0, 10.0)),
    );
    view.set_viewport(viewport());
    view
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=forward-viewport-node-compose-screen-position
#[test]
fn node_paints_at_forward_composed_screen_rect() {
    on_main(|| {
        let view = build_view();
        let buf = paint_scene_to_rgba(&view, W, H);

        // Center of the forward-composed screen rect [28..48]² is (38,38).
        let composed_center = sample(&buf, 38, 38);
        assert!(
            rgb_within(composed_center, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 3),
            "sv-10: the node must paint at the forward-composed screen center (38,38); got \
             {composed_center:?} (expected ~{:?}). A wrong viewport×node_transform compose \
             would render it elsewhere.",
            [FILL.r(), FILL.g(), FILL.b()]
        );

        // The un-composed (scene-local) rect position [0..10]² — its
        // center (5,5) — must be BACKGROUND (the node did NOT paint at
        // its raw local coords).
        let uncomposed = sample(&buf, 5, 5);
        assert!(
            rgb_within(uncomposed, WHITE, 3),
            "sv-10: the un-composed scene-local rect position (5,5) must be BACKGROUND — the \
             node must NOT paint at its raw local coords; got {uncomposed:?}."
        );

        // The four corners of the composed rect bracket the fill: a
        // point just inside the top-left (29,29) is fill, a point just
        // outside (26,26) is background.
        let inside_tl = sample(&buf, 29, 29);
        assert!(
            rgb_within(inside_tl, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 3),
            "sv-10: (29,29) just inside the composed rect top-left must be fill; got {inside_tl:?}."
        );
        let outside_tl = sample(&buf, 24, 24);
        assert!(
            rgb_within(outside_tl, WHITE, 3),
            "sv-10: (24,24) just outside the composed rect must be background; got {outside_tl:?}."
        );
    });
}

// ── Load-bearing mutation (AP#18 / D6) ────────────────────────────────
//
// The card's named mutation: drop the `scale(vp.a, vp.d)` line
// (`scene_view.rs:381`) — the node paints at the un-zoomed position →
// the predicted-screen-point pixel assertion goes RED. We cannot edit
// product source (D1), so we SIMULATE the dropped-scale viewport with an
// oracle: a viewport that applies ONLY the pan (a=d=1, e=f=8). Under the
// real (scaled) compose the rect center is (38,38); under the
// dropped-scale compose, local (0,0)→node (10,10)→(no scale)→translated
// (18,18) and the rect is [18..28]² so its center is (23,23). We assert
// the painted rect MOVED to (23,23) and is ABSENT at the correct (38,38)
// — proving the witness above tracks the real scale component.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=forward-compose-drop-scale-mutation-moves-rect
#[test]
fn forward_compose_drop_scale_mutation_moves_the_painted_rect() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(
            RectNode::rect(0.0, 0.0, 10.0, 10.0)
                .with_color(FILL)
                .with_transform(Affine::translate(10.0, 10.0)),
        );
        // Dropped-scale viewport: pan only (zoom 1, pan (8,8)).
        view.set_viewport(Viewport::IDENTITY.with_pan(Point::new(8.0, 8.0)));

        let buf = paint_scene_to_rgba(&view, W, H);

        // The rect now lands at [18..28]² → center (23,23).
        let mutated_center = sample(&buf, 23, 23);
        assert!(
            rgb_within(mutated_center, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 3),
            "AP#18: dropping the viewport scale moves the rect to the un-zoomed position; its \
             center must be (23,23); got {mutated_center:?}."
        );

        // The previously-correct composed center (38,38) must now be
        // BACKGROUND (the rect moved) — this is the RED the production
        // drop-`scale` mutation would produce against the witness above.
        let was_correct = sample(&buf, 38, 38);
        assert!(
            rgb_within(was_correct, WHITE, 3),
            "AP#18: with the scale dropped, the previously-correct composed center (38,38) must \
             be background (the rect moved to the un-zoomed position); got {was_correct:?}. This \
             is the inversion the sv-10 witness catches."
        );
    });
}
