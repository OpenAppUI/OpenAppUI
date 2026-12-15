//! Production Windows event-loop witness for device-loss software fallback.
#[cfg(all(windows, feature = "gpu-vulkan", feature = "__test-support"))]
mod native_log {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static ERRORS: AtomicUsize = AtomicUsize::new(0);
    struct Logger;
    impl log::Log for Logger {
        fn enabled(&self, m: &log::Metadata<'_>) -> bool {
            m.level() <= log::Level::Info
        }
        fn log(&self, r: &log::Record<'_>) {
            if r.level() == log::Level::Error {
                ERRORS.fetch_add(1, Ordering::Relaxed);
            }
            if self.enabled(r.metadata()) {
                eprintln!("{} {}", r.level(), r.args());
            }
        }
        fn flush(&self) {}
    }
    pub fn init() {
        static LOGGER: Logger = Logger;
        log::set_logger(&LOGGER).unwrap();
        log::set_max_level(log::LevelFilter::Info);
    }
    pub fn check() {
        assert_eq!(
            ERRORS.load(Ordering::Relaxed),
            0,
            "native GPU logged errors"
        );
    }
}
#[cfg(all(windows, feature = "gpu-vulkan", feature = "__test-support"))]
fn main() {
    native_log::init();
    use openapp_geo::{space::Rect, Size};
    use openapp_paint::{__private::compositor::GpuCompositor, Color, Paint, Painter};
    use openapp_platform::{
        App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
    };
    use std::time::{Duration, Instant};
    struct Probe {
        window: Option<WindowHandle>,
        draws: usize,
        gpu_presents: usize,
        deadline: Instant,
        done: bool,
    }
    impl App for Probe {
        fn window_created(&mut self, _: WindowId, _: &WindowConfig, handle: &WindowHandle) {
            self.window = Some(handle.clone());
        }
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn window_needs_redraw(&self, _: WindowId) -> bool {
            self.draws < 2
        }
        fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, size: Size) {
            self.draws += 1;
            painter.fill_rect(
                Rect::new(0., 0., size.width, size.height),
                &Paint::Solid(Color::rgb(0, 255, 0)),
            );
        }
        fn compositor_presented_for_test(&mut self, _: WindowId, compositor: &mut GpuCompositor) {
            self.gpu_presents += 1;
            assert_eq!(
                self.gpu_presents, 1,
                "lost device must leave the GPU backend"
            );
            compositor.invalidate_device_for_test();
            self.window.as_ref().unwrap().request_redraw();
        }
        fn about_to_wait(&mut self) -> NextWake {
            assert!(
                Instant::now() < self.deadline,
                "device-loss fallback timed out"
            );
            if self.draws >= 2 && !self.done {
                assert_eq!(self.gpu_presents, 1, "initial frame must use Vulkan");
                self.done = true;
                self.window.as_ref().unwrap().clone().close();
            }
            NextWake::At(self.deadline)
        }
    }
    let probe = openapp_platform::run_app_pumped(
        WindowConfig::default()
            .title("Vulkan loss fallback")
            .size(Size {
                width: 200.,
                height: 120.,
            }),
        Probe {
            window: None,
            draws: 0,
            gpu_presents: 0,
            deadline: Instant::now() + Duration::from_secs(10),
            done: false,
        },
        1000,
        Duration::from_millis(20),
    )
    .unwrap();
    assert!(probe.done);
    native_log::check();
    println!(
        "PASS production device-loss fallback: initial GPU present, software repaint, clean close"
    );
}
#[cfg(not(all(windows, feature = "gpu-vulkan", feature = "__test-support")))]
fn main() {
    panic!("requires Windows and gpu-vulkan,__test-support");
}
