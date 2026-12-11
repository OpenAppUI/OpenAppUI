//! **THE ZERO-DEV-EFFORT DOCTRINE, IN ONE TEST (a11y-airtight verifier).**
//!
//! The whole point of the compliance-by-default wave: an app author who writes
//! NO accessibility builder calls at all still ships a fully-enumerable,
//! operable accessibility tree. This test builds exactly that app — a
//! `list_view` over a 3-row `VecModel`, a `DisclosureGroup`, and a bound
//! `text_field`, with ZERO `.accessibility*` calls — publishes the full tree
//! into a REAL `accesskit_consumer::Tree`, and drives a real inbound Expand
//! gesture. It asserts, THROUGH the consumer (never a source string):
//!
//!   * the list publishes 3 `ListBoxOption` item children, each NAMED from its
//!     row content and stamped `position_in_set` / `size_of_set`;
//!   * the disclosure declares `Action::Expand` and an inbound Expand opens it
//!     (bound `Signal` flips, republished `expanded == true`);
//!   * the text field publishes its role + current value.
//!
//! THE CONTAINER-DEFAULT FLIP (a11y-airtight compliance-by-default): a
//! collection CONTAINER now publishes its structural AX node BY DEFAULT — an
//! UNNAMED `list_view` emits a `ListBox` (name `None`, the structural role
//! carries no name requirement) and its synthetic item children realize
//! through it. So this acceptance app makes ZERO `.accessibility*` calls at
//! all, and the list still enumerates + operates. The opt-OUT is
//! `.accessibility_hidden()`.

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
use openapp_widgets::{list_view, text, text_field_bound, Column, DisclosureGroup};

use common::consumer_apply::ConsumerHarness;
use common::on_main;

use openapp_model::VecModel;

const WIN: Size = Size {
    width: 320.0,
    height: 480.0,
};

struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

/// Card `w6-05b2-ii` (F7 / ruling 3) — a row item carries no name of its own:
/// its MOUNTED row content is its AX descendants and names it. The item whose
/// labelled descendants, in tree order, are `content` (a table row's cells in
/// column order; `&[]` is a row with no content).
fn item_by_content(update: &accesskit::TreeUpdate, content: &[&str]) -> Option<accesskit::NodeId> {
    let node = |id: accesskit::NodeId| {
        update
            .nodes
            .iter()
            .find(|(nid, _)| *nid == id)
            .map(|(_, n)| n)
    };
    fn labels_under<'a>(
        node: &dyn Fn(accesskit::NodeId) -> Option<&'a accesskit::Node>,
        id: accesskit::NodeId,
        out: &mut Vec<String>,
    ) {
        let Some(n) = node(id) else { return };
        for child in n.children() {
            if let Some(c) = node(*child) {
                if let Some(label) = c.label() {
                    out.push(label.to_string());
                }
            }
            labels_under(node, *child, out);
        }
    }
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::ListBoxOption)
        .find(|(id, _)| {
            let mut labels = Vec::new();
            labels_under(&node, *id, &mut labels);
            labels == content
        })
        .map(|(id, _)| *id)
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

fn container_id(update: &accesskit::TreeUpdate) -> accesskit::NodeId {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::ListBox)
        .map(|(id, _)| *id)
        .expect("a ListBox container node must publish")
}

fn send(router: &ActionRequestRouter, action: accesskit::Action, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
}

#[test]
fn zero_dev_effort_app_publishes_enumerable_operable_tree() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::caret::install_default_text_model_registry_factory();
        // The bound state the app author owns — NOT accessibility code.
        let expanded: Signal<bool> = Signal::new(false);
        let field_value: Signal<String> = Signal::new(String::from("hello"));

        let (mut h, expanded) = openapp_widget::build_arena::paint_build(|| {
            let exp = expanded;
            let val = field_value;
            let exp_out = exp.clone();
            let root = move || {
                let rows = VecModel::from(vec![
                    String::from("Alpha"),
                    String::from("Beta"),
                    String::from("Gamma"),
                ]);
                WidgetApp::root(
                    Column::new()
                        // A list_view over 3 string rows — ZERO a11y calls. The
                        // container publishes a ListBox BY DEFAULT and its item
                        // nodes come for free (the container-default flip).
                        .child(list_view(rows, |s: &String, _| text(s.clone())))
                        // A disclosure group — no a11y calls at all.
                        .child(DisclosureGroup::new("Advanced", exp))
                        // A bound text field — no a11y calls at all.
                        .child(text_field_bound(val).build()),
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
            (h, exp_out)
        });
        let router = install_at(&mut h);

        // ── Publish the full activation tree into a REAL consumer. ──
        let seed = full_tree(&h);
        let harness = ConsumerHarness::seed(seed.clone());

        // 1. THE LIST — 3 named, parented, "N of M" item children.
        let cid = container_id(&seed);
        let a = item_by_content(&seed, &["Alpha"]).expect("row 'Alpha' item node");
        let b = item_by_content(&seed, &["Beta"]).expect("row 'Beta' item node");
        let g = item_by_content(&seed, &["Gamma"]).expect("row 'Gamma' item node");
        let children = harness.child_ids_of(cid);
        assert!(
            children.contains(&a) && children.contains(&b) && children.contains(&g),
            "all 3 rows are genuine CHILDREN of the list container through the consumer walk"
        );
        assert_eq!(
            harness.position_in_set_of(a),
            Some(0),
            "row Alpha carries raw AccessKit position 0"
        );
        assert_eq!(
            harness.position_in_set_of(g),
            Some(2),
            "row Gamma carries raw AccessKit position 2"
        );
        assert_eq!(
            harness.size_of_set_of(b),
            Some(3),
            "each item carries the honest full size (3)"
        );

        // 2. THE DISCLOSURE — declares Expand, and inbound Expand opens it.
        let (disc_id, before_expanded, decl_expand) = seed
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Button && n.label() == Some("Advanced"))
            .map(|(id, n)| {
                (
                    *id,
                    n.is_expanded(),
                    n.supports_action(accesskit::Action::Expand),
                )
            })
            .expect("the disclosure publishes a Button node named 'Advanced'");
        assert_eq!(
            before_expanded,
            Some(false),
            "seed: disclosure is collapsed"
        );
        assert!(
            decl_expand,
            "a collapsed disclosure DECLARES Expand with zero a11y code"
        );
        assert!(!expanded.peek(), "seed: bound Signal collapsed");

        send(&router, accesskit::Action::Expand, disc_id);
        let _ = h.advance(Duration::from_millis(16));
        assert!(
            expanded.peek(),
            "inbound Expand flips the disclosure's bound Signal open — not inert"
        );
        let after = full_tree(&h);
        let disc_after = after
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Button && n.label() == Some("Advanced"))
            .map(|(_, n)| n.is_expanded())
            .expect("the disclosure still publishes after expanding");
        assert_eq!(
            disc_after,
            Some(true),
            "the republished disclosure carries expanded=true"
        );

        // 3. THE TEXT FIELD — publishes a text-input role carrying its value.
        let field = after.nodes.iter().find(|(_, n)| {
            matches!(
                n.role(),
                accesskit::Role::TextInput | accesskit::Role::MultilineTextInput
            ) && n.value() == Some("hello")
        });
        assert!(
            field.is_some(),
            "the bound text_field publishes a text-input role carrying its current value \
             'hello' with zero a11y code"
        );
    });
}

/// THE CONTAINER-DEFAULT FLIP, isolated: a `list_view` with NO `.accessibility*`
/// call whatsoever publishes a `ListBox` container node (name `None` — a
/// structural role needs no name) AND realizes its 3 synthetic `ListBoxOption`
/// item children through it, each named from row content and stamped
/// `position_in_set` / `size_of_set`, verified THROUGH the real consumer.
/// This is the deliberate inversion of the old opt-in boundary: the unnamed
/// collection is no longer invisible to assistive technology.
#[test]
fn unnamed_list_publishes_container_and_items_by_default() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut h = openapp_widget::build_arena::paint_build(|| {
            let root = || {
                let rows = VecModel::from(vec![
                    String::from("Alpha"),
                    String::from("Beta"),
                    String::from("Gamma"),
                ]);
                // NO .accessibility_label — a truly bare list_view.
                WidgetApp::root(
                    Column::new().child(list_view(rows, |s: &String, _| text(s.clone()))),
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
        let _ = install_at(&mut h);
        let seed = full_tree(&h);

        // The container publishes a ListBox with NO name (structural default).
        let cid = seed
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::ListBox)
            .map(|(id, n)| {
                assert_eq!(
                    n.label(),
                    None,
                    "an unnamed collection's structural node carries no name"
                );
                *id
            })
            .expect("an UNNAMED list_view must publish a ListBox container BY DEFAULT");

        // The 3 rows realize as genuine item children through the real consumer.
        let harness = ConsumerHarness::seed(seed.clone());
        let a = item_by_content(&seed, &["Alpha"]).expect("row 'Alpha' item node");
        let b = item_by_content(&seed, &["Beta"]).expect("row 'Beta' item node");
        let g = item_by_content(&seed, &["Gamma"]).expect("row 'Gamma' item node");
        let children = harness.child_ids_of(cid);
        assert!(
            children.contains(&a) && children.contains(&b) && children.contains(&g),
            "all 3 rows of an UNNAMED list are genuine CHILDREN of the container \
             through the consumer walk — zero a11y code"
        );
        assert_eq!(harness.position_in_set_of(a), Some(0));
        assert_eq!(harness.size_of_set_of(g), Some(3));
    });
}
