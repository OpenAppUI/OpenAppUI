//! SPEC-RED tests for arch-s10-scene#2 — SceneView event dispatch must
//! forward `Widget::handle` to the hit node.
//!
//! ARCHITECTURE.md §10.2 (L4030) + §10.3:
//!
//!   "SceneView walks the node list in z-order and calls `Widget::paint`
//!    (via Renderable), `Widget::handle` for events that hit the node
//!    [...]"
//!
//! and the §10.3 `Widget::handle` body:
//!
//!   "for node in sorted {
//!        if node.scene_hit_test(local) {
//!            // Forward the event to the node via Widget::handle.
//!            return node.handle(ctx, event);
//!        }
//!    }"
//!
//! Documented contract: on a `MouseDown` whose position hits a node, the
//! topmost (highest-z) hit node's own `Widget::handle` is invoked and
//! `SceneView::handle` returns *that node's* `EventResult`.
//!
//! Finding status = `partial`: the `SceneView::handle` API EXISTS but is
//! incomplete — `crates/openapp-scene/src/scene_view.rs:404-424` hit-tests
//! and returns a hardcoded `EventResult::Handled` WITHOUT ever calling
//! `node.handle`. These are BEHAVIORAL red tests: they construct a real
//! `SceneView`, drive a real `MouseDown` through the real
//! `Widget::handle`, and assert the documented forwarding behavior.
//! They COMPILE today (the API exists) and FAIL today (no forwarding);
//! they turn GREEN when SceneView forwards the event per the spec.

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent};
use openapp_scene::{SceneNode, SceneView};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, PaintCtx, Renderable, Widget};

// ───────────────────────────────────────────────────────────────────────────
// Main-thread harness — openapp-signals requires every Signal touch to land
// on the SAME worker thread (SceneView::new constructs a `Signal<Affine>`).
// Mirror of the crate's own unit-test `on_main` shim.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────────────
// A scene node that RECORDS whether its own `Widget::handle` was called,
// and returns a DISTINCTIVE EventResult so the caller can prove that
// SceneView forwarded the event and propagated the node's result.
// ───────────────────────────────────────────────────────────────────────────

struct RecordingNode {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    z: i32,
    /// Set to `true` the first time this node's `Widget::handle` runs.
    handled: Rc<Cell<bool>>,
    /// The EventResult this node returns from its own `handle`.
    result: EventResult,
}

impl RecordingNode {
    fn new(
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        z: i32,
        handled: Rc<Cell<bool>>,
        result: EventResult,
    ) -> Self {
        Self {
            bounds,
            z,
            handled,
            result,
        }
    }
}

impl Renderable for RecordingNode {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for RecordingNode {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.bounds.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

impl SceneNode for RecordingNode {
    fn handle_scene(
        &self,
        _ctx: &mut EventCtx<'_>,
        _ev: &UiEvent<openapp_geo::space::Local>,
    ) -> EventResult {
        self.handled.set(true);
        self.result
    }

    fn paint_scene(
        &self,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }

    fn scene_bounds(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        self.bounds
    }
    fn z_index(&self) -> i32 {
        self.z
    }
    fn scene_transform(&self) -> Affine {
        Affine::IDENTITY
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

/// Build an `EventCtx` and run `view.handle` on a left `MouseDown` at `pos`.
/// Returns the `EventResult` SceneView produced.
fn dispatch_mousedown<N: SceneNode>(
    view: &SceneView<N>,
    pos: Point<openapp_geo::space::Committed>,
) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    let ev = openapp_platform::input_recipe::MouseDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
        click_count: 1,
    }
    .build();
    view.handle(&mut ctx, &ev)
}

// SPEC-RED: SceneView forwards MouseDown to the hit node's Widget::handle — ARCH §10.2 L4030
#[test]
fn scene_view_forwards_mousedown_to_hit_node_handle() {
    on_main(|| {
        let handled = Rc::new(Cell::new(false));
        let view: crate::common::SceneFixture<RecordingNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RecordingNode::new(
            rect(0.0, 0.0, 50.0, 50.0),
            0,
            Rc::clone(&handled),
            EventResult::Handled,
        ));

        // A MouseDown squarely inside the node MUST be forwarded to the
        // node's own `Widget::handle` (ARCHITECTURE.md §10.3:
        // "Forward the event to the node via Widget::handle.").
        let _ = dispatch_mousedown(&view, Point::new(25.0, 25.0));

        assert!(
            handled.get(),
            "ARCH §10.2/§10.3: a MouseDown that hits a scene node must be \
             forwarded to that node's Widget::handle; current SceneView \
             only hit-tests and returns a hardcoded EventResult without ever \
             calling node.handle (scene_view.rs:404-424)."
        );
    });
}

// SPEC-RED: SceneView returns the hit node's own EventResult — ARCH §10.3 (return node.handle(...))
#[test]
fn scene_view_returns_hit_node_event_result() {
    on_main(|| {
        // The hit node deliberately returns `Ignored`. Per §10.3 the
        // SceneView body is `return node.handle(ctx, event);`, so
        // SceneView::handle must propagate the node's `Ignored` — NOT
        // substitute its own `Handled`.
        let handled = Rc::new(Cell::new(false));
        let view: crate::common::SceneFixture<RecordingNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RecordingNode::new(
            rect(0.0, 0.0, 50.0, 50.0),
            0,
            Rc::clone(&handled),
            EventResult::Ignored,
        ));

        let result = dispatch_mousedown(&view, Point::new(25.0, 25.0));

        assert_eq!(
            result,
            EventResult::Ignored,
            "ARCH §10.3: SceneView::handle must `return node.handle(ctx, event)` \
             — it must propagate the hit node's EventResult (Ignored here), not \
             return a hardcoded EventResult::Handled (scene_view.rs:417)."
        );
    });
}

// SPEC-RED: SceneView forwards to the TOPMOST (highest-z) hit node only — ARCH §10.3 (descending z-sort)
#[test]
fn scene_view_forwards_to_topmost_z_node_only() {
    on_main(|| {
        // Two overlapping nodes; the higher-z node is on top. Per §10.3
        // the sorted-descending walk forwards to the FIRST (topmost) node
        // whose `scene_hit_test` accepts, then `return`s — the lower node
        // must NOT receive the event.
        let top_handled = Rc::new(Cell::new(false));
        let bottom_handled = Rc::new(Cell::new(false));

        let view: crate::common::SceneFixture<RecordingNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Lower-z node declared first.
        view.push(RecordingNode::new(
            rect(0.0, 0.0, 50.0, 50.0),
            0,
            Rc::clone(&bottom_handled),
            EventResult::Handled,
        ));
        // Higher-z node overlaps the same region.
        view.push(RecordingNode::new(
            rect(0.0, 0.0, 50.0, 50.0),
            10,
            Rc::clone(&top_handled),
            EventResult::Handled,
        ));

        let _ = dispatch_mousedown(&view, Point::new(25.0, 25.0));

        assert!(
            top_handled.get(),
            "ARCH §10.3: the topmost (highest-z) hit node must receive the \
             forwarded MouseDown. Today SceneView forwards to no node at all \
             (scene_view.rs:404-424)."
        );
        assert!(
            !bottom_handled.get(),
            "ARCH §10.3: after forwarding to the topmost hit node the handler \
             `return`s; the occluded lower-z node must NOT also receive the \
             event."
        );
    });
}
