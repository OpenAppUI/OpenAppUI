//! BEHAVIORAL witness — Phase 6.1 B3 PLATFORM primitive (`openapp-platform`),
//! card **p61-09**.
//!
//! Authored at execution (when the `WindowConfig::position` field/builder and
//! `WindowHandle::outer_position` getter exist) per the card's Acceptance gate +
//! the INDEX behavioral table. This is the band-aid-immune *observable* half: it
//! asserts REAL downstream state, NOT a return-value/trace proxy.
//!
//! ## What this pins (the apply half — config state through the production path)
//!
//! `WindowConfig::position(Point)` must round-trip through the **production
//! deferred-open dispatcher** as real state — the same `(WindowId, WindowConfig)`
//! the production `OpenAppHandler::about_to_wait` drain would hand to
//! `winit::event_loop::ActiveEventLoop::create_window`. We:
//!   1. install the production dispatcher (`install_production_dispatcher_for_test_support`),
//!   2. `WindowHandle::open(WindowConfig::default().position(..).size(..))`,
//!   3. drain via `drain_deferred_queue_for_test_support`, and
//!   4. assert the DRAINED config carries `position == Some((120,80))` AND
//!      `size == 640x480` (the origin survives the production open path alongside
//!      the size).
//!
//! The drained config's `position` field is the real observable: a decoy
//! field/builder that did not actually set `self.position = Some(pos)` would
//! drain `None` here and re-RED.
//!
//! ## What this pins (the read half — outer_position registry forward / fallback)
//!
//! `WindowHandle::outer_position()` is a registry-backed forward to
//! `winit::window::Window::outer_position()`. Reading a live origin requires a
//! real winit window, which is NOT constructed in a headless platform unit test —
//! so the assertable observable here is the **stale-handle fallback**: a handle
//! minted via `empty_window_handle_for_test_support` (no live window in its
//! registry) MUST return `None`, exactly as `size()` returns `Size::default()`
//! for the absent-window case. This proves the getter forwards through the
//! registry and `None`s on an absent window (band-aid-immune: a stub that
//! returned `Some(_)` unconditionally, or that panicked, would fail here). The
//! full live-origin save/restore round-trip is **p61-10**'s deliverable (the
//! runtime wires a live window via the WidgetApp harness).
//!
//! ## The load-bearing `build_attributes -> with_position` observable
//!
//! The winit `WindowAttributes.position`-is-set assertion (the proof the field is
//! NOT dead) is pinned in the INLINE `app.rs` test
//! `build_attributes_threads_window_config_position_into_winit`, because
//! `OpenAppHandler::build_attributes` is `pub(crate)` and unreachable from an
//! external integration test. Together the two files cover the full Acceptance
//! gate: config-state round-trip (here) + the load-bearing winit wiring (inline).
//!
//! ## AP#18 (revert-replay)
//!
//! Removing the `position` field, the `position()` builder, or making the builder
//! a no-op turns the round-trip assertion below RED (the drained config carries
//! `None`). Dropping the `with_position` block from `build_attributes` re-REDs the
//! inline `app.rs` companion test. Removing `outer_position` is a *build* error
//! (the call below stops compiling), which is itself the strongest revert proof
//! for the read half.
//!
//! ## Single-threaded serialization
//!
//! The deferred-open queue + the production dispatcher are per-thread
//! thread-locals. This file holds a single `#[test]` that drives both halves so
//! there is no cross-test thread-local contention; it calls
//! `reset_deferred_creation_for_test_support` in setup (the same discipline as
//! `seam_lifecycle_multi_window_state_isolation.rs`).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{WindowConfig, WindowHandle, WindowId};

/// p61-09 behavioral: `WindowConfig::position` round-trips through the production
/// deferred-open path as real config state, AND `WindowHandle::outer_position`
/// returns `None` on a stale/empty handle (the registry-forward fallback).
#[test]
fn behav_p61_window_config_position_round_trips_and_outer_position_fallback() {
    // ── Setup: clean per-thread deferred-creation state. ──────────────
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _registry = install_production_dispatcher_for_test_support();

    // ── 1. APPLY HALF — open a window carrying a restored origin. ──────
    let origin = Point::new(120.0, 80.0);
    let dims = Size {
        width: 640.0,
        height: 480.0,
    };
    let handle = WindowHandle::open(WindowConfig::default().position(origin).size(dims))
        .expect("WindowHandle::open with production dispatcher returns Ok");
    let opened_id = handle.id();

    // Drain the production deferred-creation queue: this is the exact
    // `(WindowId, WindowConfig)` the production `about_to_wait` drain would
    // hand to `ActiveEventLoop::create_window`. The drained config's
    // `position` field is the real downstream observable.
    let pending = drain_deferred_queue_for_test_support();
    assert_eq!(
        pending.len(),
        1,
        "exactly one window was enqueued through the production dispatcher"
    );
    let (queued_id, queued_config) = &pending[0];
    assert_eq!(*queued_id, opened_id, "queued entry carries the opened id");

    // The ORIGIN survived the production open path as real state.
    assert_eq!(
        queued_config.position,
        Some(Point::new(120.0, 80.0)),
        "p61-09: WindowConfig::position(Some) survives the production deferred-open path \
         — the drained config carries the restored origin (band-aid-immune: a field that \
         the builder never set would drain None)"
    );
    // The SIZE survived alongside it (the position field is additive, not
    // displacing the existing size wiring).
    assert_eq!(
        queued_config.size,
        Size {
            width: 640.0,
            height: 480.0,
        },
        "p61-09: size is preserved alongside the new position field"
    );

    // ── 2. APPLY HALF — the OS-places-it default (position == None). ───
    let handle_default = WindowHandle::open(WindowConfig::default().size(dims))
        .expect("WindowHandle::open default returns Ok");
    let default_id = handle_default.id();
    let pending_default = drain_deferred_queue_for_test_support();
    assert_eq!(pending_default.len(), 1, "one default window enqueued");
    let (queued_default_id, queued_default_config) = &pending_default[0];
    assert_eq!(*queued_default_id, default_id);
    assert_eq!(
        queued_default_config.position, None,
        "p61-09: a config with no .position() drains None — the OS-places-it default \
         (the positional twin of a zero size letting the OS pick)"
    );

    // ── 3. READ HALF — outer_position stale-handle fallback. ───────────
    // A handle with no live window in its registry returns None, exactly as
    // size() returns Size::default() for the absent-window case. This proves
    // the getter forwards through the registry and None-fallbacks (not a stub
    // that returns Some unconditionally, not a panic on a stale handle).
    let stale = empty_window_handle_for_test_support(WindowId::from_raw(
        std::num::NonZeroU64::new(7).unwrap(),
    ));
    assert_eq!(
        stale.outer_position(),
        None,
        "p61-09: WindowHandle::outer_position() returns None on a handle with no live \
         window (the registry-forward stale-handle fallback, matching size()'s \
         Size::default() doctrine — never panics on a stale handle)"
    );

    // Leave the per-thread state clean for sibling tests.
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
}
