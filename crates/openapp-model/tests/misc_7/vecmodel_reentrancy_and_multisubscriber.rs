//! MTB/vec_model — RE-ENTRANCY (through the real VecModel mutators) +
//! MULTI-SUBSCRIBER / selective-unsubscribe witnesses AT THE VecModel LAYER.
//!
//! Stage-A gap-map entries covered (subsystem `vec_model`):
//!   * `vec_model.rs:84-86 / 95-96 / 110-111 / 122-123 — re-entrant mutation
//!      through the VecModel mutators specifically (DD5 queue-and-deliver, A5-04)`
//!   * `vec_model.rs:192-197 VecModel::subscribe — multiple subscribers +
//!      post-drop unregister AT THE VecModel layer`
//!
//! WHY band-aid-immune.
//!   - Re-entrancy (A5-04 / Y8): a listener that re-enters a `VecModel` mutator
//!     ONCE has its re-entrant change QUEUED and delivered after the outer pass.
//!     The observable is the ORDERED change stream (outer change then the queued
//!     re-entrant change) plus the final model state — real events, not a bool.
//!     Driven through the genuine `VecModel::push`/`update` mutators, so it
//!     confirms each mutator queues the re-entry cleanly (the `notifying` check
//!     runs before any second `items` borrow) rather than tripping a `RefCell`
//!     double-borrow. Profile-independent: identical in debug and release (the
//!     former debug-panic / release-drop split is gone).
//!   - Multi-subscriber: TWO captured-change buffers + an interleave-order
//!     vector + a selective post-drop count. A delegation break (subscribe wired
//!     to a different/empty notifier than the mutators notify) or an
//!     unsubscribe-by-index (wrong listener after the Vec shifts) is caught.

use openapp_model::ModelChannels;
use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, VecModel};

// ===========================================================================
// Re-entrancy through the real VecModel mutators (DD5 guard)
// ===========================================================================

/// A listener that re-enters `VecModel::push` ONCE has its re-entrant change
/// QUEUED and delivered after the outer pass (A5-04 / Y8): the ordered change
/// stream carries BOTH the outer push and the re-entrant push, in FIFO order,
/// and both rows land in the model. The re-entrancy check runs before any
/// second `items` borrow, so a re-entrant mutation is queued cleanly rather than
/// tripping a `RefCell` double-borrow. Profile-independent (debug == release).
#[test]
fn reentrant_push_through_vecmodel_is_queued_and_delivered_after_the_pass() {
    let model: Rc<VecModel<i32>> = Rc::new(VecModel::from(vec![1, 2, 3]));

    let seen: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    // Re-enter exactly ONCE (bounded, legitimate re-entrancy — not the runaway
    // that trips the hard depth cap).
    let did = Rc::new(Cell::new(false));
    let inner = Rc::clone(&model);
    let seen_in = Rc::clone(&seen);
    let did_in = Rc::clone(&did);
    let _sub = model.subscribe(move |c: &ListChange| {
        seen_in.borrow_mut().push(c.clone());
        if !did_in.replace(true) {
            // Re-enter a VecModel mutator — QUEUED, delivered after this pass.
            inner.push(0);
        }
    });

    model.push(7); // outer push → index 3; the re-entrant push(0) → index 4
    assert_eq!(
        *seen.borrow(),
        vec![
            ListChange::Inserted { start: 3, len: 1 },
            ListChange::Inserted { start: 4, len: 1 },
        ],
        "the re-entrant change is delivered AFTER the outer change, in FIFO order — not dropped"
    );
    assert_eq!(
        model.len(),
        5,
        "both the outer and the re-entrant push landed"
    );
}

/// Update flavor: re-entering `VecModel::update` once likewise queues-and-
/// delivers. `update` writes via `[index]` then notifies; the temporary
/// `borrow_mut` is released before notify, so the re-entry is queued cleanly
/// (not a RefCell double-borrow) and the queued `Updated` change is delivered.
#[test]
fn reentrant_update_through_vecmodel_is_queued_and_delivered_after_the_pass() {
    let model: Rc<VecModel<i32>> = Rc::new(VecModel::from(vec![1, 2, 3]));

    let seen: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let did = Rc::new(Cell::new(false));
    let inner = Rc::clone(&model);
    let seen_in = Rc::clone(&seen);
    let did_in = Rc::clone(&did);
    let _sub = model.subscribe(move |c: &ListChange| {
        seen_in.borrow_mut().push(c.clone());
        if !did_in.replace(true) {
            inner.update(2, 99); // re-entrant update at index 2 — queued
        }
    });

    model.update(0, 5); // outer update at index 0; re-entrant update at index 2
    assert_eq!(
        *seen.borrow(),
        vec![
            ListChange::Updated { start: 0, len: 1 },
            ListChange::Updated { start: 2, len: 1 },
        ],
        "the re-entrant update is delivered AFTER the outer update, in FIFO order"
    );
    assert_eq!(model.item(0), Some(5), "outer update landed");
    assert_eq!(
        model.item(2),
        Some(99),
        "re-entrant update landed and was delivered"
    );
}

// ===========================================================================
// Multi-subscriber + selective unsubscribe AT THE VecModel layer
// ===========================================================================

/// Two listeners on ONE `VecModel` each receive the full ordered change stream
/// in REGISTRATION order; dropping one `Subscription` stops only that listener's
/// delivery while the other keeps receiving. Pins:
///   - VecModel::subscribe delegates into the SAME notifier the mutators fire
///     into (a delegation break — subscribe wired to a different/empty notifier
///     — would leave both buffers empty),
///   - registration-order interleave (s1 before s2 per change),
///   - selective unsubscribe (a tombstone landing on the wrong entry would
///     drop the wrong listener; here dropping s1 must freeze s1 and keep s2
///     live).
#[test]
fn two_subscribers_full_ordered_stream_then_selective_unsubscribe() {
    let model: VecModel<i32> = VecModel::from(vec![]);

    let buf1: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf2: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let order: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));

    let b1 = buf1.clone();
    let o1 = order.clone();
    let s1 = model.subscribe(move |c: &ListChange| {
        b1.borrow_mut().push(c.clone());
        o1.borrow_mut().push(1);
    });

    let b2 = buf2.clone();
    let o2 = order.clone();
    let _s2 = model.subscribe(move |c: &ListChange| {
        b2.borrow_mut().push(c.clone());
        o2.borrow_mut().push(2);
    });

    // Drive every mutator so the full change vocabulary flows through the
    // VecModel notify path:
    //   push(10)      → Inserted { start: 0, len: 1 }   rows: [10]
    //   insert(0, 5)  → Inserted { start: 0, len: 1 }   rows: [5, 10]
    //   remove(1)     → Removed  { start: 1, len: 1 }   rows: [5]
    //   update(0, 9)  → Updated  { start: 0, len: 1 }   rows: [9]
    //   clear()       → Removed  { start: 0, len: 1 }   rows: []
    model.push(10);
    model.insert(0, 5);
    model.remove(1);
    model.update(0, 9);
    model.clear();

    let expected = vec![
        ListChange::Inserted { start: 0, len: 1 },
        ListChange::Inserted { start: 0, len: 1 },
        ListChange::Removed { start: 1, len: 1 },
        ListChange::Updated { start: 0, len: 1 },
        ListChange::Removed { start: 0, len: 1 },
    ];

    assert_eq!(
        *buf1.borrow(),
        expected,
        "subscriber 1 sees the full ordered change stream through VecModel::subscribe"
    );
    assert_eq!(
        *buf2.borrow(),
        expected,
        "subscriber 2 sees the full ordered change stream (subscribe delegates to the \
         same notifier the mutators fire into)"
    );

    // Registration-order interleave: s1 before s2 for each of the 5 changes.
    assert_eq!(
        *order.borrow(),
        vec![1, 2, 1, 2, 1, 2, 1, 2, 1, 2],
        "listeners fire in registration order (s1 then s2) for every change"
    );

    // Selective unsubscribe: drop s1; a further push must reach ONLY s2.
    let s1_count_before = buf1.borrow().len();
    let s2_count_before = buf2.borrow().len();
    drop(s1);

    model.push(42); // Inserted { start: 0, len: 1 } on the now-empty model

    assert_eq!(
        buf1.borrow().len(),
        s1_count_before,
        "after dropping s1's Subscription, s1's buffer is FROZEN (no further delivery)"
    );
    assert_eq!(
        buf2.borrow().len(),
        s2_count_before + 1,
        "s2 keeps receiving — exactly one more change after the post-drop push \
         (an unsubscribe-by-index would have dropped the wrong listener)"
    );
    assert_eq!(
        buf2.borrow().last(),
        Some(&ListChange::Inserted { start: 0, len: 1 }),
        "s2's last delivered change is the post-drop push"
    );
}
