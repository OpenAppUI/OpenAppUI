//! §3.3 ROBUSTNESS — the §10.3 viewport CULL (`scene_view.rs:375-401`):
//! a node whose `viewport ∘ node_transform`-mapped scene-bounds AABB
//! does NOT intersect the paint rect has its `paint()` body SKIPPED;
//! a node whose AABB DOES intersect is painted.
//!
//! # What the cull computes (the SUT)
//!
//! For each node, `SceneView::paint` maps the two scene-local bounds
//! corners through `screen_tx = viewport.compose(node_transform)`, takes
//! the axis-aligned bounding box of the two mapped corners, and
//! `continue`s (skips the paint body) iff that AABB does not
//! `intersects` the supplied paint `bounds`.
//!
//! # Oracle
//!
//! We recompute the SAME two-corner AABB independently here and assert
//! the cull DECISION (painted vs not) matches `Rect::intersects(bounds,
//! oracle_aabb)`. "Painted vs not" is observed via real-Skia readback:
//! a culled node leaves the white backdrop everywhere; a painted node
//! deposits its fill somewhere on-canvas.
//!
//! # Scope vs the KNOWN PR#14 paint-vs-hit-test bug
//!
//! The PR#14 bug is that PAINT applies only the node-transform
//! TRANSLATION (`painter.translate(nt[4], nt[5])`), dropping the linear
//! part — while the CULL uses the FULL `node_transform`. For a
//! NON-translation node transform the cull AABB and the actually-painted
//! geometry diverge, which is exactly that bug's surface. To keep THIS
//! file's cull-decision oracle sound and GREEN, every test here uses an
//! IDENTITY or pure-TRANSLATION node transform (cull AABB == painted
//! geometry), and exercises rotation/scale only via the VIEWPORT (which
//! paint DOES apply fully: `translate(vp.e,vp.f)` + `scale(vp.a,vp.d)`).
//! The forward-compose-with-node-linear-part bug is owned by the PR#14
//! RED witnesses — not re-created here.
//!
//! macOS-only: the cull observation reads back real Skia pixels.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_scene_to_rgba, rgb_within, sample, RectNode};
use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size};
use openapp_paint::Color;
use openapp_scene::{SceneView, Viewport};
use proptest::prelude::*;

const W: u32 = 60;
const H: u32 = 60;
const FILL: Color = Color::rgba(0x10, 0x90, 0x30, 0xFF);
const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

/// The cull oracle: map the two scene-bounds corners through
/// `viewport ∘ node_translate` (node transform is pure translation here,
/// so this equals what `SceneView::paint` paints), build the
/// two-corner AABB, and report whether it intersects the canvas rect.
fn oracle_aabb(bounds: Rect, viewport: Affine, ntx: f32, nty: f32) -> Rect {
    let screen_tx = viewport.compose(Affine::translate(ntx, nty));
    let p0 = screen_tx.transform_point(bounds.origin);
    let p1: openapp_geo::Point = screen_tx.transform_point(Point::new(
        bounds.origin.x + bounds.size.width,
        bounds.origin.y + bounds.size.height,
    ));
    Rect {
        origin: Point::new(p0.x.min(p1.x), p0.y.min(p1.y)),
        size: Size {
            width: (p0.x - p1.x).abs(),
            height: (p0.y - p1.y).abs(),
        },
    }
}

/// Did ANY non-background pixel land on the canvas? (i.e. was the node's
/// paint body run and its fill deposited on-screen).
fn any_fill_painted(buf: &(u32, u32, Vec<u8>)) -> bool {
    let (w, h, _) = buf;
    for y in 0..*h {
        for x in 0..*w {
            let px = sample(buf, x, y);
            if !rgb_within(px, WHITE, 8) {
                return true;
            }
        }
    }
    false
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=cull-decision-matches-aabb-oracle
    /// The cull decision (painted iff AABB intersects the canvas)
    /// matches the independent two-corner AABB oracle, over random
    /// node positions, sizes, viewport pan+zoom, and node translation.
    ///
    /// Constraint: the oracle AABB is clipped against the canvas
    /// `bounds` to determine the EXPECTED on-canvas paint. We require a
    /// MARGIN — the AABB must miss the canvas by a clear gap OR cover a
    /// clear interior cell — so anti-aliasing on a sub-pixel-grazing
    /// edge cannot flip the observation. Borderline grazes are skipped
    /// via `prop_assume!`.
    #[test]
    fn cull_decision_matches_aabb_oracle(
        rx in 0.0_f32..40.0,
        ry in 0.0_f32..40.0,
        rw in 4.0_f32..30.0,
        rh in 4.0_f32..30.0,
        zoom in 0.3_f32..3.0,
        vtx in -120.0_f32..120.0,
        vty in -120.0_f32..120.0,
        ntx in -120.0_f32..120.0,
        nty in -120.0_f32..120.0,
    ) {
        let bounds = Rect::new(rx, ry, rw, rh);
        let vp = Viewport::IDENTITY
            .with_zoom(openapp_scene::Zoom::new(zoom))
            .with_pan(Point::new (  vtx,  vty ));
        let aabb = oracle_aabb(bounds, vp.to_affine(), ntx, nty);
        let canvas = Rect::new(0.0, 0.0, W as f32, H as f32);

        // Determine the on-canvas overlap. To be margin-robust, require
        // EITHER a clear separation (no overlap with a >=2px gap on all
        // sides) OR a solid interior overlap (>=3px overlap in both
        // axes, well inside the canvas). Skip the grazing middle band.
        let inflated = Rect::new(-2.0, -2.0, W as f32 + 4.0, H as f32 + 4.0);
        let clearly_outside = aabb.intersection(inflated).is_none();
        let overlap = aabb.intersection(canvas);
        let clearly_inside = overlap
            .map(|o| o.size.width >= 3.0 && o.size.height >= 3.0)
            .unwrap_or(false);
        prop_assume!(clearly_outside || clearly_inside);
        let expect_painted = clearly_inside;

        let painted = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.push(
                RectNode::rect(rx, ry, rw, rh)
                    .with_color(FILL)
                    .with_transform(Affine::translate(ntx, nty)),
            );
            view.set_viewport(vp);
            let buf = paint_scene_to_rgba(&view, W, H);
            any_fill_painted(&buf)
        });

        prop_assert_eq!(
            painted,
            expect_painted,
            "cull decision must match the AABB oracle: aabb={:?}, expect_painted={}",
            aabb,
            expect_painted
        );
    }
}

// ── Deterministic cull witnesses (pin the exact predicate) ────────────

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=cull-witness; mechanism=fully-offscreen-node-is-culled
/// A node panned FULLY off the canvas (far to the right) is culled — no
/// fill anywhere on the backdrop.
#[test]
fn fully_offscreen_node_is_culled() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Node at scene (0,0,10,10) panned +500px right → screen [500,510),
        // far past the 60px canvas.
        view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0).with_color(FILL));
        view.set_viewport(Viewport::IDENTITY.with_pan(Point::new(500.0, 0.0)));
        let buf = paint_scene_to_rgba(&view, W, H);
        assert!(
            !any_fill_painted(&buf),
            "a fully-offscreen node must be culled — no fill on the canvas"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=cull-witness; mechanism=onscreen-node-is-painted
/// A node fully inside the canvas is painted — its fill appears at the
/// expected screen center.
#[test]
fn fully_onscreen_node_is_painted() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Node at scene (20,20,20,20), identity viewport → screen
        // [20,40)², center (30,30).
        view.push(RectNode::rect(20.0, 20.0, 20.0, 20.0).with_color(FILL));
        let buf = paint_scene_to_rgba(&view, W, H);
        let center = sample(&buf, 30, 30);
        assert!(
            rgb_within(center, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 3),
            "an on-screen node must paint its fill at (30,30); got {center:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=cull-witness; mechanism=partial-overlap-node-is-painted
/// A node straddling the canvas edge (partially on, partially off) is
/// NOT culled — the cull is a coarse AABB intersection, so any overlap
/// keeps the paint body running and the on-canvas portion appears.
#[test]
fn partially_onscreen_node_is_painted() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Node spanning scene x [-10, 20): half off the left edge, half
        // on. The on-canvas portion [0,20) must show fill.
        view.push(RectNode::rect(-10.0, 20.0, 30.0, 20.0).with_color(FILL));
        let buf = paint_scene_to_rgba(&view, W, H);
        // Sample inside the on-canvas portion (x=10, y=30).
        let on = sample(&buf, 10, 30);
        assert!(
            rgb_within(on, [FILL.r(), FILL.g(), FILL.b(), 0xFF], 3),
            "the on-canvas portion of a straddling node must paint; got {on:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=cull-witness; mechanism=zoomed-out-node-shrinks-but-paints
/// Zooming WAY out (scale 0.3) shrinks a node but it stays on-canvas and
/// is painted — exercises the viewport-scale leg of the cull AABB (which
/// paint applies fully) at a sub-unit zoom.
#[test]
fn zoomed_out_node_still_painted() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Node at scene (0,0,40,40); zoom 0.3 + small pan to keep it in
        // the canvas → screen ~[6, 18)².
        view.push(RectNode::rect(0.0, 0.0, 40.0, 40.0).with_color(FILL));
        view.set_viewport(
            Viewport::IDENTITY
                .with_zoom(openapp_scene::Zoom::new(0.3))
                .with_pan(Point::new(6.0, 6.0)),
        );
        let buf = paint_scene_to_rgba(&view, W, H);
        assert!(
            any_fill_painted(&buf),
            "a zoomed-out (scale 0.3) on-canvas node must still paint some fill"
        );
    });
}
