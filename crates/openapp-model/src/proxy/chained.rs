//! [`ChainedListModel`] — concatenation of two list models with boundary-offset
//! change translation.
//!
//! `ChainedListModel<M1, M2>` presents two inner [`ListModel`]s that share an
//! `Item` type (`M2: ListModel<Item = M1::Item>`) as **one** homogeneous
//! [`ListModel`] formed by concatenation. It is a **stateless change-translator**
//! that holds **no** indirection vector — only `Rc` handles
//! to the two halves.
//!
//! - **Concatenation.** `len()` is `m1.len() + m2.len()`; `item(i)` is
//!   `m1.item(i)` for `i < m1.len()`, else `m2.item(i - m1.len())`. `m1` owns
//!   chained positions `[0, m1.len())`; `m2` owns `[m1.len(), m1.len()+m2.len())`.
//! - **Boundary-offset re-emit (DD-42d).** An `m1` change is positionally
//!   identical in the chained view, so it is re-emitted **verbatim**. An `m2`
//!   change `{start, len}` shifts by exactly `m1.len()` → `{start + m1.len(),
//!   len}` (and `Moved{from,to,len}` → `{from + m1.len(), to + m1.len(), len}`;
//!   `Reset` → `Reset`, since a full-rebuild signal needs no offset). The
//!   `+ m1.len()` offset is read from `m1`'s **live** length **at re-emit
//!   time**, so it is correct even if `m1` grew/shrank earlier.
//! - **`Rc<M1>`/`Rc<M2>` (DD-42e).** Each half stays alive for the chained
//!   proxy's lifetime, and `item()`'s split arithmetic plus the m2 listener's
//!   `m1.len()` read route to the **exact** instances whose changes the
//!   translators forward.
//!
//! The proxy **consumes** the model substrate exactly as
//! [`MappedListModel`](crate::MappedListModel) does (own `Notifier<ListChange>`
//! registry, stored inner [`Subscription`]s; DD-42f). `new()` subscribes to
//! **both** halves; the stored `_sub1`/`_sub2` drop on proxy drop, auto-
//! unsubscribing from each half (the cross-proxy drop test relies on
//! this).
//!
//! ```
//! use openapp_model::{ChainedListModel, ListModel, VecModel};
//! use std::rc::Rc;
//!
//! let m1 = Rc::new(VecModel::from(vec![1, 2]));
//! let m2 = Rc::new(VecModel::from(vec![3, 4, 5]));
//! let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
//! assert_eq!(chained.len(), 5);
//! assert_eq!(chained.item(0), Some(1)); // m1's row 0
//! assert_eq!(chained.item(2), Some(3)); // m2's row 0 (boundary)
//! ```
//!
//! [`Subscription`]: crate::Subscription

use std::rc::Rc;

use crate::list::{ListChange, ListModel};
use crate::subscription::Notifier;

/// A concatenation of two homogeneous [`ListModel`]s
/// (`ChainedListModel<M1, M2>: ListModel`).
///
/// `len()` is the sum of the two halves; `item(i)` routes by the split
/// `m1.len()`. Inner [`ListChange`]s are re-emitted by **boundary offset**
/// (DD-42d): `m1` changes verbatim, `m2` changes shifted by the **live**
/// `m1.len()`.
///
/// # Signal publication and precise changes
///
/// Public reads track this model's publication source in the signal graph.
/// Precise change listeners remain synchronous for model composition; they do
/// not require a graph flush. Notification preserves the existing reentrant
/// queue and bounded-delivery behavior.
///
/// [`Subscription`]: crate::Subscription
pub struct ChainedListModel<M1, M2>
where
    M1: ListModel,
    M2: ListModel<Item = M1::Item>,
{
    /// The first half, owning chained positions `[0, m1.len())`. `Rc` so the m2
    /// listener can read its **live** `len()` at re-emit time and `item()`'s
    /// split arithmetic routes to this exact instance (DD-42e).
    m1: Rc<M1>,
    /// The second half, owning chained positions `[m1.len(), m1.len()+m2.len())`.
    m2: Rc<M2>,
    /// This proxy's **own** subscriber registry (the consumed
    /// `Notifier<ListChange>`). `Rc` so both inner-subscribe closures share the
    /// **same** registry the proxy's `subscribe` registers downstream listeners
    /// into. Both re-emits go through `registry.notify` (DD-42f).
    ///
    /// Deliberately `Rc<Notifier<_>>`, not the bare `Notifier` handle: the
    /// inner listener(s) hold only a `Weak` to it, so dropping this proxy drops the
    /// registry and silences the forwarding at once; a strong handle in the
    /// listener would keep it alive. `ModelPublisher::notifier()` hands out
    /// `(*registry).clone()` — the same publisher.
    registry: Rc<Notifier<ListChange>>,
    /// The stored `m1` [`Subscription`] (DD-42f): `m1` change → verbatim re-emit.
    /// Drops on proxy drop, auto-unsubscribing from `m1`. Never read.
    _sub1: crate::Subscription,
    /// The stored `m2` [`Subscription`] (DD-42f): `m2` change →
    /// `{start + m1.len(), len}`. Drops on proxy drop, auto-unsubscribing from
    /// `m2`. Never read.
    _sub2: crate::Subscription,
}

impl<M1, M2> ChainedListModel<M1, M2>
where
    M1: ListModel,
    M2: ListModel<Item = M1::Item>,
{
    /// Concatenate `m1` and `m2` into a single homogeneous [`ListModel`].
    ///
    /// Subscribes to **both** halves (DD-42d/f):
    /// - the **m1** listener forwards every change **verbatim** (m1 occupies
    ///   chained positions `[0, m1.len())`, so its positions are unchanged);
    /// - the **m2** listener reads `m1`'s **live** `len()` **at re-emit time**
    ///   and offsets every `{start, len}` / `{from, to, len}` payload by exactly
    ///   `m1.len()` (`Reset` is forwarded unchanged).
    ///
    /// Each `match` carries a wildcard arm so a future `#[non_exhaustive]`
    /// variant is forwarded verbatim rather than silently dropped (DD-42g). The
    /// returned inner `Subscription`s are **stored** so each lives exactly as
    /// long as the proxy and auto-unsubscribes on drop (DD-42f).
    pub fn new(m1: Rc<M1>, m2: Rc<M2>) -> Self {
        // The proxy's OWN registry, shared (via `Rc`) with both inner-subscribe
        // closures and the proxy's `subscribe`.
        let first = m1.notifier();
        let second = m2.notifier();
        let registry = Rc::new(Notifier::<ListChange>::with_data_revision(move || {
            first
                .current_revision()
                .wrapping_add(second.current_revision())
        }));

        // --- m1 listener: forward VERBATIM (DD-42d) ---------------------------
        // m1 owns chained positions [0, m1.len()), so an m1 change is
        // positionally identical in the chained view. Every variant forwards
        // unchanged (the wildcard arm covers a future `#[non_exhaustive]`
        // variant — DD-42g); `ListChange: Clone` makes this one clone.
        let registry_m1 = Rc::downgrade(&registry);
        let forward_m1 = move |change: &ListChange| {
            let Some(registry) = registry_m1.upgrade() else {
                return;
            };
            let forwarded = change.clone();
            registry.notify(&forwarded);
        };
        let sub1 = m1.subscribe(forward_m1);

        // --- m2 listener: offset by the LIVE m1.len() (DD-42d) ----------------
        // m2 owns chained positions [m1.len(), m1.len()+m2.len()). The offset is
        // read from m1's LIVE length here, inside the listener, so it is correct
        // even if m1 grew/shrank earlier (not a captured-at-construction value).
        let registry_m2 = Rc::downgrade(&registry);
        let m1_for_offset = Rc::downgrade(&m1);
        let forward_m2 = move |change: &ListChange| {
            // Live offset, read at re-emit time (DD-42d).
            let (Some(registry), Some(first)) = (registry_m2.upgrade(), m1_for_offset.upgrade())
            else {
                return;
            };
            let offset = first.len_untracked();
            let translated = offset_change(change, offset);
            registry.notify(&translated);
        };
        let sub2 = m2.subscribe(forward_m2);

        ChainedListModel {
            m1,
            m2,
            registry,
            _sub1: sub1,
            _sub2: sub2,
        }
    }
}

/// Translate an `m2` [`ListChange`] into the chained view by adding `offset`
/// (`= m1.len()` at re-emit time) to every position-carrying field (DD-42d).
///
/// - `Inserted`/`Removed`/`Updated{start,len}` → `{start + offset, len}`
/// - `Moved{from,to,len}` → `{from + offset, to + offset, len}`
/// - `Reset` → `Reset` (a full-rebuild signal needs no offset)
/// - `_` (a future `#[non_exhaustive]` variant) → forwarded **verbatim**
///   (Chained's safest default — DD-42g; documented). Such a variant cannot be
///   offset without knowing its position semantics, so it is forwarded
///   unchanged rather than corrupted or dropped.
///
/// **Overflow degrade.** The offset is `m1`'s live length, which can be large
/// (e.g. a [`RangeModel`](crate::RangeModel) up to `usize::MAX`). If a payload
/// field `+ offset` would overflow `usize` (debug panic; release WRAPS to a
/// bogus out-of-range position that inverts the change), the payload cannot be
/// described positionally in the chained view, so it degrades to
/// [`ListChange::Reset`] — the crate's documented "cannot be described
/// incrementally" signal — instead of panicking or emitting a wrapped position.
fn offset_change(change: &ListChange, offset: usize) -> ListChange {
    // `ListChange` is exhaustive (policy P1): a future variant is a compile
    // error here, never forwarded or mis-offset blindly (DD-42g).
    match change {
        // Each `+ offset` is `checked_add`: an overflow means the shifted
        // position is unrepresentable, so degrade to `Reset` rather than panic
        // (debug) or wrap to a bogus out-of-range position (release).
        ListChange::Inserted { start, len } => match start.checked_add(offset) {
            Some(start) => ListChange::Inserted { start, len: *len },
            None => ListChange::Reset,
        },
        ListChange::Removed { start, len } => match start.checked_add(offset) {
            Some(start) => ListChange::Removed { start, len: *len },
            None => ListChange::Reset,
        },
        ListChange::Updated { start, len } => match start.checked_add(offset) {
            Some(start) => ListChange::Updated { start, len: *len },
            None => ListChange::Reset,
        },
        ListChange::Moved { from, to, len } => {
            match (from.checked_add(offset), to.checked_add(offset)) {
                (Some(from), Some(to)) => ListChange::Moved {
                    from,
                    to,
                    len: *len,
                },
                // Either endpoint overflowing makes the move undescribable.
                _ => ListChange::Reset,
            }
        }
        ListChange::Reset => ListChange::Reset,
    }
}

impl<M1, M2> ListModel for ChainedListModel<M1, M2>
where
    M1: ListModel,
    M2: ListModel<Item = M1::Item>,
    M1::Item: Clone + 'static,
{
    type Item = M1::Item;

    fn len_untracked(&self) -> usize {
        // Concatenated length (DD-42d). `saturating_add`: a combined length that
        // cannot be represented in `usize` saturates at `usize::MAX` rather than
        // WRAPPING — an unchecked `+` overflows (debug panic; release wraps to
        // `usize::MAX - 1`, driving a `0..len()` view to walk ~1.8e19 phantom
        // rows). Two `RangeModel::new(0..usize::MAX)` halves reach this with no
        // custom impls; `usize::MAX` is the safe representable ceiling.
        self.m1
            .len_untracked()
            .saturating_add(self.m2.len_untracked())
    }

    fn retain_item(&self, index: usize) -> Option<crate::ItemRetention> {
        let split = self.m1.len_untracked();
        if index < split {
            self.m1.retain_item(index)
        } else {
            self.m2.retain_item(index - split)
        }
    }

    fn item_untracked(&self, index: usize) -> Option<Self::Item> {
        // Split arithmetic (DD-42d): the first `m1.len()` positions route to m1;
        // the rest route to m2 at the offset-corrected index. The split is read
        // from m1's LIVE length, so the boundary is correct after either half
        // grows/shrinks.
        let split = self.m1.len_untracked();
        if index < split {
            self.m1.item_untracked(index)
        } else {
            self.m2.item_untracked(index - split)
        }
    }

    // `is_empty()` is NOT overridden: the trait default `len() == 0` is correct
    // for a concatenation (empty iff both halves are empty).
}

impl<M1, M2> crate::ModelPublisher for ChainedListModel<M1, M2>
where
    M1: ListModel,
    M2: ListModel<Item = M1::Item>,
    M1::Item: Clone + 'static,
{
    type Change = crate::ListChange;

    fn notifier(&self) -> crate::Notifier<crate::ListChange> {
        (*self.registry).clone()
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
    use super::*;
    use crate::ModelChannels;
    use crate::VecModel;
    use std::cell::RefCell;
    use std::rc::Rc as StdRc;

    /// Concatenated `len()`/`item()` with a correct boundary split.
    #[test]
    fn concatenation_len_and_item_split() {
        let m1 = Rc::new(VecModel::from(vec![1, 2, 3]));
        let m2 = Rc::new(VecModel::from(vec![4, 5]));
        let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));

        assert_eq!(chained.len(), 5);
        assert_eq!(chained.item(0), Some(1)); // m1
        assert_eq!(chained.item(2), Some(3)); // m1 last
        assert_eq!(chained.item(3), Some(4)); // m2 first (boundary)
        assert_eq!(chained.item(4), Some(5)); // m2 last
        assert_eq!(chained.item(5), None); // past end
    }

    /// m1 change verbatim; m2 change offset by the live `m1.len()`.
    #[test]
    fn m1_verbatim_m2_offset() {
        let m1 = Rc::new(VecModel::from(vec![1, 2, 3, 4])); // len == 4
        let m2 = Rc::new(VecModel::from(vec![10, 20]));
        let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));

        let buf: StdRc<RefCell<Vec<ListChange>>> = StdRc::new(RefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = chained.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });

        m1.insert(1, 99); // m1 Inserted { start: 1, len: 1 } -> verbatim
        m2.push(30); // m2 Inserted { start: 2, len: 1 } -> offset by live m1.len()==5

        let got = buf.borrow();
        assert_eq!(got[0], ListChange::Inserted { start: 1, len: 1 });
        // m1 grew to len 5 by the time m2 fires, so the live offset is 5.
        assert_eq!(
            got[1],
            ListChange::Inserted {
                start: 2 + 5,
                len: 1
            }
        );
    }

    /// The m2 offset is read LIVE (post-growth), not captured at construction.
    #[test]
    fn m2_offset_tracks_live_m1_growth() {
        let m1 = Rc::new(VecModel::from(vec![0, 1])); // len == 2 at construction
        let m2 = Rc::new(VecModel::from(vec![100]));
        let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));

        let buf: StdRc<RefCell<Vec<ListChange>>> = StdRc::new(RefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = chained.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });

        // Grow m1 AFTER construction: live len becomes 5.
        m1.push(2); // -> verbatim Inserted { start: 2, len: 1 }
        m1.push(3); // -> verbatim Inserted { start: 3, len: 1 }
        m1.push(4); // -> verbatim Inserted { start: 4, len: 1 }
        m2.update(0, 999); // m2 Updated { start: 0, len: 1 } -> offset by LIVE 5

        let got = buf.borrow();
        // The last entry is the m2 update, offset by the LIVE m1.len()==5,
        // proving the offset was NOT frozen at the construction value (2).
        assert_eq!(
            *got.last().unwrap(),
            ListChange::Updated { start: 5, len: 1 }
        );
    }
}
