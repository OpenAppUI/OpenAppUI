//! w4-07 — residency and teardown of ordinary detached Toast widgets through
//! the actual frame adapter and live AccessKit consumer. Historical test names
//! remain stable; a quiet ordinary tree need not re-emit unchanged nodes.
#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;
use common::{consumer_apply::ConsumerHarness, on_main};
use openapp_a11y::{AxLiveRegion, AxRole, AxState};
use openapp_geo::{Point, Rect, Size};
use openapp_widget::{
    AccessibilityNode, OverlayOrigin, PaintCtx, Renderable, Sizable, Widget, WidgetApp,
};
use openapp_widgets::{Toast, ToastQueue};
use std::collections::HashSet;
#[path = "../support/toast_fixture.rs"]
mod toast_fixture;
use toast_fixture::{assert_consumer_parity, AxDriver, ToastFixture};
const SIZE: Size = Size {
    width: 800.0,
    height: 600.0,
};
fn mounted() -> (ToastQueue, AxDriver) {
    let queue = ToastQueue::new();
    let fixture = ToastFixture::new(
        queue.clone(),
        Rect {
            origin: Point::ZERO,
            size: SIZE,
        },
        &openapp_style::Theme::light(),
    );
    (queue, AxDriver::new(fixture.app, SIZE))
}
fn alert(snapshot: &accesskit::TreeUpdate, label: &str) -> Option<accesskit::NodeId> {
    snapshot
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::Alert && node.label() == Some(label))
        .map(|(id, _)| *id)
}
fn container(snapshot: &accesskit::TreeUpdate) -> Option<accesskit::NodeId> {
    snapshot
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == accesskit::Role::Group && node.label() == Some("Notifications")
        })
        .map(|(id, _)| *id)
}
fn container_count(snapshot: &accesskit::TreeUpdate) -> usize {
    snapshot
        .nodes
        .iter()
        .filter(|(_, node)| {
            node.role() == accesskit::Role::Group && node.label() == Some("Notifications")
        })
        .count()
}
fn reaches(
    consumer: &ConsumerHarness,
    parent: accesskit::NodeId,
    child: accesskit::NodeId,
) -> bool {
    assert!(
        consumer.has_node(parent),
        "reachability starts from a resident parent"
    );
    let mut pending = consumer.child_ids_of(parent);
    let mut visited = HashSet::new();
    while let Some(id) = pending.pop() {
        if id == child {
            return true;
        }
        if visited.insert(id) {
            pending.extend(consumer.child_ids_of(id));
        }
    }
    false
}

#[test]
fn container_grafted_childless_is_resident_and_first_toast_parents() {
    on_main(|| {
        let (queue, mut driver) = mounted();
        let seed = driver.activate();
        let root = seed.tree.as_ref().expect("self-contained activation").root;
        let host = container(&seed).expect("ordinary empty queue container at activation");
        let mut consumer = ConsumerHarness::seed(seed);
        assert!(
            reaches(&consumer, root, host),
            "the installed notification root must be parented under the actual window"
        );
        assert!(
            consumer.has_node(host),
            "the empty queue container is resident from activation"
        );
        assert!(consumer.child_ids_of(host).is_empty());
        queue.push(Toast::info("Saved"));
        let update = driver.incremental();
        let item = alert(&update, "Saved").expect("first Alert in actual adapter output");
        consumer
            .apply(update)
            .expect("first-toast frame must not orphan-crash");
        assert!(
            reaches(&consumer, host, item),
            "the actual retained row path must parent the pill under its notification root"
        );
        assert!(consumer.has_node(host) && consumer.has_node(item));
        assert_eq!(consumer.label_of(item).as_deref(), Some("Saved"));
        assert_consumer_parity(&consumer, driver.snapshot());
    });
}

#[test]
fn toast_pushed_and_dismissed_same_frame_emits_childless_container_no_ghost() {
    on_main(|| {
        let (queue, mut driver) = mounted();
        let seed = driver.activate();
        let host = container(&seed).expect("empty ordinary container");
        let mut consumer = ConsumerHarness::seed(seed);
        queue.push(Toast::info("Transient"));
        queue.dismiss(0);
        let update = driver.incremental();
        assert!(
            alert(&update, "Transient").is_none(),
            "same-frame push+dismiss must not emit an Alert"
        );
        consumer
            .apply(update)
            .expect("net-empty frame must not crash");
        let snapshot = driver.snapshot();
        assert_eq!(
            container(&snapshot),
            Some(host),
            "container keeps its actual node identity"
        );
        assert!(
            alert(&snapshot, "Transient").is_none(),
            "no ghost in the full reference either"
        );
        assert!(
            consumer.child_ids_of(host).is_empty(),
            "no transient row or pill is retained"
        );
        assert!(
            consumer.has_node(host),
            "empty ordinary root stays resident"
        );
        assert_consumer_parity(&consumer, snapshot);
    });
}

#[test]
fn last_toast_dismissed_leaves_benign_container_and_readd_reparents() {
    on_main(|| {
        let (queue, mut driver) = mounted();
        let seed = driver.activate();
        let host = container(&seed).expect("ordinary queue container");
        let mut consumer = ConsumerHarness::seed(seed);
        queue.push(Toast::info("Only"));
        let up = driver.incremental();
        let only = alert(&up, "Only").expect("first pill is published");
        let old_widget = driver.widget_id("Only");
        consumer.apply(up).expect("toast-up must not crash");
        assert!(consumer.has_node(only));
        queue.dismiss(0);
        consumer
            .apply(driver.incremental())
            .expect("last-dismiss must not crash");
        assert_eq!(
            container(&driver.snapshot()),
            Some(host),
            "container remains stable"
        );
        assert!(
            consumer.child_ids_of(host).is_empty(),
            "no dangling row/pill after last dismiss"
        );
        assert!(
            !consumer.has_node(only),
            "dismissed pill leaves the live tree"
        );
        assert!(consumer.has_node(host), "empty root remains resident");
        assert_consumer_parity(&consumer, driver.snapshot());
        // The consumer must lose the pill on the FIRST removal frame above;
        // physical slots follow the runtime's existing next-tick drop contract.
        consumer
            .apply(driver.incremental())
            .expect("ordinary next tick drains the retired pill");
        assert!(
            driver
                .app
                .runtime(openapp_platform::WindowId::MAIN)
                .unwrap()
                .arena()
                .get(old_widget)
                .is_none(),
            "the old pill must be dropped from the real arena on the next ordinary tick"
        );
        assert!(
            !consumer.has_node(only),
            "physical retirement cannot republish the retired pill"
        );
        assert_consumer_parity(&consumer, driver.snapshot());
        queue.push(Toast::warning("Again"));
        let update = driver.incremental();
        let again = alert(&update, "Again").expect("re-added pill published");
        consumer.apply(update).expect("re-add must not crash");
        assert!(
            reaches(&consumer, host, again),
            "the new retained row reparents beneath the same root"
        );
        assert!(consumer.has_node(again));
        assert_ne!(
            again, only,
            "a new toast lifetime must not alias its retired NodeId"
        );
        assert_ne!(
            driver.widget_id("Again"),
            old_widget,
            "new lifetime receives a fresh arena identity"
        );
        assert_consumer_parity(&consumer, driver.snapshot());
    });
}

struct Banner;
impl Renderable for Banner {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Banner {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(AxRole::Paragraph)
                .with_name(Some("Connection restored".into()))
                .with_state(AxState::default().with_live_region(Some(AxLiveRegion::Polite))),
        )
    }
}
#[test]
fn banner_widget_node_and_overlay_toast_coexist() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let queue = ToastQueue::new();
        queue.push(Toast::info("Saved"));
        let presenter = queue.clone();
        let app = {
            let detached_app = WidgetApp::new(|| {
                WidgetApp::root(
                    openapp_widgets::column()
                        .width(SIZE.width)
                        .height(SIZE.height)
                        .child(Banner),
                )
            });
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, move || presenter)
        };
        let mut driver = AxDriver::new(app, SIZE);
        let seed = driver.activate();
        let host = container(&seed).expect("notification root");
        let banner = seed
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Connection restored"))
            .map(|(id, _)| *id)
            .expect("real banner node");
        let toast = alert(&seed, "Saved").expect("real toast node");
        let banner_widget = driver.widget_id("Connection restored");
        let mut consumer = ConsumerHarness::seed(seed);
        assert!(consumer.has_node(banner) && consumer.has_node(host));
        driver
            .app
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .ax_state_for_test()
            .ax_dirty_set_mut()
            .insert(banner_widget);
        consumer
            .apply(driver.incremental())
            .expect("dirty banner + toast must not crash");
        assert_ne!(
            banner, toast,
            "banner and pill must have distinct real node identities"
        );
        assert!(
            reaches(&consumer, host, toast),
            "toast remains beneath its own ordinary root"
        );
        assert_eq!(
            consumer.label_of(banner).as_deref(),
            Some("Connection restored")
        );
        assert_eq!(consumer.label_of(toast).as_deref(), Some("Saved"));
        assert_consumer_parity(&consumer, driver.snapshot());
    });
}

#[test]
fn overlay_survives_reactivation_without_duplicate_or_orphan() {
    on_main(|| {
        let (queue, mut driver) = mounted();
        let mut first = ConsumerHarness::seed(driver.activate());
        queue.push(Toast::info("Uploading"));
        let up = driver.incremental();
        let item = alert(&up, "Uploading").expect("toast up");
        let widget = driver.widget_id("Uploading");
        first.apply(up).expect("first toast must not crash");
        let reseed = driver.activate();
        assert_eq!(
            container_count(&reseed),
            1,
            "exactly one notification root on reactivation"
        );
        assert_eq!(
            alert(&reseed, "Uploading"),
            Some(item),
            "stable NodeId across actual adapter reactivation"
        );
        assert_eq!(
            driver.widget_id("Uploading"),
            widget,
            "same real pill remains mounted"
        );
        let host = container(&reseed).unwrap();
        let mut second = ConsumerHarness::seed(reseed);
        assert!(reaches(&second, host, item));
        assert!(second.has_node(host) && second.has_node(item));
        queue.dismiss(0);
        second
            .apply(driver.incremental())
            .expect("post-reactivation update must not crash");
        assert!(
            !second.has_node(item),
            "dismissed pill leaves reactivated consumer"
        );
        assert!(second.has_node(host));
        assert_consumer_parity(&second, driver.snapshot());
    });
}

#[test]
fn quiescent_frame_with_installed_producer_republishes_childless_container() {
    on_main(|| {
        let (_queue, mut driver) = mounted();
        let seed = driver.activate();
        let host = container(&seed).expect("empty queue root");
        let mut consumer = ConsumerHarness::seed(seed);
        for _ in 0..3 {
            let update = driver.incremental();
            assert!(
                update
                    .nodes
                    .iter()
                    .all(|(_, node)| node.role() != accesskit::Role::Alert),
                "quiet empty tree emits no ghost Alert"
            );
            consumer
                .apply(update)
                .expect("quiescent frame must remain consumer-safe");
            let snapshot = driver.snapshot();
            assert_eq!(
                container_count(&snapshot),
                1,
                "one resident notification root, never duplicate synthetic containers"
            );
            assert_eq!(
                container(&snapshot),
                Some(host),
                "actual root identity stays stable"
            );
            assert!(
                consumer.child_ids_of(host).is_empty(),
                "empty ordinary root has no dangling row"
            );
            assert_consumer_parity(&consumer, snapshot);
        }
        assert!(
            consumer.has_node(host),
            "root resident throughout; unchanged nodes need not be re-emitted"
        );
    });
}

#[test]
fn no_producer_installed_emits_no_overlay_layer() {
    on_main(|| {
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                openapp_widgets::spacer()
                    .width(SIZE.width)
                    .height(SIZE.height),
            )
        });
        let mut driver = AxDriver::new(app, SIZE);
        let seed = driver.activate();
        assert_eq!(
            container_count(&seed),
            0,
            "no detached presenter means no notification root"
        );
        let mut consumer = ConsumerHarness::seed(seed);
        let update = driver.incremental();
        assert!(
            update
                .nodes
                .iter()
                .all(|(_, node)| node.role() != accesskit::Role::Alert
                    && node.label() != Some("Notifications")),
            "producer-free frame must not create overlay nodes"
        );
        consumer
            .apply(update)
            .expect("presenter-free frame must not crash");
        assert_eq!(container_count(&driver.snapshot()), 0);
        assert_consumer_parity(&consumer, driver.snapshot());
    });
}
