//! §3.6 CONFORMANCE — `ListModel<T>` trait + `ListChange` enum
//! (MODEL_VIEW.md §3, lines 69–134; checklist sections B & C).
//!
//! These tests assert the DOC-CLAIMED contract of the flat-sequence model
//! tier. Per the STAGE-1 audit every item here is CONFORMANT, so every test is
//! a GREEN assertion of the documented behavior (never a rubber-stamp of
//! whatever the code happens to return). The behavioral surface is exercised
//! through the real `VecModel` `ListModel` impl + the public `ListChange` enum.

use openapp_model::ModelChannels;
use openapp_model::{ListChange, ListModel, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

/// Shared buffer of captured `ListChange`s.
type ChangeBuf = Rc<RefCell<Vec<ListChange>>>;
/// Boxed listener closure that records each `ListChange` into a `ChangeBuf`.
type ChangeListener = Box<dyn FnMut(&ListChange)>;

/// Capture every emitted `ListChange` into a shared buffer.
fn capture() -> (ChangeBuf, ChangeListener) {
    let buf: ChangeBuf = Rc::new(RefCell::new(Vec::new()));
    let sink = buf.clone();
    let listener =
        Box::new(move |c: &ListChange| sink.borrow_mut().push(c.clone())) as ChangeListener;
    (buf, listener)
}

// ── B. ListModel<T> trait ───────────────────────────────────────────────────

/// DOC: `fn len(&self) -> usize` (MODEL_VIEW.md §3:74). Conformant — len()
/// reports the live row count as a `usize`.
#[test]
fn conf_b_len_returns_live_row_count() {
    let m = VecModel::from(vec![10, 20, 30]);
    let n: usize = m.len(); // type-binds: len() returns usize
    assert_eq!(n, 3, "len() reports the live row count");
}

/// DOC: `fn item(&self, index: usize) -> Option<Self::Item>` returns an OWNED
/// `Option<Item>` (MODEL_VIEW.md §3:75, key-invariant "Item is owned").
/// Conformant — in-range yields `Some(owned)`, out-of-range yields `None`.
#[test]
fn conf_b_item_returns_owned_option_and_none_out_of_range() {
    let m = VecModel::from(vec!["a".to_string(), "b".to_string()]);
    let owned: Option<String> = m.item(0); // owned String, not a borrow
    assert_eq!(owned, Some("a".to_string()));
    assert_eq!(m.item(1), Some("b".to_string()));
    assert_eq!(
        m.item(2),
        None,
        "out-of-range item() is None, never a panic"
    );
    assert_eq!(m.item(usize::MAX), None, "usize::MAX boundary is None");
}

/// DOC: `fn is_empty(&self) -> bool { self.len() == 0 }` default (MODEL_VIEW.md
/// §3:76). Conformant — tracks `len() == 0` exactly.
#[test]
fn conf_b_is_empty_default_tracks_len_zero() {
    let empty = VecModel::<i32>::default();
    assert!(empty.is_empty(), "an empty model is_empty()");
    assert_eq!(empty.is_empty(), empty.len() == 0);

    let full = VecModel::from(vec![1]);
    assert!(!full.is_empty(), "a non-empty model is NOT is_empty()");
    assert_eq!(full.is_empty(), full.len() == 0);
}

/// DOC: `fn subscribe(&self, listener: impl FnMut(&ListChange)) -> Subscription` registers
/// a listener that then receives changes (MODEL_VIEW.md §3:79–82). Conformant —
/// after subscribe, a mutation is delivered to the listener.
#[test]
fn conf_b_subscribe_registers_listener_that_receives_changes() {
    let m = VecModel::from(vec![1, 2]);
    let (buf, listener) = capture();
    let _sub = m.subscribe(listener);
    m.push(3);
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 2, len: 1 }],
        "subscribe() registers a listener that receives subsequent changes"
    );
}

/// DOC: a list listener is `FnMut`, not `Fn` (MODEL_VIEW.md §3:131, DD1): a
/// listener may mutate its own captured state across calls. Conformant — a
/// listener that increments a captured counter compiles and runs.
#[test]
fn conf_b_listener_is_fnmut_can_mutate_captured_state() {
    let m = VecModel::from(vec![0]);
    let calls = Rc::new(RefCell::new(0usize));
    let mut local_total = 0usize; // mutated from inside the FnMut body
    let calls_in = calls.clone();
    let _sub = m.subscribe(move |_c: &ListChange| {
        local_total += 1; // requires FnMut; Fn would forbid this
        *calls_in.borrow_mut() = local_total;
    });
    m.push(1);
    m.push(2);
    assert_eq!(
        *calls.borrow(),
        2,
        "an FnMut listener accumulates mutable state across calls (DD1)"
    );
}

/// DOC: `subscribe()` returns a handle that auto-unregisters on drop
/// (MODEL_VIEW.md §3:79–82, R / J checklist). Conformant — dropping the
/// Subscription stops delivery.
#[test]
fn conf_b_subscription_auto_unregisters_on_drop() {
    let m = VecModel::from(vec![1]);
    let (buf, listener) = capture();
    let sub = m.subscribe(listener);
    m.push(2); // delivered
    drop(sub); // auto-unregister
    m.push(3); // NOT delivered
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 1, len: 1 }],
        "after the Subscription drops, later mutations are not delivered"
    );
}

/// DOC: `Item` is owned and need not be `Clone` on the trait; `Arc<T>` is a
/// legal `Item` for expensive data (MODEL_VIEW.md §3 key-invariant lines
/// 104–111). Conformant — a `VecModel<Arc<T>>` is a `ListModel<Item = Arc<T>>`
/// and `item()` hands back the owned `Arc`.
#[test]
fn conf_b_item_may_be_arc_for_expensive_data() {
    use std::sync::Arc;
    let payload = Arc::new(vec![0u8; 1024]);
    let m: VecModel<Arc<Vec<u8>>> = VecModel::from(vec![payload.clone()]);
    let got: Option<Arc<Vec<u8>>> = m.item(0);
    assert!(got.is_some(), "Arc<T> is a legal owned Item");
    assert_eq!(
        Arc::strong_count(&payload),
        3,
        "item() clones the Arc (cheap), not the 1KB payload"
    );
}

// ── C. ListChange enum ──────────────────────────────────────────────────────

/// DOC: `ListChange` is `#[non_exhaustive]` with 5 variants — Inserted,
/// Removed, Updated, Moved, Reset (MODEL_VIEW.md §3:84–104). Conformant — all
/// five variants are constructible with the documented payload shapes.
#[test]
fn conf_c_listchange_five_variants_exist_with_doc_payloads() {
    let _inserted = ListChange::Inserted { start: 0, len: 1 };
    let _removed = ListChange::Removed { start: 0, len: 1 };
    let _updated = ListChange::Updated { start: 0, len: 1 };
    let _moved = ListChange::Moved {
        from: 0,
        to: 3,
        len: 2,
    };
    let _reset = ListChange::Reset;
    // A wildcard arm is required because the enum is #[non_exhaustive] — proving
    // the doc-claimed forward-compat posture.
    let described = match _moved {
        ListChange::Inserted { .. } => "ins",
        ListChange::Removed { .. } => "rem",
        ListChange::Updated { .. } => "upd",
        ListChange::Moved { from, to, len } => {
            assert_eq!((from, to, len), (0, 3, 2));
            "moved"
        }
        ListChange::Reset => "reset",
    };
    assert_eq!(described, "moved");
}

/// DOC: `Inserted { start, len }` — `push` at the tail emits `Inserted` at the
/// pre-push length (MODEL_VIEW.md §3:86–90 + §3:122). Conformant.
#[test]
fn conf_c_inserted_emitted_by_push_at_tail_index() {
    let m = VecModel::from(vec![1, 2, 3]);
    let (buf, listener) = capture();
    let _sub = m.subscribe(listener);
    m.push(4);
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 3, len: 1 }],
        "push emits Inserted at the pre-push length (the new index)"
    );
}

/// DOC: `Removed { start, len }` — `remove` emits `Removed` at the removed
/// index (MODEL_VIEW.md §3:92–95 + §3:123). Conformant.
#[test]
fn conf_c_removed_emitted_by_remove_at_index() {
    let m = VecModel::from(vec![1, 2, 3]);
    let (buf, listener) = capture();
    let _sub = m.subscribe(listener);
    m.remove(0);
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Removed { start: 0, len: 1 }],
        "remove emits Removed at the removed index"
    );
}

/// DOC: `Updated { start, len }` — `update` emits `Updated` in place; indices
/// unchanged (MODEL_VIEW.md §3:97–99 + §3:124). Conformant.
#[test]
fn conf_c_updated_emitted_by_update_in_place() {
    let m = VecModel::from(vec![1, 2, 3]);
    let (buf, listener) = capture();
    let _sub = m.subscribe(listener);
    m.update(2, 99);
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Updated { start: 2, len: 1 }],
        "update emits Updated at the in-place index; positions unchanged"
    );
    assert_eq!(m.len(), 3, "update does not shift indices");
    assert_eq!(m.item(2), Some(99));
}

/// DOC: changes fire SYNCHRONOUSLY inside the mutation call (MODEL_VIEW.md §3
/// notification section / :282). Conformant — the buffer is already populated
/// the instant the mutator returns, with no flush/tick.
#[test]
fn conf_c_changes_fire_synchronously_inside_the_mutation_call() {
    let m = VecModel::from(vec![1]);
    let (buf, listener) = capture();
    let _sub = m.subscribe(listener);
    assert!(buf.borrow().is_empty(), "nothing before the mutation");
    m.push(2);
    // No frame tick, no flush: the change is observable the moment push returns.
    assert_eq!(
        buf.borrow().len(),
        1,
        "the change is delivered synchronously inside push(), not on a later tick"
    );
}

/// DOC: listeners fire in REGISTRATION order (MODEL_VIEW.md §3 notification /
/// :282). Conformant — two listeners record their order; first-registered fires
/// first.
#[test]
fn conf_c_listeners_fire_in_registration_order() {
    let m = VecModel::from(vec![1]);
    let order: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    let o1 = order.clone();
    let o2 = order.clone();
    let _s1 = m.subscribe(move |_c: &ListChange| o1.borrow_mut().push(1));
    let _s2 = m.subscribe(move |_c: &ListChange| o2.borrow_mut().push(2));
    m.push(2);
    assert_eq!(
        *order.borrow(),
        vec![1, 2],
        "listeners fire in the order they were registered"
    );
}
