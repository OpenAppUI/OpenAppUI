//! **INBOUND synthetic-collection-item action END-TO-END through the REAL
//! runtime** — the operable counterpart to `Widget::accessibility_items`.
//!
//! Drives the full chain a VoiceOver "press" (or "scroll to") on a materialized
//! collection row takes:
//!
//! ```text
//!   AT enqueues Action::Click / ScrollIntoView targeting a SYNTHETIC ITEM
//!   NodeId (minted in the reserved top-two-bits-set range, NO backing widget)
//!     → router.at_thread_send  (AT-thread → main-thread channel)
//!     → Runtime::tick step-1a drain  (runtime.rs inbound dispatch)
//!     → item-owner reverse-map resolve  (item NodeId → (owning widget, key))
//!     → Arena::accessibility_item_action funnel
//!     → Widget::accessibility_item_action(key, AxItemAction::{Click,ScrollIntoView})
//! ```
//!
//! The synthetic item node carries NO backing `WidgetId`, so the runtime's
//! widget-id recovery would mis-resolve it; the reverse owner map
//! (`WindowAxState::ax_item_owner`, populated by the publish engine) is the ONLY
//! route back to the owning collection + the STABLE key it published. This gate
//! proves the row a VoiceOver user navigated to (published with `name` "beta",
//! key 102) is the one whose `accessibility_item_action` fires — with the RIGHT
//! key and the RIGHT action.
//!
//! Band-aid-immune: the observable is the REAL `(key, action)` the widget's
//! `accessibility_item_action` hook recorded (a shared `RefCell` log mutated
//! from inside the production `&mut self` hook), NOT a source string and NOT the
//! outbound producer in isolation. The item NodeId is resolved by its published
//! `ListItem` label through the REAL `publish_full_ax_tree` output.
//!
//! AP#18 load-bearing reverts (each REDs this file):
//!   * remove the runtime step-1a item-owner resolve arm → the Click is drained
//!     but the item action never routes → the log stays empty → RED.
//!   * remove `attach_items`' `owner.insert(node_id, (widget_id, key))` →
//!     `ax_item_owner` never learns the reverse edge → unresolved → RED.
//!   * key the item NodeId on the window index instead of `item.key` → the
//!     resolved key is wrong → the `(102, Click)` assertion fails.
//!   * make `ListItem` non-activatable in `declare_inbound_actions` → the node
//!     declares no Click (a real AT would not send it); the DECLARED==HANDLED
//!     partner is broken (asserted here too).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widget::{
    AccessibilityNode, AxItem, AxItemAction, AxItemCollection, AxRole, PaintCtx, Renderable,
    Widget, WidgetApp,
};

use common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 240.0,
};

/// The `(key, action)` pairs the widget's inbound hook actually received.
type ActionLog = Rc<RefCell<Vec<(u64, AxItemAction)>>>;

/// A minimal synthetic COLLECTION widget: publishes one `ListBox` container
/// node + a fixed materialized window of `ListItem` rows via
/// `accessibility_items`, and records every inbound `accessibility_item_action`
/// into a shared log. Stands in for a list/table/tree/virtual-list before the
/// downstream builders wire the real containers onto this machinery.
struct CollectionProbe {
    /// `(key, absolute model index, row name)` for each materialized row.
    window: Vec<(u64, usize, &'static str)>,
    total: usize,
    log: ActionLog,
}

impl Renderable for CollectionProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for CollectionProbe {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::ListBox).with_name(Some("Notes".into())))
    }

    fn accessibility_items(&self) -> Option<AxItemCollection> {
        Some(AxItemCollection::new(
            self.total,
            self.window
                .iter()
                .enumerate()
                .map(|(slot, &(key, position, name))| {
                    AxItem::new(
                        key,
                        position,
                        AccessibilityNode::new(AxRole::ListItem).with_name(Some(name.into())),
                    )
                    // Widget-local row band (20 logical px per window slot) —
                    // the shape a real flat collection publishes. The INBOUND
                    // routing under test keys on `key`, never on geometry, so
                    // this only keeps the fixture honest against the frameless
                    // default.
                    .with_rect(Some([0.0, slot as f32 * 20.0, 160.0, 20.0]))
                })
                .collect(),
        ))
    }

    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        openapp_widget::AxActionTable::default()
            .click(move |_ctx| self.log.borrow_mut().push((key, AxItemAction::Click)))
            .reveal(move |_ctx| {
                self.log
                    .borrow_mut()
                    .push((key, AxItemAction::ScrollIntoView))
            })
    }
}

/// No-op outbound backend — the inbound item path is what we exercise.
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

/// The `ListItem` node id whose published label is `name`.
fn item_id_by_label(update: &accesskit::TreeUpdate, name: &str) -> accesskit::NodeId {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::ListItem && n.label() == Some(name))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("a ListItem node labelled {name:?} must be published"))
}

fn send(router: &ActionRequestRouter, action: accesskit::Action, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
}

fn rooted_collection() -> (HeadlessHarness<WidgetApp>, ActionLog) {
    let log: ActionLog = Rc::new(RefCell::new(Vec::new()));
    let log_for_widget = Rc::clone(&log);
    let root = move || {
        WidgetApp::root(CollectionProbe {
            window: vec![(101, 5, "alpha"), (102, 6, "beta")],
            total: 30,
            log: Rc::clone(&log_for_widget),
        })
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new(root);
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = h.advance(Duration::from_millis(16));
    (h, log)
}

// ════════════════════════════════════════════════════════════════════════
// THE SHIP-GATE: inbound Click on the item node published for key 102 ("beta")
// reaches accessibility_item_action(102, Click) on the owning collection.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn inbound_click_on_item_reaches_owning_widget_with_stable_key() {
    on_main(|| {
        let (mut h, log) = openapp_widget::build_arena::paint_build(rooted_collection);
        let router = install_at(&mut h);

        // The published tree carries the item nodes; the item the AT navigates
        // to is "beta" (key 102, model index 6 ⇒ published position 7 of 30).
        let update = full_tree(&h);
        let beta = item_id_by_label(&update, "beta");
        // The item node must DECLARE Click (else a real AT never sends it).
        let beta_declares_click = update
            .nodes
            .iter()
            .find(|(id, _)| *id == beta)
            .map(|(_, n)| n.supports_action(accesskit::Action::Click))
            .unwrap();
        assert!(
            beta_declares_click,
            "the ListItem node must declare Action::Click (activatable role) so \
             a real AT sends the press"
        );

        assert!(log.borrow().is_empty(), "seed: no action received yet");

        // The AT presses "beta".
        send(&router, accesskit::Action::Click, beta);
        let _ = h.advance(Duration::from_millis(16));

        assert_eq!(
            log.borrow().as_slice(),
            &[(102u64, AxItemAction::Click)],
            "inbound Click on the item node published for key 102 must reach \
             accessibility_item_action(102, Click) on the owning collection — \
             resolved through the reverse owner map, with the STABLE key"
        );
    });
}

// ScrollIntoView routes too (the virtualized-target operable path), and to the
// CORRECT key: pressing the "alpha" node hands key 101.
#[test]
fn inbound_scroll_into_view_routes_to_correct_key() {
    on_main(|| {
        let (mut h, log) = openapp_widget::build_arena::paint_build(rooted_collection);
        let router = install_at(&mut h);

        let update = full_tree(&h);
        let alpha = item_id_by_label(&update, "alpha");

        send(&router, accesskit::Action::ScrollIntoView, alpha);
        let _ = h.advance(Duration::from_millis(16));

        assert_eq!(
            log.borrow().as_slice(),
            &[(101u64, AxItemAction::ScrollIntoView)],
            "inbound ScrollIntoView on the item for key 101 must reach \
             accessibility_item_action(101, ScrollIntoView)"
        );
    });
}

// A stale / unmapped item NodeId (one never in the owner map) is DROPPED, not
// mis-routed to some bogus widget — the log stays empty.
#[test]
fn inbound_action_on_unmapped_item_id_is_dropped() {
    on_main(|| {
        let (mut h, log) = openapp_widget::build_arena::paint_build(rooted_collection);
        let router = install_at(&mut h);
        let _ = full_tree(&h);

        // An id in the reserved item range that no publish ever minted.
        let bogus = accesskit::NodeId(((1u64 << 63) | (1u64 << 62)) + 9_999_999);
        send(&router, accesskit::Action::Click, bogus);
        let _ = h.advance(Duration::from_millis(16));

        assert!(
            log.borrow().is_empty(),
            "an inbound action on an unmapped item NodeId must be dropped, never \
             mis-routed to the owning collection"
        );
    });
}
