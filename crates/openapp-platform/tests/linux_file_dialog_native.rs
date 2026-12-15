#[cfg(target_os = "linux")]
#[path = "common/linux_file_chooser.rs"]
mod portal;

#[cfg(target_os = "linux")]
fn main() {
    if std::env::var("OPENAPP_LIVE_DIALOG").as_deref() != Ok("1") {
        eprintln!("Linux native portal dialog witness: opt in with OPENAPP_LIVE_DIALOG=1");
        return;
    }
    use openapp_paint::{Color, Paint, Painter};
    use openapp_platform::{App, FileDialog, NextWake, WindowConfig, WindowHandle, WindowId};
    use std::future::Future;
    use std::pin::Pin;
    use std::time::{Duration, Instant};
    struct Probe {
        future: Option<Pin<Box<dyn Future<Output = Option<std::path::PathBuf>>>>>,
        frames: usize,
        result: bool,
        deadline: Instant,
    }
    impl App for Probe {
        fn on_event(
            &mut self,
            _: WindowId,
            _: &openapp_platform::UiEvent,
        ) -> openapp_platform::EventResult {
            openapp_platform::EventResult::Ignored
        }
        fn window_created(&mut self, _: WindowId, _: &WindowConfig, handle: &WindowHandle) {
            assert!(
                FileDialog::new().parent(handle).open_file().is_none(),
                "synchronous dialog inside a callback must fail promptly"
            );
            let dialog = FileDialog::new()
                .parent(handle)
                .title("Responsive portal")
                .add_filter("JSON", &["json"]);
            self.future = Some(Box::pin(dialog.open_file_async()));
        }
        fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, size: openapp_geo::Size) {
            self.frames += 1;
            painter.fill_rect(
                openapp_geo::space::Rect::new(0.0, 0.0, size.width, size.height),
                &Paint::Solid(Color::rgb((self.frames % 255) as u8, 80, 120)),
            );
        }
        fn about_to_wait(&mut self) -> NextWake {
            assert!(Instant::now() < self.deadline, "native dialog timed out");
            if let Some(future) = &mut self.future {
                let mut context = std::task::Context::from_waker(std::task::Waker::noop());
                if let std::task::Poll::Ready(path) = future.as_mut().poll(&mut context) {
                    assert_eq!(
                        path.unwrap(),
                        std::path::Path::new("/tmp/OpenApp chosen.json")
                    );
                    self.result = true;
                    self.future = None;
                    openapp_platform::request_window_close(WindowId::MAIN);
                }
            }
            // Pace the animation while Wayland awaits frame callbacks. Poll
            // would exhaust a pump-count budget before the human-length wait.
            NextWake::At(Instant::now() + Duration::from_millis(16))
        }
    }
    let started = Instant::now();
    let (_portal, calls) = portal::start(Duration::from_millis(5500));
    let app = openapp_platform::run_app_pumped(
        WindowConfig::default()
            .title("OpenApp portal responsiveness")
            .size(openapp_geo::Size {
                width: 180.0,
                height: 120.0,
            }),
        Probe {
            future: None,
            frames: 0,
            result: false,
            deadline: Instant::now() + Duration::from_secs(12),
        },
        2_000_000,
        Duration::from_millis(10),
    )
    .unwrap();
    assert!(app.result);
    assert!(
        app.frames > 50,
        "native window stopped drawing while portal awaited user"
    );
    assert!(started.elapsed() >= Duration::from_millis(5500));
    let calls = calls.lock().unwrap();
    let parent = &calls[0].0;
    let expected = if openapp_env::configured("WAYLAND_DISPLAY") {
        "wayland:"
    } else {
        "x11:"
    };
    if expected == "x11:" || std::env::var("OPENAPP_REQUIRE_PORTAL_PARENT").as_deref() == Ok("1") {
        assert!(
            parent.starts_with(expected),
            "portal parent missing: {parent:?}"
        );
    } else {
        assert!(
            parent.is_empty() || parent.starts_with(expected),
            "invalid Wayland parent: {parent:?}"
        );
    }
    let parent_kind = if parent.is_empty() {
        "unavailable (compositor has no xdg-foreign exporter)"
    } else {
        expected
    };
    println!(
        "PASS responsive portal: {} frames in {:.2}s, parent={parent_kind}",
        app.frames,
        started.elapsed().as_secs_f64()
    );
}

#[cfg(not(target_os = "linux"))]
fn main() {}
