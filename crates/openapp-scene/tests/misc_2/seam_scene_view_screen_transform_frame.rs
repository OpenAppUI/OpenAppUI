//! Behavioral witness — `SceneView::paint` MUST build the §10.3 viewport cull
//! AABB from ALL FOUR mapped node corners, and MUST anchor both paint AND cull
//! to the SceneView's allotted `bounds.origin` (a single, consistent screen
//! frame). Two related screen-transform defects share the screen-transform
//! construction in `crates/openapp-scene/src/scene_view.rs`; this witness pins
//! both, driving the PRODUCTION `SceneView::paint` body directly.
//!
//! # (A) ROTATED-VIEWPORT FALSE-CULL
//!
//! The cull (`scene_view.rs` ~:423-437) maps only `p0 = node origin` and
//! `p1 = origin + size` through `screen_tx` and takes the min/max of just
//! those TWO diagonal points as the node's screen AABB. That bounds the mapped
//! quad ONLY when `screen_tx` is axis-aligned. `Viewport::to_affine`
//! (`viewport.rs:220`) composes a rotation, so under a rotated viewport the
//! true rotated rect extends beyond the 2-corner box: the OTHER diagonal —
//! corners `(origin.x + w, origin.y)` and `(origin.x, origin.y + h)` — is
//! ignored, so the 2-corner AABB can collapse to a degenerate sliver that the
//! cull's `bounds.intersects(node_screen)` then reports as NOT overlapping →
//! the node's `paint()` body is skipped (`continue` ~:438) even though the
//! node is genuinely on-screen. (Hit-test inverts the FULL transform and still
//! finds the node — clickable-but-not-painted.) FIX: map ALL FOUR corners
//! through `screen_tx`, then min/max.
//!
//! # (B) PAINT/CULL IGNORE `bounds.origin`
//!
//! `SceneView::paint` composes only `viewport_aff.compose(node_tx)`
//! (`scene_view.rs` ~:456) with NO `translate(bounds.origin)` — the whole
//! scene anchors to window `(0,0)` instead of the SceneView's allotted rect.
//! The cull (`~:438`) then mixes two coordinate frames: it intersects the
//! window-origin node AABB against the `bounds` rect (which is at the
//! SceneView's real origin). The canonical layout (`ARCHITECTURE.md:605`) is a
//! SceneView canvas surrounded by sidebar/toolbar chrome → a non-zero
//! `bounds.origin` is the EXPECTED case, so a node that SHOULD be on-screen
//! (given the offset) is wrongly culled, and any node that does paint lands at
//! the wrong window position. FIX: incorporate `bounds.origin` into the screen
//! transform for BOTH paint AND cull (one consistent frame).
//!
//! # The observables (band-aid-immune)
//!
//! Two LOCAL recording painters (openapp-paint only — no shared MockPainter):
//!
//!  * `TagRecorder` records each `fill_rect` COLOR TAG. Each node fills its
//!    bounds with a unique tag in its OWN `paint()` body, so a tag PRESENT
//!    iff that node's paint body ran (survived the cull). This observes the
//!    REAL downstream draw call — `SceneView::paint` has no return value, so
//!    a node's tag stays out only when its body genuinely never runs.
//!  * `TransformSpy` composes every transform op it receives into a live CTM
//!    (exactly as a real canvas does) and snapshots that CTM at each
//!    `fill_rect`. This reads the GENUINE matrix `SceneView` pushed onto the
//!    painter — not a return value or trace proxy.
//!
//! Both witnesses drive a `with_nodes` view through a directly-constructed
//! `PaintCtx`, so the INLINE node-paint loop (the defect site) runs. (Under
//! the canvas contract this inline loop is THE scene paint path in every
//! lifecycle state — `register_children` is a no-op and the runtime's
//! `paint_subtree` never touches scene nodes.) `PaintCtx::new` takes `&ComputedStyle`; that is a TEST-ONLY dev-dep
//! already wired in `Cargo.toml` — no production `openapp-scene → openapp-style`
//! edge.
//!
//! # AP#18 revert-replay
//!
//! Recorded in the commit message: reverting the production fix (back to the
//! 2-corner cull AABB + the `bounds.origin`-free screen transform) flips both
//! tests RED again; restoring greens them. The flip is driven solely by the
//! screen-transform construction, not by a proxy.
//!
//! Run (single target only):
//!
//! ```text
//! cargo test -p openapp-scene \
//!   --test seam_scene_view_screen_transform_frame
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size, WidgetId};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent};
use openapp_scene::{SceneNode, SceneView, Viewport};
use openapp_signals::SignalScope;
use openapp_style::ComputedStyle;
use openapp_widget::{EventCtx, InterceptionStack, PaintCtx, Renderable, Widget, WidgetArena};

// ───────────────────────────────────────────────────────────────────────────
// Main-thread harness — `SceneView::new` / `with_nodes` constructs a
// `Signal<Viewport>`, and openapp-signals requires every Signal touch to land
// on the SAME worker thread. Mirror of the sibling cull / paint-affine
// witnesses' `on_main` shim.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ── Local recording painter: which node paint bodies ran (color tags) ───────

struct TagRecorder {
    fills: Vec<Color>,
}

impl TagRecorder {
    fn new() -> Self {
        Self { fills: Vec::new() }
    }
    fn tag_present(&self, tag: Color) -> bool {
        self.fills.contains(&tag)
    }
}

impl openapp_paint::PainterSealForTest for TagRecorder {}
impl Painter for TagRecorder {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn concat(&mut self, _: Affine) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        _rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        if let Paint::Solid(c) = paint {
            self.fills.push(*c);
        }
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

// ── Local transform-composing spy: the CTM active at each fill_rect ─────────
//
// Models a canvas CTM: each op post-multiplies, save/restore push/pop, and
// `fill_rect` snapshots the live CTM — mirroring `SkiaPainter` / `Canvas`.

struct TransformSpy {
    ctm: Affine,
    stack: Vec<Affine>,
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

// ── A scene node that paints a uniquely-tagged fill_rect in its own body ─────

struct TagNode {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    tag: Color,
    transform: Affine,
}

impl Renderable for TagNode {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for TagNode {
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
        "TagNode"
    }
}

impl SceneNode for TagNode {
    fn paint_scene(
        &self,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        // GENUINE downstream effect: the node's own body ran and emitted its
        // tag at the scene-local bounds SceneView forwarded. The CTM active
        // here is whatever SceneView composed onto the painter.
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.tag));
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

fn widget_id(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
}

// ── A scene node whose `handle` returns Handled, so a hit is observable ──────
//
// (B-CLICK 3) needs a node that DISTINGUISHES "the SceneView's handle arm
// reached me" (Handled) from "the SceneView never hit me and fell through"
// (Ignored). TagNode::handle returns Ignored on a hit too, which is
// indistinguishable from the no-hit fall-through; HitMarkNode returns Handled
// on any forwarded event.

struct HitMarkNode {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    transform: Affine,
}

impl Renderable for HitMarkNode {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for HitMarkNode {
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
        "HitMarkNode"
    }
}

impl SceneNode for HitMarkNode {
    fn handle_scene(
        &self,
        _ctx: &mut EventCtx<'_>,
        _ev: &UiEvent<openapp_geo::space::Local>,
    ) -> EventResult {
        // Forwarded-to → Handled. The SceneView only forwards on a HIT, so a
        // Handled here proves the handle arm hit-tested this node successfully.
        EventResult::Handled
    }

    fn paint_scene(
        &self,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(OFFSET_TAG));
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

/// A recorder that captures BOTH the per-node tag (which paint bodies ran) AND
/// the CTM active at each `fill_rect` (the genuine matrix SceneView pushed),
/// in a single paint pass — so one node set drives both observables.
struct DualRecorder {
    tag: TagRecorder,
    spy: TransformSpy,
}

impl DualRecorder {
    fn new() -> Self {
        Self {
            tag: TagRecorder::new(),
            spy: TransformSpy::new(),
        }
    }
}

impl openapp_paint::PainterSealForTest for DualRecorder {}
impl Painter for DualRecorder {
    fn save(&mut self) {
        self.spy.save();
    }
    fn restore(&mut self) {
        self.spy.restore();
    }
    fn translate(&mut self, dx: f32, dy: f32) {
        self.spy.translate(dx, dy);
    }
    fn scale(&mut self, sx: f32, sy: f32) {
        self.spy.scale(sx, sy);
    }
    fn rotate(&mut self, radians: f32) {
        self.spy.rotate(radians);
    }
    fn concat(&mut self, transform: Affine) {
        self.spy.concat(transform);
    }
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        // Record BOTH the tag and the live CTM at this fill.
        self.spy.fill_rect(rect, paint);
        if let Paint::Solid(c) = paint {
            self.tag.fills.push(*c);
        }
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

fn paint_inline_dual(
    nodes: Vec<TagNode>,
    viewport: Viewport,
    paint_rect: Rect<openapp_geo::space::Committed>,
) -> DualRecorder {
    let expect_count = nodes.len();
    let view: crate::common::SceneFixture<TagNode> = crate::common::SceneFixture::new(
        SceneView::with_nodes(nodes),
        openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
    );
    view.set_viewport(viewport);
    assert_eq!(
        view.node_count(),
        expect_count,
        "fixture: the un-registered SceneView must hold all inline nodes; a \
         drained buffer would paint nothing and mask the assertions"
    );
    let style = ComputedStyle::root_default();
    let arena = WidgetArena::new();
    let mut rec = DualRecorder::new();
    {
        let mut ctx = PaintCtx::new(&mut rec, style.clone(), 1.0, widget_id(0xC0FF_EE03), &arena);
        view.paint(&mut ctx, paint_rect);
    }
    rec
}

fn affine_approx_eq(actual: Affine, expected: [f32; 6]) -> bool {
    actual
        .as_array()
        .iter()
        .zip(expected.iter())
        .all(|(a, b)| (a - b).abs() < 1e-3)
}

const ROT_TAG: Color = Color::rgba(0xAB, 0xCD, 0xEF, 0xFF);
const OFFSET_TAG: Color = Color::rgba(0x12, 0x34, 0x56, 0xFF);

// ───────────────────────────────────────────────────────────────────────────
// (A) ROTATED-VIEWPORT FALSE-CULL
//
// A 160×160 square node at scene origin (0,0), painted under a 45° viewport
// (zoom 1, pan (128,-14)) and a 200×200 paint rect at (0,0). The viewport maps
// the node's four corners to a diamond:
//     origin       (0,0)     -> ( 128.0, -14.0)   = p0
//     (160,0)                 -> ( 241.1,  99.1)
//     (0,160)                 -> (  14.9,  99.1)
//     (160,160)               -> ( 128.0, 212.3)  = p1
// The node's CENTROID (80,80) maps to (128, 99) — solidly INSIDE the 200×200
// viewport — and the diamond covers a large area of it: the node is plainly
// on-screen.
//
// The BUGGY 2-corner cull uses only p0 and p1, whose x-coords are EQUAL (128),
// so its AABB is a DEGENERATE zero-width vertical sliver at x=128:
//     min_x=max_x=128, width=|128-128|=0.
// `Rect::intersects` returns false for a zero-width rect → the cull SKIPS the
// node → its paint body never runs → ROT_TAG absent. (Hit-test inverts the
// FULL transform and still finds it — clickable-but-not-painted.)
//
// The CORRECT 4-corner cull AABB is x∈[14.9,241.1], y∈[-14,212.3], which
// intersects the 200×200 viewport massively → the node MUST paint → ROT_TAG
// present. This is the load-bearing RED assertion.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn rotated_viewport_does_not_false_cull_on_screen_node() {
    on_main(|| {
        let viewport = Viewport::IDENTITY
            .with_rotation(std::f32::consts::FRAC_PI_4) // 45°
            .with_pan(Point::new(128.0, -14.0));

        let rec = paint_inline_dual(
            vec![TagNode {
                bounds: rect(0.0, 0.0, 160.0, 160.0),
                tag: ROT_TAG,
                transform: Affine::IDENTITY,
            }],
            viewport,
            rect(0.0, 0.0, 200.0, 200.0),
        );

        // Sanity: confirm the 2-corner box really is the degenerate sliver the
        // bug produces, so the RED below is attributable to the cull math (not
        // a fixture drift). p0 and p1 map to the same x (128) → zero width.
        let screen_tx = viewport.to_affine(); // node_tx = identity
        let p0: Point<openapp_geo::space::Local> = screen_tx.transform_point(Point::new(0.0, 0.0));
        let p1: Point<openapp_geo::space::Local> =
            screen_tx.transform_point(Point::new(160.0, 160.0));
        assert!(
            (p0.x - p1.x).abs() < 1e-2,
            "fixture invariant: the two diagonal corners must map to the same \
             x so the buggy 2-corner AABB collapses to a zero-width sliver; \
             got p0.x={}, p1.x={}",
            p0.x,
            p1.x
        );

        // THE LOAD-BEARING RED ASSERTION. The node is unambiguously on-screen
        // (centroid maps to (128,99) inside the 200×200 viewport; the rotated
        // diamond covers a large area of it), so its 4-corner screen AABB
        // intersects the paint rect → it MUST paint. Today the cull builds the
        // AABB from only the p0/p1 diagonal (scene_view.rs ~:423-437); under
        // the 45° viewport those two corners share x=128, so the AABB is a
        // zero-width sliver, `bounds.intersects` is false, and the node is
        // wrongly culled → ROT_TAG ABSENT → this FAILS.
        assert!(
            rec.tag.tag_present(ROT_TAG),
            "(A) a rotated-viewport node that is genuinely on-screen MUST \
             paint. The 160×160 node at scene origin maps (under the 45° \
             viewport) to a diamond whose centroid (128,99) is INSIDE the \
             200×200 viewport, so its 4-corner screen AABB \
             (x∈[14.9,241.1], y∈[-14,212.3]) intersects the paint rect. But \
             the §10.3 cull builds the screen AABB from only the 2 diagonal \
             corners p0=origin and p1=origin+size (scene_view.rs ~:423-437); \
             under this rotation those map to the SAME x (128), so the AABB \
             collapses to a zero-width sliver, `bounds.intersects` is false, \
             and the node is FALSE-CULLED — clickable (hit-test inverts the \
             full transform) but never painted. FIX: map ALL FOUR corners \
             then min/max. Recorded fills = {:?}",
            rec.tag.fills
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// (B) PAINT/CULL IGNORE bounds.origin
//
// IDENTITY viewport, but the SceneView is allotted a rect at a NON-ZERO origin
// (300,300)..(500,500) — the canonical chrome-surrounded-canvas layout. A node
// at scene bounds (10,10,40,40) should paint at SCREEN (310,310)..(350,350),
// inside the allotted rect.
//
// Today `SceneView::paint` composes only `viewport_aff · node_tx` (=identity)
// with NO `translate(bounds.origin)` (scene_view.rs ~:456), so:
//   * the cull (~:438) intersects the node's WINDOW-origin AABB (10,10,40,40)
//     against `bounds`=(300,300,200,200) — two different frames — which do NOT
//     overlap → the node is wrongly CULLED → OFFSET_TAG absent (the RED), AND
//   * any node that did paint would land at window (10,10), not (310,310).
//
// FIX: incorporate `bounds.origin` into the screen transform for BOTH paint
// and cull. Then the node's screen AABB is (310,310,40,40), which intersects
// `bounds` → it paints, and the CTM at its fill carries translate(300,300).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn non_zero_bounds_origin_paints_and_culls_in_one_frame() {
    on_main(|| {
        let rec = paint_inline_dual(
            vec![TagNode {
                // Scene bounds near the SceneView's local origin; under the
                // identity viewport it should land just inside the allotted
                // rect once bounds.origin is honoured.
                bounds: rect(10.0, 10.0, 40.0, 40.0),
                tag: OFFSET_TAG,
                transform: Affine::IDENTITY,
            }],
            Viewport::IDENTITY,
            // The SceneView's allotted rect: a 200×200 canvas at (300,300),
            // surrounded by chrome (ARCHITECTURE.md:605 canonical layout).
            rect(300.0, 300.0, 200.0, 200.0),
        );

        // (B1) THE LOAD-BEARING RED ASSERTION. The node MUST paint: with
        // bounds.origin honoured its screen rect is (310,310,40,40), inside
        // the allotted (300,300,200,200) canvas. Today the cull intersects
        // the node's window-origin AABB (10,10,40,40) against bounds
        // (300,300,200,200) — disjoint frames — so it is wrongly culled →
        // OFFSET_TAG ABSENT → this FAILS.
        assert!(
            rec.tag.tag_present(OFFSET_TAG),
            "(B) a SceneView at non-zero bounds.origin must paint a node that \
             lies inside its allotted rect. The node at scene (10,10,40,40) \
             should map to screen (310,310,40,40), inside the (300,300,200,200) \
             canvas. But SceneView::paint composes only viewport·node_tx with \
             no translate(bounds.origin) (scene_view.rs ~:456), so the cull \
             (~:438) intersects the WINDOW-origin AABB (10,10,40,40) against \
             the bounds rect (300,300,200,200) — different frames — and wrongly \
             CULLS the node. FIX: incorporate bounds.origin into the screen \
             transform for BOTH paint and cull. Recorded fills = {:?}",
            rec.tag.fills
        );

        // (B2) Position witness: the CTM active at the node's fill must carry
        // the bounds.origin translation. Under the identity viewport + node
        // transform, the only translation in the CTM should be
        // translate(300,300). A bounds.origin-free path leaves it IDENTITY
        // (the node painted at window (10,10) — wrong screen position).
        assert_eq!(
            rec.spy.fill_ctms.len(),
            1,
            "the node must paint exactly once (precondition for the CTM check); \
             recorded {} fills",
            rec.spy.fill_ctms.len()
        );
        let ctm = rec.spy.fill_ctms[0];
        assert!(
            affine_approx_eq(ctm, [1.0, 0.0, 0.0, 1.0, 300.0, 300.0]),
            "(B) the CTM at the node's fill_rect must carry the SceneView's \
             bounds.origin translation. Expected translate(300,300) = \
             [1,0,0,1,300,300] (identity viewport + identity node transform); \
             got {:?}. An identity CTM means the scene was anchored to window \
             (0,0) instead of the allotted (300,300) canvas — the node painted \
             at the wrong screen position. FIX: incorporate bounds.origin into \
             the screen transform.",
            ctm.as_array()
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// (B-CLICK) HIT-TEST/INPUT must anchor to bounds.origin too — the INVERSE of
// (B)'s paint-side anchor.
//
// (B) anchored PAINT + CULL to `bounds.origin`. But `SceneView::paint` is the
// only place the SceneView learns its allotted rect: the input path —
// `hit_test_window_point` (which takes NO bounds param) and the
// `Widget::handle` MouseDown arm (which is handed a WINDOW-GLOBAL event
// `pos` by the runtime, dispatch.rs:385, with NO widget-local translation) —
// computed `viewport.screen_to_scene(pos)` from the raw window-global point,
// IGNORING `bounds.origin`. So a node PAINTED at screen (310,310) (because
// paint honours the (300,300) origin) was HIT-TESTED at scene (310,310) →
// MISSED, while a stale click at the OLD un-anchored (10,10) window position
// hit it. That is the exact inverse of (B)'s paint divergence and breaks the
// paint↔hit-test consistency ship-gate (scene_view.rs ~:322).
//
// FIX: the SceneView records its painted bounds (a `Cell<Rect>`
// `last_painted_bounds`, the established widget idiom — ScrollArea/Slider/
// SplitView), and `hit_test_window_point` / the `handle` MouseDown arm subtract
// that origin from the screen point before `screen_to_scene`. Then a click at
// screen (origin + p) maps to the SAME scene point paint rendered there.
//
// Fixture (the task's canonical case): a 40×40 node at scene (310,310,40,40),
// a SceneView allotted rect at origin (300,300), IDENTITY viewport. Paint maps
// scene (310,310) through translate(300,300)·identity → painted SCREEN rect
// (610,610,40,40). Two observables, both flipped by the origin subtraction:
//   * click at the PAINTED screen position (630,630) → anchored
//     screen_to_scene((630,630)−(300,300)) = (330,330) ∈ [310,350) → HIT.
//     Un-anchored: screen_to_scene((630,630)) = (630,630) ∉ [310,350) → None.
//   * click at the OLD un-anchored window position (330,330) → anchored
//     screen_to_scene((330,330)−(300,300)) = (30,30) ∉ [310,350) → None.
//     Un-anchored: (330,330) ∈ [310,350) → wrongly Some. Pins that the
//     subtraction actually happens (a no-op subtraction leaves this Some).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn non_zero_bounds_origin_anchors_hit_test_to_painted_frame() {
    on_main(|| {
        // Node at scene (310,310,40,40); SceneView allotted rect at origin
        // (300,300). IDENTITY viewport.
        let node = TagNode {
            bounds: rect(310.0, 310.0, 40.0, 40.0),
            tag: OFFSET_TAG,
            transform: Affine::IDENTITY,
        };
        let view: crate::common::SceneFixture<TagNode> = crate::common::SceneFixture::new(
            SceneView::with_nodes(vec![node]),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.set_viewport(Viewport::IDENTITY);

        // The SceneView must learn its allotted bounds.origin. In production
        // that happens in `paint()`; drive one paint so the recorded origin is
        // (300,300).
        let bounds = rect(300.0, 300.0, 400.0, 400.0);
        let style = ComputedStyle::root_default();
        let arena = WidgetArena::new();
        let mut rec = DualRecorder::new();
        {
            let mut ctx =
                PaintCtx::new(&mut rec, style.clone(), 1.0, widget_id(0xC0FF_EE04), &arena);
            view.paint(&mut ctx, bounds);
        }

        // Paint maps the node's scene rect (310,310,40,40) through
        // translate(300,300)·identity → painted SCREEN rect (610,610,40,40).
        //
        // (B-CLICK 1) A click at the PAINTED screen position (630,630) must
        // resolve to the node: anchored, screen_to_scene((630,630) −
        // (300,300)) = (330,330) ∈ the node's scene rect [310,350) → Some(0).
        // The un-anchored bug computes screen_to_scene((630,630)) = (630,630)
        // ∉ [310,350) → None. So this assertion FAILS pre-fix (None) and passes
        // post-fix (Some(0)).
        assert_eq!(
            view.hit_test_window_point(Point::new(630.0, 630.0)),
            Some(0),
            "(B-CLICK) a click at the node's PAINTED screen position (630,630) \
             must hit it. Paint anchors the node to bounds.origin (300,300) so \
             it renders at screen (610,610,40,40); hit-test must subtract the \
             SAME origin: screen_to_scene((630,630)−(300,300)) = (330,330) ∈ \
             the node's scene rect [310,350). The un-anchored path computes \
             screen_to_scene((630,630)) = (630,630), which misses → None. FIX: \
             record the painted bounds and subtract bounds.origin in \
             hit_test_window_point before screen_to_scene."
        );

        // (B-CLICK 2) The OLD un-anchored screen position (330,330) — which the
        // bug treated as the hit point for the (300,300)-origin frame — must
        // now MISS: anchored, screen_to_scene((330,330) − (300,300)) = (30,30)
        // ∉ the node's scene rect [310,350) → None. The un-anchored bug maps
        // (330,330) → scene (330,330) ∈ [310,350) → Some(0). So this assertion
        // FAILS pre-fix (Some(0)) and passes post-fix (None).
        assert_eq!(
            view.hit_test_window_point(Point::new(330.0, 330.0)),
            None,
            "(B-CLICK) a click at the OLD un-anchored window position (330,330) \
             must now MISS. With bounds.origin (300,300) honoured, \
             screen_to_scene((330,330)−(300,300)) = (30,30), outside the node's \
             scene rect [310,350) → None. The un-anchored bug maps (330,330) → \
             scene (330,330) ∈ [310,350) → wrongly Some(0). This pins that the \
             origin subtraction actually happens (a no-op subtraction would \
             leave this Some(0))."
        );

        // (B-CLICK 3) The `Widget::handle` MouseDown arm must anchor the
        // SAME way (it mirrors hit_test_window_point's coordinate math —
        // scene_view.rs ~:527). A MouseDown at the painted screen position
        // (630,630) must reach the node's handler (TagNode returns Ignored, but
        // the SCENE-VIEW arm only `return`s the node's result when it HIT — an
        // un-anchored arm would never reach the node and fall through to the
        // SceneView's own EventResult::Ignored on the no-hit path). We assert
        // the hit-vs-miss split observably: a hit at (630,630), a miss at
        // (330,330). TagNode::handle returns Ignored either way, so we observe
        // via a node that DISTINGUISHES hit (Handled) from no-hit.
        //
        // Reuse the same geometry with a HitMarkNode that returns Handled.
        let marked: crate::common::SceneFixture<HitMarkNode> = crate::common::SceneFixture::new(
            SceneView::with_nodes(vec![HitMarkNode {
                bounds: rect(310.0, 310.0, 40.0, 40.0),
                transform: Affine::IDENTITY,
            }]),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        marked.set_viewport(Viewport::IDENTITY);
        {
            let mut rec2 = DualRecorder::new();
            let mut ctx2 = PaintCtx::new(
                &mut rec2,
                style.clone(),
                1.0,
                widget_id(0xC0FF_EE05),
                &arena,
            );
            marked.paint(&mut ctx2, bounds);
        }
        // Drive `handle` through a real EventCtx (the seam_gate_11 harness
        // pattern: SignalScope + InterceptionStack + focus-request slot).
        let down_hit = openapp_platform::input_recipe::MouseDown {
            button: MouseButton::Left,
            pos: Point::new(630.0, 630.0),
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let down_miss = openapp_platform::input_recipe::MouseDown {
            button: MouseButton::Left,
            pos: Point::new(330.0, 330.0),
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let hit_res = {
            let scope = SignalScope::new();
            let mut interception = InterceptionStack::new();
            let mut focus_request = openapp_widget::DispatchEffects::default();
            let mut ectx = EventCtx::new(&scope, &mut interception, &mut focus_request);
            marked.handle(&mut ectx, &down_hit)
        };
        // Finish the first click: outside events during a held gesture correctly
        // follow pointer capture, so the miss must be a separate gesture.
        {
            let scope = SignalScope::new();
            let mut interception = InterceptionStack::new();
            let mut effects = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut effects);
            let up = openapp_platform::input_recipe::MouseUp {
                button: MouseButton::Left,
                pos: Point::new(630.0, 630.0),
                modifiers: Modifiers::NONE,
            }
            .build();
            assert_eq!(marked.handle(&mut ctx, &up), EventResult::Handled);
        }
        let miss_res = {
            let scope = SignalScope::new();
            let mut interception = InterceptionStack::new();
            let mut focus_request = openapp_widget::DispatchEffects::default();
            let mut ectx = EventCtx::new(&scope, &mut interception, &mut focus_request);
            // End the preceding press. While capture is active, subsequent
            // pointer events intentionally reach the captured node even when
            // outside its hit region; this oracle measures a fresh hit test.
            marked.handle(
                &mut ectx,
                &openapp_platform::input_recipe::MouseUp {
                    button: MouseButton::Left,
                    pos: Point::new(630.0, 630.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            marked.handle(&mut ectx, &down_miss)
        };
        assert_eq!(
            hit_res,
            EventResult::Handled,
            "(B-CLICK/handle) a MouseDown at the node's PAINTED screen position \
             (630,630) must reach the node's handler (HitMarkNode returns \
             Handled). The handle MouseDown arm must subtract bounds.origin \
             (300,300) before screen_to_scene exactly like hit_test_window_point \
             — un-anchored it computes scene (630,630), misses, and the \
             SceneView falls through to Ignored."
        );
        assert_eq!(
            miss_res,
            EventResult::Ignored,
            "(B-CLICK/handle) a MouseDown at the OLD un-anchored window position \
             (330,330) must MISS (anchored scene (30,30) ∉ node) → SceneView \
             returns Ignored. The un-anchored bug would wrongly reach the node \
             (scene (330,330) ∈ [310,350)) and return Handled."
        );
    });
}
