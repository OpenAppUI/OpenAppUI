//! Extensions on the window's own Wayland connection. No second wl_surface is created.

use std::cell::RefCell;
use std::collections::HashMap;
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wayland_client::protocol::{wl_callback, wl_registry, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;
use wayland_protocols_plasma::appmenu::client::{
    org_kde_kwin_appmenu::OrgKdeKwinAppmenu, org_kde_kwin_appmenu_manager::OrgKdeKwinAppmenuManager,
};
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};

#[derive(Default)]
struct Globals {
    activation: Option<(u32, u32)>,
    appmenu: Option<(u32, u32)>,
    done: bool,
}
impl Dispatch<wl_registry::WlRegistry, u8> for Globals {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &u8,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "xdg_activation_v1" => state.activation = Some((name, version)),
                "org_kde_kwin_appmenu_manager" => state.appmenu = Some((name, version)),
                _ => {}
            }
        }
    }
}
impl Dispatch<wl_callback::WlCallback, ()> for Globals {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.done = true;
    }
}
wayland_client::delegate_noop!(Globals: ignore XdgActivationV1);
wayland_client::delegate_noop!(Globals: ignore OrgKdeKwinAppmenuManager);
wayland_client::delegate_noop!(Globals: ignore OrgKdeKwinAppmenu);

struct Extensions {
    connection: Connection,
    surface: wl_surface::WlSurface,
    activation: Option<XdgActivationV1>,
    appmenu: Option<OrgKdeKwinAppmenu>,
    // Last field: guest connection/proxies must drop before the native display.
    _window: Arc<winit::window::Window>,
}
impl Drop for Extensions {
    fn drop(&mut self) {
        if let Some(menu) = self.appmenu.take() {
            menu.release();
        }
        if let Some(activation) = self.activation.take() {
            activation.destroy();
        }
        let _ = self.connection.flush();
        // The borrowed surface is never destroyed here; winit owns it.
    }
}
impl Extensions {
    fn new(window: Arc<winit::window::Window>) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) = window.display_handle().ok()?.as_raw() else {
            return None;
        };
        let RawWindowHandle::Wayland(surface) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the Arc stored below keeps winit's wl_display and wl_surface
        // alive; all operations and teardown run on the owning event-loop thread.
        let backend = unsafe {
            wayland_backend::client::Backend::from_foreign_display(display.display.as_ptr().cast())
        };
        let connection = Connection::from_backend(backend);
        // SAFETY: this live pointer is a wl_surface from this exact display.
        let id = unsafe {
            wayland_backend::client::ObjectId::from_ptr(
                wl_surface::WlSurface::interface(),
                surface.surface.as_ptr().cast(),
            )
        }
        .ok()?;
        let surface = wl_surface::WlSurface::from_id(&connection, id).ok()?;
        let mut queue = connection.new_event_queue::<Globals>();
        let handle = queue.handle();
        let registry = connection.display().get_registry(&handle, 0u8);
        let callback = connection.display().sync(&handle, ());
        let mut state = Globals::default();
        let deadline = Instant::now() + Duration::from_millis(150);
        let ready = (|| {
            connection.flush().ok()?;
            while !state.done {
                queue.dispatch_pending(&mut state).ok()?;
                if state.done {
                    break;
                }
                let remaining = deadline.checked_duration_since(Instant::now())?;
                if let Some(read) = queue.prepare_read() {
                    let mut fd = libc::pollfd {
                        fd: read.connection_fd().as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    // SAFETY: one initialized pollfd; deadline is at most 150 ms.
                    if unsafe { libc::poll(&mut fd, 1, remaining.as_millis().max(1) as i32) } <= 0 {
                        return None;
                    }
                    read.read().ok()?;
                } else {
                    std::thread::yield_now();
                }
            }
            Some(())
        })()
        .is_some();
        let activation = if ready {
            state
                .activation
                .map(|(name, _)| registry.bind::<XdgActivationV1, _, _>(name, 1, &handle, ()))
        } else {
            None
        };
        let appmenu = if ready {
            state.appmenu.map(|(name, version)| {
                let manager = registry.bind::<OrgKdeKwinAppmenuManager, _, _>(
                    name,
                    version.min(2),
                    &handle,
                    (),
                );
                let menu = manager.create(&surface, &handle, ());
                if manager.version() >= 2 {
                    manager.release();
                } else {
                    let _ = connection.backend().destroy_object(&manager.id());
                }
                menu
            })
        } else {
            None
        };
        let _ = connection.backend().destroy_object(&registry.id());
        if !state.done {
            let _ = connection.backend().destroy_object(&callback.id());
        }
        let _ = connection.flush();
        Some(Self {
            connection,
            surface,
            activation,
            appmenu,
            _window: window,
        })
    }
}

thread_local! { static WINDOWS: RefCell<HashMap<crate::WindowId, Extensions>> = RefCell::new(HashMap::new()); }
#[cfg_attr(debug_assertions, inline(never))]
fn closed(id: crate::WindowId) {
    WINDOWS.with(|windows| {
        windows.borrow_mut().remove(&id);
    });
}
fn with_window<T>(id: crate::WindowId, f: impl FnOnce(&Extensions) -> T) -> Option<T> {
    // The thread-local is named only in the non-generic fn below (tests/misc_12/conf_tls_outside_hot_patches.rs).
    let mut f = Some(f);
    let mut out = None;
    with_window_dyn(id, &mut |extensions| {
        out = Some((Option::take(&mut f)
            .expect("with_window_dyn runs its closure once"))(
            extensions
        ))
    })?;
    out
}

#[cfg_attr(debug_assertions, inline(never))]
fn with_window_dyn(id: crate::WindowId, f: &mut dyn FnMut(&Extensions)) -> Option<()> {
    crate::__private::register_window_close_hook(closed);
    WINDOWS.with(|windows| {
        let mut windows = windows.borrow_mut();
        if let std::collections::hash_map::Entry::Vacant(entry) = windows.entry(id) {
            entry.insert(Extensions::new(super::dialog::native_window(id)?)?);
        }
        f(windows.get(&id)?);
        Some(())
    })
}

/// Submit a forwarded activation token for an existing Wayland window.
/// True means the request was queued; the compositor decides whether to focus it.
pub fn activate_window(id: crate::WindowId, token: &str) -> bool {
    if token.is_empty() || token.len() > 4096 || token.contains('\0') {
        return false;
    }
    with_window(id, |window| {
        let Some(activation) = &window.activation else {
            return false;
        };
        activation.activate(token.into(), &window.surface);
        window.connection.flush().is_ok()
    })
    .unwrap_or(false)
}

/// Apply a secondary-launch token to the focused or first remaining window.
pub fn activate_existing_window(token: &str) -> bool {
    super::dialog::first_window().is_some_and(|id| activate_window(id, token))
}

/// Associate an exported dbusmenu address with a KDE Wayland surface.
/// Returns false when the compositor offers no appmenu protocol.
pub fn set_appmenu_address(id: crate::WindowId, service: &str, path: &str) -> bool {
    with_window(id, |window| {
        let Some(menu) = &window.appmenu else {
            return false;
        };
        menu.set_address(service.into(), path.into());
        window.connection.flush().is_ok()
    })
    .unwrap_or(false)
}
