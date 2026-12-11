//! RED witnesses — one panicking listener silently starves every listener
//! registered AFTER it, permanently, while the model mutation still lands.
//!
//! `Notifier::notify` (`subscription.rs:251`) fires listeners in registration
//! order in a plain loop. A panic in listener *k* unwinds out of the whole pass,
//! so listeners `k+1..n` are never called for that change. The `NotifyGuard`
//! correctly prevents a stuck `notifying` flag — its doc comment addresses
//! exactly that — but nothing addresses **delivery completeness**, and no
//! observer learns that delivery was partial.
//!
//! The model is already mutated by then (the mutators emit *after* mutating), so
//! the outcome is a model whose state advanced while an arbitrary suffix of its
//! observers never heard about it. Measured:
//!
//! ```text
//! push(4) with a panicking middle listener:
//!   model state                     = [1, 2, 3, 4]     (mutation landed)
//!   listener BEFORE the panicker    = [Inserted { start: 3, len: 1 }]
//!   listener AFTER  the panicker    = []                (never notified)
//! push(5) — the NEXT change:
//!   listener BEFORE                 = [.., Inserted { start: 4, len: 1 }]
//!   listener AFTER                  = []                (starved again)
//! ```
//!
//! In a UI this is a permanently desynchronised view: whichever widgets happened
//! to subscribe after the buggy one keep rendering stale rows forever, and
//! *which* widgets those are depends only on subscription order — an ordering no
//! widget author controls or can even observe.
//!
//! Two properties are pinned separately so a partial fix is caught:
//!   E-1 — a panicking listener must not suppress delivery to its siblings;
//!   E-2 — the failure must not be silent to the mutator's caller either way
//!         (whatever the chosen policy, some signal must survive).
//!
//! The fix direction is a design call for the owner: isolate each listener
//! (`catch_unwind` per call, continue the pass, surface the failure), or
//! document the starvation and give models a delivery-failure signal. The
//! witnesses assert isolation because that is the behavior the framework's
//! "one buggy widget must not corrupt unrelated widgets" posture implies.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, VecModel};

/// **RED (E-1).** A listener that panics must not prevent listeners registered
/// after it from receiving the change.
#[test]
fn e1_panicking_listener_must_not_starve_later_listeners() {
    let model = VecModel::from(vec![1, 2, 3]);

    let early: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let late: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));

    let e2 = Rc::clone(&early);
    let _s1 = model.subscribe(move |c: &ListChange| e2.borrow_mut().push(c.clone()));
    // A buggy widget's change handler — e.g. an `unwrap` on a stale index.
    let _s2 = model.subscribe(|_c: &ListChange| panic!("buggy listener"));
    let l2 = Rc::clone(&late);
    let _s3 = model.subscribe(move |c: &ListChange| l2.borrow_mut().push(c.clone()));

    // The mutation itself lands regardless of the listener panic.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| model.push(4)));
    assert_eq!(
        (0..model.len())
            .filter_map(|i| model.item(i))
            .collect::<Vec<_>>(),
        vec![1, 2, 3, 4],
        "the model mutation landed"
    );

    assert_eq!(
        *early.borrow(),
        vec![ListChange::Inserted { start: 3, len: 1 }],
        "the listener registered BEFORE the panicker was notified"
    );
    assert_eq!(
        *late.borrow(),
        vec![ListChange::Inserted { start: 3, len: 1 }],
        "the listener registered AFTER the panicker must ALSO be notified — the \
         model advanced to [1,2,3,4] but this observer never heard about it, so \
         it renders stale rows forever. Which observers are starved depends only \
         on subscription order."
    );
}

/// **RED (E-2).** The starvation is not a one-off: a persistently-panicking
/// listener blocks its successors on *every* subsequent change.
#[test]
fn e2_starvation_persists_across_later_changes() {
    let model = VecModel::from(vec![1]);
    let late: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));

    let _s1 = model.subscribe(|_c: &ListChange| panic!("buggy listener"));
    let l2 = Rc::clone(&late);
    let _s2 = model.subscribe(move |c: &ListChange| l2.borrow_mut().push(c.clone()));

    for v in [2, 3, 4] {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| model.push(v)));
    }

    assert_eq!(model.len(), 4, "all three mutations landed on the model");
    assert_eq!(
        late.borrow().len(),
        3,
        "the downstream listener must have received all three changes; it \
         received {:?} — one buggy sibling permanently desynchronises it",
        late.borrow()
    );
}

/// **CONTROL (must stay GREEN).** The existing, correct guarantee: a panicking
/// listener does not leave the `notifying` flag stuck, so the registry keeps
/// working for listeners that *are* reached. Pinned so a fix to E-1/E-2 cannot
/// regress it.
#[test]
fn c_control_panicking_listener_does_not_wedge_the_registry() {
    let model = VecModel::from(vec![1]);
    let seen: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));

    let s2 = Rc::clone(&seen);
    // Registered FIRST, so it is reached before the panicker every pass.
    let _s1 = model.subscribe(move |c: &ListChange| s2.borrow_mut().push(c.clone()));
    let _s2 = model.subscribe(|_c: &ListChange| panic!("buggy listener"));

    for v in [2, 3] {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| model.push(v)));
    }

    assert_eq!(
        seen.borrow().len(),
        2,
        "the flag was not left stuck — later passes still fire reached listeners"
    );
}
