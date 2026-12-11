//! Per-window dbusmenu exports for the X11 registrar and KDE Wayland appmenu.

use super::dbusmenu::{self, Actions, DbusMenu, SharedMenu, Snapshot};
use crate::MenuDef;
use openapp_platform::{linux::bus, WindowId};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use zbus::blocking::{Connection, Proxy};

const REGISTRAR: &str = "com.canonical.AppMenu.Registrar";
const PATH: &str = "/com/openapp/MenuBar";
const IFACE: &str = "com.canonical.dbusmenu";

#[must_use = "dropping a native menu unregisters its export and cancels its subscriptions"]
struct NativeMenu {
    connection: Connection,
    xid: Option<u32>,
    active: openapp_signals::Signal<bool>,
    snapshot: SharedMenu,
    actions: Rc<RefCell<Actions>>,
    next_id: Cell<i32>,
    _events: bus::SignalSubscription,
    watcher: RefCell<Option<bus::SignalSubscription>>,
    effect: RefCell<Option<openapp_signals::EffectHandle>>,
}
impl NativeMenu {
    fn register(&self) -> bool {
        let Some(xid) = self.xid else {
            return self.active.get();
        };
        let registered = Proxy::new(
            &self.connection,
            REGISTRAR,
            "/com/canonical/AppMenu/Registrar",
            REGISTRAR,
        )
        .and_then(|proxy| {
            proxy.call::<_, _, ()>(
                "RegisterWindow",
                &(
                    xid,
                    zbus::zvariant::ObjectPath::try_from(PATH).expect("constant path"),
                ),
            )
        })
        .is_ok();
        self.active.set(registered);
        registered
    }
    fn update(&self, def: &MenuDef) {
        let mut next = self.next_id.get();
        let (root, actions) = match dbusmenu::plan(Some(def), &mut next) {
            Ok(plan) => plan,
            Err(error) => {
                log::warn!("Linux menu: {error}");
                return;
            }
        };
        self.next_id.set(next);
        *self.actions.borrow_mut() = actions;
        let revision = {
            let mut snapshot = self.snapshot.lock().unwrap_or_else(|p| p.into_inner());
            snapshot.root = root;
            snapshot.revision = snapshot.revision.wrapping_add(1);
            snapshot.revision
        };
        let _ = self.connection.emit_signal(
            None::<&str>,
            PATH,
            IFACE,
            "LayoutUpdated",
            &(revision, 0i32),
        );
    }
}
impl Drop for NativeMenu {
    fn drop(&mut self) {
        if let Some(xid) = self.xid {
            if self.active.get() {
                if let Ok(proxy) = Proxy::new(
                    &self.connection,
                    REGISTRAR,
                    "/com/canonical/AppMenu/Registrar",
                    REGISTRAR,
                ) {
                    let _: zbus::Result<()> = proxy.call("UnregisterWindow", &(xid,));
                }
            }
        }
        self.effect.get_mut().take();
        self.watcher.get_mut().take();
        let _ = self.connection.clone().close();
    }
}
thread_local! { static MENUS: RefCell<std::collections::HashMap<WindowId, Rc<NativeMenu>>> = RefCell::new(std::collections::HashMap::new()); }
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn closed(id: WindowId) {
    MENUS.with(|menus| {
        menus.borrow_mut().remove(&id);
    });
}

/// Whether native registration succeeded; the drawn bar is suppressed only then.
#[cfg_attr(debug_assertions, inline(never))]
pub fn is_active(window: WindowId) -> bool {
    MENUS.with(|menus| {
        menus
            .borrow()
            .get(&window)
            .is_some_and(|menu| menu.active.get())
    })
}

/// Export a menu for a live native window. Missing desktop support keeps the drawn bar.
#[cfg_attr(debug_assertions, inline(never))]
pub fn install(window: WindowId, def: &MenuDef) -> bool {
    if !openapp_platform::linux::window_handle::has_native_window(window) {
        return false;
    }
    if let Some(menu) = MENUS.with(|menus| menus.borrow().get(&window).cloned()) {
        menu.update(def);
        let weak = Rc::downgrade(&menu);
        *menu.effect.borrow_mut() = Some(crate::menu::follow_menu(def.clone(), move |def| {
            if let Some(menu) = weak.upgrade() {
                menu.update(def);
            }
        }));
        return menu.active.get();
    }
    let xid = openapp_platform::linux::window_handle::portal_parent_for_window(window)
        .and_then(|parent| u32::from_str_radix(parent.strip_prefix("x11:")?, 16).ok());
    let Some(connection) = bus::dedicated_session() else {
        return false;
    };
    if xid.is_some()
        && !zbus::blocking::fdo::DBusProxy::new(&connection)
            .ok()
            .is_some_and(|proxy| {
                proxy
                    .name_has_owner(REGISTRAR.try_into().expect("constant bus name"))
                    .unwrap_or(false)
            })
    {
        return false;
    }
    let mut next_id = 1;
    let (root, actions) = match dbusmenu::plan(Some(def), &mut next_id) {
        Ok(plan) => plan,
        Err(error) => {
            log::warn!("Linux menu: {error}");
            return false;
        }
    };
    let snapshot = Arc::new(Mutex::new(Snapshot { revision: 1, root }));
    let actions = Rc::new(RefCell::new(actions));
    let callbacks = actions.clone();
    let (sender, events) = bus::main_thread_channel(move |event| {
        if let super::tray::Event::Menu(id) = event {
            let action = callbacks.borrow().get(&id).cloned();
            if let Some(action) = action {
                action();
            }
        }
    });
    if connection
        .object_server()
        .at(
            PATH,
            DbusMenu {
                snapshot: snapshot.clone(),
                sender,
            },
        )
        .is_err()
    {
        return false;
    }
    let menu = Rc::new(NativeMenu {
        connection,
        xid,
        active: openapp_signals::Signal::new(false),
        snapshot,
        actions,
        next_id: Cell::new(next_id),
        _events: events,
        watcher: RefCell::new(None),
        effect: RefCell::new(None),
    });
    let active = if xid.is_some() {
        menu.register()
    } else {
        let name = menu
            .connection
            .unique_name()
            .map(|name| name.as_str())
            .unwrap_or("");
        openapp_platform::linux::activation::set_appmenu_address(window, name, PATH)
    };
    if !active {
        return false;
    }
    menu.active.set(true);
    if xid.is_some() {
        let weak = Rc::downgrade(&menu);
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")
            .expect("constant bus name")
            .interface("org.freedesktop.DBus")
            .expect("constant interface")
            .member("NameOwnerChanged")
            .expect("constant member")
            .add_arg(REGISTRAR)
            .expect("constant argument")
            .build();
        *menu.watcher.borrow_mut() = bus::subscribe_signal(
            &menu.connection,
            rule.into(),
            |message| {
                let (_, _, owner): (String, String, String) = message.body().deserialize().ok()?;
                Some(!owner.is_empty())
            },
            move |present| {
                if let Some(menu) = weak.upgrade() {
                    if present {
                        menu.register();
                    } else {
                        menu.active.set(false);
                    }
                    openapp_platform::wake_event_loop();
                }
            },
        )
        .ok();
    }
    let weak = Rc::downgrade(&menu);
    *menu.effect.borrow_mut() = Some(crate::menu::follow_menu(def.clone(), move |def| {
        if let Some(menu) = weak.upgrade() {
            menu.update(def);
        }
    }));
    MENUS.with(|menus| menus.borrow_mut().insert(window, menu));
    openapp_platform::__private::register_window_close_hook(closed);
    true
}
