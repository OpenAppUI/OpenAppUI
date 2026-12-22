//! Portal dialogs run on a worker; their await yields to the UI executor.

use crate::dialog::{FileDialog, FileDialogBackend};
use std::path::PathBuf;

thread_local! {
    static PARENTS: std::cell::RefCell<std::collections::HashMap<crate::WindowId, std::sync::Weak<winit::window::Window>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn register_window(id: crate::WindowId, window: &std::sync::Arc<winit::window::Window>) {
    PARENTS.with(|parents| {
        let mut parents = parents.borrow_mut();
        parents.retain(|_, window| window.strong_count() != 0);
        parents.insert(id, std::sync::Arc::downgrade(window));
    });
}

#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn native_window(id: crate::WindowId) -> Option<std::sync::Arc<winit::window::Window>> {
    PARENTS.with(|parents| parents.borrow().get(&id)?.upgrade())
}

/// The live framework window whose native X11 window is `xid`.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn window_for_x11(xid: u64) -> Option<crate::WindowId> {
    use winit::raw_window_handle::HasWindowHandle as _;
    PARENTS.with(|parents| {
        parents.borrow().iter().find_map(|(id, window)| {
            let window = window.upgrade()?;
            let raw = window.window_handle().ok()?.as_raw();
            (super::window_handle::x11_window_from_raw_handle(raw) == Some(xid)).then_some(*id)
        })
    })
}

#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn first_window() -> Option<crate::WindowId> {
    crate::focused_window().or_else(|| {
        PARENTS.with(|parents| {
            parents
                .borrow()
                .iter()
                .filter(|(_, window)| window.strong_count() != 0)
                .map(|(id, _)| *id)
                .min_by_key(|id| id.raw().get())
        })
    })
}

pub(crate) struct LinuxFileDialogBackend;

impl FileDialogBackend for LinuxFileDialogBackend {
    fn open_file(&self, dialog: &FileDialog) -> Option<PathBuf> {
        sync(dialog.clone(), false)
    }
    fn save_file(&self, dialog: &FileDialog) -> Option<PathBuf> {
        sync(dialog.clone(), true)
    }
}

fn sync(dialog: FileDialog, save: bool) -> Option<PathBuf> {
    if crate::app::event_loop_running() {
        log::warn!("Linux FileDialog: use open_file_async/save_file_async inside the event loop");
        return None;
    }
    smol::block_on(show(dialog, save))
}

#[cfg_attr(debug_assertions, inline(never))]
pub(crate) async fn show(dialog: FileDialog, save: bool) -> Option<PathBuf> {
    // Keep the parent alive on the worker until its request finishes. rfd
    // copies its raw handles and exports the Wayland xdg-foreign identifier.
    let parent = dialog
        .parent
        .as_ref()
        .and_then(|parent| parent.native_window())
        .or_else(|| {
            let focused = crate::window::focused_window()?;
            PARENTS.with(|parents| parents.borrow().get(&focused)?.upgrade())
        });
    let mut builder = rfd::AsyncFileDialog::new();
    if let Some(parent) = &parent {
        builder = builder.set_parent(parent.as_ref());
    }
    if let Some(title) = &dialog.title {
        builder = builder.set_title(title);
    }
    if let Some(name) = &dialog.default_name {
        builder = builder.set_file_name(name);
    }
    for (name, extensions) in crate::dialog::rfd_filter_specs(&dialog) {
        let extensions: Vec<_> = extensions
            .iter()
            .map(|extension| crate::dialog::any_case_extension(extension))
            .collect();
        builder = builder.add_filter(&name, &extensions);
    }
    let future: std::pin::Pin<
        Box<dyn std::future::Future<Output = Option<rfd::FileHandle>> + Send>,
    > = if save {
        Box::pin(builder.save_file())
    } else {
        Box::pin(builder.pick_file())
    };
    smol::unblock(move || {
        let _parent = parent;
        let connection = super::bus::session()?;
        let daemon = zbus::blocking::fdo::DBusProxy::new(&connection).ok()?;
        let portal = "org.freedesktop.portal.Desktop".try_into().ok()?;
        if !daemon.name_has_owner(portal).unwrap_or(false) {
            log::warn!("Linux FileDialog: desktop portal is unavailable");
            return None;
        }
        smol::block_on(future).map(|file| file.path().to_path_buf())
    })
    .await
}
