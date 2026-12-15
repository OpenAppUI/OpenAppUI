//! ADVERSARY WITNESS (CARD Z0-ADV / A6-15) — `Event<T>` **broadcast order
//! violates its documented registration-order contract under subscriber
//! churn**.
//!
//! Contract 2 (the module rustdoc of `src/event.rs`, and the `subs` field
//! comment "in registration order — the broadcast order") promises: a `fire`
//! reaches every live subscriber **in registration order**. The pristine case
//! honours it (see the GREEN control at the bottom, and
//! `event_delivery::broadcast_reaches_every_live_subscriber_in_registration_order`).
//!
//! It does NOT hold once any non-last subscriber is dropped and a new one is
//! added. Root cause: delivery order is not driven by the `subs` Vec at all —
//! each subscriber is an independent `effect`, and the flush runs the dirty
//! effects in the signal runtime's **effect-slot order**. `subs` only governs
//! which *inbox* is filled first, and an inbox's fill position has no bearing on
//! when its owning effect runs. When a middle/early subscriber is dropped its
//! effect slot is freed; the next `subscribe` re-uses that freed slot
//! (slotmap free-list reuse) and is therefore delivered in the *dropped*
//! subscriber's old position — not at the end, where it registered. The
//! observable delivery order is neither registration order nor even stable
//! across process history (it depends on the global free-list state).
//!
//! These two tests pin the pure invariant — **delivery order == registration
//! order of the currently-live subscribers** — so a real fix (route delivery
//! through the ordered `subs` list, not through N independent effect slots)
//! greens them, while no band-aid on the decorative `subs` ordering can. They
//! are RED on the Z0 tree for exactly this reason.
//!
//! Observable: an ordered `Rc<RefCell<Vec<String>>>` transcript — a real
//! delivery order, never a bool/count proxy. nextest is process-per-test, so
//! each body starts from a pristine signal graph; the churn below is therefore
//! deterministic within its own process.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{Event, EventSubscription, SignalRuntime, SignalScope};

use crate::common::on_main;

type Log = Rc<RefCell<Vec<String>>>;

/// Subscribe a named handler that appends `"<name>:<payload>"` to `log`.
fn labelled(name: &'static str, log: &Log, ev: &Event<char>) -> EventSubscription {
    let log = Rc::clone(log);
    ev.subscribe(move |c: &char| log.borrow_mut().push(format!("{name}:{c}")))
}

/// CONFIRMED BREAK (primary). Drop a MIDDLE subscriber, add a fresh one: the
/// newcomer registered LAST, so registration order of live subscribers is
/// `[A, B, D, E, F]`. It is instead delivered in the dropped subscriber's freed
/// slot (3rd), yielding `[A, B, F, D, E]` on the Z0 tree.
#[test]
fn broadcast_order_follows_registration_after_middle_subscriber_churn() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<char>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            let a = labelled("A", &log, &ev);
            let b = labelled("B", &log, &ev);
            let c = labelled("C", &log, &ev); // will be dropped -> frees its slot
            let d = labelled("D", &log, &ev);
            let e = labelled("E", &log, &ev);

            drop(c);
            let f = labelled("F", &log, &ev); // registers LAST

            ev.fire('*');
            SignalRuntime::flush();

            // Registration order of the live subscribers, in the order their
            // `subscribe` calls returned: A, B, D, E, then F (added last).
            let registration_order = vec![
                "A:*".to_string(),
                "B:*".to_string(),
                "D:*".to_string(),
                "E:*".to_string(),
                "F:*".to_string(),
            ];
            assert_eq!(
                *log.borrow(),
                registration_order,
                "CONFIRMED BREAK (A6-15 / Z0-ADV): Event delivery order must equal \
                 registration order of live subscribers (contract 2, `subs` field \
                 comment). After a middle subscriber is dropped and a new one added, \
                 the newcomer inherits the freed effect slot and is delivered out of \
                 registration order. Delivery is governed by effect-slot order, not \
                 the `subs` list."
            );

            drop((a, b, d, e, f));
        });
    });
}

/// CONFIRMED BREAK (starker variant). Drop the FIRST subscriber, add a fresh
/// one: registration order of live subscribers is `[B, C, D]`, but the newcomer
/// D inherits A's freed slot 0 and is delivered FIRST — `[D, B, C]` on the Z0
/// tree. A second, slot-position-independent demonstrator so the break cannot
/// be band-aided for one specific churn pattern.
#[test]
fn broadcast_order_follows_registration_after_first_subscriber_churn() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<char>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            let a = labelled("A", &log, &ev); // will be dropped -> frees slot 0
            let b = labelled("B", &log, &ev);
            let c = labelled("C", &log, &ev);

            drop(a);
            let d = labelled("D", &log, &ev); // registers LAST

            ev.fire('*');
            SignalRuntime::flush();

            let registration_order = vec!["B:*".to_string(), "C:*".to_string(), "D:*".to_string()];
            assert_eq!(
                *log.borrow(),
                registration_order,
                "CONFIRMED BREAK (A6-15 / Z0-ADV): after the first subscriber is \
                 dropped, a newly-added subscriber inherits its freed slot and is \
                 delivered FIRST instead of last — delivery order must equal \
                 registration order (contract 2)."
            );

            drop((b, c, d));
        });
    });
}

/// GREEN CONTROL — the invariant that HOLDS: on a **pristine** subscriber set
/// (no drop/re-add), delivery IS in registration order. This proves the two
/// RED tests above pin a real regression from churn, not a spurious ordering
/// expectation, and a correct fix must keep this green.
#[test]
fn pristine_broadcast_is_registration_order() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<char>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            let mut subs = Vec::new();
            for name in ["A", "B", "C", "D", "E", "F"] {
                subs.push(labelled(name, &log, &ev));
            }

            ev.fire('*');
            SignalRuntime::flush();

            assert_eq!(
                *log.borrow(),
                vec![
                    "A:*".to_string(),
                    "B:*".to_string(),
                    "C:*".to_string(),
                    "D:*".to_string(),
                    "E:*".to_string(),
                    "F:*".to_string(),
                ],
                "a pristine subscriber set must deliver in registration order"
            );
        });
    });
}

/// EDGE ARM (Z0-PATCH) — the fix generalizes past the two single-churn
/// patterns above: under a HEAVY churn (several non-adjacent middles dropped,
/// several fresh subscribers added, then the first dropped and another added)
/// delivery is STILL the registration order of the live subscribers. This
/// deeply exercises slotmap free-list reuse — the exact mechanism the Z0 tree
/// scrambled — so it band-aid-proofs the ordered-`subs` walk against any churn
/// shape, not just "drop one, add one".
#[test]
fn broadcast_order_survives_heavy_multi_drop_multi_add_churn() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<char>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            // Register A..=G.
            let a = labelled("A", &log, &ev);
            let b = labelled("B", &log, &ev);
            let c = labelled("C", &log, &ev);
            let d = labelled("D", &log, &ev);
            let e = labelled("E", &log, &ev);
            let f = labelled("F", &log, &ev);
            let g = labelled("G", &log, &ev);

            // Drop two NON-ADJACENT middles -> two freed slots on the free list.
            drop(c);
            drop(e);
            // Two newcomers register LAST (buggy design: they inherit the freed
            // middle slots and deliver out of order).
            let h = labelled("H", &log, &ev);
            let i = labelled("I", &log, &ev);
            // Drop the FIRST -> freed slot 0, then one more newcomer LAST.
            drop(a);
            let j = labelled("J", &log, &ev);

            ev.fire('*');
            SignalRuntime::flush();

            // Live subscribers, in the order their `subscribe` calls returned:
            // B, D, F, G (survivors, registration order), then H, I, J (added
            // last, in add order).
            assert_eq!(
                *log.borrow(),
                vec![
                    "B:*".to_string(),
                    "D:*".to_string(),
                    "F:*".to_string(),
                    "G:*".to_string(),
                    "H:*".to_string(),
                    "I:*".to_string(),
                    "J:*".to_string(),
                ],
                "delivery must equal registration order of live subscribers under \
                 any churn shape, not only the single drop/add cases (Z0-PATCH edge)"
            );

            drop((b, d, f, g, h, i, j));
        });
    });
}
