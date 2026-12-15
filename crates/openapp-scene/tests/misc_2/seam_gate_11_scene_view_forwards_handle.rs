// SEAM-GATE #11: SceneView::handle forwards to node.handle (no hardcoded EventResult) — ARCH §10.3/INV11/INV10 (return node.handle(...)) — RED until migration (architectural_debt.md)
//
//! BEHAVIORAL ship-gate for incomplete-migration SEAM #11.
//!
//! # Canonical path (spec)
//!
//! ARCHITECTURE.md §10.3 specifies the `SceneView::handle` body as a
//! top-down z-ordered walk that FORWARDS the event to the hit node and
//! returns the node's own result:
//!
//! ```text
//! for node in sorted {                  // descending z-order
//!     if node.scene_hit_test(local) {
//!         // Forward the event to the node via Widget::handle.
//!         return node.handle(ctx, event);
//!     }
//! }
//! ```
//!
//! # What ships today (unwired)
//!
//! `crates/openapp-scene/src/scene_view.rs:404-424` — `Widget::handle`
//! matches ONLY `MouseDown { button: Left }`, calls `hit_test_window_point`,
//! and returns a HARDCODED `EventResult::Handled` (hit) / `Ignored` (miss).
//! It NEVER calls `node.handle(...)`. The viewport-aware coordinate bridge
//! exists; the forward to the per-node handler is missing.
//!
//! # Why this gate COMPILES today and FAILS today
//!
//! - COMPILES: the driving API (`Widget::handle` + a constructible
//!   `EventCtx` via `EventCtx::new`) and the sink (a `SceneNode` whose
//!   `Widget::handle` returns a distinctive `EventResult` and records
//!   that it ran) both exist. Only the wiring between them is absent.
//! - FAILS: the hit node deliberately returns `EventResult::Ignored`. Under
//!   the canonical `return node.handle(ctx, event)` body SceneView would
//!   propagate that `Ignored`; the shipped hardcoded path returns `Handled`
//!   on a hit. The recording cell separately pins that `node.handle` ran at
//!   all — guarding against a "return Ignored unconditionally" false-green.
//!
//! When the migration rewrites `handle` to forward to the hit node, both
//! assertions flip GREEN.
//!
//! NOTE: SEAM #11 also names a paint-side viewport-cull defect
//! (scene_view.rs:359-401 walks every node with no `intersects` test). A
//! behavioral cull gate would have to drive `Renderable::paint`, which
//! requires constructing a `PaintCtx` — and that needs a `&ComputedStyle`
//! from `openapp-style`, which is NOT a (dev-)dependency of `openapp-scene`
//! (verified: `openapp_widget::Runtime::theme_for_test` is gated behind a
//! `__test-support` feature not enabled here, and `ComputedStyle` is not
//! re-exported by `openapp-widget`). Adding the dep is forbidden by this
//! task, so the cull half stays under the existing source-presence guard in
//! `spec_red_arch_s10_scene_1.rs::sceneview_paint_culls_offscreen_nodes`.
//! This gate pins the dispatch/forward half, which IS behaviorally
//! constructible end-to-end.

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent};
use openapp_scene::{SceneNode, SceneView};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, PaintCtx, Renderable, Widget};

// ───────────────────────────────────────────────────────────────────────────
// Main-thread harness — `SceneView::new` constructs a `Signal<Affine>`, and
// openapp-signals requires every Signal touch to land on the SAME worker
// thread. Mirror of the crate's own unit-test / spec-red `on_main` shim.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────────────
// A scene node that (a) records whether its own `Widget::handle` ran and
// (b) returns a caller-chosen, distinctive `EventResult`. This is the sink
// the canonical `return node.handle(ctx, event)` must reach.
// ───────────────────────────────────────────────────────────────────────────

struct RecordingNode {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    z: i32,
    handled: Rc<Cell<bool>>,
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

/// Construct a real `EventCtx` and dispatch a left `MouseDown` at `pos`
/// through the real `Widget::handle`. Returns SceneView's result.
///
/// All four `EventCtx::new` arguments are constructible in a sibling-crate
/// integration test: `SignalScope::new`, a `&mut bool`, `InterceptionStack`,
/// and a `&mut Option<WidgetId>` — the documented test-construction path
/// (the `#[doc(hidden)] pub fn new`).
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

// SEAM-GATE #11: a MouseDown that hits a scene node must forward to THAT node's
// Widget::handle and propagate its EventResult — ARCH §10.3 (return node.handle(...)).
// RED today: scene_view.rs:404-424 hit-tests then returns a hardcoded
// EventResult::Handled and never calls node.handle.
#[test]
fn seam_gate_11_scene_view_forwards_mousedown_to_hit_node_and_returns_its_result() {
    on_main(|| {
        // The single node deliberately returns `Ignored` even though the
        // MouseDown lands squarely inside it. Two orthogonal RED signals:
        //
        //   1. `handled` proves `node.handle` actually ran (forwarding).
        //   2. The returned `EventResult` proves SceneView propagated the
        //      node's value (`Ignored`) rather than its hardcoded `Handled`.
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

        assert!(
            handled.get(),
            "ARCH §10.3/INV11: a MouseDown that hits a scene node MUST be \
             forwarded to that node's Widget::handle. Today SceneView \
             only hit-tests and returns a hardcoded EventResult without ever \
             calling node.handle (scene_view.rs:404-424)."
        );
        assert_eq!(
            result,
            EventResult::Ignored,
            "ARCH §10.3: SceneView::handle must `return node.handle(ctx, event)` \
             — propagating the hit node's EventResult (Ignored here). Today it \
             returns a hardcoded EventResult::Handled on any hit \
             (scene_view.rs:417), so this fails until the forward is wired."
        );
    });
}

// SEAM-GATE #11 (companion): forwarding must select the TOPMOST (highest-z) hit
// node and stop — the occluded lower-z node must NOT receive the event.
// RED today: no node receives the event at all (no forwarding exists).
#[test]
fn seam_gate_11_scene_view_forwards_to_topmost_z_node_only() {
    on_main(|| {
        let top_handled = Rc::new(Cell::new(false));
        let bottom_handled = Rc::new(Cell::new(false));

        let view: crate::common::SceneFixture<RecordingNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Lower-z node declared first; overlaps the same region.
        view.push(RecordingNode::new(
            rect(0.0, 0.0, 50.0, 50.0),
            0,
            Rc::clone(&bottom_handled),
            EventResult::Handled,
        ));
        // Higher-z node on top.
        view.push(RecordingNode::new(
            rect(0.0, 0.0, 50.0, 50.0),
            10,
            Rc::clone(&top_handled),
            EventResult::Handled,
        ));

        let _ = dispatch_mousedown(&view, Point::new(25.0, 25.0));

        assert!(
            top_handled.get(),
            "ARCH §10.3/INV10: the topmost (highest-z) hit node must receive the \
             forwarded MouseDown. Today SceneView forwards to no node at all \
             (scene_view.rs:404-424)."
        );
        assert!(
            !bottom_handled.get(),
            "ARCH §10.3: after forwarding to the topmost hit node the walk \
             `return`s; the occluded lower-z node must NOT also receive the event."
        );
    });
}
