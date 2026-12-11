//! **container-item-nodes (a11y-airtight) — DEFAULT per-day `ListBoxOption`
//! nodes for `CalendarView`, driven through a REAL runtime + a REAL
//! `accesskit_consumer::Tree`.**
//!
//! A `CalendarView` self-paints a 6×7 month grid and mints NO per-cell arena
//! children. This file pins that its DAY CELLS now publish as `ListBoxOption`
//! item nodes BY DEFAULT — each NAMED with the weekday-bearing localized date
//! readout, carrying the live selected-day verdict + its day-of-month ordinal —
//! resolved through the consumer with ZERO developer a11y code. These tests
//! verify node data and inbound Click selection, not native ordinal speech.
//!
//! What it pins (AP#18 load-bearing behaviours of `CalendarView`'s item impls):
//!
//! * **Enumeration + parenting + "N of M".** A July-2026 calendar publishes 31
//!   day `ListBoxOption` children of the `ListBox` container, the selected day
//!   (the 15th) stamped raw AccessKit `position_in_set = 14` / `size_of_set = 31`.
//! * **Named from the localized readout.** The selected day's item carries a
//!   non-empty, weekday-bearing name (not the bare day number).
//! * **Live selection + inbound Click.** The selected day reports
//!   `is_selected == true`; inbound Click on another day's node selects
//!   that day through the `selected` Signal (end-to-end).
//!
//! AP#18 reverts that re-RED this file: deleting `accessibility_items` drops all
//! day nodes; using the bare day number for the name breaks the readout assert;
//! deleting the `select` call in `accessibility_item_action` leaves the day
//! cell inert.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::consumer_apply::ConsumerHarness;
use common::on_main;

use std::num::NonZeroU64;
use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::Runtime;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{calendar_view, CalendarDate};

const VIEWPORT: Size = Size {
    width: 336.0,
    height: 380.0,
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

/// The day `ListBoxOption` NodeId whose raw AccessKit `position_in_set` equals
/// `pos - 1` (`pos` is the day-of-month ordinal) — resolved by the honest
/// stamped position, not a hard-coded id or a source string.
fn day_id_by_position(update: &accesskit::TreeUpdate, pos: usize) -> Option<accesskit::NodeId> {
    let position = pos.checked_sub(1)?;
    update
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == accesskit::Role::ListBoxOption && n.position_in_set() == Some(position)
        })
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

fn label_in(update: &accesskit::TreeUpdate, id: accesskit::NodeId) -> Option<String> {
    update
        .nodes
        .iter()
        .find(|(nid, _)| *nid == id)
        .and_then(|(_, n)| n.label().map(|s| s.to_string()))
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
// July 2026: 31 day items, the 15th selected with raw position 14 and size 31, named
// from the localized readout, parented under the ListBox — all through the
// consumer. Then an inbound Click on the 20th selects it.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn calendar_publishes_named_day_items_with_ordinal_and_selection() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9501).unwrap()));
            let selected = Signal::new(CalendarDate {
                year: 2026,
                month: 7,
                day: 15,
            });
            let cal = calendar_view(selected.clone());
            let root = rt.insert_dyn_scoped(Box::new(cal)).0;
            rt.set_root(root);
            let router = install(&mut rt);

            // Paint first (populates day_cells), then the activation full tree.
            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let harness = ConsumerHarness::seed(seed.clone());

            let cid = container_id(&seed);
            // 31 day cells → the container advertises 31.
            assert_eq!(
                harness.size_of_set_of(cid),
                Some(31),
                "the container advertises the honest 31-day month size"
            );

            let day15 = day_id_by_position(&seed, 15).expect("the 15th day item");
            let day1 = day_id_by_position(&seed, 1).expect("the 1st day item");
            let day31 = day_id_by_position(&seed, 31).expect("the 31st day item");
            assert!(
                day_id_by_position(&seed, 32).is_none(),
                "July has no 32nd day cell (no phantom item)"
            );

            let children = harness.child_ids_of(cid);
            assert!(
                children.contains(&day1) && children.contains(&day15) && children.contains(&day31),
                "day items are genuine children of the ListBox container (consumer walk)"
            );

            assert_eq!(harness.position_in_set_of(day15), Some(14));
            assert_eq!(harness.size_of_set_of(day15), Some(31));

            // Name-from-readout: a weekday-bearing localized string (NOT the bare
            // day number "15") — must contain the day + be materially longer.
            let name = label_in(&seed, day15).expect("the selected day item is named");
            assert!(
                name.contains("15") && name.len() > 2,
                "the day item is named with the localized weekday-bearing readout, \
                 not the bare day number (got {name:?})"
            );

            // The 15th is selected; the 1st is not.
            assert_eq!(
                harness.is_selected_of(day15),
                Some(true),
                "the 15th is selected"
            );
            assert_ne!(
                harness.is_selected_of(day1),
                Some(true),
                "the 1st is not selected"
            );

            // Inbound Click on the 20th selects July 20.
            let day20 = day_id_by_position(&seed, 20).expect("the 20th day item");
            let declares_click = seed
                .nodes
                .iter()
                .find(|(id, _)| *id == day20)
                .map(|(_, n)| n.supports_action(accesskit::Action::Click))
                .unwrap();
            assert!(
                declares_click,
                "a day ListBoxOption must declare Action::Click"
            );

            send(&router, accesskit::Action::Click, day20);
            frame(&mut rt);
            assert_eq!(
                selected.get(),
                CalendarDate {
                    year: 2026,
                    month: 7,
                    day: 20
                },
                "inbound Click on the 20th day item selects July 20 through the \
                 selected Signal"
            );
        });
    });
}
