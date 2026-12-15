//! **Adversarial conformance — Card Y (App-lifecycle adversity), splash cell.**
//!
//! Condition classes **C6** (async startup completes AFTER / racing the
//! dismiss) and **C3** (the splash window is torn down while the async boot is
//! still in flight).
//!
//! `SplashScreen` is the "show a chromeless startup window, boot the app
//! asynchronously, then dismiss the splash" primitive. The adversarial race the
//! shipped airtight witness
//! (`airtight_p64_splash_handle_drop_and_finite_origin.rs`) does NOT cover is
//! the INTERLEAVING of the two halves of the boot handshake:
//!
//!   - `SplashHandle::dismiss()` — self-cleans: drops the parked static body
//!     AND enqueues the window `close`.
//!   - the platform creating the splash window — the framework mounting the
//!     parked body once the event loop reaches the window-build phase.
//!
//! These can land in EITHER order (async startup can finish before or after the
//! app decides to dismiss). The documented `self_clean` idempotency contract
//! (`splash.rs`: re-running it finds no body left and the handle slot already
//! `None` (no second close enqueued)) must hold
//! under BOTH interleavings, with:
//!   - no double-close (the window is closed EXACTLY once — no orphaned close),
//!   - no orphaned body (the parking lot conserves back to baseline),
//!   - a dismissed splash never mounting its body into a now-closing window
//!     (dismiss-wins ⇒ the later window creation mounts no splash body),
//!   - a mounted splash still getting its window closed (startup-wins ⇒ dismiss
//!     still enqueues the close, so the window does not dangle open).
//!
//! Band-aid-immune observables ONLY: the drained close-queue `Vec<WindowId>`
//! (production deferred-close channel), the created window's mounted root, and
//! the `parked_window_body_count_for_test_support()` parked-body count — never
//! a bool / string / return flag.
//!
//! DO NOT delete / `#[ignore]` / weaken — adversarial conformance witness.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::window::{
    self, drain_close_queue_for_test_support, drain_deferred_queue_for_test_support,
    install_production_dispatcher_for_test_support, ProductionDispatcherGuard,
};
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_widget::{parked_window_body_count_for_test_support, WidgetApp};
use openapp_widgets::{spacer, splash_screen};

/// The production mount path: the platform's `window_created` for `id`,
/// delivered to an app with no per-window body. True when the window mounted
/// a body (the splash body it was handed).
fn create_window(id: WindowId) -> bool {
    let mut app = WidgetApp::new(|| WidgetApp::root(spacer()));
    app.window_created(
        id,
        &WindowConfig::default(),
        &window::empty_window_handle_for_test_support(id),
    );
    app.runtime(id).and_then(|runtime| runtime.root()).is_some()
}

const SPLASH: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// Reset per-thread deferred state, THEN install the production dispatcher, then
/// drain any residue. Order matters: `reset_deferred_creation_for_test_support`
/// CLEARS the installed dispatcher, so it MUST run BEFORE the install (mirrors
/// the shipped `airtight_p64_splash_handle_drop_and_finite_origin.rs` setup
/// order). Returns the guard the caller must hold for the duration of the test.
fn setup() -> ProductionDispatcherGuard {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let guard = install_production_dispatcher_for_test_support();
    drain_deferred_queue_for_test_support();
    drain_close_queue_for_test_support();
    guard
}

/// End-of-test drain (the guard drop unbinds the dispatcher; a plain drain keeps
/// the bounded queues from leaking into a sibling test sharing the thread).
fn clean_slate() {
    drain_deferred_queue_for_test_support();
    drain_close_queue_for_test_support();
}

// ═════════════════════════════════════════════════════════════════════════
// Scenario A — dismiss() WINS the race: the app dismisses the splash BEFORE
// async startup reaches the window-build phase. The later window creation must
// mount nothing (a dismissed splash must not mount its body into a closing window),
// and the window is closed exactly once.
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn dismiss_before_async_startup_take_leaves_no_orphan_body_and_one_close() {
    crate::common::on_main(|| {
        let _guard = setup();
        let baseline = parked_window_body_count_for_test_support();

        let handle = splash_screen(spacer(), SPLASH)
            .show()
            .expect("show() with a production dispatcher returns Ok");
        let id = handle.id();

        // The body IS parked (async startup has not yet taken it).
        assert!(
            parked_window_body_count_for_test_support() > baseline,
            "fixture guard: show() parks the static body before dismiss/take"
        );

        // ── dismiss() WINS — the app dismisses before async startup mounts. ──
        handle.dismiss();

        // POST 1 — the parked body is gone (dismiss self-cleaned it): a LATE
        // window creation must mount nothing — a dismissed splash must NOT mount
        // its body into a window that is already being closed (that
        // mounted-into-a-dead-window body is the orphan this race would produce).
        assert!(
            !create_window(id),
            "C6: after dismiss() wins the race, the late creation of splash window \
         {id:?} must mount no body — dismiss removed the parked body, so late \
         startup cannot mount an orphan body into the now-closing splash window."
        );

        // POST 2 — the window was closed EXACTLY once (no orphaned/dangling window,
        // no double-close from the later creation path).
        let closes = drain_close_queue_for_test_support();
        assert_eq!(
            closes.iter().filter(|&&w| w == id).count(),
            1,
            "C6/C3: dismiss() must enqueue EXACTLY ONE close for the splash window \
         {id:?}, even when a late window creation races behind it — got \
         {closes:?}."
        );

        // POST 3 — the parking lot conserves back to baseline (no leaked body).
        assert_eq!(
            parked_window_body_count_for_test_support(),
            baseline,
            "C6: after dismiss() + a late empty window creation, the parked bodies \
         return to baseline ({baseline}) — no orphaned parked body."
        );

        clean_slate();
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Scenario B — async startup WINS the race: the created window mounts the
// splash body BEFORE the app dismisses. dismiss() must
// still close the window (so a booted-then-dismissed splash never dangles),
// with no double-remove / underflow on the already-taken body.
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn async_startup_take_before_dismiss_still_closes_the_window_once() {
    crate::common::on_main(|| {
        let _guard = setup();
        let baseline = parked_window_body_count_for_test_support();

        let handle = splash_screen(spacer(), SPLASH)
            .show()
            .expect("show() returns Ok");
        let id = handle.id();

        // ── async startup WINS — the created window mounts the body first. ──
        assert!(
            create_window(id),
            "fixture guard: the created splash window mounts the parked body"
        );
        assert_eq!(
            parked_window_body_count_for_test_support(),
            baseline,
            "fixture guard: after the window mounted it, the parking lot is at baseline"
        );

        // No close yet — nothing dismissed/dropped.
        assert!(
            drain_close_queue_for_test_support()
                .iter()
                .all(|&w| w != id),
            "fixture guard: no close for {id:?} while the handle is alive and only the \
         body was taken"
        );

        // ── Now dismiss — the body is already gone, but the WINDOW must still be
        // closed (a mounted-then-dismissed splash must not dangle open). ──
        handle.dismiss();

        // POST 1 — dismiss still enqueues exactly one close, even though the body
        // was already taken by the winning async startup (self_clean's body-remove
        // is a no-op, but the handle-take-and-close still fires).
        let closes = drain_close_queue_for_test_support();
        assert_eq!(
            closes.iter().filter(|&&w| w == id).count(),
            1,
            "C3: when async startup already took the body, dismiss() must STILL close \
         the splash window {id:?} exactly once — the window must not dangle open \
         after a successful boot+dismiss. Got {closes:?}."
        );

        // POST 2 — no double-remove / underflow: the count stays at baseline.
        assert_eq!(
            parked_window_body_count_for_test_support(),
            baseline,
            "C3: dismiss() after the window mounted the body must not double-remove \
         — the parked-body count stays at baseline ({baseline})."
        );

        clean_slate();
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Scenario C — dismiss() then the consumed handle's Drop, RACED with a late
// take: the double-drop guard (self_clean's Option::take of the handle) must
// hold — the window is closed exactly once across dismiss + the fallback Drop,
// and a late window creation still mounts nothing. Extends the shipped no-double-close test
// with the interleaved async-startup take.
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn dismiss_then_drop_with_late_take_closes_once_and_never_reorphans() {
    crate::common::on_main(|| {
        let _guard = setup();
        let baseline = parked_window_body_count_for_test_support();

        let id = {
            let handle = splash_screen(spacer(), SPLASH)
                .show()
                .expect("show() returns Ok");
            let id = handle.id();
            // dismiss() consumes the handle (self_clean: body removed, close
            // enqueued, handle slot set to None). The value's Drop then runs at the
            // end of `dismiss` — it must be a no-op (handle already None).
            handle.dismiss();
            id
        };

        // A late window creation (the racing boot finishing after dismiss+Drop)
        // must still mount nothing — no re-orphaned body from the Drop path.
        assert!(
            !create_window(id),
            "C6: a late window creation after dismiss()+consumed-Drop must mount no \
         body — the Drop fallback must not re-park or resurrect the body."
        );

        // The window is closed EXACTLY once across dismiss() + its consumed Drop
        // (the Option::take double-drop guard) — not twice.
        let closes = drain_close_queue_for_test_support();
        assert_eq!(
            closes.iter().filter(|&&w| w == id).count(),
            1,
            "C3: dismiss() followed by the consumed handle's Drop must enqueue EXACTLY \
         ONE close for {id:?} (the self_clean Option::take guard prevents a second \
         close) — got {closes:?}."
        );

        assert_eq!(
            parked_window_body_count_for_test_support(),
            baseline,
            "C6/C3: after dismiss + Drop + a late window creation, the parked bodies \
         conserve to baseline ({baseline})."
        );

        clean_slate();
    });
}
