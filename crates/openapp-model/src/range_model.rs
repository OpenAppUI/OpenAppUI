//! [`RangeModel`] — a lazy synthetic [`ListModel`] over a `Range<usize>`,
//! materializing **nothing**.
//!
//! A `RangeModel` is the canonical "`0..n` placeholder" model: it answers
//! `len()` and `item(i)` by **pure arithmetic**, so a model over 10M rows is
//! the exact same shape — two `usize` — as one over 10 rows. There is **no
//! element-storage field**: no `Vec<usize>`, no buffer, no cache. Construction
//! allocates nothing and never walks the range; each `item(i)` computes exactly
//! its one queried value.
//!
//! A `RangeModel` is **immutable after construction** — its `range` is fixed at
//! [`RangeModel::new`] and there is no mutator — so it never emits a
//! [`ListChange`]. Its [`subscribe`](crate::ModelChannels::subscribe) therefore
//! returns a genuine, droppable [`Subscription`](crate::Subscription) that is
//! simply never notified: correct for an immutable model.

use std::cell::Cell;
use std::ops::Range;

use crate::list::ListModel;
use crate::subscription::Notifier;
use crate::ListChange;

/// A lazy synthetic [`ListModel`] over a `Range<usize>` — `0..n` (or
/// `start..end`) with **zero materialization**.
///
/// `RangeModel` carries exactly two `usize` (the range endpoints) plus the
/// subscription registry, and **no element storage**. `len()` is
/// `end.saturating_sub(start)` (O(1) subtraction, never iteration — saturating
/// so an inverted `start > end` range is empty, not a panic); `item(i)` is
/// `(i < len()).then(|| start + i)` (O(1) arithmetic, exactly one value per
/// call). This is what makes "a model over 10M rows is the same shape as one
/// over 10 rows" literally true.
///
/// # Immutable → `subscribe` is a justified no-op
///
/// The `range` is fixed at [`new`](RangeModel::new); there is no mutator, so no
/// [`ListChange`] can ever be produced. [`subscribe`](crate::ModelChannels::subscribe)
/// returns a real [`Subscription`](crate::Subscription) (so view code can store and drop it) that is
/// never notified.
///
/// ```
/// use openapp_model::{ListModel, RangeModel};
///
/// let model = RangeModel::new(0..1_000_000);   // allocates nothing
/// assert_eq!(model.len(), 1_000_000);
/// assert_eq!(model.item(0), Some(0));
/// assert_eq!(model.item(999_999), Some(999_999));
/// assert_eq!(model.item(1_000_000), None);      // upper bound exclusive
/// ```
///
/// [`ListChange`]: crate::ListChange
pub struct RangeModel {
    /// The half-open range `start..end`. Exactly two `usize`; this is the
    /// **only element-bearing state** and it stores endpoints, not elements —
    /// there is deliberately no `Vec<usize>` / buffer / cache.
    range: Range<usize>,
    /// The subscription registry. Empty for the model's whole life: a
    /// `RangeModel` is immutable, so this is never `notify`'d. Present
    /// only so [`subscribe`](crate::ModelChannels::subscribe) can mint a droppable
    /// [`Subscription`]. **Not** element storage — it holds listeners, never
    /// rows — so it does not defeat the zero-materialization guarantee.
    notifier: Notifier<ListChange>,
}

impl RangeModel {
    /// Construct a `RangeModel` over `range`.
    ///
    /// Stores the two endpoints and **allocates nothing** — there is no
    /// per-element work at build time, so `RangeModel::new(0..1_000_000)` does
    /// not walk the range. This is half of the zero-materialization
    /// claim; the other half is the arithmetic [`item`](RangeModel::item).
    pub fn new(range: Range<usize>) -> Self {
        RangeModel {
            range,
            notifier: Notifier::new(),
        }
    }

    /// The **single arithmetic compute site** for a row value, shared by the
    /// public [`item`](RangeModel::item) and the `#[doc(hidden)]`
    /// `item_with_spy` shim.
    ///
    /// Computes exactly **one** value (`start + index`) per call, bumping the
    /// supplied compute counter **once per value actually produced** (which is
    /// once, here — this is O(1) arithmetic, not a fill). It is the *only*
    /// place a row value is ever computed, so the W-32.1 spy observes real
    /// per-index production work, not an outer call count: any band-aid that
    /// produces values in bulk (eager `(0..n).collect()`, lazy-but-full fill)
    /// must route its per-element production through a counted path to be
    /// correct, and there is none cheaper than this single arithmetic op.
    #[inline]
    fn compute_item(&self, index: usize, compute_count: &Cell<usize>) -> Option<usize> {
        if index < self.len_untracked() {
            // One value computed → one bump. This is the load-bearing line:
            // the bump is fused to the *production* arithmetic, so a Vec-backed
            // or bulk-fill impl cannot answer the query without either (a)
            // doing its materialization in `new` (caught by the post-`new`
            // construction probe over an astronomical range) or (b) producing
            // each value through a counted compute (which trips the counter to
            // the range size). The bump sits AFTER the bounds guard, so an
            // out-of-range query produces no value and does not bump — an impl
            // that bumps before answering (e.g. a bulk fill) is caught by the
            // witness's out-of-range assertion.
            compute_count.set(compute_count.get() + 1);
            Some(self.range.start + index)
        } else {
            None
        }
    }

    /// Zero-materialization spy shim — the
    /// `#[doc(hidden)]` __test-support entry point onto the single arithmetic
    /// compute site.
    ///
    /// Delegates to [`compute_item`](RangeModel::compute_item), bumping
    /// `compute_count` **once per row value actually computed inside the
    /// production path**. The W-32.1 witness drives this directly so the
    /// counter measures *real per-index production compute*, not the number of
    /// outer calls into a test wrapper — making the spy band-aid-immune: a
    /// bulk-producing `item()` impl routes every produced value through the
    /// counted compute site and so trips the counter to the full range size
    /// (and an eager fill in `new` is caught by the construction probe),
    /// instead of riding the test loop's call count.
    ///
    /// It is `#[doc(hidden)]` and `_with_spy`-shaped — **not** part of the
    /// public API contract — and behind the house test gate: the crate's own
    /// integration tests reach it through the `__test-support` self-dev-dependency.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn item_with_spy(&self, index: usize, compute_count: &Cell<usize>) -> Option<usize> {
        self.compute_item(index, compute_count)
    }
}

impl From<Range<usize>> for RangeModel {
    /// Construct a `RangeModel` from a `Range<usize>` — equivalent to
    /// [`RangeModel::new`]. Allocates nothing.
    fn from(range: Range<usize>) -> Self {
        RangeModel::new(range)
    }
}

impl ListModel for RangeModel {
    type Item = usize;

    /// The number of rows — `end.saturating_sub(start)` by **pure subtraction**
    /// (O(1)), never `self.range.clone().count()` (which would be O(n) and would
    /// touch every element). Touches no collection because there is none.
    ///
    /// `saturating_sub` (not raw `end - start`) so an **inverted** range
    /// (`start > end`, never validated at [`new`](RangeModel::new)) is a
    /// well-defined **empty** model rather than a panic: `(5..2).len() == 0`,
    /// exactly matching `std`'s own `Range` semantics (`(5..2).count() == 0`).
    /// Raw subtraction would underflow `usize` and panic
    /// `attempt to subtract with overflow` in debug (and silently wrap to a
    /// colossal bogus length in release). A `ListModel` must answer `len()` for
    /// any constructed value without panicking; the saturated `0` then flows
    /// into [`item`](RangeModel::item)'s `index < len()` guard, which rejects
    /// every index, so an inverted range also materializes nothing.
    fn len_untracked(&self) -> usize {
        self.range.end.saturating_sub(self.range.start)
    }

    /// The value at `index`, or `None` when `index >= len()` (upper bound
    /// **exclusive**).
    ///
    /// Pure arithmetic: `start + index`, computing exactly **one** value per
    /// call (O(1)). For `0..n` the value equals the index; for `start..end` it
    /// equals `start + index`. Because there is no collection field, there is
    /// no path that could compute values in bulk — the W-32.1 compute spy
    /// (which observes the shared `compute_item`
    /// site this delegates to) therefore increments exactly once per value
    /// produced.
    fn item_untracked(&self, index: usize) -> Option<usize> {
        // Route through the single arithmetic compute site with a throwaway
        // counter, so the public `item` and the `#[doc(hidden)]` spy shim share
        // *the exact same* production compute path — the spy cannot observe a
        // different code path than the one users hit.
        self.compute_item(index, &Cell::new(0))
    }

    // `is_empty`: the `ListModel` trait default (`len() == 0`,
    // `docs/MODEL_VIEW.md:77`); not overridden — it rides on the O(1) `len()`
    // above, so it never drives the per-index compute spy either.
}

/// A `RangeModel` is immutable after construction: its notifier is never
/// `notify`'d, so a subscription through it is valid to hold, drops cleanly and
/// never delivers.
impl crate::ModelPublisher for RangeModel {
    type Change = crate::ListChange;

    fn notifier(&self) -> crate::Notifier<crate::ListChange> {
        self.notifier.clone()
    }
}
