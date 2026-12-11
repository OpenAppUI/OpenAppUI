//! Dirty real widget subsets × keyed detached children through the production
//! frame adapter and a live consumer. No synthetic IDs or overlay allocator.
#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;
use common::consumer_apply::ConsumerHarness;
use openapp_a11y::AxRole;
use openapp_geo::{Size, WidgetId};
use openapp_signals::Signal;
use openapp_widget::{
    AccessibilityNode, OverlayOrigin, PaintCtx, Renderable, Sizable, Widget, WidgetApp,
};
use proptest::prelude::*;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};
#[path = "../support/toast_fixture.rs"]
mod toast_fixture;
use toast_fixture::{assert_consumer_parity, AxDriver};
const SIZE: Size = Size {
    width: 640.0,
    height: 480.0,
};

struct AxLeaf {
    name: String,
    role: AxRole,
    id: openapp_widget::IdPublication,
}
impl Renderable for AxLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for AxLeaf {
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

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.id);
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(self.role).with_name(Some(self.name.clone())))
    }
}
fn alert_id(snapshot: &accesskit::TreeUpdate, key: u64) -> accesskit::NodeId {
    let label = format!("toast {key}");
    snapshot
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == accesskit::Role::Alert && node.label() == Some(label.as_str())
        })
        .map(|(id, _)| *id)
        .expect("actual keyed alert is present")
}
proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]
    #[test]
    fn dirty_x_overlay_sweep_never_orphans_the_consumer(
        steps in prop::collection::vec((0u8..16, prop::collection::vec(0u64..3, 0..=3)), 1..14)
    ) {
        common::on_main(move || {
            let child_ids: Vec<_> = (0..4).map(|_| openapp_widget::IdPublication::new()).collect();
            let capture = child_ids.clone();
            let app = WidgetApp::new_once(move || {
                let mut body = openapp_widgets::column().width(SIZE.width).height(SIZE.height);
                for (index, id) in capture.into_iter().enumerate() {
                    body = body.child(AxLeaf { name: format!("child {}", index + 2), role: AxRole::Button, id });
                }
                WidgetApp::root(body)
            });
            let handle = Rc::new(RefCell::new(None));
            let output = handle.clone();
            let app = {
                let detached_app = app;
                let receiving_window = detached_app.primary_window();
                detached_app.with_detached(receiving_window, OverlayOrigin::Window, move || {
                let active = Signal::new(Vec::<u64>::new());
                *output.borrow_mut() = Some(active.clone());
                openapp_widget::for_each(move || active.get(), |key: &u64| *key,
                    |key: &u64| AxLeaf { name: format!("toast {key}"), role: AxRole::Alert, id: openapp_widget::IdPublication::new() })
            })
            };
            let active = handle.borrow_mut().take().expect("receiving-scope collection signal");
            let mut driver = AxDriver::new(app, SIZE);
            let mut consumer = ConsumerHarness::seed(driver.activate());
            let actual_children: Vec<_> = child_ids.iter().map(|id| id.read_only().peek().expect("actual mounted child")).collect();
            assert_eq!(actual_children.iter().copied().collect::<HashSet<_>>().len(), 4);
            let mut previous: HashMap<u64, (WidgetId, accesskit::NodeId)> = HashMap::new();
            for (dirty_mask, mut keys) in steps {
                keys.sort_unstable(); keys.dedup();
                active.set(keys.clone());
                for (bit, id) in actual_children.iter().enumerate() {
                    if dirty_mask & (1 << bit) != 0 {
                        driver.app.runtime(openapp_platform::WindowId::MAIN).unwrap().ax_state_for_test().ax_dirty_set_mut().insert(*id);
                    }
                }
                consumer.apply(driver.incremental()).expect("no dirty×overlay combination may orphan-crash the consumer");
                let snapshot = driver.snapshot();
                let current: HashMap<_, _> = keys.iter().map(|key| (*key,
                    (driver.widget_id(&format!("toast {key}")), alert_id(&snapshot, *key)))).collect();
                assert_eq!(snapshot.nodes.iter().filter(|(_, node)| node.role() == accesskit::Role::Alert).count(), keys.len());
                for (key, old) in &previous {
                    if let Some(now) = current.get(key) {
                        assert_eq!(now, old, "retained ForEach key must keep arena AND AX identity");
                    } else {
                        assert!(!consumer.has_node(old.1), "removed keyed child must be absent from the consumer");
                    }
                }
                assert_consumer_parity(&consumer, snapshot);
                if previous.keys().any(|key| !current.contains_key(key)) {
                    // All first-removal-frame consumer assertions above stay
                    // immediate. Only physical slot retirement is N+1.
                    consumer.apply(driver.incremental()).expect("ordinary next tick drains removed keyed children");
                    for (key, old) in &previous {
                        if !current.contains_key(key) {
                            assert!(driver.app.runtime(openapp_platform::WindowId::MAIN).unwrap().arena().get(old.0).is_none(),
                                "removed keyed child must leave the real arena on the next ordinary tick");
                            assert!(!consumer.has_node(old.1), "physical retirement cannot reintroduce a removed child");
                        }
                    }
                    assert_consumer_parity(&consumer, driver.snapshot());
                }
                previous = current;
            }
        });
    }
}
