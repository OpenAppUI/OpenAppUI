//! **`window_size()` must report the WIDGET ROOT's committed box — including
//! when an in-canvas menu bar reserves the top of the window.**
//!
//! # The claim under test
//!
//! "`openapp::window_size()` reports the full window, but when an in-canvas
//! menu bar is rendered the widget root is 28px SHORTER — and the reported
//! size is not reduced. Any height derived from `window_size()` therefore
//! overflows the window by exactly the menu strip."
//!
//! # The mechanism
//!
//! `Runtime::layout` solves the root against a menu-bar-shrunk
//! `BoxConstraints` (root origin shifted to `y = MENU_BAR_STRIP_HEIGHT`,
//! `max.height` reduced by the same) so the user tree flows BELOW the strip the
//! overlay paint pass draws at `[y=0, y=28]`. `Runtime::tick`, however,
//! published the RAW platform `viewport` into the reactive `window_size`
//! signal. The two seams disagreed by exactly `MENU_BAR_STRIP_HEIGHT`.
//!
//! Both now route through `Runtime::user_viewport`, so the signal cannot drift
//! from the box it describes.
//!
//! # The assertion
//!
//! Two independent readings of the same quantity, taken through PUBLIC
//! surfaces, must agree:
//!
//! - `window_size()` — the handle captured at body-build time (the way an app
//!   sizing a layout off the window would read it).
//! - `SizeReporter` — the root container's COMMITTED size, published by the
//!   runtime after a real layout pass (the root box itself).
//!
//! This is band-aid-immune: it never names `28.0`, never asserts a literal
//! height, and never reads a `*_for_test` accessor. It pins the two seams to
//! EACH OTHER. Reverting the `tick` fix (publishing the raw `viewport` again)
//! turns the menu-bar arm RED by exactly the strip height (AP#18).
//!
//! The no-menu-bar arm is the control: it pins that the fix did NOT introduce a
//! blanket inset — with no menu bar registered, `window_size()` must still be
//! the full window.

#![forbid(unsafe_code)]

use std::sync::OnceLock;

use openapp::{container, MenuDef, Sizable, SizeReporter, WidgetApp};
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_platform_services::menu::registry;

// ── Singleton main-thread worker (signal thread-affinity) ─────────────
//
// The openapp-signals runtime is main-thread-pinned (`assert_main_thread`), and
// `cargo test` runs each `#[test]` on a fresh OS thread. Serializing every body
// through ONE worker thread is the in-tree idiom (mirrors
// `behav_menu_bar_status_bar_bottom_strip_repaints.rs`). It ALSO serializes the
// process-global menu registry these arms register into.

use openapp_test_worker::on_main;

/// Deliberately NOT the harness default — a distinctive size makes an accidental
/// pass on a coincidental default impossible to mistake for a real one.
const WINDOW: Size = Size {
    width: 1180.0,
    height: 820.0,
};

/// What one arm observed, through three independent public surfaces.
struct Probe {
    /// The ambient `openapp::window_size()` handle, captured at body-build time.
    window_size: Size,
    /// The root container's COMMITTED box, via `SizeReporter`.
    root_box: Size,
    /// The RS-3 facade `WindowHandle::window_size_signal()` mirror.
    facade: Size,
}

/// Build a `WidgetApp` whose root is a full-bleed container carrying `reporter`,
/// tick it, and read back the three surfaces.
///
/// `with_menu_bar` decides whether a `MenuDef` is registered for MAIN — i.e.
/// whether the runtime's in-canvas strip reserves the top of the window.
fn probe(with_menu_bar: bool) -> Probe {
    // Cross-arm isolation: the menu registry is a process-global thread-local
    // and both arms run on the SAME worker thread. Without this, the no-menu-bar
    // control arm would inherit the menu-bar arm's registration and vacuously
    // agree with it.
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owner");
        registry
            .reset_selected(&["openapp_platform_services::menu::registry"])
            .expect("reset after teardown")
    };

    let reporter = SizeReporter::new();
    let reported = reporter.size_signal();

    // `window_size()` resolves the ambient per-window scope, so it MUST be called
    // inside the body (the runtime installs the scope around `scope_run`). The
    // returned handle is `Clone` + scope-independent, so stashing it out is the
    // documented capture-at-build-time contract — this is exactly how an app
    // sizing a layout off the window reads it.
    let captured: OnceLock<openapp::ReadSignal<Size>> = OnceLock::new();
    let captured_ref = &captured;

    let body = move || {
        let _ = captured_ref.set(openapp::window_size());
        WidgetApp::root(
            container()
                .with_size_reporter(reporter.clone())
                .width(openapp::Dimension::Percent(1.0))
                .height(openapp::Dimension::Percent(1.0)),
        )
    };

    let app = WidgetApp::new_once(body);
    let app = if with_menu_bar {
        app.with_menu_bar(MenuDef::new("File", Vec::new()))
    } else {
        app
    };

    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // Several frames: the size reporter publishes after a REAL layout pass, and
    // the window-size signal is written at tick-top.
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    // Fixture guard — the arm actually got the menu-bar state it asked for. A
    // silently-unregistered menu bar would make the menu-bar arm a vacuous
    // duplicate of the control.
    assert_eq!(
        registry::get_menu_bar(WindowId::MAIN).is_some(),
        with_menu_bar,
        "fixture guard: menu-bar registration for MAIN must match the arm \
         (with_menu_bar = {with_menu_bar})"
    );

    let window_size = captured
        .get()
        .expect("body must have run and captured window_size()")
        .peek();

    Probe {
        window_size,
        root_box: reported.peek(),
        // RS-3 facade — the same value `WindowHandle::window_size_signal()`
        // hands out (`window_size_for` is documented as returning that same
        // canonical per-window signal).
        facade: openapp_platform::window_size_registry::window_size_for(WindowId::MAIN).peek(),
    }
}

// SEAM-TEST-TAXONOMY: cell=D1×L8; kind=behavioral-witness; mechanism=window_size-signal-equals-root-committed-box-under-in-canvas-menu-bar-inset
#[test]
fn window_size_equals_root_box_with_menu_bar() {
    on_main(|| {
        let Probe {
            window_size,
            root_box,
            facade,
        } = probe(true);

        assert_eq!(
            window_size, root_box,
            "window_size() must report the WIDGET ROOT's committed box. With an \
             in-canvas menu bar the runtime shifts the root down by the strip \
             and shrinks its constraints; publishing the raw platform viewport \
             over-reports the root's height by exactly the strip, so any layout \
             sized off window_size() overflows the window. \
             window_size()={window_size:?} root box={root_box:?}"
        );

        // The RS-3 facade is documented as a MIRROR of the ambient signal. It is
        // written from its own call site in `tick`, so it can drift
        // independently — pin it to the same box.
        assert_eq!(
            facade, root_box,
            "WindowHandle::window_size_signal()'s facade must mirror the same \
             root box as the ambient window_size() — publishing the raw viewport \
             here re-opens the divergence one level out. \
             facade={facade:?} root box={root_box:?}"
        );

        // Vacuity guard — this arm is only meaningful if the strip actually took
        // height from the root. If the root filled the whole window, the arm
        // would pass no matter what `tick` published.
        assert!(
            root_box.height < WINDOW.height,
            "vacuity guard: the in-canvas menu bar must genuinely shrink the \
             root below the window height, else this arm proves nothing \
             (root box={root_box:?} window={WINDOW:?})"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L8; kind=control-witness; mechanism=no-menu-bar-window-size-still-equals-full-window-root-box
#[test]
fn window_size_equals_root_box_without_menu_bar() {
    on_main(|| {
        let Probe {
            window_size,
            root_box,
            facade,
        } = probe(false);

        assert_eq!(
            window_size, root_box,
            "window_size() must equal the root box with no menu bar too \
             (window_size()={window_size:?} root box={root_box:?})"
        );
        assert_eq!(
            facade, root_box,
            "the RS-3 facade must mirror the root box with no menu bar too \
             (facade={facade:?} root box={root_box:?})"
        );

        // The control's teeth: with NO strip the root owns the WHOLE window, so
        // the fix must not have introduced a blanket inset.
        assert_eq!(
            window_size, WINDOW,
            "with no menu bar registered, window_size() must be the full window \
             — the inset must be conditional on the strip, not unconditional \
             (window_size()={window_size:?} window={WINDOW:?})"
        );
    });
}
