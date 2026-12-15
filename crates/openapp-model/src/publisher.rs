//! [`ModelPublisher`] / [`ModelChannels`] — every model contract carries ONE
//! publisher, and both of its channels come from it.
//!
//! A model has two channels: [`reactivity`](ModelChannels::reactivity) (the
//! invalidation the widgets track) and [`subscribe`](ModelChannels::subscribe)
//! (the precise deltas proxies and app code consume). If a contract asked the
//! implementor to write both, a model could answer them
//! from different publishers, or invalidate without a delta, and the two
//! would diverge. So a contract (`ListModel`, `TableModel`, `TreeNavigation` /
//! `TreeModel`, and the grid model `SparseGridModel`) requires only [`ModelPublisher::notifier`]; the
//! channels are PROVIDED by [`ModelChannels`], which has exactly one impl (the
//! blanket below) and cannot be overridden: a second impl conflicts with the
//! blanket (E0119) and its seal cannot be named outside this crate.

use crate::{ModelChange, ModelReactivity, Notifier, Subscription};

/// The one thing a model contract requires of its implementor: the model's
/// [`Notifier`].
///
/// Return a handle to the model's one publisher — every call the SAME publisher
/// (`self.notifier.clone()`; a [`Notifier`] clone is a cheap handle to it).
/// Publish every committed change through [`Notifier::notify`]; the channels
/// are provided from this notifier by [`ModelChannels`].
///
/// User-implementable: required `Change`, `notifier`; every other item has a default.
pub trait ModelPublisher {
    /// The change vocabulary the model publishes (`ListChange`, `TableChange`,
    /// `TreeChange`, `GridChange`); each model contract fixes it.
    type Change: ModelChange + Clone + 'static;

    /// The model's one publisher.
    fn notifier(&self) -> Notifier<Self::Change>;
}

mod sealed {
    /// The seal: implemented for every [`ModelPublisher`](super::ModelPublisher)
    /// by the blanket impl, nameable only inside this crate.
    pub trait Channels {}

    impl<T: super::ModelPublisher + ?Sized> Channels for T {}
}

/// Both channels of a model, PROVIDED from its [`ModelPublisher::notifier`].
///
/// Every model contract has this as a supertrait, so generic code (`M:
/// ListModel`) calls `model.reactivity()` / `model.subscribe(..)` directly;
/// code holding a concrete model type brings the methods into scope with `use
/// openapp_model::ModelChannels` (the `openapp` prelude carries it). Sealed,
/// with one blanket impl: no model writes its own channel.
pub trait ModelChannels: ModelPublisher + sealed::Channels {
    /// The tracked-read channel: the model's publisher's
    /// [`ModelReactivity`]. The same publisher for every call.
    fn reactivity(&self) -> ModelReactivity {
        self.notifier().reactivity()
    }

    /// Register `listener` for the model's precise changes, returning the RAII
    /// [`Subscription`] (dropping it unsubscribes). The same shape as
    /// [`Notifier::subscribe`]: pass the closure itself.
    ///
    /// Not callable on a `dyn` model (the listener is generic); code holding
    /// one subscribes through its [`notifier`](ModelPublisher::notifier).
    fn subscribe(&self, listener: impl FnMut(&Self::Change) + 'static) -> Subscription
    where
        Self: Sized,
    {
        self.notifier().subscribe(listener)
    }
}

impl<T: ModelPublisher + ?Sized> ModelChannels for T {}
