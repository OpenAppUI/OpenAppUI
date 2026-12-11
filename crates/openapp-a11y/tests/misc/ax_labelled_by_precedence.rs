//! Name precedence when a node carries a `labelled_by` relation (ARIA:
//! `aria-labelledby` > `aria-label` > content):
//!
//! * a name the widget derives from its own content yields to the label: the
//!   translated node publishes the relation and NO direct label, so the
//!   consumer names it from the label node (`labeled("Email", checkbox(
//!   "Subscribe"))` is announced "Email");
//! * a name the app declared (`accessibility_label`, the `aria-label`
//!   analogue) still wins: the direct label stays beside the relation;
//! * a text-bearing node (static text, paragraph, heading) keeps its own text
//!   beside the relation: its content is the information it presents
//!   (`form().row("Name", text(v))` still carries `v`).
use accesskit::NodeId;
use openapp_a11y::{AccessibilityNode, AxRole};

fn translated(name: &str) -> accesskit::Node {
    openapp_a11y::__private::ax_node_to_accesskit(
        &AccessibilityNode::new(AxRole::Checkbox).with_name(Some(name.to_owned())),
    )
}

#[test]
fn a_content_name_yields_to_the_labelled_by_relation() {
    let mut node = translated("Subscribe");
    openapp_a11y::__private::attach_labelled_by(&mut node, NodeId(7), false);
    assert_eq!(node.labelled_by(), [NodeId(7)], "the relation is published");
    assert_eq!(
        node.label(),
        None,
        "a content-derived name does not shadow the label node"
    );
}

#[test]
fn a_declared_name_still_wins_over_the_relation() {
    let mut node = translated("Newsletter opt-in");
    openapp_a11y::__private::attach_labelled_by(&mut node, NodeId(7), true);
    assert_eq!(node.labelled_by(), [NodeId(7)]);
    assert_eq!(node.label(), Some("Newsletter opt-in"));
}

#[test]
fn without_a_relation_the_content_name_is_the_label() {
    assert_eq!(translated("Subscribe").label(), Some("Subscribe"));
}

#[test]
fn a_text_bearing_node_keeps_its_content_beside_the_relation() {
    for role in [AxRole::Label, AxRole::Paragraph, AxRole::Heading] {
        let mut node = openapp_a11y::__private::ax_node_to_accesskit(
            &AccessibilityNode::new(role).with_name(Some("Ada Lovelace".to_owned())),
        );
        openapp_a11y::__private::attach_labelled_by(&mut node, NodeId(7), false);
        assert_eq!(
            node.labelled_by(),
            [NodeId(7)],
            "{role:?}: relation published"
        );
        assert_eq!(
            node.label(),
            Some("Ada Lovelace"),
            "{role:?}: the text content must stay in the tree"
        );
        assert!(
            !openapp_a11y::__private::content_name_yields_to_relation(role),
            "{role:?}: the headless reader applies the same rule"
        );
    }
    assert!(openapp_a11y::__private::content_name_yields_to_relation(
        AxRole::Checkbox
    ));
}
