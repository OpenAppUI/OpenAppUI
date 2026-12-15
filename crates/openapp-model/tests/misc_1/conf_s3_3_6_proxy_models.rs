//! §3.6 CONFORMANCE — Sorting/filtering proxy models (MODEL_VIEW.md §8, lines
//! 314–338; checklist section K) + the proxy reference impls (section O).
//!
//! Every item is CONFORMANT per the STAGE-1 audit, so each test GREEN-asserts
//! the doc contract. Proxies are exercised through their public constructors +
//! the `ListModel` surface they implement, over a real `VecModel` inner.

use openapp_model::ModelChannels;
use openapp_model::{
    ChainedListModel, FilteredListModel, ListChange, ListModel, MappedListModel, SortedListModel,
    VecModel,
};
use std::cell::RefCell;
use std::rc::Rc;

/// A thin shared handle over a `VecModel<i32>`: `Rc<VecModel<i32>>` with a
/// `ListModel` impl that delegates to the inner model. Cloning yields another
/// handle to the SAME `VecModel` (same data, same listener registry), so a
/// mutation through one handle is observed by a listener registered through
/// another — the seam used to fire a real inner change after a proxy subscribes
/// (a legitimate custom `ListModel` backing, MODEL_VIEW.md §1:36).
#[derive(Clone)]
struct SharedVec(Rc<VecModel<i32>>);

impl SharedVec {
    fn from(items: Vec<i32>) -> Self {
        SharedVec(Rc::new(VecModel::from(items)))
    }
    fn push(&self, value: i32) {
        self.0.push(value);
    }
}

impl ListModel for SharedVec {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedVec {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

// ── K / O. Proxy models are view-layer ListModels (not model methods) ───────

/// DOC: `SortedListModel<M>` exists — a comparator-based sort over an inner
/// model, itself a `ListModel` (MODEL_VIEW.md §8:319–324, K/O). Conformant — it
/// presents the inner rows in sorted order through the `ListModel` surface.
#[test]
fn conf_k_sorted_list_model_presents_sorted_view() {
    let inner = VecModel::from(vec![3, 1, 2]);
    let sorted = SortedListModel::new(inner, |a: &i32, b: &i32| a.cmp(b));
    assert_eq!(sorted.len(), 3, "sort is a permutation, not a filter");
    let view: Vec<i32> = (0..sorted.len()).filter_map(|i| sorted.item(i)).collect();
    assert_eq!(
        view,
        vec![1, 2, 3],
        "the proxy presents inner rows in sorted order"
    );
}

/// DOC: `FilteredListModel<M>` exists — a predicate filter over an inner model,
/// itself a `ListModel` (MODEL_VIEW.md §8 + O). Conformant — only rows matching
/// the predicate are visible.
#[test]
fn conf_k_filtered_list_model_presents_filtered_view() {
    let inner = VecModel::from(vec![1, 2, 3, 4, 5, 6]);
    let filtered = FilteredListModel::new(inner, |n: &i32| n % 2 == 0);
    assert_eq!(filtered.len(), 3, "only even rows are kept");
    let view: Vec<i32> = (0..filtered.len())
        .filter_map(|i| filtered.item(i))
        .collect();
    assert_eq!(view, vec![2, 4, 6]);
}

/// DOC: `MappedListModel<M, U>` exists — an `Fn(&M::Item) -> U` projection,
/// itself a `ListModel<Item = U>` (MODEL_VIEW.md §12 / O). Conformant —
/// positions are 1:1, items are projected.
#[test]
fn conf_k_mapped_list_model_projects_items() {
    let inner = VecModel::from(vec![1, 2, 3]);
    let mapped: MappedListModel<_, String, _> =
        MappedListModel::new(inner, |n: &i32| format!("#{n}"));
    assert_eq!(mapped.len(), 3, "mapping is positional 1:1");
    let view: Vec<String> = (0..mapped.len()).filter_map(|i| mapped.item(i)).collect();
    assert_eq!(view, vec!["#1", "#2", "#3"]);
}

/// DOC: `ChainedListModel<M1, M2>` exists — the concatenation of two list
/// models (MODEL_VIEW.md §12 / O). Conformant — the view is `m1` rows followed
/// by `m2` rows, and len() is the sum.
#[test]
fn conf_k_chained_list_model_concatenates() {
    let m1 = Rc::new(VecModel::from(vec![1, 2]));
    let m2 = Rc::new(VecModel::from(vec![10, 20, 30]));
    let chained = ChainedListModel::new(m1, m2);
    assert_eq!(chained.len(), 5, "len() is m1.len() + m2.len()");
    let view: Vec<i32> = (0..chained.len()).filter_map(|i| chained.item(i)).collect();
    assert_eq!(view, vec![1, 2, 10, 20, 30], "m1 rows then m2 rows");
}

/// DOC: Composability — proxies compose left-to-right: `filtered(sorted(model))`
/// reads as a pipeline (MODEL_VIEW.md §8:327–331). Conformant — a sorted-then-
/// filtered stack is itself a `ListModel` presenting the composed view.
#[test]
fn conf_k_proxies_compose_filtered_over_sorted() {
    let inner = VecModel::from(vec![5, 3, 8, 1, 6, 2]);
    let sorted = SortedListModel::new(inner, |a: &i32, b: &i32| a.cmp(b));
    // filtered(sorted(model)) — even numbers, in sorted order.
    let stacked = FilteredListModel::new(sorted, |n: &i32| n % 2 == 0);
    let view: Vec<i32> = (0..stacked.len()).filter_map(|i| stacked.item(i)).collect();
    assert_eq!(
        view,
        vec![2, 6, 8],
        "the composed pipeline is sorted-then-filtered"
    );
}

/// DOC: Incremental, not full rebuild — a proxy maintains an indirection and
/// incrementally updates on inner changes; an inner Insert is a binary-search
/// insert into the sort indirection (MODEL_VIEW.md §8:333–338). Conformant —
/// after subscribing to the sorted proxy, an inner push that belongs in the
/// middle of the order surfaces an outer `Inserted` at the correct SORTED
/// position (not a `Reset`/full rebuild), and the rendered order stays sorted.
#[test]
fn conf_k_sorted_incremental_inner_insert_translates_to_outer_inserted() {
    let inner = SharedVec::from(vec![10, 20, 40]);
    let driver = inner.clone(); // a second handle to the SAME inner model
    let sorted = SortedListModel::new(inner, |a: &i32, b: &i32| a.cmp(b));

    let outer: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = outer.clone();
    let _sub = sorted.subscribe(move |c: &ListChange| sink.borrow_mut().push(c.clone()));

    // Push 30 into the inner model; in sorted view it lands at index 2
    // (between 20 and 40). An incremental proxy emits a single Inserted at the
    // sorted position — NOT a Reset.
    driver.push(30);

    let recorded = outer.borrow();
    assert_eq!(
        recorded.len(),
        1,
        "one incremental outer change, not a full rebuild"
    );
    assert_eq!(
        recorded[0],
        ListChange::Inserted { start: 2, len: 1 },
        "the inner insert is translated to an Inserted at the SORTED position"
    );
    drop(recorded);

    let view: Vec<i32> = (0..sorted.len()).filter_map(|i| sorted.item(i)).collect();
    assert_eq!(
        view,
        vec![10, 20, 30, 40],
        "the rendered order stays sorted"
    );
}

/// DOC: a proxy is itself a `ListModel` (the whole point of the proxy pattern —
/// MODEL_VIEW.md §8:312). Conformant — a generic function bounded on
/// `ListModel` accepts each proxy, proving the trait surface holds.
#[test]
fn conf_k_each_proxy_is_a_list_model() {
    fn count_rows<M: ListModel>(m: &M) -> usize {
        m.len()
    }
    let sorted = SortedListModel::new(VecModel::from(vec![2, 1]), |a: &i32, b: &i32| a.cmp(b));
    let filtered = FilteredListModel::new(VecModel::from(vec![1, 2, 3]), |n: &i32| *n > 1);
    let mapped: MappedListModel<_, i64, _> =
        MappedListModel::new(VecModel::from(vec![1, 2]), |n: &i32| *n as i64);
    let chained = ChainedListModel::new(
        Rc::new(VecModel::from(vec![1])),
        Rc::new(VecModel::from(vec![2, 3])),
    );
    assert_eq!(count_rows(&sorted), 2);
    assert_eq!(count_rows(&filtered), 2);
    assert_eq!(count_rows(&mapped), 2);
    assert_eq!(count_rows(&chained), 3);
}
