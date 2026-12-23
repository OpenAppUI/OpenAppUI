use super::support::{serve, wait, IMAGE};
use openapp_platform::linux::bus;
use openapp_platform_services::{
    linux::tray::LinuxTrayService, register_action, ActionDef, MenuDef, MenuItem, TrayClickKind,
    TrayConfig, TrayIcon, TrayService,
};
use openapp_signals::{Signal, SignalRuntime};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);
type Tooltip = (String, Vec<(i32, i32, Vec<u8>)>, String, String);
#[derive(Default)]
struct HostState {
    registrations: Vec<String>,
    reject: bool,
}
struct Watcher(Arc<Mutex<HostState>>);
#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, name: String) -> zbus::fdo::Result<()> {
        let mut state = self.0.lock().unwrap();
        if state.reject {
            return Err(zbus::fdo::Error::Failed("host refused registration".into()));
        }
        state.registrations.push(name);
        Ok(())
    }
}
fn watcher(state: Arc<Mutex<HostState>>) -> Connection {
    serve(WATCHER, "/StatusNotifierWatcher", Watcher(state))
}
fn fixture() -> (Connection, Arc<Mutex<HostState>>, LinuxTrayService) {
    let state = Arc::new(Mutex::new(HostState::default()));
    (watcher(state.clone()), state, LinuxTrayService::new())
}
fn item<'a>(connection: &'a Connection, name: &'a str, cache: bool) -> Proxy<'a> {
    zbus::blocking::proxy::Builder::<Proxy>::new(connection)
        .destination(name)
        .unwrap()
        .path("/StatusNotifierItem")
        .unwrap()
        .interface(ITEM)
        .unwrap()
        .cache_properties(if cache {
            zbus::proxy::CacheProperties::Yes
        } else {
            zbus::proxy::CacheProperties::No
        })
        .build()
        .unwrap()
}
fn menu<'a>(connection: &'a Connection, name: &'a str) -> Proxy<'a> {
    Proxy::new(connection, name, "/MenuBar", "com.canonical.dbusmenu").unwrap()
}
fn layout(proxy: &Proxy<'_>, depth: i32, properties: Vec<String>) -> (u32, Layout) {
    proxy.call("GetLayout", &(0i32, depth, properties)).unwrap()
}
fn child(layout: &Layout, index: usize) -> Layout {
    layout.2[index].try_clone().unwrap().try_into().unwrap()
}
fn click(proxy: &Proxy<'_>, id: i32) -> zbus::Result<()> {
    proxy.call("Event", &(id, "clicked", Value::from(0i32), 0u32))
}
fn names(connection: &Connection) -> Vec<String> {
    zbus::blocking::fdo::DBusProxy::new(connection)
        .unwrap()
        .list_names()
        .unwrap()
        .iter()
        .map(ToString::to_string)
        .filter(|name| name.starts_with("org.kde.StatusNotifierItem-"))
        .collect()
}
fn owns(connection: &Connection, name: &str) -> bool {
    zbus::blocking::fdo::DBusProxy::new(connection)
        .unwrap()
        .name_has_owner(name.try_into().unwrap())
        .unwrap()
}
pub fn independent_handles() {
    let (_host, state, service) = fixture();
    let first = service.install(TrayConfig::new()).unwrap();
    let retained = first.click_signal();
    let second = service.install(TrayConfig::new()).unwrap();
    let registrations = state.lock().unwrap().registrations.clone();
    assert_ne!(registrations[0], registrations[1]);
    let client = Connection::session().unwrap();
    service.remove(first);
    assert!(
        !owns(&client, &registrations[0]),
        "the retained Signal is not the registration owner"
    );
    assert!(retained.peek().is_none());
    drop(retained);
    assert!(!owns(&client, &registrations[0]));
    assert!(owns(&client, &registrations[1]));
    let proxy = item(&client, &registrations[1], false);
    proxy.call::<_, _, ()>("Activate", &(3i32, 7i32)).unwrap();
    wait(|| second.click_signal().peek().is_some());
    let signal = second.click_signal();
    service.remove(second);
    assert!(!owns(&client, &registrations[1]));
    assert!(proxy.call::<_, _, ()>("Activate", &(0i32, 0i32)).is_err());
    assert!(
        signal.peek().is_some(),
        "the public Signal survives while the native export is released"
    );
}
pub fn dynamic_menu() {
    let (_host, state, service) = fixture();
    let items = Signal::new_shared_payload(vec![MenuItem::disabled("One")]);
    let checked = Signal::new(false);
    let definition = MenuDef::new(
        "root",
        vec![
            MenuItem::submenu_dynamic("&More_options", items.read_only()),
            MenuItem::item("A && B", None, "u48.fixture.crates.openapp-platform-services.tests.common.linux_contracts.tray.rs:124", openapp_signals::Event::new()).checked(checked.read_only()),
            MenuItem::Separator,
        ],
    );
    let handle = service
        .install(TrayConfig::new().with_menu(definition))
        .unwrap();
    let client = Connection::session().unwrap();
    let name = state.lock().unwrap().registrations[0].clone();
    let proxy = menu(&client, &name);
    let (revision, root) = layout(&proxy, -1, Vec::new());
    assert_eq!(root.2.len(), 3);
    assert_eq!(
        <&str>::try_from(&child(&root, 0).1["label"]).unwrap(),
        "_More__options"
    );
    assert_eq!(child(&root, 0).2.len(), 1);
    assert_eq!(
        <&str>::try_from(&child(&root, 1).1["label"]).unwrap(),
        "A & B"
    );
    assert_eq!(
        <&str>::try_from(&child(&root, 2).1["type"]).unwrap(),
        "separator"
    );
    items.set(vec![MenuItem::disabled("Two"), MenuItem::disabled("Three")]);
    checked.set(true);
    SignalRuntime::flush();
    let (updated, root) = layout(&proxy, -1, Vec::new());
    assert!(updated > revision);
    assert_eq!(child(&root, 0).2.len(), 2);
    assert_eq!(
        i32::try_from(&child(&root, 1).1["toggle-state"]).unwrap(),
        1
    );
    assert!(layout(&proxy, 0, Vec::new()).1 .2.is_empty());
    let shallow = layout(&proxy, 1, vec!["label".into()]).1;
    assert!(child(&shallow, 0).2.is_empty());
    for row in shallow.2 {
        let row: Layout = row.try_into().unwrap();
        assert_eq!(row.1.len(), 1);
        assert!(row.1.contains_key("label"));
    }
    drop(handle);
}
pub fn queued_disabled() {
    let (_host, state, service) = fixture();
    let enabled = Signal::new(true);
    let selected = Rc::new(Cell::new(0));
    let counter = selected.clone();
    let handle = service
        .install(TrayConfig::new().with_menu(MenuDef::new(
            "menu",
            vec![
                    {
        let __u48_label = "Run";
        let __u48_shortcut = None;
        let __u48_callback = move || counter.set(counter.get() + 1);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-platform-services.tests.common.linux_contracts.tray.rs:178", __u48_sink)
    }
                        .enabled_when(enabled.read_only()),
                ],
        )))
        .unwrap();
    let client = Connection::session().unwrap();
    let name = state.lock().unwrap().registrations[0].clone();
    let proxy = menu(&client, &name);
    let id = child(&layout(&proxy, -1, Vec::new()).1, 0).0;
    click(&proxy, id).unwrap(); // Object method queues while enabled.
    enabled.set(false); // Before delivery, without flushing/replacing the row.
    bus::pump_signals();
    assert_eq!(
        selected.get(),
        0,
        "the UI callback must re-check the live enabled gate"
    );
    enabled.set(true);
    click(&proxy, id).unwrap();
    wait(|| selected.get() == 1);
    drop(handle);
}

pub fn command_row() {
    let (_host, state, service) = fixture();
    let checked = Signal::new(true);
    let enabled = Signal::new(true);
    let clicks = Rc::new(Cell::new(0));
    let count = clicks.clone();
    let ui = std::thread::current().id();
    register_action(
        ActionDef::new("linux.checked", "&Marked")
            .checked_when(checked.clone())
            .enabled_when(enabled.clone()),
    )
    .listen(move |_| {
        assert_eq!(std::thread::current().id(), ui);
        count.set(count.get() + 1);
    });
    let handle = service
        .install(TrayConfig::new().with_menu(MenuDef::new(
            "commands",
            vec![
                MenuItem::command("linux.checked"),
                MenuItem::command("missing.command"),
            ],
        )))
        .unwrap();
    let client = Connection::session().unwrap();
    let name = state.lock().unwrap().registrations[0].clone();
    let proxy = menu(&client, &name);
    let root = layout(&proxy, -1, Vec::new()).1;
    let row = child(&root, 0);
    assert_eq!(<&str>::try_from(&row.1["label"]).unwrap(), "_Marked");
    assert_eq!(i32::try_from(&row.1["toggle-state"]).unwrap(), 1);
    assert!(!bool::try_from(&child(&root, 1).1["enabled"]).unwrap());
    assert!(click(&proxy, child(&root, 1).0).is_err());
    click(&proxy, row.0).unwrap();
    wait(|| clicks.get() == 1);
    checked.set(false);
    enabled.set(false);
    SignalRuntime::flush();
    let row = child(&layout(&proxy, -1, Vec::new()).1, 0);
    assert_eq!(i32::try_from(&row.1["toggle-state"]).unwrap(), 0);
    assert!(!bool::try_from(&row.1["enabled"]).unwrap());
    assert!(click(&proxy, row.0).is_err());
    enabled.set(true);
    SignalRuntime::flush();
    let row = child(&layout(&proxy, -1, Vec::new()).1, 0);
    assert!(bool::try_from(&row.1["enabled"]).unwrap());
    click(&proxy, row.0).unwrap();
    wait(|| clicks.get() == 2);
    drop(handle);
}

pub fn clear_menu() {
    let (_host, state, service) = fixture();
    let checked = Signal::new(false);
    let clicks = Rc::new(Cell::new(0));
    let count = clicks.clone();
    let handle = service
        .install(TrayConfig::new().with_menu(MenuDef::new(
            "old",
            vec![
                    {
        let __u48_label = "Old";
        let __u48_shortcut = None;
        let __u48_callback = move || count.set(count.get() + 1);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-platform-services.tests.common.linux_contracts.tray.rs:261", __u48_sink)
    }
                        .checked(checked.read_only()),
                ],
        )))
        .unwrap();
    let client = Connection::session().unwrap();
    let name = state.lock().unwrap().registrations[0].clone();
    let proxy = menu(&client, &name);
    let stale = child(&layout(&proxy, -1, Vec::new()).1, 0).0;
    click(&proxy, stale).unwrap();
    handle.set_menu(None);
    let cleared_revision = layout(&proxy, -1, Vec::new()).0;
    assert!(layout(&proxy, -1, Vec::new()).1 .2.is_empty());
    assert!(click(&proxy, stale).is_err());
    checked.set(true);
    SignalRuntime::flush();
    bus::pump_signals();
    assert_eq!(clicks.get(), 0);
    assert_eq!(
        layout(&proxy, -1, Vec::new()).0,
        cleared_revision,
        "retired reactive rows must not rebuild the cleared export"
    );
    let count = clicks.clone();
    handle.set_menu(Some(MenuDef::new(
        "new",
        vec![{
        let __u48_label = "New";
        let __u48_shortcut = None;
        let __u48_callback = move || {
            count.set(count.get() + 1)
        };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-platform-services.tests.common.linux_contracts.tray.rs:287", __u48_sink)
    }],
    )));
    let current = child(&layout(&proxy, -1, Vec::new()).1, 0).0;
    assert_ne!(stale, current);
    click(&proxy, current).unwrap();
    wait(|| clicks.get() == 1);
}
pub fn replacement() {
    let (_host, state, service) = fixture();
    let old_count = Rc::new(Cell::new(0));
    let old = old_count.clone();
    let handle = service
        .install(TrayConfig::new().with_menu(MenuDef::new(
            "old",
            vec![{
        let __u48_label = "Old";
        let __u48_shortcut = None;
        let __u48_callback = move || {
                old.set(old.get() + 1)
            };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-platform-services.tests.common.linux_contracts.tray.rs:303", __u48_sink)
    }],
        )))
        .unwrap();
    let client = Connection::session().unwrap();
    let name = state.lock().unwrap().registrations[0].clone();
    let proxy = menu(&client, &name);
    let stale = child(&layout(&proxy, -1, Vec::new()).1, 0).0;
    click(&proxy, stale).unwrap();
    let count = Rc::new(Cell::new(0));
    let capture = count.clone();
    service
        .update(
            &handle,
            TrayConfig::new().with_menu(MenuDef::new(
                "new",
                vec![
                    {
        let __u48_label = "New";
        let __u48_shortcut = None;
        let __u48_callback = move || capture.set(capture.get() + 1);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-platform-services.tests.common.linux_contracts.tray.rs:321", __u48_sink)
    },
                    MenuItem::disabled("Disabled"),
                ],
            )),
        )
        .unwrap();
    let root = layout(&proxy, -1, Vec::new()).1;
    let current = child(&root, 0).0;
    let disabled = child(&root, 1).0;
    assert_ne!(current, stale);
    assert!(click(&proxy, stale).is_err());
    let errors: Vec<i32> = proxy
        .call(
            "EventGroup",
            &(vec![
                (current, "clicked", Value::from(0i32), 0u32),
                (disabled, "clicked", Value::from(0i32), 0u32),
                (stale, "clicked", Value::from(0i32), 0u32),
            ]),
        )
        .unwrap();
    assert_eq!(errors, [disabled, stale]);
    wait(|| count.get() == 1);
    assert_eq!(
        old_count.get(),
        0,
        "queued old ids must not dispatch old or replacement closures"
    );
    let rows: Vec<(i32, HashMap<String, OwnedValue>)> = proxy
        .call("GetGroupProperties", &(vec![current, -1], vec!["label"]))
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, current);
    assert_eq!(rows[0].1.len(), 1);
    let (_updates, errors): (Vec<i32>, Vec<i32>) = proxy
        .call("AboutToShowGroup", &(vec![current, stale]))
        .unwrap();
    assert_eq!(errors, [stale]);
}
pub fn scroll_and_properties() {
    let (_host, state, service) = fixture();
    let handle = service
        .install(TrayConfig::new().with_icon(TrayIcon::SystemTemplate("old")))
        .unwrap();
    let client = Connection::session().unwrap();
    let name = state.lock().unwrap().registrations[0].clone();
    let cached = item(&client, &name, true);
    assert_eq!(cached.get_property::<String>("IconName").unwrap(), "old");
    handle.set_icon(Some(TrayIcon::SystemTemplate("new")));
    handle.set_tooltip(Some("updated".into()));
    wait(|| cached.get_property::<String>("IconName").unwrap() == "new");
    wait(|| cached.get_property::<Tooltip>("ToolTip").unwrap().3 == "updated");
    for (orientation, expected) in [
        (
            "horizontal",
            TrayClickKind::ScrollHorizontal { delta: -9.0 },
        ),
        ("vertical", TrayClickKind::Scroll { delta: -9.0 }),
    ] {
        handle.flash();
        wait(|| cached.get_property::<String>("Status").unwrap() == "NeedsAttention");
        cached
            .call::<_, _, ()>("Scroll", &(-9i32, orientation))
            .unwrap();
        wait(|| {
            handle
                .click_signal()
                .peek()
                .is_some_and(|click| click.kind == expected)
        });
        assert_eq!(handle.click_signal().peek().unwrap().kind, expected);
        wait(|| cached.get_property::<String>("Status").unwrap() == "Active");
    }
    handle.set_tooltip(None);
    wait(|| {
        cached
            .get_property::<Tooltip>("ToolTip")
            .unwrap()
            .3
            .is_empty()
    });
}
pub fn identity_and_title() {
    let (_host, state, service) = fixture();
    let handle = service
        .install(TrayConfig::new().with_tooltip("3 unread"))
        .unwrap();
    let other = service.install(TrayConfig::new()).unwrap();
    let client = Connection::session().unwrap();
    let registered = state.lock().unwrap().registrations.clone();
    let first = item(&client, &registered[0], false);
    let second = item(&client, &registered[1], false);
    let text = |item: &Proxy<'_>, name: &str| item.get_property::<String>(name).unwrap();

    // The panel stores what the user chose for an icon under its id, so a new
    // run of the application must come back with the same one.
    let executable = std::env::current_exe().unwrap();
    let executable = executable.file_stem().unwrap().to_str().unwrap();
    assert_eq!(text(&first, "Id"), executable);
    assert_eq!(text(&second, "Id"), format!("{executable}-2"));

    assert_eq!(text(&first, "Title"), executable);
    let tooltip = first.get_property::<Tooltip>("ToolTip").unwrap();
    assert_eq!((tooltip.2.as_str(), tooltip.3.as_str()), ("", "3 unread"));

    let titled = TrayConfig::new()
        .with_tooltip("4 unread")
        .with_title("Mail");
    service.update(&handle, titled).unwrap();
    assert_eq!(text(&first, "Title"), "Mail");
    let tooltip = first.get_property::<Tooltip>("ToolTip").unwrap();
    assert_eq!(
        (tooltip.2.as_str(), tooltip.3.as_str()),
        ("Mail", "4 unread")
    );
    drop((handle, other));
}
pub fn invalid_icon() {
    let (_host, state, service) = fixture();
    let handle = service
        .install(
            TrayConfig::new()
                .with_icon(TrayIcon::from_bytes(IMAGE))
                .with_tooltip("original")
                .with_menu(MenuDef::new("menu", vec![MenuItem::disabled("original")])),
        )
        .unwrap();
    let client = Connection::session().unwrap();
    let original_names = names(&client);
    assert!(service
        .install(TrayConfig::new().with_icon(TrayIcon::from_bytes(b"invalid".as_slice())))
        .is_err());
    assert_eq!(
        names(&client),
        original_names,
        "failed install must not leak an exported bus name"
    );
    let name = state.lock().unwrap().registrations[0].clone();
    let item = item(&client, &name, false);
    let menu = menu(&client, &name);
    let revision = layout(&menu, -1, Vec::new()).0;
    let pixels: Vec<(i32, i32, Vec<u8>)> = item.get_property("IconPixmap").unwrap();
    assert!(service
        .update(
            &handle,
            TrayConfig::new()
                .with_icon(TrayIcon::from_bytes(b"invalid".as_slice()))
                .with_tooltip("should not apply")
        )
        .is_err());
    assert_eq!(
        item.get_property::<Tooltip>("ToolTip").unwrap().3,
        "original"
    );
    assert_eq!(
        item.get_property::<Vec<(i32, i32, Vec<u8>)>>("IconPixmap")
            .unwrap(),
        pixels
    );
    assert_eq!(layout(&menu, -1, Vec::new()).0, revision);
}
pub fn watcher_restart() {
    let (host, state, service) = fixture();
    state.lock().unwrap().reject = true;
    let client = Connection::session().unwrap();
    let before = names(&client);
    assert!(service.install(TrayConfig::new()).is_err());
    assert_eq!(names(&client), before);
    state.lock().unwrap().reject = false;
    let handle = service.install(TrayConfig::new()).unwrap();
    let name = state.lock().unwrap().registrations[0].clone();
    host.close().unwrap();
    let _replacement = watcher(state.clone());
    wait(|| state.lock().unwrap().registrations.len() == 2);
    assert_eq!(state.lock().unwrap().registrations[1], name);
    assert!(owns(&client, &name));
    drop(handle);
    assert!(!owns(&client, &name));
}
