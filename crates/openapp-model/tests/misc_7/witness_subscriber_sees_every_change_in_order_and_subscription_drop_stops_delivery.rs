//! W-02.1 WITNESS — a subscriber sees **every** change **in registration /
//! emit order**, and dropping the `Subscription` stops delivery.
//! Card: p5m-02 (docs/build/phase5.0-Model/p5m-02-listmodel-trait-and-listchange-core.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5 (W-02.1).
//!
//! Observable (band-aid-immune, AP#15) — two parts, both real captured state:
//!
//!   1. **Ordered captured-change `Vec`.** A subscriber registered through the
//!      genuine `ListModel::subscribe` seam — *before* any mutation — captures
//!      each delivered `&ListChange` (by `Clone`) into an
//!      `Rc<RefCell<Vec<ListChange>>>`. After `M` real mutations the buffer
//!      holds **exactly `M`** entries **in emit order**, asserted
//!      element-by-element against the exact `{start, len}` payloads. The
//!      observable is the captured-buffer count + ordered payloads, NOT a
//!      "got a callback" bool.
//!
//!   2. **Post-drop zero-delivery spy.** After the `Subscription` is dropped,
//!      **1000** further mutations push **ZERO** additional entries into the
//!      buffer (`buf.len()` is byte-for-byte unchanged from part 1). The
//!      observable is the spy buffer staying flat across 1000 post-drop
//!      mutations, NOT a subscriber-count proxy.
//!
//! Wrong-fixes this catches (per the card §4 is_red matrix):
//!   - **Out-of-order delivery** (registry not iterated in registration order)
//!     → the ordered-payload assertion fails.
//!   - **Dropped / duplicated change** (notify skips or double-fires a slot)
//!     → `buf.len() != M`.
//!   - **No-op `Subscription::drop`** (handle does not tombstone its entry,
//!     or tombstones the wrong one) → the 1000 post-drop mutations leak
//!     into the buffer (`buf.len() > M`).
//!
//! A bool / return-value band-aid cannot satisfy *ordered content* AND
//! *count-stable-across-1000-post-drop* simultaneously.
//!
//! is_red = true (conceptual) — GREEN against the correct wiring (every change
//! delivered once, in order; post-drop delivers zero), RED under each named
//! wrong-fix above.
//!
//! Greening mechanism (traced end-to-end to the observable):
//!   - `ListModel::subscribe(listener)` registers the entry into the shared
//!     `Rc<RefCell<ListenerList>>` (p5m-01 DD3) and returns a `Subscription`
//!     owning the entry's alive flag (the borrow-free tombstone).
//!   - Each in-test mutation builds the exact `ListChange { start, len }` and
//!     calls `notify(&change)`; `notify()` (p5m-01 DD5) iterates the registry
//!     **in registration order**, firing each `FnMut(&ListChange)`
//!     synchronously inside the call → part 1's buffer fills in order, count M.
//!   - `Subscription::drop` tombstones the entry's alive flag → the 1000
//!     subsequent `notify` passes skip (then compact) it →
//!     part 2's buffer stays flat at M.
//!
//! To drive `M` + the 1000 post-drop mutations WITHOUT depending on p5m-03's
//! `VecModel`, this witness uses a tiny self-contained in-test fixture
//! (`TestList`): a hand-written `impl ListModel` holding a `Vec<i32>` plus the
//! shared list substrate (`ListSubstrate`, the `#[doc(hidden)]` __test-support
//! handle that owns the real `Notifier<ListChange>` p5m-01 lands and that
//! `ListModel::subscribe` finalizes against). Its `push` / `update` / `remove`
//! helpers build the exact `ListChange` from live state and `emit` it through
//! the genuine `notify` body. The `VecModel` behavioral witnesses are p5m-03's
//! W-03.1 / W-03.2.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, Notifier, Subscription};

/// A minimal hand-written `ListModel` fixture for the W-02.1 seam.
///
/// Holds a `Vec<i32>` (the backing rows) plus a [`ListSubstrate`] — the public
/// `#[doc(hidden)]` handle wrapping the real `Notifier<ListChange>` p5m-01
/// landed. `subscribe` delegates to the substrate (so it routes through the
/// genuine `Notifier::subscribe` → `Subscription` plumbing); each mutator
/// computes the exact `{start, len}` from live state and emits the matching
/// `ListChange` synchronously. This is the exact wiring a real list model
/// performs — `VecModel` (p5m-03) replaces it with the production mutators.
struct TestList {
    rows: RefCell<Vec<i32>>,
    notifier: Notifier<ListChange>,
}

impl TestList {
    fn new() -> Self {
        TestList {
            rows: RefCell::new(Vec::new()),
            notifier: Notifier::<ListChange>::new(),
        }
    }

    /// Append one row at the tail; emits `Inserted { start, len: 1 }`.
    fn push(&self, value: i32) {
        let start = self.rows.borrow().len();
        self.rows.borrow_mut().push(value);
        self.notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }

    /// Replace the row at `index` in place; emits `Updated { start, len: 1 }`.
    fn update(&self, index: usize, value: i32) {
        self.rows.borrow_mut()[index] = value;
        self.notifier.notify(&ListChange::Updated {
            start: index,
            len: 1,
        });
    }

    /// Remove the row at `index`; emits `Removed { start, len: 1 }`.
    fn remove(&self, index: usize) {
        self.rows.borrow_mut().remove(index);
        self.notifier.notify(&ListChange::Removed {
            start: index,
            len: 1,
        });
    }
}

impl ListModel for TestList {
    type Item = i32;

    fn len_untracked(&self) -> usize {
        self.rows.borrow().len()
    }

    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.rows.borrow().get(index).copied()
    }

    // `subscribe` finalizes against the p5m-01 substrate: the listener is
    // registered into the shared `Rc<RefCell<ListenerList>>` and the returned
    // `Subscription` carries the `Weak` + id (DD3). This is the seam under test.
}

impl openapp_model::ModelPublisher for TestList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

#[test]
fn subscriber_sees_every_change_in_order_and_drop_stops_delivery() {
    let model = TestList::new();

    // The ordered captured-change buffer. The subscriber pushes each delivered
    // change (by `Clone`) — this is the band-aid-immune observable, not a bool.
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));

    // Subscribe THROUGH THE TRAIT SEAM, *before* any mutation. The returned
    // `Subscription` is held in `sub` for part 1 and dropped at the start of
    // part 2.
    let buf_in = buf.clone();
    let sub: Subscription = model.subscribe(move |change: &ListChange| {
        buf_in.borrow_mut().push(change.clone());
    });

    // ----- Part 1: ordered, exactly-M delivery -----
    //
    // A scripted sequence of M = 6 real mutations producing a known ordered
    // change stream. Each helper mutates the backing `Vec` AND emits the exact
    // `{start, len}` payload computed from live state.
    //
    //   push(10)      -> Inserted { start: 0, len: 1 }   rows: [10]
    //   push(20)      -> Inserted { start: 1, len: 1 }   rows: [10, 20]
    //   push(30)      -> Inserted { start: 2, len: 1 }   rows: [10, 20, 30]
    //   update(0, 99) -> Updated  { start: 0, len: 1 }   rows: [99, 20, 30]
    //   remove(1)     -> Removed  { start: 1, len: 1 }   rows: [99, 30]
    //   push(40)      -> Inserted { start: 2, len: 1 }   rows: [99, 30, 40]
    model.push(10);
    model.push(20);
    model.push(30);
    model.update(0, 99);
    model.remove(1);
    model.push(40);

    const M: usize = 6;

    let expected: Vec<ListChange> = vec![
        ListChange::Inserted { start: 0, len: 1 },
        ListChange::Inserted { start: 1, len: 1 },
        ListChange::Inserted { start: 2, len: 1 },
        ListChange::Updated { start: 0, len: 1 },
        ListChange::Removed { start: 1, len: 1 },
        ListChange::Inserted { start: 2, len: 1 },
    ];

    // Count: exactly M changes delivered — no drop, no duplicate.
    assert_eq!(
        buf.borrow().len(),
        M,
        "subscriber must receive exactly M={M} changes (no skip, no double-fire)"
    );

    // Order + payload: each captured change equals the k-th emitted change,
    // pinned element-by-element. An out-of-order registry iteration or an
    // off-by-one payload fails HERE, not on a bool.
    for (k, want) in expected.iter().enumerate() {
        assert_eq!(
            &buf.borrow()[k], want,
            "change #{k} must match the emit-order payload (out-of-order / wrong payload would fail here)"
        );
    }
    // And the whole captured sequence equals the expected sequence outright.
    assert_eq!(
        *buf.borrow(),
        expected,
        "the captured buffer must equal the exact ordered emit sequence"
    );

    // Sanity: the backing model state matches the change stream we asserted.
    assert_eq!(model.len(), 3, "rows: [99, 30, 40]");
    assert_eq!(model.item(0), Some(99));
    assert_eq!(model.item(1), Some(30));
    assert_eq!(model.item(2), Some(40));
    assert_eq!(model.item(3), None);

    // ----- Part 2: post-drop zero-delivery spy -----
    //
    // Drop the `Subscription`. Its `Drop` tombstones the entry's alive flag
    // (DD3), so the listener never fires again.
    let count_at_drop = buf.borrow().len();
    assert_eq!(count_at_drop, M, "buffer count frozen at M before drop");
    drop(sub);

    // 1000 further real mutations. A no-op `Subscription::drop` (an entry
    // left alive) would leak these into the buffer; a correct tombstone
    // delivers ZERO.
    for _ in 0..1000 {
        model.push(7);
    }

    assert_eq!(
        buf.borrow().len(),
        M,
        "after Subscription drop, 1000 mutations must deliver ZERO further changes \
         (buffer must stay flat at M); a no-op or stale-index Drop would leak them"
    );

    // The buffer is byte-for-byte unchanged from part 1 (content, not just count).
    assert_eq!(
        *buf.borrow(),
        expected,
        "the captured buffer content must be IDENTICAL to part 1 after 1000 post-drop mutations"
    );

    // The model itself kept mutating — proving the 1000 calls really fired the
    // notify path (so the zero-delivery is the unsubscribe, not a no-op model).
    assert_eq!(
        model.len(),
        3 + 1000,
        "the 1000 post-drop mutations really ran (model grew); delivery stopped, mutation did not"
    );
}

/// A second, narrower witness: registration ORDER across multiple subscribers
/// is the Vec order, and each receives the full stream. This pins the
/// "registry iterated in registration order" half of the observable directly
/// against the trait seam (a re-ordered or set-backed registry would fail).
#[test]
fn multiple_subscribers_each_receive_the_full_stream_in_registration_order() {
    let model = TestList::new();

    // Per-subscriber ordered buffers. Each subscriber tags nothing — the
    // observable is that BOTH buffers hold the identical ordered stream, AND a
    // shared "global order" log records the interleave is grouped per change in
    // subscriber-registration order (s1 before s2 for each change).
    let buf1: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf2: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let order: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));

    let b1 = buf1.clone();
    let o1 = order.clone();
    let _s1 = model.subscribe(move |c: &ListChange| {
        b1.borrow_mut().push(c.clone());
        o1.borrow_mut().push(1);
    });

    let b2 = buf2.clone();
    let o2 = order.clone();
    let _s2 = model.subscribe(move |c: &ListChange| {
        b2.borrow_mut().push(c.clone());
        o2.borrow_mut().push(2);
    });

    model.push(1);
    model.push(2);
    model.push(3);

    let expected = vec![
        ListChange::Inserted { start: 0, len: 1 },
        ListChange::Inserted { start: 1, len: 1 },
        ListChange::Inserted { start: 2, len: 1 },
    ];

    assert_eq!(
        *buf1.borrow(),
        expected,
        "subscriber 1 sees the full ordered stream"
    );
    assert_eq!(
        *buf2.borrow(),
        expected,
        "subscriber 2 sees the full ordered stream"
    );

    // For each of the 3 changes, subscriber 1 (registered first) fires before
    // subscriber 2 — registration order, per change.
    assert_eq!(
        *order.borrow(),
        vec![1, 2, 1, 2, 1, 2],
        "listeners fire in registration order (s1 then s2) for each change"
    );
}
