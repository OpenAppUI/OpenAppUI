//! plat-02: public one-based ordinals must encode AccessKit's zero-based fields.
#![forbid(unsafe_code)]
use crate::common::neutral_node;
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::AxRole;

#[test]
fn public_ordinals_encode_literal_zero_based_accesskit_indices() {
    for (public, encoded) in [(1, 0), (2, 1), (3, 2)] {
        let mut node = neutral_node(AxRole::TreeItem);
        node.state.position_in_set = Some(public);
        node.state.size_of_set = Some(3);
        node.state.level = Some(public);
        let encoded_node = ax_node_to_accesskit(&node);
        assert_eq!(encoded_node.position_in_set(), Some(encoded));
        assert_eq!(encoded_node.level(), Some(encoded));
        assert_eq!(encoded_node.size_of_set(), Some(3));
        assert_eq!(node.state.position_in_set, Some(public));
        assert_eq!(node.state.level, Some(public));
    }
}

#[test]
fn invalid_zero_ordinals_do_not_publish_phantom_first_item_or_level() {
    let mut node = neutral_node(AxRole::TreeItem);
    node.state.position_in_set = Some(0);
    node.state.level = Some(0);
    let encoded = ax_node_to_accesskit(&node);
    assert_eq!(encoded.position_in_set(), None);
    assert_eq!(encoded.level(), None);
}

#[test]
fn maximum_ordinal_encoding_preserves_cardinality_without_overflow() {
    let mut node = neutral_node(AxRole::TreeItem);
    node.state.position_in_set = Some(usize::MAX);
    node.state.size_of_set = Some(usize::MAX);
    node.state.level = Some(usize::MAX);
    let encoded = ax_node_to_accesskit(&node);
    assert_eq!(encoded.position_in_set(), Some(usize::MAX - 1));
    assert_eq!(encoded.level(), Some(usize::MAX - 1));
    assert_eq!(encoded.size_of_set(), Some(usize::MAX));
}

#[test]
fn heading_h1_encodes_raw_level_zero() {
    let mut node = neutral_node(AxRole::Heading);
    node.state.level = Some(1);
    let encoded = ax_node_to_accesskit(&node);
    assert_eq!(encoded.role(), accesskit::Role::Heading);
    assert_eq!(encoded.level(), Some(0));
}
