use openapp_model::{FilteredListModel, ListModel, ModelChannels, SortedListModel, VecModel};
use std::{cell::Cell, rc::Rc};

fn rows(model: &impl ListModel<Item = i32>) -> Vec<i32> {
    (0..model.len()).map(|i| model.item(i).unwrap()).collect()
}

#[test]
fn nested_mutations_preserve_proxy_coordinates_in_both_listener_orders() {
    for initial in [vec![1], vec![1, 2, 5]] {
        for before in [true, false] {
            for operation in 0..4 {
                let source = Rc::new(VecModel::from(initial.clone()));
                let register = || {
                    let source = source.clone();
                    let once = Cell::new(false);
                    source.clone().subscribe(move |_| {
                        if once.replace(true) {
                            return;
                        }
                        match operation {
                            0 => source.insert(0, 3),
                            1 => {
                                source.remove(0);
                            }
                            2 => source.update(0, 8),
                            _ => {
                                source.insert(0, 3);
                                source.remove(2);
                                source.update(0, 8);
                            }
                        }
                    })
                };
                let early = before.then(register);
                let sorted = SortedListModel::new(source.clone(), i32::cmp);
                let filtered = FilteredListModel::new(source.clone(), |v: &i32| v % 2 == 0);
                let chained = SortedListModel::new(
                    FilteredListModel::new(source.clone(), |v: &i32| v % 2 == 0),
                    i32::cmp,
                );
                let late = (!before).then(register);
                source.push(4);
                let values = rows(&*source);
                let mut expected_sorted = values.clone();
                expected_sorted.sort();
                let expected_filtered: Vec<_> = values.into_iter().filter(|v| v % 2 == 0).collect();
                assert_eq!(
                    rows(&sorted),
                    expected_sorted,
                    "before={before}, operation={operation}"
                );
                assert_eq!(
                    rows(&filtered),
                    expected_filtered,
                    "before={before}, operation={operation}"
                );
                let mut expected_chained = expected_filtered;
                expected_chained.sort();
                assert_eq!(rows(&chained), expected_chained);
                drop((early, late));
            }
        }
    }
}

#[test]
fn deferred_publication_detects_nested_live_source_changes() {
    use openapp_model::CoalescingListModel;
    for before in [true, false] {
        let source = Rc::new(VecModel::from(vec![1]));
        let coalescer = Rc::new(CoalescingListModel::new(source.clone()));
        let register = || {
            let source = source.clone();
            let once = Cell::new(false);
            coalescer.subscribe(move |_| {
                if !once.replace(true) {
                    source.insert(0, 3);
                }
            })
        };
        let early = before.then(register);
        let sorted = SortedListModel::new(coalescer.clone(), i32::cmp);
        let filtered = FilteredListModel::new(coalescer.clone(), |v: &i32| v % 2 == 0);
        let late = (!before).then(register);
        source.push(4);
        coalescer.flush();
        coalescer.flush();
        assert_eq!(rows(&sorted), vec![1, 3, 4]);
        assert_eq!(rows(&filtered), vec![4]);
        drop((early, late));
    }
}

#[test]
fn nested_coalescers_follow_the_live_data_revision_transitively() {
    use openapp_model::CoalescingListModel;
    let source = Rc::new(VecModel::from(vec![1]));
    let inner = Rc::new(CoalescingListModel::new(source.clone()));
    let outer = Rc::new(CoalescingListModel::new(inner.clone()));
    let mutate = source.clone();
    let once = Cell::new(false);
    let _mutation = outer.subscribe(move |_| {
        if !once.replace(true) {
            mutate.insert(0, 3);
        }
    });
    let sorted = SortedListModel::new(outer.clone(), i32::cmp);
    source.push(4);
    inner.flush();
    outer.flush();
    inner.flush();
    outer.flush();
    assert_eq!(rows(&sorted), vec![1, 3, 4]);
}

#[test]
fn recursive_flush_takes_pending_changes_before_notifying() {
    use openapp_model::{CoalescingListModel, ListChange};
    use std::cell::RefCell;
    let source = Rc::new(VecModel::default());
    let coalescer = Rc::new(CoalescingListModel::new(source.clone()));
    let weak = Rc::downgrade(&coalescer);
    let mutate = source.clone();
    let once = Cell::new(false);
    let _mutation = coalescer.subscribe(move |_| {
        if !once.replace(true) {
            mutate.push(2);
            weak.upgrade().unwrap().flush();
        }
    });
    let changes = Rc::new(RefCell::new(Vec::new()));
    let captured = changes.clone();
    let _observer = coalescer.subscribe(move |change| captured.borrow_mut().push(change.clone()));
    source.push(1);
    coalescer.flush();
    assert_eq!(
        *changes.borrow(),
        vec![ListChange::Reset, ListChange::Reset]
    );
    assert_eq!(rows(&coalescer), vec![1, 2]);
    coalescer.flush();
    assert_eq!(changes.borrow().len(), 2);
}

#[test]
fn late_subscribers_through_transparent_proxies_use_live_revisions() {
    use openapp_model::{ChainedListModel, CoalescingListModel, MappedListModel};
    let source = Rc::new(VecModel::from(vec![1]));
    let deferred = Rc::new(CoalescingListModel::new(source.clone()));
    let mapped = Rc::new(MappedListModel::new(deferred.clone(), |v: &i32| *v));
    let chained = Rc::new(ChainedListModel::new(
        mapped.clone(),
        Rc::new(VecModel::from(vec![9])),
    ));
    source.push(2);
    let filtered = FilteredListModel::new(mapped, |_: &i32| true);
    let combined = FilteredListModel::new(chained, |_: &i32| true);
    deferred.flush();
    assert_eq!(rows(&filtered), vec![1, 2]);
    assert_eq!(rows(&combined), vec![1, 2, 9]);
}

#[test]
fn proxy_attached_during_sorted_batch_removal_keeps_every_surviving_row() {
    use std::cell::RefCell;

    // The first batch removes adjacent sorted positions; the second removes
    // scattered positions. Both must publish a single committed state.
    for (initial, expected_source, expected_sorted) in [
        (vec![4, 3, 1, 2], vec![4, 3], vec![3, 4]),
        (vec![3, 1, 4, 2], vec![3, 1], vec![1, 3]),
    ] {
        let source = Rc::new(VecModel::from(initial));
        let sorted = Rc::new(SortedListModel::new(source.clone(), i32::cmp));
        let attached = Rc::new(RefCell::new(None));
        let weak_attached = Rc::downgrade(&attached);
        let weak_sorted = Rc::downgrade(&sorted);
        let subscription = sorted.subscribe(move |_| {
            let attached = weak_attached.upgrade().expect("test retains the view slot");
            if attached.borrow().is_none() {
                // Model-change handlers may mount a dependent view. Its initial
                // snapshot and subsequent deltas must describe the same state.
                let sorted = weak_sorted
                    .upgrade()
                    .expect("test retains the sorted model");
                *attached.borrow_mut() = Some(FilteredListModel::new(sorted, |_: &i32| true));
            }
        });

        source.truncate(2);

        assert_eq!(rows(&source), expected_source);
        assert_eq!(rows(&sorted), expected_sorted);
        let attached = attached.borrow();
        let filtered = attached
            .as_ref()
            .expect("removal must notify the subscriber");
        assert_eq!(
            rows(filtered),
            expected_sorted,
            "later removal notifications must not remove a row from the new view's final-state snapshot"
        );
        drop(subscription);
    }
}
