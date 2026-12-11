//! Card **Y8** / finding **A5-04** — edge witnesses for the queue-and-deliver
//! re-entrant-notification contract and its HARD depth cap.
//!
//! The acceptance witness (`a5_04_reentrant_notify_release_proxy_chain_desync`)
//! pins the core: a re-entrant base mutation is delivered through a proxy chain
//! instead of being silently dropped. These edge arms pin the corners the card
//! calls out:
//!
//!   A. **A chain of THREE proxies** sees every base mutation — including a
//!      re-entrant one — in FIFO order (a recorder on the terminal of a
//!      `VecModel → Mapped → Mapped → Mapped` stack).
//!   B. **A bounded cascade** — a re-entrant push that itself triggers a
//!      re-entrant push (which triggers another) — is delivered in order and
//!      terminates.
//!   C. **The hard depth cap PANICS** (debug AND release) on unbounded
//!      recursion: a listener that re-mutates on EVERY delivery is halted by the
//!      `MAX_REENTRANT_DELIVERIES` cap with a `"re-entrant"` panic, rather than
//!      silently dropping the excess (a silent drop is the A5-04 data loss).
//!
//! Profile-independent: queue-and-deliver and the cap panic behave identically
//! in debug and release. The suite is run under `--release` too (the original
//! A5-04 bug was release-only).

use openapp_model::ModelChannels;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, MappedListModel, VecModel};

/// A. A re-entrant base push is delivered through a chain of THREE proxies, in
/// FIFO order: a recorder on the terminal of a `VecModel → Mapped → Mapped →
/// Mapped` stack sees BOTH the outer push and the queued re-entrant push, and
/// the terminal materializes both projected rows.
#[test]
fn three_proxy_chain_delivers_the_reentrant_base_mutation_in_order() {
    let base: Rc<VecModel<i32>> = Rc::new(VecModel::from(Vec::new()));
    // Three stacked proxies. `Rc<VecModel>: ListModel`, so the first Mapped
    // observes the shared base; the next two stack on top — a 3-proxy chain.
    let m1 = MappedListModel::new(Rc::clone(&base), |x: &i32| x + 1);
    let m2 = MappedListModel::new(m1, |x: &i32| x * 2);
    let m3 = MappedListModel::new(m2, |x: &i32| x.to_string());

    // Recorder on the TERMINAL of the chain.
    let seen: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let seen_in = Rc::clone(&seen);
    let _rec = m3.subscribe(move |c: &ListChange| {
        seen_in.borrow_mut().push(c.clone());
    });

    // Agent on the base: re-enter ONCE (bounded) with a second base push.
    let did = Rc::new(Cell::new(false));
    let base_for_agent = Rc::clone(&base);
    let did_in = Rc::clone(&did);
    let _agent = base.subscribe(move |_c: &ListChange| {
        if !did_in.replace(true) {
            base_for_agent.push(20); // re-entrant — queued on base, delivered after the pass
        }
    });

    base.push(10); // outer push → index 0; queued re-entrant push(20) → index 1

    assert_eq!(
        *seen.borrow(),
        vec![
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: 1, len: 1 },
        ],
        "the terminal of a 3-proxy chain receives BOTH the outer and the queued re-entrant \
         change, in FIFO order (a dropped re-entrant notify would leave only the first)"
    );
    // base [10,20] → +1 [11,21] → *2 [22,42] → to_string ["22","42"].
    assert_eq!(
        m3.len(),
        2,
        "both rows are visible through the 3-proxy chain"
    );
    assert_eq!(m3.item(0), Some("22".to_string()));
    assert_eq!(m3.item(1), Some("42".to_string()));
}

/// B. A bounded cascade: a re-entrant push that itself triggers a re-entrant
/// push (which triggers one more) is delivered FIFO and terminates. The listener
/// pushes `v + 1` whenever it observes a value `v < 3`, so the cascade is
/// 0 → 1 → 2 → 3 and stops. Every step is delivered in order.
#[test]
fn bounded_reentrant_cascade_is_delivered_in_order_and_terminates() {
    let base: Rc<VecModel<i32>> = Rc::new(VecModel::from(Vec::new()));

    let seen: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let seen_in = Rc::clone(&seen);
    let base_for_agent = Rc::clone(&base);
    let _agent = base.subscribe(move |c: &ListChange| {
        seen_in.borrow_mut().push(c.clone());
        if let ListChange::Inserted { start, .. } = c {
            if let Some(v) = base_for_agent.item(*start) {
                if v < 3 {
                    // Each delivery of a value < 3 enqueues the next — a
                    // re-entrant push that itself triggers a re-entrant push.
                    base_for_agent.push(v + 1);
                }
            }
        }
    });

    base.push(0); // kicks the cascade 0 → 1 → 2 → 3

    assert_eq!(
        *seen.borrow(),
        vec![
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: 1, len: 1 },
            ListChange::Inserted { start: 2, len: 1 },
            ListChange::Inserted { start: 3, len: 1 },
        ],
        "the bounded cascade is delivered FIFO, each step after the previous one completes"
    );
    assert_eq!(
        (0..base.len())
            .map(|i| base.item(i).unwrap())
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3],
        "every cascade step landed in the base, in order"
    );
}

/// C. The hard depth cap PANICS (debug AND release) on unbounded recursion: a
/// listener that re-mutates on EVERY delivery would loop forever; the
/// `MAX_REENTRANT_DELIVERIES` cap halts it with a `"re-entrant"` panic instead
/// of silently dropping the excess. `#[should_panic]` — profile-independent (the
/// suite is also run under `--release`).
#[test]
#[should_panic(expected = "re-entrant")]
fn runaway_reentrant_recursion_trips_the_hard_depth_cap() {
    let base: Rc<VecModel<i32>> = Rc::new(VecModel::from(Vec::new()));

    // Unconditional re-entry: every delivery enqueues another push, forever.
    let base_for_agent = Rc::clone(&base);
    let _agent = base.subscribe(move |_c: &ListChange| {
        base_for_agent.push(0);
    });

    // The outer pass delivers the cap's worth of re-entrant events, then panics
    // rather than looping unboundedly or dropping the remainder silently.
    base.push(0);
}
