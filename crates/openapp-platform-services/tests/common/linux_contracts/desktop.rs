use super::support::{fixture_script, quiet, serve, shell_quote, wait};
use openapp_platform::linux::bus;
use openapp_platform_services::{
    linux, Notification, NotificationService, PermissionState, PowerService, PowerState,
    PrintFailure, PrintOutcome, PrintService, TrayConfig, TrayService, UrlService,
};
use openapp_signals::{guarded_root_effect, SignalRuntime};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use zbus::blocking::Connection;
use zbus::zvariant::OwnedValue;

const LOGIND: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
struct Logind;
#[zbus::interface(name = "org.freedesktop.login1.Manager")]
impl Logind {
    fn can_suspend(&self) -> &str {
        "yes"
    }
}
fn logind() -> Connection {
    serve(LOGIND, PATH, Logind)
}
fn sleep(connection: &Connection, path: &str, sleeping: bool) {
    connection
        .emit_signal(None::<&str>, path, MANAGER, "PrepareForSleep", &sleeping)
        .unwrap();
}
pub fn power_order() {
    let host = logind();
    let service = linux::power::LinuxPowerService::new().unwrap();
    let signal = service.state_signal();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let capture = seen.clone();
    let ui = std::thread::current().id();
    let observed = signal.clone();
    let _effect = guarded_root_effect(move || {
        assert_eq!(std::thread::current().id(), ui);
        capture.borrow_mut().push(observed.get());
    });
    SignalRuntime::flush();
    for (sleeping, expected, count) in [
        (true, PowerState::WillSleep, 2),
        (false, PowerState::DidWake, 3),
        (true, PowerState::WillSleep, 4),
    ] {
        sleep(&host, PATH, sleeping);
        wait(|| seen.borrow().len() == count);
        assert_eq!(signal.peek(), expected);
    }
    assert_eq!(
        &*seen.borrow(),
        &[
            PowerState::Active,
            PowerState::WillSleep,
            PowerState::DidWake,
            PowerState::WillSleep
        ]
    );
}
pub fn power_filter() {
    let host = logind();
    let service = linux::power::LinuxPowerService::new().unwrap();
    let signal = service.state_signal();
    sleep(&host, PATH, false);
    wait(|| signal.peek() == PowerState::DidWake);
    let rogue = Connection::session().unwrap();
    sleep(&rogue, PATH, true);
    zbus::blocking::fdo::DBusProxy::new(&rogue)
        .unwrap()
        .list_names()
        .unwrap();
    host.emit_signal(None::<&str>, PATH, MANAGER, "PrepareForSleep", &"malformed")
        .unwrap();
    sleep(&host, "/org/freedesktop/wrong", true);
    quiet(|| signal.peek() == PowerState::DidWake);
    sleep(&host, PATH, true);
    wait(|| signal.peek() == PowerState::WillSleep);
}
pub fn power_drop() {
    let host = logind();
    let owned = linux::power::LinuxPowerService::new().unwrap();
    let retained = owned.state_signal();
    let control = linux::power::LinuxPowerService::new().unwrap();
    sleep(&host, PATH, true);
    drop(owned);
    wait(|| control.state_signal().peek() == PowerState::WillSleep);
    assert_eq!(
        retained.peek(),
        PowerState::Active,
        "a retained Signal must not retain its native observer"
    );
}
pub fn no_bus() {
    assert!(bus::session().is_none() && bus::system().is_none());
    let defaults = openapp_platform_services::install_platform_defaults();
    assert!(defaults.power.is_none());
    assert!(defaults.locale.is_some() && defaults.notification.is_some());
    let notification = defaults.notification.unwrap();
    let mut future = std::pin::pin!(notification.request_permission());
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    assert!(matches!(
        std::future::Future::poll(future.as_mut(), &mut context),
        std::task::Poll::Ready(PermissionState::Denied)
    ));
    assert!(notification
        .post(Notification::new("no session bus"))
        .is_err());
    assert!(defaults.tray.install(TrayConfig::new()).is_err());
    let print = defaults.print.print_pdf(b"%PDF-1.7\nno printer", None);
    wait(|| !matches!(print.peek(), PrintOutcome::Pending));
    assert_eq!(
        print.peek(),
        PrintOutcome::Failed(PrintFailure::Unsupported)
    );
}
type Update = (String, HashMap<String, OwnedValue>);
fn launcher_updates() -> (Rc<RefCell<Vec<Update>>>, bus::SignalSubscription) {
    let connection = bus::dedicated_session().unwrap();
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("com.canonical.Unity.LauncherEntry")
        .unwrap()
        .member("Update")
        .unwrap()
        .build();
    let updates = Rc::new(RefCell::new(Vec::new()));
    let capture = updates.clone();
    let guard = bus::subscribe_signal(
        &connection,
        rule.into(),
        |message| message.body().deserialize().ok(),
        move |value| capture.borrow_mut().push(value),
    )
    .unwrap();
    (updates, guard)
}
pub fn launcher() {
    let (updates, _guard) = launcher_updates();
    let first =
        openapp_platform_services::launcher_entry::LauncherEntry::new("com.example.First").unwrap();
    let second =
        openapp_platform_services::launcher_entry::LauncherEntry::new("com.example.Second")
            .unwrap();
    first.update(Some(0), Some(0.0), true).unwrap();
    // Each entry has a connection of its own, and the bus keeps no order
    // between two connections.
    wait(|| updates.borrow().len() == 1);
    second.update(Some(i64::MAX), Some(1.0), false).unwrap();
    wait(|| updates.borrow().len() == 2);
    {
        let updates = updates.borrow();
        assert_eq!(updates[0].0, "application://com.example.First.desktop");
        assert!(bool::try_from(&updates[0].1["count-visible"]).unwrap());
        assert!(bool::try_from(&updates[0].1["progress-visible"]).unwrap());
        assert_eq!(i64::try_from(&updates[1].1["count"]).unwrap(), i64::MAX);
        assert_eq!(f64::try_from(&updates[1].1["progress"]).unwrap(), 1.0);
    }
    drop(first);
    wait(|| updates.borrow().len() == 3);
    {
        let updates = updates.borrow();
        assert_eq!(updates[2].0, "application://com.example.First.desktop");
        for key in ["count-visible", "progress-visible", "urgent"] {
            assert!(!bool::try_from(&updates[2].1[key]).unwrap());
        }
    }
    second.update(None, None, true).unwrap();
    wait(|| updates.borrow().len() == 4);
    assert_eq!(
        updates.borrow()[3].0,
        "application://com.example.Second.desktop"
    );
}
pub fn launcher_invalid() {
    let (updates, _guard) = launcher_updates();
    for id in ["", "../escape", "a/b", "a b"] {
        assert!(openapp_platform_services::launcher_entry::LauncherEntry::new(id).is_err());
    }
    let launcher =
        openapp_platform_services::launcher_entry::LauncherEntry::new("com.example.Bounds")
            .unwrap();
    assert!(launcher.update(Some(-1), None, false).is_err());
    for progress in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.1, 1.1] {
        assert!(launcher.update(None, Some(progress), false).is_err());
    }
    launcher.update(Some(7), Some(0.25), false).unwrap();
    wait(|| !updates.borrow().is_empty());
    assert_eq!(
        updates.borrow().len(),
        1,
        "invalid values must not publish a partially valid signal"
    );
    assert_eq!(i64::try_from(&updates.borrow()[0].1["count"]).unwrap(), 7);
}
pub fn url_arguments() {
    let directory = tempfile::tempdir().unwrap();
    let capture = directory.path().join("argv");
    let opener = fixture_script(
        "xdg-open",
        &format!("printf '%s\\0' \"$@\" > {}", shell_quote(&capture)),
    );
    let target =
        url::Url::parse("https://example.test/?literal=$(touch%20unwanted)&name=a;b").unwrap();
    let service = linux::url::LinuxUrlService::new();
    service.open(&target).unwrap();
    let expected = format!("{}\0", target.as_str()).into_bytes();
    wait(|| std::fs::read(&capture).is_ok_and(|bytes| bytes == expected));
    std::fs::remove_file(opener).unwrap();
    std::fs::remove_file(&capture).unwrap();
    fixture_script(
        "gio",
        &format!("printf '%s\\0' \"$@\" > {}", shell_quote(&capture)),
    );
    service.open(&target).unwrap();
    let expected = format!("open\0{}\0", target.as_str()).into_bytes();
    wait(|| std::fs::read(&capture).is_ok_and(|bytes| bytes == expected));
}
