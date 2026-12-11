//! `Announcement`: text that changes is republished under the same node, and
//! identical text is not forced to reannounce. Setting the message to the text
//! it already holds gives assistive technology nothing new: the node keeps its
//! identity and, when it is republished at all, it is equal to what was
//! published before.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, WidgetId};
use openapp_widgets::{announcement, Column};
use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

/// `Column[Announcement]`, laid out, painted and published once.
fn mounted(message: &Signal<String>) -> (Runtime, WidgetId, accesskit::NodeId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let message = message.clone();
    let column = runtime.scope_run(|| Column::new().child(announcement(message)));
    let (root, _handle) = runtime.insert_dyn_scoped(Box::new(column));
    runtime.set_root(root);
    let mut children = Vec::new();
    runtime
        .arena_mut()
        .get(root)
        .expect("the column is mounted")
        .children(&mut children);
    let region = children[0];
    runtime.layout(VIEWPORT);
    let mut painter = openapp_paint::test_support::MockPainter::default();
    runtime.paint(&mut painter);
    runtime
        .ax_state_for_test()
        .ax_dirty_set_mut()
        .insert(region);
    let _ = runtime.publish_ax();
    let node = runtime
        .ax_state_for_test()
        .ax_published_nodes()
        .get(&region)
        .copied()
        .expect("a zero-size live region stays in the published tree");
    (runtime, region, node)
}

/// What the next publication carries for `node`, after the pending writes ran.
fn republished(runtime: &mut Runtime, node: accesskit::NodeId) -> Option<accesskit::Node> {
    let _ = runtime.flush_signals();
    let update = runtime.publish_ax().into_accesskit();
    update
        .nodes
        .into_iter()
        .find(|(id, _)| *id == node)
        .map(|(_, node)| node)
}

#[test]
fn identical_text_is_not_forced_to_reannounce() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let message = Signal::new(String::new());
            let (mut runtime, region, node) = mounted(&message);

            message.set("Saved".to_owned());
            let first =
                republished(&mut runtime, node).expect("changed text republishes the live region");
            assert_eq!(first.label(), Some("Saved"));
            assert_eq!(first.live(), Some(accesskit::Live::Polite));

            // The same text again: nothing an assistive technology could hear
            // as a change. The framework adds no nonce and mints no new node.
            message.set("Saved".to_owned());
            if let Some(again) = republished(&mut runtime, node) {
                assert_eq!(
                    again, first,
                    "identical text republishes an identical node, if any"
                );
            }
            assert_eq!(
                runtime
                    .ax_state_for_test()
                    .ax_published_nodes()
                    .get(&region)
                    .copied(),
                Some(node),
                "the live region keeps its node identity"
            );

            // Different text is a change again, under the same node.
            message.set("Saved again".to_owned());
            let changed =
                republished(&mut runtime, node).expect("changed text republishes the live region");
            assert_eq!(changed.label(), Some("Saved again"));
            assert_ne!(changed, first);
        });
    });
}
