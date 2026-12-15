//! WITNESS — a REAL `VecModel::move_item` `Moved` flows correctly through every
//! proxy. Now that `VecModel` emits `Moved` (the reorder mutator), the proxies'
//! `Moved` handling is reachable from the production model — not only from the
//! hand-written `FaultList` fixture. This pins each proxy's translation:
//!
//!   - **Mapped**: a 1:1 positional projection re-emits `Moved` VERBATIM.
//!   - **Chained**: an `m2` `Moved` is OFFSET by the live `m1.len()`
//!     (`Moved{from,to}` → `Moved{from+off, to+off}`); an `m1` `Moved` is
//!     verbatim.
//!   - **Filtered**: `Moved` cannot be patched incrementally → DOWNGRADE to one
//!     outer `Reset` (the `_ =>` safety arm, `filtered.rs:119-126`).
//!   - **Sorted**: `Moved` reorders inner positions → DOWNGRADE to one outer
//!     `Reset` + a full re-sort (the `_ =>` safety arm, `sorted.rs:289-296`).
//!
//! The observable is the real `subscribe`d capture buffer on each proxy.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{
    ChainedListModel, FilteredListModel, ListChange, ListModel, MappedListModel, SortedListModel,
    Subscription, VecModel,
};

/// A cloneable shared handle over `Rc<VecModel<i32>>` with a `move_item`
/// delegator: the proxy takes one clone by value; the test keeps another to
/// drive the real inner mutation.
#[derive(Clone)]
struct Shared(Rc<VecModel<i32>>);

impl Shared {
    fn from(items: Vec<i32>) -> Self {
        Shared(Rc::new(VecModel::from(items)))
    }
    fn move_item(&self, from: usize, to: usize) {
        self.0.move_item(from, to);
    }
}

impl ListModel for Shared {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for Shared {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

fn capture<M: ListModel>(m: &M) -> (Rc<RefCell<Vec<ListChange>>>, Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = m.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    (buf, sub)
}

#[test]
fn mapped_re_emits_vecmodel_moved_verbatim() {
    let driver = Shared::from(vec![10, 20, 30, 40]);
    let mapped = MappedListModel::new(driver.clone(), |x: &i32| x.to_string());
    let (buf, _sub) = capture(&mapped);

    driver.move_item(0, 2); // Moved { from: 0, to: 2, len: 1 }

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Moved {
            from: 0,
            to: 2,
            len: 1
        }],
        "Mapped re-emits a VecModel Moved verbatim (1:1 positional projection)"
    );
    // The projected view reflects the reordered inner.
    assert_eq!(
        (0..mapped.len())
            .map(|i| mapped.item(i).unwrap())
            .collect::<Vec<_>>(),
        vec!["20", "30", "10", "40"],
        "the mapped view reflects the new order"
    );
}

#[test]
fn chained_offsets_m2_moved_by_live_m1_len() {
    // m1 = [1, 2, 3] (len 3), m2 = [10, 20, 30, 40].
    let m1 = Rc::new(VecModel::from(vec![1, 2, 3]));
    let m2 = Rc::new(VecModel::from(vec![10, 20, 30, 40]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
    let (buf, _sub) = capture(&chained);

    // A Moved inside m2: local {from:0, to:2} → chained {from:0+3, to:2+3}.
    m2.move_item(0, 2);
    assert_eq!(
        buf.borrow()[0],
        ListChange::Moved {
            from: 3,
            to: 5,
            len: 1
        },
        "an m2 Moved is offset by the live m1.len() (3) on both from and to"
    );

    // A Moved inside m1: verbatim (m1 owns chained positions [0, m1.len())).
    m1.move_item(2, 0);
    assert_eq!(
        buf.borrow()[1],
        ListChange::Moved {
            from: 2,
            to: 0,
            len: 1
        },
        "an m1 Moved is forwarded verbatim"
    );
}

#[test]
fn filtered_downgrades_vecmodel_moved_to_one_reset() {
    // Predicate keeps evens. Inner [2, 4, 6, 8] all pass.
    let driver = Shared::from(vec![2, 4, 6, 8]);
    let filtered = FilteredListModel::new(driver.clone(), |x: &i32| x % 2 == 0);
    let (buf, _sub) = capture(&filtered);

    driver.move_item(0, 3); // inner Moved → Filtered downgrades to one Reset

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "Filtered downgrades a Moved it cannot patch incrementally to EXACTLY one \
         outer Reset (the _ => safety arm)"
    );
    // The rebuilt kept-view reflects the reordered inner: [4, 6, 8, 2].
    assert_eq!(
        (0..filtered.len())
            .map(|i| filtered.item(i).unwrap())
            .collect::<Vec<_>>(),
        vec![4, 6, 8, 2],
        "the filtered view rebuilt over the reordered inner"
    );
}

#[test]
fn sorted_downgrades_vecmodel_moved_to_one_reset_and_resorts() {
    // A comparator-sorted view. Inner [10, 20, 30] sorts to [10, 20, 30].
    let driver = Shared::from(vec![10, 20, 30]);
    let asc = |a: &i32, b: &i32| -> Ordering { a.cmp(b) };
    let sorted = SortedListModel::new(driver.clone(), asc);
    let (buf, _sub) = capture(&sorted);

    // Move inner row 0 → 2: backing becomes [20, 30, 10]. The SORTED view is
    // unchanged ([10,20,30]) but the proxy must STILL emit one Reset (the
    // downgrade is unconditional) and re-sort from scratch.
    driver.move_item(0, 2);

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "Sorted downgrades a Moved to EXACTLY one outer Reset (the _ => safety arm)"
    );
    assert_eq!(
        (0..sorted.len())
            .map(|i| sorted.item(i).unwrap())
            .collect::<Vec<_>>(),
        vec![10, 20, 30],
        "the sorted view re-derived the permutation over the reordered inner"
    );
}
