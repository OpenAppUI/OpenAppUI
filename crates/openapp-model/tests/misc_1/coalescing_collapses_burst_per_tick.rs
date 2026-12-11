//! WITNESS — `CoalescingListModel<M>` collapses a burst of inner mutations into
//! **one** downstream notification per tick (`flush`), retiring the
//! `vec_model.rs:10` "coalescing is a v0.2 proxy concern (DD2)" deferral.
//!
//! Card: change-coalescing proxy.
//!
//! # Contract (band-aid-immune, AP#15)
//!
//! The proxy BUFFERS every inner `ListChange` (it does NOT re-emit synchronously)
//! and defers notification to `flush()` — the explicit tick boundary (openapp-
//! model is pure std, no ambient frame loop, DD2). On `flush`:
//!   - **empty tick** (nothing buffered) → emit NOTHING;
//!   - **single change** in the tick → emit it VERBATIM (no precision lost);
//!   - **burst of ≥2 changes** → collapse to EXACTLY ONE `Reset` (views rebuild;
//!     the conservative always-correct summary, the same downgrade Filtered /
//!     Sorted use for a change they cannot patch incrementally).
//!
//! Reads are ALWAYS live: `len()`/`item()` pass straight through to the inner, so
//! a view that reads mid-burst sees current data — only the *notification* is
//! deferred to the tick.
//!
//! The observable is the real `subscribe`d capture buffer (a count + the exact
//! captured changes), threaded through the genuine notify path — NOT a bool, NOT
//! a return value.
//!
//! # Wrong-fixes this catches
//!   - **No coalescing** (forward each inner change synchronously): a burst of N
//!     writes yields N downstream notifications, not 1 → the count assertion
//!     fails.
//!   - **Swallow everything** (never emit on flush): 0 notifications → fails.
//!   - **Always-Reset even for a lone change**: the single-change verbatim
//!     assertion fails (it would be a `Reset`, not the exact `Inserted`).
//!   - **Emit on an empty tick**: the empty-flush assertion fails.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{CoalescingListModel, ListChange, ListModel, Subscription, VecModel};

/// Subscribe a capture buffer to the coalescer.
fn capture(c: &CoalescingListModel<VecModel<i32>>) -> (Rc<RefCell<Vec<ListChange>>>, Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = c.subscribe(move |ch: &ListChange| {
        buf_in.borrow_mut().push(ch.clone());
    });
    (buf, sub)
}

#[test]
fn burst_of_writes_collapses_to_one_reset_per_flush() {
    let inner = Rc::new(VecModel::from(vec![1, 2, 3]));
    let coalescer = CoalescingListModel::new(Rc::clone(&inner));
    let (buf, _sub) = capture(&coalescer);

    // Fire a BURST of five inner mutations WITHOUT flushing.
    inner.push(4);
    inner.push(5);
    inner.insert(0, 0);
    inner.update(1, 99);
    inner.remove(2);

    // Deferred: nothing has been delivered downstream yet — the changes are
    // buffered, awaiting the tick.
    assert!(
        buf.borrow().is_empty(),
        "a coalescing proxy defers notification: NO downstream change before flush"
    );

    // But reads are LIVE — the data already reflects the burst.
    assert_eq!(
        (0..coalescer.len())
            .map(|i| coalescer.item(i).unwrap())
            .collect::<Vec<_>>(),
        {
            // shadow: [1,2,3] -push4-> [1,2,3,4] -push5-> [1,2,3,4,5]
            //         -insert(0,0)-> [0,1,2,3,4,5] -update(1,99)-> [0,99,2,3,4,5]
            //         -remove(2)-> [0,99,3,4,5]
            vec![0, 99, 3, 4, 5]
        },
        "reads pass through live even while notifications are buffered"
    );

    // The tick: exactly ONE downstream notification, and it is a single Reset.
    coalescer.flush();
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "a burst of ≥2 mutations coalesces into EXACTLY ONE downstream Reset per tick"
    );

    // A second flush with nothing pending emits nothing (idempotent tick).
    coalescer.flush();
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "flush on an empty tick is a no-op (buffer unchanged)"
    );
}

#[test]
fn n_rapid_writes_yield_exactly_one_notification() {
    // The headline invariant, isolated: N rapid writes → 1 notification per tick,
    // for several N. Without coalescing this would be N.
    for n in [2usize, 3, 10, 50] {
        let inner = Rc::new(VecModel::<i32>::default());
        let coalescer = CoalescingListModel::new(Rc::clone(&inner));
        let (buf, _sub) = capture(&coalescer);

        for k in 0..n {
            inner.push(k as i32);
        }
        assert!(buf.borrow().is_empty(), "no notification mid-burst (n={n})");

        coalescer.flush();
        assert_eq!(
            buf.borrow().len(),
            1,
            "n={n} rapid writes must coalesce into exactly ONE downstream \
             notification per tick (got {})",
            buf.borrow().len()
        );
    }
}

#[test]
fn single_change_in_a_tick_forwards_verbatim() {
    // A lone mutation per tick is NOT downgraded to Reset — it forwards with full
    // precision, so a view can still patch incrementally when only one thing
    // changed.
    let inner = Rc::new(VecModel::from(vec![10, 20]));
    let coalescer = CoalescingListModel::new(Rc::clone(&inner));
    let (buf, _sub) = capture(&coalescer);

    inner.push(30); // one change this tick
    coalescer.flush();
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 2, len: 1 }],
        "a single buffered change forwards VERBATIM (not downgraded to Reset)"
    );

    // Next tick, a lone Moved forwards verbatim too (proves it isn't Inserted-
    // specific and that Moved flows through the coalescer).
    inner.move_item(0, 2); // [20,30,10]
    coalescer.flush();
    assert_eq!(
        buf.borrow()[1],
        ListChange::Moved {
            from: 0,
            to: 2,
            len: 1
        },
        "a lone Moved forwards verbatim through the coalescer"
    );
    assert_eq!(buf.borrow().len(), 2, "one notification per non-empty tick");
}

#[test]
fn empty_tick_emits_nothing() {
    let inner = Rc::new(VecModel::from(vec![1, 2, 3]));
    let coalescer = CoalescingListModel::new(Rc::clone(&inner));
    let (buf, _sub) = capture(&coalescer);

    coalescer.flush(); // no mutations happened
    assert!(
        buf.borrow().is_empty(),
        "flush with an empty buffer emits nothing"
    );
}

#[test]
fn separate_ticks_each_deliver_once() {
    // Two bursts separated by a flush: each tick delivers exactly one
    // notification (the coalescer resets its buffer per tick).
    let inner = Rc::new(VecModel::<i32>::default());
    let coalescer = CoalescingListModel::new(Rc::clone(&inner));
    let (buf, _sub) = capture(&coalescer);

    inner.push(1);
    inner.push(2);
    coalescer.flush(); // tick 1 → 1 Reset

    inner.push(3);
    inner.push(4);
    inner.push(5);
    coalescer.flush(); // tick 2 → 1 Reset

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset, ListChange::Reset],
        "each tick delivers exactly one coalesced notification"
    );
}
