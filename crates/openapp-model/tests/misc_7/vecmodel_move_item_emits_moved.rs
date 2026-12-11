//! WITNESS — `VecModel::move_item(from, to)` is the reorder mutator: it moves a
//! single row and emits **exactly one** `ListChange::Moved { from, to, len: 1 }`
//! synchronously inside the call, and a bound view (a `subscribe`d capture
//! buffer + the live `item()` sweep) reflects the new order.
//!
//! Card: reorder-mutator (retires the `docs/MODEL_VIEW.md:41`/`:538` v0.2
//! deferral of `ListModel::move_item` + `ListChange::Moved`).
//!
//! # Band-aid-immune observable (AP#15)
//!
//! A real listener registered through the genuine `VecModel::subscribe` seam
//! (BEFORE any mutation) pushes every delivered `&ListChange` (by `Clone`) into
//! a shared `Rc<RefCell<Vec<ListChange>>>`. The witness asserts:
//!   - the captured buffer equals `[Moved { from, to, len: 1 }]` (count + kind +
//!     exact payload, element-wise) — NOT a return value, NOT a bool;
//!   - the post-move `item()` sweep equals the hand-computed reordered vector
//!     (the bound view reflects the new order);
//!   - `from == to` is a NO-OP (nothing emitted, order unchanged), mirroring the
//!     `clear()`-on-empty DD-03b "no observable change → emit nothing" rule;
//!   - an out-of-range index PANICS and emits nothing, leaving the model
//!     unchanged (atomic: validated before any mutation).
//!
//! # `Moved` semantics (matches `SortedListModel`'s emit + the reducer)
//!
//! `Moved { from, to, len }` = remove the block at `from`, then insert it so its
//! new start is `to` in the POST-removal coordinate space (`docs/MODEL_VIEW.md`
//! §3, "`from` shifts to `to` after the implicit removal+insertion"). So
//! `move_item(from, to)` is `let v = items.remove(from); items.insert(to, v)`.
//!
//! # Wrong-fixes this catches
//!   - a `Removed`+`Inserted` two-change lowering → buffer len 2, kind mismatch;
//!   - a `Reset`-for-everything band-aid → wrong kind;
//!   - an off-by-one `from`/`to` → payload mismatch / sweep mismatch;
//!   - emitting a `Moved` for the `from == to` no-op → buffer non-empty;
//!   - a torn state on an OOB `to` (remove ran, insert panicked) → the
//!     post-panic sweep would have lost the removed row.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, VecModel};

/// Subscribe a capture buffer to `model` BEFORE any mutation.
fn capture(model: &VecModel<i32>) -> (Rc<RefCell<Vec<ListChange>>>, openapp_model::Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = model.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    (buf, sub)
}

#[test]
fn move_item_forward_emits_one_moved_and_reorders_view() {
    // [10, 20, 30, 40]; move row 0 → position 2.
    //   remove(0) -> [20, 30, 40]; insert(2, 10) -> [20, 30, 10, 40].
    let model = VecModel::from(vec![10, 20, 30, 40]);
    let (buf, _sub) = capture(&model);

    model.move_item(0, 2);

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Moved {
            from: 0,
            to: 2,
            len: 1
        }],
        "move_item(0, 2) emits EXACTLY one Moved {{ from: 0, to: 2, len: 1 }} — \
         not Removed+Inserted, not Reset"
    );

    let sweep: Vec<i32> = (0..model.len()).map(|i| model.item(i).unwrap()).collect();
    assert_eq!(
        sweep,
        vec![20, 30, 10, 40],
        "the bound view reflects the new order after the forward move"
    );
}

#[test]
fn move_item_backward_emits_one_moved_and_reorders_view() {
    // [10, 20, 30, 40]; move row 3 → position 0 (high → low).
    //   remove(3) -> [10, 20, 30]; insert(0, 40) -> [40, 10, 20, 30].
    let model = VecModel::from(vec![10, 20, 30, 40]);
    let (buf, _sub) = capture(&model);

    model.move_item(3, 0);

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Moved {
            from: 3,
            to: 0,
            len: 1
        }],
        "a high→low reposition emits exactly one Moved {{ from: 3, to: 0, len: 1 }}"
    );

    let sweep: Vec<i32> = (0..model.len()).map(|i| model.item(i).unwrap()).collect();
    assert_eq!(
        sweep,
        vec![40, 10, 20, 30],
        "the bound view reflects the new order after the backward move"
    );
}

#[test]
fn move_item_to_same_index_is_a_noop() {
    // from == to: removing then re-inserting at the same index restores the
    // identical vector, so NO observable change occurred → emit nothing
    // (DD-03b-style no-op). A spurious Moved { i, i } would force every
    // Filtered/Sorted downstream into a full Reset rebuild for nothing.
    let model = VecModel::from(vec![1, 2, 3]);
    let (buf, _sub) = capture(&model);

    model.move_item(1, 1);

    assert!(
        buf.borrow().is_empty(),
        "move_item(i, i) is a NO-OP: it must emit nothing (a spurious Moved{{i,i}} \
         would trigger a full downstream rebuild for a non-change)"
    );
    let sweep: Vec<i32> = (0..model.len()).map(|i| model.item(i).unwrap()).collect();
    assert_eq!(sweep, vec![1, 2, 3], "order unchanged by a same-index move");
}

#[test]
fn move_item_out_of_range_panics_and_emits_nothing_atomically() {
    // An OOB `to` must panic BEFORE any mutation (validated up front), so the
    // model is left unchanged and NOTHING is emitted — never a torn state where
    // the row was removed but the insert panicked.
    let model = VecModel::from(vec![7, 8, 9]);
    let (buf, _sub) = capture(&model);

    // to == len (3) is out of range: valid `to` is 0..len (0..3), because after
    // removing one row the post-removal length is len-1 and insert is legal over
    // 0..=len-1.
    let result = catch_unwind(AssertUnwindSafe(|| model.move_item(0, 3)));
    assert!(result.is_err(), "an out-of-range `to` must panic");

    // Atomic: the row was NOT removed (the model is intact) and nothing emitted.
    let sweep: Vec<i32> = (0..model.len()).map(|i| model.item(i).unwrap()).collect();
    assert_eq!(
        sweep,
        vec![7, 8, 9],
        "an OOB move leaves the model UNCHANGED (validated before mutating — no \
         torn state)"
    );
    assert!(
        buf.borrow().is_empty(),
        "an OOB move emits nothing (it panicked before notify)"
    );

    // An OOB `from` likewise panics and leaves the model unchanged.
    let result = catch_unwind(AssertUnwindSafe(|| model.move_item(3, 0)));
    assert!(result.is_err(), "an out-of-range `from` must panic");
    let sweep2: Vec<i32> = (0..model.len()).map(|i| model.item(i).unwrap()).collect();
    assert_eq!(
        sweep2,
        vec![7, 8, 9],
        "an OOB `from` leaves the model unchanged"
    );
    assert!(buf.borrow().is_empty(), "still nothing emitted");
}

/// Round-trip pin: a move then the inverse move restores the original order and
/// the captured stream is exactly the two mirror-image `Moved`s.
#[test]
fn move_item_roundtrip_restores_order_with_two_mirror_moveds() {
    let model = VecModel::from(vec![1, 2, 3, 4, 5]);
    let (buf, _sub) = capture(&model);

    model.move_item(0, 4); // [2,3,4,5,1]
    let mid: Vec<i32> = (0..model.len()).map(|i| model.item(i).unwrap()).collect();
    assert_eq!(mid, vec![2, 3, 4, 5, 1]);

    model.move_item(4, 0); // back to [1,2,3,4,5]
    let end: Vec<i32> = (0..model.len()).map(|i| model.item(i).unwrap()).collect();
    assert_eq!(
        end,
        vec![1, 2, 3, 4, 5],
        "the inverse move restores the order"
    );

    assert_eq!(
        *buf.borrow(),
        vec![
            ListChange::Moved {
                from: 0,
                to: 4,
                len: 1
            },
            ListChange::Moved {
                from: 4,
                to: 0,
                len: 1
            },
        ],
        "the captured stream is exactly the two mirror-image Moveds"
    );
}
