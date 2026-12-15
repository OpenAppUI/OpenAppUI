//! Error taxonomy for `openapp-platform`.
//!
//! `PlatformError` is a single public enum spanning every platform-layer
//! fault — window creation, clipboard access, file dialogs, menus, window
//! chrome, file-system and URL boundaries, and unsupported operations. The
//! enum is exhaustive: a variant a later release adds is a compile error in
//! a caller's match, never a silent wildcard arm.
//!
//! The enum carries `&'static str` backend tags + owned `String` messages so
//! swapping the underlying dep (winit, NSPasteboard, NSOpenPanel, NSMenu,
//! Win32 IFileOpenDialog, etc.) does not break the public API. **No foreign
//! types ever appear in any variant.** Per `docs/Dependency_Roadmap.md` Fix
//! #2 (no `thiserror`), the `Display` and `Error` impls are hand-written.

#![deny(unsafe_code)]

use core::fmt;

/// How the application's menu bar presents — the process-global choice
/// `WidgetApp::menu_bar_presentation` commits.
///
/// - [`Self::Drawn`] (the default): the framework draws the bar inside each
///   window's canvas, the same on every platform.
/// - [`Self::Native`]: the platform's own menu bar — on macOS the app-global
///   `NSMenu` bar, on Windows a per-window `HMENU` bar, on Linux the desktop's
///   exported menu. Where no native bar is available yet, the drawn bar stands
///   in.
///
/// The policy is set once per process; asking for a different one afterwards
/// is refused.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuPolicy {
    /// Default: the framework-drawn bar in each window's canvas.
    Drawn,
    /// The platform's own menu bar (app-global on macOS, per-window on
    /// Windows, exported on Linux), with the drawn bar as the fallback.
    Native,
}

impl MenuPolicy {
    /// Whether the menu bar is the platform's own ([`Self::Native`]); every
    /// other policy draws it in the window.
    pub fn is_native(self) -> bool {
        match self {
            Self::Native => true,
            Self::Drawn => false,
        }
    }
}

/// Context-menu presentation policy.
///
/// Controls how right-click context menus are presented: as native
/// platform menus (`NSMenu` on macOS, `TrackPopupMenu` on Windows) or as
/// in-canvas Skia popups.
///
/// DECOUPLED from [`MenuPolicy`]: `MenuPolicy` governs the menu BAR only (drawn vs the platform's native bar);
/// context menus are policy-keyed independently, so an app can keep the
/// default in-canvas menu bar while getting native right-click menus —
/// and vice versa.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContextMenuPolicy {
    /// Default: native platform context menus where the platform has
    /// them (macOS and Windows) — accessible out of the box (screen
    /// readers and full keyboard access come free with the OS menu).
    /// Falls back to in-canvas rendering on Linux and in headless
    /// harnesses.
    PlatformNative,
    /// Force the in-canvas Skia `ContextMenu` popups everywhere — the
    /// easy opt-out for apps that theme their menus, plus the
    /// fallback rendering path where no native menu exists.
    InCanvas,
}

impl Default for ContextMenuPolicy {
    /// [`ContextMenuPolicy::PlatformNative`] — native context menus are
    /// the accessible out-of-the-box behavior;
    /// [`ContextMenuPolicy::InCanvas`] is the explicit opt-out.
    fn default() -> Self {
        Self::PlatformNative
    }
}

/// Errors produced by the `openapp-platform` crate.
///
/// Exhaustive: a variant a later release adds is a compile error in the
/// caller's match, never a silent wildcard arm.
#[derive(Debug)]
pub enum PlatformError {
    /// A declared owner is not live in the receiving window runtime.
    MissingWindowOwner {
        /// The exact owner named by WindowConfig::owned_by.
        owner: crate::WindowId,
    },

    /// The window backend (winit on Linux/Windows; AppKit on macOS) failed
    /// to create a window. The `backend` tag identifies which translation
    /// layer produced the failure (`"winit"`, `"appkit"`); the `message`
    /// field carries the boundary-converted explanation.
    WindowCreation {
        /// Backend identifier (e.g. `"winit"`, `"appkit"`).
        backend: &'static str,
        /// Human-readable explanation, suitable for `fmt::Display`.
        message: String,
    },

    /// The clipboard backend rejected a read or write. The `message` field
    /// carries the boundary-converted explanation (e.g.
    /// `"NSPasteboard setString:forType: returned false"`). No foreign
    /// error types are embedded.
    ClipboardAccess {
        /// Human-readable explanation, suitable for `fmt::Display`.
        message: String,
    },

    /// The file-dialog backend (NSOpenPanel / NSSavePanel on macOS;
    /// IFileOpenDialog on Windows) failed to construct or run a dialog.
    FileDialog {
        /// Human-readable explanation, suitable for `fmt::Display`.
        message: String,
    },

    /// The menu backend (NSMenu on macOS; HMENU on Windows) failed to
    /// install or update a menu.
    MenuCreation {
        /// Human-readable explanation, suitable for `fmt::Display`.
        message: String,
    },

    /// A conflicting [`ContextMenuPolicy`] was requested after the
    /// process-global policy was already frozen by an earlier
    /// `set_context_menu_policy` call (CM-1). Mirrors the once-set
    /// semantics of the menu-BAR policy setter, but with a dedicated
    /// conflict variant instead of piggybacking on
    /// a menu-bar error — both context-menu
    /// policies are supported on every platform; only the second,
    /// contradictory call is invalid.
    ContextMenuPolicyConflict {
        /// The policy the rejected call requested.
        requested: ContextMenuPolicy,
        /// The policy already installed by the first call.
        existing: ContextMenuPolicy,
    },

    /// The window's [`WindowChrome::Custom`](crate::WindowChrome::Custom)
    /// cannot lay out a title bar: its height is not finite and positive, or
    /// a draggable region is not finite with a non-negative size. Returned by
    /// `validate_chrome` (in `window.rs`) before the window opens.
    InvalidChrome {
        /// Human-readable explanation, suitable for `fmt::Display`.
        message: String,
    },

    /// A malformed application identity: refused by
    /// [`validate_app_id`](crate::identity::validate_app_id) or
    /// [`validate_aumid`](crate::identity::validate_aumid) before anything
    /// uses it.
    InvalidIdentity {
        /// Which identity was refused.
        kind: crate::identity::IdentityKind,
        /// What is wrong with it.
        reason: &'static str,
    },

    /// A capability is not implemented on the current backend. Used by the
    /// platform-services layer when (e.g.) clipboard or file-dialog support
    /// is requested on a target without an implementation.
    Unsupported {
        /// The capability name (e.g. `"clipboard"`).
        capability: &'static str,
        /// The backend identifier (e.g. `"none"`, `"linux"`, `"wasm"`).
        backend: &'static str,
    },

    /// A file-system operation failed at the OS boundary. Carries the failing
    /// `operation` tag (`"read_dir"`, `"move_to_trash"`, `"reveal"`) + the
    /// boundary-converted `message` (an `std::io::Error` rendering on the
    /// cross-platform `std::fs` path; an `NSError` rendering on the macOS
    /// trash/reveal path). No foreign error types are embedded.
    ///
    /// The file-system services of `openapp-platform-services` report through
    /// this one variant rather than a per-service error enum.
    FileSystem {
        /// The failing operation tag (e.g. `"read_dir"`, `"move_to_trash"`).
        operation: &'static str,
        /// Human-readable explanation, suitable for `fmt::Display`.
        message: String,
    },

    /// A URL string could not be parsed into a valid `url::Url`.
    ///
    /// Carries the offending `input` string plus the boundary-converted
    /// `message` (the `url::ParseError` rendering — NO foreign error type is
    /// embedded, per this enum's `&'static str` + owned-`String` discipline).
    ///
    /// Returned by the umbrella `openapp::open_url(&str)`, which parses its
    /// argument before handing the `Url` to the platform URL service: a
    /// malformed input (e.g. a junk feed URL) is a caller-actionable error,
    /// not the [`PlatformError::Unsupported`] "backend lacks this capability"
    /// variant.
    InvalidUrl {
        /// The offending URL string, verbatim.
        input: String,
        /// Human-readable explanation, suitable for `fmt::Display`.
        message: String,
    },

    /// The OpenApp runtime is not bound on the current thread.
    ///
    /// Returned by [`crate::WindowHandle::open`] when called before
    /// [`crate::run_app`] has installed the multi-window dispatcher.
    /// Callers either need to invoke
    /// `WindowHandle::open` from inside an event handler (where the
    /// dispatcher is bound), or — in tests — install a synthetic
    /// dispatcher via the `__test-support` feature.
    RuntimeNotStarted {
        /// Human-readable explanation, suitable for `fmt::Display`.
        message: String,
    },
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingWindowOwner { owner } => write!(f, "window owner {owner:?} is not live"),
            Self::WindowCreation { backend, message } => {
                write!(f, "window creation failed (backend `{backend}`): {message}")
            }
            Self::ClipboardAccess { message } => {
                write!(f, "clipboard access failed: {message}")
            }
            Self::FileDialog { message } => {
                write!(f, "file dialog failed: {message}")
            }
            Self::MenuCreation { message } => {
                write!(f, "menu creation failed: {message}")
            }
            Self::ContextMenuPolicyConflict {
                requested,
                existing,
            } => {
                write!(
                    f,
                    "context-menu policy `{requested:?}` conflicts with the \
                     already-installed policy `{existing:?}`"
                )
            }
            Self::InvalidChrome { message } => {
                write!(f, "invalid custom window chrome: {message}")
            }
            Self::InvalidIdentity { kind, reason } => {
                write!(f, "invalid {kind}: {reason}")
            }
            Self::Unsupported {
                capability,
                backend,
            } => {
                write!(
                    f,
                    "capability `{capability}` is not supported by backend `{backend}`"
                )
            }
            Self::FileSystem { operation, message } => {
                write!(f, "file-system operation `{operation}` failed: {message}")
            }
            Self::InvalidUrl { input, message } => {
                write!(f, "invalid URL `{input}`: {message}")
            }
            Self::RuntimeNotStarted { message } => {
                write!(f, "runtime not started: {message}")
            }
        }
    }
}

impl std::error::Error for PlatformError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Audit Rank 12a — pins the rendered `Display` string of ALL
    /// `PlatformError` match arms. Each variant is constructed by-field and its
    /// `format!("{e}")` output asserted to contain the human-readable prefix +
    /// every interpolated field. This fences the Display contract so a future
    /// reword/typo or a dropped field interpolation cannot land silently —
    /// including the `{:?}` Debug renderings of the context-menu policies.
    ///
    /// The `FileSystem` variant's Display leg (the `read_dir` `std::fs`
    /// boundary error) is asserted below alongside the others. The
    /// `ContextMenuPolicyConflict` leg (the once-set context-menu policy
    /// setter's rejection) pins BOTH `{:?}`-rendered fields.
    #[test]
    fn display_renders_all_variants() {
        let window = PlatformError::WindowCreation {
            backend: "appkit",
            message: "NSWindow alloc returned nil".to_string(),
        };
        let s = format!("{window}");
        assert!(s.contains("window creation failed"), "{s}");
        assert!(s.contains("appkit"), "{s}");
        assert!(s.contains("NSWindow alloc returned nil"), "{s}");

        let clipboard = PlatformError::ClipboardAccess {
            message: "NSPasteboard setString:forType: returned false".to_string(),
        };
        let s = format!("{clipboard}");
        assert!(s.contains("clipboard access failed"), "{s}");
        assert!(
            s.contains("NSPasteboard setString:forType: returned false"),
            "{s}"
        );

        let file_dialog = PlatformError::FileDialog {
            message: "NSOpenPanel runModal returned cancel".to_string(),
        };
        let s = format!("{file_dialog}");
        assert!(s.contains("file dialog failed"), "{s}");
        assert!(s.contains("NSOpenPanel runModal returned cancel"), "{s}");

        let menu = PlatformError::MenuCreation {
            message: "NSMenu insertItem:atIndex: out of range".to_string(),
        };
        let s = format!("{menu}");
        assert!(s.contains("menu creation failed"), "{s}");
        assert!(s.contains("NSMenu insertItem:atIndex: out of range"), "{s}");

        // CM-1: both fields are rendered with `{:?}` (Debug) — assert the
        // Debug spellings of both variants appear verbatim.
        let context_menu_policy = PlatformError::ContextMenuPolicyConflict {
            requested: ContextMenuPolicy::PlatformNative,
            existing: ContextMenuPolicy::InCanvas,
        };
        let s = format!("{context_menu_policy}");
        assert!(s.contains("context-menu policy"), "{s}");
        assert!(s.contains("conflicts"), "{s}");
        assert!(
            s.contains("PlatformNative"),
            "requested field is rendered via Debug ({{requested:?}}): {s}"
        );
        assert!(
            s.contains("InCanvas"),
            "existing field is rendered via Debug ({{existing:?}}): {s}"
        );

        let chrome = PlatformError::InvalidChrome {
            message: "title_bar_height must be finite and positive, got NaN".to_string(),
        };
        let s = format!("{chrome}");
        assert!(s.contains("window chrome"), "{s}");
        assert!(s.contains("title_bar_height must be finite"), "{s}");

        let identity = PlatformError::InvalidIdentity {
            kind: crate::identity::IdentityKind::AppId,
            reason: "app id must be one portable path component",
        };
        let s = format!("{identity}");
        assert!(s.contains("invalid app id"), "{s}");
        assert!(s.contains("portable path component"), "{s}");

        let unsupported = PlatformError::Unsupported {
            capability: "clipboard",
            backend: "linux",
        };
        let s = format!("{unsupported}");
        assert!(s.contains("capability"), "{s}");
        assert!(s.contains("clipboard"), "{s}");
        assert!(s.contains("not supported"), "{s}");
        assert!(s.contains("linux"), "{s}");

        let filesystem = PlatformError::FileSystem {
            operation: "read_dir",
            message: "No such file or directory (os error 2)".to_string(),
        };
        let s = format!("{filesystem}");
        assert!(s.contains("file-system operation"), "{s}");
        assert!(s.contains("read_dir"), "{s}");
        assert!(s.contains("failed"), "{s}");
        assert!(s.contains("No such file or directory (os error 2)"), "{s}");

        let invalid_url = PlatformError::InvalidUrl {
            input: "http://[not a url".to_string(),
            message: "invalid IPv6 address".to_string(),
        };
        let s = format!("{invalid_url}");
        assert!(s.contains("invalid URL"), "{s}");
        assert!(s.contains("http://[not a url"), "{s}");
        assert!(s.contains("invalid IPv6 address"), "{s}");

        let runtime = PlatformError::RuntimeNotStarted {
            message: "call WindowHandle::open from inside an event handler".to_string(),
        };
        let s = format!("{runtime}");
        assert!(s.contains("runtime not started"), "{s}");
        assert!(
            s.contains("call WindowHandle::open from inside an event handler"),
            "{s}"
        );
    }
}
