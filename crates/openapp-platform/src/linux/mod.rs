//! Linux-specific platform seams.
//!
//! This namespace is available on every host so its raw-handle decisions can
//! be tested without a live Linux event loop. Each OS-specific mechanism
//! applies its target gate inside its own module.

/// X11/Wayland native handle extraction and X11 portal parent identifiers.
pub mod window_handle;

/// Bounded D-Bus connections and main-thread signal delivery.
#[cfg(target_os = "linux")]
pub mod bus;

#[cfg(target_os = "linux")]
pub mod appearance;

#[cfg(target_os = "linux")]
pub(crate) mod terminate;

#[cfg(target_os = "linux")]
pub(crate) mod clipboard;

#[cfg(target_os = "linux")]
pub(crate) mod dialog;

/// X11 passive global shortcut registration; Wayland degrades explicitly.
#[cfg(target_os = "linux")]
pub mod hotkey;

/// Existing-window Wayland activation and KDE appmenu address requests.
#[cfg(target_os = "linux")]
pub mod activation;

/// Lifetime-bound X11/Wayland portal parents exported outside the UI thread.
#[cfg(target_os = "linux")]
pub mod portal_parent;
