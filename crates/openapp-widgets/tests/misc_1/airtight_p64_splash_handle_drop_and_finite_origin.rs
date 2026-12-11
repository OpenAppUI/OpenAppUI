//! AIRTIGHT witness — Phase 6.4 ProAppStructural hardening, entry
//! **splash-screen** (card **SPLASH**, hunt bugs **#25** + **#26**).
//!
//! Two latent `SplashScreen` defects, fixed behind RED→GREEN behavioral
//! regression tests in `crates/openapp-widgets/src/splash.rs` ONLY.
//!
//! ## Bug #25 (P3) — a parked splash body leaks on drop-without-dismiss
//!
//! `SplashScreen::show` hands the static body to the framework, parked on the
//! current thread and keyed on the opened `WindowId`. That entry is removed
//! ONLY when the window is created (the framework mounts it) OR by
//! `SplashHandle::dismiss`. With the window never created and a handle dropped
//! WITHOUT calling `dismiss()`, the parked `Box<dyn Widget>` leaks for the
//! lifetime of the thread. The fix adds `impl Drop for
//! SplashHandle` that removes the parked body (and enqueues the close), so a
//! dropped-without-dismiss handle self-cleans.
//!
//! BAND-AID-IMMUNE OBSERVABLE: the real downstream count of parked bodies via
//! the published `parked_window_body_count_for_test_support()` accessor — NOT a source
//! string / bool / return value. After N fire-and-forget `show()`s whose handles
//! are dropped, the count for those ids is ZERO.
//!
//! AP#18 revert-replay: remove `impl Drop for SplashHandle` → the parked bodies
//! re-leak (the count stays at N), re-REDding this file.
//!
//! ## Bug #26 (P3) — `centered_in` lets a non-finite origin survive into config
//!
//! `SplashScreen::centered_in` (`splash.rs:161-166`) computes
//! `origin = ((screen − splash) / 2).max(0.0)`. `NaN.max(0.0) == 0.0` (safe),
//! but `+INFINITY.max(0.0) == +INFINITY` SURVIVES → an infinite window origin
//! flows into `WindowConfig.position`, then into winit's `with_position`. The fix
//! finitizes the derived origin (a non-finite derived coordinate → the window is
//! left un-positioned, `origin = None`, "let the OS pick"; finite coords clamp at
//! 0 as before).
//!
//! BAND-AID-IMMUNE OBSERVABLE: the DRAINED `(WindowId, WindowConfig)` off the
//! production deferred-open queue — `config.position` is `None` OR both coords
//! `.is_finite()`. We drive `+INFINITY` (NOT `NaN`, which `max` already absorbs
//! to 0 and would false-GREEN).
//!
//! AP#18 revert-replay: restore the raw `((screen − splash)/2).max(0.0)` origin
//! → the drained config carries `Some(Point { x: +INF, y: +INF })`, re-REDding
//! the finite-origin arm.
//!
//! ## DO NOT
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT weaken/invert its
//! assertions. It is an executable acceptance gate.
//!
//! ## Registry
//! docs/build/phase6.4-ProAppStructural/INDEX.md (entry `splash-screen`,
//! airtight hardening — card SPLASH).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::window::{
    self, drain_close_queue_for_test_support, drain_deferred_queue_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_widget::parked_window_body_count_for_test_support;
use openapp_widget::WidgetApp;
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
use proptest::prelude::*;

/// A non-default finite screen + splash size pair to center within.
const SCREEN: Size = Size {
    width: 1920.0,
    height: 1080.0,
};
const SPLASH: Size = Size {
    width: 640.0,
    height: 480.0,
};

// ─────────────────────────────────────────────────────────────────────────
// Bug #25 — drop-without-dismiss self-cleans the parked body.
// ─────────────────────────────────────────────────────────────────────────

/// N fire-and-forget `show()`s whose handles are dropped (no factory wired, no
/// `dismiss()`) → the parked bodies hold ZERO entries for those ids.
///
/// AP#18: removing `impl Drop for SplashHandle` re-leaks all N → the count
/// stays at N and this arm re-REDs.
#[test]
fn dropped_splash_handle_without_dismiss_removes_its_parked_body() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _guard = install_production_dispatcher_for_test_support();
    // Clear any sibling-test residue parked on this thread.
    drain_deferred_queue_for_test_support();
    drain_close_queue_for_test_support();
    let baseline = parked_window_body_count_for_test_support();

    // Fire-and-forget: each handle is dropped at the end of its block WITHOUT
    // dismiss() and WITHOUT a per-window factory taking the body. Pre-fix, each
    // leaks one parked Box<dyn Widget>.
    const N: usize = 5;
    for _ in 0..N {
        let handle = splash_screen(spacer(), SPLASH)
            .show()
            .expect("show() with a production dispatcher returns Ok");
        // Mid-scope: the body IS parked (show() inserted it).
        assert!(
            parked_window_body_count_for_test_support() > baseline,
            "SPLASH #25: show() must park the static body before the handle drops"
        );
        // handle drops here (no dismiss, no window mount).
        drop(handle);
    }

    assert_eq!(
        parked_window_body_count_for_test_support(),
        baseline,
        "SPLASH #25: a SplashHandle dropped without dismiss() (and with NO \
         per-window factory taking its body) must self-clean its parked body via \
         impl Drop — the parked bodies must return to baseline ({baseline}), but it \
         did NOT. (AP#18: removing impl Drop re-leaks all {N}.)"
    );

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    drain_close_queue_for_test_support();
}

/// EDGE: a SplashHandle dropped via Drop ALSO enqueues a close for its window
/// (the Drop self-clean is symmetric with dismiss() — the window doesn't dangle
/// open after its handle is gone). Band-aid-immune: the drained close-queue
/// entry, NOT a bool.
#[test]
fn dropped_splash_handle_enqueues_close_for_its_window() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _guard = install_production_dispatcher_for_test_support();
    drain_deferred_queue_for_test_support();
    drain_close_queue_for_test_support();

    let opened_id = {
        let handle = splash_screen(spacer(), SPLASH)
            .show()
            .expect("show() returns Ok");
        let id = handle.id();
        // No close yet — nothing dropped.
        assert!(
            drain_close_queue_for_test_support().is_empty(),
            "SPLASH #25: no close request while the handle is alive"
        );
        id
        // handle drops here.
    };

    let closes = drain_close_queue_for_test_support();
    assert!(
        closes.contains(&opened_id),
        "SPLASH #25: dropping a SplashHandle (no dismiss) must enqueue a \
         CloseRequest for its window via Drop, so the window does not dangle open \
         after its handle is gone — the close queue must contain {opened_id:?}, \
         but it did not."
    );

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    drain_close_queue_for_test_support();
}

/// EDGE: dismiss() then the (consumed) value's Drop must NOT double-remove or
/// double-close — dismiss() is the explicit path, Drop is the fallback. After
/// dismiss(), exactly ONE close is enqueued and the body is gone.
#[test]
fn dismiss_does_not_double_close_via_drop() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _guard = install_production_dispatcher_for_test_support();
    drain_deferred_queue_for_test_support();
    drain_close_queue_for_test_support();
    let baseline = parked_window_body_count_for_test_support();

    let handle = splash_screen(spacer(), SPLASH)
        .show()
        .expect("show() returns Ok");
    let opened_id = handle.id();
    handle.dismiss();

    let closes = drain_close_queue_for_test_support();
    assert_eq!(
        closes.iter().filter(|&&id| id == opened_id).count(),
        1,
        "SPLASH #25: dismiss() then the consumed handle's Drop must enqueue \
         EXACTLY ONE close for the window (Drop must not double-close after \
         dismiss already closed) — got {closes:?}"
    );
    assert_eq!(
        parked_window_body_count_for_test_support(),
        baseline,
        "SPLASH #25: dismiss() removes the parked body; Drop must be a no-op \
         afterward — count must be baseline ({baseline})"
    );

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    drain_close_queue_for_test_support();
}

/// EDGE: when the window mounts the body before the handle drops, Drop must
/// not re-remove (already gone) — and the body count is unchanged by the drop.
/// (The production mount path: the created window took the body, the handle
/// still dismisses/drops to close the window.)
#[test]
fn drop_after_window_mount_is_a_noop_on_body_count() {
    crate::common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _guard = install_production_dispatcher_for_test_support();
        drain_deferred_queue_for_test_support();
        drain_close_queue_for_test_support();
        let baseline = parked_window_body_count_for_test_support();

        let handle = splash_screen(spacer(), SPLASH)
            .show()
            .expect("show() returns Ok");
        let opened_id = handle.id();
        // The platform creates the splash window: the framework mounts the body
        // (takes it out of the parking lot) — the production mount path.
        assert!(
            create_window(opened_id),
            "SPLASH #25: the created splash window mounts the parked body"
        );
        assert_eq!(
            parked_window_body_count_for_test_support(),
            baseline,
            "SPLASH #25: after the window mounted the body, the parking lot is back to \
         baseline"
        );
        // Drop the handle — Drop must not panic / underflow on an already-removed id.
        drop(handle);
        assert_eq!(
            parked_window_body_count_for_test_support(),
            baseline,
            "SPLASH #25: dropping a handle whose body was already mounted must leave \
         the count at baseline ({baseline})"
        );

        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        drain_close_queue_for_test_support();
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Bug #26 — centered_in finitizes the derived origin.
// ─────────────────────────────────────────────────────────────────────────

/// `centered_in(Size{+INF, +INF})` driven through the production open path →
/// the drained config's position is `None` OR both coords `.is_finite()`.
///
/// We use `+INFINITY` (NOT `NaN`, which `max(0.0)` already absorbs to 0 and
/// would false-GREEN). AP#18: restoring the raw `.max(0.0)` origin drains
/// `Some(Point { x: +INF, y: +INF })` → this re-REDs.
#[test]
fn centered_in_infinite_screen_yields_finite_or_no_position() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _guard = install_production_dispatcher_for_test_support();
    drain_deferred_queue_for_test_support();
    drain_close_queue_for_test_support();

    let inf = Size {
        width: f32::INFINITY,
        height: f32::INFINITY,
    };
    let handle = splash_screen(spacer(), SPLASH)
        .centered_in(inf)
        .show()
        .expect("show() returns Ok");
    let _ = handle.id();

    let pending = drain_deferred_queue_for_test_support();
    assert_eq!(
        pending.len(),
        1,
        "SPLASH #26: exactly one splash window enqueued"
    );
    let (_id, config) = &pending[0];
    match config.position {
        None => { /* OK — un-positioned, OS picks. */ }
        Some(p) => assert!(
            p.x.is_finite() && p.y.is_finite(),
            "SPLASH #26: centered_in(+INF screen) must NOT let a non-finite \
             origin reach WindowConfig.position — got Some({p:?}). The derived \
             origin must be finitized (None or finite coords). (AP#18: the raw \
             ((screen − splash)/2).max(0.0) drains Some(+INF,+INF) and re-REDs.)"
        ),
    }

    // Drop the handle to clean up (also exercises the #25 Drop path).
    drop(handle);
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    drain_close_queue_for_test_support();
}

/// EDGE: a FINITE screen still centers correctly (the fix must not regress the
/// happy path). centered_in(1920x1080, splash 640x480) → ((1920-640)/2,
/// (1080-480)/2) = (640, 300).
#[test]
fn centered_in_finite_screen_centers_as_before() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _guard = install_production_dispatcher_for_test_support();
    drain_deferred_queue_for_test_support();
    drain_close_queue_for_test_support();

    let handle = splash_screen(spacer(), SPLASH)
        .centered_in(SCREEN)
        .show()
        .expect("show() returns Ok");
    let _ = handle.id();

    let pending = drain_deferred_queue_for_test_support();
    let (_id, config) = &pending[0];
    assert_eq!(
        config.position,
        Some(Point::new(640.0, 300.0)),
        "SPLASH #26: a finite screen must still center exactly — the finitize \
         fix must not regress the happy path"
    );

    drop(handle);
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    drain_close_queue_for_test_support();
}

/// EDGE: splash LARGER than the screen → the raw center is negative, clamped at
/// 0 on both axes (the pre-existing `.max(0.0)` behavior, preserved).
#[test]
fn centered_in_splash_larger_than_screen_clamps_to_zero() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _guard = install_production_dispatcher_for_test_support();
    drain_deferred_queue_for_test_support();
    drain_close_queue_for_test_support();

    let tiny_screen = Size {
        width: 100.0,
        height: 100.0,
    };
    let handle = splash_screen(spacer(), SPLASH) // 640x480 > 100x100
        .centered_in(tiny_screen)
        .show()
        .expect("show() returns Ok");
    let _ = handle.id();

    let pending = drain_deferred_queue_for_test_support();
    let (_id, config) = &pending[0];
    assert_eq!(
        config.position,
        Some(Point::new(0.0, 0.0)),
        "SPLASH #26: a splash larger than the screen clamps the origin to (0,0)"
    );

    drop(handle);
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    drain_close_queue_for_test_support();
}

// ─────────────────────────────────────────────────────────────────────────
// PROPTESTS — the invariants named in the card.
// ─────────────────────────────────────────────────────────────────────────

/// Build a SplashScreen, center it within `screen` (without showing — pure
/// compute), and return the derived origin. Mirrors what `centered_in` writes
/// into `WindowConfig.position`. We re-derive via the public builder so the
/// proptest exercises the REAL `centered_in` finitize path, then read it back
/// through `.show()`'s drain (band-aid-immune).
fn derived_origin(screen: Size, splash: Size) -> Option<Point> {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _guard = install_production_dispatcher_for_test_support();
    drain_deferred_queue_for_test_support();
    drain_close_queue_for_test_support();
    let handle = splash_screen(spacer(), splash)
        .centered_in(screen)
        .show()
        .expect("show() returns Ok");
    let _ = handle.id();
    let pending = drain_deferred_queue_for_test_support();
    let origin = pending.first().map(|(_, cfg)| cfg.position).unwrap_or(None);
    drop(handle);
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    drain_close_queue_for_test_support();
    origin
}

proptest! {
    /// TOTALITY: for ANY finite-or-non-finite screen/splash size, the derived
    /// origin is `None` OR both coords are finite AND >= 0 on both axes (the
    /// `.max(0.0)` floor is preserved for finite inputs).
    #[test]
    fn centered_in_origin_is_finite_and_nonneg_or_none(
        sw in prop::num::f32::ANY,
        sh in prop::num::f32::ANY,
        pw in 0.0f32..4000.0,
        ph in 0.0f32..4000.0,
    ) {
        let origin = derived_origin(
            Size { width: sw, height: sh },
            Size { width: pw, height: ph },
        );
        match origin {
            None => { /* OK — un-positioned. */ }
            Some(p) => {
                prop_assert!(
                    p.x.is_finite() && p.y.is_finite(),
                    "SPLASH #26: derived origin must be finite for ANY input; got {p:?}"
                );
                prop_assert!(
                    p.x >= 0.0 && p.y >= 0.0,
                    "SPLASH #26: derived origin must be >= 0 on both axes; got {p:?}"
                );
            }
        }
    }
}

proptest! {
    /// CONSERVATION: over a sequence of operations on distinct windows
    /// (show / then either dismiss, window mount, or drop), the parked-body
    /// count returns to baseline AS LONG AS every show is matched by one of
    /// {dismiss, mount, drop}. We always fully resolve each show (so the
    /// conservation identity bodies_remaining == #show − (#dismiss + #mount +
    /// #drop-with-fix) == 0 holds), proving the Drop arm closes the leak.
    #[test]
    fn splash_bodies_conserved_over_op_sequence(
        // 0 = dismiss, 1 = the window mounts it, 2 = drop-without-dismiss.
        ops in prop::collection::vec(0u8..3, 0..32),
    ) {
        let (remaining, baseline) = crate::common::on_main(move || {
        { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_platform::window::deferred_creation"]).expect("reset after fixture teardown") };
        let _guard = install_production_dispatcher_for_test_support();
        drain_deferred_queue_for_test_support();
        drain_close_queue_for_test_support();
        let baseline = parked_window_body_count_for_test_support();

        for op in &ops {
            let handle = splash_screen(spacer(), SPLASH)
                .show()
                .expect("show() returns Ok");
            let id = handle.id();
            match op {
                0 => handle.dismiss(),
                1 => {
                    assert!(create_window(id), "the created splash window mounts the parked body");
                    drop(handle); // Drop self-cleans the (already-mounted) entry: no-op.
                }
                _ => drop(handle), // Drop must self-clean the leak.
            }
            // Drain so the bounded queues never grow unbounded across the loop.
            drain_deferred_queue_for_test_support();
            drain_close_queue_for_test_support();
        }
        let remaining = parked_window_body_count_for_test_support();

        { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_platform::window::deferred_creation"]).expect("reset after fixture teardown") };
        drain_close_queue_for_test_support();
        (remaining, baseline)
        });

        prop_assert_eq!(
            remaining,
            baseline,
            "SPLASH #25: every show() matched by exactly one of \
             {{dismiss, mount, drop}} must conserve the parked bodies back to \
             baseline; the drop arm relies on impl Drop self-cleaning"
        );
    }
}
