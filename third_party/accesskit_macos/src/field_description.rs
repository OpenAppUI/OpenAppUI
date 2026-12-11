//! OPENAPP-PATCH-FIELD-DESCRIPTION (see `UPSTREAM.md`): resolve field help/error
//! relationships at read time, including incremental target-only updates. No
//! copied label or per-control description cache.
use accesskit_consumer::{Node, Tree};
pub(crate) fn field_description(node: &Node<'_>, tree: &Tree) -> Option<String> {
    let state = tree.state();
    let (_, tree_id) = state.locate_node(node.id())?;
    let mut parts = Vec::new();
    if let Some(description) = node.description().filter(|s| !s.is_empty()) {
        parts.push(description);
    }
    let ids = node
        .data()
        .described_by()
        .iter()
        .copied()
        .chain(node.data().error_message());
    for id in ids {
        if let Some(target) = state.node_by_tree_local_id(id, tree_id) {
            if let Some(text) = target
                .value()
                .or_else(|| target.label())
                .filter(|s| !s.is_empty())
            {
                if !parts.contains(&text) {
                    parts.push(text);
                }
            }
        }
    }
    (!parts.is_empty()).then(|| parts.join(". "))
}
#[cfg(test)]
mod tests {
    struct Ignore;
    impl accesskit_consumer::TreeChangeHandler for Ignore {
        fn node_added(&mut self, _: &accesskit_consumer::Node) {}
        fn node_updated(&mut self, _: &accesskit_consumer::Node, _: &accesskit_consumer::Node) {}
        fn focus_moved(
            &mut self,
            _: Option<&accesskit_consumer::Node>,
            _: Option<&accesskit_consumer::Node>,
        ) {
        }
        fn node_removed(&mut self, _: &accesskit_consumer::Node) {}
    }
    use super::*;
    use accesskit::{Node as Data, NodeId, Role, Tree as Metadata, TreeUpdate};
    #[test]
    fn help_and_errors_follow_target_only_updates() {
        let mut root = Data::new(Role::Window);
        root.set_children(vec![NodeId(1), NodeId(2), NodeId(3)]);
        let mut field = Data::new(Role::TextInput);
        field.set_described_by(vec![NodeId(2)]);
        field.set_error_message(NodeId(3));
        let mut help = Data::new(Role::Label);
        help.set_label("Whole units");
        let mut error = Data::new(Role::Label);
        error.set_label("Enter a number");
        let mut tree = Tree::new(
            TreeUpdate {
                tree_id: accesskit::TreeId::ROOT,
                nodes: vec![
                    (NodeId(0), root),
                    (NodeId(1), field),
                    (NodeId(2), help),
                    (NodeId(3), error),
                ],
                tree: Some(Metadata::new(NodeId(0))),
                focus: NodeId(1),
            },
            true,
        );
        let field_id = tree.state().focus_id().unwrap();
        assert_eq!(
            field_description(&tree.state().node_by_id(field_id).unwrap(), &tree).as_deref(),
            Some("Whole units. Enter a number")
        );
        let error = Data::new(Role::Label);
        tree.update_and_process_changes(
            TreeUpdate {
                tree_id: accesskit::TreeId::ROOT,
                nodes: vec![(NodeId(3), error)],
                tree: None,
                focus: NodeId(1),
            },
            &mut Ignore,
        );
        assert_eq!(
            field_description(&tree.state().node_by_id(field_id).unwrap(), &tree).as_deref(),
            Some("Whole units")
        );
    }
}
