//! **INBOUND numeric-adjust surface END-TO-END through the REAL runtime** —
//! the P0 "action-freeze" ship-gate for adjustable numeric controls.
//!
//! Drives the full chain a VoiceOver / Voice Control "adjust" gesture takes:
//!
//! ```text
//!   AT enqueues Action::Increment/Decrement/SetValue targeting the
//!   published SpinButton NodeId
//!     → router.at_thread_send  (the AT-thread → main-thread channel)
//!     → Runtime::tick step-1a drain  (runtime.rs inbound dispatch)
//!     → Arena::set_accessibility_value_action funnel
//!     → NumberField::set_accessibility_value_action
//!     → engine step/set → the bound value Signal changes (clamped)
//!     → next publish re-emits the updated AxNumeric
//! ```
//!
//! Before the fix, `ax_node_to_accesskit` declared NO action, so a real AT
//! never SENT Increment (macOS gates `increment` on `supports_action`), and
//! even if it had, the runtime's catch-all DROPPED Increment/Decrement/
//! SetValue — the adjust gesture was inert. This gate pins the ledger's
//! ship-gate observable: an inbound Increment on a NumberField(value 5,
//! min 0, max 10, step 1) leaves the model Signal at 6 AND republishes
//! numeric_value 6.
//!
//! Band-aid-immune: the assertions read the REAL model `Signal` (`peek()`)
//! and the REAL republished `accesskit::Node::numeric_value()` getter — never
//! a source string, never the outbound producer in isolation.
//!
//! AP#18 load-bearing reverts (each REDs this file):
//!   * remove `declare_inbound_actions`' Increment/Decrement/SetValue arm →
//!     the node declares no adjust action (an AT would not send it); this file
//!     sends it anyway, but the DECLARED==HANDLED partner witness fails.
//!   * remove the runtime `Increment`/`Decrement`/`SetValue` dispatch arms →
//!     the action is drained but unrouted, the value never moves → RED.
//!   * remove `NumberField::set_accessibility_value_action` → default no-op,
//!     value never moves → RED.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::WidgetApp;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::number_field;

use common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 120.0,
};

/// No-op outbound backend — the inbound action path is what we exercise.
struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

/// Install an AT-thread router + no-op adapter handle on MAIN; return the
/// router clone the test drives with `at_thread_send`.
fn install_at(h: &mut HeadlessHarness<WidgetApp>) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
    router_for_test
}

/// A fresh full-tree publish (reflects the CURRENT widget state).
fn full_tree(h: &HeadlessHarness<WidgetApp>) -> accesskit::TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree()
        .into_accesskit()
}

/// The (first) `SpinButton` node's id + numeric value in `update`.
fn spinbutton(update: &accesskit::TreeUpdate) -> (accesskit::NodeId, Option<f64>) {
    let (id, node) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::SpinButton)
        .expect("NumberField publishes a SpinButton node");
    (*id, node.numeric_value())
}

fn send(router: &ActionRequestRouter, action: accesskit::Action, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
}

fn send_set_value(
    router: &ActionRequestRouter,
    target: accesskit::NodeId,
    data: accesskit::ActionData,
) {
    router.at_thread_send(accesskit::ActionRequest {
        action: accesskit::Action::SetValue,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: Some(data),
    });
}

/// Build a rooted NumberField(min 0, max 10, step 1) seeded to `start`;
/// return the harness + the bound value Signal handle.
fn rooted_field(start: f64) -> (HeadlessHarness<WidgetApp>, Signal<Option<f64>>) {
    let value: Signal<Option<f64>> = Signal::new(Some(start));
    // Clone the handle into the closure so the original stays usable for
    // assertions (Signal handles share the cell).
    let root = {
        let value = value.clone();
        move || WidgetApp::root(number_field(value.clone()).min(0.0).max(10.0).step(1.0))
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new(root);
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = h.advance(Duration::from_millis(16));
    (h, value)
}

// ════════════════════════════════════════════════════════════════════════
// THE SHIP-GATE: inbound Increment on NumberField(5, [0,10], step 1) leaves
// the model Signal at 6 AND republishes numeric_value 6.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn inbound_increment_steps_model_signal_and_republishes() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_field(5.0));
        let router = install_at(&mut h);

        // The published SpinButton starts at 5.
        let (id, before) = spinbutton(&full_tree(&h));
        assert_eq!(
            before,
            Some(5.0),
            "seed: SpinButton publishes numeric_value 5"
        );
        assert_eq!(value.peek().unwrap(), 5.0);

        // The AT sends Increment.
        send(&router, accesskit::Action::Increment, id);
        let _ = h.advance(Duration::from_millis(16));

        // The MODEL Signal moved to 6 (clamped in [0,10], step 1).
        assert_eq!(
            value.peek().unwrap(),
            6.0,
            "inbound Increment must step the bound model Signal 5 -> 6"
        );
        // …AND the republished node re-emits numeric_value 6.
        let (_id, after) = spinbutton(&full_tree(&h));
        assert_eq!(
            after,
            Some(6.0),
            "the republished SpinButton must carry numeric_value 6 after Increment"
        );
    });
}

// The republish must ALSO reach the outbound adapter (a genuine incremental
// TreeUpdate carrying 6), not only a fresh full-tree read.
#[test]
fn inbound_increment_pushes_an_incremental_republish_carrying_6() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_field(5.0));

        // Capturing backend records every incremental publish the runtime
        // forwards to the adapter.
        let updates: Rc<std::cell::RefCell<Vec<accesskit::TreeUpdate>>> =
            Rc::new(std::cell::RefCell::new(Vec::new()));
        struct Capture(Rc<std::cell::RefCell<Vec<accesskit::TreeUpdate>>>);
        impl openapp_widget::AdapterBackendSeal for Capture {}
        impl AdapterBackend for Capture {
            fn update_if_active(&self, u: openapp_widget::AxTreeUpdate) {
                let u = u.into_accesskit();
                self.0.borrow_mut().push(u);
            }
        }
        let router = Arc::new(register_action_handler(|_req| {}));
        let router_for_test = Arc::clone(&router);
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_adapter_handle(AdapterHandle::new(
                Box::new(Capture(Rc::clone(&updates))),
                router,
            ));

        // Prime: one publish so the adapter is active + the SpinButton id known.
        let _ = h.advance(Duration::from_millis(16));
        let (id, _) = spinbutton(&full_tree(&h));
        updates.borrow_mut().clear();

        send(&router_for_test, accesskit::Action::Increment, id);
        let _ = h.advance(Duration::from_millis(16));
        let _ = h.advance(Duration::from_millis(16));

        assert_eq!(value.peek().unwrap(), 6.0);
        // Some incremental update pushed after the Increment carries the
        // SpinButton node with numeric_value 6.
        let saw_6 = updates.borrow().iter().any(|u| {
            u.nodes.iter().any(|(_, n)| {
                n.role() == accesskit::Role::SpinButton && n.numeric_value() == Some(6.0)
            })
        });
        assert!(
            saw_6,
            "an incremental TreeUpdate re-emitting the SpinButton with \
             numeric_value 6 must reach the adapter after the inbound Increment"
        );
    });
}

// Decrement routes too — NumberField's down-step is a real saturating
// decrement by `step` (api-harden CARD-4: `CommitEngine::compute_step_down`
// now delegates to `Number::step_down_by`, replacing the retired v0.1
// snap-to-min that a `Number::MIN` default would have made catastrophic), so
// 5 - 1 = 4. The point here is that Decrement is ROUTED and observable, not
// silently dropped.
#[test]
fn inbound_decrement_routes_to_the_field() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_field(5.0));
        let router = install_at(&mut h);
        let (id, _) = spinbutton(&full_tree(&h));

        send(&router, accesskit::Action::Decrement, id);
        let _ = h.advance(Duration::from_millis(16));

        assert_eq!(
            value.peek().unwrap(),
            4.0,
            "inbound Decrement must reach the field (down-step decrements by one \
             unit step: 5 -> 4, [0,10] step 1)"
        );
        assert_eq!(spinbutton(&full_tree(&h)).1, Some(4.0));
    });
}

// SetValue with a raw NumericValue payload sets + clamps into [min, max].
#[test]
fn inbound_setvalue_numeric_sets_and_clamps() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_field(5.0));
        let router = install_at(&mut h);
        let (id, _) = spinbutton(&full_tree(&h));

        // In-range set.
        send_set_value(&router, id, accesskit::ActionData::NumericValue(3.0));
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            value.peek().unwrap(),
            3.0,
            "SetValue(3) sets the model to 3"
        );

        // Over-range set clamps to max (10), never escapes the range.
        send_set_value(&router, id, accesskit::ActionData::NumericValue(99.0));
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(value.peek().unwrap(), 10.0, "SetValue(99) clamps to max 10");
        assert_eq!(spinbutton(&full_tree(&h)).1, Some(10.0));
    });
}

// SetValue also accepts a STRING payload (Voice Control "set value to 7") —
// the runtime parses it to f64 before routing.
#[test]
fn inbound_setvalue_string_payload_is_parsed() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_field(5.0));
        let router = install_at(&mut h);
        let (id, _) = spinbutton(&full_tree(&h));

        send_set_value(&router, id, accesskit::ActionData::Value("7".into()));
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            value.peek().unwrap(),
            7.0,
            "SetValue(\"7\") parses + sets the model to 7"
        );

        // A garbage / non-finite payload is dropped, not applied.
        send_set_value(
            &router,
            id,
            accesskit::ActionData::Value("not-a-number".into()),
        );
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            value.peek().unwrap(),
            7.0,
            "an unparseable SetValue payload is dropped"
        );
    });
}
