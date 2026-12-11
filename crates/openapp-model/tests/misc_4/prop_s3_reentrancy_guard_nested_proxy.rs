//! §3.6 MODEL TRAITS — DD5 re-entrancy guard robustness (direct, under
//! proxies, cross-model independence, panic-safety).
//!
//! BREADTH/ROBUSTNESS (NOT a RED gap-pin). `seam_reentrant_mutation_panics_debug`
//! pins the bare `ListSubstrate` debug-panic / release-drop. This file widens
//! the DD5 surface to the concrete `VecModel` + proxy stacks and pins the guard
//! contract that is easy to get subtly wrong:
//!
//!   1. **Direct re-entry is queued-and-delivered.** A listener on a `VecModel`
//!      that calls a mutator on a SHARED handle to the SAME model (the inner
//!      re-entry hits the same `Notifier`) has its re-entrant change QUEUED and
//!      delivered after the outer pass — the ordered change stream carries both
//!      (A5-04 / Y8).
//!   2. **Per-notifier independence.** The `notifying` flag is PER-`Notifier`. A
//!      listener on model A that mutates a DIFFERENT model B runs B's pass
//!      independently (it never even touches A's queue). Band-aid-immune
//!      observable: B's listener fires (a real cross-model notification
//!      completes).
//!   3. **Proxy registry re-emit.** A listener on a `MappedListModel`'s OUTER
//!      registry that mutates the proxy's INNER model has that re-entrant change
//!      queued on the inner and re-emitted through the proxy after the inner's
//!      outer pass; a listener that pokes a DIFFERENT notifier runs it
//!      independently — verified via the proxy's own subscribe seam.
//!   4. **Panic-safety (flag reset on unwind).** A panicking listener does not
//!      leave `notifying` stuck: a later, non-re-entrant mutation still delivers
//!      (the `NotifyGuard` reset the flag on the unwind). Pinned through the real
//!      `VecModel` mutate path.
//!   5. **Queue-and-deliver (both profiles).** The re-entrant notification is
//!      queued and delivered after the outer pass (no panic, no drop), and a
//!      later change still delivers.
//!
//! Re-entrancy arms are profile-independent (queue-and-deliver behaves the same
//! in debug and release); the panic-safety arm uses `catch_unwind`.

use openapp_model::ModelChannels;
use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, MappedListModel, VecModel};

/// Shared `VecModel<i32>` handle: a clone is another handle to the SAME model
/// (same data, same `Notifier`), so a mutator called through the clone re-enters
/// the SAME notify pass.
#[derive(Clone)]
struct SharedVec(Rc<VecModel<i32>>);

impl SharedVec {
    fn new() -> Self {
        SharedVec(Rc::new(VecModel::default()))
    }
}

impl ListModel for SharedVec {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedVec {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

// ===========================================================================
// 1. DIRECT RE-ENTRY PANICS (debug)
// ===========================================================================

#[test]
fn cov_vecmodel_listener_reentering_same_model_is_queued_and_delivered() {
    let model = SharedVec::new();
    let seen: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    // Re-enter exactly ONCE (bounded, legitimate re-entrancy — not the runaway
    // that trips the hard depth cap).
    let did = Rc::new(Cell::new(false));
    let reenter = model.clone();
    let seen_in = Rc::clone(&seen);
    let did_in = Rc::clone(&did);
    let _sub = model.subscribe(move |c: &ListChange| {
        seen_in.borrow_mut().push(c.clone());
        if !did_in.replace(true) {
            // Re-enter the SAME model's notify pass — the change is QUEUED and
            // delivered after the outer pass (A5-04 / Y8), not dropped.
            reenter.0.push(99);
        }
    });
    model.0.push(1); // outer push → index 0; the re-entrant push(99) → index 1
    assert_eq!(
        *seen.borrow(),
        vec![
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: 1, len: 1 },
        ],
        "the re-entrant change on the SAME model is delivered after the outer pass, in FIFO order"
    );
    assert_eq!(
        model.len(),
        2,
        "both the outer and the re-entrant push landed"
    );
}

// ===========================================================================
// 2. PER-NOTIFIER INDEPENDENCE — a listener on A mutating B does NOT trip A's
//    guard; B's pass runs independently and B's listener fires.
// ===========================================================================

#[test]
fn cov_listener_on_a_mutating_b_is_independent_per_notifier() {
    let a = VecModel::<i32>::default();
    let b = Rc::new(VecModel::<i32>::default());

    // B records what it receives — the band-aid-immune observable that B's pass
    // genuinely ran.
    let b_log: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let b_log_in = Rc::clone(&b_log);
    let _b_sub = b.subscribe(move |c: &ListChange| {
        b_log_in.borrow_mut().push(c.clone());
    });

    // A's listener mutates B (a DIFFERENT notifier) — must NOT panic.
    let b_for_a = Rc::clone(&b);
    let _a_sub = a.subscribe(move |_c: &ListChange| {
        b_for_a.push(7); // independent notifier — no re-entrancy
    });

    a.push(1); // fires A's listener, which fires B's pass

    assert_eq!(
        *b_log.borrow(),
        vec![ListChange::Inserted { start: 0, len: 1 }],
        "B's pass ran independently of A's (DD5 flag is per-notifier)"
    );
    assert_eq!(b.len(), 1, "B was actually mutated from inside A's pass");
}

// ===========================================================================
// 3. PROXY REGISTRY — re-entering the SAME registry a listener fires from trips
//    the guard; a listener on the proxy that pokes a DIFFERENT notifier does
//    not. Uses MappedListModel (its own outer registry).
// ===========================================================================

#[test]
fn cov_proxy_outer_listener_reentering_inner_during_reemit_is_queued_and_delivered() {
    // A Mapped proxy re-emits inner changes verbatim through its OWN registry.
    // An outer listener that mutates the inner model, on its re-emit, re-enters
    // the INNER model's notify (still in flight while the proxy's forward
    // listener is running) — the re-entrant change is QUEUED on the inner and
    // delivered after the inner's outer pass (A5-04 / Y8), so it propagates
    // through the proxy to the outer listener.
    let inner = SharedVec::new();
    let driver = inner.clone();
    let reenter = inner.clone();
    let mapped = MappedListModel::new(inner, |x: &i32| *x);

    let seen: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    // Re-enter exactly ONCE (bounded).
    let did = Rc::new(Cell::new(false));
    let seen_in = Rc::clone(&seen);
    let did_in = Rc::clone(&did);
    let _outer_sub = mapped.subscribe(move |c: &ListChange| {
        seen_in.borrow_mut().push(c.clone());
        if !did_in.replace(true) {
            reenter.0.push(0);
        }
    });

    // Drive a real inner change; it fans to the proxy's forward listener, then
    // to the outer listener, which re-enters the inner once.
    driver.0.push(1); // outer inner push → index 0; queued re-entrant push(0) → index 1
    assert_eq!(
        *seen.borrow(),
        vec![
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: 1, len: 1 },
        ],
        "the re-entrant inner change re-emits through the proxy after the inner's outer pass, in order"
    );
    assert_eq!(
        mapped.len(),
        2,
        "both inner rows are visible through the proxy"
    );
}

#[test]
fn cov_proxy_outer_listener_poking_unrelated_model_is_independent() {
    let inner = SharedVec::new();
    let driver = inner.clone();
    let mapped = MappedListModel::new(inner, |x: &i32| *x * 2);

    // An UNRELATED model the outer listener pokes — a different notifier.
    let other = Rc::new(VecModel::<i32>::default());
    let other_log: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let other_log_in = Rc::clone(&other_log);
    let _other_sub = other.subscribe(move |c: &ListChange| {
        other_log_in.borrow_mut().push(c.clone());
    });

    let other_for_listener = Rc::clone(&other);
    let _outer_sub = mapped.subscribe(move |_c: &ListChange| {
        other_for_listener.push(5); // unrelated notifier — independent
    });

    driver.0.push(3); // inner -> proxy forward -> outer listener -> pokes other

    assert_eq!(
        *other_log.borrow(),
        vec![ListChange::Inserted { start: 0, len: 1 }],
        "the unrelated model's pass is independent of the proxy chain"
    );
    // The proxy view is correct (mapped *2).
    assert_eq!(mapped.item(0), Some(6));
}

// ===========================================================================
// 4. PANIC-SAFETY — a panicking listener does not leave the flag stuck; a later
//    non-re-entrant mutation still delivers (through the real VecModel path).
// ===========================================================================

#[test]
fn cov_panicking_listener_does_not_wedge_later_notifications() {
    let model = Rc::new(VecModel::<i32>::default());

    // A listener that panics on the FIRST change only.
    let fired_once = Rc::new(Cell::new(false));
    let fired_once_in = Rc::clone(&fired_once);
    let boom = model.subscribe(move |_c: &ListChange| {
        if !fired_once_in.get() {
            fired_once_in.set(true);
            panic!("listener boom");
        }
    });

    // First pass: the listener panics. `notify` contains it per-listener
    // (complete delivery), restores `notifying` via the NotifyGuard, THEN
    // re-raises the first payload — so the panic DOES escape the push (never
    // swallowed), but only after the flag reset ran.
    let model_for_panic = Rc::clone(&model);
    let result = catch_unwind(AssertUnwindSafe(move || {
        model_for_panic.push(1);
    }));
    assert!(
        result.is_err(),
        "the listener panic is re-raised after delivery — it escapes the push, not swallowed"
    );
    assert!(fired_once.get(), "the panicking listener really fired");

    // Drop the panicking listener so the next pass is clean.
    drop(boom);

    // A fresh recorder + a later push: if the flag were stuck `true`, this would
    // (in debug) panic "re-entrant" even though we are NOT re-entrant. A clean
    // delivery proves the reset.
    let log: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let log_in = Rc::clone(&log);
    let _ok = model.subscribe(move |c: &ListChange| {
        log_in.borrow_mut().push(c.clone());
    });
    model.push(2);
    assert_eq!(
        *log.borrow(),
        vec![ListChange::Inserted { start: 1, len: 1 }],
        "after a panicking pass, later notifications still deliver (flag reset)"
    );
}

// ===========================================================================
// 5. QUEUE-AND-DELIVER — the re-entrant notification is queued and delivered
//    after the outer pass (no panic, no drop); a later change still delivers.
//    (A5-04 / Y8 — supersedes the former release-drop contract.)
// ===========================================================================

#[test]
fn cov_reentrant_notification_queued_and_delivered() {
    let model = SharedVec::new();

    // A spy counting how many times a SECOND recorder fires. The first listener
    // re-enters once; the recursive change is QUEUED and delivered after the
    // outer pass, so the recorder fires for BOTH the outer change and the queued
    // re-entrant change.
    let recorder_fires = Rc::new(Cell::new(0usize));

    let reenter = model.clone();
    let did_reenter = Rc::new(Cell::new(false));
    let did_reenter_in = Rc::clone(&did_reenter);
    let _reentrant = model.subscribe(move |_c: &ListChange| {
        if !did_reenter_in.get() {
            did_reenter_in.set(true);
            reenter.0.push(0); // queued, delivered after the outer pass
        }
    });

    let recorder_fires_in = Rc::clone(&recorder_fires);
    let _recorder = model.subscribe(move |_c: &ListChange| {
        recorder_fires_in.set(recorder_fires_in.get() + 1);
    });

    model.0.push(1); // outer pass; first listener re-enters once (queued)

    // The recorder fired for the outer change AND the queued re-entrant change.
    assert_eq!(
        recorder_fires.get(),
        2,
        "the recursive notification is delivered after the outer pass (outer + queued re-entrant)"
    );
    assert_eq!(
        model.len(),
        2,
        "both the outer and the re-entrant push landed"
    );

    // A later, clean change still delivers (the flag was reset).
    model.0.push(2);
    assert_eq!(
        recorder_fires.get(),
        3,
        "later notifications still deliver (flag reset)"
    );
}
