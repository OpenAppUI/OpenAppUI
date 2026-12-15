//! Behavioral witnesses for TWO `SceneView` paint↔input contract defects in
//! `crates/openapp-scene/src/scene_view.rs`. Both are *consistency* bugs: a fix
//! already landed on ONE path (hit-test / MouseDown / paint) but its sibling
//! path was left divergent, re-creating exactly the divergence the project's
//! paint↔hit-test ship-gate forbids.
//!
//! # (#5, HIGH) GESTURE FOCAL IGNORES `bounds.origin`
//!
//! `SceneView::hit_test_window_point` (scene_view.rs ~:374) and the
//! `Widget::handle` MouseDown arm (~:590) BOTH subtract
//! `self.last_painted_bounds.get().origin` from the window-global event position
//! before `Viewport::screen_to_scene`, so a click maps to the scene point paint
//! rendered under the cursor (paint composes `translate(bounds.origin)·viewport`,
//! ~:473). But the THREE viewport-GESTURE arms — `Scroll`→`apply_scroll_zoom`
//! (~:644), `Magnify`→`apply_magnify` (~:653), `Rotate`→`apply_rotate` (~:664)
//! — pass the RAW window-global `*pos` straight into the focal, so
//! `zoomed_at`/`rotated_at` pin the WRONG scene point (the one at window-local
//! `pos`, not at `pos − origin`). At a non-zero `bounds.origin` the content
//! drifts under the cursor by ~`origin·(1 − 1/factor)`.
//!
//! Every existing zoom/pinch/rotate test in this crate lays the SceneView out
//! at origin `(0,0)`, where `pos − origin == pos`, so the bug is MASKED. These
//! witnesses use a NON-ZERO origin and assert the user-observable invariant:
//! the scene point under the cursor stays under the cursor after the gesture.
//!
//! Observable (band-aid-immune): purely the public viewport math + the global
//! cursor/origin — `O + V'.to_affine()·scene_anchor == cursor`, where
//! `scene_anchor = V.screen_to_scene(cursor − O)` is the scene point paint
//! rendered under the cursor BEFORE the gesture. No proxy, no trace.
//!
//! FIX: subtract `last_painted_bounds.origin` from `*pos` in the three gesture
//! arms before calling `apply_*`, exactly as the MouseDown arm does.
//! (`apply_scroll_pan` is screen-delta-only — it carries no focal — so it is
//! correctly left alone.)
//!
//! # (#19, LOW) NEAR-SINGULAR NODE PAINTS BUT IS NOT HIT-TESTABLE
//!
//! `hit_test_window_point` (~:397) and the MouseDown arm (~:605) both
//! `continue` (skip the node) when `node.scene_transform().invert()` is `None`
//! — a node whose per-node transform is singular (`|det| ≤ EPSILON = 1e-6`) is
//! NOT hit-testable. But the paint loop (~:502) has NO invertibility check, so
//! that same node IS painted. A node painted-but-never-clickable is the inverse
//! of the rotated-viewport false-cull and breaks the same paint↔hit-test
//! consistency contract.
//!
//! FIX: add the same `node.scene_transform().invert()` → `continue` guard to the
//! paint loop so paint skips singular nodes exactly like the input paths.
//!
//! # AP#18 revert-replay (recorded in the commit message)
//!
//! Reverting EITHER production-source change flips its witness RED again;
//! restoring greens it. The flips are driven solely by the gesture-arm origin
//! subtraction and the paint-loop invertibility guard — not by a proxy.
//!
//! Run (single target only):
//!
//! ```text
//! cargo test -p openapp-scene \
//!   --test seam_scene_gesture_focal_and_singular_paint_skip
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size, WidgetId};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent};
use openapp_scene::{SceneNode, SceneView, Viewport, ViewportGestures};
use openapp_signals::SignalScope;
use openapp_style::ComputedStyle;
use openapp_widget::{EventCtx, InterceptionStack, PaintCtx, Renderable, Widget, WidgetArena};

// ───────────────────────────────────────────────────────────────────────────
// Main-thread harness — `SceneView::new` constructs a `Signal<Viewport>`, and
// openapp-signals requires every Signal touch to land on the SAME worker
// thread. Mirror of the sibling cull / screen-frame witnesses' `on_main`.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ── Local recording painter ─────────────────────────────────────────────────
//
// Records each `fill_rect` color tag — a tag is PRESENT iff that node's paint
// body ran (survived the cull AND the invertibility guard). The gesture tests
// drive `paint()` only to record `last_painted_bounds.origin`; they do not read
// the painter back, so the same recorder doubles as a no-op painter there.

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

// ── A scene node that fills a uniquely-tagged rect in its own paint body ─────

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

/// Publish the fixture allocation and paint through its existing owner token.
fn record_painted_origin<N: SceneNode>(
    view: &crate::common::SceneFixture<N>,
    bounds: Rect<openapp_geo::space::Committed>,
) {
    let style = ComputedStyle::root_default();
    let arena = WidgetArena::new();
    let mut rec = TagRecorder::new();
    let mut ctx = PaintCtx::new(&mut rec, style, 1.0, widget_id(0xC0FF_EE10), &arena);
    view.paint(&mut ctx, bounds);
}

/// Dispatch one event through the production `SceneView::handle`.
fn dispatch<N: SceneNode>(
    view: &SceneView<N>,
    ev: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    view.handle(&mut ctx, ev)
}

// The SceneView's allotted rect: a 200×200 canvas at a NON-ZERO origin
// (300,300) — the canonical chrome-surrounded-canvas layout
// (ARCHITECTURE.md:605). At origin (0,0) the bug is invisible.
const ORIGIN: Point<openapp_geo::space::Committed> = Point::new(300.0, 300.0);
const ALLOTTED: Rect<openapp_geo::space::Committed> = Rect {
    origin: ORIGIN,
    size: Size {
        width: 200.0,
        height: 200.0,
    },
};
// A cursor inside the allotted canvas (window-global). Its scene-frame focal is
// `CURSOR − ORIGIN = (130, 60)`.
const CURSOR: Point<openapp_geo::space::Committed> = Point::new(430.0, 360.0);

/// The global screen position of the scene point `scene_anchor` AFTER the
/// viewport changed to `vp`: paint composes `translate(ORIGIN)·vp`, so a scene
/// point lands at `ORIGIN + vp.to_affine()·scene_anchor`.
fn global_screen_of(
    scene_anchor: Point<openapp_geo::space::Local>,
    vp: Viewport,
) -> Point<openapp_geo::space::Committed> {
    let local = vp.to_affine().transform_point(scene_anchor);
    Point::new(ORIGIN.x + local.x, ORIGIN.y + local.y)
}

fn approx(
    a: Point<openapp_geo::space::Committed>,
    b: Point<openapp_geo::space::Committed>,
    tol: f32,
) -> bool {
    (a.x - b.x).abs() < tol && (a.y - b.y).abs() < tol
}

// ───────────────────────────────────────────────────────────────────────────
// (#5) GESTURE FOCAL must anchor to bounds.origin — Scroll(Zoom), Magnify,
//      Rotate. Each asserts the user-observable "content stays under the
//      cursor" invariant at a NON-ZERO bounds.origin.
//
// Shared method: with an arbitrary non-identity start viewport `V`, record the
// scene point under the cursor in the painted frame
// (`scene_anchor = V.screen_to_scene(CURSOR − ORIGIN)`), dispatch the gesture
// with the WINDOW-GLOBAL `CURSOR`, then require that same scene point to still
// project (through `translate(ORIGIN)·V'`) to the GLOBAL CURSOR.
//
//   FIX: `apply_*(CURSOR − ORIGIN, …)` keeps `CURSOR − ORIGIN` fixed for
//        `scene_anchor` ⇒ `ORIGIN + (CURSOR − ORIGIN) == CURSOR`. GREEN.
//   BUG: `apply_*(CURSOR, …)` keeps the raw `CURSOR` fixed for the WRONG scene
//        point; `scene_anchor` drifts ⇒ projected ≠ CURSOR. RED.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn scroll_zoom_focal_anchors_to_bounds_origin() {
    on_main(|| {
        // Map/GIS map: plain scroll zooms toward the cursor.
        let view: crate::common::SceneFixture<TagNode> = crate::common::SceneFixture::new(
            SceneView::new().gestures(
                ViewportGestures::default().plain_scroll(openapp_scene::ScrollAction::Zoom),
            ),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        let start = Viewport::IDENTITY
            .with_zoom(openapp_scene::Zoom::new(1.5))
            .with_pan(Point::new(20.0, -10.0));
        view.set_viewport(start);
        record_painted_origin(&view, ALLOTTED);

        // Scene point paint rendered under the cursor (the painted, origin-
        // anchored frame).
        let scene_anchor = view
            .viewport_peek()
            .screen_to_scene(Point::new(CURSOR.x - ORIGIN.x, CURSOR.y - ORIGIN.y));

        // Scroll UP at the cursor → zoom IN toward it.
        let ev = UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: CURSOR,
            delta_x: 0.0,
            delta_y: -16.0,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(dispatch(&view, &ev), EventResult::Handled);

        let after = global_screen_of(scene_anchor, view.viewport_peek());
        assert!(
            approx(after, CURSOR, 1e-2),
            "(#5/Scroll-Zoom) the scene point under the cursor must stay under \
             the cursor after a zoom. At bounds.origin {ORIGIN:?} the scene \
             point paint rendered under cursor {CURSOR:?} is {scene_anchor:?}; \
             after the zoom it must still project (translate(origin)·viewport) \
             to {CURSOR:?}, but it landed at {after:?}. The Scroll(Zoom) arm \
             passes the RAW window-global pos into apply_scroll_zoom → \
             screen_to_scene(focal) operates in the origin-anchored local frame \
             paint uses, so the focal pins the wrong scene point and the \
             content drifts by ~origin·(1−1/factor). FIX: subtract \
             last_painted_bounds.origin from *pos before apply_scroll_zoom."
        );
    });
}

#[test]
fn magnify_focal_anchors_to_bounds_origin() {
    on_main(|| {
        let view: crate::common::SceneFixture<TagNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        let start = Viewport::IDENTITY
            .with_zoom(openapp_scene::Zoom::new(2.0))
            .with_pan(Point::new(-5.0, 12.0));
        view.set_viewport(start);
        record_painted_origin(&view, ALLOTTED);

        let scene_anchor = view
            .viewport_peek()
            .screen_to_scene(Point::new(CURSOR.x - ORIGIN.x, CURSOR.y - ORIGIN.y));

        // Trackpad pinch (Magnify) toward the cursor, +25%.
        let ev = UiEvent::Magnify {
            pos: CURSOR,
            delta: 0.25,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(dispatch(&view, &ev), EventResult::Handled);

        let after = global_screen_of(scene_anchor, view.viewport_peek());
        assert!(
            approx(after, CURSOR, 1e-2),
            "(#5/Magnify) the scene point under the cursor must stay under the \
             cursor after a pinch-zoom. scene_anchor {scene_anchor:?} must \
             project to {CURSOR:?}; landed at {after:?}. The Magnify arm passes \
             the raw window-global pos into apply_magnify, ignoring \
             bounds.origin {ORIGIN:?}. FIX: subtract last_painted_bounds.origin \
             from *pos before apply_magnify."
        );
    });
}

#[test]
fn rotate_focal_anchors_to_bounds_origin() {
    on_main(|| {
        // Rotation is OFF by default — opt in (drafting/CAD view).
        let view: crate::common::SceneFixture<TagNode> = crate::common::SceneFixture::new(
            SceneView::new().gestures(ViewportGestures::default().rotate_gesture(true)),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        let start = Viewport::IDENTITY
            .with_zoom(openapp_scene::Zoom::new(1.25))
            .with_pan(Point::new(8.0, -3.0));
        view.set_viewport(start);
        record_painted_origin(&view, ALLOTTED);

        let scene_anchor = view
            .viewport_peek()
            .screen_to_scene(Point::new(CURSOR.x - ORIGIN.x, CURSOR.y - ORIGIN.y));

        // Two-finger rotate about the cursor, 0.4 rad.
        let ev = UiEvent::Rotate {
            pos: CURSOR,
            delta: 0.4,
            modifiers: Modifiers::NONE,
            phase: openapp_platform::ScrollPhase::Moved,
        };
        assert_eq!(dispatch(&view, &ev), EventResult::Handled);

        let after = global_screen_of(scene_anchor, view.viewport_peek());
        assert!(
            approx(after, CURSOR, 1e-2),
            "(#5/Rotate) the scene point under the cursor must stay under the \
             cursor after a rotate. scene_anchor {scene_anchor:?} must project \
             to {CURSOR:?}; landed at {after:?}. The Rotate arm passes the raw \
             window-global pos into apply_rotate, ignoring bounds.origin \
             {ORIGIN:?}. FIX: subtract last_painted_bounds.origin from *pos \
             before apply_rotate."
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// (#19) A NEAR-SINGULAR node (|det| in the EPSILON band 5e-7..1e-6) must be
//       skipped by BOTH paint AND hit-test (consistency).
//
// The fixture node transform `[1, 0, 0, 8e-7, 0, 0]` has det = 1·8e-7 = 8e-7
// (no catastrophic cancellation → an exact, in-band f32), so `invert()` is
// `None` (EPSILON = 1e-6 gate): hit-test SKIPS it today. It collapses the
// node's scene-local height to ~`200·8e-7 = 1.6e-4` (a near-1D horizontal
// line of length 200). Under a 45° viewport that line maps to a long DIAGONAL
// whose screen AABB is ~141×141 (strictly positive width AND height) — so the
// §10.3 cull does NOT skip it for geometric reasons. The ONLY reason it should
// be skipped is the invertibility guard the input paths already apply.
//
// Today the paint loop (scene_view.rs ~:502) has NO invertibility check, so the
// node IS painted → its tag is PRESENT → painted-but-not-clickable. The RED.
// FIX: add the `node.scene_transform().invert()` → `continue` guard to paint.
// ───────────────────────────────────────────────────────────────────────────

const SINGULAR_TAG: Color = Color::rgba(0xDE, 0xAD, 0xBE, 0xFF);

#[test]
fn near_singular_node_skipped_by_both_paint_and_hit_test() {
    on_main(|| {
        // |det| = 8e-7 ∈ (5e-7, 1e-6] → singular per Affine::invert (EPSILON
        // gate). Self-checking fixture: assert the band + invert()==None so a
        // future EPSILON change can't silently make this fixture invertible.
        let near_singular = Affine::from_array([1.0, 0.0, 0.0, 8e-7, 0.0, 0.0]);
        let det = {
            let [a, b, c, d, _e, _f] = near_singular.as_array();
            a * d - b * c
        };
        assert!(
            (5e-7..=1e-6).contains(&det.abs()),
            "fixture invariant: |det| must be in the EPSILON band (5e-7, 1e-6]; \
             got {det}"
        );
        assert!(
            near_singular.invert().is_none(),
            "fixture invariant: the transform must be singular per Affine::invert \
             (so the input paths skip it); det={det}"
        );

        // 45° viewport so the collapsed (near-1D) node still has a positive-area
        // screen AABB — the cull must NOT be the reason it is (or isn't) painted.
        let viewport = Viewport::IDENTITY.with_rotation(std::f32::consts::FRAC_PI_4);

        let node = TagNode {
            bounds: rect(0.0, 0.0, 200.0, 200.0),
            tag: SINGULAR_TAG,
            transform: near_singular,
        };
        let view: crate::common::SceneFixture<TagNode> = crate::common::SceneFixture::new(
            SceneView::with_nodes(vec![node]),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.set_viewport(viewport);

        // Paint into a rect that the node's 45°-rotated diagonal AABB (~141×141
        // from scene origin) overlaps massively, so a SKIP is attributable to
        // the invertibility guard, not the cull.
        let style = ComputedStyle::root_default();
        let arena = WidgetArena::new();
        let mut rec = TagRecorder::new();
        {
            let mut ctx = PaintCtx::new(&mut rec, style, 1.0, widget_id(0xC0FF_EE11), &arena);
            view.paint(&mut ctx, rect(0.0, 0.0, 300.0, 300.0));
        }

        // PAINT side — the LOAD-BEARING RED. Today the paint loop has no
        // invertibility guard, so the near-singular node IS painted (tag
        // present) even though it is never hit-testable → painted-but-not-
        // clickable. After the fix paint skips it (tag absent).
        assert!(
            !rec.tag_present(SINGULAR_TAG),
            "(#19) a near-singular node (|det|={det} ∈ EPSILON band) must be \
             SKIPPED by paint, exactly as the input paths skip it — otherwise \
             it is painted-but-not-clickable. Its 45°-rotated screen AABB is \
             ~141×141 (positive area), so the §10.3 cull does NOT skip it; the \
             ONLY reason to skip is the invertibility guard the paint loop \
             currently LACKS (scene_view.rs ~:502). FIX: add \
             node.scene_transform().invert() → continue to the paint loop. \
             Recorded fills = {:?}",
            rec.fills
        );

        // HIT-TEST side — the consistency anchor (already green today: the
        // input paths skip singular nodes). Pins the both-sides contract: a
        // node skipped by paint must also be unreachable by hit-test, and vice
        // versa. Probe a point on the painted diagonal line.
        assert_eq!(
            view.hit_test_window_point(Point::new(70.0, 70.0)),
            None,
            "(#19) the near-singular node must also be unreachable by hit-test \
             (scene_view.rs ~:397 already `continue`s on invert()==None). This \
             pins the paint↔hit-test consistency: both paths skip the SAME node."
        );

        // And the MouseDown arm agrees (the third path that skips on \
        // invert()==None, scene_view.rs ~:605).
        let down = openapp_platform::input_recipe::MouseDown {
            button: MouseButton::Left,
            pos: Point::new(70.0, 70.0),
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        assert_eq!(
            dispatch(&view, &down),
            EventResult::Ignored,
            "(#19) a MouseDown over the near-singular node must fall through \
             (Ignored) — the handle arm skips it on invert()==None — consistent \
             with paint skipping it."
        );
    });
}
