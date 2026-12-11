//! Per-window [`Signal<Size>`] registry — the reactive-window-size cross-crate
//! bridge. EXACT structural clone of [`crate::ime_registry`] keyed on `Size`
//! instead of `ImeState`.
//!
//! Resolves the same layering call the IME bridge does:
//!
//! - [`crate::WindowHandle::window_size`] lives in `openapp-platform`.
//! - The `openapp_widget::Runtime` that owns the per-window viewport
//!   `Signal<Size>` (RS-1, `runtime.rs:629`) lives in `openapp-widget`, which
//!   depends on `openapp-platform`. The wrong-direction reach would cycle.
//! - Resolution: the runtime registers a per-window `Signal<Size>` here on
//!   construction and MIRROR-WRITES the latest logical-pixel viewport on every
//!   tick (RS-1's `Runtime::tick` producer site, `runtime.rs:8368`); the
//!   platform-side `WindowHandle` reads the same signal back.
//!
//! # The MIRROR-WRITE invariant (the single most error-prone point)
//!
//! Unlike `ime_registry`, which writes on a discrete TRANSITION
//! (`dispatch_ime_*` → `write_state`), the size facade must be written EVERY
//! CHANGED TICK alongside RS-1's producer (`runtime.rs:8368`), because the
//! window's size changes via OS resize events that the runtime observes as a
//! fresh `viewport` parameter — NOT as a state-machine transition. If the
//! runtime only `register_window`s once and never calls `write_size` again, the
//! facade FREEZES at its seed value and every `window_size()` subscriber
//! goes stale. The producer-side dedup (RS-1's `if peek() != vp` guard) keeps
//! the per-tick `write_size` from re-firing the signal when the size is
//! unchanged (doctrine #2) — so "mirror-write every changed tick" is cheap, not
//! a 60 Hz storm.
//!
//! # The stale-safe RECLAIMABLE facade invariant (zero-leak)
//!
//! `register_window` stores an owning `Signal<Size>` facade handle — under
//! the v2 token model the handle itself keeps the cell alive — NOT the
//! runtime's own RS-1 signal. The registry holds ONE
//! owning handle per window; [`window_size_for`] / `WindowHandle::window_size`
//! hand out a [`WindowSizeHandle`] (a `Clone`-not-`Copy` wrapper whose reads
//! keep the cell alive) — never a bare writable `Signal<Size>`.
//!
//! The runtime's own RS-1 signal drops at window close; a handle stashed from
//! `window_size()` (e.g.
//! captured into a long-lived `derived` label) must NOT depend on that
//! cell. The facade cell is instead reclaimed by REACHABILITY:
//! `unregister_window` parks the value at `Size::default()` BEFORE dropping the
//! registry's owning handle, so a stashed handle reads the parked identity (never
//! a stale last-size, never a panic, never another window's data) and the cell
//! reclaims only once the LAST stashed handle drops. Memory now exactly tracks
//! reachability — zero unreachable cells (C-9 flips the former
//! "window-facade leak-by-design" note to a solved precedent). This upholds the
//! `window.rs` stale-handle no-panic doctrine for the size surface too, exactly
//! as `ime_registry` does for IME state.
//!
//! # Logical pixels
//!
//! Every `Size` in this registry is LOGICAL pixels — the platform `to_logical`
//! boundary (`app.rs:936` → `draw(logical_size)` `:1003`) already converted
//! before the value reached the runtime. This module adds NO scale-factor math.

#![deny(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;

use openapp_geo::Size;
use openapp_signals::Signal;

use crate::window::WindowId;

/// A cheap, `Clone`-not-`Copy` reactive handle over a per-window viewport-size
/// facade cell (C-9). Returned by [`window_size_for`] and
/// [`crate::WindowHandle::window_size`].
///
/// Exposes only [`get`](Self::get) (subscribing read) and [`peek`](Self::peek)
/// (non-subscribing read) — deliberately NOT a bare `Signal<Size>`. The
/// wrapped owning `Signal` handle keeps its cell alive under the v2 token
/// model; the cell reclaims by reachability once the last handle drops
/// (module rustdoc).
#[derive(Clone)]
pub struct WindowSizeHandle {
    /// The owning read handle into the facade cell. As a v2 owning handle it
    /// keeps the cell alive by itself — no separate guard.
    signal: Signal<Size>,
}

impl WindowSizeHandle {
    /// Wrap an owning facade handle (a co-owning clone).
    fn from_facade(facade: Signal<Size>) -> Self {
        Self { signal: facade }
    }

    /// Reactive read: subscribes the active computation (a `derived`/`effect`
    /// body) so a mirror-write re-fires it.
    pub fn get(&self) -> Size {
        self.signal.get()
    }

    /// Non-subscribing read of the current value.
    pub fn peek(&self) -> Size {
        self.signal.peek()
    }

    /// Test-support: the opaque id of the backing cell, for identity
    /// assertions. Not a `Signal<Size>` — cannot read/write the cell.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn id_for_test_support(&self) -> openapp_signals::SignalId {
        self.signal.id()
    }
}

thread_local! {
    /// Per-thread, per-window viewport-size facade registry. Populated by
    /// [`register_window`] from `openapp_widget::Runtime::new`; mirror-written
    /// by [`write_size`] from `Runtime::tick`; looked up by
    /// [`crate::WindowHandle::window_size`] (via [`window_size_for`]).
    ///
    /// Stores ONE owning `Signal<Size>` facade handle per window (C-9): the
    /// cell reclaims by reachability once every handed-out
    /// [`WindowSizeHandle`] and this registry entry have dropped. `unregister_window`
    /// parks the value at `Size::default()` before dropping the registry entry,
    /// so stashed handles read the parked identity (never a panic) meanwhile.
    pub(crate) static WINDOW_SIZES: RefCell<HashMap<WindowId, Signal<Size>>> =
        RefCell::new(HashMap::new());
}

/// Register a per-window viewport-size facade. Called by
/// `openapp_widget::Runtime::new` immediately after the runtime allocates its
/// per-window RS-1 `window_size` signal. Stores a separate owning facade
/// `Signal<Size>` seeded from the runtime signal's
/// current value — NOT the runtime's signal itself (stale-safety;
/// zero-leak). Idempotent in shape: re-registering replaces (the prior
/// guard clone drops; its cell reclaims once any stashed handles from the prior
/// registration also drop).
///
/// `#[doc(hidden)]` — this is a cross-crate plumbing seam, not a user-facing
/// API. The canonical user surface is [`crate::WindowHandle::window_size`].
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn register_window(window_id: WindowId, signal: Signal<Size>) {
    // C-9: store a separate FACADE cell (seeded from the runtime's current
    // viewport), NOT the runtime's own `signal`. The registry's owning handle
    // keeps the facade cell alive across the runtime's per-window scope, so
    // handles handed out by `WindowHandle::window_size()` never read a dead
    // cell post-close — and the cell reclaims by reachability once every
    // handle plus this registry entry drops.
    let facade = Signal::new(signal.peek());
    WINDOW_SIZES.with(|cell| {
        cell.borrow_mut().insert(window_id, facade);
    });
}

/// Write the latest logical-pixel [`Size`] for `window_id` to the registered
/// facade. **Called EVERY changed tick** by `Runtime::tick` alongside RS-1's
/// producer write — NOT once at register time (a register-once registry freezes
/// the facade; see the module rustdoc MIRROR-WRITE invariant). No-op if no
/// signal has been registered (__test-support `WindowHandle`s without a bound
/// runtime, or post-`unregister_window` calls). The set is change-guarded
/// UPSTREAM by RS-1's `if peek() != vp` (doctrine #2), so an unchanged size does
/// not re-fire subscribers.
///
/// `#[doc(hidden)]` — cross-crate plumbing seam. Called by
/// `openapp_widget::Runtime::tick` on every changed viewport.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn write_size(window_id: WindowId, size: Size) {
    let span = openapp_trace::span_enter!("window_size::sync");
    // Resolve a co-owning clone OUTSIDE the WINDOW_SIZES borrow, then `set`
    // (which may drop the old payload + propagate subscribers) with the
    // registry borrow released.
    let sig = WINDOW_SIZES.with(|cell| cell.borrow().get(&window_id).cloned());
    if let Some(sig) = sig {
        sig.set(size);
    }
    openapp_trace::span_exit!(span);
}

/// Remove the per-window size facade. Called by `Runtime::Drop`. Parks the
/// value at the identity (`Size::default()`) BEFORE dropping the registry's
/// guard clone, so any handle stashed from `window_size()` while the runtime
/// was alive reads `Size::default()` gracefully after the runtime drops — never
/// a stale last-size, never a panic. The facade cell reclaims once the LAST
/// stashed handle also drops (reachability, C-9). Subsequent `window_size_for`
/// lookups fall back to a fresh reclaimable `Size::default()` handle.
///
/// `#[doc(hidden)]` — cross-crate plumbing seam.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn unregister_window(window_id: WindowId) {
    let span = openapp_trace::span_enter!("window_size::unregister");
    // C-9 ordering: PARK the value at identity (`Size::default()`) while the
    // registry's owning handle is still alive, THEN drop it. If any handle
    // stashed from `window_size()` is still live, it holds another owning
    // clone and keeps the cell alive at the
    // parked identity; the cell reclaims only when that last handle drops.
    // Removing the registry entry alone (before the park) would still be safe —
    // the handle we remove keeps the cell alive for the park write.
    let removed = WINDOW_SIZES.with(|cell| cell.borrow_mut().remove(&window_id));
    if let Some(facade) = removed {
        if facade.peek() != Size::default() {
            facade.set(Size::default());
        }
        // Drop the registry's owning handle LAST — after the park write.
        drop(facade);
    }
    openapp_trace::span_exit!(span);
}

/// Whether a runtime has registered `window`, read without constructing a
/// parked facade for a missing window (headless owner admission and the live
/// window lookup). Native admission uses RuntimeWindows.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn window_is_registered(window: WindowId) -> bool {
    WINDOW_SIZES.with(|windows| windows.borrow().contains_key(&window))
}

/// Public counterpart to [`crate::WindowHandle::window_size`] for callers that
/// do NOT hold a [`crate::WindowHandle`] (mirror `ime_state_for`). Returns a
/// [`WindowSizeHandle`] over the per-window facade registered by `Runtime::new`;
/// falls back to a fresh, reclaimable `Size::default()` handle when no runtime
/// has registered for `window_id`. This is also the source the accessor reads
/// back through.
///
/// Behaviour parity with [`crate::WindowHandle::window_size`]: resolves the same
/// canonical per-window facade cell (registered once per window per runtime), so
/// subscribers observe the same updates regardless of the entry point — and
/// the handle is stale-safe (reads `Size::default()` after the
/// window closes rather than panicking) AND reclaimable (the cell frees once the
/// last handle drops).
#[cfg_attr(debug_assertions, inline(never))]
pub fn window_size_for(window_id: WindowId) -> WindowSizeHandle {
    WINDOW_SIZES
        .with(|cell| {
            cell.borrow()
                .get(&window_id)
                .map(|facade| WindowSizeHandle::from_facade(facade.clone()))
        })
        // No runtime registered: hand out a fresh, self-owned reclaimable cell
        // (reads `Size::default()`; reclaims when this handle drops).
        .unwrap_or_else(|| WindowSizeHandle::from_facade(Signal::new(Size::default())))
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
    fn register_then_lookup_returns_facade_observing_writes() {
        // Ledger #5: `register_window` stores a default-scope FACADE (not the
        // runtime's scope-bound `sig`), so the handed-out signal survives
        // runtime drop without panicking. The contract is that the facade
        // observes viewport writes driven through the canonical `write_size`
        // path — NOT that it is byte-identical to the `sig` passed in.
        on_main(|| {
            let id = fresh_id(2101);
            let sig: Signal<Size> = Signal::new(Size::default());
            register_window(id, sig);
            let looked_up = window_size_for(id);
            // Drive a viewport change through the real publish path.
            write_size(
                id,
                Size {
                    width: 1280.0,
                    height: 720.0,
                },
            );
            SignalRuntime::flush();
            assert_eq!(
                looked_up.get(),
                Size {
                    width: 1280.0,
                    height: 720.0,
                }
            );
            unregister_window(id);
        });
    }

    #[test]
    fn write_size_propagates_to_facade() {
        // `write_size` writes the facade the registry hands out (resolved via
        // `window_size_for`), so reads through the documented
        // `WindowHandle::window_size()` path observe the new viewport.
        on_main(|| {
            let id = fresh_id(2102);
            let sig: Signal<Size> = Signal::new(Size::default());
            register_window(id, sig);
            write_size(
                id,
                Size {
                    width: 800.0,
                    height: 600.0,
                },
            );
            SignalRuntime::flush();
            let handed_out = window_size_for(id);
            assert_eq!(
                handed_out.get(),
                Size {
                    width: 800.0,
                    height: 600.0,
                }
            );
            unregister_window(id);
        });
    }

    #[test]
    fn write_size_unregistered_window_is_noop() {
        on_main(|| {
            // Never registered. write_size must not panic, and a fresh lookup
            // returns the default-seeded fallback facade.
            let id = fresh_id(2103);
            write_size(
                id,
                Size {
                    width: 640.0,
                    height: 480.0,
                },
            );
            // No runtime registered → `window_size_for` mints a default-seeded
            // fallback, unaffected by the no-op write above.
            assert_eq!(window_size_for(id).peek(), Size::default());
        });
    }

    #[test]
    fn unregister_removes_entry_and_parks_facade() {
        on_main(|| {
            let id = fresh_id(2104);
            let sig: Signal<Size> = Signal::new(Size::default());
            register_window(id, sig);
            // Capture the live facade BEFORE unregister, then drive it non-zero.
            let stashed = window_size_for(id);
            write_size(
                id,
                Size {
                    width: 1024.0,
                    height: 768.0,
                },
            );
            SignalRuntime::flush();
            assert_eq!(
                stashed.get(),
                Size {
                    width: 1024.0,
                    height: 768.0,
                }
            );

            unregister_window(id);
            SignalRuntime::flush();

            // The entry is gone: a fresh lookup mints a default-seeded fallback,
            // and the stashed facade is PARKED at `Size::default()` (never a
            // stale last-size, never a panic).
            assert_eq!(window_size_for(id).peek(), Size::default());
            assert_eq!(stashed.get(), Size::default());
        });
    }
}
