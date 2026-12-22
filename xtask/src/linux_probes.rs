//! Fresh-process pumped native probes, because winit permits one event loop per process.
use openapp_platform::{App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId};
use std::process::Command;
use std::time::{Duration, Instant};

/// Run the portable real-winit cases locally on X11.
pub fn run(args: &[String]) -> i32 {
    if args.first().map(String::as_str) == Some("--linux-probe") {
        return probe(args.get(1).map(String::as_str).unwrap_or(""));
    }
    if std::env::var_os("DISPLAY").is_none() || std::env::var_os("WAYLAND_DISPLAY").is_some() {
        eprintln!("Linux native probes require X11; use scripts/with_headless_x11.sh cargo xtask test-real-winit");
        return 1;
    }
    let layout = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--layout="))
        .unwrap_or("us");
    if !layout.chars().all(|c| c.is_ascii_alphabetic() || c == ',')
        || !Command::new("setxkbmap")
            .args(["-layout", layout])
            .status()
            .is_ok_and(|status| status.success())
    {
        eprintln!("could not set X11 layout {layout}");
        return 1;
    }
    let executable = std::env::current_exe().expect("xtask executable");
    for name in [
        "open_and_close_window",
        "close_veto",
        "keyboard",
        "window_handle",
        "startup_failure",
        "global_hotkey",
        "global_hotkey_in_app",
        "global_menu",
    ] {
        match Command::new(&executable)
            .args(["test-real-winit", "--linux-probe", name])
            .status()
        {
            Ok(status) if status.success() => println!("sanity::{name} PASSED"),
            other => {
                eprintln!("sanity::{name} FAILED: {other:?}");
                return 1;
            }
        }
    }
    0
}

/// The windows the DevTools hotkey fired for in the `global_hotkey_in_app` case.
static HOTKEY_SUBJECTS: std::sync::Mutex<Vec<Option<WindowId>>> = std::sync::Mutex::new(Vec::new());
/// How often that case presses the chord. A press that lands while the loop is
/// drawing reaches the hotkey before the grab's FocusOut does and hides a lost
/// focus, which one press in four did.
const HOTKEY_PRESSES: usize = 8;

fn probe(name: &str) -> i32 {
    if name == "global_hotkey" {
        return hotkey_probe();
    }
    let registrations = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let _registrar = if name == "global_menu" {
        Some(registrar(registrations.clone()))
    } else {
        None
    };
    if name == "startup_failure" {
        let output = Command::new(std::env::current_exe().expect("xtask executable"))
            .args(["test-real-winit", "--linux-probe", "open_and_close_window"])
            .env("DISPLAY", ":65530")
            .env_remove("WAYLAND_DISPLAY")
            .output()
            .expect("startup child");
        assert!(!output.status.success());
        return 0;
    }
    struct Probe {
        name: String,
        handle: Option<WindowHandle>,
        frames: u32,
        attempts: u32,
        key: bool,
        preedit: bool,
        injected: bool,
        committed: bool,
        closed: bool,
        deadline: Instant,
    }
    impl App for Probe {
        fn window_created(&mut self, _: WindowId, _: &WindowConfig, handle: &WindowHandle) {
            if self.name == "wayland_extensions" {
                assert!(handle.wayland_surface().is_some());
                handle.focus();
                let _ = openapp_platform::linux::activation::activate_window(
                    handle.id(),
                    "openapp-probe-invalid-token",
                );
                assert!(
                    !openapp_platform::linux::activation::set_appmenu_address(
                        handle.id(),
                        "com.openapp.Probe",
                        "/MenuBar"
                    ),
                    "headless Weston has no KDE appmenu protocol"
                );
            } else {
                assert!(handle.x11_window().is_some());
            }
            handle.set_title("Linux native probe");
            handle.set_ime_purpose(false);
            if self.name == "ime" {
                handle.set_ime_allowed(true);
                handle.set_ime_cursor_area(openapp::Rect::new(20.0, 40.0, 2.0, 20.0));
            }
            self.handle = Some(handle.clone());
            if self.name == "global_hotkey_in_app" {
                openapp_platform::set_devtools_hotkey_callback(|subject| {
                    HOTKEY_SUBJECTS.lock().unwrap().push(subject);
                });
                openapp_platform::install_system_hotkey_service();
            }
            if self.name == "global_menu" {
                use openapp_platform_services::{MenuDef, MenuItem};
                let menu = MenuDef::new(
                    "Main",
                    vec![MenuItem::submenu(MenuDef::new(
                        "&File",
                        vec![MenuItem::item(
                            "&Open",
                            None,
                            "probe.open",
                            openapp::Event::new(),
                        )],
                    ))],
                );
                openapp_platform_services::menu::set_menu_bar(handle.id(), &menu).unwrap();
                assert!(openapp_platform_services::linux::menu::is_active(
                    handle.id()
                ));
                assert!(!openapp_platform_services::menu::registry::has_menu_bar(
                    handle.id()
                ));
            }
        }
        fn on_event(&mut self, _: WindowId, event: &UiEvent) -> EventResult {
            if let UiEvent::KeyDown {
                key: openapp_platform::Key::Character(text),
                ..
            } = event
            {
                self.key |= text == "a";
            }
            if self.name == "ime" {
                match event {
                    UiEvent::ImeComposition { preedit, cursor } if preedit == "😀汉" => {
                        assert_eq!(
                            *cursor,
                            Some((7, 7)),
                            "IBus XIM publishes an end cursor in UTF-8 bytes"
                        );
                        self.preedit = true;
                    }
                    UiEvent::ImeCommit { text } => {
                        assert_eq!(text, "😀汉");
                        self.key = true;
                    }
                    _ => {}
                }
            }
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, painter: &mut dyn openapp::Painter, size: openapp::Size) {
            self.frames += 1;
            painter.fill_rect(
                openapp::space::Rect::new(0.0, 0.0, size.width, size.height),
                &openapp::Paint::Solid(openapp::Color::rgb(20, 90, 160)),
            );
        }
        fn about_to_wait(&mut self) -> NextWake {
            assert!(Instant::now() < self.deadline, "native probe timed out");
            if self.frames > 0
                && (self.name == "keyboard"
                    || self.name == "ime"
                        && Instant::now() >= self.deadline - Duration::from_millis(7500))
                && !self.injected
            {
                let xid = self.handle.as_ref().unwrap().x11_window().unwrap() as u32;
                crate::event_post::key(
                    xid,
                    u32::from(if self.name == "ime" { b'x' } else { b'a' }),
                )
                .unwrap();
                self.injected = true;
            }
            // The window manager focuses a new window in its own time, and a focus
            // change during the grab would hide the FocusOut this case is about.
            if self.name == "global_hotkey_in_app"
                && self.frames > 0
                && Instant::now() >= self.deadline - Duration::from_millis(7000)
            {
                let handle = self.handle.as_ref().unwrap();
                if !self.injected {
                    let xid = handle.x11_window().unwrap() as u32;
                    // Pressed from another thread, so this loop runs while the
                    // keys are down: the release gives the window its focus back.
                    std::thread::spawn(move || {
                        let chord = [0xffe3, 0xffe1, u32::from(b'i')];
                        for _ in 0..HOTKEY_PRESSES {
                            crate::event_post::chord(Some(xid), &chord, Duration::from_millis(50))
                                .unwrap();
                        }
                    });
                    self.injected = true;
                }
                let subjects = HOTKEY_SUBJECTS.lock().unwrap();
                assert!(
                    subjects.iter().all(|subject| *subject == Some(handle.id())),
                    "the chord inspects the window it was pressed in: {subjects:?}"
                );
                self.key = subjects.len() == HOTKEY_PRESSES;
            }
            if self.name == "ime" && self.preedit && !self.committed {
                crate::event_post::key(
                    self.handle.as_ref().unwrap().x11_window().unwrap() as u32,
                    0x20,
                )
                .unwrap();
                self.committed = true;
            }
            if self.frames > 0
                && (!matches!(
                    self.name.as_str(),
                    "keyboard" | "ime" | "global_hotkey_in_app"
                ) || self.key)
                && !self.closed
            {
                if self.name == "close_veto" {
                    crate::event_post::close(
                        self.handle.as_ref().unwrap().x11_window().unwrap() as u32
                    )
                    .unwrap();
                } else {
                    self.handle.as_ref().unwrap().clone().close();
                }
                self.closed = true;
            }
            NextWake::At(Instant::now() + Duration::from_millis(16))
        }
        fn on_window_close(&mut self, _: WindowId) -> bool {
            self.attempts += 1;
            if self.name == "close_veto" && self.attempts == 1 {
                self.closed = false;
                false
            } else {
                true
            }
        }
    }
    let app = Probe {
        name: name.into(),
        handle: None,
        frames: 0,
        attempts: 0,
        key: false,
        preedit: false,
        injected: false,
        committed: false,
        closed: false,
        deadline: Instant::now() + Duration::from_secs(8),
    };
    let app = match openapp_platform::run_app_pumped(
        WindowConfig::default()
            .title("Linux native probe")
            .kind(if name == "close_veto" {
                openapp_platform::WindowKind::FrameworkChrome
            } else {
                openapp_platform::WindowKind::AppContent
            }),
        app,
        1000,
        Duration::from_millis(10),
    ) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("{error}");
            return 1;
        }
    };
    assert!(app.frames > 0 && app.attempts > 0);
    if name == "close_veto" {
        assert_eq!(app.attempts, 2);
    }
    if matches!(name, "keyboard" | "ime" | "global_hotkey_in_app") {
        assert!(app.key);
    }
    if name == "global_menu" {
        let registrations = registrations.lock().unwrap();
        assert_eq!(registrations.len(), 2, "registration followed by teardown");
        assert_eq!(registrations[0].1, "/com/openapp/MenuBar");
        assert_eq!(registrations[0].0, registrations[1].0);
    }
    // Closed handles degrade instead of acting on a reused native window id.
    assert!(app.handle.as_ref().unwrap().x11_window().is_none());
    assert!(app.handle.as_ref().unwrap().wayland_surface().is_none());
    assert!(app.handle.as_ref().unwrap().drag_window().is_err());
    0
}

fn hotkey_probe() -> i32 {
    use openapp_platform::hotkey_service::{Hotkey, HotkeyError, HotkeyService};
    use openapp_platform::linux::{bus, hotkey::LinuxHotkeyService};
    use std::sync::atomic::{AtomicUsize, Ordering};
    static FIRED: AtomicUsize = AtomicUsize::new(0);
    openapp_platform::hotkey_service::set_devtools_hotkey_callback(|subject| {
        assert_eq!(subject, None, "no window of this app has the focus");
        FIRED.fetch_add(1, Ordering::SeqCst);
    });
    let service = LinuxHotkeyService::new();
    service.register_global_hotkey(Hotkey::CmdShiftI).unwrap();
    assert_eq!(
        LinuxHotkeyService::new().register_global_hotkey(Hotkey::CmdShiftI),
        Err(HotkeyError::AlreadyRegistered)
    );
    for expected in 1..=4 {
        if expected == 2 || expected == 4 {
            crate::event_post::global_chord(&[0xffe5]).unwrap();
        }
        if expected == 3 {
            crate::event_post::global_chord(&[0xff7f]).unwrap();
        }
        crate::event_post::global_chord(&[0xffe3, 0xffe1, u32::from(b'i')]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while FIRED.load(Ordering::SeqCst) < expected && Instant::now() < deadline {
            bus::pump_signals();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            FIRED.load(Ordering::SeqCst),
            expected,
            "once per chord with lock modifiers"
        );
    }
    crate::event_post::global_chord(&[0xff7f]).unwrap();
    drop(service);
    std::thread::sleep(Duration::from_millis(30));
    let replacement = LinuxHotkeyService::new();
    replacement
        .register_global_hotkey(Hotkey::CmdShiftI)
        .unwrap();
    drop(replacement);
    0
}

struct Registrar(std::sync::Arc<std::sync::Mutex<Vec<(u32, String)>>>);
#[zbus::interface(name = "com.canonical.AppMenu.Registrar")]
impl Registrar {
    async fn register_window(
        &self,
        xid: u32,
        path: zbus::zvariant::OwnedObjectPath,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] connection: &zbus::Connection,
    ) -> zbus::fdo::Result<()> {
        self.0.lock().unwrap().push((xid, path.to_string()));
        let proxy = zbus::Proxy::new(
            connection,
            header.sender().unwrap().as_str(),
            path.as_str(),
            "com.canonical.dbusmenu",
        )
        .await?;
        type Layout = (
            i32,
            std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
            Vec<zbus::zvariant::OwnedValue>,
        );
        let (_, layout): (u32, Layout) = proxy
            .call("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
            .await?;
        let layout = format!("{layout:?}");
        assert!(layout.contains("File") && layout.contains("Open"));
        Ok(())
    }
    fn unregister_window(&self, xid: u32) {
        self.0.lock().unwrap().push((xid, "unregistered".into()));
    }
}
fn registrar(
    registrations: std::sync::Arc<std::sync::Mutex<Vec<(u32, String)>>>,
) -> zbus::blocking::Connection {
    zbus::blocking::connection::Builder::session()
        .unwrap()
        .name("com.canonical.AppMenu.Registrar")
        .unwrap()
        .serve_at("/com/canonical/AppMenu/Registrar", Registrar(registrations))
        .unwrap()
        .build()
        .unwrap()
}
