//! [`MappedListModel`] — a pure 1:1 positional projection proxy.
//!
//! `MappedListModel<M, U, F>` wraps an inner [`ListModel`] `M` and a projection
//! `F: Fn(&M::Item) -> U`, presenting a [`ListModel`] whose `Item` is `U`. It is
//! a **stateless change-translator**: it holds **no**
//! projected `Vec` and performs **no** translation arithmetic.
//!
//! - **Lazy projection (DD-42b).** [`item`](MappedListModel::item) computes
//!   `inner.item(i).map(&F)` on demand; there is no cached `Vec<U>` to keep in
//!   sync. This is *why* the change re-emit can be verbatim: there is no
//!   proxy-side state a change could invalidate.
//! - **Verbatim re-emit (DD-42a).** A 1:1 positional projection never moves,
//!   inserts, or removes a row relative to its inner model, so inner position
//!   `k` is mapped position `k` for **every** [`ListChange`] variant. The inner
//!   change is forwarded **unchanged** — identical `{start, len}` (and verbatim
//!   `Moved{from,to,len}` / `Reset`) — through this proxy's own registry.
//! - **`U: Clone + 'static` only — NO `PartialEq` (DD-42c).** `F` is a plain
//!   `Fn`, not a derived equality; Mapped does no "did the projected value
//!   change?" comparison and no `Updated`-coalescing, so it needs no
//!   `U: PartialEq`. Pinning `PartialEq` would needlessly forbid projections to
//!   non-`Eq` `U` (e.g. a rendered widget descriptor).
//!
//! The proxy **consumes** the model substrate — the
//! [`ListModel`]/[`ListChange`]/[`Subscription`] surface plus
//! the crate-private `Notifier<ListChange>` (the `ListenerList`
//! registry + the DD5 re-entrant guard). `new()` subscribes to `inner` with a
//! verbatim-forward listener; the proxy's own `subscribe` delegates to its
//! registry; the stored inner [`Subscription`] keeps the inner subscription
//! alive for exactly the proxy's lifetime (DD-42f) and drops it on proxy drop
//! (the cross-proxy drop test relies on this).
//!
//! ```
//! use openapp_model::{ListModel, MappedListModel, VecModel};
//!
//! let inner = VecModel::from(vec![1, 2, 3]);
//! let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());
//! assert_eq!(mapped.len(), 3);
//! assert_eq!(mapped.item(0), Some("1".to_string())); // lazy F applied
//! ```
//!
//! [`Subscription`]: crate::Subscription

use std::rc::Rc;

use crate::list::{ListChange, ListModel};
use crate::subscription::Notifier;

/// A pure 1:1 positional projection of an inner [`ListModel`]
/// (`MappedListModel<M, U>: ListModel<Item = U>`).
///
/// `len()` equals the inner `len()`; `item(i)` is `F(&inner.item(i)?)` applied
/// **lazily** (computed on demand, never cached — there is no projected `Vec`,
/// DD-42b). Inner [`ListChange`]s are re-emitted **verbatim** (DD-42a): a 1:1
/// positional map does not move/insert/remove a row, so the inner change is
/// positionally exact in the mapped view.
///
/// # Signal publication and precise changes
///
/// Public reads track this model's publication source in the signal graph.
/// Precise change listeners remain synchronous for model composition; they do
/// not require a graph flush. Notification preserves the existing reentrant
/// queue and bounded-delivery behavior.
///
/// [`Subscription`]: crate::Subscription
pub struct MappedListModel<M, U, F>
where
    M: ListModel,
    F: Fn(&M::Item) -> U,
{
    /// The inner model, owned **by value** (a single inner; no aliasing across
    /// an offset boundary, contrast `ChainedListModel`'s two `Rc` halves —
    /// DD-42e). `item()` routes `inner.item(i).map(&F)` against this exact
    /// instance whose changes the stored subscription forwards.
    inner: M,
    /// The projection `F: Fn(&M::Item) -> U`, applied lazily in `item()`
    /// (DD-42b). A plain `Fn`, not a derived equality — hence **no** `PartialEq`
    /// bound on `U` (DD-42c).
    map: F,
    /// This proxy's **own** subscriber registry (the consumed
    /// `Notifier<ListChange>` — `ListenerList` + DD5 re-entrant guard).
    /// `Rc` so the inner-subscribe closure shares the **same** registry the
    /// proxy's `subscribe` registers downstream listeners into. The verbatim
    /// re-emit goes through `registry.notify` (DD-42f).
    ///
    /// Deliberately `Rc<Notifier<_>>`, not the bare `Notifier` handle: the
    /// inner listener(s) hold only a `Weak` to it, so dropping this proxy drops the
    /// registry and silences the forwarding at once; a strong handle in the
    /// listener would keep it alive. `ModelPublisher::notifier()` hands out
    /// `(*registry).clone()` — the same publisher.
    registry: Rc<Notifier<ListChange>>,
    /// The stored inner [`Subscription`] (DD-42f). Keeps the inner subscription
    /// alive for **exactly** the proxy's lifetime: on proxy drop this field
    /// drops, auto-unsubscribing from `inner` (the cross-proxy drop test
    /// relies on this). Never read — held only for its `Drop`.
    _inner_sub: crate::Subscription,
}

impl<M, U, F> MappedListModel<M, U, F>
where
    M: ListModel,
    U: Clone + 'static,
    F: Fn(&M::Item) -> U,
{
    /// Wrap `inner` in a 1:1 positional projection by `map`.
    ///
    /// Subscribes to `inner` with a **verbatim-forward** listener (DD-42a/f):
    /// on every inner [`ListChange`], the listener clones the `&ListChange` and
    /// calls `registry.notify(&change)` — re-emitting the inner change
    /// **unchanged** (identical `{start, len}`, verbatim `Moved`/`Reset`)
    /// through this proxy's own registry. The returned inner `Subscription` is
    /// **stored** in the struct so it lives exactly as long as the proxy and
    /// auto-unsubscribes on drop (DD-42f).
    pub fn new(inner: M, map: F) -> Self {
        // The proxy's OWN registry, shared (via `Rc`) between the struct and the
        // inner-subscribe closure so the re-emit fires into the same listener
        // list `subscribe` registers downstream listeners into.
        let source = inner.notifier();
        let registry = Rc::new(Notifier::<ListChange>::with_data_revision(move || {
            source.current_revision()
        }));

        // Verbatim-forward listener (DD-42a): clone the inner change and forward
        // it UNCHANGED through this proxy's registry. The `match` carries a
        // wildcard arm so a future `#[non_exhaustive]` variant is forwarded, not
        // silently dropped (DD-42g). For Mapped EVERY arm is verbatim, so a
        // single clone-and-forward expresses the whole translation.
        let registry_for_listener = Rc::downgrade(&registry);
        let forward = move |change: &ListChange| {
            // A 1:1 positional projection re-emits every variant identically:
            //   Inserted{start,len} -> Inserted{start,len}
            //   Removed{start,len}  -> Removed{start,len}
            //   Updated{start,len}  -> Updated{start,len}
            //   Moved{from,to,len}  -> Moved{from,to,len}
            //   Reset               -> Reset
            //   _ (future variant)  -> forwarded verbatim (DD-42g)
            // `ListChange: Clone`, so the verbatim forward is one clone — there
            // is no per-variant arithmetic to get wrong.
            let Some(registry) = registry_for_listener.upgrade() else {
                return;
            };
            let forwarded = change.clone();
            registry.notify(&forwarded);
        };

        let inner_sub = inner.subscribe(forward);

        MappedListModel {
            inner,
            map,
            registry,
            _inner_sub: inner_sub,
        }
    }

    /// Borrow the inner model — **test support only**.
    ///
    /// `MappedListModel` owns its inner **by value** (DD-42e), so a witness that
    /// drives inner mutations (to observe the verbatim re-emit) needs a way to
    /// reach it after the move. This `#[doc(hidden)]` accessor provides exactly
    /// that — it is **not** advertised surface (the crate's `_for_test`
    /// posture). It exposes only a shared `&M`, so it
    /// cannot break the proxy's invariants; the W-42.1 witness uses it to fire
    /// inner changes through the real notify path.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn inner_ref_for_test(&self) -> &M {
        &self.inner
    }
}

impl<M, U, F> ListModel for MappedListModel<M, U, F>
where
    M: ListModel,
    U: Clone + 'static,
    F: Fn(&M::Item) -> U + 'static,
{
    type Item = U;

    fn len_untracked(&self) -> usize {
        // A 1:1 projection has exactly the inner's length (DD-42b).
        self.inner.len_untracked()
    }

    fn retain_item(&self, index: usize) -> Option<crate::ItemRetention> {
        self.inner.retain_item(index)
    }

    fn item_untracked(&self, index: usize) -> Option<U> {
        // Lazy projection (DD-42b): fetch the inner item, then apply `F`. No
        // cached `Vec<U>` is consulted — the projected value is computed on
        // demand here. `None` (out of range / not-yet-materialized) maps to
        // `None`.
        self.inner.item_untracked(index).map(|it| (self.map)(&it))
    }

    // `is_empty()` is NOT overridden: the trait default `len() == 0` is correct
    // for a 1:1 projection (its emptiness mirrors the inner's).
}

impl<M, U, F> crate::ModelPublisher for MappedListModel<M, U, F>
where
    M: ListModel,
    U: Clone + 'static,
    F: Fn(&M::Item) -> U + 'static,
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

    /// Lazy projection: `item(i)` returns the `F`-applied value, `len()` mirrors
    /// the inner, and out-of-range maps to `None`.
    #[test]
    fn item_applies_projection_lazily() {
        let inner = VecModel::from(vec![1, 2, 3]);
        let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());
        assert_eq!(mapped.len(), 3);
        assert_eq!(mapped.item(0), Some("1".to_string()));
        assert_eq!(mapped.item(2), Some("3".to_string()));
        assert_eq!(mapped.item(3), None);
    }

    /// A downstream subscriber sees an inner change re-emitted VERBATIM.
    #[test]
    fn inner_change_re_emits_verbatim() {
        let inner = VecModel::from(vec![10, 20]);
        let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());

        let buf: StdRc<RefCell<Vec<ListChange>>> = StdRc::new(RefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = mapped.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });

        // Drive an inner insert; the mapped proxy must re-emit it identically.
        mapped.inner.push(30); // Inserted { start: 2, len: 1 }
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Inserted { start: 2, len: 1 }]
        );
    }
}
