//! Per-window [`ImeState`] registry — callback indirection.
//!
//! Mirrors the `FIND_BAR_STATES` precedent in [`crate::find_bar`].
//! Resolves a cross-crate layering problem:
//!
//! - [`crate::WindowHandle::ime_state`] lives in `openapp-platform`.
//! - The IME state machine that drives transitions
//!   (`openapp_widget::Runtime`) lives in `openapp-widget`, which
//!   depends on `openapp-platform`. The wrong-direction reach would
//!   cycle.
//! - Resolution: the runtime registers a per-window
//!   [`Signal<ImeState>`][openapp_signals::Signal] in this module's
//!   thread-local registry on construction and writes the latest
//!   state on every [`crate::ime::ImeTransition`]; the platform-side
//!   `WindowHandle` reads the same signal back through this module.
//!
//! Entry points:
//!
//! - [`register_window`] — the runtime calls this in `Runtime::new`.
//! - [`write_state`] — the runtime calls this on every transition
//!   (`PreeditChanged` / `Commit` / `Disabled` / `NoChange` is
//!   ignored — no observable change to publish).
//! - [`unregister_window`] — the runtime calls this in `Runtime::drop`.
//! - `window_ime_state_for` — crate-private; consumed by
//!   [`crate::WindowHandle::ime_state`].
//!
//! The registry holds ONE owning `Signal<ImeState>` facade handle per window
//! (C-9): under the v2 token model the handle itself keeps the facade cell
//! alive. [`ime_state_for`] / [`crate::WindowHandle::ime_state`] hand out an
//! [`ImeStateHandle`] — a `Clone`-not-`Copy` wrapper whose reads keep the
//! cell alive — never a bare writable `Signal<ImeState>`. The runtime's
//! own scope-bound IME cell is retired at window close; the facade cell is
//! instead reclaimed by REACHABILITY — `unregister_window` parks the value at
//! [`ImeState::Idle`] before dropping the registry clone, so outstanding reads
//! observe the parked identity and the cell frees once the last handle drops
//! (the no-runtime path still resolves to the shared process-global sentinel).

#![deny(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;

use openapp_signals::Signal;

use crate::ime::ImeState;
use crate::window::WindowId;

/// A cheap, `Clone`-not-`Copy` reactive handle over a per-window IME-state
/// facade cell. Returned by [`ime_state_for`] and
/// [`crate::WindowHandle::ime_state`].
///
/// Exposes only [`get`](Self::get) (subscribing read) and [`peek`](Self::peek)
/// (non-subscribing read) — deliberately NOT a bare `Signal<ImeState>`. The
/// wrapped owning `Signal` handle itself keeps its cell alive (the cell is
/// reclaimed once no handle reaches it); the no-runtime fallback wraps the
/// shared process-lifetime sentinel.
#[derive(Clone)]
pub struct ImeStateHandle {
    /// The owning read handle into the facade cell (a registered window's
    /// facade) or the shared process-lifetime sentinel. As a v2 owning
    /// handle it keeps the cell alive by itself — no separate guard.
    signal: Signal<ImeState>,
}

impl ImeStateHandle {
    /// Wrap a registered window's facade handle (a co-owning clone).
    fn from_facade(facade: Signal<ImeState>) -> Self {
        Self { signal: facade }
    }

    /// Wrap the shared no-runtime sentinel (kept alive by the cache).
    fn from_sentinel(sentinel: Signal<ImeState>) -> Self {
        Self { signal: sentinel }
    }

    /// Reactive read: subscribes the active computation so a transition
    /// re-fires it.
    pub fn get(&self) -> ImeState {
        self.signal.get()
    }

    /// Non-subscribing read of the current state.
    pub fn peek(&self) -> ImeState {
        self.signal.peek()
    }

    /// Test-support: the opaque id of the backing cell, for identity
    /// assertions (e.g. proving the no-runtime fallback reuses ONE sentinel).
    /// Not a `Signal<ImeState>` — cannot read/write the cell.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn id_for_test_support(&self) -> openapp_signals::SignalId {
        self.signal.id()
    }
}

thread_local! {
    /// Single, lazily-minted, never-disposed **fallback sentinel**
    /// `Signal<ImeState>` shared by every no-runtime read (an unregistered /
    /// closed window). Mirrors the accessibility-preferences singleton at
    /// `openapp-style/src/accessibility.rs:368`.
    ///
    /// # Why one shared sentinel (leak fix — fix61 bug #14)
    ///
    /// Both fallback paths — [`ime_state_for`] and
    /// [`crate::WindowHandle::ime_state`] — previously returned
    /// `Signal::new(ImeState::Idle)`, minting a brand-new default-scope signal
    /// cell on EVERY call. A consumer that polls IME state on a window with no
    /// registered runtime (a window that has closed, or `WindowId::MAIN`
    /// before its runtime registers) leaked one signal cell per read, unbounded
    /// for the process lifetime. Caching ONE window-agnostic sentinel here
    /// removes the leak: all fallback reads observe the same `Idle` cell.
    ///
    /// Under the v2 token model the cached handle in this cell is the OWNER:
    /// the sentinel lives for the process because the cache holds an owning
    /// clone, no matter which transient
    /// [`SignalScope`][openapp_signals::SignalScope] (e.g. a per-frame paint
    /// walk or a per-arm test scope) is active on the first read — scopes own
    /// computations, not cells.
    ///
    /// It is never written: the no-runtime contract is "reads always observe
    /// `Idle`" (`window.rs:807`). Registered windows resolve through
    /// [`WINDOW_IME_STATES`] instead and never touch this sentinel.
    static FALLBACK_IME_STATE: RefCell<Option<Signal<ImeState>>> = const { RefCell::new(None) };
}

/// Return the shared, lazily-constructed no-runtime fallback sentinel,
/// constructing it (in the never-disposed default scope) on first call.
///
/// Reused by BOTH fallback entry points so they hand out the SAME signal id
/// (no per-call allocation). See [`FALLBACK_IME_STATE`] for the leak rationale.
#[cfg_attr(debug_assertions, inline(never))]
fn fallback_ime_state() -> Signal<ImeState> {
    FALLBACK_IME_STATE.with(|cell| {
        if let Some(existing) = cell.borrow().as_ref() {
            return existing.clone();
        }
        // Slow path: mint once; the cached clone below is the owner.
        let sentinel = Signal::new(ImeState::Idle);
        *cell.borrow_mut() = Some(sentinel.clone());
        sentinel
    })
}

thread_local! {
    /// Per-thread, per-window IME-state signal registry. Populated by
    /// [`register_window`] from `openapp_widget::Runtime::new`; looked
    /// up by [`crate::WindowHandle::ime_state`] (via
    /// [`window_ime_state_for`]) to mint a `Signal<ImeState>`
    /// observable on the bound window.
    ///
    /// # Stale-safe RECLAIMABLE facade (zero-leak)
    ///
    /// The map stores ONE platform-owned owning `Signal<ImeState>` facade
    /// handle per window — NOT the runtime's own `ime_state_signal`. The
    /// runtime's signal is dropped when the window closes (the runtime
    /// drops), so a handle stashed from
    /// [`crate::WindowHandle::ime_state`] (the rustdoc invites stashing one
    /// in a long-lived `derived` label) must NOT depend on that cell.
    /// The facade cell is co-owned by this registry entry plus every
    /// handed-out [`ImeStateHandle`] and reclaims by REACHABILITY:
    /// [`unregister_window`] parks the value at [`ImeState::Idle`] before
    /// dropping the registry clone, so stashed reads gracefully observe the
    /// parked identity — never panicking — and the cell frees once the last
    /// stashed [`ImeStateHandle`] drops. This honors this module's "reads
    /// gracefully fall back via the unregister path" contract and the
    /// `window.rs:787` stale-handle no-panic doctrine, with zero
    /// unreachable cells.
    ///
    /// The runtime publishes every IME transition through [`write_state`]
    /// (its only registry write path — it never reads or writes its own
    /// `ime_state_signal` field directly), so the facade is always
    /// current while the runtime is alive.
    pub(crate) static WINDOW_IME_STATES: RefCell<HashMap<WindowId, Signal<ImeState>>> =
        RefCell::new(HashMap::new());
}

/// Register a per-window [`Signal<ImeState>`] with the platform-side
/// registry. Called by `openapp_widget::Runtime::new` immediately
/// after the runtime allocates its per-window signals.
///
/// Idempotent in shape: re-registering for the same `window_id`
/// replaces the prior entry (the runtime is single-instance per
/// window; re-registration only happens in __test-support paths that
/// re-construct a runtime for the same id).
///
/// `#[doc(hidden)]` — this is a cross-crate plumbing seam, not a
/// user-facing API. The canonical user surface is
/// [`crate::WindowHandle::ime_state`].
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn register_window(window_id: WindowId, signal: Signal<ImeState>) {
    // C-9: store a separate FACADE cell (seeded from the runtime's current
    // state), NOT the runtime's own `signal`. Under the v2 token model the
    // registry's owning handle keeps the facade cell alive across the
    // runtime's per-window scope, so handles handed out by
    // `WindowHandle::ime_state()` never read a dead cell post-close — and the
    // cell reclaims by reachability once every handle plus this registry
    // clone drops. The runtime drives all IME transitions through
    // `write_state` (it never touches its own `ime_state_signal` field), so
    // the facade stays current without bridging the source.
    let facade = Signal::new(signal.peek());
    WINDOW_IME_STATES.with(|cell| {
        cell.borrow_mut().insert(window_id, facade);
    });
}

/// Write the latest [`ImeState`] for `window_id` to the registered
/// signal. No-op if no signal has been registered for the window
/// (__test-support `WindowHandle`s without a bound runtime, or
/// post-`unregister_window` calls).
///
/// `#[doc(hidden)]` — cross-crate plumbing seam. Called by
/// `openapp_widget::Runtime` on every IME state transition
/// (`dispatch_ime_composition` / `dispatch_ime_commit`).
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn write_state(window_id: WindowId, state: ImeState) {
    // Resolve a co-owning clone OUTSIDE the WINDOW_IME_STATES borrow, then
    // `set` with the registry borrow released.
    let sig = WINDOW_IME_STATES.with(|cell| cell.borrow().get(&window_id).cloned());
    if let Some(sig) = sig {
        sig.set(state);
    }
}

/// Remove the per-window IME-state signal from the platform-side
/// registry. Called by `Runtime::Drop`. Outstanding
/// [`crate::WindowHandle::ime_state`] reads after this returns fall
/// back to a fresh `Signal::new(ImeState::Idle)` (see
/// [`window_ime_state_for`]).
///
/// `#[doc(hidden)]` — cross-crate plumbing seam.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn unregister_window(window_id: WindowId) {
    // C-9 ordering: PARK the value at identity (`Idle`) while the registry's
    // owning handle is still alive, THEN drop it. Any handle stashed from
    // `WindowHandle::ime_state()` while the
    // runtime was alive holds another owning clone and keeps the cell alive at
    // the parked identity — reading `ImeState::Idle` gracefully, never the last
    // mid-composition state, never a panic; the cell reclaims only when that
    // last handle drops.
    let removed = WINDOW_IME_STATES.with(|cell| cell.borrow_mut().remove(&window_id));
    if let Some(facade) = removed {
        if !matches!(facade.peek(), ImeState::Idle) {
            facade.set(ImeState::Idle);
        }
        // Drop the registry's owning handle LAST — after the park write.
        drop(facade);
    }
}

/// Look up the per-window facade by id, wrapped in an [`ImeStateHandle`].
/// Returns `None` if no runtime has registered for the given window
/// (__test-support `WindowHandle`s that never bound a runtime, or reads after
/// `unregister_window` ran).
///
/// Crate-private: the only consumers are [`crate::WindowHandle::ime_state`]
/// and [`ime_state_for`].
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn window_ime_state_for(window_id: WindowId) -> Option<ImeStateHandle> {
    WINDOW_IME_STATES.with(|cell| {
        cell.borrow()
            .get(&window_id)
            .map(|facade| ImeStateHandle::from_facade(facade.clone()))
    })
}

/// Public counterpart to [`crate::WindowHandle::ime_state`] for callers
/// that do NOT hold a [`crate::WindowHandle`]. Returns the per-window
/// `Signal<ImeState>` registered by `Runtime::new`; falls back to a
/// fresh `Signal::new(ImeState::Idle)` when no runtime has registered
/// for `window_id`.
///
/// Exists so that example
/// apps can read the IME state of their main window — winit owns
/// `WindowId::MAIN`'s creation, so user code never holds a
/// `WindowHandle::main()`. `ime_state_for(WindowId::MAIN)` closes the
/// gap.
///
/// Behaviour parity with [`crate::WindowHandle::ime_state`]: resolves the same
/// canonical per-window facade cell (registered once per window per runtime), so
/// subscribers observe the same updates regardless of the entry point — and
/// the handle is stale-safe (reads `ImeState::Idle` after the
/// window closes rather than panicking) AND reclaimable.
pub fn ime_state_for(window_id: WindowId) -> ImeStateHandle {
    // fix61 #14: on the no-runtime path reuse the shared process-global sentinel
    // (via `ImeStateHandle::from_sentinel`) instead of minting a fresh cell per
    // call — the sentinel is immortal by contract and needs no reclaim guard.
    window_ime_state_for(window_id)
        .unwrap_or_else(|| ImeStateHandle::from_sentinel(fallback_ime_state()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_bar::tests_support::on_main;
    use openapp_signals::SignalRuntime;
    use std::num::NonZeroU64;

    fn fresh_id(raw: u64) -> WindowId {
        WindowId::from_raw(NonZeroU64::new(raw).expect("non-zero"))
    }

    #[test]
    fn register_then_lookup_returns_signal_observing_transitions() {
        // Ledger #5: `register_window` now stores a default-scope FACADE
        // (not the runtime's scope-bound `sig`), so the handed-out signal
        // survives runtime drop without panicking. The contract the
        // registry guarantees is that the handed-out signal observes IME
        // transitions driven through the canonical `write_state` path —
        // NOT that it is byte-identical to the `sig` the runtime passed
        // in (that coupling is exactly what ledger #5 decouples). The
        // runtime never reads/writes its own `ime_state_signal` field
        // directly; it publishes only through `write_state`.
        on_main(|| {
            let id = fresh_id(101);
            let sig: Signal<ImeState> = Signal::new(ImeState::Idle);
            register_window(id, sig);
            let looked_up = window_ime_state_for(id).expect("registered above");
            // Drive a transition through the real publish path.
            write_state(
                id,
                ImeState::Composing {
                    preedit_text: "x".to_string(),
                    cursor_range: (0, 0),
                },
            );
            SignalRuntime::flush();
            assert!(matches!(looked_up.get(), ImeState::Composing { .. }));
            unregister_window(id);
        });
    }

    #[test]
    fn write_state_propagates_to_handed_out_signal() {
        // Ledger #5: `write_state` writes the facade the registry hands
        // out (resolved via `window_ime_state_for`), so reads through the
        // documented `WindowHandle::ime_state()` path observe the
        // transition. (The runtime's scope-bound `sig` is intentionally
        // decoupled — it is disposed at window close, which is why it is
        // NOT what reads resolve to.)
        on_main(|| {
            let id = fresh_id(102);
            let sig: Signal<ImeState> = Signal::new(ImeState::Idle);
            register_window(id, sig);
            write_state(
                id,
                ImeState::Composing {
                    preedit_text: "あ".to_string(),
                    cursor_range: (3, 3),
                },
            );
            SignalRuntime::flush();
            let handed_out = window_ime_state_for(id).expect("registered above");
            match handed_out.get() {
                ImeState::Composing { preedit_text, .. } => assert_eq!(preedit_text, "あ"),
                other => panic!("expected Composing, got {other:?}"),
            }
            unregister_window(id);
        });
    }

    #[test]
    fn write_state_unregistered_window_is_noop() {
        on_main(|| {
            // Never registered. write_state must not panic.
            let id = fresh_id(103);
            write_state(id, ImeState::Idle);
            assert!(window_ime_state_for(id).is_none());
        });
    }

    #[test]
    fn unregister_removes_entry() {
        on_main(|| {
            let id = fresh_id(104);
            let sig: Signal<ImeState> = Signal::new(ImeState::Idle);
            register_window(id, sig);
            assert!(window_ime_state_for(id).is_some());
            unregister_window(id);
            assert!(window_ime_state_for(id).is_none());
        });
    }
}
