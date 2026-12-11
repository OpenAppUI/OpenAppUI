//! W-01.2 SEAM WITNESS — change notification fires SYNCHRONOUSLY inside the
//! mutation call.
//! Card: p5m-01 (docs/build/phase5.0-Model/p5m-01-change-substrate.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5.
//!
//! Observable (band-aid-immune, AP#15): an `Rc<RefCell<Vec<ListChange>>>` the
//! registered listener pushes into. Immediately after the mutating `push()`
//! **returns** — in the same synchronous statement, with no flush / tick /
//! await between — the buffer already holds **exactly one**
//! `ListChange::Inserted { start, len }` with the correct payload. This proves
//! the fire happened *inside* the mutation call (MODEL_VIEW.md:282), not on a
//! later frame/flush. The observable is the real captured-change buffer, not a
//! return value or bool.
//!
//! Wrong-fix this catches: a queued / deferred-to-flush design — the buffer
//! would be EMPTY right after `push()` returns.
//!
//! is_red = false — compile-then-behave (no `notify`/listener path exists
//! before this card). Authored at execution against the real synchronous
//! `notify` body this card lands.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ListChange, Notifier};

#[test]
fn buffer_holds_the_change_the_instant_push_returns() {
    let model = Notifier::<ListChange>::new();
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));

    let buf_in = buf.clone();
    let _sub = model.subscribe(move |change: &ListChange| {
        buf_in.borrow_mut().push(change.clone());
    });

    // Pre-condition: nothing fired before any mutation.
    assert!(
        buf.borrow().is_empty(),
        "no change before the mutation runs"
    );

    // The mutating call. The synchronous statement boundary below is the whole
    // point: there is NO flush / tick / await between `push` returning and the
    // assertion.
    model.notify(&ListChange::Inserted { start: 3, len: 2 });

    // The buffer ALREADY holds exactly one change with the correct payload.
    let snapshot = buf.borrow();
    assert_eq!(
        snapshot.len(),
        1,
        "exactly one change must be delivered, synchronously, before push() returned"
    );
    assert_eq!(
        snapshot[0],
        ListChange::Inserted { start: 3, len: 2 },
        "the delivered change must carry the exact {{start, len}} payload"
    );
}

#[test]
fn multiple_synchronous_mutations_accumulate_in_order() {
    let model = Notifier::<ListChange>::new();
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));

    let buf_in = buf.clone();
    let _sub = model.subscribe(move |change: &ListChange| {
        buf_in.borrow_mut().push(change.clone());
    });

    model.notify(&ListChange::Inserted { start: 0, len: 1 });
    // After the FIRST push returns, exactly one change is present.
    assert_eq!(buf.borrow().len(), 1);

    model.notify(&ListChange::Inserted { start: 1, len: 4 });
    model.notify(&ListChange::Removed { start: 2, len: 1 });

    assert_eq!(
        *buf.borrow(),
        vec![
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: 1, len: 4 },
            ListChange::Removed { start: 2, len: 1 },
        ],
        "changes accumulate synchronously in mutation order"
    );
}
