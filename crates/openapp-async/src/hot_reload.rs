//! The one hot-reload engine: watch files, debounce their saves, decide
//! whether the CONTENT changed, prepare the new value off the main thread, and
//! hand it to the main thread through one reload queue drained by one call,
//! [`pump_pending_reloads`].
//!
//! `openapp-style` (themes, fonts, images, files, style sheets) and
//! `openapp-i18n` (`.ftl` catalogs) are its producers. Each says WHAT to watch
//! ([`watch_file`] / [`watch_trees`]), how to READ a new value on the watcher
//! thread, and how to APPLY it on the main thread ([`register_reload`]); the
//! engine owns everything between.
//!
//! # The content rule
//!
//! A batch reloads when one of its events can have changed a watched file's
//! BYTES: a create, a write, a rename or a remove (and a backend "rescan",
//! which may hide any of them). A READ (`Access`, which inotify reports — our
//! own re-read included) and a METADATA-only change (a touch, a chmod) change
//! no bytes and never reload.
//!
//! # Debounce
//!
//! 100 ms (the 200 ms editor-save → app-update budget): editors write in 2–5
//! raw events per save (write-then-rename, truncate-then-write, swap files);
//! `notify-debouncer-full` coalesces them into one batch per logical edit.
//!
//! # Rebuild requests
//!
//! [`request_rebuild`] (any thread) asks the UI to rebuild every window body;
//! the runtime takes it once per turn ([`take_rebuild_request`]).
//! Producers whose change cannot be applied in place — a style file whose
//! declared fields changed — request one.
//!
//! # Threading
//!
//! The watcher thread only reads and prepares a `Send` value, sends it, and
//! wakes the main thread ([`crate::try_wake_main_thread`]). Values reach their
//! (`!Send`) signals in [`pump_pending_reloads`], on the main thread; the
//! widget runtime calls it once per event-loop turn.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use notify::event::ModifyKind;
use notify::{EventKind, RecursiveMode};

/// The debounce window (module "Debounce").
const DEBOUNCE_WINDOW: Duration = Duration::from_millis(100);

/// A live watch. Dropping it stops the OS watch; its reload channel then
/// disconnects.
pub struct FileWatch {
    _debouncer: notify_debouncer_full::Debouncer<
        notify::RecommendedWatcher,
        notify_debouncer_full::RecommendedCache,
    >,
}

impl core::fmt::Debug for FileWatch {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("FileWatch")
    }
}

/// A watch that could not start (the platform watcher's message).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchError(pub String);

impl core::fmt::Display for WatchError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WatchError {}

/// Whether an event can have changed a file's bytes (module "The content
/// rule").
fn changes_content(kind: &EventKind) -> bool {
    !matches!(
        kind,
        EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(_))
    )
}

/// The directory that holds `file`: one watch on it survives an atomic
/// replacement of the file on every backend.
fn parent_of(file: &Path) -> &Path {
    match file.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    }
}

/// Whether an event path is the watched file: matched by NAME (the watch is
/// non-recursive on the file's directory, so every path is a direct child),
/// which is immune to canonicalization (`/var` vs `/private/var`).
fn same_file_name(path: &Path, file: &Path) -> bool {
    path.file_name() == file.file_name()
}

/// Watch ONE file. On every save that changes its content, `read` runs on the
/// watcher thread; a `Some` reaches the returned receiver (and wakes the main
/// thread), a `None` is dropped (the caller logged why, e.g. a parse error).
///
/// The file's directory is watched non-recursively and events are matched by
/// file name, which also makes the match immune to path canonicalization
/// (`/var` vs `/private/var`).
///
/// # Errors
///
/// [`WatchError`] when the platform watcher cannot start or watch.
pub fn watch_file<T: Send + 'static>(
    file: &Path,
    read: impl Fn() -> Option<T> + Send + 'static,
) -> Result<(FileWatch, Receiver<T>), WatchError> {
    let file = file.to_path_buf();
    watch(
        &[(parent_of(&file).to_path_buf(), RecursiveMode::NonRecursive)],
        move |path| same_file_name(path, &file),
        read,
    )
}

/// Watch directory TREES (recursively). `relevant` narrows the changed paths
/// (say, to `*.ftl` files and the locale directories); on a content change to
/// a relevant path, `read` runs as in [`watch_file`].
///
/// # Errors
///
/// [`WatchError`] when the platform watcher cannot start or watch a root (the
/// message names the root).
pub fn watch_trees<T: Send + 'static>(
    roots: &[PathBuf],
    relevant: impl Fn(&Path) -> bool + Send + 'static,
    read: impl Fn() -> Option<T> + Send + 'static,
) -> Result<(FileWatch, Receiver<T>), WatchError> {
    let roots: Vec<_> = roots
        .iter()
        .map(|root| (root.clone(), RecursiveMode::Recursive))
        .collect();
    watch(&roots, relevant, read)
}

fn watch<T: Send + 'static>(
    paths: &[(PathBuf, RecursiveMode)],
    relevant: impl Fn(&Path) -> bool + Send + 'static,
    read: impl Fn() -> Option<T> + Send + 'static,
) -> Result<(FileWatch, Receiver<T>), WatchError> {
    let (tx, rx) = mpsc::channel();
    let callback = move |result: notify_debouncer_full::DebounceEventResult| match result {
        Ok(events) => {
            let reload = events.iter().any(|e| {
                e.event.need_rescan()
                    || (changes_content(&e.event.kind) && e.event.paths.iter().any(|p| relevant(p)))
            });
            if reload && let Some(value) = read() {
                if let Err(e) = tx.send(value) {
                    // The receiving drain is gone (its watch is ending).
                    log::debug!("openapp hot reload: reload channel closed: {e}");
                } else {
                    let _ = crate::try_wake_main_thread();
                }
            }
        }
        Err(errors) => {
            // Loud, never swallowed; the prior values stay.
            for err in errors {
                let message = err.to_string();
                log::error!("openapp hot reload: watcher error: {message}");
                openapp_trace::event!("hot_reload::watcher_error", "error" => message.as_str());
            }
        }
    };
    let mut debouncer = notify_debouncer_full::new_debouncer(DEBOUNCE_WINDOW, None, callback)
        .map_err(|e| WatchError(e.to_string()))?;
    for (path, mode) in paths {
        debouncer
            .watch(path, *mode)
            .map_err(|e| WatchError(format!("watch({}) failed: {e}", path.display())))?;
    }
    Ok((
        FileWatch {
            _debouncer: debouncer,
        },
        rx,
    ))
}

/// Drain `rx` and return its NEWEST value, and whether its sender is still
/// connected. Reloads queued between two drains coalesce to the newest — the
/// one that matches the disk now.
pub fn drain_newest<T>(rx: &Receiver<T>) -> (Option<T>, bool) {
    let mut newest = None;
    loop {
        match rx.try_recv() {
            Ok(value) => newest = Some(value),
            Err(TryRecvError::Empty) => return (newest, true),
            Err(TryRecvError::Disconnected) => return (newest, false),
        }
    }
}

/// One registered reload: applies whatever its watch queued and reports
/// `(values applied, keep registered)`.
type Reload = Box<dyn FnMut() -> (usize, bool)>;

thread_local! {
    /// The one reload queue: every producer's drain, on the thread that
    /// registered it (its signals are `!Send`).
    static RELOADS: RefCell<Vec<Reload>> = const { RefCell::new(Vec::new()) };
}

/// Register a main-thread drain for a watch: `drain` applies what the watch
/// queued and returns `(values applied, keep registered)`; a drain that
/// returns `false` (its watch ended) is dropped.
pub fn register_reload(drain: impl FnMut() -> (usize, bool) + 'static) {
    // The thread-local is named only in the non-generic fn below (tests/misc_12/conf_tls_outside_hot_patches.rs).
    #[cfg_attr(debug_assertions, inline(never))]
    fn register(drain: Box<dyn FnMut() -> (usize, bool)>) {
        RELOADS.with(|reloads| reloads.borrow_mut().push(drain));
    }
    register(Box::new(drain));
}

/// Apply every pending reload on this thread — themes, assets, files, style
/// sheets and catalogs alike — and return how many values were applied (at
/// most one per watch: queued reloads coalesce). The widget runtime calls it
/// once per event-loop turn; tests and own-loop callers call it directly.
///
/// Main-thread only: it runs the drains registered on the calling thread.
#[cfg_attr(debug_assertions, inline(never))]
pub fn pump_pending_reloads() -> usize {
    // Run the drains outside the borrow, so a drain may register a watch.
    let mut running = RELOADS.with(|reloads| std::mem::take(&mut *reloads.borrow_mut()));
    let mut applied = 0;
    running.retain_mut(|drain| {
        let (n, keep) = drain();
        applied += n;
        keep
    });
    RELOADS.with(|reloads| {
        let mut reloads = reloads.borrow_mut();
        let added = std::mem::take(&mut *reloads);
        *reloads = running;
        reloads.extend(added);
    });
    applied
}

/// Whether a UI rebuild was requested and not yet taken.
static REBUILD_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Ask the UI to rebuild: on the next event-loop turn every window runs its
/// body (the closure given to `WidgetApp::new`) again — state built inside it
/// resets, state outside it survives. Callable from
/// any thread (a code-patch handler, a file watch); it wakes the host.
pub fn request_rebuild() {
    REBUILD_REQUESTED.store(true, Ordering::Release);
    let _ = crate::try_wake_main_thread();
}

/// Take (and clear) a pending rebuild request. The widget runtime calls it
/// once per event-loop turn, right after [`pump_pending_reloads`].
pub fn take_rebuild_request() -> bool {
    REBUILD_REQUESTED.swap(false, Ordering::AcqRel)
}

#[cfg(test)]
mod tests {
    use super::changes_content;
    use notify::event::{
        AccessKind, AccessMode, CreateKind, DataChange, MetadataKind, ModifyKind, RemoveKind,
        RenameMode,
    };
    use notify::EventKind;

    #[test]
    fn only_byte_changes_are_content_changes() {
        // Reads (inotify IN_OPEN / IN_CLOSE_NOWRITE — our own re-read too).
        for access in [
            AccessKind::Open(AccessMode::Read),
            AccessKind::Close(AccessMode::Read),
            AccessKind::Close(AccessMode::Write),
        ] {
            assert!(!changes_content(&EventKind::Access(access)));
        }
        // Metadata only: a touch, a chmod, an owner or xattr change.
        for metadata in [
            MetadataKind::Any,
            MetadataKind::AccessTime,
            MetadataKind::WriteTime,
            MetadataKind::Permissions,
            MetadataKind::Ownership,
            MetadataKind::Extended,
        ] {
            assert!(!changes_content(&EventKind::Modify(ModifyKind::Metadata(
                metadata
            ))));
        }
        // Every save shape: in-place write, truncate-then-write, atomic
        // rename, create, remove, and the unknown kind.
        for kind in [
            EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            EventKind::Modify(ModifyKind::Name(RenameMode::To)),
            EventKind::Modify(ModifyKind::Any),
            EventKind::Create(CreateKind::File),
            EventKind::Remove(RemoveKind::File),
            EventKind::Any,
        ] {
            assert!(changes_content(&kind), "{kind:?} can change bytes");
        }
    }

    #[test]
    fn a_file_watch_watches_its_directory_and_matches_its_name() {
        use std::path::Path;
        assert_eq!(
            super::parent_of(Path::new("/themes/theme.toml")),
            Path::new("/themes")
        );
        assert_eq!(super::parent_of(Path::new("theme.toml")), Path::new("."));
        let file = Path::new("/var/folders/x/theme.toml");
        assert!(super::same_file_name(
            Path::new("/private/var/folders/x/theme.toml"),
            file
        ));
        assert!(!super::same_file_name(
            Path::new("/var/folders/x/theme.toml~"),
            file
        ));
        assert!(!super::same_file_name(
            Path::new("/var/folders/x/other.toml"),
            file
        ));
    }

    #[test]
    fn a_rebuild_request_is_taken_once() {
        assert!(!super::take_rebuild_request());
        super::request_rebuild();
        super::request_rebuild();
        assert!(super::take_rebuild_request(), "a pending request is taken");
        assert!(
            !super::take_rebuild_request(),
            "two requests before a take are one rebuild"
        );
    }

    #[test]
    fn queued_drains_coalesce_and_dropped_drains_leave() {
        let (tx, rx) = std::sync::mpsc::channel();
        for n in 1..=3 {
            tx.send(n).unwrap();
        }
        assert_eq!(super::drain_newest(&rx), (Some(3), true));
        assert_eq!(super::drain_newest(&rx), (None, true));
        drop(tx);
        assert_eq!(super::drain_newest(&rx), (None, false));

        let len = || super::RELOADS.with(|reloads| reloads.borrow().len());
        let before = len();
        super::register_reload(|| (1, true));
        super::register_reload(|| (2, false));
        assert_eq!(len(), before + 2);
        assert!(super::pump_pending_reloads() >= 3);
        assert_eq!(len(), before + 1, "a drain that ends is dropped");
    }
}
