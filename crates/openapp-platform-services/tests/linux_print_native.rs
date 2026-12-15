//! Native print-parent lifetime and UI responsiveness on X11 and Wayland.
#[cfg(target_os = "linux")]
mod native {
    use openapp_platform::{
        App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
    };
    use openapp_platform_services::{linux::print::LinuxPrintService, PrintOutcome, PrintService};
    use openapp_signals::ReadSignal;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use zbus::zvariant::{Fd, OwnedObjectPath, OwnedValue};

    const PDF: &[u8] = b"%PDF-1.7\nprivate native print witness\n";
    type Calls = Arc<Mutex<Vec<(String, String)>>>;
    struct Portal {
        calls: Calls,
    }
    impl Portal {
        fn respond(
            &self,
            method: &str,
            parent: String,
            options: HashMap<String, OwnedValue>,
            connection: &zbus::Connection,
            header: zbus::message::Header<'_>,
        ) -> OwnedObjectPath {
            assert!(bool::try_from(&options["modal"]).unwrap());
            let token = <&str>::try_from(&options["handle_token"]).unwrap();
            let sender = header
                .sender()
                .unwrap()
                .as_str()
                .trim_start_matches(':')
                .replace('.', "_");
            let path: OwnedObjectPath =
                format!("/org/freedesktop/portal/desktop/request/{sender}/{token}")
                    .try_into()
                    .unwrap();
            self.calls.lock().unwrap().push((method.into(), parent));
            let connection = zbus::blocking::Connection::from(connection.clone());
            let response_path = path.clone();
            std::thread::spawn(move || {
                // A human-length wait proves that export/printing leaves the UI live.
                std::thread::sleep(Duration::from_millis(1200));
                connection
                    .emit_signal(
                        None::<&str>,
                        response_path,
                        "org.freedesktop.portal.Request",
                        "Response",
                        &(0u32, HashMap::from([("token", OwnedValue::from(73u32))])),
                    )
                    .unwrap();
            });
            path
        }
    }
    #[zbus::interface(name = "org.freedesktop.portal.Print")]
    impl Portal {
        #[allow(clippy::too_many_arguments)] // Portal signature and zbus injection.
        fn prepare_print(
            &self,
            parent: String,
            _title: &str,
            _settings: HashMap<String, OwnedValue>,
            _page_setup: HashMap<String, OwnedValue>,
            options: HashMap<String, OwnedValue>,
            #[zbus(connection)] connection: &zbus::Connection,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) -> OwnedObjectPath {
            self.respond("PreparePrint", parent, options, connection, header)
        }
        fn print(
            &self,
            parent: String,
            _title: &str,
            fd: Fd<'_>,
            options: HashMap<String, OwnedValue>,
            #[zbus(connection)] connection: &zbus::Connection,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) -> OwnedObjectPath {
            use std::io::Read;
            use std::os::fd::AsFd;
            assert_eq!(u32::try_from(&options["token"]).unwrap(), 73);
            let mut file: std::fs::File = fd.as_fd().try_clone_to_owned().unwrap().into();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, PDF);
            self.respond("Print", parent, options, connection, header)
        }
    }
    struct Probe {
        service: LinuxPrintService,
        outcome: Option<ReadSignal<PrintOutcome>>,
        frames: usize,
        result: bool,
        deadline: Instant,
    }
    impl App for Probe {
        fn window_created(&mut self, id: WindowId, _: &WindowConfig, _: &WindowHandle) {
            self.outcome = Some(self.service.print_pdf(PDF, Some(id)));
        }
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(
            &mut self,
            _: WindowId,
            painter: &mut dyn openapp_paint::Painter,
            size: openapp_geo::Size,
        ) {
            self.frames += 1;
            painter.fill_rect(
                openapp_geo::space::Rect::new(0.0, 0.0, size.width, size.height),
                &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(
                    (self.frames % 255) as u8,
                    80,
                    120,
                )),
            );
        }
        fn about_to_wait(&mut self) -> NextWake {
            assert!(Instant::now() < self.deadline, "native print timed out");
            openapp_platform::linux::bus::pump_signals();
            if let Some(outcome) = &self.outcome {
                if !matches!(outcome.peek(), PrintOutcome::Pending) {
                    assert_eq!(outcome.peek(), PrintOutcome::Completed);
                    self.result = true;
                    self.outcome = None;
                    openapp_platform::request_window_close(WindowId::MAIN);
                }
            }
            NextWake::At(Instant::now() + Duration::from_millis(16))
        }
    }
    pub fn run() {
        if std::env::var("OPENAPP_LIVE_PRINT").as_deref() != Ok("1") {
            eprintln!("Linux native print witness: opt in with OPENAPP_LIVE_PRINT=1");
            return;
        }
        let calls = Arc::new(Mutex::new(Vec::new()));
        let _portal = zbus::blocking::connection::Builder::session()
            .unwrap()
            .name("org.freedesktop.portal.Desktop")
            .unwrap()
            .serve_at(
                "/org/freedesktop/portal/desktop",
                Portal {
                    calls: calls.clone(),
                },
            )
            .unwrap()
            .build()
            .unwrap();
        let start = Instant::now();
        let app = openapp_platform::run_app_pumped(
            WindowConfig::default()
                .title("OpenApp print responsiveness")
                .size(openapp_geo::Size {
                    width: 180.0,
                    height: 120.0,
                }),
            Probe {
                service: LinuxPrintService::new(),
                outcome: None,
                frames: 0,
                result: false,
                deadline: start + Duration::from_secs(12),
            },
            2_000_000,
            Duration::from_millis(10),
        )
        .unwrap();
        assert!(app.result);
        assert!(app.frames > 50, "UI stopped drawing during print dialog");
        assert!(start.elapsed() >= Duration::from_millis(2400));
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "PreparePrint");
        assert_eq!(calls[1].0, "Print");
        assert_eq!(
            calls[0].1, calls[1].1,
            "export changed between print requests"
        );
        let expected = if openapp_env::configured("WAYLAND_DISPLAY") {
            "wayland:"
        } else {
            "x11:"
        };
        let parent = &calls[0].1;
        if expected == "x11:"
            || std::env::var("OPENAPP_REQUIRE_PORTAL_PARENT").as_deref() == Ok("1")
        {
            assert!(
                parent.starts_with(expected),
                "missing print parent: {parent:?}"
            );
        } else {
            assert!(parent.is_empty() || parent.starts_with(expected));
        }
        println!(
            "PASS responsive native printing: {} frames, parent={}",
            app.frames,
            if parent.is_empty() {
                "unavailable (no xdg-foreign exporter)"
            } else {
                expected
            }
        );
    }
}
#[cfg(target_os = "linux")]
fn main() {
    native::run();
}

#[cfg(not(target_os = "linux"))]
fn main() {}
