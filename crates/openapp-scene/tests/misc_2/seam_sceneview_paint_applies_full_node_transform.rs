//! Behavioral witness — `SceneView::paint` MUST apply each node's FULL
//! `scene_transform()` (rotation + scale + shear, not just translation) to the
//! painter, so paint composes the exact transform that hit-test inverts.
//!
//! # The contract
//!
//! ARCHITECTURE.md states the per-node affine is *"applied during **paint** and
//! hit-test"* and is *"fully supported"* — twice: the `SceneNode` trait def
//! (`docs/ARCHITECTURE.md:567-571`, §3.3) and the scene-graph section
//! (`docs/ARCHITECTURE.md:4504-4505`, §10.4). The crate's own rustdoc repeats
//! it (`crates/openapp-scene/src/scene_node.rs:120-127`): the transform is
//! composed *"at paint time"* and inverted at hit-test time *"so a click on a
//! rotated node still routes to that node's `scene_hit_test`."*
//!
//! # The gap this pins (paint/hit-test transform divergence)
//!
//! Hit-test inverts the FULL affine (`scene_view.rs:286`, `:461` —
//! `node.scene_transform().invert()`), and the viewport cull maps bounds
//! through the FULL affine (`scene_view.rs:384` —
//! `viewport.compose(node_tx)`). But the original P4.2 paint loop applied
//! only the node's TRANSLATION to the painter:
//!
//! ```ignore
//! let nt = node_tx.as_array();
//! ctx.painter.translate(nt[4], nt[5]);   // drops nt[0..3] = rotation/scale/shear
//! ```
//!
//! So a node with a non-identity linear part is painted un-rotated /
//! un-scaled, yet is culled by and clickable at its true transformed rect —
//! paint and input diverge, violating the documented contract.
//!
//! # The observable (band-aid-immune)
//!
//! A LOCAL `TransformSpy` painter composes every transform op it receives
//! (`save`/`restore`/`translate`/`scale`/`rotate`/`concat`) into the live CTM
//! exactly as a real canvas does, and snapshots that CTM at each `fill_rect`.
//! The single node paints a `fill_rect` in its OWN body; the spy reports the
//! transform that was active at that call. This observes the GENUINE matrix
//! SceneView pushed onto the painter — not a return value (paint has none) or
//! trace proxy. No translate-only/return-value tweak can satisfy it; only
//! genuinely applying the full affine (via `concat`, or a correct manual
//! decomposition) does.
//!
//! Fixture: ONE node, IDENTITY viewport (the `SceneView::new` default, so
//! screen space == scene space), `scene_transform = scale(2, 3)` — a
//! non-identity linear part with ZERO translation, so a translate-only paint
//! path produces the IDENTITY CTM (the RED state) while the contract requires
//! `scale(2, 3)`. Bounds `(10,10,20,20)` map to screen `(20,30)..(60,90)`,
//! comfortably inside the `200×200` viewport, so the P4.11.24 cull keeps it.
//!
//! # AP#18 revert-replay arm
//!
//! Replace the paint loop's `ctx.painter.concat(viewport.compose(node_tx))`
//! with the legacy `translate(vp[4],vp[5]); scale(vp[0],vp[3]);
//! translate(nt[4],nt[5])` sequence → the active CTM at `fill_rect` collapses
//! to IDENTITY (the node's `scale(2,3)` linear part is dropped) → RED.
//! Restore the `concat` → CTM is `scale(2,3)` → GREEN. The flip is driven
//! solely by whether the node's linear part reaches the painter.
//!
//! Run (single target only):
//!
//! ```text
//! cargo test -p openapp-scene \
//!   --test seam_sceneview_paint_applies_full_node_transform
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size, WidgetId};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_scene::{SceneNode, SceneView};
use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};

// ───────────────────────────────────────────────────────────────────────────
// Main-thread harness — `SceneView::new` / `with_nodes` constructs a
// `Signal<Affine>`, and openapp-signals requires every Signal touch to land on
// the SAME worker thread. Mirror of the sibling cull witness's `on_main` shim.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ── Transform-composing spy (the band-aid-immune observer) ──────────────────
//
// Models a canvas's current transform matrix (CTM): each transform op
// post-multiplies, save/restore push/pop the stack, and `fill_rect` snapshots
// the live CTM. `concat` records the full affine directly — mirroring the
// production `SkiaPainter::concat` (`Canvas::concat`). This faithfully
// reproduces what the real backend does, so the CTM the spy reports IS the
// transform SceneView applied to the node's draw calls.

struct TransformSpy {
    /// Current transform matrix.
    ctm: Affine,
    /// save/restore stack.
    stack: Vec<Affine>,
    /// CTM snapshot at each `fill_rect`, in paint order.
    fill_ctms: Vec<Affine>,
}

impl TransformSpy {
    fn new() -> Self {
        Self {
            ctm: Affine::IDENTITY,
            stack: Vec::new(),
            fill_ctms: Vec::new(),
        }
    }
}

impl openapp_paint::PainterSealForTest for TransformSpy {}
impl Painter for TransformSpy {
    fn save(&mut self) {
        self.stack.push(self.ctm);
    }
    fn restore(&mut self) {
        self.ctm = self
            .stack
            .pop()
            .expect("TransformSpy::restore without a matching save");
    }
    fn translate(&mut self, dx: f32, dy: f32) {
        self.ctm = self.ctm.compose(Affine::translate(dx, dy));
    }
    fn scale(&mut self, sx: f32, sy: f32) {
        self.ctm = self.ctm.compose(Affine::scale(sx, sy));
    }
    fn rotate(&mut self, radians: f32) {
        self.ctm = self.ctm.compose(Affine::rotate(radians));
    }
    fn concat(&mut self, transform: Affine) {
        self.ctm = self.ctm.compose(transform);
    }
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        _rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _paint: &Paint,
    ) {
        self.fill_ctms.push(self.ctm);
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// ── A scene node carrying a non-identity linear-part transform ──────────────

struct ScaledNode {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    transform: Affine,
}

impl Renderable for ScaledNode {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ScaledNode {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.bounds.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ScaledNode"
    }
}

impl SceneNode for ScaledNode {
    fn paint_scene(
        &self,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        // The genuine downstream effect: emit a fill_rect from the node's own
        // body. The spy snapshots the CTM active at this call.
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 0xFF)));
    }

    fn scene_bounds(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        self.bounds
    }
    fn z_index(&self) -> i32 {
        0
    }
    fn scene_transform(&self) -> Affine {
        self.transform
    }
}

fn rect<S>(x: f32, y: f32, w: f32, h: f32) -> Rect<S> {
    Rect {
        origin: Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// Component-wise approximate equality for an `Affine` against an expected
/// `[a, b, c, d, e, f]`.
fn affine_approx_eq(actual: Affine, expected: [f32; 6]) -> bool {
    actual
        .as_array()
        .iter()
        .zip(expected.iter())
        .all(|(a, b)| (a - b).abs() < 1e-4)
}

#[test]
fn seam_sceneview_paint_applies_full_node_scale() {
    on_main(|| {
        // IDENTITY viewport (SceneView::new default) + node scale(2,3) with
        // zero translation. Contract: the CTM at the node's fill_rect ==
        // viewport · node_transform == scale(2,3).
        let node = ScaledNode {
            bounds: rect(10.0, 10.0, 20.0, 20.0),
            transform: Affine::scale(2.0, 3.0),
        };
        let view = crate::common::SceneFixture::new(
            SceneView::with_nodes(vec![node]),
            rect(0.0, 0.0, 200.0, 200.0),
        );
        assert_eq!(
            view.node_count(),
            1,
            "fixture: the un-registered SceneView must hold its inline node so \
             the inline paint loop runs; a drained buffer would paint nothing"
        );

        let style = ComputedStyle::root_default();
        let arena = WidgetArena::new();
        let mut spy = TransformSpy::new();
        {
            let mut ctx = PaintCtx::new(
                &mut spy,
                style.clone(),
                1.0,
                WidgetId::from_raw(NonZeroU64::new(0x5CA1).unwrap()),
                &arena,
            );
            // 200×200 paint rect == the IDENTITY-viewport screen region. The
            // scaled bounds (20,30)..(60,90) lie inside it, so the cull keeps
            // the node.
            view.paint(&mut ctx, rect(0.0, 0.0, 200.0, 200.0));
        }

        // Sanity: the node painted at all (the inline loop ran + the node
        // survived the cull). A setup/cull failure trips here, keeping the
        // load-bearing assertion attributable to the transform gap.
        assert_eq!(
            spy.fill_ctms.len(),
            1,
            "the node's paint body must run exactly once (inline loop ran + cull \
             kept the in-viewport node); recorded {} fill_rect calls",
            spy.fill_ctms.len()
        );

        let ctm = spy.fill_ctms[0];

        // THE LOAD-BEARING ASSERTION. The CTM active at the node's fill_rect
        // must be the FULL composed transform `viewport · node_transform` =
        // scale(2,3) = [2,0,0,3,0,0]. A translate-only paint path leaves it at
        // IDENTITY [1,0,0,1,0,0] (the node's scale(2,3) linear part dropped) →
        // this FAILS, witnessing the paint/hit-test transform divergence.
        assert!(
            affine_approx_eq(ctm, [2.0, 0.0, 0.0, 3.0, 0.0, 0.0]),
            "SceneView::paint MUST apply the node's full scene_transform to the \
             painter (ARCHITECTURE.md §3.3:567 / §10.4:4504 — \"applied during \
             paint\", \"fully supported\"). Expected CTM scale(2,3) = \
             [2,0,0,3,0,0]; got {:?}. An identity-ish linear part means the \
             paint loop applied only the node's translation \
             (scene_view.rs translate(nt[4],nt[5])) and dropped its rotation/\
             scale, diverging from the full-affine hit-test (scene_view.rs:461) \
             and viewport cull (scene_view.rs:384).",
            ctm.as_array()
        );
    });
}

#[test]
fn local_scene_entry_keeps_host_origin_once_and_restores_between_nodes() {
    on_main(|| {
        let host = openapp_geo::space::Rect::new(37.0, 53.0, 300.0, 300.0);
        let first = Affine::scale(2.0, 3.0);
        let second = Affine::translate(70.0, 20.0).compose(Affine::rotate(0.2));
        let view = crate::common::SceneFixture::new(
            SceneView::with_nodes(vec![
                ScaledNode {
                    bounds: rect(10.0, 10.0, 20.0, 20.0),
                    transform: first,
                },
                ScaledNode {
                    bounds: rect(10.0, 10.0, 20.0, 20.0),
                    transform: second,
                },
            ]),
            host,
        );
        let arena = WidgetArena::new();
        let mut spy = TransformSpy::new();
        let outer = Affine::translate(-5.0, -7.0).compose(Affine::scale(1.5, 0.75));
        spy.ctm = outer;
        {
            // Fixture id: explicit DetachedPaintFixture owns this paint.
            let mut ctx = PaintCtx::new(
                &mut spy,
                ComputedStyle::root_default(),
                1.0,
                WidgetId::from_raw(NonZeroU64::new(0x5CA2).unwrap()),
                &arena,
            );
            view.paint(&mut ctx, host);
        }
        let anchor = outer.compose(Affine::translate(37.0, 53.0));
        assert_eq!(
            spy.fill_ctms,
            vec![anchor.compose(first), anchor.compose(second)]
        );
        assert_eq!(spy.ctm, outer);
        assert!(spy.stack.is_empty());
        // Host origin + first-node transform of a genuine interior point.
        assert_eq!(
            view.hit_test_window_point(openapp_geo::space::Point::new(67.0, 98.0)),
            Some(0)
        );
    });
}
