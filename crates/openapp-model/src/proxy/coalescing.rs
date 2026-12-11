//! [`CoalescingListModel`] — a per-tick change-coalescing proxy.
//!
//! `CoalescingListModel<M>` wraps an inner [`ListModel`] and **batches** its
//! change notifications: instead of re-emitting each inner [`ListChange`]
//! synchronously, it **buffers** them and delivers **one** coalesced
//! notification per **tick** ([`flush`](CoalescingListModel::flush)). This is
//! change coalescing as a proxy, NOT as a change to any model's
//! synchronous-emit contract.
//!
//! - **Buffer, don't re-emit (the whole point).** The inner listener merges
//!   changes into a constant-size pending summary and returns — it fires
//!   **no** downstream notification. Downstream subscribers hear nothing until
//!   the tick.
//! - **`flush()` is the tick boundary.** There is no automatic flush: the host (a frame loop,
//!   an app) calls `flush()` once per tick. On flush the pending buffer is
//!   drained and collapsed:
//!     - **empty** (nothing buffered) → emit **nothing**;
//!     - **one** buffered change → emit it **verbatim** (a lone mutation keeps
//!       full precision — a downstream view can still patch incrementally);
//!     - **two or more** → collapse to **exactly one** [`ListChange::Reset`]
//!       (the conservative always-correct summary of an arbitrary burst — the
//!       same downgrade [`FilteredListModel`](crate::FilteredListModel) /
//!       [`SortedListModel`](crate::SortedListModel) use for a change they
//!       cannot patch incrementally; views rebuild).
//! - **Reads are always live.** `len()` / `item(i)` pass **straight through** to
//!   the inner, so a view that reads mid-burst (before the tick) sees current
//!   data — only the *notification* is deferred, never the data.
//!
//! The proxy **consumes** the model substrate exactly as the other
//! proxies do (own `Notifier<ListChange>` registry, a stored inner
//! [`Subscription`]). `new()` subscribes to the inner with the buffering
//! listener; the stored `_inner_sub` drops on proxy drop, auto-unsubscribing.
//!
//! ```
//! use openapp_model::{CoalescingListModel, ListModel, VecModel};
//! use std::rc::Rc;
//!
//! let inner = Rc::new(VecModel::from(vec![1, 2, 3]));
//! let coalescer = CoalescingListModel::new(Rc::clone(&inner));
//! // A burst of writes buffers; reads stay live.
//! inner.push(4);
//! inner.push(5);
//! assert_eq!(coalescer.len(), 5);       // live, even before the tick
//! coalescer.flush();                    // one Reset delivered downstream
//! ```
//!
//! [`Subscription`]: crate::Subscription

use std::cell::RefCell;
use std::rc::Rc;

use crate::list::{ListChange, ListModel};
use crate::subscription::Notifier;

/// Only the first pending delta is useful; any further write requires Reset.
#[derive(Default)]
enum Pending {
    #[default]
    Empty,
    One(ListChange),
    Reset,
}

/// A per-tick change-coalescing view over an inner [`ListModel`] (the
/// "coalescing proxy").
///
/// Buffers inner [`ListChange`]s and delivers one coalesced notification per
/// [`flush`](CoalescingListModel::flush): nothing for an empty tick, the lone
/// change verbatim for a single-change tick, or one [`ListChange::Reset`] for a
/// burst of two or more. `len()` / `item()` pass through to the inner (reads are
/// always live). A newly registered listener or a listener observing nested
/// live writes receives `Reset` when the pending delta no longer matches its
/// data revision.
///
/// # Signal publication and precise changes
///
/// Reads return live data but track only this proxy's publication source.
/// Explicit `flush` publishes the accumulated change; source writes alone do
/// not invalidate consumers of the outer coalescing model.
///
/// [`Subscription`]: crate::Subscription
pub struct CoalescingListModel<M>
where
    M: ListModel,
{
    /// The inner model, held by `Rc` so the host retains a handle to drive the
    /// burst (`inner.push(..)`) while the proxy reads its **live** `len()` /
    /// `item()` and its stored subscription forwards changes into the buffer.
    inner: Rc<M>,
    /// The pending, not-yet-delivered inner changes for the current tick. Shared
    /// (`Rc`) with the buffering inner listener; drained + collapsed by `flush`.
    pending: Rc<RefCell<Pending>>,
    /// This proxy's **own** subscriber registry (the consumed
    /// `Notifier<ListChange>`). `subscribe` registers downstream listeners here;
    /// `flush` fires the coalesced change into it.
    // w6-13a: a plain `Notifier` handle: no listener holds
    // the registry (the inner listener downgrades `pending`), so the `Rc` carried
    // no drop semantics.
    registry: Notifier<ListChange>,
    /// The stored inner [`Subscription`] (the buffering listener). Keeps the
    /// inner subscription alive for exactly the proxy's lifetime; drops on proxy
    /// drop, auto-unsubscribing. Never read — held only for its `Drop`.
    _inner_sub: crate::Subscription,
}

impl<M> CoalescingListModel<M>
where
    M: ListModel,
{
    /// Wrap `inner` in a per-tick coalescing proxy.
    ///
    /// Subscribes to `inner` with a **buffering** listener: the first inner
    /// [`ListChange`] is retained; subsequent changes promote the summary to Reset.
    /// It fires
    /// **no** downstream notification (that is deferred to [`flush`]). The
    /// returned inner `Subscription` is **stored** so it lives exactly as long
    /// as the proxy and auto-unsubscribes on drop.
    ///
    /// [`flush`]: CoalescingListModel::flush
    pub fn new(inner: Rc<M>) -> Self {
        let source = Rc::downgrade(&inner);
        let registry = Notifier::<ListChange>::with_data_revision(move || {
            source
                .upgrade()
                .map_or(0, |source| source.notifier().current_revision())
        });
        let pending: Rc<RefCell<Pending>> = Rc::new(RefCell::new(Pending::default()));

        // Buffering listener: summarize the inner change and RETURN. It deliberately
        // does NOT touch `registry` — the whole point is to defer notification to
        // the tick. Updating is a short `pending` borrow with no re-entrancy.
        let pending_for_listener = Rc::downgrade(&pending);
        let buffer = move |change: &ListChange| {
            if let Some(pending) = pending_for_listener.upgrade() {
                let mut pending = pending.borrow_mut();
                *pending = match &*pending {
                    Pending::Empty => Pending::One(change.clone()),
                    Pending::One(_) | Pending::Reset => Pending::Reset,
                };
            }
        };
        let inner_sub = inner.subscribe(buffer);

        CoalescingListModel {
            inner,
            pending,
            registry,
            _inner_sub: inner_sub,
        }
    }

    /// Deliver the current tick's coalesced change downstream, then clear the
    /// buffer for the next tick.
    ///
    /// The collapse rule (see the type docs): empty → nothing; one → verbatim;
    /// two or more → a single [`ListChange::Reset`]. Idempotent on an empty
    /// buffer (a second `flush` with nothing pending is a no-op).
    pub fn flush(&self) {
        // Drain the buffer FIRST (take + release the borrow) so that if a
        // downstream listener mutates the inner from inside the notify below, the
        // re-entrant inner change appends cleanly to the now-empty buffer for the
        // NEXT tick rather than double-borrowing `pending`.
        let batch = std::mem::take(&mut *self.pending.borrow_mut());
        match batch {
            Pending::Empty => {}
            Pending::One(change) => self.registry.notify(&change),
            Pending::Reset => self.registry.notify(&ListChange::Reset),
        }
    }
}

impl<M> ListModel for CoalescingListModel<M>
where
    M: ListModel,
{
    type Item = M::Item;

    fn len_untracked(&self) -> usize {
        // Live pass-through: coalescing defers NOTIFICATIONS, never the data.
        self.inner.len_untracked()
    }

    fn retain_item(&self, index: usize) -> Option<crate::ItemRetention> {
        self.inner.retain_item(index)
    }

    fn item_untracked(&self, index: usize) -> Option<M::Item> {
        // Live pass-through (the coalescing proxy does not reorder or reindex).
        self.inner.item_untracked(index)
    }

    // `is_empty()` is NOT overridden: the trait default `len() == 0` is correct
    // for a pass-through view (its emptiness mirrors the inner's).
}

impl<M> crate::ModelPublisher for CoalescingListModel<M>
where
    M: ListModel,
{
    type Change = crate::ListChange;

    fn notifier(&self) -> crate::Notifier<crate::ListChange> {
        self.registry.clone()
    }
}

#[cfg(test)]
// KEEP+EXCLUDE (mtcf/close, coverage): this in-source test module is
// SCAFFOLDING, not production. `#[coverage(off)]` (cfg-gated to nightly
// coverage runs only, so 1.96 still builds) keeps its test-only branches
// (never-fire subscriber closures, capture arms) out of the PRODUCTION
// branch/region count. The production code these tests EXERCISE is instrumented
// elsewhere and still counted.
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;
    use crate::ModelChannels;
    use crate::VecModel;
    use std::cell::RefCell as StdRefCell;
    use std::rc::Rc as StdRc;

    fn capture(
        c: &CoalescingListModel<VecModel<i32>>,
    ) -> (StdRc<StdRefCell<Vec<ListChange>>>, crate::Subscription) {
        let buf: StdRc<StdRefCell<Vec<ListChange>>> = StdRc::new(StdRefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let sub = c.subscribe(move |ch: &ListChange| {
            buf_in.borrow_mut().push(ch.clone());
        });
        (buf, sub)
    }

    /// Burst → one Reset; reads live before the tick.
    #[test]
    fn burst_collapses_to_one_reset() {
        let inner = Rc::new(VecModel::from(vec![1, 2, 3]));
        let coalescer = CoalescingListModel::new(Rc::clone(&inner));
        let (buf, _sub) = capture(&coalescer);

        inner.push(4);
        inner.push(5);
        assert!(buf.borrow().is_empty(), "buffered, not delivered");
        assert_eq!(coalescer.len(), 5, "reads are live pre-tick");

        coalescer.flush();
        assert_eq!(*buf.borrow(), vec![ListChange::Reset]);
    }

    /// Single change → verbatim.
    #[test]
    fn single_change_forwards_verbatim() {
        let inner = Rc::new(VecModel::from(vec![10, 20]));
        let coalescer = CoalescingListModel::new(Rc::clone(&inner));
        let (buf, _sub) = capture(&coalescer);

        inner.push(30);
        coalescer.flush();
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Inserted { start: 2, len: 1 }]
        );
    }

    /// Empty tick → nothing.
    #[test]
    fn empty_flush_emits_nothing() {
        let inner = Rc::new(VecModel::from(vec![1]));
        let coalescer = CoalescingListModel::new(Rc::clone(&inner));
        let (buf, _sub) = capture(&coalescer);
        coalescer.flush();
        assert!(buf.borrow().is_empty());
    }

    /// `item()` passes through live.
    #[test]
    fn item_passes_through_live() {
        let inner = Rc::new(VecModel::from(vec![7, 8, 9]));
        let coalescer = CoalescingListModel::new(Rc::clone(&inner));
        inner.update(1, 88);
        assert_eq!(coalescer.item(1), Some(88));
        assert_eq!(coalescer.item(3), None);
    }
}
