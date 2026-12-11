//! Private session/system buses exercise real Linux service methods and signals.
#![cfg(target_os = "linux")]

use openapp_platform::linux::{appearance, bus};
use openapp_platform_services::{FileSystemService, PowerService, PowerState, UrlService};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::zvariant::OwnedValue;

struct Settings {
    old: bool,
}
#[zbus::interface(name = "org.freedesktop.portal.Settings")]
impl Settings {
    fn read_one(&self, namespace: &str, key: &str) -> zbus::fdo::Result<OwnedValue> {
        if self.old {
            return Err(zbus::fdo::Error::UnknownMethod("old portal".into()));
        }
        if namespace == "org.freedesktop.appearance" {
            match key {
                "color-scheme" | "contrast" | "reduced-motion" => {
                    return Ok(OwnedValue::from(1u32))
                }
                _ => {}
            }
        }
        Err(zbus::fdo::Error::InvalidArgs("no setting".into()))
    }
    fn read(&self, _namespace: &str, _key: &str) -> OwnedValue {
        OwnedValue::try_from(zbus::zvariant::Value::Value(Box::new(
            zbus::zvariant::Value::U32(1),
        )))
        .unwrap()
    }
}

struct FileManager(Arc<Mutex<Vec<String>>>);
#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl FileManager {
    fn show_items(&self, uris: Vec<String>, _startup_id: &str) {
        *self.0.lock().unwrap() = uris;
    }
}

struct OpenUri(Arc<Mutex<Vec<String>>>);
#[zbus::interface(name = "org.freedesktop.portal.OpenURI")]
impl OpenUri {
    #[zbus(name = "OpenURI")]
    fn open_uri(
        &self,
        _parent: &str,
        uri: &str,
        _options: HashMap<String, OwnedValue>,
    ) -> zbus::zvariant::OwnedObjectPath {
        self.0.lock().unwrap().push(uri.to_string());
        "/org/freedesktop/portal/desktop/request/test/1"
            .try_into()
            .unwrap()
    }
}

fn pump_until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !ready() && Instant::now() < deadline {
        bus::pump_signals();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ready(), "private-bus delivery deadline");
}

#[test]
fn linux_portal_file_manager_and_logind_round_trip() {
    run_desktop_services();
}

pub fn run_desktop_services() {
    const CHILD: &str = "OPENAPP_LINUX_DESKTOP_CHILD";
    if !openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
        let daemon = std::process::Command::new("dbus-daemon")
            .args(["--session", "--fork", "--print-address=1", "--print-pid=1"])
            .output()
            .unwrap();
        assert!(daemon.status.success());
        let daemon_output = String::from_utf8(daemon.stdout).unwrap();
        let mut lines = daemon_output.lines();
        let address = lines.next().unwrap();
        let pid = lines.next().unwrap();
        let results = ["0", "1"].map(|old| {
            std::process::Command::new("dbus-run-session")
                .arg("--")
                .arg(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "linux_portal_file_manager_and_logind_round_trip",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .env("OPENAPP_OLD_SETTINGS_PORTAL", old)
                .env("DBUS_SYSTEM_BUS_ADDRESS", address)
                .env("GTK_THEME", "Adwaita")
                .status()
        });
        let _ = std::process::Command::new("kill")
            .args(["-TERM", pid])
            .status();
        for result in results {
            assert!(result.unwrap().success());
        }
        return;
    }
    let revealed = Arc::new(Mutex::new(Vec::new()));
    let opened = Arc::new(Mutex::new(Vec::new()));
    let portal = zbus::blocking::connection::Builder::session()
        .unwrap()
        .name("org.freedesktop.portal.Desktop")
        .unwrap()
        .serve_at(
            "/org/freedesktop/portal/desktop",
            Settings {
                old: std::env::var("OPENAPP_OLD_SETTINGS_PORTAL").as_deref() == Ok("1"),
            },
        )
        .unwrap()
        .serve_at("/org/freedesktop/portal/desktop", OpenUri(opened.clone()))
        .unwrap()
        .build()
        .unwrap();
    let _file_manager = zbus::blocking::connection::Builder::session()
        .unwrap()
        .name("org.freedesktop.FileManager1")
        .unwrap()
        .serve_at(
            "/org/freedesktop/FileManager1",
            FileManager(revealed.clone()),
        )
        .unwrap()
        .build()
        .unwrap();
    let logind = zbus::blocking::connection::Builder::system()
        .unwrap()
        .name("org.freedesktop.login1")
        .unwrap()
        .build()
        .unwrap();

    appearance::register_appearance_observer_hook();
    assert!(openapp_style::Theme::system().is_dark());
    let theme = openapp_style::Theme::system_signal();
    let theme_runs = std::rc::Rc::new(std::cell::Cell::new(0));
    let runs = theme_runs.clone();
    let observed_theme = theme.clone();
    let _effect = openapp_signals::guarded_root_effect(move || {
        let _ = observed_theme.get();
        runs.set(runs.get() + 1);
    });
    openapp_signals::SignalRuntime::flush();
    let baseline = theme_runs.get();
    let preferences = appearance::read_accessibility();
    assert!(preferences.increase_contrast && preferences.reduce_motion);
    let callback_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls = callback_count.clone();
    let main = std::thread::current().id();
    appearance::install_accessibility_observer(Box::new(move |_| {
        assert_eq!(std::thread::current().id(), main);
        calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }));
    portal
        .emit_signal(
            None::<&str>,
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "SettingChanged",
            &(
                "org.freedesktop.appearance",
                "color-scheme",
                OwnedValue::from(2u32),
            ),
        )
        .unwrap();
    pump_until(|| !theme.get().is_dark());
    openapp_signals::SignalRuntime::flush();
    assert_eq!(theme_runs.get(), baseline + 1);
    portal
        .emit_signal(
            None::<&str>,
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "SettingChanged",
            &(
                "org.freedesktop.appearance",
                "color-scheme",
                OwnedValue::from(2u32),
            ),
        )
        .unwrap();
    portal
        .emit_signal(
            None::<&str>,
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "SettingChanged",
            &(
                "org.freedesktop.appearance",
                "contrast",
                OwnedValue::from(0u32),
            ),
        )
        .unwrap();
    pump_until(|| callback_count.load(std::sync::atomic::Ordering::SeqCst) == 1);
    assert!(!appearance::read_accessibility().increase_contrast);
    assert_ne!(
        theme.get().background,
        openapp_paint::Color::rgb(255, 255, 255),
        "contrast-off restores the stock surface"
    );
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        theme_runs.get(),
        baseline + 2,
        "repeat scheme must not notify after the contrast palette changed"
    );
    portal
        .emit_signal(
            None::<&str>,
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "SettingChanged",
            &(
                "org.freedesktop.appearance",
                "color-scheme",
                OwnedValue::from(1u32),
            ),
        )
        .unwrap();
    pump_until(|| theme.get().is_dark());
    openapp_signals::SignalRuntime::flush();
    assert_eq!(theme_runs.get(), baseline + 3);

    let filesystem = openapp_platform_services::linux::filesystem::LinuxFileSystemService::new();
    filesystem
        .reveal_in_file_manager(std::path::Path::new("/tmp/a b.txt"))
        .unwrap();
    assert_eq!(*revealed.lock().unwrap(), ["file:///tmp/a%20b.txt"]);
    let url = openapp_platform_services::linux::url::LinuxUrlService::new();
    url.open(&"https://example.invalid/a".parse().unwrap())
        .unwrap();
    assert_eq!(*opened.lock().unwrap(), ["https://example.invalid/a"]);

    let power = openapp_platform_services::linux::power::LinuxPowerService::new().unwrap();
    for (sleeping, expected) in [(true, PowerState::WillSleep), (false, PowerState::DidWake)] {
        logind
            .emit_signal(
                None::<&str>,
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                "PrepareForSleep",
                &sleeping,
            )
            .unwrap();
        pump_until(|| power.state_signal().get() == expected);
    }
    appearance::uninstall_observers();
}
