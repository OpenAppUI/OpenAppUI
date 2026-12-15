//! The umbrella `WidgetApp` at launch: single instance, the startup splash and
//! the body's path to the app's locale service.
//!
//! - `single_instance` records the request; the identity is read when the
//!   launch claims, so `single_instance()` before `with_app_id(..)` claims under
//!   that identity, and an app with no identity at all runs unguarded instead
//!   of panicking.
//! - A launch the running instance accepted returns from `run_app` with
//!   `Ok(())` and without starting the event loop: the app value drops (its
//!   destructors run) and `main` returns normally.
//! - `with_splash` opens the splash when `run_app` configures the main window
//!   and closes it after the main window's first frame.
//! - The view body, which runs inside `WidgetApp::new`, reaches the app's own
//!   locale service through `app_locale_service()`.
//!
//! The observables are the kernel lock state and the mock host's forward spy
//! (single instance), a drop counter (clean exit), the production deferred
//! open/close queues (splash) and the shared locale signal (locale service).
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp::__private::{claim_single_instance, InstanceClaim};
use openapp::{text, App as _, Locale, LocaleService, WidgetApp, WindowChrome, WindowConfig};
use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::window::{self, ProductionDispatcherGuard};
use openapp_platform_services::{MockSingleInstanceService, SingleInstanceService};
use openapp_test_worker::on_main;

fn unique_app_id(leg: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    format!("com.example.launch-{leg}-{}-{nanos}", std::process::id())
}

fn argv() -> Vec<String> {
    vec![String::from("notes")]
}

/// Counts its drops: the witness that a value owned by the app was destroyed.
struct DropCount(Rc<Cell<u32>>);
impl Drop for DropCount {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[test]
fn single_instance_before_with_app_id_claims_under_that_identity() {
    on_main(|| {
        let app_id = unique_app_id("order");
        let host: Rc<dyn SingleInstanceService> = Rc::new(MockSingleInstanceService::new());
        let app = WidgetApp::new(|| WidgetApp::root(text("One")))
            .single_instance()
            .with_app_id(&app_id)
            .expect("a valid app id")
            .single_instance_service_for_test(Rc::clone(&host));
        // The claim `run_app` makes when it configures the app's own window.
        app.configure_window(app.primary_window(), &mut WindowConfig::default());

        let other = MockSingleInstanceService::new();
        match claim_single_instance(&other, &app_id, &argv()) {
            InstanceClaim::Forwarded => {}
            InstanceClaim::Primary(_) => panic!(
                "the app did not hold the lock under {app_id:?}: the request recorded \
                 before with_app_id must claim under the identity set after it"
            ),
            InstanceClaim::Unguarded(e) => panic!("the probe launch could not forward: {e}"),
        }
        drop(app);
        match claim_single_instance(&other, &app_id, &argv()) {
            InstanceClaim::Primary(_) => {}
            _ => panic!("dropping the app must release its lock"),
        }
    });
}

#[test]
fn an_app_without_identity_runs_unguarded_instead_of_panicking() {
    on_main(|| {
        assert!(
            openapp::app_identity::current().is_none(),
            "precondition: no identity installed in this test process"
        );
        let spy = Rc::new(MockSingleInstanceService::new());
        let host: Rc<dyn SingleInstanceService> = spy.clone();
        let app = WidgetApp::new(|| WidgetApp::root(text("One")))
            .single_instance()
            .single_instance_service_for_test(host);
        app.configure_window(app.primary_window(), &mut WindowConfig::default());
        assert!(
            spy.forwarded_args().is_empty(),
            "an app with no identity takes no lock and forwards nothing"
        );
    });
}

#[test]
fn a_forwarded_launch_returns_from_run_app_with_its_destructors_run() {
    on_main(|| {
        let app_id = unique_app_id("forward");
        let running = MockSingleInstanceService::new();
        let _primary = match claim_single_instance(&running, &app_id, &argv()) {
            InstanceClaim::Primary(lock) => lock,
            _ => panic!("precondition: the running instance takes the lock"),
        };

        let drops = Rc::new(Cell::new(0));
        let guard = DropCount(Rc::clone(&drops));
        let spy = Rc::new(MockSingleInstanceService::new());
        let host: Rc<dyn SingleInstanceService> = spy.clone();
        let app = WidgetApp::new(move || {
            let _owned_by_the_app = &guard;
            WidgetApp::root(text("Second launch"))
        })
        .with_app_id(&app_id)
        .expect("a valid app id")
        .single_instance()
        .single_instance_service_for_test(host);

        let result = openapp::run_app(WindowConfig::default(), app);
        assert!(
            result.is_ok(),
            "a forwarded launch returns Ok from run_app: {result:?}"
        );
        assert_eq!(
            drops.get(),
            1,
            "a forwarded launch drops the app (its destructors run) instead of exiting the process"
        );
        assert_eq!(
            spy.forwarded_args().len(),
            1,
            "the launch handed its argv to the running instance once"
        );
    });
}

fn fresh_dispatcher() -> ProductionDispatcherGuard {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
        .expect("register reset owner");
    registry
        .reset_selected(&["openapp_platform::window::deferred_creation"])
        .expect("reset deferred creation");
    window::install_production_dispatcher_for_test_support()
}

const SPLASH: Size = Size {
    width: 320.0,
    height: 200.0,
};

#[test]
fn a_startup_splash_opens_with_the_main_window_and_closes_after_its_first_frame() {
    on_main(|| {
        let _dispatcher = fresh_dispatcher();
        let mut app = WidgetApp::new(|| WidgetApp::root(text("Main")))
            .with_splash(openapp::splash_screen(text("Loading"), SPLASH));
        let main = app.primary_window();
        assert!(
            window::drain_deferred_queue_for_test_support().is_empty(),
            "precondition: nothing opens before run_app"
        );

        // `run_app` binds the dispatcher, then configures the main window.
        let mut main_config = WindowConfig::default();
        app.configure_window(main, &mut main_config);
        let queued = window::drain_deferred_queue_for_test_support();
        let splash: Vec<_> = queued
            .iter()
            .filter(|(id, config)| *id != main && matches!(config.chrome, WindowChrome::None))
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(
            splash.len(),
            1,
            "configuring the main window opens the splash once; queued: {:?}",
            queued.iter().map(|(id, _)| *id).collect::<Vec<_>>()
        );
        let splash = splash[0];

        app.window_created(
            main,
            &main_config,
            &window::empty_window_handle_for_test_support(main),
        );
        assert!(
            !window::pending_close_ids_for_test_support().contains(&splash),
            "the splash stays open until the main window has drawn a frame"
        );
        let mut painter = MockPainter::new();
        app.draw(
            main,
            &mut painter,
            Size {
                width: 400.0,
                height: 300.0,
            },
        );
        assert!(
            window::pending_close_ids_for_test_support().contains(&splash),
            "the main window's first frame closes the splash"
        );
        let _ = window::drain_close_queue_for_test_support();
    });
}

#[test]
fn the_view_body_reaches_the_apps_own_locale_service() {
    on_main(|| {
        let seen: Rc<RefCell<Option<LocaleService>>> = Rc::default();
        let app = WidgetApp::new({
            let seen = Rc::clone(&seen);
            move || {
                *seen.borrow_mut() = openapp::app_locale_service();
                WidgetApp::root(text("Body"))
            }
        })
        .translations(&[openapp::BUNDLED_WIDGET_CATALOGS]);
        let from_body = seen
            .borrow_mut()
            .take()
            .expect("the body, run inside WidgetApp::new, sees the app's locale service");
        let from_app = app.locale_service();

        let arabic: Locale = "ar".parse().expect("valid tag");
        from_body.set_locale(arabic.clone());
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            from_app.strings_locale_signal().get(),
            arabic,
            "a switch through the body's handle is the app's own switch"
        );
        let english: Locale = "en-US".parse().expect("valid tag");
        from_app.set_locale(english.clone());
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            from_body.strings_locale_signal().get(),
            english,
            "a switch through the app's handle reaches the body's handle"
        );
        drop(app);
    });
}

#[test]
fn accessibility_preferences_accepts_a_derived_read_signal() {
    on_main(|| {
        let settings = openapp::Signal::new(openapp::AccessibilityPreferences::default());
        let projected = openapp::derived(move || settings.get());
        let app =
            WidgetApp::new(|| WidgetApp::root(text("Prefs"))).accessibility_preferences(projected);
        drop(app);
    });
}
