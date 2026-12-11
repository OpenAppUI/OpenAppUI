//! fix61 / CARD SCENEVIEW — two latent SceneView defects, shared file
//! (`crates/openapp-scene/src/scene_view.rs`):
//!
//! ## Bug #7 (MED) — zero-extent nodes are culled from PAINT but stay CLICKABLE
//!
//! `SceneView::paint` (scene_view.rs:563) culls a node whose screen-space
//! AABB does not intersect the paint rect via `if !bounds.intersects(
//! node_screen) { continue; }`. `openapp_geo::Rect::intersects`
//! (rect.rs:104-110) returns `false` for ANY zero-extent rect (width <= 0 OR
//! height <= 0). A thin axis / connector / divider node — `scene_bounds`
//! with zero height (a horizontal rule) or zero width (a vertical rule) —
//! therefore maps to a zero-extent `node_screen` and is ALWAYS culled, even
//! when it sits dead-center on the viewport. But the INPUT path
//! (`hit_test_window_point` / the MouseDown arm) does NO area cull: a thin
//! node that overrides `scene_hit_test` with a perpendicular tolerance band
//! (exactly what a real connector / divider does — a 1px line is grabbable
//! with a few px of slop) stays clickable. Result: painted-but-not-clickable
//! is the documented divergence; the ACTUAL divergence here is the inverse —
//! **clickable-but-never-painted**, which still violates the
//! paint↔hit-test consistency ship-gate (PLAN §8.5 #2). The fix inflates
//! `node_screen` by a small epsilon before the cull so an ON-viewport thin
//! node passes the intersection test (its band shows up under the cursor AND
//! on screen) while a FAR-OFF thin node still culls.
//!
//! RED today: the on-viewport zero-height (and zero-width) thin node's
//! `paint()` body never runs → its tag is ABSENT from the recorder, while
//! the SAME node IS hit-testable. GREEN after the epsilon-inflate fix: the
//! on-viewport thin node paints (tag PRESENT) AND a far-off thin node still
//! culls (tag ABSENT) AND a 2px control still paints (tag PRESENT).
//!
//! ## Bug #11 (LOW) — programmatic viewport mutation never self-repaints
//!
//! `SceneView::set_viewport` / `pan_by` / `zoom_at` / `rotate_at`
//! (scene_view.rs:256-280) write the `viewport_cell` (read by paint) + the
//! `viewport` signal (read by mini-map / overlay subscribers), but the
//! SceneView's OWN `paint` body reads `viewport_cell`, not `viewport.get()`,
//! so the SceneView never self-subscribes to its viewport signal. A
//! PROGRAMMATIC mutation (called outside any `UiEvent` dispatch — e.g. a
//! "reset view" button handler, an animation tick, a fit-to-content call)
//! therefore marks NO widget dirty and owes NO paint: the SceneView's own
//! rendering is stale until some unrelated frame happens. (Gesture-driven
//! mutation only "works" because the originating `UiEvent`'s frame repaints
//! the world anyway.) The fix: `set_viewport` requests a repaint of the
//! SceneView's OWN `WidgetId` (learned via the `widget_id_sink` binding the
//! arena writes at insert time) by enqueueing `(own_id, PaintOnly)` on the
//! pending-widget-dirty queue + owing a paint — WITHOUT introducing a
//! `viewport.get()` borrow inside the paint walk. Because `pan_by` /
//! `zoom_at` / `rotate_at` all funnel through `set_viewport`, fixing it
//! covers every programmatic mutator.
//!
//! RED today: after a programmatic `set_viewport`,
//! `SignalRuntime::take_pending_widget_dirty()` does NOT contain the
//! SceneView's id (the SceneView has no `widget_id_sink`, so it cannot even
//! learn its own id, and `set_viewport` enqueues nothing). GREEN after the
//! fix: the queue contains `(own_id, PaintOnly)`.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! cargo test -p openapp-scene \
//!   --test seam_fix61_sceneview_zero_extent_and_programmatic_repaint
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size, WidgetId};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_scene::{SceneNode, SceneView, Viewport};
use openapp_signals::{FieldTag, SignalRuntime};
use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};

// ───────────────────────────────────────────────────────────────────────────
// Main-thread harness — `SceneView::new` constructs a `Signal<Viewport>`, and
// openapp-signals requires every Signal touch (and `take_pending_widget_dirty`)
// to land on the SAME worker thread. Mirror of the crate's own seam-gate
// `on_main` shim.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

fn rect<S>(x: f32, y: f32, w: f32, h: f32) -> Rect<S> {
    Rect {
        origin: Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Bug #7 apparatus — a recording Painter that captures every `fill_rect` color
// tag, plus a thin SceneNode that paints a uniquely-tagged `fill_rect` in its
// OWN paint body AND overrides `scene_hit_test` with a perpendicular tolerance
// band so a zero-extent node is genuinely CLICKABLE (the realistic connector /
// divider / axis shape the card describes).
// ═══════════════════════════════════════════════════════════════════════════

// ── Local recording painter (band-aid-immune observer) ─────────────────────
//
// Records every `fill_rect` SOLID color it receives, in paint order. This
// observes the REAL `fill_rect` a node's own paint body emits — not
// SceneView's return value (it has none), not a NextWake / trace flag. The
// only way a node's tag stays out of the recorder is for its `paint()` body
// to never run (i.e. the cull suppressed it).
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

/// A thin (axis-aligned, possibly zero-extent) scene node. Paints a uniquely
/// tagged `fill_rect` as its "I painted" marker, and — crucially — overrides
/// `scene_hit_test` with a perpendicular tolerance band so even a zero-extent
/// node is genuinely CLICKABLE (the realistic connector / divider / axis
/// shape). The IDENTITY `scene_transform` + IDENTITY viewport make screen
/// space == scene space.
struct ThinNode {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    tag: Color,
    /// Half-width of the grab band, in scene-local px (a real 1px divider is
    /// grabbable with a few px of slop on the thin axis).
    grab: f32,
}

impl Renderable for ThinNode {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ThinNode {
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
        "ThinNode"
    }
}

impl SceneNode for ThinNode {
    fn paint_scene(
        &self,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        // GENUINE downstream effect: the node's own paint body ran and emitted
        // its tag. The cull suppresses THIS call for a culled node.
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.tag));
    }

    fn scene_bounds(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        self.bounds
    }
    fn z_index(&self) -> i32 {
        0
    }
    fn scene_transform(&self) -> Affine {
        Affine::IDENTITY
    }
    /// A tolerance band: a point within `grab` px of the (thin) rect on EITHER
    /// axis hits. This makes a zero-extent rect (which `Rect::contains` would
    /// never report a hit on) genuinely clickable — the connector / divider /
    /// axis idiom.
    fn scene_hit_test(&self, point: openapp_geo::space::Point<openapp_geo::space::Local>) -> bool {
        let x0 = self.bounds.origin.x - self.grab;
        let x1 = self.bounds.origin.x + self.bounds.size.width + self.grab;
        let y0 = self.bounds.origin.y - self.grab;
        let y1 = self.bounds.origin.y + self.bounds.size.height + self.grab;
        point.x >= x0 && point.x <= x1 && point.y >= y0 && point.y <= y1
    }
}

/// Drive the PRODUCTION `SceneView::paint` on an UN-registered (inline-node)
/// view through a directly-constructed `PaintCtx`, and return the recorder.
///
/// The view is built via `with_nodes` and NEVER inserted into an arena, so its
/// inline `Vec<N>` survives and the `Renderable::paint` inline node loop runs.
/// The viewport is IDENTITY (the `SceneView::new` default), so the `200×200`
/// paint rect IS the screen-space viewport against which the cull tests each
/// node's screen-space AABB.
fn paint_inline_thin(nodes: Vec<ThinNode>) -> TagRecorder {
    let n = nodes.len();
    let view: crate::common::SceneFixture<ThinNode> = crate::common::SceneFixture::new(
        SceneView::with_nodes(nodes),
        openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
    );
    assert_eq!(
        view.node_count(),
        n,
        "fixture: the un-registered SceneView must hold all inline nodes; a \
         drained buffer would paint nothing and mask the cull assertion"
    );
    let style = ComputedStyle::root_default();
    let arena = WidgetArena::new();
    let mut recorder = TagRecorder::new();
    {
        let mut ctx = PaintCtx::new(
            &mut recorder,
            style.clone(),
            1.0,
            WidgetId::from_raw(NonZeroU64::new(0xF1_C7).unwrap()),
            &arena,
        );
        view.paint(&mut ctx, rect(0.0, 0.0, 200.0, 200.0));
    }
    recorder
}

const THIN_H_TAG: Color = Color::rgba(0x10, 0x20, 0x30, 0xFF); // zero-HEIGHT, on viewport
const THIN_W_TAG: Color = Color::rgba(0x40, 0x50, 0x60, 0xFF); // zero-WIDTH, on viewport
const THIN_OFF_TAG: Color = Color::rgba(0x70, 0x80, 0x90, 0xFF); // zero-height, FAR off viewport
const CONTROL_TAG: Color = Color::rgba(0xA0, 0xB0, 0xC0, 0xFF); // 2px control, on viewport
const EDGE_TAG: Color = Color::rgba(0xD0, 0xE0, 0xF0, 0xFF); // zero-width, exactly on edge

// ───────────────────────────────────────────────────────────────────────────
// Bug #7 — LOAD-BEARING: a zero-HEIGHT thin node dead-center MUST paint
// (>=1 draw call) AND stay clickable; a far-off thin node still culls; a 2px
// control still paints. RED today: the on-viewport zero-extent node is culled
// by `!bounds.intersects(node_screen)` (Rect::intersects is false for a
// zero-extent rect) → THIN_H_TAG absent.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn zero_height_node_dead_center_paints_and_stays_clickable() {
    on_main(|| {
        // First — the CONTRACT anchor: an on-viewport zero-height node is
        // already CLICKABLE today (hit-test does no area cull, and the node's
        // tolerance-band `scene_hit_test` accepts the dead-center point). This
        // is what makes the paint-side cull a genuine paint↔hit-test
        // divergence rather than a both-sides-agree no-op.
        let clickable = {
            let v: crate::common::SceneFixture<ThinNode> = crate::common::SceneFixture::new(
                SceneView::with_nodes(vec![ThinNode {
                    bounds: rect(50.0, 100.0, 100.0, 0.0), // horizontal rule, zero height
                    tag: THIN_H_TAG,
                    grab: 4.0,
                }]),
                openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
            );
            v.hit_test_window_point(Point::new(100.0, 100.0))
        };
        assert_eq!(
            clickable,
            Some(0),
            "CONTRACT anchor: a zero-HEIGHT thin node dead-center is clickable \
             (hit-test does no area cull). The paint-side cull therefore makes \
             it clickable-but-never-painted — the paint↔hit-test divergence \
             this card closes."
        );

        // Now drive paint over the SAME node set + a far-off sibling + a 2px
        // control. The recorder reports which nodes' paint bodies ran.
        let rec = paint_inline_thin(vec![
            // zero-HEIGHT, dead-center on the 200×200 viewport. MUST paint.
            ThinNode {
                bounds: rect(50.0, 100.0, 100.0, 0.0),
                tag: THIN_H_TAG,
                grab: 4.0,
            },
            // zero-height, FAR off the viewport. MUST stay culled (an epsilon
            // inflate must NOT resurrect a far-off thin node).
            ThinNode {
                bounds: rect(5000.0, 5000.0, 100.0, 0.0),
                tag: THIN_OFF_TAG,
                grab: 4.0,
            },
            // a normal 2px control. MUST paint (sanity: the loop ran; a setup
            // failure that painted nothing trips here, not the thin assertion).
            ThinNode {
                bounds: rect(20.0, 20.0, 40.0, 2.0),
                tag: CONTROL_TAG,
                grab: 0.0,
            },
        ]);

        // (sanity) the 2px control painted — the loop ran at all.
        assert!(
            rec.tag_present(CONTROL_TAG),
            "(sanity) the 2px control node MUST paint — its tag is absent, so \
             SceneView::paint's inline loop did not run at all (setup failure, \
             NOT the zero-extent cull bug). Recorded fills = {:?}",
            rec.fills
        );

        // (anti-false-green) the far-off thin node stays culled. Asserted
        // BEFORE the load-bearing arm so a too-aggressive "never cull thin
        // nodes" band-aid surfaces HERE, not as a spurious pass below.
        assert!(
            !rec.tag_present(THIN_OFF_TAG),
            "(anti-false-green) a zero-height thin node FAR off the viewport \
             (5000,5000) must STILL be culled — the epsilon inflate must be \
             small enough to not resurrect a far-off thin node. Recorded \
             fills = {:?}",
            rec.fills
        );

        // (LOAD-BEARING) the on-viewport zero-HEIGHT node painted.
        assert!(
            rec.tag_present(THIN_H_TAG),
            "(LOAD-BEARING) a zero-HEIGHT thin node dead-center on the viewport \
             MUST paint (its paint body must run). Today SceneView::paint culls \
             it via `!bounds.intersects(node_screen)` (scene_view.rs:563), and \
             openapp_geo::Rect::intersects returns false for the zero-extent \
             node_screen (rect.rs:104) → THIN_H_TAG never reaches the recorder. \
             It IS clickable (asserted above) → clickable-but-never-painted. \
             EXPECTED RED until the epsilon-inflate cull fix lands. Recorded \
             fills = {:?}",
            rec.fills
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Bug #7 SIBLING AXIS — a zero-WIDTH thin node (vertical rule) dead-center
// MUST also paint. Mirrors the contract on the OTHER degenerate axis (the
// card: "zero-WIDTH vs zero-HEIGHT").
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn zero_width_node_dead_center_paints() {
    on_main(|| {
        let rec = paint_inline_thin(vec![ThinNode {
            bounds: rect(100.0, 50.0, 0.0, 100.0), // vertical rule, zero width
            tag: THIN_W_TAG,
            grab: 4.0,
        }]);
        assert!(
            rec.tag_present(THIN_W_TAG),
            "(sibling axis) a zero-WIDTH thin node dead-center on the viewport \
             MUST paint. Rect::intersects is false for the zero-WIDTH \
             node_screen too (rect.rs:104, width <= 0 branch) → culled today. \
             EXPECTED RED until the epsilon-inflate cull fix lands. Recorded \
             fills = {:?}",
            rec.fills
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Bug #7 EDGE — a zero-WIDTH node sitting EXACTLY on the viewport's left edge
// (x == 0) MUST paint (it overlaps the viewport on its perpendicular extent).
// Pins the "node exactly on the viewport edge" edge the card calls for, and
// guards that the epsilon inflate brings the degenerate node into the
// viewport rather than relying on a fragile sub-pixel coincidence.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn zero_width_node_on_viewport_left_edge_paints() {
    on_main(|| {
        let rec = paint_inline_thin(vec![ThinNode {
            // x == 0 (the viewport's left edge), spanning the full height.
            bounds: rect(0.0, 0.0, 0.0, 200.0),
            tag: EDGE_TAG,
            grab: 4.0,
        }]);
        assert!(
            rec.tag_present(EDGE_TAG),
            "(edge) a zero-WIDTH node exactly on the viewport's left edge \
             (x=0, spanning the full height) MUST paint — it overlaps the \
             viewport along its non-degenerate axis. EXPECTED RED until the \
             epsilon-inflate cull fix lands. Recorded fills = {:?}",
            rec.fills
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Bug #11 — programmatic viewport mutation must self-repaint the SceneView.
//
// The witness drives the REAL production binding channel the arena uses:
// `Widget::widget_id_sink()` returns the SceneView's own-id cell, and the
// arena writes the canonical id into it at insert time (arena.rs:1158-1160,
// `sink.set(Some(id))`). We perform that exact write here with a known id
// (keeping `view` on the stack so we can call the programmatic mutators), then
// call `set_viewport` OUTSIDE any UiEvent dispatch and assert the SceneView's
// own id lands on `SignalRuntime::take_pending_widget_dirty()` under
// `PaintOnly`.
//
// RED today (TWO ways, both load-bearing parts of the fix):
//   - `SceneView::widget_id_sink()` returns `None` (default) → the SceneView
//     cannot learn its own id → the `expect` below panics.
//   - even with an id, `set_viewport` enqueues nothing → the queue is empty.
// ═══════════════════════════════════════════════════════════════════════════

// A repaint identity needs a receiving node, owning window and live mount, so
// these tests mount the real canvas.
struct MountedScene(std::rc::Rc<SceneView<ThinNode>>);
impl Renderable for MountedScene {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<openapp_geo::space::Committed>) {
        self.0.paint(ctx, bounds);
    }
}
impl Widget for MountedScene {
    // The wrapper answers its inner widget's size doors.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.0.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.0.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.0.taffy_style_contribution()
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.0.geometry()
    }
    fn mount(&self, ctx: &openapp_widget::MountCtx<'_>) {
        self.0.mount(ctx);
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn mounted_scene(
    raw: u64,
) -> (
    std::rc::Rc<SceneView<ThinNode>>,
    openapp_widget::Runtime,
    WidgetId,
) {
    let view = std::rc::Rc::new(SceneView::new());
    let window = openapp_platform::WindowId::from_raw(NonZeroU64::new(raw).unwrap());
    let mut runtime = openapp_widget::Runtime::new(window);
    let (id, _) = runtime
        .arena_mut()
        .insert(Box::new(MountedScene(view.clone())));
    runtime.set_root(id);
    let mut painter = openapp_paint::test_support::MockPainter::default();
    runtime.tick(
        &[],
        Size {
            width: 200.0,
            height: 200.0,
        },
        &mut painter,
    );
    let _ = SignalRuntime::take_pending_widget_dirty_for(raw);
    (view, runtime, id)
}

#[test]
fn programmatic_set_viewport_marks_self_paint_dirty() {
    on_main(|| {
        let (view, runtime, id) = mounted_scene(0x5CE1);
        view.set_viewport(Viewport::IDENTITY.panned_by(40.0, 25.0));
        assert!(
            SignalRuntime::owner_has_pending_paint(0x5CE1),
            "the owning window must owe a paint"
        );
        runtime.apply_pending_signal_dirty();
        let bits = runtime.arena().dirty_bits_for(id).unwrap();
        assert!(bits.paint_dirty());
        assert!(
            !bits.layout_dirty(),
            "viewport mutation changes content, not allocation"
        );
        let dirty = SignalRuntime::take_pending_widget_dirty_for(0x5CE1);
        assert!(dirty
            .iter()
            .any(|(wid, tag)| *wid == id && *tag == FieldTag::PaintOnly));
    });
}

#[test]
fn programmatic_pan_zoom_rotate_each_mark_self_paint_dirty() {
    on_main(|| {
        for (label, mutate) in [
            (
                "pan_by",
                &(|v: &SceneView<ThinNode>| v.pan_by(10.0, 5.0)) as &dyn Fn(&SceneView<ThinNode>),
            ),
            (
                "zoom_at",
                &(|v: &SceneView<ThinNode>| v.zoom_at(Point::new(50.0, 50.0), 1.5))
                    as &dyn Fn(&SceneView<ThinNode>),
            ),
            (
                "rotate_at",
                &(|v: &SceneView<ThinNode>| {
                    v.rotate_at(Point::new(50.0, 50.0), std::f32::consts::FRAC_PI_4)
                }) as &dyn Fn(&SceneView<ThinNode>),
            ),
        ] {
            let (view, runtime, id) = mounted_scene(0x5CE2);
            mutate(&view);
            runtime.apply_pending_signal_dirty();
            let bits = runtime.arena().dirty_bits_for(id).unwrap();
            assert!(
                bits.paint_dirty() && !bits.layout_dirty(),
                "{label} owes paint only"
            );
            let dirty = SignalRuntime::take_pending_widget_dirty_for(0x5CE2);
            assert!(
                dirty
                    .iter()
                    .any(|(wid, tag)| *wid == id && *tag == FieldTag::PaintOnly),
                "{label} must mark its mounted canvas"
            );
        }
    });
}

#[test]
fn set_viewport_to_identical_value_no_spurious_dirty() {
    on_main(|| {
        let (view, runtime, id) = mounted_scene(0x5CE3);
        let vp = Viewport::IDENTITY.panned_by(12.0, 34.0);
        view.set_viewport(vp);
        let mut painter = openapp_paint::test_support::MockPainter::default();
        let size = Size {
            width: 200.0,
            height: 200.0,
        };
        let mut runtime = runtime;
        runtime.tick(&[], size, &mut painter);
        let _ = SignalRuntime::take_pending_widget_dirty_for(0x5CE3);
        view.set_viewport(vp);
        assert!(
            !SignalRuntime::take_pending_widget_dirty_for(0x5CE3)
                .iter()
                .any(|(wid, _)| *wid == id),
            "identical viewport does not owe a self-repaint"
        );
    });
}

#[test]
fn an_unmounted_scene_cannot_request_an_ambient_repaint() {
    on_main(|| {
        let _ = SignalRuntime::take_pending_widget_dirty();
        let view = SceneView::<ThinNode>::new();
        view.pan_by(10.0, 5.0);
        assert!(SignalRuntime::take_pending_widget_dirty().is_empty());
    });
}
