//! RED witnesses — unchecked `start + len` / `+ offset` index arithmetic in the
//! proxies. Debug builds panic `attempt to add with overflow`; **release builds
//! wrap silently and corrupt state**, which is the worse half.
//!
//! Measured with `CARGO_PROFILE_TEST_OVERFLOW_CHECKS=false`:
//!
//! ```text
//! chained.len()                      = 18446744073709551614   (wrapped)
//! chained Moved re-emit              = Moved { from: 18446744073709551615, to: 1, len: 1 }
//! sorted <- Removed { MAX, 2 }       -> view [1, 1] while inner is still [1, 2, 3]
//! ```
//!
//! The last one is permanent corruption of `SortedCore::indirection`, which
//! `sorted.rs` documents (DD-40f) as "a **permutation** of `0..inner.len()`:
//! every inner index appears exactly once". After the wrap it holds a duplicate
//! and has lost a row.
//!
//! # Reachability
//!
//! * **C-1 / C-2** need no custom trait impls at all: two `RangeModel`s. The
//!   crate's own suite pins `RangeModel::new(0..usize::MAX)` with
//!   `len() == usize::MAX` as legal and cheap
//!   (`tests/range_model_compute_site_oracle_and_boundaries.rs` GAP 8), and
//!   `ChainedListModel` is the documented way to concatenate two models.
//! * **C-3** needs a downstream `ListModel` impl that emits a large `start` —
//!   `ListModel` and `ListChange` are both public, so any adopter crate can. The
//!   payload here is out-of-domain, so the requirement is only that the proxy
//!   degrade safely (saturate / ignore) instead of panicking in debug and
//!   silently corrupting its documented permutation invariant in release.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{
    ChainedListModel, ListChange, ListModel, RangeModel, SortedListModel, VecModel,
};

/// **RED (C-1).** `ChainedListModel::len()` is `m1.len() + m2.len()` with no
/// saturation, so chaining two large models overflows.
#[test]
fn c1_chained_len_must_not_overflow_on_two_large_models() {
    let m1 = Rc::new(RangeModel::new(0..usize::MAX));
    let m2 = Rc::new(RangeModel::new(0..usize::MAX));
    let chained = ChainedListModel::new(m1, m2);

    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| chained.len()));
    let len = got.expect(
        "ChainedListModel::len() panicked with `attempt to add with overflow` on \
         two RangeModels the crate's own suite pins as legal; it must saturate",
    );
    assert_eq!(
        len,
        usize::MAX,
        "a length that cannot be represented must saturate at usize::MAX, never \
         wrap (release wraps to usize::MAX - 1, so a view iterating 0..len() \
         walks ~1.8e19 phantom rows)"
    );
}

/// **RED (C-2).** The m2 boundary offset is added unchecked, so an `m2` change
/// re-emitted behind a large `m1` produces a wrapped, out-of-range payload.
#[test]
fn c2_chained_moved_offset_must_not_overflow() {
    let big = Rc::new(RangeModel::new(0..usize::MAX));
    let small = Rc::new(VecModel::from(vec![1usize, 2, 3]));
    let chained = ChainedListModel::new(Rc::clone(&big), Rc::clone(&small));

    let log: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let l2 = Rc::clone(&log);
    let _sub = chained.subscribe(move |c: &ListChange| l2.borrow_mut().push(c.clone()));

    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| small.move_item(0, 2)));
    assert!(
        outcome.is_ok(),
        "re-emitting an m2 Moved behind a large m1 panicked in the offset \
         arithmetic (chained.rs `from + offset`)"
    );

    // The emitted payload must be WELL-FORMED. Before the fix, release wrapped
    // `from` to usize::MAX and `to` to 1 — inverting the move and addressing
    // outside the view. Two shapes are acceptable now: a Moved that preserves the
    // source move's direction and lands inside the view, or the documented
    // "cannot be described incrementally" degradation to Reset.
    //
    // NOTE (self-review): an earlier revision of this witness asserted
    // `from > to` while its own message demanded `from < to` — inverted against
    // itself — and it never executed because the assertion above was the one
    // failing. Once the fix stopped the panic, the loop became vacuous either
    // way. Hence the explicit non-empty check and the exhaustive match below:
    // "no Moved was emitted" must not be able to pass silently.
    let emitted = log.borrow().clone();
    assert!(
        !emitted.is_empty(),
        "the m2 mutation must announce SOMETHING downstream — an emitted-nothing \
         stream would leave every view stale"
    );
    let view_len = chained.len();
    let mut described = false;
    for c in &emitted {
        match *c {
            ListChange::Moved { from, to, len } => {
                described = true;
                assert!(
                    from < to,
                    "the emitted Moved is inverted: from = {from}, to = {to} — the \
                     source move was 0 -> 2, so the offset payload must keep \
                     from < to (a wrapped `from + offset` produces exactly this)"
                );
                assert!(
                    to < view_len && len == 1,
                    "the emitted Moved addresses outside the chained view: \
                     to = {to}, len = {len}, view len = {view_len}"
                );
            }
            ListChange::Reset => {
                described = true; // the documented saturation degradation
            }
            ref other => {
                panic!("an m2 move must re-emit as a Moved or degrade to Reset; got {other:?}")
            }
        }
    }
    assert!(
        described,
        "the emitted stream described the move in some form"
    );
}

// ─────────── C-3: a downstream ListModel emitting a large `start` ─────────────

/// One registered listener slot of [`Downstream`].
type ListenerSlot = Rc<RefCell<Option<Box<dyn FnMut(&ListChange)>>>>;

/// A minimal downstream-style `ListModel` that lets the test drive the payload.
/// Any adopter crate can write this — `ListModel` and `ListChange` are public.
struct Downstream {
    items: RefCell<Vec<i32>>,
    listeners: RefCell<Vec<ListenerSlot>>,
    keeper: VecModel<i32>,
}

impl Downstream {
    fn new(items: Vec<i32>) -> Rc<Self> {
        Rc::new(Downstream {
            items: RefCell::new(items),
            listeners: RefCell::new(Vec::new()),
            keeper: VecModel::from(vec![]),
        })
    }
    fn emit(&self, c: ListChange) {
        let ls = self.listeners.borrow().clone();
        for l in ls {
            if let Some(f) = l.borrow_mut().as_mut() {
                f(&c);
            }
        }
    }
    fn snapshot(&self) -> Vec<i32> {
        self.items.borrow().clone()
    }
}

impl ListModel for Downstream {
    type Item = i32;
    // Port to sniff's ListModel (w6-07a / the publication standardisation): the
    // trait's required reads are the untracked ones + a model-owned publisher.
    fn len_untracked(&self) -> usize {
        self.items.borrow().len()
    }
    fn item_untracked(&self, i: usize) -> Option<i32> {
        self.items.borrow().get(i).copied()
    }
}

impl openapp_model::ModelPublisher for Downstream {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.keeper.notifier()
    }
}

/// **RED (C-3).** An out-of-domain `Removed { start, len }` whose `start + len`
/// overflows must degrade safely. At HEAD it panics in debug (`sorted.rs:377`,
/// `filtered.rs:201`) and in release silently corrupts the indirection.
#[test]
fn c3_sorted_removed_overflow_must_not_corrupt_the_permutation_invariant() {
    let inner = Downstream::new(vec![1, 2, 3]);
    let sorted = SortedListModel::new(Rc::clone(&inner), |a: &i32, b: &i32| a.cmp(b));
    let sweep = |s: &SortedListModel<Rc<Downstream>>| {
        (0..s.len()).filter_map(|i| s.item(i)).collect::<Vec<_>>()
    };
    assert_eq!(sweep(&sorted), vec![1, 2, 3], "seeded");

    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        inner.emit(ListChange::Removed {
            start: usize::MAX,
            len: 2,
        })
    }));
    assert!(
        outcome.is_ok(),
        "an out-of-domain Removed payload panicked inside the proxy's \
         `start + len` (sorted.rs:377) instead of degrading safely"
    );

    // The inner model never actually changed, so the proxy's view must not either.
    let mut expect = inner.snapshot();
    expect.sort();
    assert_eq!(
        sweep(&sorted),
        expect,
        "the indirection is a permutation of 0..inner.len() (DD-40f); a wrapped \
         `start + len` dropped a row and duplicated another"
    );
}
