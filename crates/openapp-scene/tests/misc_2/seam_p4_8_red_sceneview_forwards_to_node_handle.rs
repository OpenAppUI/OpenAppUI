//! INTENTIONAL RED — Phase 4.8 AP#15 event-dispatch diagnostic (lands on
//! the branch RED by design; un-`#[ignore]`'d).
//!
//! EXPECTED TO FAIL until **Phase 4.8 card P4.8.5** (SceneView dispatch
//! forwarding) lands. It pins the §10.3 SceneView dispatch gap: a
//! `MouseDown` that hits a scene node is NOT forwarded to that node's own
//! `Widget::handle` — `SceneView::handle` hit-tests and returns a
//! HARDCODED `EventResult` (`Handled` on a hit / `Ignored` on a miss)
//! without ever calling `node.handle(ctx, event)`.
//!
//! DO NOT "fix" this by deleting it, `#[ignore]`-ing it, or relaxing the
//! ship-gate assertion — it is a TRACKED intentional RED witnessing
//! `docs/architectural_debt.md` Entry 11 (Status: Active/confirmed/medium,
//! the DISPATCH half). It flips GREEN ONLY when the production wiring
//! genuinely lands. Registry: `docs/build/phase4.8/INDEX.md` § RED-test
//! registry (P4.8.5).
//!
//! # The gap (event-dispatch correctness — Entry 11, dispatch half)
//!
//! ARCHITECTURE.md §10.3 SceneView Widget (`docs/ARCHITECTURE.md`
//! L4254-4274) specifies the `Widget::handle` body as a top-down
//! z-ordered walk that FORWARDS the event to the topmost hit node and
//! returns the node's own result (L4262-4266):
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
//! Reinforced by §3.3 (`docs/ARCHITECTURE.md` L577): "`SceneView<N>` …
//! dispatches events by walking z-order top-down with `scene_hit_test` and
//! calling `node.handle(ctx, event)` (using Widget::handle)."
//!
//! But the shipped `impl<N: SceneNode> Widget for SceneView<N>` at
//! `crates/openapp-scene/src/scene_view.rs:403-424` does:
//!
//! ```ignore
//! UiEvent::MouseDown { button: MouseButton::Left, pos, .. } => {
//!     if self.hit_test_window_point(*pos).is_some() {
//!         EventResult::Handled      // :417 — hardcoded, NOT node.handle
//!     } else {
//!         EventResult::Ignored
//!     }
//! }
//! ```
//!
//! It resolves the topmost hit node's INDEX via `hit_test_window_point`
//! (`scene_view.rs:266-299`) but never reaches that node's
//! `Widget::handle`; the per-node handler is silently skipped. The
//! impl's own doc-comment (`scene_view.rs:406-410`) concedes per-node
//! handlers route "through their own `Widget::handle` impls when the
//! runtime dispatches to them via the arena" — i.e. SceneView does NOT
//! forward.
//!
//! This is a *partial-job* dispatch arm: it resolves the spatial target
//! (the topmost hit node) but skips the spec-mandated forward to that
//! node's handler. The viewport-aware coordinate bridge exists; only the
//! `return node.handle(ctx, event)` wiring is absent.
//!
//! # SCOPE — dispatch half ONLY (cull half explicitly deferred)
//!
//! `docs/architectural_debt.md` Entry 11 names TWO defects:
//!
//! 1. **Dispatch** (`scene_view.rs:403-424`) — `handle` never forwards to
//!    `node.handle`. **← THIS witness + P4.8.5.**
//! 2. **Paint viewport cull** (`scene_view.rs:359-401`) — `Renderable::paint`
//!    loops over EVERY node with no `intersects`/viewport-cull predicate.
//!    **NOT in scope here.**
//!
//! The cull half is a paint-pipeline concern that requires constructing a
//! `PaintCtx` (a `&ComputedStyle` from `openapp-style`, NOT a dependency of
//! `openapp-scene`), so it cannot be driven behaviorally from this crate's
//! test surface. It stays under the source-presence guard in
//! `crates/openapp-scene/tests/spec_red_arch_s10_scene_1.rs::sceneview_paint_culls_offscreen_nodes`
//! and is left to a future paint-focused debt entry / card. This witness
//! and P4.8.5 close ONLY the dispatch/forward half.
//!
//! # Why this COMPILES today and FAILS today, GREENs only on the real fix
//!
//! Every symbol used here exists on the public surface now: `SceneView::new`
//! / `push`, the `SceneNode` extension trait, `EventCtx::new` (the
//! `#[doc(hidden)]` 3-arg test-construction path — `SignalScope::new`, a
//! `&mut InterceptionStack`, a `&mut Option<WidgetId>`), and
//! `Widget::handle`. Only the wiring between SceneView's hit-test and
//! the hit node's `handle` is absent.
//!
//! The witness drives the production `SceneView::handle` with a real
//! `UiEvent::MouseDown { button: Left }` landing squarely inside a node, and
//! asserts the GENUINE downstream effect: the NODE's own
//! `Widget::handle` RAN, observed via an `Rc<Cell<bool>>` spy the node
//! flips from inside its handler. Today `handle` returns the hardcoded
//! `EventResult` and never calls `node.handle`, so the spy stays `false` →
//! the ship-gate assertion FAILS (a runtime assertion failure, never a
//! build error). When P4.8.5 rewrites `handle` to walk the z-sort cache
//! top-down and `return node.handle(ctx, event)` on the first accepting
//! node, the spy flips `true` → GREEN.
//!
//! **Band-aid-immune:** the node deliberately returns `EventResult::Ignored`
//! even though the MouseDown lands inside it. The gate observes the
//! node-handle-ran SPY, NOT SceneView's `EventResult` — and SceneView's
//! return is `Handled` on a hit BOTH before the fix (hardcoded `:417`) AND
//! after a genuine forward that propagates the node's value would be
//! `Ignored`; either way the return value is the WRONG observable to gate
//! on. The companion test additionally pins z-selectivity: the topmost
//! (higher-z) node's handler must run and the occluded lower-z node's must
//! NOT. No return-value / NextWake / trace-flag tweak can flip the spy; only
//! genuinely routing the event into the hit node's `handle` does.
//!
//! # AP#18 revert-replay arm
//!
//! Revert-replay: with `SceneView::handle` rewritten to forward —
//! `for &i in z_sort_cache.iter().rev() { if node[i].scene_hit_test(local) {
//! return node[i].handle(ctx, event); } }` — the hit node's handler runs and
//! the spy flips `true` (GREEN); revert it to the hardcoded
//! `if hit_test_window_point(pos).is_some() { Handled } else { Ignored }`
//! arm → no node handler is ever reached and the spy stays `false` (RED).
//! Mechanism proven: the flip is driven by the real forward-to-node wiring
//! in `SceneView::handle`, not by a proxy (the SceneView `EventResult` is
//! unchanged across the revert).
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p48-cache
//! cargo test --release -p openapp-scene \
//!   --test seam_p4_8_red_sceneview_forwards_to_node_handle
//! ```

#![forbid(unsafe_code)]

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
// thread. Mirror of the crate's own unit-test / seam-gate `on_main` shim.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────────────
// A scene node that (a) records whether its own `Widget::handle` ran and
// (b) returns a caller-chosen `EventResult`. This is the sink the canonical
// `return node.handle(ctx, event)` forward must reach.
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
        // GENUINE downstream effect: the node's own handler ran. The spy is
        // the band-aid-immune observable — NOT SceneView's EventResult.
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
/// through the PRODUCTION `Widget::handle` (the seam under test).
/// Returns SceneView's `EventResult` — deliberately NOT the observable the
/// ship-gate asserts on (see the band-aid-immune note in the file header).
///
/// All three `EventCtx::new` arguments are constructible in a sibling-crate
/// integration test: `SignalScope::new`, a `&mut InterceptionStack`, and a
/// `&mut Option<WidgetId>` — the documented `#[doc(hidden)] pub fn new`
/// test-construction path (same one the combobox / text-field / seam-gate
/// tests use).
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

// ───────────────────────────────────────────────────────────────────────────
// WITNESS #1 — a MouseDown that hits a scene node MUST forward to THAT node's
// Widget::handle (ARCH §10.3 L4262-4266 `return node.handle(...)`).
// RED today: scene_view.rs:403-424 hit-tests then returns a hardcoded
// EventResult and never calls node.handle.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn seam_p4_8_sceneview_forwards_mousedown_to_hit_node_handle() {
    on_main(|| {
        // The node deliberately returns `Ignored` even though the MouseDown
        // lands squarely inside it. The `handled` spy proves `node.handle`
        // actually ran — the genuine, band-aid-immune downstream effect.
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

        // Drive the PRODUCTION SceneView::handle. The point is well inside
        // the node's bounds; hit_test_window_point resolves it as the topmost
        // hit, but the shipped arm returns a hardcoded EventResult instead of
        // forwarding to node.handle.
        let _scene_view_result = dispatch_mousedown(&view, Point::new(25.0, 25.0));

        assert!(
            handled.get(),
            "ARCH §10.3 (docs/ARCHITECTURE.md L4262-4266): a MouseDown that \
             hits a scene node MUST be forwarded to that node's \
             Widget::handle (`return node.handle(ctx, event)`). Today \
             SceneView::handle only hit-tests and returns a hardcoded \
             EventResult without ever calling node.handle \
             (crates/openapp-scene/src/scene_view.rs:403-424, hardcoded \
             EventResult::Handled at :417). EXPECTED TO FAIL until Phase 4.8 \
             card P4.8.5 wires the forward."
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// WITNESS #2 (companion) — forwarding must select the TOPMOST (highest-z) hit
// node and stop; the occluded lower-z node must NOT receive the event.
// RED today: no node receives the event at all (no forwarding exists).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn seam_p4_8_sceneview_forwards_to_topmost_z_node_only() {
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
        // Higher-z node on top of the same point.
        view.push(RecordingNode::new(
            rect(0.0, 0.0, 50.0, 50.0),
            10,
            Rc::clone(&top_handled),
            EventResult::Handled,
        ));

        let _ = dispatch_mousedown(&view, Point::new(25.0, 25.0));

        assert!(
            top_handled.get(),
            "ARCH §10.3 (descending z-order walk, L4261-4266): the topmost \
             (highest-z) hit node MUST receive the forwarded MouseDown. Today \
             SceneView::handle forwards to no node at all \
             (crates/openapp-scene/src/scene_view.rs:403-424). EXPECTED TO \
             FAIL until Phase 4.8 card P4.8.5."
        );
        assert!(
            !bottom_handled.get(),
            "ARCH §10.3: after forwarding to the topmost hit node the walk \
             `return`s its result; the occluded lower-z node must NOT also \
             receive the event."
        );
    });
}
