//! ADVERSARY GREEN CONTROLS (CARD Z0-ADV / A6-15) — the invariants the break
//! pass tried to topple and could NOT. Each is a genuine break hypothesis that
//! HELD; pinning them here fences a patcher fixing the ordering break
//! (`event_order_churn`) so a fix cannot silently regress the mid-flush
//! mutation, subscribe-during-flush, cross-event, teardown, or leak paths.
//!
//! Hypotheses probed and refuted here:
//!   * subscribe from INSIDE a handler (graph mutation mid-flush) — safe; the
//!     newcomer skips the in-flight fire and joins the next one.
//!   * drop a sibling `EventSubscription` from inside a handler, in BOTH slot orders
//!     (sibling already run / sibling not yet run) — no `RefCell` re-borrow
//!     panic, no use-after-dispose; a not-yet-run victim's payload is silently
//!     dropped (correct: it unsubscribed before delivery).
//!   * dispose a DIRTY-and-pending subscriber before the delivering flush — its
//!     payload is not delivered and the armed wake is cleared.
//!   * re-entrant fire across TWO events (A -> B -> A) — delivers correctly and
//!     terminates (no spurious iteration-cap trip).
//!   * a subscriber that captures a clone of its OWN event handle — no
//!     reference cycle / leak once its scope drops.
//!
//! Observable throughout: ordered transcripts, `subscriber_count()`, the live
//! `signal_count`/`effect_count` accessors, and `has_pending()` — real runtime
//! observables, never `is_ok`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_signals::{Event, EventSubscription, SignalRuntime, SignalScope};

use crate::common::on_main;

type Log = Rc<RefCell<Vec<String>>>;

/// HELD: subscribing from inside a running handler (mutating the graph during
/// the flush) is safe. The subscriber added mid-flush does NOT receive the fire
/// that was already in flight, and DOES receive the next one. The graph is
/// intact (`subscriber_count` reflects the addition).
#[test]
fn subscribe_from_inside_a_handler_is_safe_and_skips_the_inflight_fire() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<i32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));
            // The mid-flight subscription must be kept alive somewhere.
            let held: Rc<RefCell<Vec<EventSubscription>>> = Rc::new(RefCell::new(Vec::new()));

            let _a = {
                let log = Rc::clone(&log);
                let ev2 = ev.clone();
                let held = Rc::clone(&held);
                ev.subscribe(move |n: &i32| {
                    log.borrow_mut().push(format!("A:{n}"));
                    if *n == 1 {
                        let log2 = Rc::clone(&log);
                        let s = ev2
                            .subscribe(move |m: &i32| log2.borrow_mut().push(format!("LATE:{m}")));
                        held.borrow_mut().push(s);
                    }
                })
            };

            ev.fire(1);
            SignalRuntime::flush();
            assert_eq!(
                *log.borrow(),
                vec!["A:1".to_string()],
                "a subscriber added inside the handler must not receive the in-flight fire"
            );
            assert_eq!(
                ev.subscriber_count(),
                2,
                "the mid-flush subscription is live"
            );

            ev.fire(2);
            SignalRuntime::flush();
            assert_eq!(
                *log.borrow(),
                vec!["A:1".to_string(), "A:2".to_string(), "LATE:2".to_string()],
                "the mid-flush subscriber receives the NEXT fire"
            );
        });
    });
}

/// HELD: a handler that drops an ALREADY-RUN sibling's `EventSubscription` is safe
/// (the sibling delivered first, then is unsubscribed with no re-borrow panic).
#[test]
fn dropping_an_already_run_sibling_from_a_handler_is_safe() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<i32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));
            let victim: Rc<RefCell<Option<EventSubscription>>> = Rc::new(RefCell::new(None));

            // Victim registers FIRST (runs first), killer SECOND.
            {
                let log = Rc::clone(&log);
                *victim.borrow_mut() =
                    Some(ev.subscribe(move |n: &i32| log.borrow_mut().push(format!("V:{n}"))));
            }
            let _killer = {
                let log = Rc::clone(&log);
                let victim = Rc::clone(&victim);
                ev.subscribe(move |n: &i32| {
                    log.borrow_mut().push(format!("K:{n}"));
                    *victim.borrow_mut() = None; // sibling already ran this flush
                })
            };

            ev.fire(1);
            SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec!["V:1".to_string(), "K:1".to_string()]);
            assert_eq!(ev.subscriber_count(), 1, "the victim was unsubscribed");
        });
    });
}

/// HELD: a handler that drops a NOT-YET-RUN sibling's `EventSubscription` is safe —
/// no use-after-dispose when the flush would have reached the victim's slot,
/// and the victim's queued payload is silently dropped (it unsubscribed before
/// the delivering flush reached it). The process survives; the runtime stays
/// usable.
#[test]
fn dropping_a_not_yet_run_sibling_from_a_handler_is_safe() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<i32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));
            let victim: Rc<RefCell<Option<EventSubscription>>> = Rc::new(RefCell::new(None));

            // Killer registers FIRST (runs first), victim SECOND (not yet run).
            let _killer = {
                let log = Rc::clone(&log);
                let victim = Rc::clone(&victim);
                ev.subscribe(move |n: &i32| {
                    log.borrow_mut().push(format!("K:{n}"));
                    *victim.borrow_mut() = None; // sibling has NOT run yet
                })
            };
            {
                let log = Rc::clone(&log);
                *victim.borrow_mut() =
                    Some(ev.subscribe(move |n: &i32| log.borrow_mut().push(format!("V:{n}"))));
            }

            ev.fire(1);
            SignalRuntime::flush(); // must not panic / use-after-dispose

            assert_eq!(
                *log.borrow(),
                vec!["K:1".to_string()],
                "a sibling dropped before it ran must not deliver"
            );
            assert_eq!(ev.subscriber_count(), 1, "only the killer remains");

            // Runtime remains usable: a fresh fire to the killer still lands.
            ev.fire(2);
            SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec!["K:1".to_string(), "K:2".to_string()]);
        });
    });
}

/// HELD: firing, then disposing the (now dirty + pending) subscription BEFORE
/// the delivering flush, delivers nothing and clears the armed wake — no
/// stale-effect run.
#[test]
fn disposing_a_dirty_subscription_before_flush_delivers_nothing_and_clears_the_wake() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<i32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            let sub = {
                let log = Rc::clone(&log);
                ev.subscribe(move |n: &i32| log.borrow_mut().push(format!("D:{n}")))
            };

            ev.fire(1);
            assert!(SignalRuntime::has_pending(), "fire armed the wake");

            drop(sub); // dispose the dirty, pending subscriber before flush

            SignalRuntime::flush();
            assert!(
                log.borrow().is_empty(),
                "a disposed subscriber must not deliver, even when dirty+pending"
            );
            assert!(
                !SignalRuntime::has_pending(),
                "the flush cleared the armed wake"
            );
        });
    });
}

/// HELD: re-entrant fire across two distinct events (A's handler fires B,
/// B's handler fires A) delivers correctly and terminates — the queued,
/// never-recursive discipline extends across events with no spurious
/// iteration-cap trip.
#[test]
fn cross_event_reentrancy_delivers_and_terminates() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Event::<u32>::new();
            let b = Event::<u32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            let _sa = {
                let log = Rc::clone(&log);
                let b2 = b.clone();
                a.subscribe(move |n: &u32| {
                    log.borrow_mut().push(format!("a:{n}"));
                    if *n < 3 {
                        b2.fire(n + 1);
                    }
                })
            };
            let _sb = {
                let log = Rc::clone(&log);
                let a2 = a.clone();
                b.subscribe(move |n: &u32| {
                    log.borrow_mut().push(format!("b:{n}"));
                    a2.fire(n + 1);
                })
            };

            a.fire(1);
            SignalRuntime::flush(); // must terminate, no cap trip

            assert_eq!(
                *log.borrow(),
                vec!["a:1".to_string(), "b:2".to_string(), "a:3".to_string()],
                "A(1) -> B(2) -> A(3); A(3) stops the chain"
            );
        });
    });
}

/// HELD: a subscriber whose closure captures a clone of its OWN event handle is
/// not a reference cycle — once its owning scope drops, the effect (and its
/// captured event clone) drop, and both the backing signal node and the
/// subscriber effect cell return to baseline.
#[test]
fn a_self_capturing_subscriber_does_not_leak() {
    on_main(|| {
        let host = SignalScope::new();
        host.run(|| {
            SignalRuntime::flush();
            SignalRuntime::drain_graveyard();
            let base_signals = SignalRuntime::signal_count();
            let base_effects = SignalRuntime::effect_count();

            {
                let inner = SignalScope::new();
                inner.run(|| {
                    let ev = Event::<i32>::new();
                    let ev2 = ev.clone(); // captured by the handler below
                    let hits = Rc::new(Cell::new(0usize));
                    let hits2 = Rc::clone(&hits);
                    ev.listen(move |_n: &i32| {
                        // Touch the captured self-handle so it is genuinely held.
                        hits2.set(hits2.get() + ev2.subscriber_count());
                    });
                    ev.fire(1);
                });
                SignalRuntime::flush();
                drop(inner);
            }
            SignalRuntime::flush();
            SignalRuntime::drain_graveyard();

            assert_eq!(
                SignalRuntime::signal_count(),
                base_signals,
                "the self-capturing subscriber's backing signal node was reclaimed"
            );
            assert_eq!(
                SignalRuntime::effect_count(),
                base_effects,
                "the self-capturing subscriber effect cell was reclaimed"
            );
        });
    });
}
