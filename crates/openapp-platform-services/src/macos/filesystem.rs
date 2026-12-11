//! macOS production [`FileSystemService`] real implementation — the
//! `move_to_trash` / `reveal_in_file_manager` AppKit bindings.
//!
//! # SAFETY
//!
//! This module bridges Rust → Foundation / AppKit via `objc2 0.5` +
//! `objc2-foundation 0.2` + `objc2-app-kit 0.2`. Every `unsafe { ... }` block
//! carries a per-block `// SAFETY:` comment naming the contract that makes it
//! sound (Apple-documented behavior, lifetime rules, thread safety), mirroring
//! the discipline in `crates/openapp-platform-services/src/macos/power.rs` and
//! `src/macos/locale.rs`.
//!
//! # Bridges used
//!
//! - `NSFileManager::defaultManager()` — Apple-documented process-lifetime
//!   singleton accessor; returns a non-null `Retained<NSFileManager>`.
//! - `NSFileManager::trashItemAtURL:resultingItemURL:error:` — moves a file URL
//!   to the user Trash. objc2's `error:_` translation produces a Rust
//!   `Result<(), Retained<NSError>>` (NOT a manual out-pointer dance); the
//!   `Err(nserror)` arm maps onto [`PlatformError::FileSystem`] via
//!   `NSError::localizedDescription` (no per-service error enum). Passing
//!   `None` for the out-resulting-URL discards the post-trash location.
//! - `NSURL::fileURLWithPath:` — Apple-documented file-URL constructor; the
//!   trash call takes a `&NSURL`, so the path string is wrapped through this.
//! - `NSWorkspace::sharedWorkspace()` — Apple-documented process-lifetime
//!   singleton accessor (the same one `power.rs` uses for the sleep observer).
//! - `NSWorkspace::selectFile:inFileViewerRootedAtPath:` — reveals + selects a
//!   file in Finder. Takes `NSString` PATHS (NOT an `NSURL`) and returns `bool`;
//!   a `false` return maps to `Err(PlatformError::FileSystem { .. })`'s
//!   no-silent-failure rule. (The NSURL-based multi-file
//!   `activateFileViewerSelectingURLs:` is not used: one path is revealed per
//!   call.)
//!
//! # No owned objc2 state / no observer
//!
//! Unlike [`MacosPowerService`](crate::macos::power::MacosPowerService) /
//! [`MacosLocaleSource`](crate::macos::locale::MacosLocaleSource) — which OWN a
//! `declare_class!` notification observer and need a `MainThreadMarker` at
//! construction — [`MacosFileSystemService`] registers no observer and owns no
//! objc2 state. Both AppKit calls go through process-lifetime singletons fetched
//! fresh per-call (`NSFileManager::defaultManager()` /
//! `NSWorkspace::sharedWorkspace()`), so `new()` is a pure-Rust constructor that
//! needs no `MainThreadMarker` and has no `Drop` deregistration.
//!
//! # watch / read_dir delegate (NO re-implemented bridge)
//!
//! `watch` / `read_dir` are NOT macOS-specific. This module delegates them to the
//! cross-platform bodies `read_dir_std` + `watch_notify` (the `!Send` notify
//! worker→main-thread-pump→`Signal::set` bridge); it adds ZERO new
//! watch/read_dir logic (the genuinely hard FS pieces live in those shared
//! bodies). On a `--no-default-features` build (no `fs-watch`) the real
//! `watch_notify` body is not compiled in, so `watch` delegates to
//! [`NoopFileSystemService`](crate::NoopFileSystemService)'s inert handle (a
//! watch that never fires is the correct fs-watch-off behavior) — exactly as the
//! cross-platform Noop does.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::path::Path;

use objc2::rc::Retained;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSFileManager, NSString, NSURL};

use openapp_platform::PlatformError;

use crate::filesystem::{FileSystemService, FsEntry, FsWatch};

/// macOS production [`FileSystemService`] — the `move_to_trash` /
/// `reveal_in_file_manager` AppKit bindings; `watch` / `read_dir` delegate to
/// the cross-platform bodies (the notify bridge / `read_dir_std`).
///
/// Reached via the [`crate::PlatformFileSystemService`] alias on macOS so user
/// code never names `#[cfg]` branches. Owns no objc2 state — both AppKit calls
/// go through process-lifetime singletons fetched per-call (see the module-level
/// rustdoc).
pub struct MacosFileSystemService {
    // No owned objc2 state — both calls go through process-lifetime singletons
    // (`NSFileManager::defaultManager()` / `NSWorkspace::sharedWorkspace()`),
    // unlike the power/locale observers which OWN a `declare_class!` observer.
    _private: (),
}

impl MacosFileSystemService {
    /// Construct the macOS file-system service. Pure-Rust constructor — the
    /// AppKit singletons are fetched per-call inside the trait methods
    /// (Apple-documented thread-safe accessors), so `new()` registers no observer
    /// and needs no `MainThreadMarker` (contrast
    /// [`MacosPowerService::new`](crate::macos::power::MacosPowerService::new),
    /// which DOES, because it installs an `NSNotificationCenter` observer).
    pub fn new() -> Self {
        Self { _private: () }
    }
}

impl Default for MacosFileSystemService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for MacosFileSystemService {}
impl FileSystemService for MacosFileSystemService {
    /// Begin watching `path` — delegates to the cross-platform notify bridge
    /// (`crate::filesystem::watch_notify`) under the `fs-watch`
    /// feature. On a `--no-default-features` build the real bridge is not
    /// compiled, so this hands out the same inert handle the cross-platform
    /// [`NoopFileSystemService`](crate::NoopFileSystemService) returns (a watch
    /// that never fires — the correct fs-watch-off behavior). Adds NO new
    /// watch logic (the shared bridge owns it).
    #[cfg(feature = "fs-watch")]
    fn watch(&self, path: &Path, recursive: bool) -> Result<FsWatch, PlatformError> {
        crate::filesystem::watch_notify(path, recursive)
    }

    /// Begin watching `path` — `--no-default-features` fallback. With `fs-watch`
    /// off there is no notify backend, so delegate to the cross-platform
    /// [`NoopFileSystemService`](crate::NoopFileSystemService)'s inert watch
    /// handle (a watch that never fires). Adds NO new watch logic.
    #[cfg(not(feature = "fs-watch"))]
    fn watch(&self, path: &Path, recursive: bool) -> Result<FsWatch, PlatformError> {
        crate::NoopFileSystemService::new().watch(path, recursive)
    }

    /// List the immediate children of `path` — delegates to the cross-platform
    /// `std::fs` body (`crate::filesystem::read_dir_std`). Adds NO
    /// new read_dir logic.
    fn read_dir(&self, path: &Path) -> Result<Vec<FsEntry>, PlatformError> {
        crate::filesystem::read_dir_std(path)
    }

    /// Read the whole contents of `path` — delegates to the cross-platform
    /// `std::fs` body (`crate::filesystem::read_file_std`). REAL on
    /// every target (pure `std::fs`); adds NO macOS-specific logic.
    fn read_file(&self, path: &Path) -> Result<Vec<u8>, PlatformError> {
        crate::filesystem::read_file_std(path)
    }

    /// Write `bytes` to `path` atomically — delegates to the cross-platform
    /// `std::fs` body (`crate::filesystem::write_file_std`, sibling temp +
    /// `fs::rename`). REAL on every target; adds NO macOS-specific
    /// logic.
    fn write_file(&self, path: &Path, bytes: &[u8]) -> Result<(), PlatformError> {
        crate::filesystem::write_file_std(path, bytes)
    }

    /// Move `path` to the macOS Trash via
    /// `NSFileManager::defaultManager().trashItemAtURL:resultingItemURL:error:`.
    ///
    /// # Errors
    ///
    /// Returns `Err(PlatformError::FileSystem { operation: "move_to_trash", .. })`
    /// when `trashItemAtURL:` returns an `NSError` (e.g. the file does not exist,
    /// is not trashable, or permission is denied); the `message` is the NSError's
    /// `localizedDescription` (no foreign error type embedded).
    fn move_to_trash(&self, path: &Path) -> Result<(), PlatformError> {
        let path_str = path.to_string_lossy();
        // `NSString::from_str` produces a valid (autoreleased) NSString; it lives
        // for the duration of the synchronous `fileURLWithPath` call below.
        let ns_path = NSString::from_str(&path_str);
        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::fs_move_to_trash_moves_a_temp_file_and_reports_a_missing_one
        // SAFETY: `NSURL::fileURLWithPath:` is the Apple-documented file-URL
        // constructor; `ns_path` is a live `&NSString` for the call, and the
        // returned `Retained<NSURL>` outlives the synchronous `trashItemAtURL:`
        // call below.
        let url: Retained<NSURL> = unsafe { NSURL::fileURLWithPath(&ns_path) };
        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::fs_move_to_trash_moves_a_temp_file_and_reports_a_missing_one
        // SAFETY: `NSFileManager::defaultManager()` is the Apple-documented
        // process-lifetime singleton accessor; it returns a non-null
        // `Retained<NSFileManager>`.
        let fm: Retained<NSFileManager> = unsafe { NSFileManager::defaultManager() };
        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::fs_move_to_trash_moves_a_temp_file_and_reports_a_missing_one
        // SAFETY: `trashItemAtURL:resultingItemURL:error:` takes a live `&NSURL`
        // (`url` above, retained for the call) and `None` for the
        // out-resulting-URL (legal — we discard the post-trash location). objc2's
        // `error:_` translation yields a `Result<(), Retained<NSError>>`; the
        // file manager call is documented thread-safe.
        unsafe { fm.trashItemAtURL_resultingItemURL_error(&url, None) }.map_err(|nserror| {
            // `NSError::localizedDescription` is a SAFE objc2 binding (`pub fn`,
            // not `pub unsafe fn` — `NSError.rs:155`); it returns a retained
            // `NSString` on the valid `NSError` objc2 handed us.
            let message = nserror.localizedDescription().to_string();
            PlatformError::FileSystem {
                operation: "move_to_trash",
                message,
            }
        })
    }

    /// Reveal `path` in Finder via
    /// `NSWorkspace::sharedWorkspace().selectFile:inFileViewerRootedAtPath:`.
    ///
    /// # Errors
    ///
    /// Returns `Err(PlatformError::FileSystem { operation: "reveal", .. })` when
    /// `selectFile:` returns `false` (the path could not be revealed) — the
    /// no-silent-failure rule (a `false` return is NOT swallowed as `Ok`).
    fn reveal_in_file_manager(&self, path: &Path) -> Result<(), PlatformError> {
        let path_str = path.to_string_lossy();
        // `NSString::from_str` produces live NSStrings for the synchronous call.
        let full = NSString::from_str(&path_str);
        // An empty root string roots the file viewer at the file's own directory
        // (Apple-documented `selectFile:inFileViewerRootedAtPath:` behavior).
        let root = NSString::from_str("");
        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::fs_reveal_of_a_missing_path_reports_the_refusal
        // SAFETY: `NSWorkspace::sharedWorkspace()` is the Apple-documented
        // process-lifetime singleton accessor (the same one `power.rs` uses);
        // returns a non-null `Retained<NSWorkspace>`.
        let workspace: Retained<NSWorkspace> = unsafe { NSWorkspace::sharedWorkspace() };
        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::fs_reveal_of_a_missing_path_reports_the_refusal
        // SAFETY: `selectFile:inFileViewerRootedAtPath:` takes the live
        // `&NSString` paths above (retained for the synchronous call); it returns
        // a `bool` (`true` = revealed). Documented to be called from the main
        // thread in production (the operator runs the manual witness on the
        // AppKit main thread).
        let revealed = unsafe { workspace.selectFile_inFileViewerRootedAtPath(Some(&full), &root) };
        if revealed {
            Ok(())
        } else {
            Err(PlatformError::FileSystem {
                operation: "reveal",
                message: "NSWorkspace selectFile:inFileViewerRootedAtPath: returned false"
                    .to_string(),
            })
        }
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::MacosFileSystem
    }
}
