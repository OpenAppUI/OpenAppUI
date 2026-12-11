//! A splash window shows its body with no app routing.
//!
//! `splash_screen(body).show()` opens a chromeless window and gives the body
//! to the framework for that window. The window that opens mounts that body
//! by itself: an app without a per-window body still shows the splash, and an
//! app with one is never asked for the splash window (its factory cannot
//! know the splash body and would mount the wrong content, or nothing).
//!
//! The observable is the splash window's mounted tree after the platform's
//! `window_created` and one frame, the way the native event loop delivers
//! them; the open request is the one the production dispatcher queued.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::window::{self, ProductionDispatcherGuard};
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{spacer, splash_screen, text};

const FRAME: Size = Size {
    width: 640.0,
    height: 480.0,
};

fn fresh_dispatcher() -> ProductionDispatcherGuard {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
        .expect("register reset owner");
    registry
        .reset_selected(&["openapp_platform::window::deferred_creation"])
        .expect("reset deferred creation");
    window::install_production_dispatcher_for_test_support()
}

/// Deliver `window_created` for the queued request of `id`, then draw a frame.
fn create_and_draw(app: &mut WidgetApp, id: WindowId, queued: &[(WindowId, WindowConfig)]) {
    let (_, config) = queued
        .iter()
        .find(|(queued_id, _)| *queued_id == id)
        .expect("the open request was queued");
    app.window_created(
        id,
        config,
        &window::empty_window_handle_for_test_support(id),
    );
    let mut painter = MockPainter::new();
    app.draw(id, &mut painter, FRAME);
}

/// The short type names mounted in `id`'s window, root first.
fn mounted(app: &WidgetApp, id: WindowId) -> Vec<&'static str> {
    let runtime = app.runtime(id).expect("the splash window has a runtime");
    let Some(root) = runtime.root() else {
        return Vec::new();
    };
    let arena = runtime.arena();
    std::iter::once(root)
        .chain(runtime.descendants(root).iter().copied())
        .filter_map(|w| arena.get(w).map(|widget| widget.type_name()))
        .map(|name| name.rsplit("::").next().unwrap_or(name))
        .collect()
}

#[test]
fn a_splash_window_mounts_its_body_in_an_app_without_a_per_window_body() {
    crate::common::on_main(|| {
        let _dispatcher = fresh_dispatcher();
        let mut app = WidgetApp::new(|| WidgetApp::root(spacer()));
        let splash = splash_screen(text("Loading"), FRAME)
            .show()
            .expect("show the splash through the production dispatcher");
        let id = splash.id();
        let queued = window::drain_deferred_queue_for_test_support();
        create_and_draw(&mut app, id, &queued);

        let names = mounted(&app, id);
        assert!(
            names.contains(&"Text"),
            "the splash window mounts the body handed to splash_screen() with no \
             app routing; mounted: {names:?}"
        );
        splash.dismiss();
        window::notify_window_close_observers_for_test_support(id);
    });
}

#[test]
fn an_apps_per_window_body_is_never_asked_for_the_splash_window() {
    crate::common::on_main(|| {
        let _dispatcher = fresh_dispatcher();
        let asked: Rc<RefCell<Vec<WindowId>>> = Rc::default();
        let mut app = WidgetApp::new(|| WidgetApp::root(spacer())).with_per_window_body({
            let asked = Rc::clone(&asked);
            move |id| -> Box<dyn Widget> {
                asked.borrow_mut().push(id);
                Box::new(spacer())
            }
        });
        let splash = splash_screen(text("Loading"), FRAME)
            .show()
            .expect("show the splash through the production dispatcher");
        let id = splash.id();
        let queued = window::drain_deferred_queue_for_test_support();
        create_and_draw(&mut app, id, &queued);

        assert!(
            !asked.borrow().contains(&id),
            "the app's per-window body must not be asked for the splash window \
             (it cannot know the splash body); asked for {:?}",
            asked.borrow()
        );
        let names = mounted(&app, id);
        assert!(
            names.contains(&"Text"),
            "the splash window mounts the splash body, not the app's per-window \
             body; mounted: {names:?}"
        );
        splash.dismiss();
        window::notify_window_close_observers_for_test_support(id);
    });
}
