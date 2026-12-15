// w6-13a: the tree contract's publisher is a `Notifier<TreeChange>`; these
// fixtures publish through `notify`.
use openapp_model::{ModelPublisher, Notifier, TreeChange, TreeChildren, TreeNavigation};
use openapp_signals::{derived, SignalRuntime};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
#[derive(Clone)]
struct Lazy {
    notifier: Notifier<TreeChange>,
    slots: Rc<RefCell<Vec<Option<u64>>>>,
    queries: Rc<Cell<usize>>,
}
impl Lazy {
    fn new() -> Self {
        Self {
            notifier: Notifier::new(),
            slots: Rc::new(RefCell::new(vec![None, Some(7), None, Some(9)])),
            queries: Rc::new(Cell::new(0)),
        }
    }
}
impl ModelPublisher for Lazy {
    type Change = TreeChange;
    fn notifier(&self) -> Notifier<TreeChange> {
        self.notifier.clone()
    }
}
impl TreeNavigation for Lazy {
    type NodeId = u64;
    fn root_untracked(&self) -> u64 {
        0
    }
    fn child_slots_untracked(&self, node: u64) -> TreeChildren<u64> {
        assert_eq!(node, 0, "navigation must not walk collapsed descendants");
        self.queries.set(self.queries.get() + 1);
        TreeChildren::sparse(self.slots.borrow().clone())
    }
}
#[test]
fn dense_snapshot_preserves_order_and_bounds() {
    let s = TreeChildren::dense(vec![9, 2, 7]);
    assert_eq!(s.len(), 3);
    assert_eq!(s.get(1), Some(2));
    assert_eq!(s.get(usize::MAX), None);
    assert_eq!(s.into_materialized(), vec![9, 2, 7]);
}
#[test]
fn sparse_snapshot_preserves_slot_indices() {
    let s = TreeChildren::sparse(vec![None, Some(7), None, Some(9)]);
    assert_eq!(s.len(), 4);
    assert_eq!(s.get(0), None);
    assert_eq!(s.get(3), Some(9));
    assert_eq!(s.into_materialized(), vec![7, 9]);
}
#[test]
fn empty_dense_and_sparse_snapshots_are_total() {
    for s in [
        TreeChildren::<u64>::dense(vec![]),
        TreeChildren::sparse(vec![]),
    ] {
        assert!(s.is_empty());
        assert_eq!(s.get(0), None);
        assert!(s.into_materialized().is_empty());
    }
}
#[test]
fn root_does_not_load_children() {
    let m = Lazy::new();
    assert_eq!(m.root(), 0);
    assert_eq!(m.queries.get(), 0);
}
#[test]
fn bulk_navigation_requests_one_snapshot_only() {
    let m = Lazy::new();
    assert_eq!(m.children(0), vec![7, 9]);
    assert_eq!(m.queries.get(), 1);
}
#[test]
fn indexed_defaults_keep_sparse_slots() {
    let m = Lazy::new();
    assert_eq!(m.child_count(0), 4);
    assert_eq!(m.child(0, 0), None);
    assert_eq!(m.child(0, 3), Some(9));
}
#[test]
fn structural_publication_updates_shared_navigation() {
    let m = Lazy::new();
    let read = m.clone();
    let observed = derived(move || read.child_slots(0));
    assert_eq!(observed.get().get(1), Some(7));
    m.slots.borrow_mut()[0] = Some(5);
    m.notifier.notify(&TreeChange::Reset);
    SignalRuntime::settle_derived();
    assert_eq!(observed.get().get(0), Some(5));
}
// `content_only_publication_does_not_requery_children` moved in-source
// (`tree_navigation.rs` tests, w6-13a): every `TreeChange` publishes both
// categories, so a content-only publication on a tree is reachable only through
// the crate-private `ModelReactivity::publish_content`.
#[test]
fn untracked_navigation_does_not_subscribe() {
    let m = Lazy::new();
    let read = m.clone();
    let observed = derived(move || read.children_untracked(0));
    assert_eq!(observed.get(), vec![7, 9]);
    m.slots.borrow_mut().clear();
    m.notifier.notify(&TreeChange::Reset);
    SignalRuntime::settle_derived();
    assert_eq!(observed.get(), vec![7, 9]);
}
struct Indexed(Notifier<TreeChange>);
impl ModelPublisher for Indexed {
    type Change = TreeChange;
    fn notifier(&self) -> Notifier<TreeChange> {
        self.0.clone()
    }
}
impl TreeNavigation for Indexed {
    type NodeId = u64;
    fn root_untracked(&self) -> u64 {
        0
    }
    fn child_slots_untracked(&self, _: u64) -> TreeChildren<u64> {
        panic!("indexed reads must not allocate a bulk snapshot")
    }
    fn child_count_untracked(&self, _: u64) -> usize {
        4
    }
    fn child_untracked(&self, _: u64, index: usize) -> Option<u64> {
        (index < 4).then(|| index as u64 + 1)
    }
}
#[test]
fn indexed_fast_path_does_not_materialize_bulk_children() {
    let m = Indexed(Default::default());
    assert_eq!(m.child_count(0), 4);
    assert_eq!(m.child(0, 2), Some(3));
    assert_eq!(m.child(0, usize::MAX), None);
}
