//! RED witnesses — `SortedListModel`'s in-place-`Updated` translation.
//!
//! Both witnesses use ONLY the documented public surface: a plain `VecModel`
//! (the crate's headline backing), a one-line comparator, and `VecModel::update`
//! (the documented in-place mutator). No hostile trait impls, no `unsafe`, no
//! adversarial magnitudes.
//!
//! # A-1 — a key-changing update is announced as a BARE `Moved`
//!
//! `docs/MODEL_VIEW.md` §3 defines the variants positionally: `Moved` is "a
//! contiguous block moved … views may animate this"; `Updated` is "items …
//! changed in place". Nothing in `Moved` says the row's CONTENT changed, and
//! `sorted.rs`'s own doc comment states the emit is "exactly one `Moved` … when
//! the outer position changed" **or** "`Updated` … when it did not" — never
//! both.
//!
//! So a conformant incremental view relocates the already-rendered row on
//! `Moved` and re-reads a row's value only on `Updated`/`Inserted`. When an
//! in-place update changes BOTH the sort key and the position, the proxy emits
//! only `Moved` — the content change is never announced, and that view renders
//! the OLD value at the new position indefinitely. Silent, no panic.
//!
//! # A-2 — an update that does NOT change the sort key still relocates the row
//!
//! DD-40b: "Equal sort keys preserve insertion order." When rows tie (any
//! low-cardinality sort column — status, category, priority), the relocation
//! step re-runs the *insert* tie-break (`Equal` forced to `Less`, so the row
//! lands AFTER the whole equal run) even though the key did not change. Editing
//! any unrelated field therefore teleports the row to the bottom of its tie
//! group. Repeated edits cycle the group's order.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, SortedListModel, VecModel};

fn sweep<M: ListModel<Item = i32>>(m: &M) -> Vec<i32> {
    (0..m.len()).filter_map(|i| m.item(i)).collect()
}

/// A view that applies `ListChange` exactly as `docs/MODEL_VIEW.md` §3 documents
/// it: `Moved` relocates the rendered row (no re-read); `Updated`/`Inserted`
/// re-read. This is the band-aid-immune observable — it is not a mirror of the
/// model, it is a consumer driven ONLY by the emitted stream.
struct ConformantView {
    rendered: Rc<RefCell<Vec<i32>>>,
    log: Rc<RefCell<Vec<ListChange>>>,
}

impl ConformantView {
    fn attach(
        model: &Rc<SortedListModel<Rc<VecModel<i32>>>>,
    ) -> (Self, openapp_model::Subscription) {
        let rendered = Rc::new(RefCell::new(sweep(&**model)));
        let log = Rc::new(RefCell::new(Vec::new()));
        let r2 = Rc::clone(&rendered);
        let l2 = Rc::clone(&log);
        let m2 = Rc::clone(model);
        let sub = model.subscribe(move |c: &ListChange| {
            l2.borrow_mut().push(c.clone());
            let mut v = r2.borrow_mut();
            match *c {
                // Pure relocation. The documented payload carries no "content
                // changed" signal, so a real view animates the existing cell to
                // its new row rather than re-reading the model.
                ListChange::Moved { from, to, len } => {
                    assert_eq!(len, 1, "the proxy documents len == 1 Moved");
                    let row = v.remove(from);
                    v.insert(to, row);
                }
                ListChange::Updated { start, len } => {
                    for k in 0..len {
                        if let Some(fresh) = m2.item(start + k) {
                            v[start + k] = fresh;
                        }
                    }
                }
                ListChange::Inserted { start, len } => {
                    for k in 0..len {
                        if let Some(fresh) = m2.item(start + k) {
                            v.insert(start + k, fresh);
                        }
                    }
                }
                ListChange::Removed { start, len } => {
                    for _ in 0..len {
                        v.remove(start);
                    }
                }
                _ => *v = sweep(&*m2),
            }
        });
        (ConformantView { rendered, log }, sub)
    }
}

/// **RED (A-1).** An in-place update that changes a row's sort key is announced
/// as a bare `Moved`, so a conformant view renders stale content forever.
#[test]
fn a1_key_changing_update_must_announce_the_content_change_not_only_the_move() {
    let inner = Rc::new(VecModel::from(vec![10, 20, 30, 40]));
    let sorted = Rc::new(SortedListModel::new(
        Rc::clone(&inner),
        |a: &i32, b: &i32| a.cmp(b),
    ));
    let (view, _sub) = ConformantView::attach(&sorted);

    assert_eq!(*view.rendered.borrow(), vec![10, 20, 30, 40], "seeded view");

    // One documented in-place mutation. 10 -> 35 changes both the value and the
    // sorted position.
    inner.update(0, 35);

    let truth = sweep(&*sorted);
    assert_eq!(truth, vec![20, 30, 35, 40], "the model itself is correct");

    // The stream must let a conformant consumer reach the same view. At HEAD the
    // only emit is `Moved { from: 0, to: 2, len: 1 }`, so the view relocates the
    // row still holding `10` and renders [20, 30, 10, 40].
    assert_eq!(
        *view.rendered.borrow(),
        truth,
        "a view driven only by the emitted stream must match the model; \
         emitted = {:?}",
        view.log.borrow()
    );
}

/// **RED (A-2).** An in-place update that does NOT change the sort key must not
/// move the row (DD-40b stability), and must be announced as `Updated`.
#[test]
fn a2_update_that_does_not_change_the_key_must_not_relocate_the_row() {
    #[derive(Clone, Debug, PartialEq)]
    struct Task {
        status: u8,
        title: &'static str,
    }

    let inner = Rc::new(VecModel::from(vec![
        Task {
            status: 0,
            title: "alpha",
        },
        Task {
            status: 0,
            title: "bravo",
        },
        Task {
            status: 0,
            title: "charlie",
        },
        Task {
            status: 1,
            title: "delta",
        },
    ]));
    // The realistic "sort by a low-cardinality column" comparator.
    let sorted = SortedListModel::new(Rc::clone(&inner), |a: &Task, b: &Task| {
        a.status.cmp(&b.status)
    });
    let log: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let l2 = Rc::clone(&log);
    let _sub = sorted.subscribe(move |c: &ListChange| l2.borrow_mut().push(c.clone()));

    let titles = |s: &SortedListModel<Rc<VecModel<Task>>>| {
        (0..s.len())
            .filter_map(|i| s.item(i))
            .map(|t| t.title)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        titles(&sorted),
        vec!["alpha", "bravo", "charlie", "delta"],
        "seeded in stable order"
    );

    // Rename a row. `status` — the ONLY thing the comparator reads — is unchanged.
    inner.update(
        0,
        Task {
            status: 0,
            title: "alpha-edited",
        },
    );

    assert_eq!(
        titles(&sorted),
        vec!["alpha-edited", "bravo", "charlie", "delta"],
        "an update that does not change the sort key must not reorder the view \
         (DD-40b: equal keys preserve insertion order); emitted = {:?}",
        log.borrow()
    );
    assert_eq!(
        *log.borrow(),
        vec![ListChange::Updated { start: 0, len: 1 }],
        "a non-moving update must be announced as Updated, not Moved"
    );
}

/// **RED (A-2, corroboration).** Repeated edits inside one tie group cycle the
/// group's order — each edit pushes its row to the bottom.
#[test]
fn a2b_repeated_equal_key_edits_cycle_the_tie_group() {
    let inner = Rc::new(VecModel::from(vec![100, 200, 300, 400]));
    let sorted = SortedListModel::new(Rc::clone(&inner), |_a: &i32, _b: &i32| {
        std::cmp::Ordering::Equal
    });

    let mut observed = vec![sweep(&sorted)];
    for i in 0..3usize {
        inner.update(i, (i as i32 + 1) * 100 + 1);
        observed.push(sweep(&sorted));
    }

    // Every step's view must equal the inner order (all keys tie, so a stable
    // sort is the identity).
    for (step, view) in observed.iter().enumerate() {
        let inner_now: Vec<i32> = (0..inner.len()).filter_map(|i| inner.item(i)).collect();
        if step == observed.len() - 1 {
            assert_eq!(
                *view, inner_now,
                "with an all-Equal comparator the view must stay in inner order; \
                 observed sequence = {observed:?}"
            );
        }
    }
}
