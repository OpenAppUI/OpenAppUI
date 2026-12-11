//! WITNESS — `Event<T>` re-entrant fire (contract 4).
//!
//! A `fire` from **inside a handler** is **queued, never recursive**: the
//! re-fired payload is delivered on a LATER flush round, after the current
//! handler has returned. An **unconditional** self-fire is a genuine cycle and
//! trips the flush iteration cap — quarantined + reported exactly as a runaway
//! effect is (debug: `flush()` panics with the cycle report).
//!
//! Observable: an ordered transcript that brackets each handler invocation with
//! `start:N` / `end:N`. Non-recursive delivery means `end:1` precedes
//! `start:2` — an interleaving `start:1, start:2, ...` would be recursion.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{Event, SignalRuntime, SignalScope};

use crate::common::on_main;

type Log = Rc<RefCell<Vec<String>>>;

#[test]
fn reentrant_fire_is_queued_after_the_current_handler_not_recursive() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<u32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            let _sub = {
                let log = Rc::clone(&log);
                let ev2 = ev.clone();
                ev.subscribe(move |n: &u32| {
                    log.borrow_mut().push(format!("start:{n}"));
                    if *n < 3 {
                        // Re-fire from inside the handler. Must NOT recurse:
                        // this handler finishes before the next one begins.
                        ev2.fire(n + 1);
                    }
                    log.borrow_mut().push(format!("end:{n}"));
                })
            };

            ev.fire(1);
            // A SINGLE flush drives the whole queued cascade to quiescence.
            SignalRuntime::flush();

            assert_eq!(
                *log.borrow(),
                vec![
                    "start:1".to_string(),
                    "end:1".to_string(),
                    "start:2".to_string(),
                    "end:2".to_string(),
                    "start:3".to_string(),
                    "end:3".to_string(),
                ],
                "each handler must complete before the queued re-fire's handler starts"
            );
        });
    });
}

/// The per-subscriber GUARANTEE under a re-entrant fire: every subscriber that
/// was live when a payload was fired receives it **exactly once, in fire
/// order**. (Cross-subscriber *simultaneity* is deliberately NOT guaranteed —
/// a re-fire from A's handler lands in a not-yet-run subscriber's inbox this
/// round but in A's own freshly-drained inbox next round, so the same payload
/// may reach different subscribers on different flush rounds. Nothing relies on
/// simultaneity; the exactly-once + fire-order projection is the contract.)
#[test]
fn reentrant_fire_delivers_to_every_subscriber_exactly_once_in_fire_order() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<u32>::new();
            let a_seen: Log = Rc::new(RefCell::new(Vec::new()));
            let b_seen: Log = Rc::new(RefCell::new(Vec::new()));

            // A re-fires once (on payload 0); B only records.
            let _a = {
                let a_seen = Rc::clone(&a_seen);
                let ev2 = ev.clone();
                ev.subscribe(move |n: &u32| {
                    a_seen.borrow_mut().push(format!("{n}"));
                    if *n == 0 {
                        ev2.fire(1);
                    }
                })
            };
            let _b = {
                let b_seen = Rc::clone(&b_seen);
                ev.subscribe(move |n: &u32| b_seen.borrow_mut().push(format!("{n}")))
            };

            ev.fire(0);
            SignalRuntime::flush();

            // Each subscriber saw BOTH payloads, once each, in fire order —
            // regardless of which round carried which.
            assert_eq!(*a_seen.borrow(), vec!["0".to_string(), "1".to_string()]);
            assert_eq!(*b_seen.borrow(), vec!["0".to_string(), "1".to_string()]);
        });
    });
}

/// An unconditional self-fire is a real cycle: the subscriber effect re-runs
/// past the flush iteration cap and is reported (debug: `flush()` panics with
/// the cycle report). Debug-only — the release arm downgrades to a
/// sink-less `log::error!` with no host-observable signal, matching every
/// other runaway-cycle witness in the crate.
#[cfg(debug_assertions)]
#[test]
fn unconditional_self_fire_trips_the_iteration_cap_and_is_reported() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<()>::new();
            let ev2 = ev.clone();
            let _sub = ev.subscribe(move |_: &()| {
                // Always re-fire — an unbounded cascade.
                ev2.fire(());
            });

            ev.fire(());
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::flush));
            assert!(
                outcome.is_err(),
                "an unconditional self-firing event must trip the cap and be reported"
            );

            // The runtime stays usable: a fresh, non-cyclic event delivers.
            let quiet = Event::<i32>::new();
            let hit = Rc::new(RefCell::new(0));
            let _q = {
                let hit = Rc::clone(&hit);
                quiet.subscribe(move |n: &i32| *hit.borrow_mut() += *n)
            };
            quiet.fire(4);
            SignalRuntime::flush();
            assert_eq!(
                *hit.borrow(),
                4,
                "runtime must remain usable after the cap trip"
            );
        });
    });
}
