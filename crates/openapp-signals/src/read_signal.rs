//! [`ReadSignal<T>`] — the read-only reactive handle.

use std::marker::PhantomData;
use std::rc::Rc;

use crate::graph::ScopeKey;
use crate::runtime::assert_main_thread;
use crate::signal::{Signal, SignalId, SignalToken, WeakSignal};

/// A reactive handle with **no write surface**.
///
/// Same cell, same token, same subscription behavior as [`Signal<T>`] — the
/// only difference is what you can *do* with it: `get` / `peek` / `id` /
/// `downgrade` / `clone`, and nothing that mutates. There is no `set`, no
/// `update`, and no conversion back to a `Signal<T>`.
///
/// # Two producers
///
/// 1. **[`derived`](crate::derived) returns one.** A derived's value is a pure
///    function of its dependencies; its output cell is written *only* by its
///    own recompute. Handing back a writable handle was adversarial finding
///    **N2**: `d.set(999)` compiled, **stuck** (the recompute runs only when a
///    dep is dirty, so nothing repaired it) and propagated downstream as if it
///    had been derived — silent graph corruption with no panic and no
///    diagnostic. The return type now makes that write a compile error.
/// 2. **[`Signal::read_only`] produces one from a source.** This is the
///    access-control half: a module that owns a `Signal<T>` hands consumers a
///    `ReadSignal<T>` and keeps the write privilege to itself. The consumer
///    still subscribes, still re-renders, and *cannot* write behind the
///    owner's back.
///
/// # Ownership — identical to `Signal<T>`
///
/// `ReadSignal<T>` is an **owning** handle: it holds the same
/// `Rc<SignalToken>` a `Signal<T>` does, so cloning co-owns the cell and the
/// LAST handle to drop — `Signal` or `ReadSignal`, they share one strong
/// count — queues the cell (and, for a derived, its recompute computation) on
/// the reclaim graveyard. Holding a `ReadSignal` is therefore proof the cell
/// is alive, exactly as for `Signal`. See the [`Signal`] "Ownership" section
/// for the whole V2 token model; nothing about it changes here.
///
/// [`Self::downgrade`] yields a [`WeakReadSignal<T>`] — the non-owning
/// observer, whose `upgrade` returns a `ReadSignal<T>`. It deliberately does
/// **not** produce a `WeakSignal<T>`: a weak round-trip that handed back a
/// writable handle would be a hole straight through the read-only guarantee.
///
/// # `!Send`
///
/// ```compile_fail
/// use openapp_signals::ReadSignal;
/// fn assert_send<T: Send>() {}
/// assert_send::<ReadSignal<i32>>();   // must NOT compile
/// ```
///
/// # No write surface
///
/// ```compile_fail
/// use openapp_signals::{derived, Signal};
/// let src = Signal::new(1_i32);
/// let d = derived(move || src.get() * 2);
/// d.set(999);            // must NOT compile — `ReadSignal` has no `set`
/// ```
///
/// ```compile_fail
/// use openapp_signals::{derived, Signal};
/// let src = Signal::new(1_i32);
/// let d = derived(move || src.get() * 2);
/// d.update(|v| *v = 999); // must NOT compile — `ReadSignal` has no `update`
/// ```
pub struct ReadSignal<T: 'static> {
    /// The same owning token a [`Signal<T>`] carries. Held directly (rather
    /// than as an inner `Signal<T>`) so there is no field to hand out that
    /// would re-expose the mutators.
    pub(crate) token: Rc<SignalToken>,
    /// Owning-scope key AT MINT TIME — diagnostic provenance only, exactly as
    /// on [`Signal`].
    pub(crate) scope: ScopeKey,
    pub(crate) _marker: PhantomData<*const T>,
}

/// The handle's identity, `ReadSignal(<id>)` with the number of
/// [`SignalId::as_u64`]: formatting reads no value and tracks nothing, and
/// needs nothing of `T`. It is what lets a value that carries a handle (an
/// `Option<ReadSignal<T>>`, a struct with a handle field deriving `Debug`)
/// be written with the plain [`Signal::set`].
impl<T: 'static> std::fmt::Debug for ReadSignal<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ReadSignal({})", SignalId(self.token.key).as_u64())
    }
}

/// Cloning SHARES the cell — it bumps the token's `Rc` count, co-owning the
/// cell just as [`Signal::clone`] does.
impl<T: 'static> Clone for ReadSignal<T> {
    fn clone(&self) -> Self {
        ReadSignal {
            token: Rc::clone(&self.token),
            scope: self.scope,
            _marker: PhantomData,
        }
    }
}

impl<T: 'static> ReadSignal<T> {
    /// Crate-internal view as a `Signal<T>`, for the read paths this crate
    /// already implements there (`get` / `peek` / `id`).
    ///
    /// **Never public and never returned:** handing a `Signal<T>` out of a
    /// `ReadSignal<T>` would defeat the whole type. Every call site below
    /// consumes it inside the same expression.
    #[inline]
    fn as_signal(&self) -> Signal<T> {
        Signal {
            token: Rc::clone(&self.token),
            scope: self.scope,
            _marker: PhantomData,
        }
    }

    /// Read the current value, **subscribing** the active computation (and,
    /// inside a widget `paint()`/`layout()` body, registering the widget-side
    /// edge). Byte-for-byte [`Signal::get`] — see its rustdoc for the two
    /// independent tracking paths.
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        assert_main_thread();
        self.as_signal().get()
    }

    /// Read the current value **without** subscribing. Byte-for-byte
    /// [`Signal::peek`].
    pub fn peek(&self) -> T
    where
        T: Clone,
    {
        assert_main_thread();
        self.as_signal().peek()
    }

    /// This handle's stable identity — the same [`SignalId`] the underlying
    /// cell reports through [`Signal::id`]. A `Signal<T>` and every
    /// `ReadSignal<T>` taken from it share one id.
    pub fn id(&self) -> SignalId {
        assert_main_thread();
        self.as_signal().id()
    }

    /// Downgrade to a non-owning [`WeakReadSignal<T>`]. The weak handle does
    /// not keep the cell alive; upgrading returns `None` once the last owning
    /// handle (`Signal` or `ReadSignal`) has dropped.
    ///
    /// **Upgrading from inside a `derived` / `effect` body subscribes to the
    /// upgraded cell, and losing that dep FREEZES the subscriber** at the last
    /// value it computed — finally, with the body's `None` branch never
    /// published. See [`derived`](crate::derived)'s "A tracked dep that is
    /// RECLAIMED freezes this derived" section.
    pub fn downgrade(&self) -> WeakReadSignal<T> {
        assert_main_thread();
        WeakReadSignal {
            token: Rc::downgrade(&self.token),
            scope: self.scope,
            _marker: PhantomData,
        }
    }

    /// The cell key behind this read-only handle — the accessor the
    /// widget-subscription trampolines resolve their edges through (W5-RS-2).
    ///
    /// It REPLACES `Signal::signal_key_pub`, which existed for exactly those
    /// trampolines and has no remaining caller now that they take
    /// `impl Into<ReadSignal<T>>`: a widget edge is a read edge, so the
    /// read-only handle is where the key belongs. Crate-internal — exposing it
    /// publicly would hand out a route back to a writable handle, which is the
    /// whole of finding N2.
    pub(crate) fn signal_key(&self) -> crate::graph::SignalKey {
        self.token.key
    }

    /// **Framework-internal liveness probe** — see [`Signal::is_alive`]. Same
    /// contract, same `#[doc(hidden)]` rationale: a plumbing seam, NOT a
    /// public non-panicking read escape hatch.
    #[doc(hidden)]
    pub fn is_alive(&self) -> bool {
        self.as_signal().is_alive()
    }

    /// Test-support accessor: this signal's opaque `u64` key data. Mirrors
    /// [`Signal::id_for_test_support`] so a ship-gate test can partition
    /// `signal::set` trace events by a derived's output cell.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn id_for_test_support(&self) -> u64 {
        self.as_signal().id_for_test_support()
    }
}

/// Non-owning observer of a [`ReadSignal<T>`] — the read-only counterpart of
/// [`WeakSignal`].
///
/// `upgrade` yields a `ReadSignal<T>`, never a `Signal<T>`: the weak round
/// trip must not be a way to launder a read-only handle into a writable one.
pub struct WeakReadSignal<T: 'static> {
    token: std::rc::Weak<SignalToken>,
    scope: ScopeKey,
    _marker: PhantomData<*const T>,
}

impl<T: 'static> Clone for WeakReadSignal<T> {
    fn clone(&self) -> Self {
        WeakReadSignal {
            token: self.token.clone(),
            scope: self.scope,
            _marker: PhantomData,
        }
    }
}

impl<T: 'static> WeakReadSignal<T> {
    /// Attempt to recover an owning read-only handle. `None` once the last
    /// owning handle has dropped (the cell is reclaimed or queued for
    /// reclaim).
    ///
    /// Main-thread only, for the same reason as [`WeakSignal::upgrade`]: the
    /// `None` path returns without entering any guarded method, so the guard
    /// has to sit here.
    pub fn upgrade(&self) -> Option<ReadSignal<T>> {
        assert_main_thread();
        self.token.upgrade().map(|token| ReadSignal {
            token,
            scope: self.scope,
            _marker: PhantomData,
        })
    }
}

impl<T: 'static> Signal<T> {
    /// A read-only view of this signal — same cell, same subscriptions, no
    /// write surface.
    ///
    /// This is the API's access-control story. A module that owns state hands
    /// out `ReadSignal<T>` and keeps `Signal<T>` (the write privilege) to
    /// itself; consumers read and subscribe exactly as before but cannot write
    /// behind its back. It is the same conversion [`derived`](crate::derived)
    /// performs internally on its output cell.
    ///
    /// The returned handle **co-owns** the cell (it clones the same token), so
    /// it participates in the cell's lifetime like any other handle — see
    /// [`ReadSignal`]'s "Ownership" section.
    pub fn read_only(&self) -> ReadSignal<T> {
        assert_main_thread();
        ReadSignal {
            token: Rc::clone(&self.token),
            scope: self.scope,
            _marker: PhantomData,
        }
    }
}

/// Narrowing conversion — the [`Signal::read_only`] view, spelled as a
/// [`From`] so a read-only builder can take `impl Into<ReadSignal<T>>` and
/// accept a writable `Signal<T>`, a `ReadSignal<T>`, or a
/// [`derived`](crate::derived) output interchangeably.
///
/// One-way by design: there is no `From<ReadSignal<T>> for Signal<T>`.
impl<T: 'static> From<Signal<T>> for ReadSignal<T> {
    fn from(s: Signal<T>) -> Self {
        s.read_only()
    }
}

/// The BY-REFERENCE narrowings.
///
/// The widget-subscription trampolines take `impl Into<ReadSignal<T>>` so
/// a `derived(..)` output — which since the N2 fix is a `ReadSignal<T>`, and is
/// now the commonest cell class there is — can declare and introspect a widget
/// edge. Without these two impls that generalization would have forced every
/// existing `&signal` call site to be rewritten, or forced the trampolines to
/// consume a handle they only ever read. Both are cheap `Rc` bumps.
///
/// Still one-way: there is no `From<ReadSignal<T>> for Signal<T>` in any
/// spelling, by reference or by value.
impl<T: 'static> From<&Signal<T>> for ReadSignal<T> {
    fn from(s: &Signal<T>) -> Self {
        s.read_only()
    }
}

impl<T: 'static> From<&ReadSignal<T>> for ReadSignal<T> {
    fn from(s: &ReadSignal<T>) -> Self {
        s.clone()
    }
}

impl<T: 'static> WeakSignal<T> {
    /// Attempt to recover an owning **read-only** handle — the
    /// [`Signal::read_only`] of [`WeakSignal::upgrade`].
    ///
    /// Main-thread only. The guard is stated HERE rather than left to the
    /// delegates: `Signal::read_only` sits behind `Option::map` and never runs
    /// on the dead-handle path, so a transitive-guard argument does not cover
    /// this method's whole surface.
    pub fn upgrade_read_only(&self) -> Option<ReadSignal<T>> {
        assert_main_thread();
        self.upgrade().map(|s| s.read_only())
    }
}
