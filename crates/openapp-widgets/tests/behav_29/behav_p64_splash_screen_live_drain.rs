//! BEHAVIORAL witness — Phase 6.4 ProAppStructural, entry **splash-screen**
//! (card **p64-10**).
//!
//! Authored at EXECUTION (now that `splash_screen` / `SplashScreen` /
//! `SplashHandle` exist) per the card's Acceptance gate "BEHAVIORAL acceptance"
//! section + the INDEX behavioral table. This is the band-aid-immune
//! *observable* half: it asserts REAL downstream state — the DRAINED
//! `(WindowId, WindowConfig)` off the production deferred-open queue and the
//! close-queue `WindowId` — NOT a return-value / `bool` / trace proxy.
//!
//! It mirrors `crates/openapp-platform/tests/misc_4/behav_p61_window_config_position.rs`
//! exactly (the production-dispatcher drain idiom), driving the splash builder
//! instead of a raw `WindowConfig`.
//!
//! ## Harness (real config state off the production queue — no live winit window)
//!
//! The drain/install helpers are reachable from this `openapp-widgets`
//! integration test via the existing `[dev-dependencies]` `openapp-platform`
//! `__test-support` feature (`crates/openapp-widgets/Cargo.toml:166`). In setup
//! we call `reset_deferred_creation_for_test_support()` then hold a
//! `ProductionDispatcherGuard` from
//! `install_production_dispatcher_for_test_support()`. The deferred-open /
//! deferred-close queues are per-thread thread-locals, so this file holds a
//! single `#[test]` that drives both halves (no cross-test thread-local
//! contention), and resets in setup + teardown.
//!
//! ## What this pins
//!
//! 1. `splash_screen(content, ..).position(..).show()` opens a
//!    CHROMELESS, ALWAYS-ON-TOP, POSITIONED window through the production path:
//!    exactly one `(WindowId, WindowConfig)` drains, with
//!    `effective_decorations() == false` (chromeless),
//!    `matches!(chrome, WindowChrome::None)`, `always_on_top == true`,
//!    `size == 640x480`, and `position == Some((120,80))` (a non-default
//!    origin). The drained production config IS the real observable — the same
//!    pair `OpenAppHandler::about_to_wait` would hand to
//!    `ActiveEventLoop::create_window`.
//! 2. `SplashHandle::dismiss()` enqueues a CLOSE for the splash window: the
//!    drained close-queue contains the opened `WindowId`. The close-queue entry
//!    is the real observable, NOT a `bool`.
//!
//! ## AP#18 (revert-replay)
//!
//! - Reverting `.chrome(WindowChrome::None)` back to the `Default` (decorated)
//!   chrome turns arm 1 RED (`effective_decorations()` becomes `true` and
//!   `chrome != None`).
//! - Deleting the `WindowHandle::close()` call from `SplashHandle::dismiss`
//!   turns arm 2 RED (the close queue is empty).
//! - Removing `.always_on_top(true)` / the size / the position thread turns the
//!   corresponding field assertion RED.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT weaken/invert its
//! assertions. It is an executable acceptance gate.
//!
//! ## Registry
//! docs/build/phase6.4-ProAppStructural/INDEX.md (entry `splash-screen`,
//! behavioral acceptance — the exec maker's deliverable for card p64-10).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::window::{
    drain_close_queue_for_test_support, drain_deferred_queue_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::WindowChrome;
use openapp_widgets::{spacer, splash_screen};

/// p64-10 behavioral: `splash_screen(content).show()` round-trips a chromeless,
/// always-on-top, positioned `WindowConfig` through the production deferred-open
/// path, AND `SplashHandle::dismiss()` enqueues a close for the splash window.
#[test]
fn behav_p64_splash_screen_chromeless_always_on_top_positioned_then_dismiss_closes() {
    // ── Setup: clean per-thread deferred-creation state + dispatcher. ─────
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _guard = install_production_dispatcher_for_test_support();

    // ── ARM 1 — open a chromeless always-on-top positioned splash. ────────
    let dims = Size {
        width: 640.0,
        height: 480.0,
    };
    let origin = Point::new(120.0, 80.0);

    let handle = splash_screen(spacer(), dims)
        .position(origin)
        .show()
        .expect("SplashScreen::show with a production dispatcher returns Ok");
    let opened_id = handle.id();

    // Drain the production deferred-creation queue: this is the exact
    // `(WindowId, WindowConfig)` the production `about_to_wait` drain would
    // hand to `ActiveEventLoop::create_window`. The drained config's fields are
    // the real downstream observable.
    let pending = drain_deferred_queue_for_test_support();
    assert_eq!(
        pending.len(),
        1,
        "p64-10: exactly one splash window was enqueued through the production dispatcher"
    );
    let (queued_id, config) = &pending[0];
    assert_eq!(
        *queued_id, opened_id,
        "p64-10: the queued entry carries the opened splash WindowId"
    );

    // CHROMELESS — the policy that drives effective_decorations() == false.
    assert!(
        !config.effective_decorations(),
        "p64-10: the drained splash config is CHROMELESS — \
         effective_decorations() == false (driven by .chrome(WindowChrome::None); \
         AP#18: reverting chrome to Default makes this true and re-REDs)"
    );
    assert!(
        matches!(config.chrome, WindowChrome::None),
        "p64-10: the drained splash config carries chrome == WindowChrome::None \
         (the chromeless splash policy)"
    );
    // ALWAYS-ON-TOP — the splash/palette window level.
    assert!(
        config.always_on_top,
        "p64-10: the drained splash config is always_on_top == true (the splash \
         floats above ordinary app windows)"
    );
    // SIZE + non-default POSITION survived the production open path.
    assert_eq!(
        config.size, dims,
        "p64-10: the drained splash config carries the requested size 640x480"
    );
    assert_eq!(
        config.position,
        Some(origin),
        "p64-10: the drained splash config carries the non-default origin \
         (120,80) — band-aid-immune: a builder that never set position would \
         drain None"
    );

    // ── ARM 2 — dismiss() enqueues a CLOSE for the splash window. ─────────
    // The close queue starts empty (nothing closed yet).
    assert!(
        drain_close_queue_for_test_support().is_empty(),
        "p64-10: no close request before dismiss()"
    );
    handle.dismiss();
    let closes = drain_close_queue_for_test_support();
    assert!(
        closes.contains(&opened_id),
        "p64-10: SplashHandle::dismiss() enqueues a CloseRequest for the splash \
         WindowId via WindowHandle::close() (band-aid-immune: the close-queue \
         entry is the real observable, NOT a bool; AP#18: deleting the close call \
         leaves this queue empty and re-REDs)"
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
