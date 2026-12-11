//! macOS NSOpenPanel/NSSavePanel backend.
//!
//! # SAFETY
//!
//! Bridges Rust → AppKit via `objc2-app-kit 0.2`. Every `unsafe { ... }`
//! block carries a per-block `// SAFETY:` comment. Bridges:
//!
//! - `NSOpenPanel::openPanel(mtm)` / `NSSavePanel::savePanel(mtm)` —
//!   Apple-documented; return a non-null retained panel scoped to the
//!   calling main thread. The `mtm: MainThreadMarker` argument encodes
//!   the main-thread contract at the type level.
//! - `setMessage:`, `setAllowedFileTypes:`, `setNameFieldStringValue:` —
//!   documented setters on `NSSavePanel` (the `NSOpenPanel` superclass).
//!   All take `Option<&NSString>` / `Option<&NSArray<NSString>>` and
//!   require a live receiver (proved by `&NSSavePanel` / `&NSOpenPanel`).
//!   The caller's `FileDialog::title` is forwarded to `setMessage:` (the
//!   field AppKit renders), NOT `setTitle:` — NSSavePanel has no titlebar,
//!   so the SDK documents `title` as not displayed.
//! - `runModal` — main-thread-only synchronous modal loop. The receiver
//!   `&NSOpenPanel` / `&NSSavePanel` is `MainThreadOnly` per the
//!   objc2-app-kit binding, so the type system proves main-thread access.
//! - `URL()` / `NSURL::path()` — both return `Option<Retained<...>>`;
//!   `None` is treated as "no path" and folded into `Option<PathBuf>`.
//!
//! ## Trust-based contract: main thread
//!
//! `MainThreadMarker::new()` is safe and runtime-checked: returns `Some`
//! iff called on the main thread. We use the safe form via
//! `require_main_thread`: debug builds panic on violation (catches
//! programming errors during development); release builds emit
//! `log::warn!` and return `None` (cancel) so a misuse cannot deadlock
//! the runloop. The single-event-loop contract guarantees
//! callers ARE on the main thread; the check is defense-in-depth.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use objc2::rc::Retained;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSSavePanel};
use objc2_foundation::{MainThreadMarker, NSArray, NSString};
use std::path::PathBuf;

use crate::dialog::{FileDialog, FileDialogBackend};

/// macOS `NSOpenPanel`/`NSSavePanel`-backed file-dialog implementation.
/// Stateless; not part of the public API.
pub(crate) struct MacosFileDialogBackend;

impl MacosFileDialogBackend {
    /// Construct a new backend. Stateless — no caching needed.
    pub(crate) fn new() -> Self {
        Self
    }
}

/// Resolve a [`MainThreadMarker`], catching off-main-thread misuse.
///
/// Returns `None` if the calling thread is not the main thread. Debug
/// builds panic; release builds log + return `None` (cancel). The
/// single-event-loop contract guarantees callers are on the main thread;
/// this is defense-in-depth.
fn require_main_thread() -> Option<MainThreadMarker> {
    if let Some(mtm) = MainThreadMarker::new() {
        return Some(mtm);
    }
    #[cfg(debug_assertions)]
    panic!(
        "openapp-platform::macos::dialog: FileDialog::* must be called \
         on the main thread (ARCH §13.1)"
    );
    #[cfg(not(debug_assertions))]
    {
        log::warn!("FileDialog: invoked off the main thread; returning None");
        None
    }
}

/// Build an `NSArray<NSString>` of every extension across every filter,
/// flattened. NSOpenPanel's deprecated `allowedFileTypes` is a single
/// flat list, so the per-filter labels do not survive here.
fn build_extensions_array(dialog: &FileDialog) -> Option<Retained<NSArray<NSString>>> {
    if dialog.filters.is_empty() {
        return None;
    }
    let exts: Vec<Retained<NSString>> = dialog
        .filters
        .iter()
        .flat_map(|f| f.extensions.iter().map(|e| NSString::from_str(e)))
        .collect();
    if exts.is_empty() {
        return None;
    }
    // `from_id_slice` retains each NSString into the new array. NSString
    // is `IsIdCloneable` (not `IsRetainable`), so this is the correct
    // constructor — `from_slice` requires `IsRetainable`.
    Some(NSArray::from_id_slice(&exts))
}

/// Apply title + allowed-extensions properties common to both panels.
fn configure_common(panel: &NSSavePanel, dialog: &FileDialog) {
    if let Some(title) = &dialog.title {
        let ns_title = NSString::from_str(title);
        // NSSavePanel (and its NSOpenPanel subclass) has no titlebar, so
        // `setTitle:` is documented by the AppKit SDK header as "not
        // displayed". The field AppKit actually renders above the file
        // browser is `message`. Forward the caller's title to `setMessage:`
        // — the SDK-visible field — so `FileDialog::title` is no longer a
        // decorative no-op (ledger #8).
        // TESTED-BY: openapp-platform::macos_dialog_panel_config::panel_config_band
        // SAFETY: `setMessage:` takes `Option<&NSString>`; receiver is a
        // live `&NSSavePanel`; `ns_title`'s borrow spans the call. The
        // setter copies the string internally.
        unsafe { panel.setMessage(Some(&ns_title)) };
    }
    if let Some(array) = build_extensions_array(dialog) {
        // TESTED-BY: openapp-platform::macos_dialog_panel_config::panel_config_band
        // SAFETY: `setAllowedFileTypes:` takes `Option<&NSArray<NSString>>`;
        // the array retains its elements; the setter retains the array,
        // so dropping `array` after this call is safe.
        #[allow(deprecated)] // v0.2 swaps to setAllowedContentTypes: (UTType)
        unsafe {
            panel.setAllowedFileTypes(Some(&array))
        };
    }
}

/// Construct + fully configure (but do NOT run) the `NSOpenPanel` for
/// `dialog`.
///
/// Pure extraction of the configuration band from
/// [`MacosFileDialogBackend::open_file`] (K4 coverage seam): the
/// construct→configure call sequence is unchanged from the pre-split
/// inline body, so observable behavior is identical — `open_file` calls
/// this then proceeds straight to `runModal`. The split exists so the
/// `macos_dialog_panel_config` harness-`false` integration test (via
/// [`test_support::build_open_panel`]) can execute this band for real
/// and read the attributes back without ever entering the blocking
/// modal loop.
fn build_open_panel(dialog: &FileDialog, mtm: MainThreadMarker) -> Retained<NSOpenPanel> {
    // TESTED-BY: openapp-platform::macos_dialog_panel_config::panel_config_band
    // SAFETY: `+[NSOpenPanel openPanel:mtm:]` returns a fresh,
    // retained, non-null `NSOpenPanel` for the calling main thread.
    // `mtm: MainThreadMarker` proves main-thread affinity at the
    // type level. `Retained<NSOpenPanel>` releases on drop.
    let panel: Retained<NSOpenPanel> = unsafe { NSOpenPanel::openPanel(mtm) };
    // NSOpenPanel inherits from NSSavePanel; common setters live on
    // the parent.
    configure_common(panel.as_ref(), dialog);
    panel
}

/// Construct + fully configure (but do NOT run) the `NSSavePanel` for
/// `dialog`.
///
/// Pure extraction of the configuration band from
/// [`MacosFileDialogBackend::save_file`] (K4 coverage seam): the
/// construct→configure→`setNameFieldStringValue:` sequence is unchanged
/// from the pre-split inline body, so observable behavior is identical —
/// `save_file` calls this then proceeds straight to `runModal`. Test
/// seam: [`test_support::build_save_panel`].
fn build_save_panel(dialog: &FileDialog, mtm: MainThreadMarker) -> Retained<NSSavePanel> {
    // TESTED-BY: openapp-platform::macos_dialog_panel_config::panel_config_band
    // SAFETY: `+[NSSavePanel savePanel:mtm:]` — same reasoning as
    // `openPanel` above; non-null retained panel scoped to the main
    // thread, proved by `mtm`.
    let panel: Retained<NSSavePanel> = unsafe { NSSavePanel::savePanel(mtm) };
    configure_common(&panel, dialog);
    if let Some(name) = &dialog.default_name {
        let ns_name = NSString::from_str(name);
        // TESTED-BY: openapp-platform::macos_dialog_panel_config::panel_config_band
        // SAFETY: `setNameFieldStringValue:` takes `&NSString` (non-
        // null). `&*ns_name` derefs `Retained<NSString>` → `&NSString`
        // for the call. The setter copies internally.
        unsafe { panel.setNameFieldStringValue(&ns_name) };
    }
    panel
}

/// Drain the panel's selected URL into a `PathBuf` after a successful
/// `runModal`. Centralises the URL+path SAFETY discipline.
fn drain_selected_path(panel: &NSSavePanel) -> Option<PathBuf> {
    // TESTED-BY: openapp-platform::macos_dialog_panel_config::save_panel_url_drains_to_its_path
    // SAFETY: `URL()` returns `Option<Retained<NSURL>>`. `None` is
    // Apple-documented as unreachable post-`NSModalResponseOK` but
    // handled defensively.
    let url = unsafe { panel.URL() }?;
    // TESTED-BY: openapp-platform::macos_dialog_panel_config::save_panel_url_drains_to_its_path
    // SAFETY: `NSURL::path()` returns `Option<Retained<NSString>>`.
    // `None` means non-file-scheme URL — unreachable for the default
    // panel configuration; handled defensively.
    let ns_path = unsafe { url.path() }?;
    Some(PathBuf::from(ns_path.to_string()))
}

impl FileDialogBackend for MacosFileDialogBackend {
    fn open_file(&self, dialog: &FileDialog) -> Option<PathBuf> {
        let mtm = require_main_thread()?;
        let panel = build_open_panel(dialog, mtm);
        // UNTESTABLE-ON-MACOS: `runModal` presents the modal NSOpenPanel and blocks until a user picks a file or cancels
        // SAFETY: `runModal` is main-thread-only. `&NSOpenPanel` is
        // `MainThreadOnly`, so the type system proves the precondition.
        let response = unsafe { panel.runModal() };
        if response != NSModalResponseOK {
            return None;
        }
        drain_selected_path(panel.as_ref())
    }

    fn save_file(&self, dialog: &FileDialog) -> Option<PathBuf> {
        let mtm = require_main_thread()?;
        let panel = build_save_panel(dialog, mtm);
        // UNTESTABLE-ON-MACOS: `runModal` presents the modal NSSavePanel and blocks until a user names a file or cancels
        // SAFETY: `runModal` — same main-thread contract as in
        // `open_file`. `&NSSavePanel` is `MainThreadOnly`.
        let response = unsafe { panel.runModal() };
        if response != NSModalResponseOK {
            return None;
        }
        drain_selected_path(&panel)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Test support (gated `cfg(any(test, feature = "__test-support"))`)
// ─────────────────────────────────────────────────────────────────────────

/// Test-only exposure of the panel **configuration** band so the
/// harness-`false` integration test `tests/macos_dialog_panel_config.rs`
/// can execute construct→configure for real and read the configured
/// attributes back (`message()`, `allowedFileTypes()`,
/// `nameFieldStringValue()`) — without ever calling the blocking
/// `runModal`. Mirrors `macos/appearance.rs`'s `test_support` precedent.
///
/// Thin `pub` wrappers (not `pub use`) because the underlying fns are
/// module-private and a `pub use` cannot widen their visibility.
/// Foreign types (`Retained`, `NSOpenPanel`, `NSSavePanel`, `NSArray`,
/// `NSString`, `MainThreadMarker`) in these `pub` signatures are allowed
/// under the test-support exemption (the items exist only for tests).
#[cfg(any(test, feature = "__test-support"))]
#[allow(dead_code)] // consumers live in downstream integration tests
pub mod test_support {
    use objc2::rc::Retained;
    use objc2_app_kit::{NSOpenPanel, NSSavePanel};
    use objc2_foundation::{MainThreadMarker, NSArray, NSString};

    use crate::dialog::FileDialog;

    /// See `super::build_open_panel`: construct + configure the
    /// `NSOpenPanel` for `dialog`, stopping before `runModal`.
    pub fn build_open_panel(dialog: &FileDialog, mtm: MainThreadMarker) -> Retained<NSOpenPanel> {
        super::build_open_panel(dialog, mtm)
    }

    /// See `super::build_save_panel`: construct + configure the
    /// `NSSavePanel` for `dialog`, stopping before `runModal`.
    pub fn build_save_panel(dialog: &FileDialog, mtm: MainThreadMarker) -> Retained<NSSavePanel> {
        super::build_save_panel(dialog, mtm)
    }

    /// See `super::require_main_thread`: `Some` on the main thread;
    /// debug builds panic off it, release builds log + return `None`.
    pub fn require_main_thread() -> Option<MainThreadMarker> {
        super::require_main_thread()
    }

    /// See `super::build_extensions_array`: flattened
    /// `NSArray<NSString>` of every filter extension, `None` when there
    /// is nothing to restrict to.
    pub fn build_extensions_array(dialog: &FileDialog) -> Option<Retained<NSArray<NSString>>> {
        super::build_extensions_array(dialog)
    }

    /// See `super::drain_selected_path`: the path a panel's `URL()` names —
    /// what `open_file` / `save_file` return after `runModal` answers OK.
    pub fn drain_selected_path(panel: &NSSavePanel) -> Option<std::path::PathBuf> {
        super::drain_selected_path(panel)
    }
}
