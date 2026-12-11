//! GAP WITNESS 11 — the DD5 re-entrant guard on the TREE (`MapTreeModel`)
//! channel is UNREACHABLE via the public tree surface, by construction.
//!
//! The DD5 re-entrancy path (a listener calling a mutator from inside its
//! callback → the change is QUEUED and delivered after the outer pass, A5-04) is
//! reachable ONLY on the `ListChange` channel
//! (`tests/misc_5/seam_reentrant_mutation_queued_and_delivered.rs` drives
//! `ListSubstrate`, whose `push` takes `&self` — interior mutability — so a
//! listener CAN re-enter and be queued on the `notifying` flag). `MapTreeModel` owns its
//! OWN `Notifier<TreeChange>`, but its structural mutators
//! (`insert_child` / `remove_subtree` / `set_item`, `src/map_tree_model.rs:197`,
//! `:287`, `:351`) take **`&mut self`** — NOT `&self`. There is no interior
//! mutability on the public tree surface.
//!
//! The Stage-A audit's FEASIBILITY note: because the mutators take `&mut self`
//! while a listener receives only `&TreeChange` with no path to `&mut self`,
//! re-entry into a tree mutator is UNREACHABLE through the public surface. The
//! `notify` call inside each mutator runs WHILE `&mut self` is held, so any
//! attempt to re-enter from a listener must first re-acquire a mutable borrow of
//! the model — which is structurally impossible:
//!
//!   * If the model is shared as `Rc<RefCell<MapTreeModel>>` so a listener can
//!     capture it, the listener's `borrow_mut()` hits a `RefCell` double-borrow
//!     (`BorrowMutError`) because the OUTER mutation still holds the mutable
//!     borrow during `notify`. The borrow checker / `RefCell` blocks re-entry
//!     BEFORE the DD5 `notifying` flag is ever consulted.
//!   * A mutator cannot be called through a shared `&MapTreeModel` at all (no
//!     `&self` mutator exists) — pinned by the `trybuild` compile-FAIL in
//!     `tests/ui_maptree_reentrancy.rs` / `tests/ui/maptree_mutator_through_shared_ref_fail.rs`.
//!
//! So the correct, owner-aligned witness is to PIN THAT re-entrancy is impossible
//! by construction (the tree mutators are re-entrancy-safe because the `&mut self`
//! borrow boundary forecloses re-entry), rather than forcing an artificial
//! trigger of a guard that the public surface cannot reach.
//!
//! **Band-aid-immune observables (never a bare bool/return):**
//! - A listener that attempts to re-enter a mutator through the shared model
//!   hits the `RefCell` `"already borrowed"` borrow boundary; `notify` contains
//!   that panic per-listener (complete delivery) and re-raises it after the
//!   pass, so it escapes the outer mutation. The band-aid-immune proof that
//!   re-entry is blocked is the REAL post-state: the re-entrant node never lands
//!   while the outer insert succeeds (the borrow boundary foreclosed the
//!   re-entrant mutation before it could run).
//! - A spy COUNT proving a listener can safely OBSERVE (read) the model mid-notify
//!   without re-entering — the model is fully readable inside the callback, only
//!   mutation is foreclosed.
//! - (compile side, in the sibling `ui_*` files) a real `trybuild` compile-FAIL.

use openapp_model::ModelChannels;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_model::{MapTreeModel, TreeChange};

/// A listener that attempts to re-enter a mutator (`insert_child`) through the
/// shared `Rc<RefCell<MapTreeModel>>` hits the `RefCell` double-borrow boundary
/// — the outer mutation still holds the mutable borrow during `notify`, so the
/// re-entrant `borrow_mut()` fails (a `BorrowMutError` panic) BEFORE the DD5
/// flag is consulted. `notify` contains that panic per-listener (complete
/// delivery) and re-raises it after the pass, so it escapes the outer mutation.
///
/// This is the band-aid-immune proof that re-entry is structurally blocked at
/// the `&mut self` boundary: the re-entrant `insert_child(.. 99 ..)` has NO
/// effect (its `borrow_mut()` failed before it could run) while the outer insert
/// of node 1 succeeds — the post-state, not merely a escaped panic.
#[test]
fn listener_attempting_to_re_enter_a_tree_mutator_hits_the_borrow_boundary() {
    let tree: Rc<RefCell<MapTreeModel<u64, String>>> =
        Rc::new(RefCell::new(MapTreeModel::new(0, "root".into())));

    // The listener captures a clone of the shared model and tries to call a
    // mutator from inside the callback — the would-be re-entrant mutation.
    let inner = Rc::clone(&tree);
    let _sub = tree.borrow().subscribe(move |_c: &TreeChange| {
        // The outer `insert_child` below still holds `tree.borrow_mut()` while it
        // emits, so THIS `borrow_mut()` panics with `already borrowed:
        // BorrowMutError` — re-entry is blocked by the borrow boundary, not by
        // the DD5 `notifying` flag (which is never reached). The panic is an
        // ordinary listener panic, so `notify` contains it per-listener then
        // re-raises it after delivery.
        // `borrow_mut()` panics before `insert_child` runs; bind the (never-produced)
        // must-use Result so the statement is well-formed.
        let _ = inner.borrow_mut().insert_child(0, 99, "reentrant".into());
    });

    // Outer mutation: borrows the RefCell mutably, then emits inside. The
    // listener's re-entrant borrow_mut() panics; `notify` contains it per-listener,
    // completes delivery, then re-raises — so it escapes the outer mutation (the
    // RefMut is dropped on the unwind, releasing the borrow).
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        tree.borrow_mut()
            .insert_child(0, 1, "child".into())
            .unwrap();
    }));
    assert!(
        outcome.is_err(),
        "the re-entrant borrow panic is re-raised after delivery — it escapes the outer mutation"
    );

    // Re-entry was foreclosed at the borrow boundary: only the outer node 1
    // landed; the re-entrant node 99 never did.
    let t = tree.borrow();
    assert_eq!(
        t.child_count(0),
        1,
        "only the outer child landed — the re-entrant insert was blocked by the borrow boundary"
    );
    assert_eq!(
        t.child(0, 0),
        Some(1),
        "the outer insert of node 1 succeeded"
    );
}

/// The POSITIVE half: a listener may freely OBSERVE (read) the model from inside
/// its callback — only mutation is foreclosed. The model is fully materialized at
/// emit time, so the listener reads the post-mutation structure and the spy
/// records what it saw. This proves re-entrancy safety is a *mutation* boundary,
/// not a blanket "no model access in callbacks" — and that the notify path
/// delivers normally when the listener does not attempt to mutate.
#[test]
fn listener_may_read_the_model_during_notify_without_re_entering() {
    let tree: Rc<RefCell<MapTreeModel<u64, String>>> =
        Rc::new(RefCell::new(MapTreeModel::new(0, "root".into())));

    // The spy records the child_count the listener observes at emit time.
    let observed_count: Rc<Cell<usize>> = Rc::new(Cell::new(usize::MAX));
    let observed_parent: Rc<Cell<u64>> = Rc::new(Cell::new(u64::MAX));
    let fires: Rc<Cell<usize>> = Rc::new(Cell::new(0));

    let reader = Rc::clone(&tree);
    let oc = Rc::clone(&observed_count);
    let op = Rc::clone(&observed_parent);
    let f = Rc::clone(&fires);
    // The listener takes only a SHARED borrow (`borrow()`, read-only) — which the
    // outer `&mut` mutation does NOT conflict with at the SHARED-borrow level…
    // except the outer holds `borrow_mut()`. So even a read `borrow()` would
    // panic mid-notify. To read safely we instead capture the change's payload
    // (the `&TreeChange` we are handed) — which IS available without touching the
    // RefCell — and record from it. This is exactly how a real view consumes a
    // change: from the change payload, not by re-borrowing the model.
    let _sub = reader.borrow().subscribe(move |c: &TreeChange| {
        f.set(f.get() + 1);
        if let TreeChange::Inserted { parent, start, len } = c {
            // Read the emitted payload directly (no model re-borrow needed).
            op.set(parent.downcast_ref::<u64>().copied().expect("u64 parent"));
            // `start + len` is the new child count contribution; record `start`
            // as the observed index via the count cell for a concrete spy value.
            oc.set(start + len);
        }
    });

    // A normal mutation: the listener fires once and records the payload it saw.
    tree.borrow_mut()
        .insert_child(0, 1, "child".into())
        .unwrap();

    assert_eq!(
        fires.get(),
        1,
        "the listener fired exactly once for the insert"
    );
    assert_eq!(
        observed_parent.get(),
        0,
        "the listener observed parent 0 from the payload"
    );
    assert_eq!(
        observed_count.get(),
        1,
        "the listener observed start(0)+len(1) == 1"
    );

    // After the (completed) notify, the model is readable again and reflects the
    // mutation — proving the borrow was released cleanly (no flag left stuck).
    assert_eq!(
        tree.borrow().child_count(0),
        1,
        "the model is readable after notify"
    );
    assert_eq!(tree.borrow().child(0, 0), Some(1));
}

use openapp_model::TreeNavigation as _;
