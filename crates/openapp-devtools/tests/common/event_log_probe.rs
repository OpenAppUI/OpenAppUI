//! Runtime-mounted EventLog controls; tests use actual keyboard/pointer dispatch.
use openapp_devtools::EventLogPane;
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_widget::WidgetApp;

pub struct Probe(pub HeadlessHarness<WidgetApp>);
impl Probe {
    pub fn new() -> Self {
        Self::with_rows(
            [
                "first signal::set α",
                "second app::on_click",
                "third signal::set β",
                "fourth app::commit",
                "fifth app::on_click",
            ]
            .map(String::from)
            .to_vec(),
        )
    }
    pub fn with_rows(rows: Vec<String>) -> Self {
        Self::with_scroll(rows, openapp_widgets::ScrollController::new())
    }
    pub fn with_scroll(rows: Vec<String>, controller: openapp_widgets::ScrollController) -> Self {
        // Export awaits a portal dialog through the UI executor, as the
        // umbrella app does. Keep the scripted dialog scope alive while ticking.
        if !openapp_async::spawner_installed() {
            openapp_widget::install_async_spawner(openapp_async::tokio_spawner());
        }
        let mut app = openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| {
            let mut pane = EventLogPane::with_scroll(controller);
            for row in rows {
                pane.push_row(row);
            }
            WidgetApp::root(pane)
        }));
        app.window_created(
            WindowId::MAIN,
            &WindowConfig::default(),
            &empty_window_handle_for_test_support(WindowId::MAIN),
        );
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 600.0,
                height: 400.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        Self(harness)
    }
    pub fn with_pane<R>(&self, f: impl FnOnce(&EventLogPane) -> R) -> R {
        let rt = self.0.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let pane = (arena.get(rt.root().unwrap()).unwrap() as &dyn std::any::Any)
            .downcast_ref::<EventLogPane>()
            .unwrap();
        f(pane)
    }
    pub fn rows(&self) -> Vec<String> {
        self.with_pane(|p| p.visible_rows())
    }
    pub fn query(&self) -> openapp_signals::ReadSignal<String> {
        self.with_pane(|p| p.search_query())
    }
    pub fn set_query(&mut self, query: &str) {
        self.with_pane(|p| p.set_search_query_for_test(query.to_string()));
        {
            let __w606_frame_h = &mut (self.0);
            let __w606_frame_count: u64 = 3;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
    }
}

/// Discover the scrolling body's actual committed bounds, excluding the pane's
/// search/action chrome. Works for standalone and nested EventLog mounts.
pub fn scroll_body_bounds(runtime: &openapp_widget::Runtime) -> openapp_geo::Rect {
    let arena = runtime.arena();
    let mut pending = vec![runtime.root().expect("mounted root")];
    while let Some(id) = pending.pop() {
        let widget = arena.get(id).expect("live widget");
        let mut children = Vec::new();
        widget.children(&mut children);
        if widget.type_name() == "EventLogPane" {
            let scroll = children
                .into_iter()
                .find(|child| {
                    arena
                        .get(*child)
                        .is_some_and(|w| w.type_name() == "ScrollArea")
                })
                .expect("EventLog must retain its actual ScrollArea child");
            let bounds = runtime
                .bounds_for_test_support()
                .get(scroll)
                .expect("laid out scroll body");
            assert!(
                bounds.size.width > 0.0 && bounds.size.height > 0.0,
                "nonempty EventLog scrolling viewport"
            );
            return runtime
                .native_bounds_for_test(scroll)
                .expect("live invertible native scroll viewport");
        }
        pending.extend(children);
    }
    panic!("mounted EventLogPane missing");
}

pub fn scroll_body_center(runtime: &openapp_widget::Runtime) -> openapp_geo::Point {
    let body = scroll_body_bounds(runtime);
    openapp_geo::Point::new(
        body.origin.x + body.size.width / 2.0,
        body.origin.y + body.size.height / 2.0,
    )
}
