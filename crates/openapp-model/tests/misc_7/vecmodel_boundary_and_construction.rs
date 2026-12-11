//! MTB/vec_model — BOUNDARY + CONSTRUCTION witnesses for the value-emitting
//! `VecModel` paths whose edges the existing interior-index suite never drives.
//!
//! Stage-A gap-map entries covered (subsystem `vec_model`):
//!   * `vec_model.rs:93-97  VecModel::insert — valid append boundary insert(len, value)`
//!   * `vec_model.rs:80-86  VecModel::push — push onto empty model → Inserted{start:0,len:1}`
//!   * `vec_model.rs:133-145 VecModel::clear — single-element (old_len==1) Removed{start:0,len:1}`
//!   * `vec_model.rs:154-172 From<Vec> vs Default observable equivalence
//!                            + From preserving order / duplicates / empty seed`
//!
//! WHY band-aid-immune. Every witness asserts against a captured-change buffer
//! and/or actual stored `item()` values — never a bool. Payloads at the append
//! boundary are derived from the model's LIVE `len()` (not a literal), so an
//! off-by-one `start` mutant cannot coincidentally match. The From-vs-Default
//! equivalence is an oracle-equivalence assertion (two independently constructed
//! models must be observably identical), killing a `Default`-seeds-sentinel or
//! `From`-dedups/sorts/reverses mutant.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, VecModel};

/// Subscribe a change-recording listener; return the shared buffer + the live
/// subscription (held by the caller).
fn capture(model: &VecModel<i32>) -> (Rc<RefCell<Vec<ListChange>>>, openapp_model::Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = model.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    (buf, sub)
}

// ===========================================================================
// insert — valid append boundary insert(len, value); insert(0, _) on empty
// ===========================================================================

/// `insert(0, _)` into an EMPTY model, then `insert(len, _)` to APPEND at the
/// tail. Both must behave like a push through the `insert` path, emitting
/// `Inserted { start: <live index>, len: 1 }`. The append payload's `start` is
/// read from LIVE `len()` (not hard-coded), so an off-by-one `start ± 1` mutant
/// at the append boundary is caught; a treat-`index == len`-as-OOB mutant would
/// panic and fail this GREEN test.
#[test]
fn insert_at_zero_then_append_at_len_emit_live_start() {
    let model: VecModel<i32> = VecModel::default(); // empty
    let (buf, _sub) = capture(&model);

    // insert(0, 7) into an empty model → Inserted { start: 0, len: 1 }.
    model.insert(0, 7);
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 0, len: 1 }],
        "insert(0, _) into an empty model emits Inserted {{ start: 0, len: 1 }}"
    );
    assert_eq!(model.item(0), Some(7));
    assert_eq!(model.len(), 1);

    // Append at the boundary: index == live len. start derived from live state.
    let n = model.len(); // == 1
    model.insert(n, 9); // append at len
    assert_eq!(
        *buf.borrow(),
        vec![
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: n, len: 1 },
        ],
        "insert(len, _) appends and emits Inserted {{ start: live_len, len: 1 }} \
         (off-by-one start mutant fails here)"
    );
    assert_eq!(
        model.item(n),
        Some(9),
        "the appended value is at index == old len"
    );
    assert_eq!(model.len(), n + 1);
}

// ===========================================================================
// push — push onto an empty model emits Inserted { start: 0, len: 1 }
// ===========================================================================

/// Integration redundancy for the inline `default_is_empty_and_subscribable`:
/// push onto an EMPTY model captures `start = pre-push len = 0`. Kills the
/// order-of-capture mutant (`let start = len()` captured POST-push → `start: 1`
/// on empty) at the `start == 0` boundary where it is most visible.
#[test]
fn push_onto_empty_emits_start0() {
    let model: VecModel<i32> = VecModel::default();
    let (buf, _sub) = capture(&model);

    model.push(7);
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 0, len: 1 }],
        "push onto an empty model emits Inserted {{ start: 0, len: 1 }} (a post-push \
         len capture would give start: 1)"
    );
    assert_eq!(model.item(0), Some(7));
    assert_eq!(model.len(), 1);
}

// ===========================================================================
// clear — single-element (old_len == 1) emits Removed { start: 0, len: 1 }
// ===========================================================================

/// `clear()` of a SINGLE-element model emits exactly `Removed { start: 0, len: 1
/// }`. Pins the `old_len` capture at the `len == 1` boundary (the existing
/// witnesses clear from len 4/5, where a `len: old_len -> old_len - 1` mutant is
/// less stark). At `len == 1` the mutant yields `len: 0` (or an empty Removed)
/// and is unambiguously caught.
#[test]
fn clear_single_element_emits_start0_len1() {
    let model: VecModel<i32> = VecModel::from(vec![99]);
    let (buf, _sub) = capture(&model);

    model.clear();
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Removed { start: 0, len: 1 }],
        "clear() of a single-element model emits Removed {{ start: 0, len: 1 }} \
         (a len: old_len - 1 mutant would give len: 0)"
    );
    assert!(model.is_empty());
    assert_eq!(model.len(), 0);
    assert_eq!(model.item(0), None);
}

// ===========================================================================
// From<Vec> vs Default observable equivalence; From order/duplicates/empty seed
// ===========================================================================

/// `From<vec![]>` and `Default` must produce the SAME observable model: empty,
/// subscribable, and equivalent on the first mutation. This is an oracle-
/// equivalence assertion (two independent constructions, identical observable
/// behavior), killing a `Default`-seeds-a-sentinel or `From`-drops-empty mutant.
#[test]
fn from_empty_and_default_are_observably_equivalent() {
    let a: VecModel<i32> = VecModel::from(vec![]);
    let b: VecModel<i32> = VecModel::default();

    for (label, m) in [("from(vec![])", &a), ("default()", &b)] {
        assert_eq!(m.len(), 0, "{label}: starts empty");
        assert!(m.is_empty(), "{label}: is_empty()");
        assert_eq!(
            m.item(0),
            None,
            "{label}: item(0) is None on an empty model"
        );

        // First mutation behaves identically for both constructions.
        let (buf, _sub) = capture(m);
        m.push(1);
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Inserted { start: 0, len: 1 }],
            "{label}: first push emits Inserted {{ start: 0, len: 1 }}"
        );
        assert_eq!(
            m.item(0),
            Some(1),
            "{label}: the pushed value is observable"
        );
        assert_eq!(m.len(), 1, "{label}: length grew to 1");
    }
}

/// `From<Vec>` preserves ORDER and DUPLICATES exactly — item-by-item. Kills a
/// `From` mutant that dedups / sorts / reverses the seed (e.g. collecting into a
/// set or sorting): `[5, 5, 7, 5]` must survive verbatim, which a sort
/// (`[5,5,5,7]`), dedup (`[5,7]`), or reverse (`[5,7,5,5]`) all break.
#[test]
fn from_preserves_order_and_duplicates() {
    let model: VecModel<i32> = VecModel::from(vec![5, 5, 7, 5]);
    assert_eq!(model.len(), 4, "duplicates are NOT collapsed (len stays 4)");
    assert_eq!(model.item(0), Some(5));
    assert_eq!(model.item(1), Some(5));
    assert_eq!(model.item(2), Some(7));
    assert_eq!(model.item(3), Some(5));
    assert_eq!(model.item(4), None);
}
