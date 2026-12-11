//! W-03.1 WITNESS — each `VecModel` mutation emits the EXACT ordered
//! `ListChange` for that one mutation, with `{start, len}` computed from LIVE
//! state at each step.
//! Card: p5m-03 (docs/build/phase5.0-Model/p5m-03-vecmodel.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5 (W-03.1).
//!
//! Observable (band-aid-immune, AP#15): a real listener — registered through
//! the genuine `VecModel::subscribe` seam BEFORE any mutation — pushes every
//! delivered `&ListChange` (by `Clone`) into a shared
//! `Rc<RefCell<Vec<ListChange>>>` buffer. Driving the sequence
//! `push → insert → remove → update → clear` over a `VecModel::from(vec![…])`,
//! the captured buffer must EQUAL the exact ordered list of changes with
//! `{start, len}` computed from live state at each step — asserted
//! element-by-element AND as a whole-sequence equality. The observable is the
//! captured ordered `Vec<ListChange>` threaded through the real notify path —
//! NOT a count, NOT a bool, NOT a return value.
//!
//! Concretely, starting from `VecModel::from(vec![10, 20, 30])`:
//!   - `push(40)`     -> Inserted { start: 3, len: 1 }   (start = pre-push len)
//!   - `insert(1,15)` -> Inserted { start: 1, len: 1 }
//!   - `remove(0)`    -> Removed  { start: 0, len: 1 }
//!   - `update(2,99)` -> Updated  { start: 2, len: 1 }
//!   - `clear()`      -> Removed  { start: 0, len: <live len at clear> }
//!     (council Q4 / DD-03b: Removed, NOT Reset; len captured
//!     BEFORE clear)
//!
//! Wrong-fixes this catches (per the card §4 is_red matrix):
//!   (a) A generic `Reset`-for-everything band-aid — the buffer would hold
//!       `Reset`s, not the precise variants → element-wise equality fails.
//!   (b) An off-by-one `start`/`len` — e.g. `push` using the POST-push len, or
//!       `clear` emitting `len: 0` / a stale len → the payload assertion fails.
//!   (c) Zero or multiple changes per mutation (coalescing or double-fire) →
//!       the buffer length / per-step equality fails.
//!
//! is_red = true (conceptual) — GREEN against the correct wiring (each mutator
//! reads live state, computes `{start, len}`, mutates, then synchronously emits
//! exactly one documented change), RED under each named wrong-fix.
//!
//! Greening mechanism (traced end-to-end to the observable):
//!   - `VecModel::subscribe(listener)` delegates to the p5m-01
//!     `Notifier<ListChange>`: it registers `(SubscriptionId, listener)` into
//!     the shared `Rc<RefCell<ListenerList>>` and returns a `Subscription`
//!     holding the `Weak` + id (DD3).
//!   - Each mutator (DD-03a) reads live state -> computes `{start, len}` ->
//!     mutates `items` -> calls `notifier.notify(&change)`, which iterates the
//!     registry in registration order firing each `FnMut(&ListChange)`
//!     synchronously INSIDE the mutator call (DD5). By the time the mutator
//!     returns, the buffer already holds that mutation's change.
//!   - After the full sequence the buffer equals the exact ordered list.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, VecModel};

#[test]
fn mutation_emits_exact_ordered_change_sequence() {
    // Seed: [10, 20, 30].
    let model: VecModel<i32> = VecModel::from(vec![10, 20, 30]);

    // The ordered captured-change buffer — the band-aid-immune observable.
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));

    // Subscribe THROUGH THE TRAIT SEAM, *before* any mutation, so every change
    // below is delivered through the genuine notify path.
    let buf_in = buf.clone();
    let _sub = model.subscribe(move |change: &ListChange| {
        buf_in.borrow_mut().push(change.clone());
    });

    // Pre-condition: no change before any mutation runs.
    assert!(
        buf.borrow().is_empty(),
        "no change must be delivered before any mutation"
    );

    // ----- Drive the sequence push -> insert -> remove -> update -> clear ----
    //
    //   push(40)      rows: [10, 20, 30, 40]      Inserted { start: 3, len: 1 }
    model.push(40);
    //   insert(1, 15) rows: [10, 15, 20, 30, 40]  Inserted { start: 1, len: 1 }
    model.insert(1, 15);
    //   remove(0)     rows: [15, 20, 30, 40]       Removed  { start: 0, len: 1 }
    let removed = model.remove(0);
    assert_eq!(removed, 10, "remove(0) returns the removed value (DD-03f)");
    //   update(2, 99) rows: [15, 20, 99, 40]       Updated  { start: 2, len: 1 }
    model.update(2, 99);
    //   clear()       rows: []   live len at clear = 4 -> Removed { start: 0, len: 4 }
    //
    // Capture the live len IMMEDIATELY BEFORE clear so the expected payload is
    // derived from the same source of truth the production `clear()` reads, not
    // a hard-coded constant — this is what makes the off-by-one / stale-len
    // wrong-fix detectable rather than coincidentally-matching.
    let live_len_at_clear = model.len();
    assert_eq!(
        live_len_at_clear, 4,
        "live len at clear must be 4 (rows: [15,20,99,40])"
    );
    model.clear();

    // The exact ordered sequence, with `clear`'s `len` taken from the captured
    // pre-clear live length.
    let expected: Vec<ListChange> = vec![
        ListChange::Inserted { start: 3, len: 1 },
        ListChange::Inserted { start: 1, len: 1 },
        ListChange::Removed { start: 0, len: 1 },
        ListChange::Updated { start: 2, len: 1 },
        ListChange::Removed {
            start: 0,
            len: live_len_at_clear,
        },
    ];

    // Count: exactly one change per mutation — no drop, no coalesce, no
    // double-fire (catches wrong-fix (c)).
    assert_eq!(
        buf.borrow().len(),
        expected.len(),
        "exactly one change per mutation (5 mutations -> 5 changes); a coalesce \
         or double-fire would fail here"
    );

    // Order + payload, element-by-element. A generic-`Reset` band-aid (a) or an
    // off-by-one `start`/`len` (b) fails HERE on a specific step.
    for (k, want) in expected.iter().enumerate() {
        assert_eq!(
            &buf.borrow()[k],
            want,
            "change #{k} must match the live-state {{start, len}} payload \
             (a Reset band-aid or off-by-one would fail here)"
        );
    }

    // And the whole captured sequence equals the expected sequence outright.
    assert_eq!(
        *buf.borrow(),
        expected,
        "the captured buffer must equal the exact ordered change sequence \
         for push -> insert -> remove -> update -> clear"
    );

    // Sanity: the backing model is empty after the clear (the change stream we
    // asserted matches the final live state).
    assert_eq!(model.len(), 0, "model is empty after clear()");
    assert!(model.is_empty());
}

/// A focused sub-witness pinning the OWNER-LOCKED `clear()` variant directly:
/// on a non-empty model `clear()` emits exactly `Removed { start: 0, len:
/// <live len captured BEFORE clear> }` — never `Reset`, never `len: 0` — and on
/// an already-empty model it emits NOTHING (no-op). Both arms are the council
/// Q4 / DD-03b decision, pinned against the real captured buffer.
#[test]
fn clear_emits_removed_with_pre_clear_len_then_noop_when_empty() {
    let model: VecModel<i32> = VecModel::from(vec![1, 2, 3, 4, 5]);

    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub = model.subscribe(move |change: &ListChange| {
        buf_in.borrow_mut().push(change.clone());
    });

    // Capture the live len from the same source of truth, BEFORE clearing.
    let len_before = model.len();
    assert_eq!(len_before, 5);
    model.clear();

    // First clear (non-empty): exactly one `Removed { start: 0, len: 5 }`.
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Removed {
            start: 0,
            len: len_before
        }],
        "clear() on a non-empty model emits exactly Removed {{ start: 0, len: \
         pre-clear live len }} (DD-03b: Removed, NOT Reset; NOT len: 0)"
    );
    assert_eq!(model.len(), 0, "model emptied by clear()");

    // Second clear (already empty): NO-OP — the buffer stays flat (no Reset, no
    // Removed { len: 0 }, no anything).
    model.clear();
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Removed {
            start: 0,
            len: len_before
        }],
        "clear() on an already-empty model is a NO-OP: it must emit nothing \
         (buffer unchanged from the first clear)"
    );
}
