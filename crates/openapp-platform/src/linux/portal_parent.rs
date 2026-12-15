//! Export a portal parent on the caller's worker, retaining the native window.

use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wayland_client::protocol::{wl_callback, wl_registry, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::foreign::{
    zv1::client::{zxdg_exported_v1, zxdg_exporter_v1::ZxdgExporterV1},
    zv2::client::{zxdg_exported_v2, zxdg_exporter_v2::ZxdgExporterV2},
};
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};

/// Capture a live parent on its event-loop thread before starting a worker.
pub struct PortalParent {
    window: Option<Arc<winit::window::Window>>,
}

impl PortalParent {
    /// An absent or closed window produces an unparented request.
    pub fn for_window(id: Option<crate::WindowId>) -> Self {
        Self {
            window: id.and_then(super::dialog::native_window),
        }
    }

    /// Export outside the UI thread. Compositors without xdg-foreign use an
    /// empty parent. Registry discovery and export share a 500 ms deadline.
    pub fn export(self) -> ExportedPortalParent {
        let mut parent = ExportedPortalParent {
            identifier: String::new(),
            wayland: None,
            _window: self.window,
        };
        let Some(window) = &parent._window else {
            return parent;
        };
        let Ok(handle) = window.window_handle() else {
            return parent;
        };
        let raw = handle.as_raw();
        if let Some(identifier) = super::window_handle::portal_parent_identifier(raw) {
            parent.identifier = identifier;
            return parent;
        }
        let (RawWindowHandle::Wayland(surface), Ok(display)) = (raw, window.display_handle())
        else {
            return parent;
        };
        let RawDisplayHandle::Wayland(display) = display.as_raw() else {
            return parent;
        };
        // SAFETY: the retained Arc keeps both borrowed pointers alive until the
        // exported protocol objects and guest connection have been destroyed.
        let backend = unsafe {
            wayland_backend::client::Backend::from_foreign_display(display.display.as_ptr().cast())
        };
        let connection = Connection::from_backend(backend);
        // SAFETY: winit's live wl_surface belongs to this exact wl_display.
        let id = unsafe {
            wayland_backend::client::ObjectId::from_ptr(
                wl_surface::WlSurface::interface(),
                surface.surface.as_ptr().cast(),
            )
        };
        let Ok(surface) = id.and_then(|id| wl_surface::WlSurface::from_id(&connection, id)) else {
            return parent;
        };
        let mut queue = connection.new_event_queue::<State>();
        let handle = queue.handle();
        let mut guard = WaylandExport {
            registry: connection.display().get_registry(&handle, ()),
            callback: Some(connection.display().sync(&handle, ())),
            exporter: None,
            exported: None,
            connection,
        };
        let deadline = Instant::now() + Duration::from_millis(500);
        let mut state = State::default();
        if dispatch_until(&mut queue, &mut state, deadline, |state| state.done) {
            // Prefer v2, retaining v1 support for older compositors.
            if let Some(name) = state.v2 {
                let exporter = guard
                    .registry
                    .bind::<ZxdgExporterV2, _, _>(name, 1, &handle, ());
                guard.exported = Some(Exported::V2(exporter.export_toplevel(
                    &surface,
                    &handle,
                    (),
                )));
                guard.exporter = Some(Exporter::V2(exporter));
            } else if let Some(name) = state.v1 {
                let exporter = guard
                    .registry
                    .bind::<ZxdgExporterV1, _, _>(name, 1, &handle, ());
                guard.exported = Some(Exported::V1(exporter.export(&surface, &handle, ())));
                guard.exporter = Some(Exporter::V1(exporter));
            }
            guard.callback = None; // The completed sync callback destroys itself.
            if guard.exported.is_some()
                && dispatch_until(&mut queue, &mut state, deadline, |state| {
                    state.token.is_some()
                })
            {
                let token = state.token.take().expect("checked export token");
                if !token.is_empty() {
                    parent.identifier = format!("wayland:{token}");
                    parent.wayland = Some(guard);
                    return parent;
                }
            }
        }
        log::debug!("Linux portal parent: xdg-foreign export unavailable or timed out");
        parent
    }
}

/// Keep this guard through every portal response, including PreparePrint/Print.
/// Dropping it unexports the Wayland token before releasing the native window.
pub struct ExportedPortalParent {
    identifier: String,
    wayland: Option<WaylandExport>,
    // Rust drops fields in declaration order: the native window must be last.
    _window: Option<Arc<winit::window::Window>>,
}
impl ExportedPortalParent {
    /// The portal wire identifier, or empty when no parent can be exported.
    pub fn identifier(&self) -> &str {
        &self.identifier
    }
}

enum Exported {
    V1(zxdg_exported_v1::ZxdgExportedV1),
    V2(zxdg_exported_v2::ZxdgExportedV2),
}
enum Exporter {
    V1(ZxdgExporterV1),
    V2(ZxdgExporterV2),
}
struct WaylandExport {
    registry: wl_registry::WlRegistry,
    callback: Option<wl_callback::WlCallback>,
    exporter: Option<Exporter>,
    exported: Option<Exported>,
    connection: Connection,
}
impl Drop for WaylandExport {
    fn drop(&mut self) {
        if let Some(exported) = &self.exported {
            match exported {
                Exported::V1(exported) => exported.destroy(),
                Exported::V2(exported) => exported.destroy(),
            }
        }
        if let Some(exporter) = &self.exporter {
            match exporter {
                Exporter::V1(exporter) => exporter.destroy(),
                Exporter::V2(exporter) => exporter.destroy(),
            }
        }
        let _ = self
            .connection
            .backend()
            .destroy_object(&self.registry.id());
        if let Some(callback) = &self.callback {
            let _ = self.connection.backend().destroy_object(&callback.id());
        }
        let _ = self.connection.flush();
        // Never destroy the borrowed wl_surface or disconnect winit's display.
    }
}

#[derive(Default)]
struct State {
    v1: Option<u32>,
    v2: Option<u32>,
    done: bool,
    token: Option<String>,
}
impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            match interface.as_str() {
                "zxdg_exporter_v2" => state.v2 = Some(name),
                "zxdg_exporter_v1" => state.v1 = Some(name),
                _ => {}
            }
        }
    }
}
impl Dispatch<wl_callback::WlCallback, ()> for State {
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
impl Dispatch<zxdg_exported_v1::ZxdgExportedV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &zxdg_exported_v1::ZxdgExportedV1,
        event: zxdg_exported_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_exported_v1::Event::Handle { handle } = event {
            state.token = Some(handle);
        }
    }
}
impl Dispatch<zxdg_exported_v2::ZxdgExportedV2, ()> for State {
    fn event(
        state: &mut Self,
        _: &zxdg_exported_v2::ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle } = event {
            state.token = Some(handle);
        }
    }
}
wayland_client::delegate_noop!(State: ignore ZxdgExporterV1);
wayland_client::delegate_noop!(State: ignore ZxdgExporterV2);

fn dispatch_until(
    queue: &mut wayland_client::EventQueue<State>,
    state: &mut State,
    deadline: Instant,
    ready: impl Fn(&State) -> bool,
) -> bool {
    loop {
        if queue.flush().is_err() || queue.dispatch_pending(state).is_err() {
            return false;
        }
        if ready(state) {
            return true;
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return false;
        };
        if let Some(read) = queue.prepare_read() {
            let mut fd = libc::pollfd {
                fd: read.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: a single initialized pollfd; timeout is bounded to 500 ms.
            let result = unsafe { libc::poll(&mut fd, 1, remaining.as_millis().max(1) as i32) };
            if result < 0
                && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
            {
                continue;
            }
            if result <= 0 || read.read().is_err() {
                return false;
            }
        } else {
            std::thread::yield_now();
        }
    }
}
