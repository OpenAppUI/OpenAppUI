use openapp_model::{MapTreeModel, TreeModel};
use openapp_signals::{derived, SignalRuntime};
#[test]
fn tree_order_and_parent_links_survive_reparenting() {
    let mut m = MapTreeModel::new(0u64, "root");
    m.insert_child(0, 1, "a").unwrap();
    m.insert_child(0, 2, "b").unwrap();
    assert_eq!((m.child(0, 0), m.child(0, 1)), (Some(1), Some(2)));
    m.insert_child(2, 1, "a").unwrap();
    assert_eq!(m.child_count(0), 1);
    assert_eq!(m.child(0, 0), Some(2));
    assert_eq!(m.parent(1), Some(2));
}
#[test]
fn unknown_nodes_and_out_of_range_slots_are_total() {
    let m = MapTreeModel::new(0u64, "root");
    assert_eq!(m.child_count(77), 0);
    assert_eq!(m.child(0, usize::MAX), None);
    assert_eq!(m.child(77, 0), None);
    assert_eq!(m.parent(77), None);
    assert_eq!(m.item(77), None);
}
#[test]
fn structural_reads_observe_committed_changes() {
    let mut m = MapTreeModel::new(0u64, "root");
    let read = m.clone();
    let observed = derived(move || (read.root(), read.child_count(0), read.child(0, 0)));
    assert_eq!(observed.get(), (0, 0, None));
    m.insert_child(0, 1, "child").unwrap();
    SignalRuntime::settle_derived();
    assert_eq!(observed.get(), (0, 1, Some(1)));
    m.remove_subtree(1).unwrap();
    SignalRuntime::settle_derived();
    assert_eq!(observed.get(), (0, 0, None));
}
#[test]
fn payload_change_preserves_navigation() {
    let mut m = MapTreeModel::new(0u64, "root");
    m.insert_child(0, 1, "old").unwrap();
    m.set_item(1, "new").unwrap();
    assert_eq!(m.item(1), Some("new"));
    assert_eq!(m.child(0, 0), Some(1));
    assert_eq!(m.parent(1), Some(0));
}

use openapp_model::TreeNavigation as _;
