//! Windows file dialogs through the existing audited rfd pin.
//! rfd initializes STA for each call and balances only its own COM reference;
//! the platform-owned apartment and winit's OleInitialize remain alive.
use crate::dialog::{rfd_filter_specs, FileDialog, FileDialogBackend};
use std::path::PathBuf;

pub(crate) struct RfdFileDialogBackend;

fn show(dialog: &FileDialog, save: bool) -> Option<PathBuf> {
    // Hold the native parent alive for the whole modal call, without keeping
    // the platform registry borrowed across the nested native message loop.
    let parent = dialog.parent.as_ref().and_then(|p| p.native_window());
    let mut builder = rfd::FileDialog::new();
    if let Some(parent) = &parent {
        builder = builder.set_parent(parent.as_ref());
    }
    if let Some(title) = &dialog.title {
        builder = builder.set_title(title);
    }
    if save {
        if let Some(name) = &dialog.default_name {
            builder = builder.set_file_name(name);
        }
    }
    for (name, extensions) in rfd_filter_specs(dialog) {
        builder = builder.add_filter(name, &extensions);
    }
    if save {
        builder.save_file()
    } else {
        builder.pick_file()
    }
}
impl FileDialogBackend for RfdFileDialogBackend {
    fn open_file(&self, dialog: &FileDialog) -> Option<PathBuf> {
        show(dialog, false)
    }
    fn save_file(&self, dialog: &FileDialog) -> Option<PathBuf> {
        show(dialog, true)
    }
}
