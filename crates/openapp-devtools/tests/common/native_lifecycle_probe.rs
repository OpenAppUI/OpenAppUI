// Bounded live OS probe: the body of the `native_lifecycle` harness-less test
// target (`tests/native_lifecycle.rs`), run on the real process main thread.
use openapp_geo::{Point, Size};

use openapp_paint::Painter;
use openapp_platform::{App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId};
use openapp_widget::WidgetApp;
use std::time::{Duration, Instant};

struct Probe {
    app: WidgetApp,
    main: Option<WindowHandle>,
    inspector: Option<WindowHandle>,
    keeper: Option<WindowHandle>,
    owner_stage: u8,
    owner_closed: bool,
    opened: bool,
    moved_from: Option<Point>,
    created_at: Instant,
    main_ready_since: Option<Instant>,
    done: bool,
    mode: String,
}
impl App for Probe {
    fn primary_window(&self) -> WindowId {
        self.app.primary_window()
    }
    fn on_event(&mut self, id: WindowId, event: &UiEvent) -> EventResult {
        self.app.on_event(id, event)
    }
    fn draw(&mut self, id: WindowId, painter: &mut dyn Painter, size: Size) {
        self.app.draw(id, painter, size);
    }
    fn window_needs_redraw(&self, id: WindowId) -> bool {
        self.app.window_needs_redraw(id)
    }
    fn clear_color(&self, id: WindowId) -> openapp_paint::Color {
        self.app.clear_color(id)
    }
    fn window_created(&mut self, id: WindowId, config: &WindowConfig, handle: &WindowHandle) {
        self.app.window_created(id, config, handle);
        if id == self.app.primary_window() {
            self.main = Some(handle.clone());
            self.created_at = Instant::now();
        } else if openapp_devtools::devtools_opened_window_id() == Some(id) {
            if self.mode == "dialog" {
                let main = self.main.as_ref().expect("main window exists");
                let position = main.outer_position().expect("live main position");
                handle.set_native_outer_position_for_test_support(Point::new(
                    position.x + main.size().width + 20.0,
                    position.y,
                ));
            }
            self.inspector = Some(handle.clone());
            self.created_at = Instant::now();
        } else {
            self.keeper = Some(handle.clone());
        }
    }
    fn on_window_close(&mut self, id: WindowId) -> bool {
        let result = self.app.on_window_close(id);
        if result && id == self.app.primary_window() {
            self.owner_closed = true;
        }
        result
    }
    fn on_window_occluded(&mut self, id: WindowId, value: bool) {
        self.app.on_window_occluded(id, value);
    }
    fn on_window_minimized(&mut self, id: WindowId, value: bool) {
        self.app.on_window_minimized(id, value);
    }
    fn about_to_wait(&mut self) -> NextWake {
        if self.done {
            return NextWake::Idle;
        }
        let app_wake = self.app.about_to_wait();
        if !self.opened && self.main.is_some() {
            // Opening an inspector presupposes an established inspected
            // window: MAIN on screen (not occluded) for a settle interval.
            // Its keyboard focus is the HOST's business (a background-
            // launched process may never become key), so it is no premise.
            let visible = !self
                .app
                .runtime(self.app.primary_window())
                .unwrap()
                .is_occluded();
            if visible {
                let since = self.main_ready_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_millis(250) {
                    let handle = openapp_devtools::install_devtools();
                    openapp_devtools::open_devtools_window(handle, self.app.primary_window())
                        .expect("live production open");
                    self.opened = true;
                }
            } else {
                self.main_ready_since = None;
                assert!(
                    self.created_at.elapsed() < Duration::from_secs(5),
                    "MAIN did not come on screen (occluded throughout)"
                );
            }
        }
        if let (Some(_), Some(inspector)) = (&self.main, &self.inspector) {
            if self.created_at.elapsed() > Duration::from_millis(250) {
                match self.mode.as_str() {
                    "owner" => {
                        #[cfg(target_os = "macos")]
                        {
                            if self.owner_stage == 0 {
                                let child = native_window(inspector);
                                let owner = native_window(self.main.as_ref().unwrap());
                                let parent = unsafe { child.parentWindow() }
                                    .expect("declared native child has its actual owner");
                                assert!(
                                    std::ptr::eq::<objc2_app_kit::NSWindow>(&*parent, &*owner),
                                    "actual AppKit relation uses the inspected owner"
                                );
                                let _ = WindowHandle::open(
                                    WindowConfig::default().title("Owner lifetime keeper").size(
                                        Size {
                                            width: 200.0,
                                            height: 120.0,
                                        },
                                    ),
                                )
                                .expect("keep a separate app-content window alive");
                                self.owner_stage = 1;
                            } else if self.owner_stage == 1 && self.keeper.is_some() {
                                self.main.as_ref().unwrap().focus();
                                let child = native_window(inspector);
                                let owner = native_window(self.main.as_ref().unwrap());
                                assert!(unsafe {child.parentWindow()}.is_some_and(|parent|std::ptr::eq::<objc2_app_kit::NSWindow>(&*parent,&*owner)),
                                    "native ownership survives an owner reorder without a key-focus assertion");
                                self.main.as_ref().unwrap().clone().close();
                                self.owner_stage = 2;
                            } else if self.owner_stage == 2 && self.owner_closed {
                                let child = native_window(inspector);
                                assert!(
                                    unsafe { child.parentWindow() }.is_none(),
                                    "actual AppKit child detaches when its owner closes"
                                );
                                assert!(
                                    self.keeper.as_ref().unwrap().ns_view_ptr().is_some(),
                                    "keeper is still native/live"
                                );
                                self.done = true;
                            }
                        }
                        #[cfg(not(target_os = "macos"))]
                        panic!("owner native lifecycle probe is a macOS host proof");
                    }
                    "move" => {
                        if let Some(before) = self.moved_from {
                            let after = inspector.outer_position().expect("live native position");
                            assert!(
                                (after.x - before.x - 100.0).abs() <= 1.0,
                                "native 100px move: {before:?} -> {after:?}"
                            );
                            self.done = true;
                        } else {
                            let before = inspector.outer_position().expect("live native position");
                            inspector.set_native_outer_position_for_test_support(Point::new(
                                before.x + 100.0,
                                before.y,
                            ));
                            self.moved_from = Some(before);
                            self.created_at = Instant::now();
                        }
                    }
                    other => panic!("unknown mode {other}"),
                }
                if self.done {
                    openapp_platform::request_quit();
                }
            }
        }
        poll_native(app_wake)
    }
}
fn poll_native(app_wake: NextWake) -> NextWake {
    let probe_deadline = Instant::now() + Duration::from_millis(10);
    // `Soon` stays `Soon`; a deadline (or `Idle`) is capped at the probe's own.
    if app_wake.is_soon() {
        NextWake::Soon
    } else {
        NextWake::At(
            app_wake
                .deadline()
                .map_or(probe_deadline, |deadline| deadline.min(probe_deadline)),
        )
    }
}
/// Run the probe `mode` (`move`; the stacking modes are parked for w5-77) on this
/// process's main thread; panics (non-zero exit) when the OS observation fails.
pub fn run(mode: &str) {
    // A native event-loop startup can block before the pump tick bound applies
    // (for example when a CI host has no WindowServer). Fail loudly and leave
    // no lingering OS windows or child process instead of hanging the gate.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(20));
        eprintln!("native lifecycle probe timed out before completing OS observations");
        std::process::exit(124);
    });
    openapp_text::install_default_text_model_registry_factory();
    let mode = mode.to_string();
    let primary = if mode == "owner" {
        WindowId::from_raw(std::num::NonZeroU64::new(617).unwrap())
    } else {
        WindowId::MAIN
    };
    let app = WidgetApp::new_as(primary, || {
        WidgetApp::root(openapp_widgets::text("Inspected app"))
    })
    .with_per_window_body(|window| {
        if openapp_devtools::devtools_opened_window_id() == Some(window) {
            openapp_devtools::build_devtools_root_widget()
        } else {
            Box::new(openapp_widgets::text("Lifetime keeper"))
        }
    });
    let probe = Probe {
        app,
        main: None,
        inspector: None,
        keeper: None,
        owner_stage: 0,
        owner_closed: false,
        opened: false,
        moved_from: None,
        created_at: Instant::now(),
        main_ready_since: None,
        done: false,
        mode,
    };
    let result = openapp_platform::run_app_pumped(
        WindowConfig::default()
            .title("DevTools lifecycle probe")
            .position(Point::new(40.0, 80.0))
            .size(Size {
                width: 640.0,
                height: 400.0,
            }),
        probe,
        1000,
        Duration::from_millis(10),
    )
    .expect("native event loop");
    assert!(
        result.done,
        "native probe did not finish within bounded event-loop budget: mode={} main={:?} inspector={:?} keeper={:?} opened={} stage={} owner_closed={} primary={:?}",
        result.mode,result.main.as_ref().map(|h|h.id()),result.inspector.as_ref().map(|h|h.id()),result.keeper.as_ref().map(|h|h.id()),result.opened,result.owner_stage,result.owner_closed,result.app.primary_window()
    );
}

#[cfg(target_os = "macos")]
fn native_window(handle: &WindowHandle) -> objc2::rc::Retained<objc2_app_kit::NSWindow> {
    let view = handle
        .ns_view_ptr()
        .expect("actual live native window view");
    // SAFETY: this probe owns the live handle; extraction returns its NSView
    // and this main-thread call retains the NSWindow only for the observation.
    let view = unsafe { &*view.cast::<objc2_app_kit::NSView>() };
    view.window().expect("actual live NSWindow")
}
