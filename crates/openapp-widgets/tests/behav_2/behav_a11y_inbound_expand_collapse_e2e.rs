//! **INBOUND expand/collapse END-TO-END for the collapsible family** — the
//! per-widget leg of the compliance-by-default expand/collapse surface.
//!
//! The `declare_inbound_actions` change makes every node publishing an
//! `AxState::expanded` tri-state DECLARE `Action::Expand` (when collapsed) or
//! `Action::Collapse` (when expanded), so the macOS adapter exposes the
//! VoiceOver disclosure gesture on `DisclosureGroup`, `Dropdown`, `Combobox`,
//! `MenuButton`, `DatePicker`, and `ColorWell`. But the abstract
//! `DECLARED == HANDLED` invariant only proves the runtime has a DISPATCH ARM;
//! it does NOT prove each production widget's inbound handling actually flips
//! its state. This file drives the full chain a real AT disclosure gesture
//! takes, per widget, asserting on the REAL bound `Signal` (`peek()`) and the
//! REAL republished `accesskit::Node` (`is_expanded()` / `supports_action`) —
//! never a source string.
//!
//! Two production shapes are covered:
//!
//!   * `DisclosureGroup` — the REACTIVE-hook widget: `Expand`/`Collapse` route
//!     to `set_accessibility_expand_action`, which flips the bound `expanded`
//!     `Signal` + drives the animation from a `&mut self` hook (returns `true`,
//!     no click-synthesis). AP#18: reverting the disclosure hook (default
//!     `false` + no-op) leaves `expanded` unmoved → this file REDs.
//!
//!   * `Dropdown` — the popup-BUTTON trigger: `Expand` is DEFERRED by the hook
//!     (`false`) so the runtime synthesizes the activation click that mounts
//!     the popup via the real `handle()` path (popup_stack_depth grows);
//!     `Collapse` is honored REACTIVELY (`is_open.set(false)`, torn down by the
//!     `dismiss_when_open` binding → popup_stack_depth shrinks). AP#18:
//!     reverting the Dropdown `Collapse` arm leaves the popup mounted → REDs.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::sync::Arc;
use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::WidgetApp;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{dropdown, Column, DisclosureGroup};

use common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 240.0,
};

struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

fn install_at(h: &mut HeadlessHarness<WidgetApp>) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
    router_for_test
}

fn full_tree(h: &HeadlessHarness<WidgetApp>) -> accesskit::TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree()
        .into_accesskit()
}

/// The first node of `role` in `update`: its id, its `is_expanded()` state, and
/// whether it declares `Expand` and `Collapse`.
fn expandable_node(
    update: &accesskit::TreeUpdate,
    role: accesskit::Role,
) -> (accesskit::NodeId, Option<bool>, bool, bool) {
    let (id, node) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == role)
        .unwrap_or_else(|| panic!("no {role:?} node published"));
    (
        *id,
        node.is_expanded(),
        node.supports_action(accesskit::Action::Expand),
        node.supports_action(accesskit::Action::Collapse),
    )
}

fn send(router: &ActionRequestRouter, action: accesskit::Action, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
}

// ════════════════════════════════════════════════════════════════════════
// DISCLOSURE GROUP — the reactive-hook widget. Inbound Expand on a closed
// group flips its bound Signal to open and republishes expanded=true; inbound
// Collapse flips it back.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn disclosure_group_inbound_expand_flips_signal_and_republishes() {
    on_main(|| {
        let expanded: Signal<bool> = Signal::new(false);
        let (mut h, expanded) = openapp_widget::build_arena::paint_build(|| {
            let sig = expanded;
            let root = {
                let sig = sig.clone();
                move || WidgetApp::root(DisclosureGroup::new("Advanced", sig.clone()))
            };
            let mut h = {
                let __w606_mount_app = WidgetApp::new_once(root);
                let __w606_mount_size = WIN;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            let _ = h.advance(Duration::from_millis(16));
            (h, sig)
        });
        let router = install_at(&mut h);

        // Seed: collapsed → node carries expanded=false and DECLARES Expand
        // (not Collapse — the no-op direction is never offered).
        let (id, before, decl_expand, decl_collapse) =
            expandable_node(&full_tree(&h), accesskit::Role::Button);
        assert_eq!(
            before,
            Some(false),
            "seed: disclosure publishes expanded=false"
        );
        assert!(decl_expand, "a collapsed disclosure must DECLARE Expand");
        assert!(
            !decl_collapse,
            "a collapsed disclosure must NOT declare Collapse"
        );
        assert!(!expanded.peek(), "seed: bound Signal is collapsed");

        // Inbound Expand → the bound Signal flips to open, republished
        // expanded=true, and the node now DECLARES Collapse.
        send(&router, accesskit::Action::Expand, id);
        let _ = h.advance(Duration::from_millis(16));
        assert!(
            expanded.peek(),
            "inbound Expand must flip the bound disclosure Signal to open — \
             NOT a silently-inert gesture"
        );
        let (_id, after, decl_expand2, decl_collapse2) =
            expandable_node(&full_tree(&h), accesskit::Role::Button);
        assert_eq!(
            after,
            Some(true),
            "the republished node must carry expanded=true"
        );
        assert!(
            !decl_expand2,
            "now-expanded, the node must NOT declare Expand"
        );
        assert!(
            decl_collapse2,
            "now-expanded, the node must DECLARE Collapse"
        );

        // Inbound Collapse → flips back.
        send(&router, accesskit::Action::Collapse, id);
        let _ = h.advance(Duration::from_millis(16));
        assert!(
            !expanded.peek(),
            "inbound Collapse must flip the bound disclosure Signal back to closed"
        );
        assert_eq!(
            expandable_node(&full_tree(&h), accesskit::Role::Button).1,
            Some(false),
            "the republished node must carry expanded=false after Collapse"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// DROPDOWN — the popup-BUTTON trigger. Expand is deferred to the runtime's
// activation-click fallback (mounts the popup via the real handle() path);
// Collapse is honored reactively (dismiss_when_open tears the popup down).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn dropdown_inbound_expand_mounts_popup_then_collapse_dismisses_it() {
    on_main(|| {
        let selected: Signal<&'static str> = Signal::new("a");
        let mut h = openapp_widget::build_arena::paint_build(|| {
            let sig = selected;
            // Content-size the trigger (a top-left Column child) so its
            // committed AX bounds ARE the trigger rect — the window-space
            // centre the click-synthesis presses then lands ON the trigger,
            // exactly as it does for a real content-sized Dropdown (a
            // window-FILLING root would put the centre below the trigger strip).
            let root = move || {
                WidgetApp::root(
                    Column::new().child(dropdown(sig).option("a", "Apple").option("b", "Banana")),
                )
            };
            let mut h = {
                let __w606_mount_app = WidgetApp::new_once(root);
                let __w606_mount_size = WIN;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            let _ = h.advance(Duration::from_millis(16));
            h
        });
        let router = install_at(&mut h);

        // Seed: closed → the ComboBox trigger carries expanded=false and
        // DECLARES Expand; no popup is mounted.
        let (id, before, decl_expand, decl_collapse) =
            expandable_node(&full_tree(&h), accesskit::Role::ComboBox);
        assert_eq!(
            before,
            Some(false),
            "seed: closed Dropdown publishes expanded=false"
        );
        assert!(decl_expand, "a closed Dropdown must DECLARE Expand");
        assert!(
            !decl_collapse,
            "a closed Dropdown must NOT declare Collapse"
        );
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
            0,
            "seed: no popup mounted"
        );

        // Inbound Expand → the hook defers, the runtime synthesizes the
        // activation click, the real handle() path mounts the popup.
        send(&router, accesskit::Action::Expand, id);
        let _ = h.advance(Duration::from_millis(16));
        assert!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth() >= 1,
            "inbound Expand must mount the Dropdown popup (via the click-synthesis \
             fallback) — the trigger's open path really runs"
        );
        let (_id, mid, _, decl_collapse2) =
            expandable_node(&full_tree(&h), accesskit::Role::ComboBox);
        assert_eq!(
            mid,
            Some(true),
            "the republished trigger must carry expanded=true when open"
        );
        assert!(decl_collapse2, "the open trigger must DECLARE Collapse");

        // Inbound Collapse → the reactive hook flips is_open false;
        // dismiss_when_open tears the popup down.
        send(&router, accesskit::Action::Collapse, id);
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
            0,
            "inbound Collapse must dismiss the Dropdown popup (is_open.set(false) → \
             dismiss_when_open) — NOT a silently-inert gesture"
        );
        assert_eq!(
            expandable_node(&full_tree(&h), accesskit::Role::ComboBox).1,
            Some(false),
            "the republished trigger must carry expanded=false after Collapse"
        );
    });
}
