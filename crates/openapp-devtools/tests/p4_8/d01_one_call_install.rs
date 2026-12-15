//! D-01 — `install_devtools()` is the WHOLE setup.
//!
//! The owner's first live run (Ledger) opened the DevTools window BLACK: the
//! app called `install_devtools()` but had no `with_per_window_body` arm
//! routing `devtools_opened_window_id()` to `build_devtools_root_widget()`,
//! and nothing said so. The framework now mounts the DevTools root in the
//! DevTools window itself; an app's own per-window body keeps serving its
//! other windows and is never asked for the DevTools window.
use std::cell::RefCell;
use std::rc::Rc;

use openapp_paint::test_support::MockPainter;
use openapp_platform::window::{self, ProductionDispatcherGuard};
use openapp_platform::{App as _, WindowConfig, WindowHandle, WindowId};
use openapp_widget::{Widget, WidgetApp};

const SIZE: openapp_geo::Size = openapp_geo::Size {
    width: 1000.0,
    height: 650.0,
};

/// A fresh production dispatcher with no DevTools window left open by an
/// earlier test on this worker.
fn fresh_dispatcher() -> ProductionDispatcherGuard {
    if let Some(id) = openapp_devtools::devtools_opened_window_id() {
        window::notify_window_close_observers_for_test_support(id);
    }
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
        .expect("register reset owner");
    registry
        .reset_selected(&["openapp_platform::window::deferred_creation"])
        .expect("reset deferred creation");
    window::install_production_dispatcher_for_test_support()
}

/// Deliver the platform's `window_created` for the queued request of `id`
/// and draw one frame, the way the native event loop does.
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
    app.draw(id, &mut painter, SIZE);
}

fn mounted_type_names(app: &WidgetApp, id: WindowId) -> Vec<&'static str> {
    let runtime = app.runtime(id).expect("window runtime");
    let Some(root) = runtime.root() else {
        return Vec::new();
    };
    let arena = runtime.arena();
    runtime
        .descendants(root)
        .iter()
        .filter_map(|w| arena.get(*w).map(|widget| widget.type_name()))
        .collect()
}

#[test]
fn install_devtools_alone_mounts_the_devtools_root_in_the_devtools_window() {
    crate::common::on_main(|| {
        let _dispatcher = fresh_dispatcher();
        // The whole setup: an app with NO per-window body, plus the one call.
        let mut app = WidgetApp::new(|| WidgetApp::root(openapp_widgets::text("Inspected")));
        let handle = openapp_devtools::install_devtools();
        openapp_devtools::open_devtools_window(handle, WindowId::MAIN).expect("open");
        let tool = openapp_devtools::devtools_opened_window_id().expect("DevTools window id");
        let queued = window::drain_deferred_queue_for_test_support();
        create_and_draw(&mut app, tool, &queued);

        let names = mounted_type_names(&app, tool);
        assert!(
            names.contains(&"DevToolsRoot"),
            "install_devtools() must be the whole setup: the DevTools window \
             mounts the DevTools root with no app routing (D-01; before, it \
             opened with no body and painted black). Mounted: {names:?}"
        );
        window::notify_window_close_observers_for_test_support(tool);
    });
}

#[test]
fn an_apps_per_window_body_serves_its_other_windows_and_never_the_devtools_window() {
    crate::common::on_main(|| {
        let _dispatcher = fresh_dispatcher();
        let asked: Rc<RefCell<Vec<WindowId>>> = Rc::default();
        let mut app = WidgetApp::new(|| WidgetApp::root(openapp_widgets::text("Inspected")))
            .with_per_window_body({
                let asked = Rc::clone(&asked);
                move |id| -> Box<dyn Widget> {
                    asked.borrow_mut().push(id);
                    Box::new(openapp_widgets::text("Second window"))
                }
            });
        let handle = openapp_devtools::install_devtools();
        openapp_devtools::open_devtools_window(handle, WindowId::MAIN).expect("open");
        let tool = openapp_devtools::devtools_opened_window_id().expect("DevTools window id");
        let second = WindowHandle::open(WindowConfig::default().title("Second"))
            .expect("open the app's own window")
            .id();
        let queued = window::drain_deferred_queue_for_test_support();
        create_and_draw(&mut app, tool, &queued);
        create_and_draw(&mut app, second, &queued);

        assert!(
            mounted_type_names(&app, tool).contains(&"DevToolsRoot"),
            "the DevTools window mounts the DevTools root even when the app \
             registers its own per-window body"
        );
        assert_eq!(
            *asked.borrow(),
            vec![second],
            "the app's per-window body is asked for its OWN window exactly once \
             and never for the DevTools window"
        );
        assert!(
            app.runtime(second).and_then(|r| r.root()).is_some(),
            "the app's other window keeps its per-window body"
        );
        window::notify_window_close_observers_for_test_support(tool);
    });
}
