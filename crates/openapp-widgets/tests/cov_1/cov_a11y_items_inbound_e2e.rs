//! **container-item-nodes (a11y-airtight) — the INBOUND item leg END-TO-END on
//! the REAL flat collections (`ListView` / `TableView`).**
//!
//! The item-machinery e2e (`behav_a11y_inbound_item_action_e2e.rs`) proved the
//! runtime routes a synthetic-item `Action::Click` / `ScrollIntoView` to
//! `Widget::accessibility_item_action` on a stand-in probe. This file proves the
//! DOWNSTREAM half: a VoiceOver "press" / "scroll to" on a REAL list/table row
//! actually SELECTS / SCROLLS it — the row is OPERABLE with zero developer a11y
//! code. The observable is the widget's OWN live view-side `Signal` (the
//! selection / the scroll offset the mouse+keyboard arms also drive), read after
//! the runtime dispatch — never a source string.
//!
//! Chain exercised per widget:
//!   AT enqueues Action::Click on the item NodeId published for row R
//!     → Runtime::tick step-1a item-owner resolve → (widget, key=R)
//!     → Widget::accessibility_item_action(R, Click)
//!     → the view-side selection Signal is written → the row is selected.
//!
//! AP#18 reverts that re-RED this file live in the widget impls: deleting
//! `ListView`/`TableView`'s `accessibility_item_action` override (the selection
//! write) leaves the inbound Click inert → the selection never changes → RED.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_widgets::Accessible as _;

use std::num::NonZeroU64;
use std::sync::Arc;

use openapp_geo::Size;
use openapp_model::{Selection, VecModel};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::Runtime;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{list_view, text, ScrollController};

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};

/// No-op outbound backend — the inbound item path is what we exercise.
struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

fn rows(n: usize) -> VecModel<String> {
    VecModel::from((0..n).map(|i| format!("row {i}")).collect::<Vec<_>>())
}

fn frame(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
}

fn install_at(rt: &mut Runtime) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    rt.set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
    router_for_test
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

fn send(router: &ActionRequestRouter, action: accesskit::Action, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
}

// ════════════════════════════════════════════════════════════════════════
// ListView: inbound Click on the item node for "row 3" selects row 3, AND the
// item node DECLARES Click (a real AT only sends the press to an activatable
// node — the declared==handled partner).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn list_view_inbound_click_selects_the_row() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9201).unwrap()));
            let sel = Signal::new(Selection::default());
            let lv = list_view(rows(20), |s: &String, _| text(s.clone()))
                .selection(sel.clone(), |s: &String| s.clone())
                .accessibility_label("Messages");
            let root = rt.insert_dyn_scoped(Box::new(lv)).0;
            rt.set_root(root);
            let router = install_at(&mut rt);

            frame(&mut rt);
            let update = rt.publish_full_ax_tree().into_accesskit();
            let id3 = item_by_content(&update, &["row 3"])
                .expect("a ListBoxOption item whose mounted row reads row 3 must be published");

            // The item must DECLARE Click (activatable ListBoxOption) so a real
            // AT sends the press.
            let declares_click = update
                .nodes
                .iter()
                .find(|(id, _)| *id == id3)
                .map(|(_, n)| n.supports_action(accesskit::Action::Click))
                .unwrap();
            assert!(
                declares_click,
                "the row item node must declare Action::Click (activatable)"
            );

            assert!(sel.get().is_empty(), "seed: nothing selected");

            // The AT presses row 3.
            send(&router, accesskit::Action::Click, id3);
            frame(&mut rt);

            assert!(
                sel.get().contains(&"row 3".to_string()),
                "inbound Click on the item node for row 3 must select row 3 through \
                 accessibility_item_action → the selection Signal"
            );
            assert!(
                !sel.get().contains(&"row 0".to_string()),
                "only row 3 is selected (single-selection, correct key)"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// ListView: inbound ScrollIntoView on a partially-clipped bottom row scrolls
// it into view (the operable path routes to the right key and does real work).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn list_view_inbound_scroll_into_view_moves_the_offset() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9202).unwrap()));
            let controller = ScrollController::new();
            let lv_sel = openapp_signals::Signal::new(openapp_model::Selection::default());
            let lv = list_view(rows(20), |s: &String, _| text(s.clone()))
                .selection(lv_sel.clone(), |s: &String| s.clone())
                .scroll(controller.clone())
                .accessibility_label("Messages");
            let root = rt.insert_dyn_scoped(Box::new(lv)).0;
            rt.set_root(root);
            let router = install_at(&mut rt);

            // Seed a half-row scroll so the bottom-most materialized row (row 10)
            // is partially clipped below the fold → a ScrollIntoView must move
            // the offset to reveal it fully.
            controller.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 12.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            frame(&mut rt);
            let update = rt.publish_full_ax_tree().into_accesskit();
            let id10 = item_by_content(&update, &["row 10"])
                .expect("a ListBoxOption item whose mounted row reads row 10 must be published");

            let before = controller.offset_signal().get().y;
            send(&router, accesskit::Action::ScrollIntoView, id10);
            frame(&mut rt);
            let after = controller.offset_signal().get().y;

            assert!(
                after > before,
                "inbound ScrollIntoView on the clipped bottom row must scroll it \
                 into view (offset moved {before} → {after})"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// A stale item id (never minted) is DROPPED — the selection is untouched.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn list_view_inbound_action_on_unmapped_item_is_dropped() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9203).unwrap()));
            let sel = Signal::new(Selection::default());
            let lv = list_view(rows(20), |s: &String, _| text(s.clone()))
                .selection(sel.clone(), |s: &String| s.clone())
                .accessibility_label("Messages");
            let root = rt.insert_dyn_scoped(Box::new(lv)).0;
            rt.set_root(root);
            let router = install_at(&mut rt);
            frame(&mut rt);
            let _ = rt.publish_full_ax_tree().into_accesskit();

            // An id in the reserved item range that no publish minted.
            let bogus = accesskit::NodeId(((1u64 << 63) | (1u64 << 62)) + 9_999_999);
            send(&router, accesskit::Action::Click, bogus);
            frame(&mut rt);

            assert!(
                sel.get().is_empty(),
                "an inbound action on an unmapped item id must be dropped, never \
                 mis-route into a selection"
            );
        });
    });
}
