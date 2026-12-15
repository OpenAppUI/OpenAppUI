//! Ordinary detached widget AX retains parentage and stable survivor identity.
//! The source is now the real arena/facade; no synthetic producer allocates ids.
//! These remain publisher-shape tests. The separate consumer tests apply updates.
#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_test_worker::on_main;
use openapp_widget::{
    AccessibilityNode, PaintCtx, Renderable, Runtime, Widget, WidgetApp, WidgetArena,
};
use std::collections::HashSet;

struct AxLeaf(&'static str);
impl Renderable for AxLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for AxLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Alert).with_name(Some(self.0.to_owned())))
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
}
struct Group {
    pending: Option<Box<dyn Widget>>,
    child: Option<WidgetId>,
}
impl Renderable for Group {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Group {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child = self.pending.take().map(|widget| arena.insert_dyn(widget).0);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child);
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Generic).with_name(Some("Notifications".to_owned())))
    }
}
struct Underlay;
impl Renderable for Underlay {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Underlay {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
fn fixture() -> (WidgetApp, Signal<Vec<u64>>) {
    let app = WidgetApp::new(|| WidgetApp::root(Underlay));
    let keys = app
        .runtime(WindowId::MAIN)
        .unwrap()
        .scope_run(|| Signal::new(vec![0_u64, 1]));
    let source = keys.clone();
    let app = {
        let detached_app = app;
        let receiving_window = detached_app.primary_window();
        detached_app.with_detached(
            receiving_window,
            openapp_widget::OverlayOrigin::Window,
            move || Group {
                pending: Some(Box::new(openapp_widget::for_each(
                    move || source.get(),
                    |key| *key,
                    |key| AxLeaf(if *key == 0 { "Saved" } else { "Disk full" }),
                ))),
                child: None,
            },
        )
    };
    (app, keys)
}
fn tick(runtime: &mut Runtime) {
    runtime.tick(
        &[],
        Size {
            width: 200.0,
            height: 120.0,
        },
        &mut openapp_paint::test_support::MockPainter::default(),
    );
}
fn republish(runtime: &mut Runtime) -> accesskit::TreeUpdate {
    // Deliberate publisher aperture: enqueue actual mounted publishers, exactly
    // as the old fixture deliberately pulled every item on each drain.
    let ids: Vec<_> = runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .filter_map(|(id, _)| {
            runtime
                .arena()
                .get(id)
                .and_then(|w| w.accessibility())
                .map(|_| id)
        })
        .collect();
    runtime.ax_state_for_test().ax_dirty_set_mut().extend(ids);
    runtime.publish_ax().into_accesskit()
}

#[test]
fn overlay_items_are_children_of_an_emitted_container() {
    on_main(|| {
        let (mut app, _) = fixture();
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        tick(runtime);
        let update = republish(runtime);
        // Every NodeId referenced as some emitted node's child.
        let mut referenced_children: HashSet<accesskit::NodeId> = HashSet::new();
        for (_, node) in &update.nodes {
            for c in node.children() {
                referenced_children.insert(*c);
            }
        }

        let overlay_ids: Vec<accesskit::NodeId> = update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == accesskit::Role::Alert)
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(overlay_ids.len(), 2, "two overlay alert nodes expected");

        // THE FIX: each overlay item is a child of an emitted node (the container).
        // Pre-fix this was an orphan — the inverse of the probe's pinned assertion.
        for id in &overlay_ids {
            assert!(
                referenced_children.contains(id),
                "overlay item {id:?} must be a child of an emitted node (the overlay \
                 container), not an orphan that panics accesskit_consumer"
            );
        }

        // The parent is a single (labeled-Group) container carrying BOTH items as
        // children — Role::Group so it survives the consumer's GenericContainer hoist.
        let containers: Vec<&accesskit::Node> = update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == accesskit::Role::Group)
            .map(|(_, n)| n)
            .collect();
        assert_eq!(
            containers.len(),
            1,
            "exactly one overlay container node expected"
        );
        let container_children: HashSet<accesskit::NodeId> =
            containers[0].children().iter().copied().collect();
        for id in &overlay_ids {
            assert!(
                container_children.contains(id),
                "overlay item {id:?} must be listed as a child of the overlay container"
            );
        }
        // Incremental publish still carries `tree: None` (the container's own
        // parent — the window root — is resident from the activation snapshot).
        assert!(update.tree.is_none(), "incremental publish emits tree:None");
    });
}

#[test]
fn surviving_overlay_item_keeps_its_node_id_when_a_sibling_is_dismissed() {
    on_main(|| {
        let (mut app, keys) = fixture();
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        tick(runtime);
        let first = republish(runtime);
        let survivor_id_before = alert_id_by_label(&first, "Disk full");
        assert_eq!(
            first
                .nodes
                .iter()
                .filter(|(_, node)| node.role() == accesskit::Role::Alert)
                .count(),
            2
        );
        keys.set(vec![1]);
        tick(runtime);
        tick(runtime); // deferred arena removal drains on the following frame
        let second = republish(runtime);
        assert_eq!(
            second
                .nodes
                .iter()
                .filter(|(_, node)| node.role() == accesskit::Role::Alert)
                .count(),
            1
        );
        let survivor_id_after = alert_id_by_label(&second, "Disk full");
        assert_eq!(
            survivor_id_before, survivor_id_after,
            "the surviving toast must keep its NodeId when a sibling is dismissed \
             (a shifted id makes AccessKit re-announce the survivor as a new live region)"
        );
    });
}

fn alert_id_by_label(update: &accesskit::TreeUpdate, label: &str) -> accesskit::NodeId {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::Alert && n.label() == Some(label))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("no Alert node labelled {label:?} in the update"))
}
