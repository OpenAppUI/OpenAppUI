//! File-system service: the [`FileSystemService`] trait, the [`FsEvent`] /
//! [`FsEntry`] / [`FsWatch`] types, the test mock and the no-op service.
//!
//! Every launch host has a native service behind
//! [`crate::PlatformFileSystemService`]:
//!
//! - `read_dir` / `read_file` / `write_file` are `std::fs` on every host
//!   (`write_file` replaces the destination atomically).
//! - `watch` is live on every host with the `fs-watch` feature (on by
//!   default in the umbrella): a `notify` watcher whose events reach the
//!   returned [`FsWatch`]. Without the feature the handle never fires.
//! - `move_to_trash` / `reveal_in_file_manager` use the host's file manager:
//!   `NSFileManager` / `NSWorkspace` on macOS, the shell on Windows, and the
//!   desktop portal or the freedesktop trash and file-manager interfaces on
//!   Linux.
//!
//! [`NoopFileSystemService`] is the fallback for a target without a native
//! backend: `read_dir` is still real `std::fs`, `watch` hands out a handle
//! that never fires, and trash / reveal return
//! `Err(PlatformError::Unsupported { .. })`.
//!
//! # The watch bridge
//!
//! `notify` fires its handler on a background thread, but a `Signal` is
//! main-thread-only. The worker side therefore only maps each
//! `notify::Event` to an [`FsEvent`] and sends it over a channel;
//! [`pump_fs_watches`] drains the channels on the main thread and writes each
//! watch's signal. Dropping the [`FsWatch`] deregisters its channel and stops
//! the OS watch.
//!
//! A watch publishes a discrete-event `Signal<Option<FsEvent>>`: each
//! `Some(FsEvent)` is one change; `None` is the "no change yet" seed.

use std::path::{Path, PathBuf};

use openapp_platform::PlatformError;
use openapp_signals::ReadSignal;
use openapp_signals::Signal;

// ─────────────────────────────────────────────────────────────────────
// FsEvent — the discrete file-system change
// ─────────────────────────────────────────────────────────────────────

/// A discrete file-system change observed by a [`FsWatch`].
///
/// Exhaustive: a variant a later release adds (e.g. a richer rename payload /
/// an attribute-change kind) is a compile error in the app's `match`, never a
/// silent wildcard arm.
///
/// Derives `Clone + Debug + PartialEq + Eq` — `Clone + Debug` are the
/// `Signal<Option<FsEvent>>` bounds; `PartialEq + Eq` let
/// a witness pin the exact event (a `PathBuf`-only enum is `Eq`).
///
/// [`FsEvent::Renamed`] is mapped **best-effort** (some `notify`
/// backends split a rename into `Removed(old)` + `Created(new)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsEvent {
    /// A file or directory was created at this path.
    Created(PathBuf),
    /// A file or directory at this path was modified (content / metadata).
    Modified(PathBuf),
    /// A file or directory at this path was removed.
    Removed(PathBuf),
    /// A file or directory was renamed/moved from `from` to `to`. Mapped
    /// best-effort (some `notify` backends emit a `Removed` + `Created`
    /// pair instead).
    Renamed {
        /// The original path.
        from: PathBuf,
        /// The new path.
        to: PathBuf,
    },
    /// The backend's event queue overflowed, or more than 256 events came at
    /// once, and events were dropped. A subscriber
    /// should re-scan (e.g. re-`read_dir`) rather than trust an incremental view.
    Overflow,
}

// ─────────────────────────────────────────────────────────────────────
// FsEntry — one read_dir element
// ─────────────────────────────────────────────────────────────────────

/// One entry from [`FileSystemService::read_dir`] — the minimal viable
/// directory entry.
///
/// The field set is the minimal viable entry. `#[non_exhaustive]` so a later
/// release may add fields (e.g. a `size` / `modified` / `is_symlink` field)
/// without a SemVer break. Derives
/// `Clone + Debug + PartialEq + Eq` so a witness can pin the exact `name` +
/// `is_dir` set against a real `std::fs` fixture.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct FsEntry {
    /// The entry's file name (the last path component), lossily decoded from the
    /// OS string.
    pub name: String,
    /// The entry's full path (the directory path joined with `name`).
    pub path: PathBuf,
    /// Whether the entry is a directory.
    pub is_dir: bool,
}

// ─────────────────────────────────────────────────────────────────────
// FsWatch — the RAII watch handle
// ─────────────────────────────────────────────────────────────────────

/// RAII watch handle returned by [`FileSystemService::watch`].
///
/// Exposes the reactive file-change stream as a `Signal<Option<FsEvent>>`
/// (discrete events as a latest-value slot). A subscriber installs an `effect()`
/// on [`Self::events_signal`] and observes each `Some(FsEvent)` after the producer
/// `Signal::set`s + `flush`es.
///
/// # Drop stops watching
///
/// On a real (notify-backed) [`FsWatch`] — handed out by `watch_notify` —
/// dropping the handle (a) deregisters its main-thread pump entry so no stale
/// `Signal::set` fires after the watch stops, and (b) drops the owned
/// `notify::RecommendedWatcher`, stopping the OS watch. On the mock / noop paths
/// the handle owns no watcher and registers no pump, so its `Drop` is a no-op.
///
/// The handle is **not `Clone`**: a real watch is owned by exactly one [`FsWatch`]
/// so that the documented drop-stops contract holds (cloning would let a stale
/// copy keep the OS watch and pump entry alive past the user's drop).
#[must_use = "Dropping this owner removes its live registration; retain it for the registration lifetime"]
pub struct FsWatch {
    /// Backing file-change signal. On the `crate::MockFileSystemService` path
    /// this IS the mock's inner signal (so `trigger` → `events()` round-trips); on
    /// the [`NoopFileSystemService`] path it is a fresh `None`-seeded slot; on the
    /// real notify-backed path (`watch_notify`) it is the signal the main-thread
    /// pump `Signal::set`s. A `Signal<T>` is an owning handle (the value lives
    /// in the signal graph) — no `RefCell` indirection.
    events: Signal<Option<FsEvent>>,
    /// The owned `notify::RecommendedWatcher` — dropping it stops the OS watch
    /// (the RAII contract). `None` on the mock / noop / inert paths (which own no
    /// OS watcher). `Option` so [`FsWatch::drop`] can take it explicitly.
    #[cfg(feature = "fs-watch")]
    watcher: Option<notify::RecommendedWatcher>,
    /// The monotonic registry id of this watch's main-thread pump entry, when one
    /// is registered (`watch_notify` / the __test-support injection seam). `None`
    /// on the mock / noop / inert paths (no pump entry). `Drop` deregisters this
    /// id so no stale `Signal::set` fires after the watch stops.
    #[cfg(feature = "fs-watch")]
    pump_id: Option<u64>,
    /// A clone of the PRODUCTION `mpsc::Sender<FsEvent>` the notify worker pushes
    /// through — retained ONLY under the __test-support gate so
    /// [`FsWatch::__inject_for_test`] can drive the worker side through the exact
    /// production channel deterministically (no field on the non-test build). The
    /// real worker closure owns its own clone; this one is a sibling clone.
    #[cfg(all(feature = "fs-watch", any(test, feature = "__test-support")))]
    tx: Option<std::sync::mpsc::Sender<FsEvent>>,
}

impl FsWatch {
    /// The file-change signal a subscriber observes.
    /// Each `Some(event)` is one watched change (discrete event); `None` is the
    /// no-change-yet / consumed latest-value slot.
    ///
    /// Returns a co-owning `.clone()` of the inner [`Signal`]; the subscriber
    /// reads it inside an `effect()` exactly as the runtime subscribes to
    /// [`PowerService::state_signal`](crate::PowerService::state_signal).
    pub fn events_signal(&self) -> ReadSignal<Option<FsEvent>> {
        self.events.read_only()
    }

    /// Test-support writer ([`Self::events_signal`] is read-only): deliver
    /// `event` into the subscriber slot directly — the deterministic mock
    /// route a widget's test seam drives (the worker route is
    /// [`Self::__inject_for_test`]).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_event_for_test(&self, event: Option<FsEvent>) {
        self.events.set(event);
    }

    /// Construct an **inert** [`FsWatch`] backed by `events` — no owned watcher,
    /// no pump entry, a no-op `Drop`. Used by the mock (its inner signal) and the
    /// noop (a fresh `None`-seeded slot) paths.
    fn inert(events: Signal<Option<FsEvent>>) -> Self {
        FsWatch {
            events,
            #[cfg(feature = "fs-watch")]
            watcher: None,
            #[cfg(feature = "fs-watch")]
            pump_id: None,
            #[cfg(all(feature = "fs-watch", any(test, feature = "__test-support")))]
            tx: None,
        }
    }

    /// Test-support seam: send `event` through the SAME production `mpsc::Sender`
    /// the real notify worker uses, then return — the event sits in the channel
    /// undrained until [`pump_fs_watches`] runs (exactly the deferral the real
    /// worker→channel→pump bridge has). This makes the
    /// `seam_p5ps_fs_watch_drop_stops_and_pump_bridge` witness CI-deterministic
    /// (not at the mercy of OS fs-event latency) while exercising the PRODUCTION
    /// `register_pump` → [`pump_fs_watches`] → `Signal::set` → Drop-`deregister_pump`
    /// path — only the worker-thread *trigger* is made deterministic (the real OS
    /// round-trip is separately proven by `seam_p5ps_fs_watch_notify_roundtrip`).
    ///
    /// Returns `true` if the send reached the channel (the pump entry is live),
    /// `false` if the channel is gone (e.g. the watch was already dropped) — the
    /// drop-stops witness relies on a post-drop send being a no-op into a deregistered
    /// entry.
    #[cfg(all(feature = "fs-watch", any(test, feature = "__test-support")))]
    pub fn __inject_for_test(&self, event: FsEvent) -> bool {
        match &self.tx {
            Some(tx) => tx.send(event).is_ok(),
            None => false,
        }
    }

    /// Test-support seam: build a REAL notify-backed [`FsWatch`] over `path`
    /// through the exact PRODUCTION `watch_notify` body (own a
    /// `RecommendedWatcher`, register the main-thread pump entry). The
    /// `seam_p5ps_fs_watch_drop_stops_and_pump_bridge` witness uses this to
    /// exercise the production `register_pump` → [`pump_fs_watches`] →
    /// `Signal::set` → Drop-`deregister_pump` path, then drives the worker side
    /// deterministically via [`FsWatch::__inject_for_test`] (the OS round-trip is
    /// separately proven by `seam_p5ps_fs_watch_notify_roundtrip`). This is the
    /// SAME function every host service's `watch` delegates to.
    ///
    /// # Errors
    ///
    /// Returns `Err(PlatformError::FileSystem { operation: "watch", .. })` on a
    /// notify-backend failure.
    #[cfg(all(feature = "fs-watch", any(test, feature = "__test-support")))]
    pub fn __watch_for_test(path: &Path, recursive: bool) -> Result<FsWatch, PlatformError> {
        watch_notify(path, recursive)
    }
}

// ─────────────────────────────────────────────────────────────────────
// FsWatch Drop — stops watching (RAII contract, p5ps-09)
// ─────────────────────────────────────────────────────────────────────

#[cfg(feature = "fs-watch")]
impl Drop for FsWatch {
    fn drop(&mut self) {
        // (a) Deregister the main-thread pump entry FIRST — so no stale
        // `Signal::set` fires after the watch stops (the stricter RAII this card
        // adds over `hot_reload.rs`, whose registry only ever pushes). On the
        // mock / noop / inert paths `pump_id` is `None`, so this is a no-op.
        if let Some(id) = self.pump_id {
            fs_watch_pump::deregister_pump(id);
        }
        // (b) Drop the owned `notify::RecommendedWatcher` — stops the OS watch.
        // `Option::take` makes the drop explicit; it also happens at struct drop,
        // but ordering it AFTER the deregistration documents the RAII intent.
        self.watcher = None;
    }
}

// ─────────────────────────────────────────────────────────────────────
// The !Send cross-thread bridge (fs-watch feature): worker→mpsc→pump→Signal
// ─────────────────────────────────────────────────────────────────────

/// Main-thread pump registry for live [`FsWatch`]es. One [`PumpEntry`] per live
/// real watch; thread-local because `Signal<Option<FsEvent>>` is `!Send` (every
/// entry must stay on the main thread that registered it — a `Mutex<Vec<..>>`
/// would force `Send` bounds `Signal` cannot satisfy; `hot_reload.rs:487-490`
/// makes exactly this argument). Mirrors `hot_reload.rs:494-508`, with the added
/// [`deregister_pump`] the drop-stops RAII requires.
#[cfg(feature = "fs-watch")]
mod fs_watch_pump {
    use std::cell::RefCell;
    use std::sync::mpsc::Receiver;

    use openapp_signals::Signal;

    use crate::filesystem::FsEvent;

    /// One entry per live real [`FsWatch`](crate::FsWatch): the receiver end of
    /// the worker's `mpsc` channel, the inner file-change signal the pump
    /// `Signal::set`s, and the monotonic id [`FsWatch`](crate::FsWatch)'s `Drop`
    /// deregisters by.
    pub(super) struct PumpEntry {
        /// Monotonic registry id (matched on drop-deregistration).
        pub(super) id: u64,
        /// Receiver drained by [`super::pump_fs_watches`] on the main thread.
        pub(super) rx: Receiver<FsEvent>,
        /// The inner file-change signal `Signal::set` on each drained event.
        pub(super) signal: Signal<Option<FsEvent>>,
    }

    thread_local! {
        /// The live pump entries on this (main) thread.
        pub(super) static PUMP_REGISTRY: RefCell<Vec<PumpEntry>> =
            const { RefCell::new(Vec::new()) };
    }

    /// Register a live watch's pump entry (called from `watch_notify` on the main
    /// thread).
    #[cfg_attr(debug_assertions, inline(never))]
    pub(super) fn register_pump(entry: PumpEntry) {
        PUMP_REGISTRY.with(|reg| reg.borrow_mut().push(entry));
    }

    /// Drop-side deregistration — the stricter RAII this registry adds over
    /// `hot_reload.rs` (whose registry only ever pushes; its watchers are
    /// process-lived). Removes the entry so no stale `Signal::set` fires after the
    /// [`FsWatch`](crate::FsWatch) stops.
    #[cfg_attr(debug_assertions, inline(never))]
    pub(super) fn deregister_pump(id: u64) {
        PUMP_REGISTRY.with(|reg| reg.borrow_mut().retain(|e| e.id != id));
    }
}

/// Monotonic source of [`FsWatch`] pump-registry ids. A plain process-global
/// `AtomicU64` (the ids only need to be distinct so [`fs_watch_pump::deregister_pump`]
/// removes exactly the dropped watch's entry; they are never reused as the value
/// space is 2^64).
#[cfg(feature = "fs-watch")]
fn next_fs_watch_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Map a `notify::Event` (delivered on the worker thread) to zero or more
/// [`FsEvent`]s, BEFORE the channel send. Source of truth:
/// `notify_types::event::{EventKind, ModifyKind, RenameMode}` + `Event { kind,
/// paths, .. }` (notify 8 re-exports these). Runs on the worker thread — it must
/// not touch `Signal`.
///
/// Mapping:
/// - a rescan / lost-events flag (`Event::need_rescan`) → [`FsEvent::Overflow`].
/// - `EventKind::Create(_)` → [`FsEvent::Created`] per path.
/// - `EventKind::Modify(Name(Both))` with two paths → one
///   [`FsEvent::Renamed`]`{ from: paths[0], to: paths[1] }` (notify's documented
///   "from first, to last" ordering).
/// - `EventKind::Modify(Name(From))` → [`FsEvent::Removed`] per path.
/// - `EventKind::Modify(Name(To))` → [`FsEvent::Created`] per path.
/// - any other `EventKind::Modify(_)` → [`FsEvent::Modified`] per path.
/// - `EventKind::Remove(_)` → [`FsEvent::Removed`] per path.
/// - `EventKind::Access(_)` / `Any` / `Other` → no [`FsEvent`].
///
/// # Split-rename coalescing limitation
///
/// [`FsEvent::Renamed`] is **best-effort**. Some backends split a rename into a
/// `Remove(old)` + `Create(new)` pair (or a `Name(From)` + `Name(To)` pair)
/// rather than one `Name(Both)` event carrying both paths. The mapper turns a single
/// both-paths rename → [`FsEvent::Renamed`] and a lone half →
/// [`FsEvent::Removed`] / [`FsEvent::Created`]; it does NOT coalesce a split pair
/// back into a single `Renamed { from, to }`. A subscriber that needs a perfect
/// `from`/`to` pairing must reconcile the halves itself (or re-scan on
/// [`FsEvent::Overflow`]).
#[cfg(feature = "fs-watch")]
fn map_notify_event(event: notify::Event) -> Vec<FsEvent> {
    use notify::event::{EventKind, ModifyKind, RenameMode};

    // A rescan / dropped-events flag supersedes the kind mapping: the backend
    // lost events, so the subscriber should re-scan rather than trust an
    // incremental view (FsEvent::Overflow).
    if event.need_rescan() {
        return vec![FsEvent::Overflow];
    }

    match event.kind {
        EventKind::Create(_) => event.paths.into_iter().map(FsEvent::Created).collect(),
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if event.paths.len() == 2 => {
            // notify documents the both-paths order as (from, to).
            let mut paths = event.paths.into_iter();
            let from = paths.next().expect("len checked == 2");
            let to = paths.next().expect("len checked == 2");
            vec![FsEvent::Renamed { from, to }]
        }
        // Separate nonrecursive watchers cannot pair a move across directories.
        // Preserve each half's membership change so consumers invalidate the
        // source/destination parent listing rather than the moved node itself.
        EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
            event.paths.into_iter().map(FsEvent::Removed).collect()
        }
        EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
            event.paths.into_iter().map(FsEvent::Created).collect()
        }
        EventKind::Modify(_) => event.paths.into_iter().map(FsEvent::Modified).collect(),
        EventKind::Remove(_) => event.paths.into_iter().map(FsEvent::Removed).collect(),
        // Access (open/close/read/exec), the catch-all `Any`, and `Other` carry
        // no file-mutation signal a watcher subscriber acts on → dropped.
        EventKind::Access(_) | EventKind::Any | EventKind::Other => Vec::new(),
    }
}

/// Map a `notify::Error` (from `recommended_watcher` / `Watcher::watch`) to a
/// [`PlatformError`] (explicit `Result<T, PlatformError>`, no per-service
/// error enum). The `notify`-backend failure carries the operation tag `"watch"`
/// + the backend message.
#[cfg(feature = "fs-watch")]
fn notify_err_to_platform(err: notify::Error) -> PlatformError {
    PlatformError::FileSystem {
        operation: "watch",
        message: err.to_string(),
    }
}

/// The real cross-platform `watch` body — own a `notify::RecommendedWatcher`, map
/// `notify::Event → FsEvent` on the worker thread, push through an
/// `mpsc::Sender<FsEvent>`, register a main-thread pump entry that
/// [`pump_fs_watches`] drains into the inner [`Signal<Option<FsEvent>>`], and
/// return an [`FsWatch`] that OWNS the watcher + carries its pump id for
/// drop-deregistration.
///
/// Shared by every host service's `watch` and the __test-support injection
/// seam. **Must be called on the main thread** — it
/// allocates the `!Send` `Signal` and registers the thread-local pump entry there;
/// only the notify worker callback runs off-thread (and it touches no `Signal`).
///
/// # Errors
///
/// Returns `Err(PlatformError::FileSystem { operation: "watch", .. })` if
/// `recommended_watcher` or `Watcher::watch` fails.
///
/// The host services' `watch` (every native backend) and the `__test-support`
/// seam ([`FsWatch::__watch_for_test`]) are its callers.
#[cfg(feature = "fs-watch")]
#[cfg_attr(
    not(any(target_os = "macos", windows, test, feature = "__test-support")),
    allow(dead_code)
)]
pub(crate) fn watch_notify(path: &Path, recursive: bool) -> Result<FsWatch, PlatformError> {
    use notify::{RecommendedWatcher, RecursiveMode, Watcher};
    use std::sync::mpsc;

    // Allocate the main-thread signal + the worker→main channel + a fresh id.
    let signal: Signal<Option<FsEvent>> = Signal::new(None);
    let (tx, rx) = mpsc::channel::<FsEvent>();
    let id = next_fs_watch_id();

    // Under the __test-support gate the returned `FsWatch` retains a sibling clone
    // of `tx` (for `__inject_for_test`), so the closure gets a clone; on the
    // production build the closure takes `tx` by move (no sibling clone kept).
    #[cfg(any(test, feature = "__test-support"))]
    let worker_tx = tx.clone();
    #[cfg(not(any(test, feature = "__test-support")))]
    let worker_tx = tx;

    // The EventHandler closure runs on notify's WORKER THREAD. It maps
    // `notify::Event → FsEvent` (map_notify_event) and SENDs — it does NOT
    // `Signal::set` (Signal is `!Send`; the channel is the Send hop). `worker_tx`
    // is `Send`, the closure is `Send + 'static` as notify requires.
    let mut watcher: RecommendedWatcher =
        notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(event) = res {
                for fs_ev in map_notify_event(event) {
                    // Send never blocks; an `Err` means the main thread dropped
                    // the receiver (the FsWatch is gone) — drop the event.
                    let _ = worker_tx.send(fs_ev);
                }
            }
        })
        .map_err(notify_err_to_platform)?;

    let mode = if recursive {
        RecursiveMode::Recursive
    } else {
        RecursiveMode::NonRecursive
    };
    watcher.watch(path, mode).map_err(notify_err_to_platform)?;

    // Register the main-thread pump entry (still on the main thread).
    fs_watch_pump::register_pump(fs_watch_pump::PumpEntry {
        id,
        rx,
        signal: signal.clone(),
    });

    Ok(FsWatch {
        events: signal,
        watcher: Some(watcher),
        pump_id: Some(id),
        // Retain a sibling clone of the production sender under the __test-support
        // gate so `__inject_for_test` can drive the worker side deterministically
        // through the exact production channel.
        #[cfg(any(test, feature = "__test-support"))]
        tx: Some(tx),
    })
}

/// Without `fs-watch` there is nothing to pump: `0`, so the frame loop can
/// call this unconditionally.
#[cfg(not(feature = "fs-watch"))]
pub fn pump_fs_watches() -> usize {
    0
}

/// Drain every pending [`FsEvent`] from every registered [`FsWatch`] pump on the
/// current (main) thread, `Signal::set`ting each into its inner signal. Mirrors
/// `hot_reload.rs:532-556` `pump_pending_reloads`. Returns the number of
/// `Signal::set`s made (test-assertable).
///
/// A flush delivers only the last value that was set, so the pump flushes
/// between two events of one watch: each reaches the subscribers. More than
/// [`FS_WATCH_BURST`] at once arrive as one [`FsEvent::Overflow`], which costs
/// the app one look at the folder and not one step for every file.
///
/// # When to call
///
/// Between an fs change (the worker has sent into the channel) and an `events()`
/// read — `Signal::set` queues the value for the next
/// [`SignalRuntime::flush`](openapp_signals::SignalRuntime::flush), so the caller
/// also flushes before reading the subscriber state. The widget runtime calls
/// this once per event-loop turn; a test without a running app calls it
/// explicitly.
///
/// # Thread affinity
///
/// Operates only on entries registered on the CURRENT thread (the registry is
/// thread-local + `Signal` is main-pinned). Calling from another thread finds an
/// empty registry.
#[cfg(feature = "fs-watch")]
#[cfg_attr(debug_assertions, inline(never))]
pub fn pump_fs_watches() -> usize {
    // Taken once, so that a subscriber that writes to the folder it watches
    // cannot keep this pump going.
    let mut queues: Vec<(u64, std::vec::IntoIter<FsEvent>)> =
        fs_watch_pump::PUMP_REGISTRY.with(|reg| {
            reg.borrow()
                .iter()
                .map(|entry| {
                    let mut events: Vec<FsEvent> = entry.rx.try_iter().collect();
                    events.dedup();
                    if events.len() > FS_WATCH_BURST {
                        events = vec![FsEvent::Overflow];
                    }
                    (entry.id, events.into_iter())
                })
                .collect()
        });
    let mut total = 0;
    loop {
        // The next event of each watch.
        let next: Vec<(u64, FsEvent)> = queues
            .iter_mut()
            .filter_map(|(id, events)| Some((*id, events.next()?)))
            .collect();
        if next.is_empty() {
            return total;
        }
        if total > 0 {
            // With nothing borrowed: a subscriber may start or drop a watch.
            openapp_signals::SignalRuntime::flush();
        }
        fs_watch_pump::PUMP_REGISTRY.with(|reg| {
            let reg = reg.borrow();
            for (id, event) in next {
                if let Some(entry) = reg.iter().find(|entry| entry.id == id) {
                    entry.signal.set(Some(event));
                    total += 1;
                }
            }
        });
    }
}

/// The most events of one watch that [`pump_fs_watches`] delivers one by one.
#[cfg(feature = "fs-watch")]
const FS_WATCH_BURST: usize = 256;

/// Resolve a trash request without following symlinks. Windows ignores
/// FOF_ALLOWUNDO for relative paths, so its destructive shell call must receive
/// an absolute path. Keep this preparation portable for nondestructive tests.
#[cfg(any(windows, test))]
pub(crate) fn absolute_trash_path(path: &Path) -> Result<PathBuf, PlatformError> {
    std::path::absolute(path).map_err(|error| PlatformError::FileSystem {
        operation: "move_to_trash",
        message: format!("cannot resolve trash path: {error}"),
    })
}

// ─────────────────────────────────────────────────────────────────────
// read_dir_std — the cross-platform std::fs body (shared by every service)
// ─────────────────────────────────────────────────────────────────────

/// The cross-platform `read_dir` body — pure `std::fs`, shared by every host
/// service, [`NoopFileSystemService`], and `crate::MockFileSystemService`.
///
/// Lists the immediate children of `path` as [`FsEntry`] values whose `name` +
/// `is_dir` reflect the real directory (NOT a stub) — this is the band-aid-immune
/// observable the `seam_p5ps_fs_read_dir_and_trash_spy` witness asserts against a
/// real `std::fs` fixture. An `std::io::Error` (the directory does not exist, is
/// not a directory, permission denied, etc.) maps onto the existing
/// `#[non_exhaustive]` [`PlatformError::FileSystem`] variant (no per-service
/// error enum; the `read_dir` operation tag identifies the failing call).
pub(crate) fn read_dir_std(path: &Path) -> Result<Vec<FsEntry>, PlatformError> {
    let read_dir = std::fs::read_dir(path).map_err(|e| PlatformError::FileSystem {
        operation: "read_dir",
        message: e.to_string(),
    })?;

    let mut out = Vec::new();
    for entry in read_dir {
        let entry = entry.map_err(|e| PlatformError::FileSystem {
            operation: "read_dir",
            message: e.to_string(),
        })?;
        let path = entry.path();
        // `file_type()` is a cheap metadata read on most platforms; if it fails
        // (e.g. a dangling symlink whose target vanished mid-iteration), default
        // to `is_dir = false` rather than aborting the whole listing — a single
        // unreadable entry should not blank the directory.
        let is_dir = entry
            .file_type()
            .map(|file_type| file_type.is_dir())
            .unwrap_or(false);
        let name = entry.file_name().to_string_lossy().into_owned();
        out.push(FsEntry { name, path, is_dir });
    }
    Ok(out)
}

/// Read the whole contents of `path` into a `Vec<u8>`. Pure `std::fs` — REAL on every target (there is no platform
/// binding to no-op away, exactly like [`read_dir_std`]).
///
/// An `std::io::Error` (the file does not exist, permission denied, etc.) maps onto
/// the existing `#[non_exhaustive]` [`PlatformError::FileSystem`] variant (no
/// per-service error enum; the `read_file` operation tag identifies the failing
/// call), mirroring `read_dir_std`'s `.map_err(..)` shape exactly.
///
/// A read that meets a concurrent atomic replacement on Windows (the replaced
/// file pending deletion) retries with the replacement's bounded budget; see
/// `atomic_file::read_with_sharing_retry`.
pub(crate) fn read_file_std(path: &Path) -> Result<Vec<u8>, PlatformError> {
    crate::atomic_file::read_with_sharing_retry(path).map_err(|e| PlatformError::FileSystem {
        operation: "read_file",
        message: e.to_string(),
    })
}

/// Write `bytes` to `path` **atomically**.
/// Pure `std::fs` — REAL on every target.
///
/// The replacement uses an exclusively created sibling temporary file. Only
/// that invocation's temporary file is removed on failure; the destination is
/// changed by the final rename alone. This service uses normal creation
/// permissions (0666 filtered by umask on Unix) and does not sync to disk.
pub(crate) fn write_file_std(path: &Path, bytes: &[u8]) -> Result<(), PlatformError> {
    crate::atomic_file::replace(path, bytes, crate::atomic_file::ReplaceOptions::FILE_SYSTEM)
        .map_err(|e| PlatformError::FileSystem {
            operation: "write_file",
            message: e.to_string(),
        })
}

// ─────────────────────────────────────────────────────────────────────
// FileSystemService trait
// ─────────────────────────────────────────────────────────────────────

/// Cross-platform file-system service: `watch` / `read_dir` / `read_file` /
/// `write_file` / `move_to_trash` / `reveal_in_file_manager`.
///
/// `'static`-only and object-safe (`&dyn FileSystemService` is the dispatch
/// shape). No `Send + Sync` on the trait — the reactive
/// [`FsWatch::events_signal`] is main-thread-only.
///
/// The host service is [`crate::PlatformFileSystemService`] (see the module
/// docs for what each host does); `MockFileSystemService` (test support) is
/// the in-test backend and [`NoopFileSystemService`] the fallback for a
/// target without a native backend.
///
/// Sealed: the framework provides the host, mock and no-op services.
pub trait FileSystemService: crate::service_sealed::Sealed + 'static {
    /// Begin watching `path` (recursively iff `recursive`). The returned
    /// [`FsWatch`] is the RAII handle — dropping it stops the watch.
    fn watch(&self, path: &Path, recursive: bool) -> Result<FsWatch, PlatformError>;

    /// List the immediate children of `path`. Pure `std::fs` (cross-platform);
    /// returns [`FsEntry`] values whose `name` + `is_dir` reflect the real
    /// directory.
    ///
    /// # Errors
    ///
    /// Returns `Err(PlatformError::FileSystem { operation: "read_dir", .. })` on
    /// an `std::io::Error` (path missing / not a directory / permission denied).
    fn read_dir(&self, path: &Path) -> Result<Vec<FsEntry>, PlatformError>;

    /// Read the whole contents of `path` into a `Vec<u8>`.
    /// Pure `std::fs` — REAL on every backend (like [`read_dir`](Self::read_dir);
    /// there is no platform binding to no-op away).
    ///
    /// # Errors
    ///
    /// Returns `Err(PlatformError::FileSystem { operation: "read_file", .. })` on
    /// an `std::io::Error` (file missing / permission denied).
    fn read_file(&self, path: &Path) -> Result<Vec<u8>, PlatformError>;

    /// Write `bytes` to `path` **atomically** — write a sibling temp file then
    /// `std::fs::rename` it over the destination, so a reader never observes a
    /// truncated/partial file. Pure `std::fs` — REAL on
    /// every backend (like [`read_dir`](Self::read_dir)).
    ///
    /// # Errors
    ///
    /// Returns `Err(PlatformError::FileSystem { operation: "write_file", .. })` on
    /// an `std::io::Error` (the temp write or the rename fails).
    fn write_file(&self, path: &Path, bytes: &[u8]) -> Result<(), PlatformError>;

    /// Move `path` to the OS trash. Returns an explicit `Result` — a backend
    /// with no trash support returns `Err(PlatformError::Unsupported { .. })`
    /// rather than silently pretending it trashed the file.
    fn move_to_trash(&self, path: &Path) -> Result<(), PlatformError>;

    /// Reveal `path` in the OS file manager. Returns an explicit `Result`; an
    /// unsupported backend returns
    /// `Err(PlatformError::Unsupported { .. })`.
    fn reveal_in_file_manager(&self, path: &Path) -> Result<(), PlatformError>;

    /// The backend-identity discriminant: which backend this service is
    /// (e.g. `ServiceBackendKind::MacosFileSystem`).
    fn backend_kind(&self) -> crate::ServiceBackendKind;
}

// ─────────────────────────────────────────────────────────────────────
// MockFileSystemService (__test-support gated)
// ─────────────────────────────────────────────────────────────────────

/// Test-driven mock for the [`FileSystemService`] trait.
///
/// Backed by an inner `Signal<Option<FsEvent>>` seeded to `None`.
/// [`Self::trigger`] drives ONE file-change event per call (the
/// **one-set-per-flush** contract): each call does `Signal::set(Some(ev))`, so a
/// subscribed effect fires once per discrete change after each
/// `SignalRuntime::flush()`. [`Self::watch`](FileSystemService::watch) hands out an
/// [`FsWatch`] whose [`events`](FsWatch::events_signal) IS this same inner signal, so a
/// subscribed effect on `watch(...).events()` observes what `trigger` writes —
/// **no notify/pump in this path** (the worker-thread bridge has its own
/// witness, NOT this one). `read_dir` runs the real `std::fs` body;
/// `move_to_trash` / `reveal_in_file_manager` / `read_dir` record the call path
/// into a spy `Vec` and (for trash/reveal) return `Ok` — the mock IS the in-test
/// backend, so it never actually trashes/reveals.
///
/// # Test-support visibility gate
///
/// Gated `#[cfg(any(test, feature = "__test-support"))]`, like
/// [`MockPowerService`](crate::MockPowerService) / `MockLocaleSource` /
/// `MockUrlService`. The mock is not part of the public surface.
///
/// # One-set-per-flush (the load-bearing contract)
///
/// The file-change stream is **discrete** — N changes means the signal fires N
/// times. `trigger` therefore does exactly one `Signal::set` per call, and the
/// test flushes between calls so each `Some(ev)` is observed in order.
#[cfg(any(test, feature = "__test-support"))]
pub struct MockFileSystemService {
    /// Backing file-change signal. A `Signal<T>` is an owning handle (the value
    /// lives in the signal graph), so storing it by value is the right shape. `trigger` writes THIS signal and the [`FsWatch`] handed out by
    /// [`watch`](FileSystemService::watch) carries THIS signal, so the mock→signal
    /// seam observes the write inside a subscribed effect.
    events: Signal<Option<FsEvent>>,
    /// Spy capture of every `move_to_trash` / `reveal_in_file_manager` /
    /// `read_dir` call path, in call order — the band-aid-immune recorded-call
    /// observable. A no-op trash/reveal that skips the push leaves the spy short
    /// (the mutation the `seam_p5ps_fs_read_dir_and_trash_spy` witness
    /// catches).
    calls: std::cell::RefCell<Vec<PathBuf>>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockFileSystemService {
    /// Constructs a new mock with the file-change signal seeded to `None` (no
    /// change delivered yet) and an empty call-path spy log.
    ///
    /// The inner `Signal<Option<FsEvent>>` is allocated via `Signal::new`, which
    /// auto-resolves to the currently-active `SignalScope` (or the per-thread
    /// default scope when none is active).
    pub fn new() -> Self {
        Self {
            events: Signal::new(None),
            calls: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// Drives ONE watched file-change event. Calls `Signal::set(Some(ev))` on the
    /// inner signal — **one set per call** so subscribers fire once per discrete
    /// event after each `SignalRuntime::flush()` (the one-set-per-flush contract;
    /// see the type-level rustdoc). Writing the event **verbatim** (no
    /// coalescing), so a subscribed effect observes the EXACT [`FsEvent`] — the
    /// band-aid-immune payload contract the
    /// `seam_p5ps_fs_watch_signal_event_stream` witness pins. There is **no
    /// notify/pump in this path** — it is the mock-only `Signal` route.
    pub fn trigger(&self, event: FsEvent) {
        self.events.set(Some(event));
    }

    /// The captured `move_to_trash` / `reveal_in_file_manager` / `read_dir` call
    /// paths, in call order — test-only inspection of the recorded-call spy.
    pub fn calls(&self) -> Vec<PathBuf> {
        self.calls.borrow().clone()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Default for MockFileSystemService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl crate::service_sealed::Sealed for MockFileSystemService {}
#[cfg(any(test, feature = "__test-support"))]
impl FileSystemService for MockFileSystemService {
    fn watch(&self, _path: &Path, _recursive: bool) -> Result<FsWatch, PlatformError> {
        // Hand out an inert `FsWatch` whose inner signal IS the mock's inner
        // signal, so `trigger` → `watch(...).events()` round-trips (the
        // band-aid-immune mock→Signal seam). The clone co-owns the same cell;
        // the mock owns no notify watcher / pump entry.
        Ok(FsWatch::inert(self.events.clone()))
    }

    fn read_dir(&self, path: &Path) -> Result<Vec<FsEntry>, PlatformError> {
        // SPY push of the call path, then the real `std::fs` contents (NOT a
        // stub) — a hardcoded-return stub fails the witness's `is_dir`/name match
        // against the real fixture.
        self.calls.borrow_mut().push(path.to_path_buf());
        read_dir_std(path)
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>, PlatformError> {
        // REAL `std::fs` via the shared cross-platform body (NOT a stub) — the
        // round-trip witness reads back the real bytes.
        read_file_std(path)
    }

    fn write_file(&self, path: &Path, bytes: &[u8]) -> Result<(), PlatformError> {
        // REAL atomic `std::fs` write (sibling temp + `fs::rename`) via the shared
        // cross-platform body.
        write_file_std(path, bytes)
    }

    fn move_to_trash(&self, path: &Path) -> Result<(), PlatformError> {
        // SPY push, no real trash (the mock IS the in-test backend). A
        // move_to_trash that no-ops without pushing fails the spy assertion.
        self.calls.borrow_mut().push(path.to_path_buf());
        Ok(())
    }

    fn reveal_in_file_manager(&self, path: &Path) -> Result<(), PlatformError> {
        // SPY push, no real reveal.
        self.calls.borrow_mut().push(path.to_path_buf());
        Ok(())
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::Noop
    }
}

// ─────────────────────────────────────────────────────────────────────
// NoopFileSystemService (fallback for a target without a native backend)
// ─────────────────────────────────────────────────────────────────────

/// No-op [`FileSystemService`]: the fallback for a target without a native
/// backend.
///
/// `read_dir` is REAL on every target (it is pure `std::fs` — there is no
/// platform binding to no-op away). `watch` returns an inert [`FsWatch`] (its
/// signal pinned to `None`, no owned watcher) — a watch that never fires is the
/// correct no-op, and handing back a real handle lets a subscriber
/// compile against the cross-platform surface. `move_to_trash` /
/// `reveal_in_file_manager` return `Err(PlatformError::Unsupported { .. })` —
/// **NOT `Ok`**: an app that believes it trashed a file when it did not would
/// fail silently.
///
/// macOS, Windows and Linux each have a native service behind
/// [`crate::PlatformFileSystemService`]; this type backs it only on a target
/// without one.
pub struct NoopFileSystemService;

impl NoopFileSystemService {
    /// Construct a new no-op service.
    pub fn new() -> Self {
        Self
    }
}

impl Default for NoopFileSystemService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for NoopFileSystemService {}
impl FileSystemService for NoopFileSystemService {
    fn watch(&self, _path: &Path, _recursive: bool) -> Result<FsWatch, PlatformError> {
        // An inert `FsWatch` (signal pinned to `None`, no owned watcher) is the
        // correct no-op — a watch that never fires. Handing back a real
        // handle (rather than `Err(Unsupported)`) lets a subscriber compile
        // against the cross-platform surface; the watch simply never produces an
        // event on this backend.
        Ok(FsWatch::inert(Signal::new(None)))
    }

    fn read_dir(&self, path: &Path) -> Result<Vec<FsEntry>, PlatformError> {
        // `read_dir` is real on every target — it is pure `std::fs`, there is no
        // platform binding to no-op away.
        read_dir_std(path)
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>, PlatformError> {
        // REAL on every target — pure `std::fs`, no platform binding to no-op away
        // (like `read_dir`; NOT `Err(Unsupported)`).
        read_file_std(path)
    }

    fn write_file(&self, path: &Path, bytes: &[u8]) -> Result<(), PlatformError> {
        // REAL atomic `std::fs` write on every target (sibling temp + `fs::rename`;
        // like `read_dir`, NOT `Err(Unsupported)`).
        write_file_std(path, bytes)
    }

    fn move_to_trash(&self, _path: &Path) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported {
            capability: "fs_trash",
            backend: "noop",
        })
    }

    fn reveal_in_file_manager(&self, _path: &Path) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported {
            capability: "fs_reveal",
            backend: "noop",
        })
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::Noop
    }
}

// ─────────────────────────────────────────────────────────────────────
// H2 — proptest/fuzz of the notify→FsEvent translation (airtight-hardening)
// ─────────────────────────────────────────────────────────────────────
//
// `map_notify_event` is the crate's ONLY real pure-Rust logic fn (a TOTAL
// `notify::Event -> Vec<FsEvent>` translation). It is PRIVATE + `#[cfg(feature =
// "fs-watch")]`, so per the house idiom (openapp-a11y
// `tests/ax_node_translation_proptest.rs`) the coverage lives as an INLINE
// `#[cfg(all(test, feature = "fs-watch"))]` module that calls it directly. The
// fn is PURE (no Signal / effect / SignalScope), so no on_main serializer is
// needed.
//
// Each test asserts a genuine production observable (the EXACT `Vec<FsEvent>`
// the fn returns), never a hand-rolled proxy (AP#15). The deterministic oracles
// pin every arm of the `match`; the proptest fuzzes 4096 cases over an arbitrary
// kind-selector × arbitrary path-vec × need_rescan bool and asserts the
// invariants that hold for ALL inputs.
#[cfg(all(test, feature = "fs-watch"))]
mod h2_map_notify_event {
    use super::*;
    use notify::event::{
        AccessKind, AccessMode, CreateKind, EventKind, Flag, ModifyKind, RemoveKind, RenameMode,
    };
    use notify::Event;
    use proptest::prelude::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    // ── Deterministic oracle: Create(any) with N paths → N Created in order.
    #[test]
    fn create_yields_one_created_per_path_in_order() {
        let ev = Event::new(EventKind::Create(CreateKind::File))
            .add_path(p("/a"))
            .add_path(p("/b"))
            .add_path(p("/c"));
        assert_eq!(
            map_notify_event(ev),
            vec![
                FsEvent::Created(p("/a")),
                FsEvent::Created(p("/b")),
                FsEvent::Created(p("/c")),
            ]
        );
        // Zero-path Create → empty vec (no spurious event synthesised).
        assert_eq!(
            map_notify_event(Event::new(EventKind::Create(CreateKind::Folder))),
            Vec::<FsEvent>::new()
        );
    }

    // ── Deterministic oracle: Modify(Name(Both)) with EXACTLY 2 paths → one
    //    Renamed{from,to} in (from, to) order (notify's documented ordering).
    #[test]
    fn rename_both_with_two_paths_yields_single_renamed_from_to() {
        let ev = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(p("/old"))
            .add_path(p("/new"));
        assert_eq!(
            map_notify_event(ev),
            vec![FsEvent::Renamed {
                from: p("/old"),
                to: p("/new"),
            }]
        );
    }

    // ── Deterministic oracle: Modify(Name(Both)) with != 2 paths falls through
    //    to the generic Modify arm (NOT a panic — proves the `len() == 2` guard
    //    fences the `from`/`to` `next().expect(..)` unwraps).
    #[test]
    fn rename_both_with_non_two_paths_falls_through_to_modified_no_panic() {
        // 1 path → one Modified (len guard fails → generic Modify arm).
        let one =
            Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both))).add_path(p("/x"));
        assert_eq!(map_notify_event(one), vec![FsEvent::Modified(p("/x"))]);

        // 0 paths → empty (generic Modify arm over an empty path list).
        let zero = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)));
        assert_eq!(map_notify_event(zero), Vec::<FsEvent>::new());

        // 3 paths → three Modified (NOT a Renamed; len guard fails).
        let three = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(p("/a"))
            .add_path(p("/b"))
            .add_path(p("/c"));
        assert_eq!(
            map_notify_event(three),
            vec![
                FsEvent::Modified(p("/a")),
                FsEvent::Modified(p("/b")),
                FsEvent::Modified(p("/c")),
            ]
        );
    }

    // ── Deterministic oracle: content and unspecified rename changes remain Modified.
    #[test]
    fn other_modify_kinds_yield_modified_per_path() {
        // Modify(Data) → Modified per path.
        let data = Event::new(EventKind::Modify(ModifyKind::Data(
            notify::event::DataChange::Content,
        )))
        .add_path(p("/f"))
        .add_path(p("/g"));
        assert_eq!(
            map_notify_event(data),
            vec![FsEvent::Modified(p("/f")), FsEvent::Modified(p("/g"))]
        );

        // An unspecified rename cannot identify which membership changed.
        let name_any = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Any)))
            .add_path(p("/p"))
            .add_path(p("/q"));
        assert_eq!(
            map_notify_event(name_any),
            vec![FsEvent::Modified(p("/p")), FsEvent::Modified(p("/q"))]
        );
    }

    #[test]
    fn split_rename_preserves_source_removal_and_destination_creation() {
        let from = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::From)))
            .add_path(p("/source/directory"));
        let to = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::To)))
            .add_path(p("/destination/directory"));
        assert_eq!(
            map_notify_event(from),
            vec![FsEvent::Removed(p("/source/directory"))]
        );
        assert_eq!(
            map_notify_event(to),
            vec![FsEvent::Created(p("/destination/directory"))]
        );
    }

    // ── Deterministic oracle: Remove(any) → Removed per path.
    #[test]
    fn remove_yields_one_removed_per_path() {
        let ev = Event::new(EventKind::Remove(RemoveKind::File))
            .add_path(p("/d1"))
            .add_path(p("/d2"));
        assert_eq!(
            map_notify_event(ev),
            vec![FsEvent::Removed(p("/d1")), FsEvent::Removed(p("/d2"))]
        );
    }

    // ── Deterministic oracle: Access / Any / Other → EMPTY vec (dropped) even
    //    when they carry paths.
    #[test]
    fn access_any_other_yield_empty_vec() {
        let access =
            Event::new(EventKind::Access(AccessKind::Open(AccessMode::Read))).add_path(p("/r"));
        assert_eq!(map_notify_event(access), Vec::<FsEvent>::new());

        let any = Event::new(EventKind::Any).add_path(p("/r"));
        assert_eq!(map_notify_event(any), Vec::<FsEvent>::new());

        let other = Event::new(EventKind::Other).add_path(p("/r"));
        assert_eq!(map_notify_event(other), Vec::<FsEvent>::new());
    }

    // ── Deterministic oracle: need_rescan() true → EXACTLY [Overflow],
    //    superseding the kind mapping (even a Create with paths is replaced).
    #[test]
    fn rescan_flag_supersedes_kind_with_single_overflow() {
        let ev = Event::new(EventKind::Create(CreateKind::File))
            .add_path(p("/ignored"))
            .add_path(p("/ignored2"))
            .set_flag(Flag::Rescan);
        assert!(ev.need_rescan());
        assert_eq!(map_notify_event(ev), vec![FsEvent::Overflow]);
    }

    // ── A kind-selector: u8 → one of the EventKind constructors, spanning all
    //    five top-level arms (Create / Modify(Name(Both)) / Modify(other) /
    //    Remove / Access|Any|Other).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum KindClass {
        Create,
        RenameBoth,
        ModifyOther,
        Remove,
        Dropped,
    }

    fn kind_for(sel: u8) -> (EventKind, KindClass) {
        match sel % 9 {
            0 => (EventKind::Create(CreateKind::File), KindClass::Create),
            1 => (EventKind::Create(CreateKind::Any), KindClass::Create),
            2 => (
                EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
                KindClass::RenameBoth,
            ),
            3 => (
                EventKind::Modify(ModifyKind::Data(notify::event::DataChange::Any)),
                KindClass::ModifyOther,
            ),
            4 => (
                EventKind::Modify(ModifyKind::Name(RenameMode::From)),
                KindClass::Remove,
            ),
            5 => (EventKind::Remove(RemoveKind::Folder), KindClass::Remove),
            6 => (EventKind::Access(AccessKind::Any), KindClass::Dropped),
            7 => (
                EventKind::Modify(ModifyKind::Name(RenameMode::To)),
                KindClass::Create,
            ),
            _ => (EventKind::Other, KindClass::Dropped),
        }
    }

    proptest! {
        // SEAM-TEST-TAXONOMY: cell=H2 × L8; kind=fuzz; mechanism=map_notify_event
        // translates an arbitrary (EventKind × path-vec × need_rescan) notify::Event
        // into Vec<FsEvent> upholding: panic-freedom (TOTAL fn), rescan⇒[Overflow],
        // Create/Modify/Remove⇒len==paths.len(), Access/Any/Other⇒empty, and the
        // 2-path Name(Both) rename arm ⇒ exactly one Renamed (filesystem.rs:393).
        #![proptest_config(ProptestConfig::with_cases(4096))]
        #[test]
        fn map_notify_event_invariants(
            sel in any::<u8>(),
            raw_paths in prop::collection::vec("[a-z0-9/._-]{0,12}", 0..8),
            need_rescan in any::<bool>(),
        ) {
            let (kind, class) = kind_for(sel);
            let paths: Vec<PathBuf> = raw_paths.iter().map(PathBuf::from).collect();

            let mut ev = Event::new(kind);
            for path in &paths {
                ev = ev.add_path(path.clone());
            }
            if need_rescan {
                ev = ev.set_flag(Flag::Rescan);
            }

            // INVARIANT (1): the fn is TOTAL — it never panics on any input
            // (the call itself completing is the panic-freedom witness; the
            // len-guarded rename unwraps must never trip).
            let out = map_notify_event(ev);

            if need_rescan {
                // INVARIANT (2): a rescan flag supersedes the kind entirely.
                prop_assert_eq!(out, vec![FsEvent::Overflow]);
            } else {
                match class {
                    // INVARIANT (3a): Create → one Created per path, in order.
                    KindClass::Create => {
                        prop_assert_eq!(out.len(), paths.len());
                        for (got, path) in out.iter().zip(paths.iter()) {
                            prop_assert_eq!(got, &FsEvent::Created(path.clone()));
                        }
                    }
                    // INVARIANT (3b/4): Remove → one Removed per path, in order.
                    KindClass::Remove => {
                        prop_assert_eq!(out.len(), paths.len());
                        for (got, path) in out.iter().zip(paths.iter()) {
                            prop_assert_eq!(got, &FsEvent::Removed(path.clone()));
                        }
                    }
                    // INVARIANT (4): the rename-Both arm yields exactly one
                    // Renamed iff there are exactly 2 paths; otherwise it falls
                    // through to one Modified per path (len-guard, no panic).
                    KindClass::RenameBoth => {
                        if paths.len() == 2 {
                            prop_assert_eq!(
                                out,
                                vec![FsEvent::Renamed {
                                    from: paths[0].clone(),
                                    to: paths[1].clone(),
                                }]
                            );
                        } else {
                            prop_assert_eq!(out.len(), paths.len());
                            for (got, path) in out.iter().zip(paths.iter()) {
                                prop_assert_eq!(got, &FsEvent::Modified(path.clone()));
                            }
                        }
                    }
                    // INVARIANT (3c): other Modify kinds → one Modified per path.
                    KindClass::ModifyOther => {
                        prop_assert_eq!(out.len(), paths.len());
                        for (got, path) in out.iter().zip(paths.iter()) {
                            prop_assert_eq!(got, &FsEvent::Modified(path.clone()));
                        }
                    }
                    // INVARIANT (3): Access / Any / Other → empty vec (dropped),
                    // regardless of how many paths the event carried.
                    KindClass::Dropped => {
                        prop_assert_eq!(out, Vec::<FsEvent>::new());
                    }
                }
            }
        }
    }
}
