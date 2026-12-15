//! **GAPS G10 (secondary) — `impl<M: ListModel> ListModel for Rc<M>`.**
//!
//! The view surface (`list_view(model, ..)` / `virtual_list(model, ..)`) takes
//! the model BY VALUE, so after the move the app has no handle left to mutate
//! it. Wrapping the model in an `Rc` once and cloning the handle — one clone
//! into the view, one retained for `push`/`insert`/… — is the ergonomic the
//! blanket impl enables (the app previously had to hand-roll an `Rc<VecModel>`
//! newtype re-implementing `ListModel`). Both clones point at the SAME
//! underlying model + subscription channel.
//!
//! This witness proves the blanket impl:
//! 1. delegates `len` / `item` / `is_empty` to the inner model; and
//! 2. shares the subscription channel — a listener installed through ONE clone
//!    fires when a DIFFERENT retained clone mutates the shared model.

#![forbid(unsafe_code)]

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, VecModel};

#[test]
fn rc_vecmodel_delegates_read_surface() {
    let shared: Rc<VecModel<u32>> = Rc::new(VecModel::from(vec![10, 20, 30]));

    // Read surface delegates through the `Rc` (the blanket impl), so an
    // `&Rc<VecModel>` is usable everywhere a `&dyn ListModel` is.
    fn read_via_trait<M: ListModel<Item = u32>>(m: &M) -> (usize, bool, Option<u32>, Option<u32>) {
        (m.len(), m.is_empty(), m.item(1), m.item(99))
    }
    let (len, empty, at1, oob) = read_via_trait(&shared);
    assert_eq!(len, 3, "Rc<VecModel>::len must delegate to the inner model");
    assert!(!empty, "Rc<VecModel>::is_empty must delegate");
    assert_eq!(at1, Some(20), "Rc<VecModel>::item must delegate");
    assert_eq!(oob, None, "out-of-range item stays None through the Rc");
}

#[test]
fn rc_vecmodel_shared_handle_channel_is_shared_across_clones() {
    // ONE model, TWO handles: `view_handle` is what a view would consume by
    // value; `mutation_handle` is the retained clone the app keeps.
    let view_handle: Rc<VecModel<String>> = Rc::new(VecModel::from(vec!["a".to_string()]));
    let mutation_handle = Rc::clone(&view_handle);

    // The view subscribes THROUGH the `Rc` (the blanket impl's `subscribe`
    // delegates to the inner `VecModel::subscribe`).
    let seen: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    let _sub = ModelChannels::subscribe(
        &view_handle,
        Box::new(move |c: &ListChange| sink.borrow_mut().push(c.clone())),
    );

    // Mutate through the OTHER retained handle (auto-derefs to VecModel::push).
    mutation_handle.push("b".to_string());
    mutation_handle.push("c".to_string());

    // The listener installed via `view_handle` saw BOTH pushes → the channel
    // is genuinely shared (both `Rc` clones are the same underlying model).
    let changes = seen.borrow();
    assert_eq!(
        changes.len(),
        2,
        "a push through a retained Rc clone must fire the listener installed through another \
         clone — the shared subscription channel. Got {changes:?}"
    );
    assert_eq!(changes[0], ListChange::Inserted { start: 1, len: 1 });
    assert_eq!(changes[1], ListChange::Inserted { start: 2, len: 1 });

    // And the read surface reflects the mutation through EITHER handle.
    assert_eq!(view_handle.len(), 3);
    assert_eq!(view_handle.item(2), Some("c".to_string()));

    // Dropping the subscription stops delivery (RAII), even though the model
    // (and both handles) outlive it.
    drop(_sub);
    mutation_handle.push("d".to_string());
    assert_eq!(
        seen.borrow().len(),
        2,
        "after the Subscription drops, further pushes must NOT reach the listener"
    );
}
