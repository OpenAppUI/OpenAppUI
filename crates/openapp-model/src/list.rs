//! [`ListModel`] — the flat-sequence model contract — with its change enum
//! [`ListChange`].
//!
//! A change carries `{start, len}` or `{from, to, len}` payloads. Listeners are
//! `FnMut`: a listener, a proxy in particular, updates its own state from
//! inside the callback.

/// A change to a flat-sequence ([`ListModel`]) model.
///
/// Emitted **synchronously inside the mutation call** to every registered
/// listener in registration order. Index-shift semantics are
/// documented per variant.
///
/// Exhaustive: a `match` over it names every variant, so a variant added
/// later is a compile error in every listener, never a silent wildcard arm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListChange {
    /// `len` items inserted starting at `start`. Indices ≥ `start` shift up
    /// by `len`.
    Inserted {
        /// First index of the inserted run.
        start: usize,
        /// Number of items inserted.
        len: usize,
    },

    /// `len` items removed starting at `start`. Indices ≥ `start + len` shift
    /// down by `len`.
    Removed {
        /// First index of the removed run.
        start: usize,
        /// Number of items removed.
        len: usize,
    },

    /// Items in `[start, start + len)` changed in place. Indices are
    /// unchanged.
    Updated {
        /// First index of the updated run.
        start: usize,
        /// Number of items updated.
        len: usize,
    },

    /// A contiguous block moved. `from` shifts to `to` after the implicit
    /// removal + insertion; views may animate this.
    Moved {
        /// Original first index of the moved block.
        from: usize,
        /// New first index of the moved block.
        to: usize,
        /// Number of items moved.
        len: usize,
    },

    /// The model changed in a way that cannot be described as a composition of
    /// the above. Views must reconcile against current model data; a view with
    /// explicit stable keys may preserve surviving mounted editors.
    Reset,
}

/// An opaque lifetime guard protecting a model record from optional eviction.
/// Native collection rows retain it for their mounted lifetime. Applications
/// can retain the same guard for an editor draft that outlives a mounted row.
pub struct ItemRetention {
    _guard: Box<dyn std::any::Any>,
}
impl ItemRetention {
    /// Wrap a backing model's RAII guard. Dropping this value releases it.
    pub fn new(guard: impl std::any::Any) -> Self {
        Self {
            _guard: Box::new(guard),
        }
    }
}

/// A flat-sequence data source: the contract a list view reads.
///
/// `ListModel` is the seam every list-side model ([`VecModel`], `RangeModel`)
/// and proxy (`SortedListModel`, `FilteredListModel`, …) implements. Views
/// depend on `M: ListModel<Item = T>`, never on a concrete `Vec<T>`, so custom
/// backings (a database cursor, a paginated API) drop in at the same surface.
///
/// # Signal publication and precise changes
///
/// Public getters track model-owned publication channels in the signal graph.
/// Mutation publishes those channels before delivering precise changes to
/// listeners, so derived consumers and widgets share one invalidation path.
/// Model-to-model listeners remain synchronous and ordered. Reentrant changes
/// are queued until the current pass completes. Deltas are delivered only when
/// their source and listener revisions match; otherwise listeners receive `Reset`
/// to rebuild from live data. Unbounded recursion panics
/// rather than dropping updates.
///
/// # `Item` is owned
///
/// [`item`](ListModel::item) returns an **owned** `Self::Item` (e.g.
/// `Arc<T>` for an expensive payload), and `Option` because an async-backed
/// model may not have a row materialized yet.
/// The view-side `Item: Clone + 'static` bound is a **consumer** constraint
/// added at the use site (`VirtualList`, proxies) — it is deliberately **not**
/// on this trait, so non-`Clone` backings remain legal.
///
/// [`Subscription`]: crate::Subscription
/// [`VecModel`]: crate::VecModel
///
/// # One publisher
///
/// The contract requires [`ModelPublisher::notifier`](crate::ModelPublisher::notifier)
/// (with `Change = ListChange`) and PROVIDES both channels from it through
/// [`ModelChannels`](crate::ModelChannels): [`reactivity`](crate::ModelChannels::reactivity)
/// and [`subscribe`](crate::ModelChannels::subscribe).
///
/// User-implementable: required `Item`, `len_untracked`, `item_untracked`; every other item has a default.
pub trait ListModel:
    crate::ModelPublisher<Change = ListChange> + crate::ModelChannels + 'static
{
    /// The owned item type a row yields. No `Clone`/`'static` bound here — that
    /// is a view-side consumer constraint (DD-D), not a trait obligation.
    type Item;

    /// The number of rows currently in the model.
    fn len(&self) -> usize {
        self.reactivity().track_geometry();
        self.len_untracked()
    }

    /// Read row count without attaching a dependency (for model composition).
    fn len_untracked(&self) -> usize;

    /// The item at `index`, or `None` if `index` is out of range (or the row is
    /// not yet materialized for an async-backed model).
    ///
    /// The returned `Self::Item` is **owned**.
    fn item(&self, index: usize) -> Option<Self::Item> {
        self.reactivity().track_content();
        self.item_untracked(index)
    }

    /// Read one row without attaching a dependency (for model composition).
    fn item_untracked(&self, index: usize) -> Option<Self::Item>;

    /// Protect a materialized record while a native row or host draft needs it.
    /// Non-evicting models need no guard. Proxies forward to the source record.
    fn retain_item(&self, _index: usize) -> Option<ItemRetention> {
        None
    }

    /// Whether the model has zero rows. Defaults to `len() == 0`.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// **Shared-model handle** — an `Rc`-wrapped [`ListModel`] is itself a
/// [`ListModel`] (delegating every method to the inner model).
///
/// This is the cloneable mutation-handle the view surface needs: a view like
/// `list_view(model, ..)` / `virtual_list(model, ..)` takes `model` **by
/// value** (`M: ListModel`), so after the move the app has no handle left to
/// mutate the model (e.g. `VecModel::push` a new row). Wrapping the model in an
/// `Rc` once — `let model = Rc::new(VecModel::from(..));` — lets the app clone
/// the handle into the view (`list_view(model.clone(), ..)`) while KEEPING a
/// clone to drive the reactive mutators (`model.push(..)`, which auto-derefs to
/// the inner [`VecModel`](crate::VecModel)). Both clones point at the SAME underlying model +
/// the SAME `crate::subscription` channel, so a push through the retained
/// handle fires the listener the VIEW installed and the list repaints live.
///
/// `Rc<VecModel<T>>` is the canonical shape, but the blanket impl covers ANY
/// `M: ListModel` (proxies, `RangeModel`, custom backings), so the shared
/// handle is uniform across every model type. `Rc<M>: 'static` holds because
/// [`ListModel`] already requires `M: 'static`.
impl<M: ListModel> ListModel for std::rc::Rc<M> {
    type Item = M::Item;

    fn len_untracked(&self) -> usize {
        (**self).len_untracked()
    }

    fn item_untracked(&self, index: usize) -> Option<Self::Item> {
        (**self).item_untracked(index)
    }
    fn retain_item(&self, index: usize) -> Option<ItemRetention> {
        (**self).retain_item(index)
    }

    fn is_empty(&self) -> bool {
        (**self).is_empty()
    }
}

/// An `Rc`-shared model publishes through the inner model's notifier — one
/// publisher, however many handles.
impl<M: crate::ModelPublisher + ?Sized> crate::ModelPublisher for std::rc::Rc<M> {
    type Change = M::Change;

    fn notifier(&self) -> crate::Notifier<M::Change> {
        (**self).notifier()
    }
}
