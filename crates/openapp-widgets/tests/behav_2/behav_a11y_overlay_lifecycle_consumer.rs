//! w4-07: Toast lifecycle through real detached widgets, the production frame
//! adapter and a live accesskit_consumer::Tree. Full activation, subsequent
//! updates, arena/AX identity, removal and full-vs-incremental parity are all
//! observed. Ordinary quiescent frames need not re-emit unchanged nodes.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use crate::toast_fixture::{AxDriver, ToastFixture};
use common::consumer_apply::ConsumerHarness;
use common::on_main;
use openapp_geo::{Rect, Size};
use openapp_widget::Widget;
use openapp_widgets::{Toast, ToastQueue};

const SIZE: Size = Size {
    width: 800.0,
    height: 600.0,
};
fn mounted() -> (ToastQueue, AxDriver) {
    let queue = ToastQueue::new();
    let fixture = ToastFixture::new(
        queue.clone(),
        Rect {
            origin: openapp_geo::Point::ZERO,
            size: SIZE,
        },
        &openapp_style::Theme::light(),
    );
    (queue, AxDriver::new(fixture.app, SIZE))
}
fn alert_id_by_label(update: &accesskit::TreeUpdate, label: &str) -> Option<accesskit::NodeId> {
    update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::Alert && node.label() == Some(label))
        .map(|(id, _)| *id)
}
fn assert_tree_parity(harness: &ConsumerHarness, snapshot: accesskit::TreeUpdate) {
    let ids: Vec<_> = snapshot.nodes.iter().map(|(id, _)| *id).collect();
    let fresh = ConsumerHarness::seed(snapshot);
    assert!(
        !ids.is_empty(),
        "full reference must contain the real window tree"
    );
    for id in ids {
        assert!(
            harness.has_node(id),
            "full snapshot node {id:?} must already be resident"
        );
        assert_eq!(
            harness.label_of(id),
            fresh.label_of(id),
            "label parity for {id:?}"
        );
        assert_eq!(
            harness.child_ids_of(id),
            fresh.child_ids_of(id),
            "children parity for {id:?}"
        );
        assert_eq!(
            harness.bounding_box_of(id),
            fresh.bounding_box_of(id),
            "bounds parity for {id:?}"
        );
    }
}

#[test]
fn visible_toast_incremental_does_not_crash_active_consumer() {
    on_main(|| {
        let (queue, mut driver) = mounted();
        let mut harness = ConsumerHarness::seed(driver.activate());
        queue.push(Toast::info("Saved"));
        let update = driver.incremental();
        let saved_id = alert_id_by_label(&update, "Saved");
        assert!(
            saved_id.is_some(),
            "fixture: the toast Alert node must reach the incremental update"
        );
        let saved_id = saved_id.unwrap();
        let saved_widget = driver.widget_id("Saved");
        harness
            .apply(update)
            .expect("BUG P0: incremental toast update must not crash the consumer");
        harness
            .apply(driver.incremental())
            .expect("steady-state republish must not crash");
        assert_eq!(
            driver.widget_id("Saved"),
            saved_widget,
            "ordinary arena identity survives the quiet frame"
        );
        assert_eq!(
            alert_id_by_label(&driver.snapshot(), "Saved"),
            Some(saved_id)
        );
        assert_eq!(
            harness.label_of(saved_id).as_deref(),
            Some("Saved"),
            "the toast must be a resident, correctly-labelled node in the consumer tree"
        );
        assert_tree_parity(&harness, driver.snapshot());
    });
}

#[test]
fn dismissing_a_toast_keeps_survivors_node_id_stable() {
    on_main(|| {
        let (queue, mut driver) = mounted();
        let mut harness = ConsumerHarness::seed(driver.activate());
        queue.push(Toast::info("Saved"));
        queue.push(Toast::warning("Disk full"));
        let two_up = driver.incremental();
        harness
            .apply(two_up.clone())
            .expect("two-toast update must not crash");
        let dismissed = alert_id_by_label(&two_up, "Saved").expect("dismissed node is real");
        let survivor_before =
            alert_id_by_label(&two_up, "Disk full").expect("survivor present with two up");
        let survivor_widget = driver.widget_id("Disk full");
        queue.dismiss(0);
        let after = driver.incremental();
        harness
            .apply(after.clone())
            .expect("post-dismiss update must not crash");
        let snapshot = driver.snapshot();
        let survivor_after =
            alert_id_by_label(&snapshot, "Disk full").expect("survivor present after dismiss");
        assert_eq!(survivor_before, survivor_after,
            "BUG P1: the surviving toast must keep its NodeId when an earlier toast is dismissed — a shifted id makes AccessKit re-announce it");
        assert_eq!(
            driver.widget_id("Disk full"),
            survivor_widget,
            "the keyed ordinary pill must be retained"
        );
        assert!(
            alert_id_by_label(&after, "Saved").is_none(),
            "the dismissed toast must not be re-emitted"
        );
        assert!(!harness.has_node(dismissed), "the dropped pill must be absent from the live consumer, not merely omitted from a delta");
        assert_tree_parity(&harness, snapshot);
    });
}

#[test]
fn overlay_container_carries_localized_name_through_consumer() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let (queue, mut driver) = mounted();
        let label = queue.accessibility().and_then(|node| node.name);
        assert_eq!(
            label.as_deref(),
            Some("Notifications"),
            "ToastQueue must name the overlay layer via its i18n catalog"
        );
        let snapshot = driver.activate();
        let container_id = snapshot
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == accesskit::Role::Group && node.label() == Some("Notifications")
            })
            .map(|(id, _)| *id)
            .expect("the ordinary queue container must be in the activation snapshot");
        let harness = ConsumerHarness::seed(snapshot);
        assert_eq!(harness.label_of(container_id).as_deref(), Some("Notifications"),
            "the overlay container must carry its localized name through the consumer so VoiceOver announces the layer by identity");
        assert_tree_parity(&harness, driver.snapshot());
    });
}
