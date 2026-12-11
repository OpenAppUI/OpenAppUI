//! **container-item-nodes (a11y-airtight) — DEFAULT per-item nodes for the
//! OPTIONED controls (`SegmentedControl` / `TabPanel` / `RadioGroup`), driven
//! through a REAL runtime + a REAL `accesskit_consumer::Tree`.**
//!
//! These controls model their choices INTERNALLY (a `Vec` of segments / tabs /
//! options, NOT one arena widget per choice), so pre-fix an AT saw one node and
//! could neither enumerate the choices nor hear which is active. Each choice now
//! publishes as a role-appropriate ITEM child (`Tab` for segmented/tab,
//! `RadioButton` for radio) carrying the live selected/checked verdict + its
//! zero-based AccessKit position, and inbound Click switches/chooses it — all with ZERO
//! developer a11y code.
//!
//! What it pins (AP#18 load-bearing behaviours):
//!
//! * **SegmentedControl: per-segment `Tab` items + selection + inbound Click.**
//! * **TabPanel: per-tab `Tab` items + active carry + inbound Click switch.**
//! * **RadioGroup: per-option `RadioButton` items + checked carry (as accesskit
//!   `selected`) + inbound Click choose.**
//!
//! AP#18 reverts that re-RED this file: deleting any `accessibility_items`
//! override drops the item nodes (enumeration + parenting asserts fail);
//! deleting the `select`/`select_index` call in `accessibility_item_action`
//! leaves the choice inert (the selection Signal never changes).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::consumer_apply::ConsumerHarness;
use common::on_main;
use openapp_widgets::Accessible as _;

use std::num::NonZeroU64;
use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::Runtime;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{radio_group, segmented_control, tab_panel, text};

const VIEWPORT: Size = Size {
    width: 360.0,
    height: 240.0,
};

struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _u: openapp_widget::AxTreeUpdate) {}
}

fn frame(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
}

fn install(rt: &mut Runtime) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    rt.set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
    router_for_test
}

/// An item NodeId by (accesskit role, label) — restricted to STAMPED items
/// (`position_in_set` present) so a container that shares an item's role (e.g.
/// a `SegmentedControl`/`TabPanel` whose container + items are both tablist
/// roles) is never mistaken for an item.
fn item_id(
    update: &accesskit::TreeUpdate,
    role: accesskit::Role,
    name: &str,
) -> Option<accesskit::NodeId> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == role && n.label() == Some(name) && n.position_in_set().is_some())
        .map(|(id, _)| *id)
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
// SegmentedControl: 3 Tab items, the selected one carries selected + "1 of 3";
// inbound Click switches the bound Signal.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn segmented_control_publishes_tab_items_and_switches() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9701).unwrap()));
            let sel = Signal::new(0i32);
            let sc = segmented_control(sel.clone())
                .segment(0, "List")
                .segment(1, "Grid")
                .segment(2, "Columns");
            let root = rt.insert_dyn_scoped(Box::new(sc)).0;
            rt.set_root(root);
            let router = install(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let harness = ConsumerHarness::seed(seed.clone());

            let list = item_id(&seed, accesskit::Role::Tab, "List").expect("List tab item");
            let grid = item_id(&seed, accesskit::Role::Tab, "Grid").expect("Grid tab item");
            let cols = item_id(&seed, accesskit::Role::Tab, "Columns").expect("Columns tab item");

            let cid = seed
                .nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::TabList)
                .map(|(id, _)| *id)
                .expect("a TabList container");
            let children = harness.child_ids_of(cid);
            assert!(
                children.contains(&list) && children.contains(&grid) && children.contains(&cols),
                "segments are genuine Tab children of the TabList (consumer walk)"
            );
            assert_eq!(harness.position_in_set_of(list), Some(0));
            assert_eq!(harness.position_in_set_of(cols), Some(2));
            assert_eq!(harness.size_of_set_of(grid), Some(3));
            assert_eq!(
                harness.is_selected_of(list),
                Some(true),
                "List (index 0) is selected"
            );
            assert_ne!(harness.is_selected_of(grid), Some(true));

            // Inbound Click on "Columns" switches to segment 2.
            send(&router, accesskit::Action::Click, cols);
            frame(&mut rt);
            assert_eq!(
                sel.get(),
                2,
                "inbound Click on the Columns segment switches the bound Signal to 2"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// TabPanel: 3 Tab items, the active one carries selected; inbound Click switch.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn tab_panel_publishes_tab_items_and_switches() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9702).unwrap()));
            let sel = Signal::new(0i32);
            // The tab bodies self-insert at construction (phase7.3 session-only);
            // `paint_build` holds them inline so `insert_dyn`'s
            // `register_children` drains them into the runtime arena.
            let tp = openapp_widget::build_arena::paint_build(|| {
                tab_panel(sel.clone())
                    .tab(0, "First", text("body-a"))
                    .tab(1, "Second", text("body-b"))
                    .tab(2, "Third", text("body-c"))
            });
            let root = rt.insert_dyn_scoped(Box::new(tp)).0;
            rt.set_root(root);
            let router = install(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let harness = ConsumerHarness::seed(seed.clone());

            let first = item_id(&seed, accesskit::Role::Tab, "First").expect("First tab item");
            let second = item_id(&seed, accesskit::Role::Tab, "Second").expect("Second tab item");
            let third = item_id(&seed, accesskit::Role::Tab, "Third").expect("Third tab item");

            let cid = seed
                .nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::TabList)
                .map(|(id, _)| *id)
                .expect("a TabList container");
            let children = harness.child_ids_of(cid);
            assert!(
                children.contains(&first)
                    && children.contains(&second)
                    && children.contains(&third),
                "tabs are genuine Tab children of the TabList (consumer walk)"
            );
            assert_eq!(harness.position_in_set_of(second), Some(1));
            assert_eq!(harness.size_of_set_of(first), Some(3));
            assert_eq!(
                harness.is_selected_of(first),
                Some(true),
                "the First tab is active"
            );
            assert_ne!(harness.is_selected_of(second), Some(true));

            // Inbound Click on "Third" switches to tab 2.
            send(&router, accesskit::Action::Click, third);
            frame(&mut rt);
            assert_eq!(
                sel.get(),
                2,
                "inbound Click on the Third tab switches the bound Signal to 2"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// RadioGroup: 3 RadioButton items, the checked one carries selected; inbound
// Click chooses it. The container is a structural RadioGroup role (a11y-airtight
// NS-tier) — a distinct role from its RadioButton items, never itself an item.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn radio_group_publishes_radiobutton_items_and_chooses() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9703).unwrap()));
            let sel = Signal::new(1i32); // "Two" (index 1) checked
            let rg = radio_group(sel.clone())
                .option(0, "One")
                .option(1, "Two")
                .option(2, "Three")
                .accessibility_label("Size");
            let root = rt.insert_dyn_scoped(Box::new(rg)).0;
            rt.set_root(root);
            let router = install(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let harness = ConsumerHarness::seed(seed.clone());

            let one = item_id(&seed, accesskit::Role::RadioButton, "One").expect("One option item");
            let two = item_id(&seed, accesskit::Role::RadioButton, "Two").expect("Two option item");
            let three =
                item_id(&seed, accesskit::Role::RadioButton, "Three").expect("Three option item");

            // The container is the structural RadioGroup node ("Size") — a
            // distinct role from its RadioButton items (a11y-airtight NS-tier),
            // never itself an item.
            let container = seed
                .nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::RadioGroup)
                .map(|(id, _)| *id)
                .expect("the group container node (structural RadioGroup role)");
            let children = harness.child_ids_of(container);
            assert!(
                children.contains(&one) && children.contains(&two) && children.contains(&three),
                "options are genuine RadioButton children of the group (consumer walk)"
            );
            assert_eq!(harness.position_in_set_of(two), Some(1));
            assert_eq!(harness.size_of_set_of(one), Some(3));
            // Heat 1 / U6-2 — a radio option's choice is its checked carry,
            // read through the consumer as `toggled`.
            assert_eq!(
                harness.toggled_of(two),
                Some(accesskit::Toggled::True),
                "Two (index 1) is checked"
            );
            assert_eq!(harness.toggled_of(one), Some(accesskit::Toggled::False));

            // Inbound Click on "Three" chooses option 2.
            send(&router, accesskit::Action::Click, three);
            frame(&mut rt);
            assert_eq!(
                sel.get(),
                2,
                "inbound Click on the Three option chooses value 2 through the bound Signal"
            );
        });
    });
}
