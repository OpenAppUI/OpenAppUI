//! ════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED WITNESS — Phase 4.11 Entry 18 (card P4.11.18b)
//! (AccessKit INBOUND dispatch — ActionRequest → target widget's handler)
//! ════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until Phase 4.11 card P4.11.18b** wires the inbound
//! AccessKit `ActionRequest` drain to route each request to its TARGET
//! widget's event handler (the §12.6 v0.1 "dispatch the action through the
//! normal event system" contract). This file is a runtime-assertion RED
//! (it COMPILES; the test panics on a load-bearing assertion), NOT a build
//! or setup failure.
//!
//! ── On-disk gap (re-derived on this tree, HEAD c009a61) ──────────────
//!
//! The inbound action drain runs each frame at `Runtime::tick` step 1a
//! (`crates/openapp-widget/src/runtime.rs:6696-6703`):
//!
//! ```ignore
//! if let Some(handle) = self.adapter_handle.as_ref() {
//!     let _drained = crate::accessibility_publish::drain_pending_actions(handle.router());
//!     // The drained Vec is discarded; the handler closure ... has
//!     // already been invoked for each drained request ...
//! }
//! ```
//!
//! `drain_pending_actions` (`accessibility_publish.rs:729-745`) invokes the
//! router's `handler` closure per request — but in production that closure
//! is the NO-OP STUB registered at `crates/openapp-widget/src/app.rs:1773`:
//!
//! ```ignore
//! register_action_handler(|_req| {
//!     // v0.1: AT-thread ActionRequests have no production consumer yet ...
//! })
//! ```
//!
//! There is ZERO inbound routing on this tree: a repo-wide grep finds NO
//! `NodeId → WidgetId` reverse-lookup of an `ActionRequest::target`, NO
//! `UiEvent` synthesis from an action, and NO dispatch of an action into
//! `Runtime::dispatch_event`. The drained Vec is discarded
//! (`runtime.rs:6697`); the request dies at the no-op closure.
//!
//! ── Why RED (the spec-mandated downstream effect is absent) ──────────
//!
//! ARCH §12.6:5293-5299 specifies the canonical v0.1 inbound path: "when
//! an AT client requests focus, click, or increment — [it] comes through
//! a `Box<dyn Fn(ActionRequest) + Send>` ... the runtime registers a
//! callback that channel-poll forwards the `ActionRequest` to the main
//! thread; **the next frame's step 1 dispatches the action through the
//! normal event system.**" PLAN §6:235 + §6:263 make this v0.1, NOT v0.2:
//! "VoiceOver works on v0.1 apps" / "Focus-mode AccessKit ships in v0.1."
//! A VoiceOver user pressing a button (an `Action::Click` `ActionRequest`
//! targeting that button's published `NodeId`) MUST reach that button's
//! event handler — otherwise the app is read-only to AT users (the screen
//! reader announces the button but activating it does nothing).
//!
//! The genuine spec-mandated effect is asserted via a REAL observable — a
//! per-widget spy `Cell<bool>` flipped INSIDE the TARGET widget's live
//! `Widget::handle` body when (and only when) the dispatch routes the
//! action to it — NEVER a return-value / `drained.len()` / trace proxy.
//! Today the no-op closure routes nothing, so the spy stays `false`; the
//! assertion panics → RED-for-the-right-reason.
//!
//! ── Production-drive seam (the greenable route — Phase-4.8 lesson) ───
//!
//! The witness drives the REAL production drain: it installs an
//! `AdapterHandle` (`Runtime::set_adapter_handle`), runs one `tick` so the
//! target widget publishes its AccessKit node (registering its `NodeId` in
//! `ax_published_nodes`), then pushes an `Action::Click` `ActionRequest`
//! onto the per-window router via `handle.router().at_thread_send(req)`
//! (the EXACT channel `accesskit_macos::Adapter`'s `ActionHandler` feeds —
//! `accessibility_publish.rs:654`), then runs a second `tick` whose step-1a
//! drain is the seam under test.
//!
//! The end-to-end greenable mechanism (traced for greenability):
//!   1. `runtime.rs:6696-6703` — instead of discarding `_drained`, walk
//!      each `ActionRequest`, recover the target `WidgetId` from the
//!      target `NodeId` (the published-node map is invertible — the NodeId
//!      IS the WidgetId's raw value, `accessibility_publish.rs:310-312`:
//!      `node_id_for(id) = NodeId(id.raw().get())`, OR reverse-scan
//!      `ax_published_nodes`), and
//!   2. dispatch the action to that widget through the normal event system
//!      (`self.dispatch_event(...)` with a synthesized `UiEvent`, e.g. a
//!      `MouseDown`/`MouseUp` at the widget's bounds centre for
//!      `Action::Click`).
//!      The drain site (`tick` step 1a) holds `&mut self`, so `dispatch_event`
//!      is reachable; the target id is recoverable from the request. The
//!      observable (the target widget's `handle()` spy) sits directly
//!      downstream of `dispatch_event`. No structural blocker — the macOS
//!      outbound adapter (the accesskit-0.18/0.17 version-split deferral,
//!      `adapter_handle.rs:197-217`) is INDEPENDENT of this inbound path: the
//!      router channel + drain are platform-independent and run under the
//!      test-default `AdapterHandle::noop()`.
//!
//! ── AP#18 revert-replay arm ──────────────────────────────────────────
//!
//! When P4.11.18b wires the drain, REVERTING the wiring (restoring the
//! discard of `_drained` + the no-op closure) MUST turn this test RED
//! again. The test asserts the live TARGET-widget `handle()` spy — not a
//! `drained.len()` / structural-absence proxy. A band-aid that fires EVERY
//! widget's handler on any drained action is caught by assertion #2 (a
//! SECOND, NON-target widget's spy MUST stay `false` — the action must
//! reach ONLY its target).
//!
//! ── DO NOT delete / DO NOT #[ignore] ─────────────────────────────────
//!
//! This is an intentional pre-wiring RED gate, un-`#[ignore]`'d by design
//! so CI surfaces it as the live ship-gate for the Entry-18 inbound
//! dispatch gap. It greens ONLY when the canonical inbound routing lands.
//!
//! ── Registry ─────────────────────────────────────────────────────────
//!
//! Phase 4.11 card index: `docs/build/phase4.11/INDEX.md`
//! Card: `docs/build/phase4.11/p4-11-18b-accesskit-inbound-action-dispatch.md`
//! Debt: `docs/architectural_debt.md` Entry 18 (~:1438).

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

// ── Singleton main-thread worker (signal runtime is `!Send`) ──────────

use openapp_test_worker::on_main;

// ── Fixture: a button-shaped leaf that publishes an AccessKit node AND
//    flips a spy `Cell<bool>` whenever its `handle()` body runs. ───────
//
// `accessibility() -> Some(Button)` makes the widget appear in
// `ax_published_nodes` on the first publish, so it has a `NodeId` an
// inbound `ActionRequest` can target. The `Rc<Cell<bool>>` spy is shared
// with the test body so the assertion observes the GENUINE handler
// invocation (band-aid-immune: a flag flipped only inside the live
// `Widget::handle`).
struct AxButton {
    label: &'static str,
    /// Flipped `true` the first time this widget's `handle()` runs.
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

    // The bound Click is delivered directly; a pointer callback is deliberately
    // not evidence.
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node {
            openapp_widget::AxActionTable::default().click(|_ctx| self.handled.set(true))
        } else {
            openapp_widget::AxActionTable::default()
        }
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some(self.label.to_string())))
    }
}

/// `node_id_for` mirror (production: `accessibility_publish.rs:310-312`):
/// the published `NodeId` is the `WidgetId`'s raw value. The witness
/// targets this NodeId so the request is greenable via either the
/// invertible derivation OR a reverse scan of `ax_published_nodes`.
fn node_id_for(id: WidgetId) -> accesskit::NodeId {
    accesskit::NodeId(id.raw().get())
}

// ═══════════════════════════════════════════════════════════════════════
// An inbound AccessKit `Action::Click` `ActionRequest` targeting a
// published widget's `NodeId` is dispatched to THAT widget's event handler
// by the `Runtime::tick` step-1a drain (and ONLY that widget's).
//
// Band-aid-immune:
//   #1 asserts the TARGET widget's live `handle()` spy `Cell<bool>` — not
//      `drained.len()` / a trace / a return value.
//   #2 a SECOND, NON-target widget's spy MUST stay `false` (catches a
//      "fire every handler on any action" band-aid).
//
// RED today: `tick` step-1a discards `_drained` and the production handler
// closure is a no-op (`app.rs:1773`), so no widget's handler runs → the
// spy stays `false`. GREEN when the drain reverse-looks-up the target
// NodeId → WidgetId and dispatches through the normal event system.
// ═══════════════════════════════════════════════════════════════════════
#[test]
fn inbound_click_action_reaches_target_widget_handler() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(411).unwrap()));

            let target_spy = Rc::new(Cell::new(false));
            let sibling_spy = Rc::new(Cell::new(false));

            // Root container with two AX buttons side by side (distinct
            // bounds so a position-based synthesized event hits only one).
            let target = AxButton {
                label: "Target",
                handled: Rc::clone(&target_spy),
            };
            let sibling = AxButton {
                label: "Sibling",
                handled: Rc::clone(&sibling_spy),
            };
            let (target_id, _t) = runtime.arena_mut().insert(Box::new(target));
            let (_sibling_id, _s) = runtime.arena_mut().insert(Box::new(sibling));
            // Make `target` the root so the layout pass gives it bounds and
            // the publish walk emits its node. `sibling` is an unrooted
            // sentinel for assertion #2 — it must NOT receive the action.
            runtime.set_root(target_id);

            // Install an adapter handle whose router the test ALSO holds (a
            // shared `Arc`), so `at_thread_send` from the test enqueues into
            // the SAME channel `tick` step-1a drains. This is the exact
            // AT-thread → main-thread channel-poll seam (the production
            // `accesskit_macos::Adapter` ActionHandler feeds `at_thread_send`).
            let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(|_req| {}));
            let router_for_test = Arc::clone(&router);
            let handle = AdapterHandle::new(Box::new(NoopBackend), router);
            runtime.set_adapter_handle(handle);

            // Frame 1 commits real layout and paint. The raw adapter request
            // below requires an actually published target and owner map.
            let mut spy_painter = openapp_paint::test_support::MockPainter::default();
            runtime.tick(
                &[],
                Size {
                    width: 300.0,
                    height: 200.0,
                },
                &mut spy_painter,
            );

            let publication = runtime.publish_full_ax_tree();
            let node = &publication
                .nodes
                .iter()
                .find(|(id, _)| *id == node_id_for(target_id))
                .expect("actual inbound click target published")
                .1;
            assert!(node.supports_action(accesskit::Action::Click));

            // Baseline: no events dispatched yet → both spies clean.
            assert!(
                !target_spy.get() && !sibling_spy.get(),
                "[baseline] no handler should have run before the inbound \
                 action (target={}, sibling={})",
                target_spy.get(),
                sibling_spy.get(),
            );

            // Push an AccessKit `Action::Click` targeting the TARGET
            // widget's published NodeId — exactly what a VoiceOver "press"
            // sends through `accesskit_macos::Adapter`'s ActionHandler.
            let req = accesskit::ActionRequest {
                action: accesskit::Action::Click,
                // P4.11.1.1 (accesskit 0.23): `target` split into
                // `target_tree` + `target_node`.
                target_tree: accesskit::TreeId::ROOT,
                target_node: node_id_for(target_id),
                data: None,
            };
            router_for_test.at_thread_send(req);

            // Frame 2: tick step-1a drains the router. THIS is the seam.
            runtime.tick(
                &[],
                Size {
                    width: 300.0,
                    height: 200.0,
                },
                &mut spy_painter,
            );

            // #1 — the TARGET widget's handler MUST have run: the inbound
            //      action was routed to it through the normal event system.
            assert!(
                target_spy.get(),
                "[#1] Entry 18 (ARCH §12.6:5293-5299 + PLAN §6:235/263): an \
                 inbound `Action::Click` ActionRequest targeting a published \
                 widget's NodeId MUST be dispatched to THAT widget's event \
                 handler by the tick step-1a drain (the v0.1 'dispatch the \
                 action through the normal event system' contract). RED until \
                 P4.11.18b reverse-looks-up the target NodeId → WidgetId and \
                 dispatches it. The production drain at runtime.rs:6696-6703 \
                 discards the drained Vec and the registered handler closure \
                 (app.rs:1773) is a no-op stub."
            );

            // #2 — the NON-target widget's handler MUST NOT have run: the
            //      action must reach ONLY its target.
            assert!(
                !sibling_spy.get(),
                "[#2] an inbound ActionRequest MUST reach ONLY its target \
                 widget — the non-target sibling's handler must stay un-run \
                 (catches a 'fire every handler on any action' band-aid)."
            );
        });
    });
}

/// Discard backend mirroring the production `NoopAdapterBackend` — keeps
/// the witness free of the macOS version-split path (independent of this
/// inbound gap).
struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}
