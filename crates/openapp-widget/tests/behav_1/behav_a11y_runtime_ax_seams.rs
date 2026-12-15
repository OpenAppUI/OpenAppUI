//! **a11y-airtight Wave 3 — RUNTIME AX seam coverage (the dark arms).**
//!
//! Pins the runtime's AccessKit publish/label/scroll-settle seams and the
//! inbound-action dispatch EDGES the measurer's clusters flagged as uncovered,
//! driving the REAL `Runtime` (not the publish helpers in isolation):
//!
//!  * [`Runtime::set_ax_window_label`] — the empty-label reject arm (ignored)
//!    and the non-empty arm flowing into the synthesized window-root node of
//!    [`Runtime::publish_full_ax_tree`];
//!  * [`Runtime::publish_full_ax_tree`] on an EMPTY arena — a self-contained
//!    full tree (root present, `tree: Some`) with no panic;
//!  * [`Runtime::publish_ax`] on a quiescent frame — an empty incremental
//!    (`tree: None`, `focus == NodeId(0)`);
//!  * inbound `ActionRequest` dispatch edges: a `Click` for a WidgetId that
//!    never existed (no panic, no wake storm), a `NodeId(0)` target (skipped),
//!    and an action arriving BETWEEN a widget's unmount and the next publish
//!    (the removed widget's handler must never run);
//!  * [`Runtime::has_pending_ax_scroll_settle`] short-circuit arms (no adapter,
//!    and adapter-installed steady state).
//!
//! Band-aid-immune: assertions read REAL observables — the emitted `TreeUpdate`
//! shape / node labels, a live per-widget `handle()` spy `Cell<bool>`, and the
//! router-pending predicate — never a source string or a `len()` proxy for the
//! effect under test.
#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widget::{AccessibilityNode, AxRole, EventCtx, PaintCtx, Renderable, Runtime, Widget};

// ── Singleton main-thread worker (signal runtime is `!Send`) ──────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────────

/// A button-shaped AX leaf that flips a spy `Cell<bool>` when its `handle()`
/// body runs (band-aid-immune: the spy is set ONLY inside the live handler).
struct AxButton {
    label: &'static str,
    handled: Rc<Cell<bool>>,
}

impl Renderable for AxButton {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for AxButton {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.handled.set(true);
        EventResult::Handled
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some(self.label.to_string())))
    }
}

/// Discard backend mirroring the production `NoopAdapterBackend`.
struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

fn node_id_for(id: WidgetId) -> accesskit::NodeId {
    accesskit::NodeId(id.raw().get())
}

fn win(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}

fn tick(runtime: &mut Runtime) {
    let mut painter = openapp_paint::test_support::MockPainter::default();
    runtime.tick(
        &[],
        Size {
            width: 300.0,
            height: 200.0,
        },
        &mut painter,
    );
}

/// The synthesized window-root node ([`NodeId(0)`]) in a full-tree snapshot.
fn window_root_label(update: &accesskit::TreeUpdate) -> Option<String> {
    update
        .nodes
        .iter()
        .find(|(id, _)| *id == accesskit::NodeId(0))
        .and_then(|(_, n)| n.label().map(|s| s.to_string()))
}

// ═══════════════════════════════════════════════════════════════════════════
// set_ax_window_label — the empty-string reject arm.
//
// An empty title must be IGNORED (`if !label.is_empty()`): the synthesized
// window root carries no label override, so the full-tree snapshot's NodeId(0)
// has no name from this seam.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn set_ax_window_label_ignores_empty_string() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(win(9001));
            runtime.set_ax_window_label("");
            let update = runtime.publish_full_ax_tree().into_accesskit();
            assert!(
                update.tree.is_some(),
                "publish_full_ax_tree is always a self-contained full tree"
            );
            assert_eq!(
                window_root_label(&update),
                None,
                "an EMPTY window label must be ignored — the window root carries \
                 no label override"
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// set_ax_window_label — the non-empty arm flows into the window-root node.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn set_ax_window_label_non_empty_names_window_root() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(win(9002));
            runtime.set_ax_window_label("Documents");
            let update = runtime.publish_full_ax_tree().into_accesskit();
            assert_eq!(
                window_root_label(&update).as_deref(),
                Some("Documents"),
                "a non-empty window label must name the synthesized window root so \
                 VoiceOver announces the window by title"
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// publish_full_ax_tree on an EMPTY arena — a self-contained tree, no panic.
//
// A bare runtime (no root set, no widgets) must still produce a valid
// activation snapshot: `tree: Some`, the root node present in `nodes`, focus
// NodeId(0). Handing anything less to `request_initial_tree` panics the
// consumer.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn publish_full_ax_tree_on_empty_arena_is_self_contained() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let runtime = Runtime::new(win(9003));
            let update = runtime.publish_full_ax_tree().into_accesskit();
            let tree = update
                .tree
                .as_ref()
                .expect("empty-arena snapshot must still be a self-contained full tree");
            let root = tree.root;
            assert!(
                update.nodes.iter().any(|(id, _)| *id == root),
                "the declared root node must be present in the emitted node list"
            );
            assert_eq!(
                root,
                accesskit::NodeId(0),
                "the synthesized window root is NodeId(0)"
            );
            // Every non-root node must be reachable as a child of an emitted node
            // (the accesskit TreeUpdate contract) — trivially satisfied here, but
            // the assertion pins that the empty snapshot is never malformed.
            let mut referenced = std::collections::HashSet::new();
            for (_, n) in &update.nodes {
                for c in n.children() {
                    referenced.insert(*c);
                }
            }
            for (id, _) in &update.nodes {
                assert!(
                    *id == root || referenced.contains(id),
                    "no orphan nodes in the empty-arena snapshot"
                );
            }
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// publish_ax on a quiescent frame — an empty incremental update.
//
// No dirty widgets, no overlays: the incremental publish emits no nodes,
// `tree: None`, and `focus == NodeId(0)` ("nothing AX-publishing is focused").
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn publish_ax_quiescent_frame_is_empty_incremental() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(win(9004));
            let update = runtime.publish_ax().into_accesskit();
            assert!(
                update.nodes.is_empty(),
                "a quiescent frame with no dirty widgets and no overlays emits no \
                 nodes"
            );
            assert!(
                update.tree.is_none(),
                "the incremental publish never carries a full `tree` header"
            );
            assert_eq!(
                update.focus,
                accesskit::NodeId(0),
                "no focused AX-publishing widget → the neutral NodeId(0) sentinel"
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Inbound dispatch edge — a Click for a WidgetId that NEVER existed.
//
// The drain recovers a WidgetId from the target NodeId, finds no arena entry
// (no bounds), and dispatches nothing. No panic, and the router is drained
// (no wake storm — a dead action does not re-arm the wake predicate).
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn inbound_action_for_dead_widget_id_no_panic_no_wake_storm() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(win(9005));

            // A real, laid-out root so the frame is otherwise ordinary.
            let spy = Rc::new(Cell::new(false));
            let (root_id, _r) = runtime.arena_mut().insert(Box::new(AxButton {
                label: "Root",
                handled: Rc::clone(&spy),
            }));
            runtime.set_root(root_id);

            let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(|_req| {}));
            let router_for_test = Arc::clone(&router);
            runtime.set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
            tick(&mut runtime);

            // Target a NodeId that maps to a WidgetId never inserted into the
            // arena — a stale/dead target (e.g. from a torn-down window).
            let dead = accesskit::NodeId(0xDEAD_BEEF);
            router_for_test.at_thread_send(accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: dead,
                data: None,
            });
            assert!(
                runtime.has_pending_ax_actions(),
                "the enqueued action is pending before the drain frame"
            );

            // The drain frame: must not panic, must dispatch nothing to the root.
            tick(&mut runtime);

            assert!(
                !spy.get(),
                "an action for a DEAD widget id must not reach any live widget's \
                 handler"
            );
            assert!(
                !runtime.has_pending_ax_actions(),
                "the dead action must be DRAINED (not re-enqueued) — no wake storm"
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Inbound dispatch edge — a Click whose target is NodeId(0).
//
// `NonZeroU64::new(0)` is `None`, so the drain SKIPS it (`continue`) — the
// niche-forbidden zero can never name a published widget. No panic, drained.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn inbound_action_targeting_node_zero_is_skipped() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(win(9006));
            let spy = Rc::new(Cell::new(false));
            let (root_id, _r) = runtime.arena_mut().insert(Box::new(AxButton {
                label: "Root",
                handled: Rc::clone(&spy),
            }));
            runtime.set_root(root_id);

            let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(|_req| {}));
            let router_for_test = Arc::clone(&router);
            runtime.set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
            tick(&mut runtime);

            router_for_test.at_thread_send(accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: accesskit::NodeId(0),
                data: None,
            });
            tick(&mut runtime);

            assert!(
                !spy.get(),
                "a NodeId(0) target must be skipped, never dispatched"
            );
            assert!(
                !runtime.has_pending_ax_actions(),
                "the skipped action is still drained from the router"
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Inbound dispatch edge — an action arriving BETWEEN unmount and publish.
//
// A VoiceOver "press" enqueued against a control that is torn down before the
// next frame must not reach the (now-removed) widget's handler and must not
// panic the frame loop. `remove_widget` defers teardown to the top of the next
// tick, which runs BEFORE the step-1a action drain, so the target is gone by
// the time the action is processed.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn inbound_action_between_unmount_and_publish_does_not_reach_dead_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(win(9007));
            let spy = Rc::new(Cell::new(false));
            let (target_id, _t) = runtime.arena_mut().insert(Box::new(AxButton {
                label: "Doomed",
                handled: Rc::clone(&spy),
            }));
            runtime.set_root(target_id);

            let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(|_req| {}));
            let router_for_test = Arc::clone(&router);
            runtime.set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));

            // Frame 1: the target is laid out + published (its NodeId registers).
            tick(&mut runtime);

            // The control is torn down (deferred to the next tick's top-of-frame
            // drain) AND a press for its now-stale NodeId is enqueued — the exact
            // unmount/press race.
            runtime.remove_widget(target_id);
            router_for_test.at_thread_send(accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: node_id_for(target_id),
                data: None,
            });

            // Frame 2: top-of-frame drop-drain removes the target FIRST, then the
            // step-1a action drain finds no arena entry → dispatches nothing.
            tick(&mut runtime);

            assert!(
                !spy.get(),
                "an action targeting a widget torn down before the frame must NOT \
                 reach its (dead) handler"
            );
            assert!(
                !runtime.has_pending_ax_actions(),
                "the stale action is drained — no re-wake"
            );
            assert!(
                runtime.arena().get(target_id).is_none(),
                "the target widget is genuinely gone from the arena (the unmount \
                 actually happened — the test is non-vacuous)"
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// has_pending_ax_scroll_settle — the short-circuit dark arms.
//
// The predicate is `adapter_handle.is_some() && frames > 0`. With NO adapter it
// is always false (the wake term is inert until an AT client is attached); with
// an adapter installed but no scroll in flight (`frames == 0`) it is false —
// a quiescent app is not kept spinning by the settle term.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn scroll_settle_pending_false_without_adapter_and_when_unarmed() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(win(9008));
            assert!(
                !runtime.has_pending_ax_scroll_settle(),
                "with no adapter installed the scroll-settle wake term is inert"
            );

            let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(|_req| {}));
            runtime.set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
            tick(&mut runtime);
            assert!(
                !runtime.has_pending_ax_scroll_settle(),
                "with an adapter installed but no scroll in flight the settle \
                 countdown is unarmed (frames == 0)"
            );
        });
    });
}
