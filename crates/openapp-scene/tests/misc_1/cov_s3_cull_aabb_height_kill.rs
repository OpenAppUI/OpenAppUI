//! §3.3 MUTATION-KILL — the viewport-cull AABB *height* term
//! (`scene_view.rs:396`, `(p0.y - p1.y).abs()`).
//!
//! The scoped `cargo mutants` run left ONE paint survivor:
//!   `396:39: replace - with + in <impl Renderable for SceneView>::paint`
//! i.e. the AABB height `(p0.y - p1.y).abs()` mutated to
//! `(p0.y + p1.y).abs()`. The existing `cov_s3_cull_aabb.rs` proptest
//! skips grazing bands and its deterministic witnesses all place nodes
//! at *positive* screen y, where `p0.y + p1.y` only inflates the AABB
//! DOWNWARD (away from the canvas) — so the mutated height never flips a
//! cull decision there.
//!
//! This witness pins the term via a FALSE-CULL: an above-canvas node that
//! the mutant *over*-paints is undetectable (the real paint still lands
//! off-canvas, leaving white either way — the cull is only a perf gate).
//! Instead we use a node that STRADDLES the top canvas edge so its TRUE
//! paint geometry lands on-canvas, but whose `p0.y + p1.y` AABB collapses
//! ABOVE the canvas — making the mutant CULL a node that must paint.
//!
//! Geometry (identity viewport): node scene y ∈ [-30, 40) — corners
//! p0.y=-30, p1.y=40, min_y=-30.
//!   - Correct height = |(-30) - 40| = 70 → AABB y ∈ [-30, 40), intersects
//!     the canvas [0,60) → painted; the on-canvas portion [0,40) shows fill.
//!   - `- → +` mutant height = |(-30) + 40| = 10 → AABB y ∈ [-30, -20),
//!     entirely ABOVE the canvas → CULLED → no fill. (The `- → /` mutant
//!     gives |(-30)/40| = 0.75 → AABB y ∈ [-30, -29.25), also above → also
//!     culled.) Observing the on-canvas fill kills both.
//!
//! macOS-only: reads back real Skia pixels (the MockPainter no-op-transform
//! recorders cannot witness the composed viewport×node transform).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_scene_to_rgba, rgb_within, sample, RectNode};
use openapp_paint::Color;
use openapp_scene::{SceneView, Viewport};

const W: u32 = 60;
const H: u32 = 60;
const FILL: Color = Color::rgba(0x10, 0x90, 0x30, 0xFF);
const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

/// Did ANY non-background pixel land on the canvas?
fn any_fill_painted(buf: &(u32, u32, Vec<u8>)) -> bool {
    let (w, h, _) = buf;
    for y in 0..*h {
        for x in 0..*w {
            if !rgb_within(sample(buf, x, y), WHITE, 8) {
                return true;
            }
        }
    }
    false
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mutation-kill; mechanism=cull-aabb-height-straddle-top-edge
/// A node STRADDLING the top canvas edge (scene y ∈ [-30, 40), identity
/// viewport) must be painted — its on-canvas portion [0,40) shows fill.
/// Correct AABB height = |(-30) - 40| = 70 → AABB y ∈ [-30, 40) intersects
/// the canvas. The `- → +` mutant height = |(-30) + 40| = 10 collapses the
/// AABB to y ∈ [-30, -20), ABOVE the canvas → the node is wrongly CULLED →
/// no fill. Observing the on-canvas fill kills the mutant (and the `- → /`
/// variant, whose AABB y ∈ [-30, -29.25) is likewise above-canvas).
#[test]
fn straddling_node_paints_pins_aabb_height_subtraction() {
    let painted = on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // x ∈ [20,30) on-canvas (the width term is correct → only the
        // height term decides this cull); y ∈ [-30,40) straddles the top.
        view.push(RectNode::rect(20.0, -30.0, 10.0, 70.0).with_color(FILL));
        view.set_viewport(Viewport::IDENTITY);
        let buf = paint_scene_to_rgba(&view, W, H);
        // Sample the on-canvas portion specifically (x=25, y=10): inside
        // scene [20,30)×[-30,40), which under identity maps to the same
        // screen rect — the on-canvas slice [0,40) covers y=10.
        rgb_within(
            sample(&buf, 25, 10),
            [FILL.r(), FILL.g(), FILL.b(), 0xFF],
            4,
        ) && any_fill_painted(&buf)
    });
    assert!(
        painted,
        "a node straddling the top canvas edge must paint its on-canvas \
         portion; the cull AABB height must be |p0.y - p1.y| (=70). The \
         `+` mutant collapses it to |p0.y + p1.y| (=10), an above-canvas \
         AABB that wrongly culls the node so no fill appears."
    );
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mutation-kill; mechanism=cull-aabb-fully-offscreen-still-culled
/// Companion (anti-false-green): a node fully off the BOTTOM of the canvas
/// (scene y ∈ [200, 210)) is culled under BOTH the correct height and the
/// mutant — pinning that the witness above keys on the cull DECISION, and
/// that the cull genuinely suppresses far-offscreen nodes.
#[test]
fn far_below_canvas_node_is_culled() {
    let painted = on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RectNode::rect(20.0, 200.0, 10.0, 10.0).with_color(FILL));
        let buf = paint_scene_to_rgba(&view, W, H);
        any_fill_painted(&buf)
    });
    assert!(
        !painted,
        "a node far below the canvas must be culled — no fill on the canvas"
    );
}
