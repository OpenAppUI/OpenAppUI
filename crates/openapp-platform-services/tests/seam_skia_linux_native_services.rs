//! Private-bus protocol witnesses; no real desktop notifications or tray state.
#![cfg(all(target_os = "linux", feature = "skia"))]

use openapp_platform::linux::bus;
use openapp_platform_services::{
    linux, MenuDef, MenuItem, Notification, NotificationAction, NotificationService,
    PermissionState, TrayButton, TrayConfig, TrayIcon, TrayService,
};
use openapp_signals::{Signal, SignalRuntime};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

const IMAGE: &[u8] = include_bytes!("fixtures/tile_teal.png");
type PortalPost = (String, HashMap<String, OwnedValue>);
type Tooltip = (String, Vec<(i32, i32, Vec<u8>)>, String, String);
type WirePost = (String, String, Vec<String>, HashMap<String, OwnedValue>);
struct Notifications {
    posts: Arc<Mutex<Vec<WirePost>>>,
    cancelled: Arc<Mutex<Vec<u32>>>,
    actions: Arc<AtomicBool>,
}
#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    fn get_capabilities(&self) -> Vec<String> {
        if self.actions.load(Ordering::Acquire) {
            vec!["actions".into(), "body-markup".into()]
        } else {
            Vec::new()
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        _icon: &str,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        timeout: i32,
    ) -> u32 {
        assert_eq!(app_name, "com.openapp.NativeServicesProbe");
        assert_eq!(replaces_id, 0);
        assert_eq!(timeout, -1);
        self.posts
            .lock()
            .unwrap()
            .push((summary, body, actions, hints));
        77 // Reuse exercises stale-id protection when a server replaces a row.
    }
    fn close_notification(&self, id: u32) {
        self.cancelled.lock().unwrap().push(id);
    }
}

struct PortalNotifications {
    posts: Arc<Mutex<Vec<PortalPost>>>,
    cancelled: Arc<Mutex<Vec<String>>>,
}
#[zbus::interface(name = "org.freedesktop.portal.Notification")]
impl PortalNotifications {
    fn add_notification(&self, id: String, notification: HashMap<String, OwnedValue>) {
        self.posts.lock().unwrap().push((id, notification));
    }
    fn remove_notification(&self, id: String) {
        self.cancelled.lock().unwrap().push(id);
    }
    #[zbus(property)]
    fn version(&self) -> u32 {
        2
    }
}

struct Watcher(Arc<Mutex<Vec<String>>>);
#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: String) {
        self.0.lock().unwrap().push(service);
    }
}

/// How long one child run may take before its watchdog aborts it. A healthy
/// run takes about a second.
const CHILD_DEADLINE: Duration = Duration::from_secs(60);
/// The parent's wait for each child, which covers the child's own deadline
/// plus private-bus start-up and shut-down.
const PARENT_DEADLINE: Duration = Duration::from_secs(90);
/// The test's own client calls fail after this instead of waiting forever.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(5);
static STEP: Mutex<&'static str> = Mutex::new("start");

/// Record the step the child is in, so a hang names it.
fn step(name: &'static str) {
    *STEP.lock().unwrap_or_else(|p| p.into_inner()) = name;
}

/// Abort the child with the current step if it runs past its deadline.
fn start_watchdog() {
    std::thread::spawn(|| {
        std::thread::sleep(CHILD_DEADLINE);
        let step = *STEP.lock().unwrap_or_else(|p| p.into_inner());
        eprintln!(
            "private-bus child still running after {CHILD_DEADLINE:?}; stuck at step: {step}"
        );
        std::process::abort();
    });
}

fn pump_until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ready() && Instant::now() < deadline {
        bus::pump_signals();
        SignalRuntime::flush();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ready(), "UI callback timed out");
}

fn watcher(registrations: Arc<Mutex<Vec<String>>>) -> Connection {
    zbus::blocking::connection::Builder::session()
        .unwrap()
        .name("org.kde.StatusNotifierWatcher")
        .unwrap()
        .serve_at("/StatusNotifierWatcher", Watcher(registrations))
        .unwrap()
        .build()
        .unwrap()
}

#[test]
fn private_bus_notifications_and_tray_round_trip() {
    run_notifications_and_tray();
}

pub fn run_notifications_and_tray() {
    if !openapp_env::env_flag("OPENAPP_NATIVE_SERVICES_CHILD", openapp_env::Default::Off) {
        for sandbox in [false, true] {
            let mut command = std::process::Command::new("dbus-run-session");
            command
                .arg("--")
                .arg(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "private_bus_notifications_and_tray_round_trip",
                    "--nocapture",
                ])
                .env("OPENAPP_NATIVE_SERVICES_CHILD", "1")
                .env_remove("FLATPAK_ID")
                .env_remove("SNAP");
            if sandbox {
                command.env("FLATPAK_ID", "com.openapp.NativeServicesProbe");
            }
            let mut child = command.spawn().unwrap();
            let deadline = Instant::now() + PARENT_DEADLINE;
            let status = loop {
                if let Some(status) = child.try_wait().unwrap() {
                    break status;
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("private-bus child (sandbox: {sandbox}) still running after {PARENT_DEADLINE:?}");
                }
                std::thread::sleep(Duration::from_millis(50));
            };
            assert!(
                status.success(),
                "private-bus child (sandbox: {sandbox}) failed: {status}"
            );
        }
        return;
    }
    start_watchdog();
    step("connect the notification host and portal");
    openapp_platform_services::app_identity::replace(Some(std::sync::Arc::from(
        "com.openapp.NativeServicesProbe",
    )))
    .unwrap();
    let posts = Arc::new(Mutex::new(Vec::new()));
    let cancelled = Arc::new(Mutex::new(Vec::new()));
    let supports_actions = Arc::new(AtomicBool::new(true));
    let host = zbus::blocking::connection::Builder::session()
        .unwrap()
        .name("org.freedesktop.Notifications")
        .unwrap()
        .serve_at(
            "/org/freedesktop/Notifications",
            Notifications {
                posts: posts.clone(),
                cancelled: cancelled.clone(),
                actions: supports_actions.clone(),
            },
        )
        .unwrap()
        .build()
        .unwrap();
    let portal_posts = Arc::new(Mutex::new(Vec::new()));
    let portal_cancelled = Arc::new(Mutex::new(Vec::new()));
    let portal = zbus::blocking::connection::Builder::session()
        .unwrap()
        .name("org.freedesktop.portal.Desktop")
        .unwrap()
        .serve_at(
            "/org/freedesktop/portal/desktop",
            PortalNotifications {
                posts: portal_posts.clone(),
                cancelled: portal_cancelled.clone(),
            },
        )
        .unwrap()
        .build()
        .unwrap();
    step("create the notification service");
    let notifications = linux::notification::LinuxNotificationService::new();
    assert_eq!(smol_permission(&notifications), PermissionState::Granted);
    let action = notifications.action_signal();
    let main_thread = std::thread::current().id();
    let observed = Rc::new(std::cell::Cell::new(0));
    let count = observed.clone();
    let observed_action = action.clone();
    let _effect = openapp_signals::guarded_root_effect(move || {
        if observed_action.get().is_some() {
            assert_eq!(std::thread::current().id(), main_thread);
            count.set(count.get() + 1);
        }
    });
    let notification = Notification::new("Test title")
        .with_body("<b>a & b</b>")
        .with_icon(openapp_platform_services::NotificationIcon::Bytes(
            IMAGE.to_vec(),
        ))
        .with_action(NotificationAction::new("yes", "Yes"))
        .with_user_info("key", "value");
    step("post a notification");
    let id = notifications.post(notification.clone()).unwrap();
    if bus::is_sandboxed() {
        let posted = portal_posts.lock().unwrap();
        assert_eq!(posted[0].0, id.as_str());
        assert_eq!(
            <&str>::try_from(posted[0].1.get("title").unwrap()).unwrap(),
            "Test title"
        );
        assert!(posted[0].1.contains_key("buttons"));
        assert!(posted[0].1.contains_key("icon"));
        drop(posted);
        portal
            .emit_signal(
                None::<&str>,
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Notification",
                "ActionInvoked",
                &(id.as_str(), "yes", Vec::<OwnedValue>::new()),
            )
            .unwrap();
    } else {
        let posted = posts.lock().unwrap();
        assert_eq!(posted[0].1, "&lt;b&gt;a &amp; b&lt;/b&gt;");
        assert_eq!(posted[0].2, ["yes", "Yes"]);
        assert_eq!(
            <&str>::try_from(posted[0].3.get("desktop-entry").unwrap()).unwrap(),
            "com.openapp.NativeServicesProbe"
        );
        let image = posted[0].3.get("image-data").unwrap().try_clone().unwrap();
        let (w, h, stride, alpha, bps, channels, pixels): (i32, i32, i32, bool, i32, i32, Vec<u8>) =
            image.try_into().unwrap();
        assert_eq!(
            (w, h, stride, alpha, bps, channels),
            (128, 128, 512, true, 8, 4)
        );
        assert_eq!(pixels.len(), 128 * 128 * 4);
        drop(posted);
        host.emit_signal(
            None::<&str>,
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "ActionInvoked",
            &(77u32, "yes"),
        )
        .unwrap();
    }
    step("deliver the action");
    pump_until(|| action.get().is_some());
    let event = action.get().unwrap();
    assert_eq!(event.id, id);
    assert_eq!(event.action_id, "yes");
    assert_eq!(event.user_info["key"], "value");
    assert_eq!(observed.get(), 1);
    step("refuse, replace and cancel notifications");
    if !bus::is_sandboxed() {
        supports_actions.store(false, Ordering::Release);
        assert!(
            notifications.post(notification).is_err(),
            "actions cannot be silently lost"
        );
        assert_eq!(
            posts.lock().unwrap().len(),
            1,
            "refusal must not reach the host"
        );
        let replacement = notifications
            .post(Notification::new("replacement"))
            .unwrap();
        assert!(posts.lock().unwrap()[1].2.is_empty());
        notifications.cancel(id);
        assert!(cancelled.lock().unwrap().is_empty());
        notifications.cancel(replacement);
        assert_eq!(*cancelled.lock().unwrap(), [77]);
        let id = notifications.post(Notification::new("closed")).unwrap();
        host.emit_signal(
            None::<&str>,
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "NotificationClosed",
            &(77u32, 2u32),
        )
        .unwrap();
        // An ordered action signal is a barrier behind NotificationClosed: the
        // late action for the closed notification must leave the last delivered
        // action (`yes`) in place. The stream is read-only to the app.
        host.emit_signal(
            None::<&str>,
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "ActionInvoked",
            &(77u32, "late"),
        )
        .unwrap();
        for _ in 0..40 {
            bus::pump_signals();
            std::thread::sleep(Duration::from_millis(5));
        }
        notifications.cancel(id);
        assert_eq!(*cancelled.lock().unwrap(), [77]);
        assert_eq!(
            action.get().map(|event| event.action_id),
            Some("yes".to_string()),
            "a late action for a closed notification must not be delivered"
        );
    } else {
        notifications.cancel(id.clone());
        assert_eq!(*portal_cancelled.lock().unwrap(), [id.as_str()]);
    }
    step("drop the service and close the host and portal");
    drop(notifications);
    host.close().unwrap();
    portal.close().unwrap();
    step("query a service with no host");
    let denied = linux::notification::LinuxNotificationService::new();
    assert_eq!(smol_permission(&denied), PermissionState::Denied);
    assert!(denied.post(Notification::new("no service")).is_err());
    drop(denied);

    step("install a tray without a watcher");
    let service = linux::tray::LinuxTrayService::new();
    assert!(matches!(
        service.install(TrayConfig::new()),
        Err(openapp_platform::PlatformError::Unsupported {
            backend: "linux-no-sni-watcher",
            ..
        })
    ));
    let registrations = Arc::new(Mutex::new(Vec::new()));
    step("connect the watcher");
    let mut watcher_connection = watcher(registrations.clone());
    let clicked = Rc::new(std::cell::Cell::new(0));
    let clicks = clicked.clone();
    let enabled = Signal::new(true);
    let checked = Signal::new(false);
    let menu = MenuDef::new(
        "Menu",
        vec![
            {
        let __u48_label = "Run";
        let __u48_shortcut = None;
        let __u48_callback = move || {
                assert_eq!(std::thread::current().id(), main_thread);
                clicks.set(clicks.get() + 1);
            };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-platform-services.tests.seam_skia_linux_native_services.rs:306", __u48_sink)
    }
            .enabled_when(enabled.read_only())
            .checked(checked.read_only()),
            MenuItem::Separator,
            MenuItem::Submenu(MenuDef::new("Sub", vec![MenuItem::disabled("Unavailable")])),
        ],
    );
    step("install the tray");
    let installed = service.install(
        TrayConfig::new()
            .with_icon(TrayIcon::from_bytes(IMAGE))
            .with_tooltip("A tooltip")
            .with_menu(menu),
    );
    assert!(installed.is_ok(), "Skia must decode and export tray icons");
    let handle = installed.unwrap();
    let name = registrations.lock().unwrap()[0].clone();
    step("connect the client");
    let client = zbus::blocking::connection::Builder::session()
        .unwrap()
        .method_timeout(CLIENT_TIMEOUT)
        .build()
        .unwrap();
    let item = zbus::blocking::proxy::Builder::<Proxy>::new(&client)
        .destination(name.as_str())
        .unwrap()
        .path("/StatusNotifierItem")
        .unwrap()
        .interface("org.kde.StatusNotifierItem")
        .unwrap()
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .unwrap();
    step("read the icon and tooltip");
    let pixmaps: Vec<(i32, i32, Vec<u8>)> = item.get_property("IconPixmap").unwrap();
    assert_eq!(
        pixmaps.iter().map(|p| p.0).collect::<Vec<_>>(),
        [22, 32, 48]
    );
    for (width, height, bytes) in pixmaps {
        assert_eq!(bytes.len(), (width * height * 4) as usize);
        assert_eq!(bytes[0], 255);
    }
    let tooltip: Tooltip = item.get_property("ToolTip").unwrap();
    assert_eq!(tooltip.3, "A tooltip");
    step("click the item");
    let signal = handle.click_signal();
    for (method, button) in [
        ("Activate", TrayButton::Left),
        ("SecondaryActivate", TrayButton::Middle),
        ("ContextMenu", TrayButton::Right),
    ] {
        // Observe each distinct button's real publication through the
        // read-only consumer door.
        item.call::<_, _, ()>(method, &(0i32, 0i32)).unwrap();
        pump_until(|| signal.get().is_some_and(|click| click.button == button));
        assert_eq!(signal.get().unwrap().button, button);
    }
    step("flash and clear attention");
    handle.flash();
    assert_eq!(
        item.get_property::<String>("Status").unwrap(),
        "NeedsAttention"
    );
    item.call::<_, _, ()>("Activate", &(0i32, 0i32)).unwrap();
    pump_until(|| item.get_property::<String>("Status").unwrap() == "Active");
    step("read and click the menu");
    let dbusmenu =
        Proxy::new(&client, name.as_str(), "/MenuBar", "com.canonical.dbusmenu").unwrap();
    type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);
    let (revision, layout): (u32, Layout) = dbusmenu
        .call("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
        .unwrap();
    assert_eq!(layout.2.len(), 3);
    let row: Layout = layout.2.into_iter().next().unwrap().try_into().unwrap();
    let old_id = row.0;
    assert_eq!(
        <&str>::try_from(row.1.get("label").unwrap()).unwrap(),
        "Run"
    );
    assert_eq!(
        i32::try_from(row.1.get("toggle-state").unwrap()).unwrap(),
        0
    );
    dbusmenu
        .call::<_, _, ()>("Event", &(old_id, "clicked", Value::from(0i32), 0u32))
        .unwrap();
    pump_until(|| clicked.get() == 1);
    checked.set(true);
    SignalRuntime::flush();
    let (new_revision, layout): (u32, Layout) = dbusmenu
        .call("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
        .unwrap();
    assert!(new_revision > revision);
    let row: Layout = layout.2.into_iter().next().unwrap().try_into().unwrap();
    assert_ne!(row.0, old_id);
    assert_eq!(
        i32::try_from(row.1.get("toggle-state").unwrap()).unwrap(),
        1
    );
    assert!(dbusmenu
        .call::<_, _, ()>("Event", &(old_id, "clicked", Value::from(0i32), 0u32))
        .is_err());
    enabled.set(false);
    SignalRuntime::flush();
    let (_, layout): (u32, Layout) = dbusmenu
        .call("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
        .unwrap();
    let row: Layout = layout.2.into_iter().next().unwrap().try_into().unwrap();
    assert!(!bool::try_from(row.1.get("enabled").unwrap()).unwrap());
    assert!(dbusmenu
        .call::<_, _, ()>("Event", &(row.0, "clicked", Value::from(0i32), 0u32))
        .is_err());
    step("restart the watcher");
    watcher_connection.close().unwrap();
    watcher_connection = watcher(registrations.clone());
    pump_until(|| registrations.lock().unwrap().len() == 2);
    assert_eq!(registrations.lock().unwrap()[1], name);
    step("change the tooltip");
    handle.set_tooltip(Some("Changed".into()));
    let tooltip: Tooltip = item.get_property("ToolTip").unwrap();
    assert_eq!(tooltip.3, "Changed");
    step("remove the tray");
    service.remove(handle);
    let daemon = zbus::blocking::fdo::DBusProxy::new(&client).unwrap();
    assert!(!daemon
        .name_has_owner(name.as_str().try_into().unwrap())
        .unwrap());
    bus::pump_signals();
    assert_eq!(clicked.get(), 1);
    step("close the watcher");
    watcher_connection.close().unwrap();
}

fn smol_permission(service: &linux::notification::LinuxNotificationService) -> PermissionState {
    // This future is ready after the bounded name-owner query; no runtime required.
    let mut future = std::pin::pin!(service.request_permission());
    let waker = std::task::Waker::noop();
    let mut context = std::task::Context::from_waker(waker);
    match std::future::Future::poll(future.as_mut(), &mut context) {
        std::task::Poll::Ready(permission) => permission,
        _ => panic!("permission readiness query unexpectedly yielded"),
    }
}
