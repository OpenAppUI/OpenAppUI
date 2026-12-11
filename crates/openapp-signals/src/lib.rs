//! Reactive primitives — signals, derived signals, and effects.
//!
//! The crate ships a thread-local reactive runtime in the SolidJS style.
//! [`Signal<T>`] is an owning, reference-counted handle over a slotmap-backed
//! registry (V2: `clone()` co-owns the cell; the last drop reclaims it);
//! reads subscribe the active computation; writes enqueue invalidation that
//! a per-frame [`SignalRuntime::flush`] drains in write rounds — within
//! a round the dirty derived
//! subgraph is Kahn-ranked and run once, then dirty effects run once and a
//! new round opens if they wrote. A computation that re-runs past
//! the iteration cap (8) is quarantined for the rest of the flush and
//! reported — panic in debug, `log::error!` in release — and a flush that
//! spends more than the round budget (64) is a runaway and is reported the
//! same way; either way the flush still leaves the graph quiescent, and
//! [`SignalRuntime::last_flush_report`] makes both visible to the host
//! without a `log` sink.
//!
//! The runtime is
//! main-thread-only — `Signal<T>` is `!Send` (via `PhantomData<*const T>`)
//! AND every public API entry point asserts `ThreadId` equality in debug
//! builds. Cross-thread state uses the channel-poll pattern (see the
//! [`effect()`] rustdoc and `tests/cross_thread_channel_poll.rs`).
//!
//! The two pieces of the contract worth knowing before reading the source:
//!
//! 1. **`derived` returns [`ReadSignal<T>`]** — there is no separate `Memo<T>`
//!    type. One cell type, two handles: [`Signal<T>`] carries the mutators,
//!    [`ReadSignal<T>`] does not. Internal memoization lives on the `derived`
//!    path, and its bound is `T: Clone + MemoEq + 'static` — a TOTAL equality
//!    (reflexive, `NaN` included), because `PartialEq`'s missing reflexivity
//!    silently defeated the memo for every `NaN`-valued derived. Any source
//!    signal exposes the same read-only view through
//!    [`Signal::read_only`]; [`derived_with_eq`] takes the comparison
//!    explicitly for a type that cannot implement [`MemoEq`].
//! 2. **`SignalRuntime` is one type**: associated `flush()` /
//!    `has_pending()` are the minimum the widget runtime needs. `pub(crate)`
//!    `widget_subscriptions` / `unregister_widget` (Q40) extend the surface
//!    crate-privately for the widget runtime's drop-handler.

#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

mod aggregate_binding;
mod binding;
mod edit_session;
pub use aggregate_binding::{AggregateBinding, AggregateEdit, AggregateValue};
pub use edit_session::{EditSession, EditSessionError, ValueEdit};
mod derived;
mod effect;
#[cfg(any(test, feature = "__test-support"))]
pub mod evaluation_probe;
mod read_observer;
pub use read_observer::{ReadObserver, ReadObserverSnapshot};
mod event;
mod field_tag;
mod graph;
mod maybe_signal;
mod read_signal;

// C-11 (AMENDMENTS A5): the public `LeakCheck` __test-support harness. Gated the
// same way as the count accessors it reads (`signal_count` etc.) so it never
// enters the stable v0.1 release API.
#[cfg(any(test, feature = "__test-support"))]
pub mod leak_check;

pub mod leak_sentinel;

// The memo-equality declarations for THIS crate's own public value types
// (`SignalId`, `ScopeId`, `FieldTag`, `MintKind`). Impl-only, so the module is
// private — the impls are visible wherever the types are. See its docs for why
// the crate that defines `derived` is also one of `derived`'s consumers.
mod memo_eq_impls;

mod runtime;
mod scope;
mod signal;
mod subscribers;

pub use binding::{SignalBinding, SignalBindingId, SignalEdit};
pub use derived::{derived, derived_with_eq};
pub use effect::{effect, guarded_effect, guarded_root_effect, root_effect, EffectHandle};
pub use event::{Event, EventSubscription};
pub use field_tag::FieldTag;
pub use graph::{PanicOrigin, PanicOriginKind};
pub use maybe_signal::MaybeSignal;

// The memo-equality tier. Declared in `openapp-geo` — the zero-dependency
// bottom of the graph — so that EVERY crate owning a public value type can
// name the trait and declare that type usable as a `derived` output, without
// an `openapp-signals` edge (`openapp-paint`, `openapp-icons`, `openapp-model`,
// `openapp-a11y`, `openapp-net` have none, and giving the Layer-5 render
// backend a Layer-3 reactive dependency would invert the layering). Re-exported
// here (and through the umbrella) because `derived`'s bound is the reason the
// traits exist: `openapp_signals::MemoEq` is the canonical user-facing path.
// See `openapp_geo::memo_eq` for the full rationale.
pub use openapp_geo::memo_eq::{MemoEq, ReflexiveEq};

#[doc(inline)]
pub use openapp_geo::{memo_eq_fields, reflexive_eq};
pub use read_signal::{ReadSignal, WeakReadSignal};
pub use runtime::{
    FlushReport, PaintDebtReceipt, SignalRuntime, SubscriptionOwnerGuard, WakeWindowScope,
    WidgetTrackingGuard,
};
pub use scope::{current_scope, ScopeContext, ScopeId, SignalScope};
pub use signal::{Signal, SignalId, SignalSetFallback, WeakSignal};

/// Declare this crate's owned test-state resets as std-only data (workspace-only,
/// outside semver); `openapp_test_worker::reset_registry::declare` composes them.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn __test_resets() -> openapp_trace::__test_reset::Declarations {
    openapp_trace::__test_reset::declarations(|registry| {
        leak_sentinel::register_resets(registry)?;
        runtime::register_resets(registry)
    })
}

/// A signal handle is `!Send` by design: its `Rc` token is the main-thread pin (see `Signal`'s `token` field).
/// The pin is a doctest pair: the first block names the type and compiles; the
/// second asks for `Send` and must not compile.
///
/// ```
/// fn named(_: Option<&openapp_signals::Signal<u32>>) {}
/// ```
///
/// ```compile_fail,E0277
/// fn assert_send<T: Send>() {}
/// assert_send::<openapp_signals::Signal<u32>>();
/// ```
#[allow(dead_code)]
mod auto_traits_not_send_signal {}
