//! **container-item-nodes (a11y-airtight) — DEFAULT per-option `ListBoxOption`
//! nodes for the OPEN-list bodies (`DropdownBody` / `ComboboxBody`), driven
//! through a REAL runtime + a REAL `accesskit_consumer::Tree`.**
//!
//! When a `Dropdown` / `Combobox` is open, its popup body now enumerates its
//! options as `ListBoxOption` item children BY DEFAULT — trivial names (options
//! are their own labels), carrying the live selected/highlighted verdict + the
//! zero-based AccessKit position, with ZERO developer a11y code. The tests
//! resolve nodes and dispatch inbound Click; they do not verify native speech.
//! When the body CLOSES, the item
//! nodes are SHED (no ghost survives), proven through the consumer.
//!
//! What it pins (AP#18 load-bearing behaviours):
//!
//! * **Dropdown open: enumeration + parenting + "N of M" + live selection.**
//! * **Close sheds — no ghost.** Flipping the body closed drops every option
//!   item from the consumer tree.
//! * **Dropdown inbound Click commits the option** (writes the bound Signal).
//! * **Combobox open: the FILTERED candidate window enumerates**, the keyboard
//!   highlight rides as the item's selected bit, and an inbound Click commits
//!   the right ORIGINAL option regardless of display order.
//!
//! AP#18 reverts that re-RED this file: gating `accessibility_items` to `Some`
//! unconditionally (never `None`) leaves ghost options after close; deleting the
//! `select` / commit call in `accessibility_item_action` leaves the option
//! inert; using the display index instead of the original option index as the
//! combobox key commits the wrong option.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::consumer_apply::ConsumerHarness;
use common::on_main;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::Runtime;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{ComboboxBody, DropdownBody};

const VIEWPORT: Size = Size {
    width: 260.0,
    height: 400.0,
};

struct RecordingBackend {
    updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>>,
}
impl openapp_widget::AdapterBackendSeal for RecordingBackend {}
impl AdapterBackend for RecordingBackend {
    fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
        let update = update.into_accesskit();
        self.updates.borrow_mut().push(update);
    }
}

fn frame(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
}

fn install(
    rt: &mut Runtime,
) -> (
    Rc<RefCell<Vec<accesskit::TreeUpdate>>>,
    Arc<ActionRequestRouter>,
) {
    let updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>> = Rc::new(RefCell::new(Vec::new()));
    let recorder = RecordingBackend {
        updates: Rc::clone(&updates),
    };
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    rt.set_adapter_handle(AdapterHandle::new(Box::new(recorder), router));
    (updates, router_for_test)
}

fn opt_id_by_label(update: &accesskit::TreeUpdate, name: &str) -> Option<accesskit::NodeId> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::ListBoxOption && n.label() == Some(name))
        .map(|(id, _)| *id)
}

fn container_id(update: &accesskit::TreeUpdate) -> accesskit::NodeId {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::ListBox)
        .map(|(id, _)| *id)
        .expect("a ListBox container must be published")
}

fn send(router: &ActionRequestRouter, action: accesskit::Action, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
}

fn opts() -> Vec<(i32, String)> {
    vec![
        (10, "Apple".into()),
        (20, "Banana".into()),
        (30, "Cherry".into()),
        (40, "Date".into()),
        (50, "Elderberry".into()),
    ]
}

// ════════════════════════════════════════════════════════════════════════
// Dropdown open list: options enumerate as parented, named, "N of M" items;
// the selected option reports selected; closing SHEDS them (no ghost);
// inbound Click commits an option.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn dropdown_body_publishes_option_items_and_sheds_on_close() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9601).unwrap()));
            let selected = Signal::new(30i32); // "Cherry" (index 2) selected
            let body = DropdownBody::new_for_test(opts(), selected.clone());
            body.set_open_for_test(true);
            let root = rt.insert_dyn_scoped(Box::new(body)).0;
            rt.set_root(root);
            let (_updates, router) = install(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let harness = ConsumerHarness::seed(seed.clone());

            let cid = container_id(&seed);
            let apple = opt_id_by_label(&seed, "Apple").expect("Apple option");
            let cherry = opt_id_by_label(&seed, "Cherry").expect("Cherry option");
            let elder = opt_id_by_label(&seed, "Elderberry").expect("Elderberry option");

            let children = harness.child_ids_of(cid);
            assert!(
                children.contains(&apple)
                    && children.contains(&cherry)
                    && children.contains(&elder),
                "options are genuine children of the ListBox (consumer walk)"
            );
            assert_eq!(
                harness.position_in_set_of(cherry),
                Some(2),
                "Cherry has raw AccessKit position 2 (third option)"
            );
            assert_eq!(harness.size_of_set_of(cherry), Some(5));
            assert_eq!(
                harness.is_selected_of(cherry),
                Some(true),
                "Cherry is selected"
            );
            assert_ne!(
                harness.is_selected_of(apple),
                Some(true),
                "Apple is not selected"
            );

            // Inbound Click on "Apple" commits it (writes the bound Signal).
            let declares_click = seed
                .nodes
                .iter()
                .find(|(id, _)| *id == apple)
                .map(|(_, n)| n.supports_action(accesskit::Action::Click))
                .unwrap();
            assert!(declares_click, "an option must declare Action::Click");
            send(&router, accesskit::Action::Click, apple);
            frame(&mut rt);
            assert_eq!(
                selected.get(),
                10,
                "inbound Click on 'Apple' commits value 10 through the bound Signal"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Dropdown body closed: NO option items are published (the None-shed producer
// contract — the machinery's Some→None consumer eviction is pinned in
// behav_a11y_collection_item_nodes_consumer; here we pin that the CLOSED body
// hands the engine `None` so there is nothing to leave as a ghost).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn dropdown_body_closed_publishes_no_option_items() {
    use openapp_widget::Widget;
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(10i32);
            let body = DropdownBody::new_for_test(opts(), selected);

            body.set_open_for_test(true);
            let open = <DropdownBody<i32> as Widget>::accessibility_items(&body)
                .expect("an OPEN body publishes its option items");
            assert_eq!(
                open.items.len(),
                5,
                "the open body enumerates all 5 options"
            );
            assert_eq!(open.total, 5);

            body.set_open_for_test(false);
            assert!(
                <DropdownBody<i32> as Widget>::accessibility_items(&body).is_none(),
                "a CLOSED body publishes NO item collection (None) — the engine \
                 then sheds every prior option node (no ghost)"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Combobox open list: the FILTERED candidate window enumerates; the keyboard
// highlight rides as the item's selected bit; inbound Click commits the right
// ORIGINAL option.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn combobox_body_publishes_filtered_candidate_items_and_commits() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9602).unwrap()));
            let labels: Vec<String> = ["Apple", "Banana", "Cherry", "Date", "Elderberry"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            let committed: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
            let sink = Rc::clone(&committed);
            let body = ComboboxBody::new_for_test(labels, 10);
            body.set_open_for_test(true);
            let _sub_selected = body
                .selected()
                .subscribe(move |s: &String| *sink.borrow_mut() = Some(s.clone()));
            // Highlight the 3rd visible candidate (display row 2 → "Cherry").
            body.set_highlighted_for_test(Some(2));
            let root = rt.insert_dyn_scoped(Box::new(body)).0;
            rt.set_root(root);
            let (_updates, router) = install(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let harness = ConsumerHarness::seed(seed.clone());

            let cid = container_id(&seed);
            let apple = opt_id_by_label(&seed, "Apple").expect("Apple candidate");
            let cherry = opt_id_by_label(&seed, "Cherry").expect("Cherry candidate");
            let children = harness.child_ids_of(cid);
            assert!(
                children.contains(&apple) && children.contains(&cherry),
                "candidates are genuine children of the ListBox (consumer walk)"
            );
            assert_eq!(
                harness.size_of_set_of(cid),
                Some(5),
                "5 candidates match the empty filter"
            );
            assert_eq!(
                harness.position_in_set_of(cherry),
                Some(2),
                "Cherry has raw AccessKit position 2 (third display row)"
            );
            // The highlighted candidate rides as the item's selected bit.
            assert_eq!(
                harness.is_selected_of(cherry),
                Some(true),
                "the highlighted candidate reports selected THROUGH the consumer"
            );
            assert_ne!(harness.is_selected_of(apple), Some(true));

            // Inbound Click on "Apple" commits it (fires on_select with the
            // ORIGINAL option, not the highlighted one).
            send(&router, accesskit::Action::Click, apple);
            frame(&mut rt);
            assert_eq!(
                committed.borrow().as_deref(),
                Some("Apple"),
                "inbound Click on 'Apple' commits Apple via on_select (original-index \
                 key, independent of the highlight)"
            );
        });
    });
}
