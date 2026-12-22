//! File dialogs: open + save panels.
//!
//! Public surface: a single [`FileDialog`] builder that produces either an
//! open or a save dialog depending on which terminal call is used
//! (`open_file()` vs `save_file()`, or their `_async` forms). The dialogs
//! pick one file; there is no multi-file selection or directory picker.
//!
//! Internal layer: a `pub(crate)` `FileDialogBackend` trait routes the
//! terminal calls to whichever backend is installed in the per-thread
//! `BACKEND_OVERRIDE` slot, falling back to the platform default
//! (`MacosFileDialogBackend` on macOS, portal dialogs on Linux, rfd on Windows, and
//! `UnsupportedFileDialogBackend` elsewhere). The override slot is the test seam: integration tests
//! install a `MockFileDialogBackend` for the duration of a closure via
//! `with_mock_backend_captures`, so the test never spawns a real
//! `NSOpenPanel`.
//!
//! No `unsafe` lives in this file — the public API is std-types-only. Every
//! `unsafe { ... }` block in the macOS backend (`crate::macos::dialog`)
//! carries a per-block `// SAFETY:` comment.

#![deny(unsafe_code)]

use std::cell::RefCell;
#[cfg(any(test, feature = "__test-mock-os"))]
use std::collections::VecDeque;
use std::path::PathBuf;

// ─────────────────────────────────────────────────────────────────────────
// Public API
// ─────────────────────────────────────────────────────────────────────────

/// File-type filter.
///
/// `name` is human-readable (`"Text files"`, `"Images"`); `extensions` is
/// the list of ASCII-lowercase extensions WITHOUT the leading dot
/// (`"txt"`, `"md"`, `"rs"`). Filtering is by extension.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct FileFilter {
    /// Human-readable filter label. The Windows and Linux dialogs show it;
    /// the macOS `NSOpenPanel` does not (its extension lists are
    /// flattened).
    pub name: String,
    /// Lowercase extensions WITHOUT the leading dot.
    pub extensions: Vec<String>,
}

impl FileFilter {
    /// A filter labelled `name` over `extensions` (lowercase, without the
    /// leading dot).
    pub fn new(
        name: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            name: name.into(),
            extensions: extensions.into_iter().map(Into::into).collect(),
        }
    }
}

/// File dialog builder.
///
/// One type for both open + save dialogs; the choice is made at the
/// terminal call ([`FileDialog::open_file`] vs [`FileDialog::save_file`]).
/// The dialogs pick one file; there is no multi-file selection or
/// directory picker.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct FileDialog {
    /// Configured file-type filters. Multiple filters compose via repeated
    /// [`FileDialog::add_filter`] calls.
    pub filters: Vec<FileFilter>,
    /// Optional dialog title. On macOS the panel has no titlebar
    /// (`NSSavePanel`/`NSOpenPanel`), so this string is rendered as the
    /// panel's message text above the file browser rather than as window
    /// chrome.
    pub title: Option<String>,
    /// Optional default filename. Save dialogs honor this; open dialogs
    /// ignore it (NSOpenPanel does not surface a name field).
    pub default_name: Option<String>,
    /// Parent window for Linux portal and Windows native dialogs.
    pub parent: Option<crate::WindowHandle>,
}

impl FileDialog {
    /// Set the native parent on Linux and Windows.
    pub fn parent(mut self, parent: &crate::WindowHandle) -> Self {
        self.parent = Some(parent.clone());
        self
    }

    /// Show an open dialog without blocking the Linux event loop.
    /// Other hosts use their synchronous platform backend when polled.
    #[cfg_attr(debug_assertions, inline(never))]
    pub async fn open_file_async(self) -> Option<PathBuf> {
        #[cfg(target_os = "linux")]
        if !BACKEND_OVERRIDE.with(|slot| slot.borrow().is_some()) {
            return crate::linux::dialog::show(self, false).await;
        }
        self.open_file()
    }

    /// Show a save dialog without blocking the Linux event loop.
    /// Other hosts use their synchronous platform backend when polled.
    #[cfg_attr(debug_assertions, inline(never))]
    pub async fn save_file_async(self) -> Option<PathBuf> {
        #[cfg(target_os = "linux")]
        if !BACKEND_OVERRIDE.with(|slot| slot.borrow().is_some()) {
            return crate::linux::dialog::show(self, true).await;
        }
        self.save_file()
    }

    /// Construct an empty file dialog builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an extension-based filter.
    ///
    /// Extensions are taken without the leading dot (`"txt"`, NOT
    /// `".txt"`); they are stored verbatim. Multiple calls compose — each
    /// call appends a new [`FileFilter`].
    pub fn add_filter(self, name: &str, extensions: &[&str]) -> Self {
        let mut next = self;
        next.filters.push(FileFilter {
            name: name.to_owned(),
            extensions: extensions.iter().map(|e| (*e).to_owned()).collect(),
        });
        next
    }

    /// Set the dialog title.
    pub fn title(self, title: &str) -> Self {
        let mut next = self;
        next.title = Some(title.to_owned());
        next
    }

    /// Set the default filename. Save dialogs only — open dialogs ignore.
    pub fn default_name(self, name: &str) -> Self {
        let mut next = self;
        next.default_name = Some(name.to_owned());
        next
    }

    /// Show an Open File panel modally.
    ///
    /// Returns `None` on user cancel, `Some(PathBuf)` on selection.
    /// Single-file selection. User cancel is the documented happy-path
    /// negative outcome and is NOT modeled as `Err`.
    /// On Linux, calls inside the running event loop return `None` and log a
    /// warning; use [`Self::open_file_async`] there to keep the window responsive.
    pub fn open_file(self) -> Option<PathBuf> {
        with_backend(|b| b.open_file(&self))
    }

    /// Show a Save File panel modally.
    ///
    /// Returns `None` on cancel, `Some(PathBuf)` on selection. Same
    /// cancel-as-`None` contract as [`FileDialog::open_file`].
    /// Use [`Self::save_file_async`] inside a running Linux event loop.
    pub fn save_file(self) -> Option<PathBuf> {
        with_backend(|b| b.save_file(&self))
    }
}

/// Preserve each non-empty filter's label and extension group for rfd.
/// Extension strings remain verbatim, matching the public builder contract.
pub fn rfd_filter_specs(dialog: &FileDialog) -> Vec<(String, Vec<String>)> {
    dialog
        .filters
        .iter()
        .filter(|filter| !filter.extensions.is_empty())
        .map(|filter| (filter.name.clone(), filter.extensions.clone()))
        .collect()
}

/// `extension` as the desktop portal needs it. The portal matches `*.jpg`
/// against the exact letters, so a camera's `IMG_0001.JPG` would be missing
/// from the dialog; `[jJ][pP][gG]` matches either case, as the other systems'
/// dialogs do. An extension that already is a pattern stays as it is.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn any_case_extension(extension: &str) -> String {
    if extension.contains(['*', '?', '[']) {
        return extension.to_owned();
    }
    let mut pattern = String::new();
    for letter in extension.chars() {
        let (lower, upper) = (letter.to_ascii_lowercase(), letter.to_ascii_uppercase());
        if lower == upper {
            pattern.push(letter);
        } else {
            pattern.extend(['[', lower, upper, ']']);
        }
    }
    pattern
}

#[cfg(test)]
mod any_case_tests {
    use super::any_case_extension;

    #[test]
    fn an_extension_matches_in_either_case_on_linux() {
        assert_eq!(any_case_extension("jpg"), "[jJ][pP][gG]");
        assert_eq!(any_case_extension("PNG"), "[pP][nN][gG]");
        assert_eq!(any_case_extension("mp3"), "[mM][pP]3");
        assert_eq!(any_case_extension("tar.gz"), "[tT][aA][rR].[gG][zZ]");
        assert_eq!(any_case_extension("*"), "*");
        assert_eq!(any_case_extension("[ch]"), "[ch]");
        assert_eq!(any_case_extension(""), "");
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Internal trait + backend dispatch
// ─────────────────────────────────────────────────────────────────────────

/// Backend trait for file-dialog operations. Crate-private so tests can
/// swap in a mock backend without spawning a real `NSOpenPanel`.
/// Public [`FileDialog::open_file`] / [`FileDialog::save_file`] terminals
/// delegate to whichever backend is active.
///
/// The mock-backed dialog tests target this seam.
pub(crate) trait FileDialogBackend {
    fn open_file(&self, dialog: &FileDialog) -> Option<PathBuf>;
    fn save_file(&self, dialog: &FileDialog) -> Option<PathBuf>;
}

thread_local! {
    /// Per-thread override slot. Tests install a mock-backend here via
    /// [`with_mock_backend_captures`]; production callers leave it `None`
    /// and the platform default is selected by [`platform_backend`].
    static BACKEND_OVERRIDE: RefCell<Option<Box<dyn FileDialogBackend>>> =
        const { RefCell::new(None) };
}

/// Dispatches a closure to the active backend (override if installed,
/// otherwise the platform default).
fn with_backend<R>(f: impl FnOnce(&dyn FileDialogBackend) -> R) -> R {
    // The thread-local is named only in the non-generic fn below (tests/misc_12/conf_tls_outside_hot_patches.rs).
    let mut f = Some(f);
    let mut out = None;
    with_backend_dyn(&mut |backend| {
        out = Some((Option::take(&mut f)
            .expect("with_backend_dyn runs its closure once"))(
            backend
        ))
    });
    out.expect("with_backend_dyn ran its closure")
}

#[cfg_attr(debug_assertions, inline(never))]
fn with_backend_dyn(f: &mut dyn FnMut(&dyn FileDialogBackend)) {
    BACKEND_OVERRIDE.with(|slot| {
        if let Some(backend) = slot.borrow().as_deref() {
            return f(backend);
        }
        let default = platform_backend();
        f(&*default)
    })
}

/// Returns the platform-default backend. Resolved at compile time per
/// `cfg(target_os = ...)` — no runtime cost.
fn platform_backend() -> Box<dyn FileDialogBackend> {
    #[cfg(target_os = "macos")]
    {
        Box::new(crate::macos::dialog::MacosFileDialogBackend::new())
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(crate::linux::dialog::LinuxFileDialogBackend)
    }
    #[cfg(windows)]
    {
        Box::new(crate::windows::dialog::RfdFileDialogBackend)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        Box::new(UnsupportedFileDialogBackend)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Fallback backend for targets without a native dialog
// ─────────────────────────────────────────────────────────────────────────

/// Backend used on platforms without a real file-dialog implementation.
/// Both methods log via `log::warn!` and return `None`. macOS, Windows and
/// Linux have native dialogs.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub(crate) struct UnsupportedFileDialogBackend;

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
impl FileDialogBackend for UnsupportedFileDialogBackend {
    fn open_file(&self, _dialog: &FileDialog) -> Option<PathBuf> {
        log::warn!("FileDialog::open_file: no backend on this platform; returning None");
        None
    }
    fn save_file(&self, _dialog: &FileDialog) -> Option<PathBuf> {
        log::warn!("FileDialog::save_file: no backend on this platform; returning None");
        None
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Mock backend + test seam (gated `cfg(any(test, feature = "__test-mock-os"))`)
//
// Layout:
//   - `MOCK_CAPTURES` is a per-thread sidecar slot that the
//     `MockFileDialogBackend`'s trait methods push into directly. The mock
//     is short-lived (installed for one closure invocation), so we cannot
//     borrow captures off the trait object after the slot drops; instead
//     we route them through the thread-local sidecar.
//   - `with_mock_backend_captures` installs a fresh mock + drains the
//     sidecar at the end. RAII guard restores the slots on panic.
// ─────────────────────────────────────────────────────────────────────────

/// Open-vs-save discriminator captured by `MockFileDialogBackend`.
///
/// Entire type is gated `cfg(any(test, feature = "__test-mock-os"))` so
/// it is NOT part of the production public surface; the `pub` modifier
/// here only takes effect under those configurations, where the type is
/// re-exported through the `__test_only` module for integration tests.
#[cfg(any(test, feature = "__test-mock-os"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    /// `open_file()` was the terminal call.
    Open,
    /// `save_file()` was the terminal call.
    Save,
}

/// Captured invocation — used by the mock to record what the public
/// builder hands to the backend. The dialog tests assert on this.
///
/// Entire type is gated `cfg(any(test, feature = "__test-mock-os"))`; see
/// [`DialogKind`] for the production-surface rationale.
#[cfg(any(test, feature = "__test-mock-os"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedDialogConfig {
    /// `dialog.title` snapshot.
    pub title: Option<String>,
    /// `dialog.default_name` snapshot.
    pub default_name: Option<String>,
    /// `dialog.filters` snapshot.
    pub filters: Vec<FileFilter>,
    /// Open-vs-save terminal call.
    pub kind: DialogKind,
}

#[cfg(any(test, feature = "__test-mock-os"))]
thread_local! {
    /// Sidecar slot. Captures are written here directly by the mock so
    /// `with_mock_backend_captures` can drain them after the closure runs
    /// without needing `Any`-style downcasting on the trait object.
    static MOCK_CAPTURES: RefCell<Vec<CapturedDialogConfig>> =
        const { RefCell::new(Vec::new()) };
}

/// In-process mock file-dialog backend. Pushes every invocation into the
/// per-thread `MOCK_CAPTURES` sidecar; returns `None` from both methods
/// (simulates user cancel — the dominant test scenario). For the rare
/// "user picks a path" test, write a custom backend rather than extending
/// the mock.
#[cfg(any(test, feature = "__test-mock-os"))]
pub(crate) struct MockFileDialogBackend;

#[cfg(any(test, feature = "__test-mock-os"))]
impl FileDialogBackend for MockFileDialogBackend {
    fn open_file(&self, dialog: &FileDialog) -> Option<PathBuf> {
        MOCK_CAPTURES.with(|slot| {
            slot.borrow_mut().push(CapturedDialogConfig {
                title: dialog.title.clone(),
                default_name: dialog.default_name.clone(),
                filters: dialog.filters.clone(),
                kind: DialogKind::Open,
            });
        });
        None
    }
    fn save_file(&self, dialog: &FileDialog) -> Option<PathBuf> {
        MOCK_CAPTURES.with(|slot| {
            slot.borrow_mut().push(CapturedDialogConfig {
                title: dialog.title.clone(),
                default_name: dialog.default_name.clone(),
                filters: dialog.filters.clone(),
                kind: DialogKind::Save,
            });
        });
        None
    }
}

/// Run `f` with a fresh `MockFileDialogBackend` installed in the
/// per-thread override slot; returns every [`CapturedDialogConfig`] in
/// invocation order.
///
/// The override is removed when `f` returns, regardless of panic. The
/// `MOCK_CAPTURES` sidecar is also cleared at scope start, so each
/// invocation starts with an empty capture list.
#[cfg(test)]
pub(crate) fn with_mock_backend_captures<F>(f: F) -> Vec<CapturedDialogConfig>
where
    F: FnOnce(),
{
    with_mock_backend_inner(f)
}

/// Public test-mock entry point. Enabled by the `__test-mock-os` cargo
/// feature; downstream integration tests opt in to swap the backend
/// without spawning a real `NSOpenPanel`. Returns every captured
/// invocation in order.
///
/// The `__test_only` module re-exports this and the supporting types
/// under stable names for the integration test in
/// `tests/dialog_filter.rs`.
#[cfg(all(not(test), feature = "__test-mock-os"))]
pub fn with_mock_backend_captures<F>(f: F) -> Vec<CapturedDialogConfig>
where
    F: FnOnce(),
{
    with_mock_backend_inner(f)
}

#[cfg(any(test, feature = "__test-mock-os"))]
fn with_mock_backend_inner<F>(f: F) -> Vec<CapturedDialogConfig>
where
    F: FnOnce(),
{
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            BACKEND_OVERRIDE.with(|slot| *slot.borrow_mut() = None);
            // Note: we deliberately do NOT clear MOCK_CAPTURES here —
            // the outer scope drains it after the closure returns.
        }
    }
    // Reset captures at scope start so each invocation is isolated.
    MOCK_CAPTURES.with(|slot| slot.borrow_mut().clear());
    BACKEND_OVERRIDE.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(MockFileDialogBackend));
    });
    let _g = Guard;
    f();
    MOCK_CAPTURES.with(|slot| std::mem::take(&mut *slot.borrow_mut()))
}

// ─────────────────────────────────────────────────────────────────────────
// Scripted backend + test seam (gated `cfg(any(test, feature = "__test-mock-os"))`)
//
// The capture-only `MockFileDialogBackend` always returns `None` (cancel),
// which stops every "user picks a path" end-to-end gate (insert.image,
// exports, Save As) dead at the dialog boundary. The scripted responder —
// mirroring `openapp_net::test_support::MockClient`'s FIFO-queue ergonomics —
// hands each `open_file`/`save_file` call the front of a pre-loaded queue:
// `Path(p) => Some(p)`, `Cancel => None`. Configs are STILL recorded through
// the SAME `MOCK_CAPTURES` sidecar, so filter/title assertions compose with
// scripted returns. An EXHAUSTED queue PANICS loudly — a silent implicit
// cancel would reintroduce the exact dialog-boundary blindness this fixes.
// ─────────────────────────────────────────────────────────────────────────

/// A scripted outcome for one `open_file`/`save_file` invocation under
/// [`with_scripted_backend`]. Consumed FIFO — the first pushed is the first
/// returned.
///
/// Entire type is gated `cfg(any(test, feature = "__test-mock-os"))`; see
/// [`DialogKind`] for the production-surface rationale.
#[cfg(any(test, feature = "__test-mock-os"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptedDialogResponse {
    /// The dialog "returns" this path — the terminal call yields `Some(p)`.
    Path(PathBuf),
    /// The dialog is cancelled — the terminal call yields `None`.
    Cancel,
}

#[cfg(any(test, feature = "__test-mock-os"))]
thread_local! {
    /// Per-thread scripted-response queue. Populated by
    /// [`with_scripted_backend`] at scope start and drained front-to-back by
    /// [`ScriptedFileDialogBackend`] — one entry per dialog invocation.
    static SCRIPT_QUEUE: RefCell<VecDeque<ScriptedDialogResponse>> =
        const { RefCell::new(VecDeque::new()) };
}

/// In-process scripted file-dialog backend. Records every invocation into
/// the shared `MOCK_CAPTURES` sidecar (so config assertions still compose),
/// then pops the front of `SCRIPT_QUEUE` for the return value. An empty
/// queue is a test bug: it panics, naming the offending call.
#[cfg(any(test, feature = "__test-mock-os"))]
pub(crate) struct ScriptedFileDialogBackend;

#[cfg(any(test, feature = "__test-mock-os"))]
impl ScriptedFileDialogBackend {
    /// Pop the next scripted response for `method`, or panic loudly if the
    /// queue is exhausted (never a silent implicit cancel).
    fn next_response(method: &str) -> Option<PathBuf> {
        let popped = SCRIPT_QUEUE.with(|q| q.borrow_mut().pop_front());
        match popped {
            Some(ScriptedDialogResponse::Path(p)) => Some(p),
            Some(ScriptedDialogResponse::Cancel) => None,
            // No silent fallthrough: an unscripted invocation is a test bug.
            // Name the call so the fix is obvious.
            None => panic!(
                "ScriptedFileDialogBackend: unexpected {method} call — the scripted response \
                 queue is empty; push more ScriptedDialogResponse entries (Path/Cancel) to \
                 with_scripted_backend to cover it"
            ),
        }
    }
}

#[cfg(any(test, feature = "__test-mock-os"))]
impl FileDialogBackend for ScriptedFileDialogBackend {
    fn open_file(&self, dialog: &FileDialog) -> Option<PathBuf> {
        // Record FIRST, so an exhausted-queue panic below still leaves the
        // config in the sidecar for a post-mortem read.
        MOCK_CAPTURES.with(|slot| {
            slot.borrow_mut().push(CapturedDialogConfig {
                title: dialog.title.clone(),
                default_name: dialog.default_name.clone(),
                filters: dialog.filters.clone(),
                kind: DialogKind::Open,
            });
        });
        Self::next_response("open_file")
    }
    fn save_file(&self, dialog: &FileDialog) -> Option<PathBuf> {
        MOCK_CAPTURES.with(|slot| {
            slot.borrow_mut().push(CapturedDialogConfig {
                title: dialog.title.clone(),
                default_name: dialog.default_name.clone(),
                filters: dialog.filters.clone(),
                kind: DialogKind::Save,
            });
        });
        Self::next_response("save_file")
    }
}

/// Run `f` with a [`ScriptedFileDialogBackend`] installed in the per-thread
/// override slot; each `open_file`/`save_file` invocation pops the front of
/// `script` (`Path(p) => Some(p)`, `Cancel => None`). Returns every
/// [`CapturedDialogConfig`] in invocation order, so config assertions
/// compose with the scripted returns.
///
/// The previously installed backend (if any) is RESTORED and the queue is
/// drained when `f` returns, regardless of panic — a panicking closure
/// cannot leak the scripted backend or a stale queue into a later test body.
/// An exhausted queue panics loudly rather than silently cancelling.
#[cfg(test)]
pub(crate) fn with_scripted_backend<F>(
    script: Vec<ScriptedDialogResponse>,
    f: F,
) -> Vec<CapturedDialogConfig>
where
    F: FnOnce(),
{
    with_scripted_backend_inner(script, f)
}

/// Public scripted-backend entry point. Enabled by the `__test-mock-os` cargo
/// feature; downstream integration tests opt in to drive the app THROUGH the
/// picker (returning canned paths) without spawning a real `NSOpenPanel`.
///
/// The `__test_only` module re-exports this and [`ScriptedDialogResponse`]
/// under stable names for the integration test in
/// `tests/dialog_scripted_responder.rs`.
#[cfg(all(not(test), feature = "__test-mock-os"))]
pub fn with_scripted_backend<F>(
    script: Vec<ScriptedDialogResponse>,
    f: F,
) -> Vec<CapturedDialogConfig>
where
    F: FnOnce(),
{
    with_scripted_backend_inner(script, f)
}

#[cfg(any(test, feature = "__test-mock-os"))]
fn with_scripted_backend_inner<F>(
    script: Vec<ScriptedDialogResponse>,
    f: F,
) -> Vec<CapturedDialogConfig>
where
    F: FnOnce(),
{
    struct Guard {
        /// The backend that was installed before this scope. Restored on
        /// drop (including panic unwind) so scripted scopes compose and
        /// never leak into a later test body.
        prev: Option<Box<dyn FileDialogBackend>>,
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            BACKEND_OVERRIDE.with(|slot| *slot.borrow_mut() = self.prev.take());
            // Drain any unconsumed scripted responses so a partially-run
            // scope cannot poison the next one.
            SCRIPT_QUEUE.with(|q| q.borrow_mut().clear());
            // Note: MOCK_CAPTURES is drained by the caller after `f` returns;
            // on panic the outer scope owns whatever was recorded.
        }
    }
    // Reset captures + load the script at scope start so each invocation is
    // isolated.
    MOCK_CAPTURES.with(|slot| slot.borrow_mut().clear());
    SCRIPT_QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        q.clear();
        q.extend(script);
    });
    let prev = BACKEND_OVERRIDE.with(|slot| {
        slot.borrow_mut()
            .replace(Box::new(ScriptedFileDialogBackend))
    });
    let _g = Guard { prev };
    f();
    MOCK_CAPTURES.with(|slot| std::mem::take(&mut *slot.borrow_mut()))
}

// ─────────────────────────────────────────────────────────────────────────
// `__test_only` re-exports: integration test in `tests/dialog_filter.rs`
// imports the mock-seam types via this module path.
// ─────────────────────────────────────────────────────────────────────────

/// Test-mock seam. Hidden from rustdoc; gated `cfg(any(test, feature =
/// "__test-mock-os"))` so it does not appear in release-feature builds.
#[cfg(any(test, feature = "__test-mock-os"))]
#[doc(hidden)]
pub mod __test_only {
    #[cfg(all(not(test), feature = "__test-mock-os"))]
    pub use super::{with_mock_backend_captures, with_scripted_backend};
    pub use super::{CapturedDialogConfig, DialogKind, ScriptedDialogResponse};
}

// ─────────────────────────────────────────────────────────────────────────
// Tests (use the mock backend; never spawn a real NSOpenPanel)
// ─────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises filter / title /
    /// default-name serialization through the [`FileDialogBackend`] trait
    /// without spawning an actual NSOpenPanel.
    #[test]
    fn open_dialog_filter_serializes_correctly() {
        let captures = with_mock_backend_captures(|| {
            let _ = FileDialog::new()
                .title("Pick a source file")
                .add_filter("Text", &["txt", "md"])
                .add_filter("Source", &["rs"])
                .default_name("file.txt")
                .open_file();
        });

        // 1. The mock recorded exactly one Open invocation.
        assert_eq!(captures.len(), 1, "expected one captured invocation");
        let captured = &captures[0];

        // 2. Title and default name round-trip verbatim.
        assert_eq!(captured.title.as_deref(), Some("Pick a source file"));
        assert_eq!(captured.default_name.as_deref(), Some("file.txt"));

        // 3. Filters round-trip in declaration order; both name and the
        //    extensions list survive the builder pipeline.
        assert_eq!(captured.filters.len(), 2);
        assert_eq!(captured.filters[0].name, "Text");
        assert_eq!(
            captured.filters[0].extensions,
            vec!["txt".to_string(), "md".to_string()]
        );
        assert_eq!(captured.filters[1].name, "Source");
        assert_eq!(captured.filters[1].extensions, vec!["rs".to_string()]);

        // 4. No leading dots — the public API contract requires bare
        //    extensions, and the macOS backend assumes the same.
        for f in &captured.filters {
            for ext in &f.extensions {
                assert!(
                    !ext.starts_with('.'),
                    "extensions must NOT carry a leading dot; got {ext:?}"
                );
            }
        }

        // 5. The kind discriminator records open-vs-save correctly.
        assert_eq!(captured.kind, DialogKind::Open);

        // 6. Re-run as save_file — the mock captures kind=Save.
        let captures2 = with_mock_backend_captures(|| {
            let _ = FileDialog::new().add_filter("Text", &["txt"]).save_file();
        });
        assert_eq!(captures2.len(), 1);
        assert_eq!(captures2[0].kind, DialogKind::Save);

        // Sanity: a second invocation starts with a fresh capture list,
        // confirming the per-thread sidecar slot is reset between
        // `with_mock_backend_captures` invocations. (Folded into the
        // mandated test rather than a separate test fn so the per-card
        // test count grows by exactly one per the AC.)
        let captures3 = with_mock_backend_captures(|| {
            let _ = FileDialog::new().title("isolated").open_file();
        });
        assert_eq!(captures3.len(), 1);
        assert_eq!(captures3[0].title.as_deref(), Some("isolated"));
    }

    /// Unit-level companion to the `dialog_scripted_responder.rs` integration
    /// witness: the scripted backend returns the queued responses in order
    /// (`Path`/`Cancel`) AND records every config through the shared sidecar.
    /// Exercises the `#[cfg(test)]` `with_scripted_backend` variant so it is
    /// not dead in the lib's own test build.
    #[test]
    fn scripted_backend_returns_queue_in_order_and_captures() {
        let a = PathBuf::from("/tmp/a");
        let b = PathBuf::from("/tmp/b");
        let mut returned = Vec::new();
        let captures = with_scripted_backend(
            vec![
                ScriptedDialogResponse::Path(a.clone()),
                ScriptedDialogResponse::Cancel,
                ScriptedDialogResponse::Path(b.clone()),
            ],
            || {
                returned.push(FileDialog::new().title("one").open_file());
                returned.push(FileDialog::new().title("two").save_file());
                returned.push(FileDialog::new().title("three").open_file());
            },
        );
        assert_eq!(returned, vec![Some(a), None, Some(b)]);
        assert_eq!(captures.len(), 3);
        assert_eq!(captures[1].kind, DialogKind::Save);
        assert_eq!(captures[2].title.as_deref(), Some("three"));
    }

    /// An exhausted scripted queue panics loudly rather than silently
    /// cancelling — the guarantee that keeps the dialog boundary honest.
    #[test]
    #[should_panic(expected = "scripted response queue is empty")]
    fn scripted_backend_exhausted_queue_panics() {
        let _ = with_scripted_backend(vec![ScriptedDialogResponse::Cancel], || {
            let _ = FileDialog::new().open_file(); // drains the Cancel
            let _ = FileDialog::new().open_file(); // empty → panic
        });
    }
}
