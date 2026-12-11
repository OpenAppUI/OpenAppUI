//! Real production-open dispatcher + WidgetApp lifecycle, without an OS loop.
//! Native focus, stacking and position are tested separately against live windows.
use openapp_devtools::{DevToolsConfig, DevToolsRoot};
use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::window::{self, ProductionDispatcherGuard};
use openapp_platform::{App as _, WindowId};
use openapp_widget::WidgetApp;

pub const SIZE: Size = Size {
    width: 1000.0,
    height: 650.0,
};

pub struct Inspector {
    pub app: WidgetApp,
    pub window: WindowId,
    _dispatcher: ProductionDispatcherGuard,
}

impl Inspector {
    pub fn new() -> Self {
        Self::with_inspected(|| Box::new(openapp_widgets::text("Inspected application")))
    }

    /// An inspector over an app whose MAIN window shows `inspected()`.
    pub fn with_inspected(inspected: fn() -> Box<dyn openapp_widget::Widget>) -> Self {
        if let Some(id) = openapp_devtools::devtools_opened_window_id() {
            window::notify_window_close_observers_for_test_support(id);
        }
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after teardown")
        };
        let dispatcher = window::install_production_dispatcher_for_test_support();
        let app = WidgetApp::new(move || WidgetApp::root(inspected())).with_per_window_body(|_| {
            openapp_widget::build_arena::paint_build(openapp_devtools::build_devtools_root_widget)
        });
        let mut result = Self {
            app,
            window: WindowId::MAIN,
            _dispatcher: dispatcher,
        };
        result.open();
        result
    }

    pub fn open(&mut self) {
        let handle = openapp_devtools::install_devtools_with(DevToolsConfig::default());
        openapp_devtools::open_devtools_window(handle, openapp_platform::WindowId::MAIN)
            .expect("production dispatcher opens inspector");
        self.window =
            openapp_devtools::devtools_opened_window_id().expect("allocated inspector id");
        let requests = window::drain_deferred_queue_for_test_support();
        let (_, config) = requests
            .into_iter()
            .find(|(id, _)| *id == self.window)
            .expect("real pending request");
        self.app.window_created(
            self.window,
            &config,
            &window::empty_window_handle_for_test_support(self.window),
        );
        self.paint(SIZE);
    }

    pub fn with_root<R>(&self, f: impl FnOnce(&DevToolsRoot) -> R) -> R {
        let runtime = self.app.runtime(self.window).expect("inspector runtime");
        let root = runtime.root().expect("inspector root");
        let arena = runtime.arena();
        // The production body is the shell inside its instrument palette
        // (w5-117): the window root is the palette scope, the shell its child.
        let mut children = Vec::new();
        arena.get(root).expect("live root").children(&mut children);
        let shell = children
            .first()
            .copied()
            .expect("the palette scope holds the shell");
        let root = (arena.get(shell).expect("live shell") as &dyn std::any::Any)
            .downcast_ref()
            .expect("DevToolsRoot");
        f(root)
    }

    pub fn paint(&mut self, size: Size) -> usize {
        self.app
            .runtime(self.window)
            .expect("inspector runtime")
            .mark_root_paint_dirty_window_scoped();
        let mut painter = MockPainter::new();
        self.app.draw(self.window, &mut painter, size);
        painter.rect_fill_calls().count()
    }

    pub fn close(&mut self) {
        assert!(self.app.on_window_close(self.window));
        window::notify_window_close_observers_for_test_support(self.window);
        assert!(self.app.runtime(self.window).is_none());
        assert!(openapp_devtools::devtools_opened_window_id().is_none());
    }
}

impl Drop for Inspector {
    fn drop(&mut self) {
        if self.app.runtime(self.window).is_some() {
            self.close();
        }
    }
}
