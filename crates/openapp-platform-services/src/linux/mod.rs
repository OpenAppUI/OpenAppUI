//! Linux platform-service installation.
//!
//! Each native backend below replaces its corresponding `Noop*` fallback in
//! the single service bundle.

pub mod filesystem;
pub mod locale;
pub mod menu;
pub mod mime;
pub mod power;
pub mod print;
pub mod single_instance;
pub mod url;
pub mod volume_info;

pub(crate) mod dbusmenu;
pub(crate) mod image;
/// Dock badge and progress through the Unity LauncherEntry protocol.
pub mod launcher_entry;
pub mod notification;
pub mod tray;

pub(crate) fn xdg_data_home() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/share"))
        })
}
