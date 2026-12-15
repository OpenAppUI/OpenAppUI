//! §3.6 MODEL TRAITS — subscription delivery-ordering + drop-immediacy
//! properties (the `Notifier`/`ListenerList` substrate, exercised through the
//! public `VecModel::subscribe` seam).
//!
//! BREADTH/ROBUSTNESS (NOT a RED gap-pin). The in-source substrate unit tests
//! pin individual lifecycle shapes (mid-pass subscribe, one-shot self-drop,
//! tombstone immediacy, deferred compaction). This file generalizes the two
//! load-bearing observable contracts to ARBITRARY listener counts + mutation
//! sequences:
//!
//!   1. **Registration-order, complete delivery** (`prop`): with N listeners
//!      subscribed in a known order, every emitted `ListChange` reaches every
//!      live listener, and the per-listener logs are IDENTICAL (same changes,
//!      same order) — registration order is the delivery order, and no listener
//!      misses or doubles a change.
//!   2. **Drop immediacy** (`prop`): dropping listener `k`'s `Subscription` at
//!      an arbitrary point stops its delivery from the very next mutation on,
//!      while every still-live listener keeps receiving — the dropped log
//!      freezes at its drop-point length; the live logs grow by exactly the
//!      post-drop emit count.
//!   3. **Live-count cardinality** (`prop`): the substrate's `listener_count`
//!      (read via `ListSubstrate`, the public __test-support driver) equals the
//!      number of un-dropped subscriptions at every step — independent of
//!      deferred compaction.
//!
//! Observables are the recorded change logs (`Rc<RefCell<Vec<ListChange>>>`) and
//! the live count — band-aid-immune `==` comparisons, never bools.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, Notifier, Subscription, VecModel};
use proptest::prelude::*;

/// One recording listener: its log + its live `Subscription` (held until the
/// test drops it). `Option` so a test can drop the subscription in place while
/// keeping the log readable.
struct Recorder {
    log: Rc<RefCell<Vec<ListChange>>>,
    sub: Option<Subscription>,
}

impl Recorder {
    /// Subscribe a recording listener to `model`.
    fn attach<M: ListModel>(model: &M) -> Self {
        let log: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
        let log_in = Rc::clone(&log);
        let sub = model.subscribe(move |c: &ListChange| {
            log_in.borrow_mut().push(c.clone());
        });
        Recorder {
            log,
            sub: Some(sub),
        }
    }

    fn changes(&self) -> Vec<ListChange> {
        self.log.borrow().clone()
    }

    fn len(&self) -> usize {
        self.log.borrow().len()
    }

    /// Tombstone this listener (drop its `Subscription`) without dropping the log.
    fn unsubscribe(&mut self) {
        self.sub = None;
    }
}

proptest! {
    /// Registration-order, complete delivery: N listeners (1..=8) all receive
    /// the identical change stream, in the same order, for an arbitrary sequence
    /// of pushes (each push emits one `Inserted`). The first listener's log is
    /// the reference; every other listener's log equals it.
    #[test]
    fn prop_all_listeners_receive_identical_ordered_stream(
        n in 1usize..=8,
        n_pushes in 0usize..30,
    ) {
        let model = VecModel::<i32>::default();
        let recorders: Vec<Recorder> = (0..n).map(|_| Recorder::attach(&model)).collect();

        for i in 0..n_pushes {
            model.push(i as i32);
        }

        let reference = recorders[0].changes();
        // The reference is exactly `n_pushes` `Inserted` changes in order.
        prop_assert_eq!(reference.len(), n_pushes);
        for (k, c) in reference.iter().enumerate() {
            prop_assert_eq!(c, &ListChange::Inserted { start: k, len: 1 });
        }
        // Every listener saw the SAME stream.
        for r in &recorders {
            prop_assert_eq!(r.changes(), reference.clone());
        }
    }

    /// Drop immediacy: with N listeners, drop listener `k`'s subscription after
    /// `pre` mutations; the dropped log freezes, while every live log keeps
    /// growing through `post` further mutations.
    #[test]
    fn prop_dropped_listener_freezes_others_keep_delivering(
        n in 2usize..=6,
        k in 0usize..6,
        pre in 0usize..15,
        post in 0usize..15,
    ) {
        let k = k % n; // valid index
        let model = VecModel::<i32>::default();
        let mut recorders: Vec<Recorder> = (0..n).map(|_| Recorder::attach(&model)).collect();

        for i in 0..pre {
            model.push(i as i32);
        }

        // Snapshot the dropped listener's log length at drop time.
        let frozen_len = recorders[k].len();
        recorders[k].unsubscribe();

        for i in 0..post {
            model.push((1000 + i) as i32);
        }

        // The dropped listener's log is frozen at its drop-point length.
        prop_assert_eq!(
            recorders[k].len(),
            frozen_len,
            "a dropped subscription must record nothing further"
        );

        // Every still-live listener received pre + post changes, in order.
        for (idx, r) in recorders.iter().enumerate() {
            if idx == k {
                continue;
            }
            prop_assert_eq!(r.len(), pre + post);
            let changes = r.changes();
            for (j, c) in changes.iter().enumerate().take(pre) {
                prop_assert_eq!(c, &ListChange::Inserted { start: j, len: 1 });
            }
        }
    }

    /// Live-count cardinality: `ListSubstrate::listener_count` reports exactly
    /// the number of un-dropped subscriptions at each step, regardless of
    /// deferred compaction. Subscribe N, drop an arbitrary subset, and assert
    /// the count both before and after a notify pass (which triggers
    /// compaction) — it never double-counts a tombstone nor under-counts a live.
    #[test]
    fn prop_live_count_tracks_undropped_subscriptions(
        n in 0usize..10,
        drop_mask in any::<u16>(),
    ) {
        let sub = Notifier::<ListChange>::new();
        let mut subs: Vec<Option<Subscription>> =
            (0..n).map(|_| Some(sub.subscribe(|_| {}))).collect();

        prop_assert_eq!(sub.listener_count(), n);

        // Drop the subset selected by the mask bits.
        let mut expected_live = n;
        for (i, slot) in subs.iter_mut().enumerate() {
            if (drop_mask >> (i % 16)) & 1 == 1 {
                *slot = None; // tombstone
                expected_live -= 1;
            }
        }

        // Live count drops immediately (before any compaction).
        prop_assert_eq!(sub.listener_count(), expected_live);

        // A notify pass compacts physically; the live count is unchanged.
        sub.notify(&ListChange::Inserted { start: 0, len: 1 });
        prop_assert_eq!(sub.listener_count(), expected_live);

        // Subscribing one more bumps the live count by exactly one.
        let extra = sub.subscribe(|_| {});
        prop_assert_eq!(sub.listener_count(), expected_live + 1);
        drop(extra);
        prop_assert_eq!(sub.listener_count(), expected_live);
    }
}

// ===========================================================================
// DETERMINISTIC EDGE: ordering across MIXED mutation kinds (not just pushes),
// so the delivery-order contract is pinned for Inserted/Removed/Updated/Removed
// (clear) interleaved, with two listeners proving identical streams.
// ===========================================================================

#[test]
fn cov_two_listeners_identical_stream_across_mixed_mutations() {
    let model = VecModel::from(vec![1, 2, 3]);
    let a = Recorder::attach(&model);
    let b = Recorder::attach(&model);

    model.push(4); //          Inserted{3,1}
    model.insert(0, 0); //     Inserted{0,1}
    model.update(2, 99); //    Updated{2,1}
    model.remove(1); //        Removed{1,1}
    model.clear(); //          Removed{0, live_len}

    let expected = vec![
        ListChange::Inserted { start: 3, len: 1 },
        ListChange::Inserted { start: 0, len: 1 },
        ListChange::Updated { start: 2, len: 1 },
        ListChange::Removed { start: 1, len: 1 },
        ListChange::Removed { start: 0, len: 4 },
    ];
    assert_eq!(a.changes(), expected);
    assert_eq!(
        b.changes(),
        expected,
        "both listeners see the identical stream"
    );
}
