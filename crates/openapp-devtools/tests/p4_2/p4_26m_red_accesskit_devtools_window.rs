//! Accessibility is verified on the actual secondary runtime. Inspector trace
//! suppression is intentional, so an empty trace subscriber is not an AX oracle.
use super::p4_26j_invariant_devtools_internal_tagging::{paint, two_windows};
use openapp_widget::AxRole;

#[test]
fn devtools_window_has_at_least_one_accesskit_node() {
    crate::common::on_main(|| {
        let (mut app, inspector) = two_windows();
        assert!(paint(&mut app, inspector) > 0);
        let tree = app
            .runtime(inspector)
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Developer tools workspaces")),
            "actual inspector tree must contain the workspace navigation"
        );
    });
}

#[test]
fn devtools_window_root_has_accesskit_role_window() {
    crate::common::on_main(|| {
        let (mut app, inspector) = two_windows();
        paint(&mut app, inspector);
        let tree = app
            .runtime(inspector)
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let root = tree.tree.as_ref().expect("complete AX tree").root;
        let node = &tree.nodes.iter().find(|(id, _)| *id == root).unwrap().1;
        assert_eq!(node.role(), accesskit::Role::Window);
        assert!(
            !node.children().is_empty(),
            "window must parent real content"
        );
    });
}

#[test]
fn devtools_workspace_rail_has_named_actionable_accesskit_controls() {
    crate::common::on_main(|| {
        let (mut app, inspector) = two_windows();
        paint(&mut app, inspector);
        let tree = app
            .runtime(inspector)
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        for label in ["Performance", "Signals", "Input", "Environment", "A11y"] {
            let node = &tree
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some(label))
                .unwrap_or_else(|| panic!("missing workspace {label}"))
                .1;
            assert_eq!(node.role(), accesskit::Role::Button);
            assert!(node.supports_action(accesskit::Action::Click));
            let bounds = node.bounds().expect("workspace needs an actionable frame");
            assert!(bounds.width() > 0.0 && bounds.height() > 0.0);
        }
        // Resolve the actual published item and enqueue the platform protocol.
        let runtime = app
            .runtime_mut(inspector)
            .expect("actual inspector runtime");
        let roots = runtime.find(openapp_platform::query::Query::type_name("DevToolsRoot"));
        assert_eq!(roots.len(), 1, "one shown workspace owner in the inspector");
        let root = roots[0];
        let target = runtime
            .ax_state_for_test()
            .ax_item_nodes()
            .get(&(root, 2))
            .copied()
            .expect("workspace 2 has an actual published item");
        openapp_widgets_testkit::queue_ax_request(
            runtime,
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: target,
                data: None,
            },
        );
        paint(&mut app, inspector);
        {
            let arena = app.runtime(inspector).unwrap().arena();
            let items = arena.get(root).unwrap().accessibility_items().unwrap();
            assert_eq!(
                items
                    .items
                    .iter()
                    .filter(|item| item.node.state.selected)
                    .count(),
                1
            );
            assert!(items.items[2].node.state.selected);
            assert_eq!(
                arena.get(root).unwrap().accessibility().unwrap().role,
                AxRole::Navigation
            );
        }
        openapp_widgets_testkit::queue_ax_request(
            app.runtime_mut(inspector).unwrap(),
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: accesskit::NodeId(u64::MAX),
                data: None,
            },
        );
        paint(&mut app, inspector);
        assert!(
            app.runtime(inspector)
                .unwrap()
                .arena()
                .get(root)
                .unwrap()
                .accessibility_items()
                .unwrap()
                .items[2]
                .node
                .state
                .selected
        );
    });
}
