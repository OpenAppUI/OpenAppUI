//! GREEN characterization pin — re-entrant model mutation from inside a
//! listener, as sniff's `Notifier::notify` defines it (A5-04 / Y8,
//! `subscription.rs`): a change raised while a pass is in flight is QUEUED and
//! delivered FIFO after the outer pass, through the same path; a listener that
//! re-mutates on every delivery is unbounded recursion and PANICS — in debug AND
//! release — once the bounded drain reaches `MAX_REENTRANT_DELIVERIES` (message
//! contains "re-entrant").
//!
//! Nothing is dropped and nothing is starved by re-entrancy. Starvation by a
//! PANICKING listener is a different defect, pinned by the listener-panic
//! witnesses (`redx_advmodel_listener_panic_isolation`).

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, VecModel};

/// **PIN (1).** A re-entrant mutation lands on the model's data AND its
/// notification is delivered — queued, after the change that was in flight.
#[test]
fn a_reentrant_mutation_lands_and_its_notification_is_delivered_after_the_pass() {
    let a = Rc::new(VecModel::from(vec![1i32]));
    let b = Rc::new(VecModel::from(vec![10i32]));

    // B's listener re-enters A ONCE — while A's own pass is still open.
    let a_for_b = Rc::clone(&a);
    let reentered = Rc::new(std::cell::Cell::new(false));
    let reentered_in = Rc::clone(&reentered);
    let _sub_b = b.subscribe(move |_c: &ListChange| {
        if !reentered_in.replace(true) {
            a_for_b.push(999);
        }
    });

    // A's listener drives B (B is not notifying, so this fires cleanly).
    let b_for_a = Rc::clone(&b);
    let a_seen: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let a_seen_in = Rc::clone(&a_seen);
    let _sub_a = a.subscribe(move |c: &ListChange| {
        a_seen_in.borrow_mut().push(c.clone());
        b_for_a.push(20);
    });

    // A.push(2) -> A's listener -> B.push -> B's listener -> A.push(999)
    // (re-entrant: queued) -> delivered after A's pass.
    a.push(2);

    let a_rows: Vec<i32> = (0..a.len()).filter_map(|i| a.item(i)).collect();
    assert_eq!(a_rows, vec![1, 2, 999], "both mutations landed, in order");
    assert_eq!(
        *a_seen.borrow(),
        vec![
            ListChange::Inserted { start: 1, len: 1 },
            ListChange::Inserted { start: 2, len: 1 },
        ],
        "A's subscriber hears the outer change, then the queued re-entrant one"
    );
}

/// **PIN (2).** A cascade that re-enters on EVERY delivery is unbounded
/// recursion: it panics in debug and release once the bounded drain reaches its
/// cap, after the outer change reached every listener — re-entrancy no longer
/// starves anyone.
#[test]
fn b_an_unbounded_reentrant_cascade_panics_at_the_cap_and_starves_nobody() {
    let a = Rc::new(VecModel::from(vec![1i32]));
    let b = Rc::new(VecModel::from(vec![10i32]));

    let a_for_b = Rc::clone(&a);
    let _sub_b = b.subscribe(move |_c: &ListChange| {
        a_for_b.push(999); // re-enters A on every delivery: unbounded
    });

    // Registered FIRST on A: re-enters via B.
    let b_for_a = Rc::clone(&b);
    let _sub_a1 = a.subscribe(move |_c: &ListChange| {
        b_for_a.push(20);
    });
    // Registered SECOND on A.
    let later: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let later_in = Rc::clone(&later);
    let _sub_a2 = a.subscribe(move |c: &ListChange| {
        later_in.borrow_mut().push(c.clone());
    });

    let payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.push(2)))
        .expect_err("an unbounded re-entrant cascade must panic at the cap, in every profile");
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("");
    assert!(
        message.contains("re-entrant"),
        "the cap's documented message: {message:?}"
    );
    assert_eq!(
        later.borrow().first(),
        Some(&ListChange::Reset),
        "the later listener rebuilds after nested mutation before the cascade runs away"
    );
}
