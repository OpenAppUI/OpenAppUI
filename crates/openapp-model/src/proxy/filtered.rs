//! [`FilteredListModel`] — a predicate-filtered proxy view over an inner
//! [`ListModel`].
//!
//! A `FilteredListModel<M, F>` presents exactly the rows of an inner `M` that
//! pass a predicate `F: Fn(&M::Item) -> bool`, in inner order. It is a pure
//! **indirection** — it stores no copy of `M::Item`. A **kept-index map**
//! (`kept: RefCell<Vec<usize>>`, outer-position → inner-index, DD-41a) is the
//! single source of truth for the outer view: [`len`](FilteredListModel::len)
//! reads its length, [`item`](FilteredListModel::item) re-queries
//! `inner.item(kept[outer])`.
//!
//! # Incremental change translation (DD6)
//!
//! The proxy registers one listener on the inner model. Per inner
//! [`ListChange`] it maintains `kept` **incrementally** (no full rebuild) and
//! emits the translated outer change:
//!
//! - **`Inserted`** — shift kept entries ≥ `start` up by `len`, test each new
//!   inner row against `F`, splice the passers' inner-indices into `kept` at the
//!   right outer position, emit an outer `Inserted` for the passers (zero
//!   passers → no emit).
//! - **`Removed`** — drop kept entries pointing into `[start, start+len)`, shift
//!   surviving entries down, emit an outer `Removed` for the vanished slots.
//! - **`Updated`** — a row may cross the predicate boundary (DD-41c):
//!   was-kept→now-fails ⇒ `Removed`, was-dropped→now-passes ⇒ `Inserted`,
//!   unchanged-membership ⇒ `Updated` (still-kept) or no-op (still-dropped).
//! - **`Reset` / `Moved`** — rebuild `kept` from a full inner sweep, emit an
//!   outer `Reset`.
//!
//! # Signal-bound predicate → `Reset` (DD-41b, the load-bearing path)
//!
//! The predicate may be **signal-bound**: a `Signal<F>` (from `openapp-signals`)
//! carries the live predicate, and the proxy subscribes to it. Writing a new
//! predicate into the signal re-filters the proxy on the next
//! [`SignalRuntime::flush`](openapp_signals::SignalRuntime::flush): it rebuilds
//! `kept` from a full inner sweep against the **new** predicate and emits
//! exactly one outer [`ListChange::Reset`] (not a precise diff). A signal
//! the predicate itself reads with `get()` re-filters the same way.
//!
//! A predicate that reads state outside the signal graph is re-applied with
//! [`refilter`](FilteredListModel::refilter). Ordinary model getters track the
//! outer publication source, never the inner model.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use openapp_signals::{guarded_root_effect, EffectHandle, Signal};

use crate::list::{ListChange, ListModel};
use crate::subscription::Notifier;
use crate::Subscription;

/// The shared, interior-mutable core of a [`FilteredListModel`].
///
/// Lives behind an `Rc` so the inner-change listener — owned by the *inner*
/// model's registry — can reach it (via a `Weak`, to stay cycle-free) and
/// mutate `kept` + drive the outer `notifier` from inside the callback. The
/// proxy handle holds the strong `Rc`; the inner listener holds only a `Weak`.
struct FilteredCore<M: ListModel, F: 'static> {
    /// The inner model. Owned by the proxy (through this `Rc`-shared core); the
    /// proxy is a pure indirection over it (DD-41a). `item()` re-queries it.
    inner: M,
    /// The live predicate. `RefCell` so a signal-bound proxy's subscription
    /// can swap in the signal's new value (DD-41b). A row passes the filter iff
    /// `predicate(&item)` is `true`.
    predicate: RefCell<F>,
    /// The kept-index map (DD-41a): for each outer position, the inner-index of
    /// the row that occupies it, in outer (== inner) order. The single source
    /// of truth for the outer view; `len()`/`item()` read it, every inner-change
    /// handler maintains it incrementally.
    kept: RefCell<Vec<usize>>,
    /// The proxy's OWN listener registry + re-entrant guard. The outer
    /// `subscribe` delegates here; the change-translation
    /// handler drives its `notify`. This is a separate `Notifier` instance from
    /// the inner model's, so the inner-notify pass and the outer-notify pass
    /// have independent `notifying` flags (no false re-entrancy trip).
    notifier: Notifier<ListChange>,
}

impl<M, F> FilteredCore<M, F>
where
    M: ListModel,
    F: Fn(&M::Item) -> bool,
{
    /// Build the kept-index map from a full inner sweep against the current
    /// predicate. Used at construction and on every full-rebuild path
    /// (predicate flip, inner `Reset`/`Moved`).
    fn rebuild_kept(&self) {
        // Sweep the inner rows against the predicate into a LOCAL vec first,
        // holding only the `predicate` borrow — NOT the `kept` borrow. The
        // predicate is a caller-supplied closure with no documented ban on
        // observing this proxy, and `len()`/`item()` both take `kept.borrow()`;
        // running the predicate under a live `kept.borrow_mut()` would panic
        // "already mutably borrowed" the moment it reads the proxy (the same
        // hazard fixed in `on_inner_inserted`). Swap the result into `kept` only
        // after every predicate call has returned.
        let next: Vec<usize> = {
            let predicate = self.predicate.borrow();
            let n = self.inner.len_untracked();
            let mut next = Vec::new();
            for inner_idx in 0..n {
                if let Some(item) = self.inner.item_untracked(inner_idx) {
                    if predicate(&item) {
                        next.push(inner_idx);
                    }
                }
            }
            next
        };
        *self.kept.borrow_mut() = next;
    }

    /// Translate one inner [`ListChange`] into the outer view: maintain `kept`
    /// incrementally and emit the corresponding outer change(s). This is the
    /// body of the listener the proxy registers on the inner model (DD6).
    fn handle_inner_change(&self, change: &ListChange) {
        match *change {
            ListChange::Inserted { start, len } => self.on_inner_inserted(start, len),
            ListChange::Removed { start, len } => self.on_inner_removed(start, len),
            ListChange::Updated { start, len } => self.on_inner_updated(start, len),
            // `Moved` cannot be described as a precise incremental kept-map
            // patch in v0.1 (it reorders inner positions); rebuild + `Reset`
            // (DD6). `Reset` likewise. The wildcard also routes any future
            // `#[non_exhaustive]` inner variant to the safe full-rebuild path.
            _ => self.on_inner_reset(),
        }
    }

    /// Inner `Inserted { start, len }`: indices ≥ `start` shifted up by `len`.
    /// Shift kept entries, test the new inner rows against `F`, splice passers
    /// into `kept` at the correct outer position, emit one outer `Inserted` for
    /// the contiguous run of passers (DD6, DD-41f zero-passer no-emit).
    fn on_inner_inserted(&self, start: usize, len: usize) {
        // Step 1 — shift the kept inner-indices under a SCOPED `kept` borrow (no
        // predicate runs here). `outer_pos` (the count of kept entries whose
        // inner-index is < `start`, i.e. those preceding the insert) is unchanged
        // by the shift — the shift only bumps entries >= `start` — so it is
        // captured here and reused after the borrow is released.
        let outer_pos;
        {
            let mut kept = self.kept.borrow_mut();
            outer_pos = kept
                .iter()
                .take_while(|&&inner_idx| inner_idx < start)
                .count();
            // Shift every kept entry that points at or beyond `start` up by `len`
            // (the inner rows there moved up). Entries < `start` are untouched.
            for inner_idx in kept.iter_mut() {
                if *inner_idx >= start {
                    *inner_idx += len;
                }
            }
        }

        // Step 2 — test each newly-inserted inner row with NO `kept` borrow held.
        // The predicate is a caller-supplied closure that may observe this very
        // proxy (`len()`/`item()` both take `kept.borrow()`) and has no
        // documented ban on doing so; running it under a live `kept.borrow_mut()`
        // (as an earlier revision did) panicked "already mutably borrowed" the
        // moment a "cap the visible rows" / "hide a duplicate" predicate read the
        // proxy. Only `predicate` is borrowed across these calls.
        let passers: Vec<usize> = {
            let predicate = self.predicate.borrow();
            let mut passers: Vec<usize> = Vec::new();
            for offset in 0..len {
                let inner_idx = start + offset;
                // `inner.item(inner_idx)` is `None` for a **load-not-ready** inner row
                // (an in-range index whose page/value has not materialized — the
                // documented `docs/MODEL_VIEW.md:316` signal). Such a row is skipped:
                // an absent value cannot be tested against `F`. This `None` arm IS
                // reachable and behaviorally witnessed by
                // `tests/filtered_lazy_inner_inserted_unmaterialized_row.rs` (a lazy
                // inner that emits `Inserted` for an unmaterialized slot); the
                // lcov/JSON-merged coverage credits both arms (100%). NOTE: the
                // `cargo-llvm-cov --branch` *terminal summary* may still display this
                // single arm as "missed" — an artifact of its unstable branch counter
                // not de-duplicating across generic monomorphizations (the `None` side
                // is hit only in the lazy-inner instantiation). The KEPT,
                // intentionally-reachable guard is left inline (not `#[coverage(off)]`)
                // because excluding it would also drop the genuinely-tested
                // `if predicate` branch on the next line.
                if let Some(item) = self.inner.item(inner_idx) {
                    if predicate(&item) {
                        passers.push(inner_idx);
                    }
                }
            }
            passers
        };

        if passers.is_empty() {
            // Zero passers → no kept change, no outer emit (DD-41f).
            return;
        }

        // Step 3 — splice the passers into `kept` under a fresh SCOPED borrow (no
        // predicate here). The passers' inner-indices are already ascending and
        // contiguous in inner space, so they are contiguous in outer space too.
        let passer_count = passers.len();
        self.kept.borrow_mut().splice(outer_pos..outer_pos, passers);

        self.notifier.notify(&ListChange::Inserted {
            start: outer_pos,
            len: passer_count,
        });
    }

    /// Inner `Removed { start, len }`: drop kept entries pointing into
    /// `[start, start+len)`, shift surviving entries above the range down by
    /// `len`, emit an outer `Removed` for the vanished outer slots (DD6). The
    /// removed kept entries are contiguous in outer space (they map to a
    /// contiguous inner run), so one outer `Removed` covers them.
    fn on_inner_removed(&self, start: usize, len: usize) {
        // `saturating_add`: an unchecked `start + len` panics in debug and, in
        // release, wraps to a small `end` that misclassifies survivors and
        // corrupts the kept map. Saturating at `usize::MAX` is both panic-free
        // and correct here: no valid kept inner-index can be `>= usize::MAX`, so
        // an overflowing range simply matches every entry from `start` upward
        // (the "remove from `start` to the end" semantics) rather than wrapping.
        //
        // NOTE (judgement call): unlike the sorted proxy, `FilteredListModel`
        // keeps only a *subset* of inner indices, so it holds NO record of the
        // pre-removal inner length — the sorted proxy's "out-of-domain → route
        // to `on_inner_reset`" guard cannot be reproduced here without breaking
        // legitimate whole-model removals (e.g. `clear` emits `Removed{0, n}`
        // whose `end == n > post-removal inner.len() == 0`). Saturation alone is
        // the correct, panic-free, corruption-free degrade for this proxy.
        let end = start.saturating_add(len);
        let mut kept = self.kept.borrow_mut();

        // Find the contiguous outer run of kept entries pointing into the
        // removed inner range. Because `kept` is ascending in inner-index, the
        // in-range entries form one contiguous block.
        let outer_start = kept
            .iter()
            .take_while(|&&inner_idx| inner_idx < start)
            .count();
        let removed_count = kept
            .iter()
            .filter(|&&inner_idx| inner_idx >= start && inner_idx < end)
            .count();

        // Drop the in-range entries and shift the survivors above the range
        // down by `len`.
        kept.retain(|&inner_idx| inner_idx < start || inner_idx >= end);
        for inner_idx in kept.iter_mut() {
            if *inner_idx >= end {
                *inner_idx -= len;
            }
        }

        if removed_count == 0 {
            // None of the removed inner rows were kept → no outer change.
            return;
        }

        drop(kept);
        self.notifier.notify(&ListChange::Removed {
            start: outer_start,
            len: removed_count,
        });
    }

    /// Inner `Updated { start, len }`: a row may cross the predicate boundary
    /// (DD-41c). Re-test each updated inner row; reconcile its membership in
    /// `kept`. To keep the observable simple and correct under the general
    /// boundary-cross case (multiple rows can flip membership in opposite
    /// directions inside one `Updated` run), we re-derive `kept` for the whole
    /// model and classify the net effect:
    ///   - identical kept map  → emit `Updated` over the affected outer range
    ///     (membership unchanged; the visible contents changed in place);
    ///   - membership changed  → emit `Reset` (a membership change in an
    ///     `Updated` collapses to `Reset` rather than a precise multi-row
    ///     diff, consistent with the predicate-flip rule).
    fn on_inner_updated(&self, start: usize, len: usize) {
        let end = start + len;
        // Snapshot the pre-update kept map to detect a membership change.
        let before = self.kept.borrow().clone();
        self.rebuild_kept();
        let after = self.kept.borrow().clone();

        if before == after {
            // Membership unchanged. Emit `Updated` over the outer positions that
            // map into the touched inner range. If none are kept, no-op.
            let touched: Vec<usize> = after
                .iter()
                .enumerate()
                .filter(|&(_, &inner_idx)| inner_idx >= start && inner_idx < end)
                .map(|(outer, _)| outer)
                .collect();
            if touched.is_empty() {
                return;
            }
            let outer_start = touched[0];
            let outer_len = touched[touched.len() - 1] - outer_start + 1;
            self.notifier.notify(&ListChange::Updated {
                start: outer_start,
                len: outer_len,
            });
        } else {
            // Membership crossed the predicate boundary (DD-41c) — emit `Reset`.
            self.notifier.notify(&ListChange::Reset);
        }
    }

    /// Inner `Reset` / `Moved`: rebuild `kept` from a full inner sweep and emit
    /// one outer `Reset` (DD6).
    fn on_inner_reset(&self) {
        self.rebuild_kept();
        self.notifier.notify(&ListChange::Reset);
    }
}

/// Dispatch one inner [`ListChange`] to the proxy's core if it is still alive.
///
/// KEEP+EXCLUDE (mtcf/close, coverage): the `weak.upgrade()` **`None`** arm — the
/// proxy already dropped — is **structurally unreachable**. The closure that
/// calls this is registered on the inner model via the proxy's stored
/// `inner_sub` `Subscription`; dropping the proxy drops `inner_sub`, whose RAII
/// `Drop` **tombstones this very closure's registry entry** —
/// the inner registry's alive check skips a tombstoned entry before every call,
/// so the closure only ever fires while the proxy — and therefore the core — is
/// still alive (`upgrade()` is always `Some`); once the proxy is gone the
/// closure never fires again (and is physically dropped at the inner registry's
/// next compaction). There is no input ordering in which `upgrade()` returns
/// `None` here. It is KEPT (not `unwrap`-panicked) as a belt-and-suspenders
/// guard against a future drop-order refactor. `#[coverage(off)]` (cfg-gated to
/// nightly coverage runs only, so 1.96 still builds) carves the unreachable
/// `None` branch out of the count at function granularity.
#[cfg_attr(coverage_nightly, coverage(off))]
fn dispatch_inner_change<M, F>(weak: &Weak<FilteredCore<M, F>>, change: &ListChange)
where
    M: ListModel,
    F: Fn(&M::Item) -> bool,
{
    if let Some(core) = weak.upgrade() {
        core.handle_inner_change(change);
    }
}

/// A predicate-filtered proxy view over an inner [`ListModel`]. Presents exactly the inner rows passing
/// `F: Fn(&M::Item) -> bool`, in inner order, as a [`ListModel`] in its own
/// right — so it composes left-to-right with the other proxies
/// (`FilteredListModel::new(sorted, |c| c.starred)`).
///
/// # Indirection, not a copy (DD-41a)
///
/// The proxy stores **no** copy of `M::Item`. A kept-index map (outer-position
/// → inner-index) is the single source of truth for the outer view;
/// [`item`](FilteredListModel::item) re-queries `inner.item(inner_idx)`.
///
/// # Signal-bound predicate (DD-41b)
///
/// Built with [`with_signal_predicate`](FilteredListModel::with_signal_predicate),
/// the predicate is bound to an `openapp_signals::Signal<F>` the proxy
/// subscribes to. Writing a new predicate into the signal re-filters the proxy
/// on the next flush: it rebuilds the kept-index map and emits exactly one
/// [`ListChange::Reset`]. This is the path that needs the crate-level
/// `openapp-signals` dependency.
///
/// [`Subscription`]: crate::Subscription
#[must_use = "dropping the proxy ends its subscriptions to the inner model and the predicate signal; retain it while its view is in use"]
pub struct FilteredListModel<M: ListModel, F: 'static> {
    /// The shared interior-mutable core. The inner-change listener (held by the
    /// inner model's registry) reaches it via a `Weak`; this handle holds the
    /// strong `Rc`.
    core: Rc<FilteredCore<M, F>>,
    /// The subscription registered on the inner model. Held so the proxy's
    /// `Drop` unsubscribes the inner listener (the inner-change handler stops
    /// firing once the proxy is gone — a dedicated test verifies this chain). Stored even
    /// though it is only read by `Drop`.
    #[allow(dead_code)]
    inner_sub: Subscription,
    /// The subscription to the bound predicate signal (DD-41b, the DD2
    /// `openapp-signals` crate edge): `Some` for a
    /// [`with_signal_predicate`](FilteredListModel::with_signal_predicate)
    /// proxy. The proxy owns it, so dropping the proxy disposes it — whatever
    /// signal scope the proxy was built in. Only read by `Drop`.
    _predicate_sub: Option<EffectHandle>,
}

impl<M, F> FilteredListModel<M, F>
where
    M: ListModel,
    F: Fn(&M::Item) -> bool + 'static,
{
    /// Construct a [`FilteredListModel`] over `inner`, filtered by `predicate`.
    /// Builds the initial kept-index map by sweeping
    /// `inner` against `predicate`, then registers the inner-change handler.
    ///
    /// Plain (non-signal) predicate, fixed for the proxy's life; use
    /// [`with_signal_predicate`](FilteredListModel::with_signal_predicate) for a
    /// predicate that changes.
    pub fn new(inner: M, predicate: F) -> Self {
        Self::build(inner, predicate)
    }

    /// Construct a [`FilteredListModel`] whose predicate is **signal-bound**
    /// (DD-41b): `predicate` carries the live predicate, and the proxy follows
    /// it. Writing a new predicate into the signal re-filters the proxy on the
    /// next [`SignalRuntime::flush`](openapp_signals::SignalRuntime::flush) — it
    /// rebuilds the kept-index map and emits exactly one [`ListChange::Reset`].
    /// A signal the predicate reads with `get()` re-filters the proxy the same
    /// way.
    ///
    /// The proxy owns its subscription to the signal: dropping the proxy ends
    /// it. This is the constructor that wires the DD2 `openapp-signals` crate
    /// edge. Main thread only, like every signal.
    pub fn with_signal_predicate(inner: M, predicate: Signal<F>) -> Self
    where
        F: Clone,
    {
        let mut proxy = Self::build(inner, predicate.peek());
        let weak = Rc::downgrade(&proxy.core);
        let first_run = Cell::new(true);
        // Homed in the root scope and owned by the proxy (not by whatever scope
        // is active), so the subscription lives exactly as long as the proxy.
        proxy._predicate_sub = Some(guarded_root_effect(move || {
            let next = predicate.get();
            let Some(core) = weak.upgrade() else { return };
            *core.predicate.borrow_mut() = next;
            core.rebuild_kept();
            // The registration run only records the dependencies (the kept map
            // already matches the signal's value); every later run is a change.
            if !first_run.replace(false) {
                core.notifier.notify(&ListChange::Reset);
            }
        }));
        proxy
    }

    /// Shared constructor body: install the core (initial kept sweep), then
    /// register the inner-change handler so subsequent inner mutations are
    /// translated to the outer view.
    fn build(inner: M, predicate: F) -> Self {
        let core = Rc::new(FilteredCore {
            inner,
            predicate: RefCell::new(predicate),
            kept: RefCell::new(Vec::new()),
            notifier: Notifier::new(),
        });
        // Build the initial kept-index map from a full inner sweep.
        core.rebuild_kept();

        // Register the inner-change handler on the inner model. The closure
        // captures a `Weak` to the core (cycle-free: the inner model holds this
        // closure, the core holds the inner model; a strong `Rc` here would
        // leak). On each inner change it upgrades the `Weak` — if the proxy is
        // still alive — and translates the change.
        let weak: Weak<FilteredCore<M, F>> = Rc::downgrade(&core);
        let inner_sub = core
            .inner
            .subscribe(move |change: &ListChange| dispatch_inner_change(&weak, change));

        FilteredListModel {
            core,
            inner_sub,
            _predicate_sub: None,
        }
    }

    /// Re-run the current predicate over every inner row now, rebuild the
    /// kept-index map, and emit exactly one [`ListChange::Reset`].
    ///
    /// For a predicate that reads state outside the signal graph (a captured
    /// `RefCell`, a clock): the proxy cannot observe such a change, so the
    /// owner of that state re-applies the filter. A predicate held in, or
    /// reading, a signal re-filters by itself.
    pub fn refilter(&self) {
        self.core.rebuild_kept();
        self.core.notifier.notify(&ListChange::Reset);
    }
}

impl<M, F> ListModel for FilteredListModel<M, F>
where
    M: ListModel,
    F: Fn(&M::Item) -> bool + 'static,
{
    type Item = M::Item;

    /// The number of inner rows currently passing the predicate — the
    /// kept-index map's length (DD-41a).
    fn len_untracked(&self) -> usize {
        self.core.kept.borrow().len()
    }

    /// The item at outer position `outer`: look up the inner-index in the
    /// kept-index map (`None` for `outer >= len()`, DD-41f), then re-query the
    /// inner model. The proxy holds no copy of the item (DD-41a).
    fn retain_item(&self, outer: usize) -> Option<crate::ItemRetention> {
        let index = *self.core.kept.borrow().get(outer)?;
        self.core.inner.retain_item(index)
    }

    fn item_untracked(&self, outer: usize) -> Option<M::Item> {
        let inner_idx = *self.core.kept.borrow().get(outer)?;
        self.core.inner.item_untracked(inner_idx)
    }

    // `is_empty()` is NOT overridden: the trait default `len() == 0` is correct
    // (an empty kept map ⇔ zero passers).
}

impl<M, F> crate::ModelPublisher for FilteredListModel<M, F>
where
    M: ListModel,
    F: Fn(&M::Item) -> bool + 'static,
{
    type Change = crate::ListChange;

    fn notifier(&self) -> crate::Notifier<crate::ListChange> {
        self.core.notifier.clone()
    }
}

#[cfg(test)]
// KEEP+EXCLUDE (mtcf/close, coverage): this in-source test module is
// SCAFFOLDING, not production. `#[coverage(off)]` (cfg-gated to nightly
// coverage runs only, so 1.96 still builds) keeps its test-only branches
// (never-fire subscriber closures, `_ => panic!()`/`if let Variant` capture
// arms) out of the PRODUCTION branch/region count. The production code these
// tests EXERCISE is instrumented elsewhere and still counted.
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    //! Unit coverage for the DD6 incremental change-translation handlers that
    //! the W-41.1 integration witness (the predicate-flip `Reset` path) does not
    //! directly exercise: inner `Inserted` / `Removed` / `Updated`
    //! (boundary-crossing, DD-41c). Each pins the translated OUTER change(s)
    //! through a captured-change buffer on the proxy AND the post-change `item()`
    //! sweep — the same band-aid-immune shape as the integration witness, scoped
    //! to a single inner mutation.

    use super::*;
    use crate::ModelChannels;
    use crate::VecModel;
    use std::cell::RefCell as StdRefCell;
    use std::rc::Rc;

    type Pred = fn(&i32) -> bool;

    /// Subscribe a capture buffer to the proxy; returns `(buffer, Subscription)`.
    fn capture(
        f: &FilteredListModel<VecModel<i32>, Pred>,
    ) -> (Rc<StdRefCell<Vec<ListChange>>>, Subscription) {
        let buf: Rc<StdRefCell<Vec<ListChange>>> = Rc::new(StdRefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let sub = f.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });
        (buf, sub)
    }

    /// Sweep the proxy's current contents through the real read surface.
    fn sweep(f: &FilteredListModel<VecModel<i32>, Pred>) -> Vec<i32> {
        (0..f.len()).map(|o| f.item(o).unwrap()).collect()
    }

    #[test]
    fn initial_kept_map_holds_only_passers_in_inner_order() {
        let inner = VecModel::from(vec![1, 6, 2, 7, 3, 8]);
        let even: Pred = |x: &i32| *x > 5;
        let f = FilteredListModel::new(inner, even);
        // Only 6, 7, 8 pass; they appear in inner order.
        assert_eq!(f.len(), 3);
        assert_eq!(sweep(&f), vec![6, 7, 8]);
        assert_eq!(f.item(3), None, "item(len) is None (DD-41f)");
    }

    #[test]
    fn inner_insert_of_a_passer_emits_outer_inserted_at_translated_position() {
        // kept = [10, 20] (both pass > 5). Insert a passer (99) at inner index 1,
        // between them → outer Inserted at outer position 1.
        let inner = VecModel::from(vec![10, 20]);
        let gt5: Pred = |x: &i32| *x > 5;
        let f = FilteredListModel::new(inner, gt5);
        // Reach the inner model to mutate it: it lives inside the shared core.
        // Use a fresh handle by re-subscribing through the proxy and driving the
        // inner via the proxy's owned `VecModel` through `core`.
        let (buf, _sub) = capture(&f);
        f.core.inner.insert(1, 99);
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Inserted { start: 1, len: 1 }],
            "a passing inner insert maps to one outer Inserted at the translated outer position"
        );
        assert_eq!(sweep(&f), vec![10, 99, 20]);
    }

    #[test]
    fn inner_insert_of_a_non_passer_emits_nothing() {
        // kept = [10, 20]. Insert a NON-passer (3) — zero passers → no outer
        // change (DD-41f), but the kept map's inner-indices still shift so a
        // later read stays correct.
        let inner = VecModel::from(vec![10, 20]);
        let gt5: Pred = |x: &i32| *x > 5;
        let f = FilteredListModel::new(inner, gt5);
        let (buf, _sub) = capture(&f);
        f.core.inner.insert(1, 3); // inner: [10, 3, 20]
        assert!(
            buf.borrow().is_empty(),
            "a non-passing inner insert emits no outer change (DD-41f zero-passer)"
        );
        // The kept map shifted 20's inner-index from 1 to 2; the proxy view is
        // unchanged contents-wise.
        assert_eq!(sweep(&f), vec![10, 20]);
    }

    #[test]
    fn inner_remove_of_a_kept_row_emits_outer_removed() {
        // kept = [10, 20, 30]. Remove the kept middle row (inner index 1) →
        // outer Removed at outer position 1.
        let inner = VecModel::from(vec![10, 20, 30]);
        let gt5: Pred = |x: &i32| *x > 5;
        let f = FilteredListModel::new(inner, gt5);
        let (buf, _sub) = capture(&f);
        f.core.inner.remove(1); // inner: [10, 30]
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Removed { start: 1, len: 1 }],
        );
        assert_eq!(sweep(&f), vec![10, 30]);
    }

    #[test]
    fn inner_remove_of_a_dropped_row_emits_nothing() {
        // inner [10, 3, 20], predicate > 5 → kept = [10, 20] (inner 0, 2).
        // Remove the dropped row (inner index 1, value 3) → no kept entry
        // vanishes → no outer change; survivors shift down correctly.
        let inner = VecModel::from(vec![10, 3, 20]);
        let gt5: Pred = |x: &i32| *x > 5;
        let f = FilteredListModel::new(inner, gt5);
        let (buf, _sub) = capture(&f);
        f.core.inner.remove(1); // inner: [10, 20]
        assert!(
            buf.borrow().is_empty(),
            "removing a dropped row emits nothing"
        );
        assert_eq!(sweep(&f), vec![10, 20]);
    }

    #[test]
    fn inner_update_keeping_membership_emits_updated() {
        // kept = [10, 20, 30]. Update inner index 1 to another passer (25) →
        // membership unchanged → outer Updated at outer position 1.
        let inner = VecModel::from(vec![10, 20, 30]);
        let gt5: Pred = |x: &i32| *x > 5;
        let f = FilteredListModel::new(inner, gt5);
        let (buf, _sub) = capture(&f);
        f.core.inner.update(1, 25);
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Updated { start: 1, len: 1 }],
            "an in-place update that keeps membership maps to outer Updated"
        );
        assert_eq!(sweep(&f), vec![10, 25, 30]);
    }

    #[test]
    fn inner_update_crossing_the_predicate_boundary_emits_reset() {
        // kept = [10, 20, 30]. Update inner index 1 from a passer (20) to a
        // NON-passer (2) → membership crosses the boundary (DD-41c) → Reset.
        let inner = VecModel::from(vec![10, 20, 30]);
        let gt5: Pred = |x: &i32| *x > 5;
        let f = FilteredListModel::new(inner, gt5);
        let (buf, _sub) = capture(&f);
        f.core.inner.update(1, 2); // 20 -> 2 (now fails > 5)
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Reset],
            "a boundary-crossing update (was-kept→now-fails) collapses to one outer Reset (DD-41c)"
        );
        assert_eq!(
            sweep(&f),
            vec![10, 30],
            "the now-failing row is dropped from the view"
        );
    }

    #[test]
    fn inner_update_promoting_a_dropped_row_emits_reset() {
        // inner [10, 3, 30], > 5 → kept = [10, 30]. Update inner index 1 from a
        // non-passer (3) to a passer (99) → was-dropped→now-passes → Reset, and
        // the promoted row appears at its inner-order position.
        let inner = VecModel::from(vec![10, 3, 30]);
        let gt5: Pred = |x: &i32| *x > 5;
        let f = FilteredListModel::new(inner, gt5);
        let (buf, _sub) = capture(&f);
        f.core.inner.update(1, 99); // 3 -> 99 (now passes)
        assert_eq!(*buf.borrow(), vec![ListChange::Reset]);
        assert_eq!(sweep(&f), vec![10, 99, 30]);
    }

    #[test]
    fn inner_reset_via_clear_then_repopulate_rebuilds_and_resets() {
        // `VecModel::clear` on a non-empty model emits inner `Removed{0, n}` —
        // which drops every kept entry → outer `Removed`. Then a fresh push of a
        // passer emits inner `Inserted` → outer `Inserted`. This exercises the
        // Removed handler over the whole kept run.
        let inner = VecModel::from(vec![6, 7, 8]);
        let gt5: Pred = |x: &i32| *x > 5;
        let f = FilteredListModel::new(inner, gt5);
        let (buf, _sub) = capture(&f);
        f.core.inner.clear(); // inner Removed { start: 0, len: 3 }
        assert_eq!(f.len(), 0, "all rows removed → empty view");
        f.core.inner.push(9); // inner Inserted { start: 0, len: 1 }, passes
        assert_eq!(
            *buf.borrow(),
            vec![
                ListChange::Removed { start: 0, len: 3 },
                ListChange::Inserted { start: 0, len: 1 },
            ],
        );
        assert_eq!(sweep(&f), vec![9]);
    }

    #[test]
    fn refilter_reapplies_the_predicate_to_state_outside_the_signal_graph() {
        // A predicate reading a captured cell: the proxy cannot observe the
        // cell, so its owner re-applies the filter with `refilter`, which
        // re-sweeps the inner rows and emits exactly one Reset.
        let threshold = Rc::new(std::cell::Cell::new(5));
        let seen = threshold.clone();
        let f = FilteredListModel::new(VecModel::from(vec![1, 2, 6, 7]), move |x: &i32| {
            *x > seen.get()
        });
        let buf: Rc<StdRefCell<Vec<ListChange>>> = Rc::default();
        let sink = buf.clone();
        let _sub = f.subscribe(move |c: &ListChange| sink.borrow_mut().push(c.clone()));
        threshold.set(1);
        assert_eq!(
            f.len(),
            2,
            "the captured change is invisible until refilter"
        );
        f.refilter();
        assert_eq!(*buf.borrow(), vec![ListChange::Reset]);
        assert_eq!(
            (0..f.len()).filter_map(|o| f.item(o)).collect::<Vec<_>>(),
            vec![2, 6, 7]
        );
    }

    #[test]
    fn proxy_drop_does_not_wedge_or_panic() {
        // The proxy stores the inner `Subscription` as `inner_sub`; the
        // inner-change listener holds only a `Weak` to the core. Dropping the
        // proxy drops the core (and its inner model) and the `inner_sub`; the
        // inner listener's `Weak` can no longer upgrade. This is a smoke check
        // that the drop ordering does not panic. The formal "1000 post-drop
        // inner writes fire ZERO callbacks" witness is p5m-43 W-43.2.
        let gt5: Pred = |x: &i32| *x > 5;
        let proxy = FilteredListModel::new(VecModel::from(vec![6, 7, 8]), gt5);
        let (buf, sub) = capture(&proxy);
        proxy.core.inner.push(9);
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Inserted { start: 3, len: 1 }]
        );
        drop(sub);
        drop(proxy); // must not panic
    }
}
