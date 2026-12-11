//! [`InlineFilePicker`] — a file browser embedded in the app's own layout.
//!
//! A tree of rows over a [`BasicTreeModel`] adapter ([`FsPickerModel`]) that
//! lists directories **lazily** through the injected
//! [`openapp_platform_services::FileSystemService::read_dir`] (not raw
//! `std::fs`; swap the backend with [`InlineFilePicker::with_file_system`]).
//! Clicking a row selects its path; the picker owns that selection and
//! exposes it read-only through [`InlineFilePicker::selection_signal`]. Think
//! an editor's file tree rather than the OS file dialog.
//!
//! [`InlineFilePicker::show_hidden`] and [`InlineFilePicker::filter`] gate
//! which entries are listed, and [`InlineFilePicker::live_watch`] refreshes
//! the listing as the file system changes.
//!
//! The picker composes a `Tree<FsPickerModel>` that reads its own expanded
//! and selected signals, and turns the selected node into a `PathBuf`
//! synchronously inside its own `Widget::handle`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use openapp_geo::WidgetId;

use openapp_platform_services::{FileSystemService, FsEvent, FsWatch, PlatformFileSystemService};
use openapp_signals::{guarded_effect, EffectHandle, ReadSignal, Signal};
use openapp_widget::{
    AccessibilityNode, EventCtx, EventResult, PaintCtx, Renderable, UiEvent, Widget, WidgetArena,
};

use crate::tree::Tree;
use openapp_model::{TreeChange, TreeModel, TreeNotifier};

/// Opaque per-tree node identifier. Wraps a `u64` assigned at node-creation
/// time (NOT a hash of the path — the assigned-id pattern avoids the slow
/// path-canonicalization step + sidesteps cross-platform path-string equality
/// edge cases). The example's `FsNodeId` idiom, verbatim.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FsNodeId(pub u64);

/// The root directory always gets this id (`0` is reserved for "unset").
const ROOT_ID: FsNodeId = FsNodeId(1);

/// Whether the picker's current selection still exists on the live disk —
/// the payload of the picker-owned [`InlineFilePicker::selection_status_signal`]
/// (NSOpenPanel parity: a panel greys out / clears a selection whose file was
/// deleted underneath it).
///
/// Driven off the `.live_watch()` machinery: the picker's subscribed watch
/// `effect()` re-checks the selected path against the shipped
/// [`FileSystemService`] on each [`FsEvent`] and publishes the result here. It
/// is a **reactive Signal**, not a callback. The selected path
/// ([`InlineFilePicker::selection_signal`]) is never rewritten by this
/// feature — a `Vanished`
/// selection retains its last-committed path, and the consumer (reading both
/// signals) decides what to do.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum SelectionStatus {
    /// The currently-selected entry still exists on disk (or nothing is
    /// selected yet — the default). Republished when a fresh row is selected.
    #[default]
    Valid,
    /// The currently-selected entry has vanished from disk (a watched
    /// deletion/rename removed it while it stayed selected). The selected path
    /// is retained unchanged.
    Vanished,
}

/// Per-node row-data for the picker tree.
///
/// The model's `item(id)` hands out an OWNED clone (a
/// borrowed `node(id) -> &FsPickerNode` contract would force a `Box::leak` per node);
/// the `Tree` row shows its label (`Display`), and the disclosure comes from
/// `TreeModel::is_expandable` (`show_disclosure`).
#[derive(Clone, Debug)]
pub(crate) struct FsPickerNode {
    /// Absolute path on disk.
    path: PathBuf,
    /// Display label — the entry's file-name component, or the full path for
    /// the root.
    label: String,
    /// True if `path` is a directory (the lazy `read_dir` listing path gates on
    /// this).
    is_dir: bool,
    /// Whether this row paints a disclosure triangle. `true` for child
    /// directory rows; `false` for the always-expanded ROOT base row (the root
    /// is the directory you are browsing, shown without a collapse affordance)
    /// and for files. Decoupled from [`Self::is_dir`] so the root still LISTS
    /// (`children()` gates on `is_dir`) while painting no triangle (the triangle
    /// gates on the model's `is_expandable`).
    show_disclosure: bool,
    /// The directory this entry was listed under (`None` for the root): the
    /// O(1) `TreeModel::parent` the Tree's membership rests on.
    parent: Option<FsNodeId>,
}

impl std::fmt::Display for FsPickerNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// The optional consumer-supplied entry filter (`Fn(&Path) -> bool`).
type FilterPred = Rc<dyn Fn(&Path) -> bool + 'static>;

/// The construction inputs the picker retains so consuming builders
/// (`with_file_system`/`show_hidden`/`filter`/`live_watch`) can rebuild the
/// inner model+Tree while preserving the user-facing surface (the
/// `selected` Signal). Bundled into ONE struct so
/// the single internal constructor stays a tidy one-argument call.
struct PickerInputs {
    /// The root directory the picker lists from.
    root: PathBuf,
    /// The injected listing backend (default Platform, or a Mock/concrete one).
    fs: Rc<dyn FileSystemService>,
    /// `show_hidden` flag.
    show_hidden: bool,
    /// Optional consumer entry filter.
    filter: Option<FilterPred>,
    /// The bound selection signal to preserve across a rebuild (`None` ⇒ mint a
    /// fresh empty-`PathBuf` signal — the `new` path).
    selected: Option<Signal<PathBuf>>,
    /// nw9 — the picker-owned selection-status signal to preserve across a
    /// rebuild (`None` ⇒ mint a fresh `Valid` signal — the `new` path), so a
    /// consuming builder chain (`with_file_system`/`live_watch`/…) keeps the
    /// SAME status surface a consumer may already observe.
    selection_status: Option<Signal<SelectionStatus>>,
    /// `live_watch` flag — when `true` the model arms an
    /// [`FileSystemService::watch`] per listed directory + an `effect()` that
    /// evicts the directory's children cache and marks paint-dirty on each
    /// [`FsEvent`]. Default `false` (the lazy-cache picker).
    live_watch: bool,
}

/// [`openapp_model::TreeModel`] listing the local filesystem through the
/// shipped [`FileSystemService`]. Read-only: not a `MovableTreeModel`, so the
/// picker's tree has no row drag.
///
/// # Lazy listing through the shipped service (the cross-layer hinge)
///
/// [`Self::children`] is called by [`Tree`] ONLY for nodes in the widget's
/// `expanded_ids`. On the first call for a directory id it drives
/// `self.fs.read_dir(dir_path)` — the **injected** [`FileSystemService`], NOT
/// raw `std::fs` — records the queried path into the `read_dir` spy, maps each
/// [`openapp_platform_services::FsEntry`] to a fresh child node (applying
/// `show_hidden` + `filter`), and caches the child-id `Vec`. Subsequent calls
/// return the cached `Vec`.
pub(crate) struct FsPickerModel {
    /// The one publisher behind both channels (`reactivity()` / `subscribe`);
    /// `Rc` so the `live_watch` effect publishes a refresh through it.
    notifier: Rc<TreeNotifier>,
    /// The injected listing backend (default [`PlatformFileSystemService`], or
    /// a test/consumer-supplied [`FileSystemService`] via `with_file_system`).
    fs: Rc<dyn FileSystemService>,
    /// Monotonic assigned-id counter (root is `1`; `0` reserved for "unset").
    next_id: RefCell<u64>,
    /// Per-id node data (path + label + is_dir). Shared via `Rc` so the
    /// [`InlineFilePicker`] can resolve a clicked `NodeId → PathBuf` for the
    /// selection bridge without reaching into the `Tree`'s owned model.
    nodes: Rc<RefCell<HashMap<FsNodeId, FsPickerNode>>>,
    /// Lazy children cache — populated on first `children(id)` per directory.
    /// Shared via `Rc` so the `live_watch` subscribed `effect()` can
    /// **evict** a directory's entry on an [`FsEvent`] (the load-bearing
    /// refresh step) and so the picker can read it back through
    /// `children_cache_contains_for_test`.
    children_cache: Rc<RefCell<HashMap<FsNodeId, Vec<FsNodeId>>>>,
    /// Spy of every path passed to `fs.read_dir`, in call order. The
    /// band-aid-immune proof the picker drove the SHIPPED service (not raw
    /// `std::fs`). Shared via `Rc` so the picker re-reads it through
    /// `file_system_calls_for_test`.
    read_dir_spy: Rc<RefCell<Vec<PathBuf>>>,
    /// When `false` (default), entries whose name starts with `.` are skipped.
    show_hidden: bool,
    /// Optional consumer filter — keep only entries for which it returns true.
    filter: Option<FilterPred>,
    /// When `true`, the model arms an [`FsWatch`] per listed directory
    /// and subscribes an `effect()` that evicts that directory's
    /// `children_cache` entry + publishes model changes on each [`FsEvent`]. Default
    /// `false` (the plain lazy-cache picker).
    live_watch: bool,
    /// The armed OS watches, one per watched directory path. Retaining
    /// the [`FsWatch`] keeps the watch live (dropping it stops the OS watch via
    /// the RAII `Drop for FsWatch`); the `HashMap` key dedupes so a directory is
    /// watched at most once.
    watches: RefCell<HashMap<PathBuf, Rc<FsWatch>>>,
    /// A clone of each armed watch's `events()` Signal, keyed by
    /// watched directory path. Shared via `Rc` so the [`InlineFilePicker`]'s
    /// `trigger_watch_event_for_test` can drive an [`FsEvent`] into the SAME
    /// signal the subscribed `effect()` reads (the deterministic mock route —
    /// `mock.trigger` writes the mock's inner signal, which IS this signal). The
    /// `Signal` is `Copy`; storing it here is the band-aid-immune test seam, NOT
    /// a second event channel.
    watch_signals: Rc<RefCell<HashMap<PathBuf, std::rc::Weak<FsWatch>>>>,
    /// The subscribed `effect()` handles, retained so the effects stay
    /// alive (an [`EffectHandle`] disposes its effect on drop). One per armed
    /// watch.
    effects: RefCell<Vec<EffectHandle>>,
    /// nw9 — a COPY of the picker-owned `selected` Signal, so the
    /// `live_watch` effect can READ (never write) the currently-selected path
    /// when re-checking selection existence. Reading it via `peek` keeps the
    /// effect subscribed only to the watch's events Signal (no feedback loop).
    selected: Signal<PathBuf>,
    /// nw9 — the picker-owned selection-status Signal the `live_watch` effect
    /// WRITES on each [`FsEvent`] (`Valid`/`Vanished` per the live-disk check).
    /// Distinct from the picker-owned `selected` — this is the feature's own
    /// notification surface.
    selection_status: Signal<SelectionStatus>,
}

impl FsPickerModel {
    /// Construct a model rooted at `root`, listing through `fs`. The root is
    /// assigned id `1`; `next_id` starts at `2`.
    #[allow(clippy::too_many_arguments)]
    fn new(
        root: PathBuf,
        fs: Rc<dyn FileSystemService>,
        show_hidden: bool,
        filter: Option<FilterPred>,
        live_watch: bool,
        selected: Signal<PathBuf>,
        selection_status: Signal<SelectionStatus>,
    ) -> Self {
        let label = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.to_string_lossy().into_owned());
        // The root is the always-expanded BASE of the picker (the directory you
        // are browsing). It LISTS its children (`is_dir: true` → `children()`
        // drives `read_dir`) but paints NO disclosure triangle
        // (`show_disclosure: false`) — it is the root, not a collapsible subtree.
        // Child directory rows DO paint a triangle (`show_disclosure: true`).
        let mut nodes = HashMap::new();
        nodes.insert(
            ROOT_ID,
            FsPickerNode {
                path: root,
                label,
                is_dir: true,
                show_disclosure: false,
                parent: None,
            },
        );
        Self {
            notifier: Rc::new(TreeNotifier::new()),
            fs,
            next_id: RefCell::new(2),
            nodes: Rc::new(RefCell::new(nodes)),
            children_cache: Rc::new(RefCell::new(HashMap::new())),
            read_dir_spy: Rc::new(RefCell::new(Vec::new())),
            show_hidden,
            filter,
            live_watch,
            watches: RefCell::new(HashMap::new()),
            watch_signals: Rc::new(RefCell::new(HashMap::new())),
            effects: RefCell::new(Vec::new()),
            selected,
            selection_status,
        }
    }

    /// Cheap `Rc` clone of the per-id node map — the [`InlineFilePicker`]
    /// captures this so the selection bridge resolves `NodeId → PathBuf`.
    fn nodes_share(&self) -> Rc<RefCell<HashMap<FsNodeId, FsPickerNode>>> {
        Rc::clone(&self.nodes)
    }

    /// Cheap `Rc` clone of the `read_dir` spy log.
    #[cfg(any(test, feature = "__test-support"))]
    fn read_dir_spy_share(&self) -> Rc<RefCell<Vec<PathBuf>>> {
        Rc::clone(&self.read_dir_spy)
    }

    /// Cheap `Rc` clone of the lazy children cache — the [`InlineFilePicker`]
    /// captures this so `children_cache_contains_for_test` reads the model's
    /// real cache contents (the anti-cheat observable).
    #[cfg(any(test, feature = "__test-support"))]
    fn children_cache_share(&self) -> Rc<RefCell<HashMap<FsNodeId, Vec<FsNodeId>>>> {
        Rc::clone(&self.children_cache)
    }

    /// Cheap `Rc` clone of the per-dir armed-watch events-Signal map — the
    /// [`InlineFilePicker`] captures this so `trigger_watch_event_for_test`
    /// drives an [`FsEvent`] into the SAME signal the subscribed `effect()`
    /// reads.
    #[cfg(any(test, feature = "__test-support"))]
    fn watch_signals_share(&self) -> Rc<RefCell<HashMap<PathBuf, std::rc::Weak<FsWatch>>>> {
        Rc::clone(&self.watch_signals)
    }

    /// Arm a `live_watch` watch + subscribed `effect()` on the
    /// directory `dir_id` (path `dir_path`), if not already watched.
    ///
    /// Called from [`Self::children`] right after a directory is freshly listed
    /// (the lazy-populate site). The subscribed effect reads the watch's
    /// `events()` Signal (subscribing it) and, on each `Some(FsEvent)`, resolves
    /// the affected watched directory from the event's path, **evicts** that
    /// directory's `children_cache` entry (so the next `children()` re-`read_dir`s
    /// the live disk), then publishes through the model signal channels.
    /// [`FsEvent::Overflow`] evicts ALL
    /// watched directories (re-scan, per the `FsEvent::Overflow` contract).
    ///
    /// Self-managing — the refresh runs in this subscribed `effect()`, **never**
    /// a `dynamic()`/`show` reactive-swap node (the REACTIVE-SWAP P0 fence).
    fn arm_watch(&self, dir_id: FsNodeId, dir_path: &Path) {
        if !self.live_watch {
            return;
        }
        // Watch each directory at most once.
        if self.watches.borrow().contains_key(dir_path) {
            return;
        }
        // Arm the OS watch (non-recursive — the picker watches each expanded
        // directory individually). A backend failure leaves the directory
        // unwatched (the lazy-cache fallback) rather than panicking.
        let Ok(watch) = self.fs.watch(dir_path, false) else {
            return;
        };
        let events = watch.events_signal();
        // Retain the handle so the OS watch stays armed (drop stops it).
        let watch = Rc::new(watch);
        // Record a WEAK handle keyed by dir path (it never extends the watch's
        // life), so the test seam `trigger_watch_event_for_test` drives an
        // FsEvent into the SAME slot this effect subscribes (the deterministic
        // mock route).
        self.watch_signals
            .borrow_mut()
            .insert(dir_path.to_path_buf(), Rc::downgrade(&watch));
        self.watches
            .borrow_mut()
            .insert(dir_path.to_path_buf(), watch);

        // Shared handles the effect needs after the model is moved into the Tree.
        let cache = Rc::clone(&self.children_cache);
        let nodes = Rc::clone(&self.nodes);
        let notifier = Rc::clone(&self.notifier);
        // nw9 — the surface the status re-check reads/writes. `selected` +
        // `selection_status` are OWNING Signal handles (V2: no `Copy`), so the
        // effect takes its own clones of the SAME cells; `fs` is the SHIPPED
        // listing backend the existence check queries (NSOpenPanel parity).
        let selected = self.selected.clone();
        let selection_status = self.selection_status.clone();
        let status_fs = Rc::clone(&self.fs);

        // The subscribed effect: read `events()` (subscribing it), and on each
        // `Some(FsEvent)` evict the affected watched directory's cache + repaint.
        let eff = guarded_effect(move || {
            let Some(ev) = events.get() else {
                return;
            };
            // Map the event to the affected directory node id(s), then evict.
            let mut evicted_any = false;
            match ev {
                FsEvent::Overflow => {
                    // The backend lost events — re-scan EVERY watched directory.
                    let all: Vec<FsNodeId> = cache.borrow().keys().copied().collect();
                    for id in all {
                        cache.borrow_mut().remove(&id);
                        evicted_any = true;
                    }
                }
                FsEvent::Created(p) | FsEvent::Modified(p) => {
                    // A Created/Modified event on a watched DIRECTORY refreshes
                    // THAT directory's own listing (its contents changed), so
                    // resolve the event path FIRST (#16); a file event path
                    // falls through to its parent directory.
                    if evict_dir_for_path(&cache, &nodes, &p, false) {
                        evicted_any = true;
                    }
                }
                FsEvent::Removed(p) => {
                    // A Removed listed ENTRY's row lives in its PARENT's listing
                    // (the entry itself is gone), so evict the PARENT first so the
                    // re-`read_dir` DROPS the row + purges the vanished node. The
                    // removed entry's own cache (if it was an expanded dir) is moot
                    // — the parent re-list purges it. Falls through to the event
                    // path only when the parent is not a listed dir (e.g. the root
                    // itself was removed).
                    if evict_dir_for_path(&cache, &nodes, &p, true) {
                        evicted_any = true;
                    }
                }
                FsEvent::Renamed { from, to } => {
                    // A rename changes the entries in BOTH parent listings.
                    // Prefer those parents even when the moved directory itself
                    // is a known node with its own cached children.
                    if evict_dir_for_path(&cache, &nodes, &from, true) {
                        evicted_any = true;
                    }
                    if evict_dir_for_path(&cache, &nodes, &to, true) {
                        evicted_any = true;
                    }
                }
            }
            // nw9 — selection-status reconciliation. AFTER the evict logic
            // (which reflects the change into the model), re-check whether the
            // CURRENTLY-selected path still exists on the live disk — queried
            // through the SAME shipped `FileSystemService` the listing uses, NOT
            // raw `std::fs` (NSOpenPanel parity) — and publish the picker-owned
            // status Signal. NEVER writes the caller-owned `selected` Signal
            // (`peek`, not `get`, keeps this effect subscribed only to the
            // watch's events Signal — no selection/status feedback loop). Runs on
            // EVERY watched event (incl. `Overflow` / an unmapped variant), so
            // the status tracks the disk even when no cache evict fired.
            // PEEK-IN-SCOPE-OK: `selected` is caller-owned and read untracked on purpose — this effect subscribes ONLY to the watch's `events()` Signal; a `get()` here would re-run the disk existence check on every selection change and open a selection→status feedback loop.
            let sel = selected.peek();
            if !sel.as_os_str().is_empty() {
                let next = if path_exists_via_fs(&status_fs, &sel) {
                    SelectionStatus::Valid
                } else {
                    SelectionStatus::Vanished
                };
                // PEEK-IN-SCOPE-OK: change-guard on this effect's OWN output Signal — a `get()` here would make the effect depend on its own write (self-triggering feedback loop).
                if selection_status.peek() != next {
                    selection_status.set(next);
                }
            }
            // Eviction changes the logical model snapshot. Publish through the
            // one publisher (card w6-07a — it invalidates the widgets' tracked
            // reads AND delivers the delta; it used to publish the reads only):
            // a re-list can reshape any listed directory, so the delta is
            // `Reset`. Synchronous re-listing remains an untracked read.
            if evicted_any {
                notifier.notify(&TreeChange::Reset);
            }
        });
        self.effects.borrow_mut().push(eff);
        // Silence the unused-binding lint on `dir_id` for backends that key
        // eviction purely off the event path (the id is the directory's, used
        // by the witness's `children_cache_contains_for_test`).
        let _ = dir_id;
    }
}

/// Map an [`FsEvent`] path to the watched directory node whose
/// `children_cache` entry must be evicted, then evict it. Returns `true` if a
/// directory node was resolved and its cache entry removed.
///
/// An event path is the changed entry (e.g. `dir/a.txt` for a `Removed`), so
/// the affected directory is the event path's **parent** (`dir`). A directory
/// event whose path IS a watched directory (e.g. the dir itself was modified)
/// also resolves directly. The function resolves a node id by matching the
/// directory `path` in the shared `nodes` map (the picker's assigned-id model),
/// then `children_cache.remove(&id)` so the next `children(id)` re-`read_dir`s
/// the live disk state.
///
/// `prefer_parent` selects the candidate resolution order:
///   * `false` (Created/Modified) — resolve the EVENT PATH ITSELF first,
///     then its parent (#16): a direct event on a watched directory refreshes
///     THAT directory's own contents; a file event falls through to its parent.
///   * `true` (Removed/Renamed) — resolve the PARENT first, then the event path: a
///     removed listed entry's row lives in its PARENT's listing (the entry is
///     gone), so the parent must re-`read_dir` to drop the row + purge the
///     vanished node. Falls through to the event path only when the parent is
///     not itself a listed directory (e.g. the root itself was removed).
fn evict_dir_for_path(
    cache: &Rc<RefCell<HashMap<FsNodeId, Vec<FsNodeId>>>>,
    nodes: &Rc<RefCell<HashMap<FsNodeId, FsPickerNode>>>,
    event_path: &Path,
    prefer_parent: bool,
) -> bool {
    // The resolver filters on `n.is_dir`, so a FILE event path (e.g.
    // `dir/a.txt`) never matches a directory node and correctly falls through to
    // its parent directory regardless of order. `prefer_parent` only disambiguates
    // the case where BOTH the event path AND its parent are known directory nodes
    // (e.g. root expanded → root + subdir both listed, event path = subdir): a
    // Modified refreshes the subdir itself (event-path-first), a Removed drops the
    // subdir's row from root's listing (parent-first).
    let candidates: [Option<&Path>; 2] = if prefer_parent {
        [event_path.parent(), Some(event_path)]
    } else {
        [Some(event_path), event_path.parent()]
    };
    let dir_id = {
        let nodes = nodes.borrow();
        candidates.iter().flatten().find_map(|dir| {
            nodes
                .iter()
                .find(|(_, n)| n.is_dir && n.path.as_path() == *dir)
                .map(|(id, _)| *id)
        })
    };
    let Some(dir_id) = dir_id else {
        return false;
    };
    cache.borrow_mut().remove(&dir_id).is_some()
}

/// nw9 — `true` iff `path` still exists on the live disk, queried through the
/// SHIPPED [`FileSystemService`] (NOT raw `std::fs`) so a mock/injected backend
/// governs existence exactly as it governs the listing (NSOpenPanel parity).
///
/// Existence is decided by listing the entry's PARENT directory and checking for
/// a child whose path matches — the `FileSystemService` surface has no direct
/// `stat`/`exists` method, and a parent-list matches how the picker discovers
/// entries in the first place. Reads through `fs.read_dir` DIRECTLY (bypassing
/// [`FsPickerModel::children`]) so it never touches the `read_dir_spy` — this is
/// an existence probe, not a listing. A read error (parent gone / unreadable) or
/// a path with no parent conservatively reports "does not exist".
fn path_exists_via_fs(fs: &Rc<dyn FileSystemService>, path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    match fs.read_dir(parent) {
        Ok(entries) => entries.iter().any(|e| e.path.as_path() == path),
        Err(_) => false,
    }
}

impl openapp_model::TreeNavigation for FsPickerModel {
    type NodeId = FsNodeId;
    fn root_untracked(&self) -> FsNodeId {
        ROOT_ID
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense((|| -> Vec<Self::NodeId> {
            // Cache hit fast-path — the cache borrow scope ends before the disk
            // read so a sibling re-entry through `children(id)` does not collide.
            if let Some(cached) = self.children_cache.borrow().get(&id).cloned() {
                return cached;
            }
            // Resolve the directory path without holding the `nodes` borrow across
            // the (potentially re-entrant) listing.
            let dir_path: Option<PathBuf> = {
                let nodes = self.nodes.borrow();
                nodes
                    .get(&id)
                    .and_then(|n| if n.is_dir { Some(n.path.clone()) } else { None })
            };
            let Some(dir_path) = dir_path else {
                // Not a directory (or unknown id) — empty children, cached.
                self.children_cache.borrow_mut().insert(id, Vec::new());
                return Vec::new();
            };

            // ── The cross-layer hinge: list through the SHIPPED service ──────────
            // Record the queried path into the spy FIRST (so a listing error still
            // proves the picker drove `read_dir`), then drive the injected
            // `FileSystemService::read_dir`. NOT raw `std::fs::read_dir`.
            self.read_dir_spy.borrow_mut().push(dir_path.clone());
            let entries = self.fs.read_dir(&dir_path).unwrap_or_default();

            let mut child_ids: Vec<FsNodeId> = Vec::new();
            let mut nodes = self.nodes.borrow_mut();

            // Bug #4 / #17 — PATH-KEYED STABLE IDENTITY across an evict + re-list.
            // Index the dir's PRIOR direct-child nodes by their path (a direct child
            // is any node whose path's parent IS `dir_path`). On a re-list we REUSE
            // the existing id for any entry whose path is still present, and at the
            // end PURGE the prior children whose paths VANISHED — so re-listing an
            // unchanged set grows `nodes` by ZERO (not `K * N` fresh rows per refresh
            // cycle, the unbounded #4 leak), and a child dir's id is STABLE across a
            // parent re-list (so an expanded subtree does not collapse / drift —
            // #17). A genuinely-new entry still mints a fresh id.
            let mut prior_children: HashMap<PathBuf, FsNodeId> = HashMap::new();
            for (nid, n) in nodes.iter() {
                if n.path.parent() == Some(dir_path.as_path()) {
                    prior_children.insert(n.path.clone(), *nid);
                }
            }
            let mut reused: std::collections::HashSet<FsNodeId> = std::collections::HashSet::new();

            for entry in entries {
                // v0.1 entry gating: skip dotfiles unless `show_hidden`, then apply
                // the optional consumer filter.
                if !self.show_hidden && entry.name.starts_with('.') {
                    continue;
                }
                if let Some(filter) = &self.filter {
                    if !filter(&entry.path) {
                        continue;
                    }
                }
                let node = FsPickerNode {
                    path: entry.path.clone(),
                    label: entry.name,
                    is_dir: entry.is_dir,
                    // Child directory rows paint a disclosure triangle.
                    show_disclosure: entry.is_dir,
                    parent: Some(id),
                };
                // Reuse the prior id for a still-present path (stable identity);
                // otherwise mint a fresh id for a genuinely-new entry.
                let row_id = match prior_children.get(&entry.path) {
                    Some(existing) => *existing,
                    None => {
                        let mut n = self.next_id.borrow_mut();
                        let new_id = FsNodeId(*n);
                        *n += 1;
                        new_id
                    }
                };
                nodes.insert(row_id, node);
                reused.insert(row_id);
                child_ids.push(row_id);
            }

            // Purge the prior direct children whose paths vanished from the live
            // listing (the bound on `nodes`), plus their stale cache entries so a
            // removed subtree does not retain orphan rows.
            let vanished: Vec<FsNodeId> = prior_children
                .into_values()
                .filter(|pid| !reused.contains(pid))
                .collect();
            for pid in &vanished {
                nodes.remove(pid);
            }
            drop(nodes);
            if !vanished.is_empty() {
                let mut cc = self.children_cache.borrow_mut();
                for pid in &vanished {
                    cc.remove(pid);
                }
            }
            self.children_cache
                .borrow_mut()
                .insert(id, child_ids.clone());
            // p64-13 — arm a live-watch on this freshly-listed directory (no-op
            // unless `live_watch`; watches each directory at most once). The
            // subscribed `effect()` evicts THIS `id`'s cache entry + repaints on a
            // matching `FsEvent`.
            self.arm_watch(id, &dir_path);
            child_ids
        })())
    }
}

impl openapp_model::ModelPublisher for FsPickerModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        (*self.notifier).clone()
    }
}

impl TreeModel for FsPickerModel {
    type Item = FsPickerNode;

    fn parent_untracked(&self, id: FsNodeId) -> Option<FsNodeId> {
        // O(1) — the parent each listing records on the node; loads nothing.
        self.nodes.borrow().get(&id).and_then(|n| n.parent)
    }

    fn item_untracked(&self, id: FsNodeId) -> Option<FsPickerNode> {
        // An OWNED clone (card w6-07a): the old borrowed contract leaked a
        // `Box` per node to hand out `&'static FsPickerNode`.
        self.nodes.borrow().get(&id).cloned()
    }

    fn is_expandable_untracked(&self, id: FsNodeId) -> bool {
        // Child directories show a disclosure before they are listed; the
        // always-expanded root and files do not.
        self.nodes
            .borrow()
            .get(&id)
            .is_some_and(|n| n.show_disclosure)
    }
}

/// The embedded file-browser widget.
///
/// Wraps a self-managing `Tree<FsPickerModel>` over the shipped
/// [`FileSystemService`]; a row click selects that row's path, which the
/// picker owns. Construct via [`inline_file_picker`] /
/// [`InlineFilePicker::new`], inject a listing backend via
/// [`InlineFilePicker::with_file_system`], and observe the chosen path via
/// [`InlineFilePicker::selection_signal`].
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct InlineFilePicker {
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// PENDING inner `Tree` (the arena-sole-owner dual-mode slot, mirroring
    /// [`crate::FontPicker`] /
    /// [`crate::Dialog`]). `Some` only while the inner `Tree` is still a value
    /// box: constructed and configured but not yet drained into the arena.
    /// Emptied by the retained [`Widget::register_children`] compat drain at this
    /// `InlineFilePicker`'s OWN insert — the realized id lands in
    /// [`Self::tree`].
    ///
    /// The composed row-stack host. Self-managing — reads its own
    /// `expanded_ids`/`selected_id` Signals in its `layout`/`paint`/`handle`.
    ///
    /// **Value-box-only realization (the justified [`crate::FontPicker`]
    /// deviation from the Dialog cx-live self-insert arm).** The picker does NOT
    /// adopt the inner `Tree` cx-live at construction, because every consuming
    /// builder ([`Self::with_file_system`], [`Self::show_hidden`],
    /// [`Self::filter`], [`Self::live_watch`]) REBUILDS the entire model+`Tree`
    /// from scratch via [`Self::rebuild`]. Adopting cx-live in `build` would
    /// insert `Tree`-A into the live build arena and a later builder would orphan
    /// A and adopt `Tree`-B — one dead arena node per builder chain.
    /// Deferring adoption to the `register_children` drain keeps exactly ONE
    /// `Tree` resident, no orphan, at the SAME stored [`WidgetId`]. Every
    /// construction-time unit test exercises this pre-drain
    /// value-box path unchanged.
    tree: openapp_widget::ChildSlot<Tree<FsPickerModel>>,
    /// The inner `Tree`'s canonical arena id (a typed [`openapp_widget::build_arena::Child`]), established by
    /// the [`Widget::register_children`] drain at this `InlineFilePicker`'s
    /// insert. `None` pre-drain (a direct, never-mounted use — the shape every
    /// construction-time unit test observes) or after [`Widget::forget_child`].
    /// This is the child-registration the HOOK-2 severance red pins: reporting it
    /// through [`Widget::children`] makes the inner `Tree` reachable via the live
    /// arena walk (and its `register_drop_targets` fires at the drain's
    /// `insert_dyn`).
    /// The root directory path — retained so consuming builders
    /// (`with_file_system`/`show_hidden`/`filter`) can rebuild the model.
    root: PathBuf,
    /// The injected listing backend — retained for the consuming-builder
    /// rebuilds (the `Rc` clone is refcount-cheap).
    fs: Rc<dyn FileSystemService>,
    /// `show_hidden` flag — retained for the rebuilds.
    show_hidden: bool,
    /// Optional consumer entry filter — retained for the rebuilds.
    filter: Option<FilterPred>,
    /// The bound selection signal — written with the clicked row's `PathBuf`
    /// on the genuine `Widget::handle` MouseDown path.
    selected: Signal<PathBuf>,
    /// nw9 — the picker-owned selection-status Signal (`Valid`/`Vanished`),
    /// published by [`Self::selection_status_signal`]. Republished `Valid` on a
    /// genuine user selection (the freshly-clicked row was just listed, so it
    /// exists); flipped by the `live_watch` effect when a watched change removes
    /// the selected entry from disk. NEVER writes the picker-owned `selected`.
    selection_status: Signal<SelectionStatus>,
    /// Shared handle to the model's per-id node map, so the selection bridge
    /// resolves a clicked `NodeId → PathBuf`.
    nodes: Rc<RefCell<HashMap<FsNodeId, FsPickerNode>>>,
    /// Shared handle to the model's `read_dir` spy log
    /// (`file_system_calls_for_test`).
    #[cfg(any(test, feature = "__test-support"))]
    read_dir_spy: Rc<RefCell<Vec<PathBuf>>>,
    /// Shared handle to the model's lazy children cache, so
    /// `children_cache_contains_for_test` reads the model's REAL cache contents
    /// (the anti-cheat observable proving the refresh is a genuine
    /// cache-evict, not a coincidental re-render).
    #[cfg(any(test, feature = "__test-support"))]
    children_cache: Rc<RefCell<HashMap<FsNodeId, Vec<FsNodeId>>>>,
    /// The shared `selected_id` handle the inner `Tree` writes on MouseDown —
    /// the picker reads it back to resolve the path.
    selected_id: Signal<openapp_model::Selection<FsNodeId>>,
    /// Own the canonical Tree selection observer; disposal never depends on
    /// event bubbling (a handled Tree event stops before that phase).
    selection_bridge: EffectHandle,
    /// `live_watch` flag (default `false`). When `true` the model arms
    /// an [`FileSystemService::watch`] per listed directory + a subscribed
    /// `effect()` that evicts the directory's children cache and marks
    /// paint-dirty on each [`FsEvent`] — retained for the consuming-builder
    /// rebuilds.
    live_watch: bool,
    /// Arena identity exposed through the standard widget lifecycle hook. Its
    /// one reader is the arena-sole-owner paint tripwire
    /// (`PaintCtx::dispatch_paint`); no widget code reads it.
    /// Shared handle to the model's per-dir armed-watch events-Signal
    /// map, so `trigger_watch_event_for_test` drives an [`FsEvent`] into the
    /// SAME signal the subscribed `effect()` reads (the deterministic mock
    /// route).
    #[cfg(any(test, feature = "__test-support"))]
    watch_signals: Rc<RefCell<HashMap<PathBuf, std::rc::Weak<FsWatch>>>>,
}

impl InlineFilePicker {
    /// Construct a picker rooted at `root`, listing through the default
    /// [`PlatformFileSystemService`] unless [`Self::with_file_system`]
    /// overrides it.
    pub fn new(root: PathBuf) -> Self {
        Self::build(PickerInputs {
            root,
            fs: Rc::new(PlatformFileSystemService::default()),
            show_hidden: false,
            filter: None,
            selected: None,
            selection_status: None,
            live_watch: false,
        })
    }

    /// The single internal constructor shared by `new` + every consuming
    /// builder. Builds the inner `Tree` over a fresh [`FsPickerModel`] so the
    /// injected service / gating flags / a11y role reach the model + Tree,
    /// preserving the `selected` Signal handed in via [`PickerInputs`].
    fn build(inputs: PickerInputs) -> Self {
        let PickerInputs {
            root,
            fs,
            show_hidden,
            filter,
            selected,
            selection_status,
            live_watch,
        } = inputs;
        // Resolve the picker-owned surface Signals BEFORE the model so the
        // model's `live_watch` effect can READ `selected` + WRITE
        // `selection_status`. Preserved across a consuming-builder rebuild (a
        // `None` mints the fresh `new`-path defaults).
        let selected = selected.unwrap_or_else(|| Signal::new(PathBuf::new()));
        let selection_status =
            selection_status.unwrap_or_else(|| Signal::new(SelectionStatus::default()));
        // Widget lifecycle identity; model publication does not retain it.

        let model = FsPickerModel::new(
            root.clone(),
            Rc::clone(&fs),
            show_hidden,
            filter.clone(),
            live_watch,
            // The model and the picker share the SAME two cells (V2 owning
            // handles — a clone shares the cell, it does not fork it), which is
            // exactly what makes the model's `live_watch` effect visible through
            // the picker's public `selection_signal` / `selection_status_signal`.
            selected.clone(),
            selection_status.clone(),
        );
        let nodes = model.nodes_share();
        #[cfg(any(test, feature = "__test-support"))]
        let read_dir_spy = model.read_dir_spy_share();
        #[cfg(any(test, feature = "__test-support"))]
        let children_cache = model.children_cache_share();
        #[cfg(any(test, feature = "__test-support"))]
        let watch_signals = model.watch_signals_share();
        let selected_id: Signal<openapp_model::Selection<FsNodeId>> =
            Signal::new(openapp_model::Selection::default());
        // Per-depth indent `16` (the file-explorer example's Finder-tight
        // metric): child rows nest one level (`16 px`) past the root so the
        // child-band labels are clearly indented from the un-triangled root row.
        let tree = Tree::new(model, crate::tree::TreeCell::display)
            .selection(selected_id.clone())
            .indent(16.0);
        let selection_bridge = {
            let selected_id = selected_id.clone();
            let nodes = Rc::clone(&nodes);
            let selected = selected.clone();
            let selection_status = selection_status.clone();
            guarded_effect(move || {
                bridge_picker_selection(&selected_id, &nodes, &selected, &selection_status)
            })
        };
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            tree: openapp_widget::ChildSlot::deferred(tree),
            root,
            fs,
            show_hidden,
            filter,
            selected,
            selection_status,
            nodes,
            #[cfg(any(test, feature = "__test-support"))]
            read_dir_spy,
            #[cfg(any(test, feature = "__test-support"))]
            children_cache,
            selected_id,
            selection_bridge,
            live_watch,

            #[cfg(any(test, feature = "__test-support"))]
            watch_signals,
        }
    }

    /// Rebuild the inner model+Tree (for a consuming builder that changes a
    /// listing input) while preserving the bound user-facing surface. `mutate`
    /// adjusts the listing inputs in place before the rebuild.
    fn rebuild(self, mutate: impl FnOnce(&mut PickerInputs)) -> Self {
        // Retire the old model's observer before installing its replacement.
        drop(self.selection_bridge);
        // w5-160 — the declaration survives the rebuild (it is forwarded onto
        // the inner `Tree` at insert).
        let ax = self.ax.clone();
        let mut inputs = PickerInputs {
            root: self.root,
            fs: self.fs,
            show_hidden: self.show_hidden,
            filter: self.filter,
            selected: Some(self.selected),
            selection_status: Some(self.selection_status),
            live_watch: self.live_watch,
        };
        mutate(&mut inputs);
        Self {
            ax,
            ..Self::build(inputs)
        }
    }

    /// Inject the listing backend (the `MockFileSystemService` test seam, or
    /// any concrete [`FileSystemService`]). Consuming → Self.
    ///
    /// `MockFileSystemService`: `openapp_platform_services::MockFileSystemService`
    pub fn with_file_system(self, fs: impl FileSystemService) -> Self {
        self.rebuild(|i| i.fs = Rc::new(fs))
    }

    /// When `false` (default), entries whose name starts with `.` are skipped.
    /// Consuming → Self. Rebuilds the model so the flag reaches `children()`.
    pub fn show_hidden(self, show: bool) -> Self {
        self.rebuild(|i| i.show_hidden = show)
    }

    /// Keep only entries for which `pred` returns true. Consuming → Self.
    /// Rebuilds the model so the predicate reaches `children()`.
    pub fn filter(self, pred: impl Fn(&Path) -> bool + 'static) -> Self {
        self.rebuild(|i| i.filter = Some(Rc::new(pred)))
    }

    /// Opt into **live FS refresh** (default `false`). When `on`, the
    /// picker subscribes each listed directory to
    /// [`FileSystemService::watch`]; when an [`FsEvent`] arrives for a watched
    /// directory the picker **evicts that directory's children cache** (so the
    /// next listing re-`read_dir`s the live disk) and marks paint-dirty, so the
    /// next frame re-lists and re-paints (a deleted/created file is reflected
    /// without a manual re-expand). Consuming → Self; rebuilds the model so the
    /// flag reaches `children()`'s watch-arming site.
    ///
    /// Self-managing — the refresh runs in the picker's own subscribed
    /// `effect()`, **never** a `dynamic()`/`show` reactive-swap node (the
    /// REACTIVE-SWAP P0 fence). Additive: `live_watch(false)` leaves the picker
    /// byte-for-byte the lazy-cache picker.
    pub fn live_watch(self, on: bool) -> Self {
        self.rebuild(|i| i.live_watch = on)
    }

    /// The selected path, read-only: the picker owns the selection and writes
    /// it when a row is clicked; observe it here.
    pub fn selection_signal(&self) -> ReadSignal<PathBuf> {
        self.selected.read_only()
    }

    /// **Test-support writer** (owned state goes out read-only).
    /// Production selects through pointer and keyboard input.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_selection_for_test(&self, path: PathBuf) {
        self.selected.set(path);
    }

    /// nw9 — public read accessor for the picker-owned selection-status Signal
    /// ([`SelectionStatus`]). Observe it to react when the currently-selected
    /// entry vanishes from disk (NSOpenPanel parity) — e.g. grey out a
    /// downstream "Open" button. Driven off `.live_watch()`; without a live
    /// watch armed nothing flips it (the disk-existence signal comes from the
    /// watch stream). Defaults to [`SelectionStatus::Valid`]. This is a
    /// separate surface from [`Self::selection_signal`] — the status feature
    /// never rewrites the picker-owned `selected` path.
    pub fn selection_status_signal(&self) -> ReadSignal<SelectionStatus> {
        self.selection_status.read_only()
    }

    /// Expand the root directory so the picker lazily lists its children
    /// through [`FileSystemService::read_dir`] on the next paint.
    pub fn expand_root(&self) {
        // phase7.3 `p7-3-14` — pre-drain (`tree` Some) expand the pending value
        // box's root, the historical path every `p64-12`/`p64-13` witness drives
        // before a direct paint. Post-drain (`tree` None) the inner `Tree` lives
        // in the arena carrying the `expanded_ids` signal it already owns, so a
        // late `expand_root` is a benign no-op (root expansion is a pre-mount
        // configuration step).
        if let Some(tree) = self.tree.pending() {
            tree.expand(ROOT_ID);
        }
    }

    /// Read back the spy `Vec<PathBuf>` of every path the injected
    /// [`FileSystemService::read_dir`] was queried with — the band-aid-immune
    /// proof the SHIPPED service (not raw `std::fs`) was driven.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn file_system_calls_for_test(&self) -> Vec<PathBuf> {
        self.read_dir_spy.borrow().clone()
    }

    /// Anti-cheat accessor — `true` iff the model's `children_cache`
    /// currently holds a populated entry for the directory at `dir_path`.
    ///
    /// The `live_watch` witness asserts this is `true` after the directory is
    /// listed (the lazy populate cached it) and `false` after a matching
    /// [`FsEvent`] (the subscribed `effect()` EVICTED the entry — proving the
    /// refresh is a genuine cache-evict + re-`read_dir`, not a coincidental
    /// re-render). Resolves `dir_path` to its model node id via the shared node
    /// map (the `FsNodeId` type is crate-private, so the accessor is keyed by
    /// path).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn children_cache_contains_for_test(&self, dir_path: &Path) -> bool {
        let dir_id = {
            let nodes = self.nodes.borrow();
            nodes
                .iter()
                .find(|(_, n)| n.is_dir && n.path.as_path() == dir_path)
                .map(|(id, _)| *id)
        };
        match dir_id {
            Some(id) => self.children_cache.borrow().contains_key(&id),
            None => false,
        }
    }

    /// Test seam — drive an [`FsEvent`] into the picker's own armed-watch
    /// events Signal (the SAME signal the subscribed `effect()` reads), exactly
    /// as `MockFileSystemService::trigger` does one `Signal::set` (the
    /// one-set-per-flush contract). The witness owns no handle to the mock the
    /// picker holds, so this seam writes the recorded events Signal directly
    /// (`Signal::set(Some(event))`); a following signal-runtime flush re-runs
    /// the picker's effect, which evicts the affected directory's children cache.
    ///
    /// Resolves the target directory from the event's path (its parent, or the
    /// path itself for a directory event). Returns `true` if a matching armed
    /// watch was found and its signal written, `false` if no watch is armed for
    /// that directory (e.g. `live_watch(false)`, or the directory was never
    /// listed). On the real backend an [`FsEvent`] arrives via the
    /// `notify`→`pump_fs_watches`→`Signal::set` bridge instead; the picker's
    /// reaction is identical once the event reaches `events()`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn trigger_watch_event_for_test(&self, event: FsEvent) -> bool {
        // The affected directory is the event path's parent (the entry's
        // container) or the path itself (a directory event).
        let event_path = match &event {
            FsEvent::Created(p) | FsEvent::Modified(p) | FsEvent::Removed(p) => Some(p.clone()),
            FsEvent::Renamed { to, .. } => Some(to.clone()),
            _ => None,
        };
        let signal = {
            let signals = self.watch_signals.borrow();
            event_path.as_ref().and_then(|p| {
                let candidates: [Option<&Path>; 2] = [p.parent(), Some(p.as_path())];
                candidates
                    .iter()
                    .flatten()
                    .find_map(|dir| signals.get(*dir).cloned())
            })
        };
        match signal {
            Some(watch) => match watch.upgrade() {
                Some(watch) => {
                    watch.set_event_for_test(Some(event));
                    true
                }
                None => false,
            },
            None => false,
        }
    }

    /// Pending inline input preserves its synchronous bridge. Mounted input
    /// publishes through the retained observer of Tree's selection Signal.
    /// Both paths share the same change guard, so settlement cannot duplicate
    /// an already delivered path/status write.
    fn bridge_selection(&self) {
        bridge_picker_selection(
            &self.selected_id,
            &self.nodes,
            &self.selected,
            &self.selection_status,
        );
    }

    /// Resolve a path to its model node id (the directory OR file node at
    /// `path`), via the shared node map.
    #[cfg(any(test, feature = "__test-support"))]
    fn id_for_path(&self, path: &Path) -> Option<FsNodeId> {
        self.nodes
            .borrow()
            .iter()
            .find(|(_, n)| n.path.as_path() == path)
            .map(|(id, _)| *id)
    }

    /// Whether the model currently holds a node for `path` (listed and not
    /// purged). The model hands out OWNED items, so there is no leaked
    /// `&'static` node to observe;
    /// the per-paint leak witness is the allocator soak in
    /// `tests/behav_41/behav_w607a_picker_paint_retains_nothing.rs`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn has_node_for_test(&self, path: &Path) -> bool {
        self.id_for_path(path).is_some()
    }

    /// Bug #4 leak observable — the number of node-data rows the model
    /// currently retains (`nodes` map size). After K live-watch refresh cycles
    /// on an UNCHANGED entry set this stays ~N (root + N entries), NOT
    /// `N + K * N` (the unbounded re-list leak before the path-keyed reuse +
    /// purge).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn nodes_len_for_test(&self) -> usize {
        self.nodes.borrow().len()
    }
}

/// The Tree selection Signal is the notification source. Read only that
/// source reactively; output peeks prevent a selected/status feedback loop.
fn bridge_picker_selection(
    selected_id: &Signal<openapp_model::Selection<FsNodeId>>,
    nodes: &Rc<RefCell<HashMap<FsNodeId, FsPickerNode>>>,
    selected: &Signal<PathBuf>,
    selection_status: &Signal<SelectionStatus>,
) {
    let Some(id) = selected_id.get().first().copied() else {
        return;
    };
    let Some(path) = nodes.borrow().get(&id).map(|node| node.path.clone()) else {
        return;
    };
    if selected.peek() != path {
        selected.set_if_changed(path);
        if selection_status.peek() != SelectionStatus::Valid {
            selection_status.set(SelectionStatus::Valid);
        }
    }
}

/// Free-function constructor for an [`InlineFilePicker`] rooted at `root` —
/// an in-pane file/directory browser (an expandable tree with selection) for
/// embedding a picker directly inside your widget layout instead of popping an
/// OS file dialog. Mirrors the house constructor shape of `tree(model)` /
/// `column()` / `splitter()`.
pub fn inline_file_picker(root: PathBuf) -> InlineFilePicker {
    InlineFilePicker::new(root)
}

// ─────────────────────────────────────────────────────────────────────────
// Renderable — delegate to the inner Tree (one label paragraph per visible
// row at the row's indent; the picker adds no chrome of its own).
// ─────────────────────────────────────────────────────────────────────────

impl Renderable for InlineFilePicker {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget — event handling; delegate the event to the inner Tree (which, on MouseDown,
// resolves the row + writes `selected_id` + handles disclosure-toggle), then
// synchronously bridge `selected_id → PathBuf → selected` + fire `on_select`.
// Self-managing: no reactive node; the read/write is on the genuine handle
// path.
// ─────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────
// Widget — the inner Tree IS the picker's single child subtree. Like `Tree`,
// the picker is a leaf at the arena layer (it paints all rows itself), so the
// default `children()`/`register_children()` (no inline children) are correct.
// Delegate `accessibility` (so `AxRole::Tree` publishes when opted in) +
// `measure_context` (so the connected-tree solve sizes it like a `Tree`).
// ─────────────────────────────────────────────────────────────────────────

impl openapp_widget::Sizable for InlineFilePicker {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl openapp_widget::Accessible for InlineFilePicker {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for InlineFilePicker {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // The arena-resident `Tree` is a child of its own, so the runtime's
        // three-phase hit-test dispatches the event to it DIRECTLY at the TARGET
        // phase (no re-delegation here — that would DOUBLE-DRIVE it). This
        // picker, an ANCESTOR of the `Tree` on the same hit path, is invoked at
        // the CAPTURE and BUBBLE phases; running the bridge here (idempotent,
        // change-guarded) lets the BUBBLE pass — which fires AFTER the `Tree`'s
        // target-phase write of `selected_id` — carry the `selected`/`on_select`
        // write. Returning `Ignored` (not `Handled`) is REQUIRED so neither the
        // capture nor bubble phase short-circuits the `Tree`'s own target-phase
        // handling.
        //
        self.bridge_selection();
        EventResult::Ignored
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// The picker FILLS what it is handed, and its full-bleed
    /// tree reports no max-content width, so in a HUGGING parent it has
    /// nothing to bring and borrowed its sibling's width. Its documented
    /// minimum width is the token [`openapp_style::defaults::inline_file_picker_min_width`]
    /// of the covering font; a declared `.min_width(..)` wins.
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        crate::flex_helper::floor_min_width(
            self.layout_style().resolve_spacing(&cascade.spacing),
            openapp_style::defaults::inline_file_picker_min_width(cascade.font_size),
        )
    }

    /// Position the arena-resident inner `Tree` at the
    /// FULL content rect: a single-child `FillContainer` (the `Container` /
    /// `SelectableRow` template, `container.rs`) with ZERO padding (the picker
    /// adds no chrome of its own — the row indent is the `Tree`'s own concern)
    /// and `full_bleed_child: true`. The `full_bleed` flag sizes the single child
    /// `Percent(1.0) × Percent(1.0)` of the picker's box — REQUIRED here because
    /// the inner `Tree` is width-FILLING (its `measure_context` reports width `0`
    /// for max-content — `tree/widget.rs`: "a fill tree has no preferred
    /// max-content width"), so a non-full-bleed FILL would collapse the `Tree` to
    /// width `0` and paint no row labels. Full-bleed hands the `Tree` the picker's
    /// full width+height, exactly the available box the pre-migration inline
    /// `self.tree.paint(ctx, bounds)` handed it. This is what makes the runtime
    /// paint-walk paint the `Tree`'s rows at a VISIBLE rect post-migration (the
    /// reconciled HOOK-1 `leaf_rows_render` runtime-mounted render baseline). On
    /// the pre-drain path (`tree` Some — every construction-time unit test) the
    /// picker is painted directly via `paint_into_mock`, which never consults this
    /// contribution, so the direct-paint tests are unaffected.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(
            openapp_widget::TaffyStyleContribution::fill()
                .with_padding(openapp_geo::Insets {
                    top: 0.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 0.0,
                })
                .with_full_bleed_child(true)
                // sizing-ssot-22: classified ANCHORED-BY-INERTNESS — with
                // `full_bleed_child: true` the child is sized
                // `Percent(1.0)×Percent(1.0)` by the full-bleed branch, so this
                // `align` field is layout-DEAD (a `None` flip is a no-op; card
                // -22 dump evidence `s22_inline_file_picker_{before,after}.png`,
                // byte-identical). Keep `Some(TopLeft)` + this note rather than
                // a meaningless flip.
                .with_anchor(openapp_geo::Alignment::TopLeft), // sizing-ssot-01 (S1): a DELIBERATE fill container, not a transparent
                                                               // reactive wrapper - grows unconditionally.
        )
    }

    fn type_name(&self) -> &'static str {
        "InlineFilePicker"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // phase7.3 `p7-3-14` arena-sole-owner migration: report the realized
        // inner `Tree`'s OWN arena id (the typed `Child`) so the live arena
        // `children()` walk reaches it — hit-test / paint / a11y / find /
        // teardown all traverse this surface. THIS is the HOOK-2 severance red's
        // observable: `find_by_type_name(root, "Tree")` now resolves. Pre-drain
        // (a direct, never-mounted use — the shape every construction-time unit
        // test observes) `tree_child` is `None` and the walk sees a leaf: the
        // historical self-managing-leaf shape (the picker still paints all rows
        // itself on that pre-drain path).
        if let Some(child) = self.tree.child() {
            out.push(child.id());
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        // phase7.3 `p7-3-14` — the retained compat DRAIN (the Container / Dialog
        // template): hand the still-PENDING value-boxed inner `Tree` to the
        // `WidgetArena::insert_dyn` funnel — which RECURSIVELY fires the `Tree`'s
        // arena-keyed hooks, INCLUDING its unconditional
        // `Tree::register_drop_targets` (the reorder `NodeId` sidecar + the
        // `DragPayload` file-drag sidecar when `on_drop` is set) — and store the
        // minted id as a typed `Child`. Fires during this `InlineFilePicker`'s OWN
        // `insert_dyn` (e.g. `WidgetApp::new` → `insert_dyn_scoped`), so the
        // `Tree`'s arena id exists at ZERO harness ticks. This is what greens the
        // HOOK-2 reachability red + the HOOK-7 drop-target red (its band-aid-immune
        // necessary condition is exactly this reachability). The picker's OWN
        // `widget_id_sink`/`bound_id` + `live_watch` self-repaint path (HOOK-4) is
        // UNTOUCHED — it severs its child, not itself.
        // w5-160 — the picker's node IS its tree's: what the picker's builder
        // declared (a name, a role, hidden) goes onto the tree — into its
        // pending declaration before insert, or into its arena record when the
        // tree was already arena-resident at construction.
        let ax = self.ax.clone();
        if let Some(child) = self.tree.child() {
            arena.declare_ax(child.id(), &ax);
        } else {
            self.tree.update_pending(|mut tree| {
                ax.declare_onto(openapp_widget::Accessible::ax_decl_mut(&mut tree));
                tree
            });
        }
        self.tree.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        // Symmetric removal lifecycle (mirrors `Dialog::forget_child` /
        // `FontPicker::forget_child`): clear the realized `Tree`'s id when the
        // arena drops its slot (the wrapper owns at most one child), so a
        // post-remove `children()` readback no longer emits the stale id.
        self.tree.forget(id);
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        // PRE-drain: publish the inner `Tree`'s configured `AxRole::Tree` node.
        // `Tree` has an inherent consuming builder named like the trait method
        // (shadows the trait method by name) — call the `Widget` trait method
        // explicitly so the opt-in `AxRole::Tree` node publishes. POST-drain: the
        // arena-resident `Tree` publishes its OWN AT node via the arena walk; this
        // wrapper publishes nothing (mirrors `FontPicker::accessibility`).
        self.tree.pending().and_then(Widget::accessibility)
    }
}

#[cfg(test)]
mod selection_bridge_tests {
    use super::*;
    use openapp_signals::{SignalRuntime, SignalScope};
    use std::cell::Cell;

    #[test]
    fn selection_bridge_changes_once_and_retires_on_rebuild_and_drop() {
        crate::test_worker::on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let directory = tempfile::tempdir().expect("fixture directory");
                let root = directory.path().to_path_buf();
                let picker = InlineFilePicker::new(root.clone());
                // The public getters are read-only; this in-module test holds the
                // owning cells to stand in for an external write.
                let selected = picker.selected.clone();
                let status = picker.selection_status.clone();
                let deliveries = Rc::new(Cell::new(0usize));
                let _observer = {
                    let selected = selected.clone();
                    let deliveries = Rc::clone(&deliveries);
                    guarded_effect(move || {
                        let _ = selected.get();
                        deliveries.set(deliveries.get() + 1);
                    })
                };
                SignalRuntime::flush();
                let baseline = deliveries.get();
                status.set(SelectionStatus::Vanished);
                picker
                    .selected_id
                    .update_if_changed(|selection| selection.select_only(ROOT_ID));
                SignalRuntime::flush();
                assert_eq!(selected.peek(), root);
                assert_eq!(status.peek(), SelectionStatus::Valid);
                assert_eq!(deliveries.get(), baseline + 1);
                picker.bridge_selection();
                picker.bridge_selection();
                SignalRuntime::flush();
                assert_eq!(
                    deliveries.get(),
                    baseline + 1,
                    "pending bridge and idle settlement must not repeat a delivery"
                );

                let retired_selection = picker.selected_id.clone();
                let retired_nodes = Rc::downgrade(&picker.nodes);
                let picker = picker.show_hidden(true);
                SignalRuntime::flush();
                assert!(
                    retired_nodes.upgrade().is_none(),
                    "rebuild must release the old model and observer captures"
                );
                let manual = root.join("externally-selected");
                selected.set(manual.clone());
                SignalRuntime::flush();
                let after_manual = deliveries.get();
                retired_selection.update_if_changed(|selection| selection.clear());
                SignalRuntime::flush();
                retired_selection.update_if_changed(|selection| selection.select_only(ROOT_ID));
                SignalRuntime::flush();
                assert_eq!(
                    selected.peek(),
                    manual,
                    "old model writes must not reach the rebuilt picker"
                );
                assert_eq!(deliveries.get(), after_manual);
                picker
                    .selected_id
                    .update_if_changed(|selection| selection.select_only(ROOT_ID));
                SignalRuntime::flush();
                assert_eq!(
                    selected.peek(),
                    root,
                    "the new model must own a live observer"
                );
                assert_eq!(deliveries.get(), after_manual + 1);

                let retired_selection = picker.selected_id.clone();
                let retired_nodes = Rc::downgrade(&picker.nodes);
                drop(picker);
                assert!(
                    retired_nodes.upgrade().is_none(),
                    "drop must release the observer captures"
                );
                selected.set(manual.clone());
                SignalRuntime::flush();
                let after_drop = deliveries.get();
                retired_selection.update_if_changed(|selection| selection.clear());
                SignalRuntime::flush();
                retired_selection.update_if_changed(|selection| selection.select_only(ROOT_ID));
                SignalRuntime::flush();
                assert_eq!(selected.peek(), manual);
                assert_eq!(
                    deliveries.get(),
                    after_drop,
                    "a dropped picker must never deliver selection"
                );
            });
        });
    }
}
