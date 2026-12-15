//! Proxy models — sorted, filtered, mapped, concatenated and batched views of
//! a [`ListModel`], each itself a [`ListModel`].
//!
//! Each proxy wraps an inner [`ListModel`], maintains an indirection structure
//! (a sorted-index vector / a kept-index map / a projection / a concatenation),
//! and **incrementally** translates inner [`ListChange`]s into the outer view —
//! no full rebuild on a single inner mutation. Because the proxies are
//! `ListModel`s, they compose left-to-right:
//! `FilteredListModel::new(SortedListModel::new(model, …), |c| c.starred)`.
//!
//! - [`sorted::SortedListModel`] — the inner rows in comparator order, kept
//!   sorted by binary-search insertion.
//! - [`filtered::FilteredListModel`] — the inner rows a predicate keeps.
//! - [`mapped::MappedListModel`] — a 1:1 positional `Fn(&M::Item) -> U`
//!   projection that re-emits inner changes verbatim.
//! - [`chained::ChainedListModel`] — the concatenation of two models of the
//!   same item type, offsetting the second model's changes by the live length
//!   of the first.
//! - [`coalescing::CoalescingListModel`] — buffers a burst of inner changes
//!   and collapses them into one downstream notification on `flush`.
//!
//! [`ListModel`]: crate::ListModel
//! [`ListChange`]: crate::ListChange

pub mod chained;
pub mod coalescing;
pub mod filtered;
pub mod mapped;
pub mod sorted;
