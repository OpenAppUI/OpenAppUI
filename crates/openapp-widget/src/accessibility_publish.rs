//! AccessKit incremental publishing.
//!
//! This module is the production AccessKit publish step. It implements:
//!
//! - [`WindowAxState`] — per-window AccessKit publishing state
//!   (`ax_dirty_set`, `ax_published_nodes`, `ax_dropped_this_frame`,
//!   `focus_changed_this_frame`).
//! - [`publish_ax_incremental`] — step-10 publish entry point that
//!   walks `ax_dirty_set` and emits one node per dirty widget. The
//!   diagnostic-compatible signature (`(&mut WindowAxState) → TreeUpdate`)
//!   produces placeholder `GenericContainer` nodes; the production
//!   shape uses [`publish_ax_incremental_with_lookup`] with an
//!   `(WidgetId) → Option<AccessibilityNode>` resolver that the
//!   per-window `Runtime` step-10 wiring supplies (the arena lookup +
//!   `Widget::accessibility()` call).
//! - [`publish_ax_incremental_with_lookup`] — the production shape;
//!   takes a closure resolving each `WidgetId` to its current
//!   `AccessibilityNode` (the `Widget::accessibility()` result via the
//!   arena). Returns a `TreeUpdate` populated with `(NodeId, Node)`
//!   tuples plus removal-signalling for widgets returning `None` or
//!   dropped via the slotmap drop-handler.
//! - `ax_node_to_accesskit` — openapp-a11y's translator, reached through
//!   its workspace-only `__private` seam (the canonical translator).
//! - [`ActionRequestRouter`] / [`register_action_handler`] /
//!   [`drain_pending_actions`] — channel-poll seam for AT-thread
//!   `accesskit::ActionRequest` callbacks. The AT thread invokes a
//!   registered closure that non-blocking-sends through an
//!   `std::sync::mpsc` channel; the main thread drains via
//!   [`drain_pending_actions`] once per frame.
//!
//! # The AccessKit `TreeUpdate` shape
//!
//! Two facts of the `accesskit` API (the crate's pin; see `Cargo.toml`)
//! shape this module:
//!
//! - `TreeUpdate` does NOT derive `Default` (its `focus: NodeId` field
//!   is required + has no default). Constructors must supply
//!   `focus: NodeId` explicitly. This module's body uses a placeholder
//!   focus `NodeId(0)` when no widget is focused — the publish-step
//!   site updates `update.focus` to the focused widget's `NodeId`
//!   when `focus_changed_this_frame` is set.
//! - `TreeUpdate` has NO `removed_node_ids` field — removals are
//!   signalled by **parent re-parenting** (the parent's `children`
//!   list excludes the removed `NodeId`) and the per-window
//!   [`WindowAxState::ax_dropped_this_frame`] tracker is canonical. This
//!   module drains `ax_dropped_this_frame` at the end of
//!   each publish so the runtime's step-10 wiring can compose the
//!   removal payload at the `accesskit_macos::Adapter::update_if_active`
//!   call site (which has access to the parent re-parent shape).
//!
//! # Channel-poll seam choice — `std::sync::mpsc`
//!
//! The AT-thread channel is `std::sync::mpsc::channel` (multi-producer
//! single-consumer, unbounded, non-blocking sends) because:
//!
//! 1. **Zero new dep.** Adding crossbeam to the workspace would
//!    propagate transitively through every `openapp-*` crate via
//!    `openapp-widget`'s dep graph. `std::sync::mpsc` ships with the
//!    standard library; no `Cargo.toml` churn.
//! 2. **`Send` only required on `Sender`.** The AT-thread closure is
//!    `Fn(ActionRequest) + Send + 'static` per
//!    [`register_action_handler`]'s bound; it captures `Sender<_>`
//!    (which is `Send` per `std::sync::mpsc::Sender`'s `Send` impl).
//!    The main-thread `Receiver` is NOT shared across threads —
//!    [`drain_pending_actions`] takes `&ActionRequestRouter` and runs
//!    on the main thread.
//! 3. **Latency budget headroom.** The "≤100µs p99" send budget
//!    has comfortable headroom over the `std::sync::mpsc` overhead
//!    (~1-2µs send / receive). A diagnostic test enforces the budget;
//!    if a future regression shows mpsc contention spiking, swapping
//!    to crossbeam is a localized 5-line change (the channel
//!    construction in [`register_action_handler`] is the only call
//!    site of the channel-impl primitives).
//! 4. **Sync impl for fanout.** `std::sync::mpsc::Sender<T>` is
//!    `Sync` + `Clone`, so the diagnostic's `Arc<ActionRequestRouter>`
//!    pattern works without an interior `Mutex`. The clone-into-each-
//!    spawned-thread pattern is the canonical mpsc multi-producer
//!    shape.
//!
//! # Foreign-type discipline
//!
//! `accesskit::*` types (`NodeId`, `Node`, `TreeUpdate`, `ActionRequest`)
//! appear in this module's public surface. AccessKit is on the
//! "Allowed public exports" allowlist — re-exported from `openapp-a11y`
//! as part of the intentional surface. `openapp-widget`
//! depends on `accesskit` directly so this module can name the types
//! without a re-export round-trip.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

// The translators are workspace plumbing in openapp-a11y now (A4): its
// `__private` seam, not its public surface.
use openapp_a11y::__private::{
    ax_node_to_accesskit as ax_node_to_accesskit_a11y, ax_text_run_to_accesskit,
};

use openapp_a11y::{AxItemCollection, AxTextContent};

use crate::ax_wire::AxActionRequest;
#[cfg(any(test, feature = "__test-support"))]
use crate::ax_wire::AxTreeUpdate;
mod headings;
pub(crate) mod text_surfaces;
pub use text_surfaces::AxTextOwner;
use text_surfaces::{TextSurfaceAllocator, TextSurfaceState};
type HeadingNodeMaps = HashMap<WidgetId, HashMap<u64, accesskit::NodeId>>;

use crate::AccessibilityNode;
use crate::WidgetId;

#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    /// Witness instrument — the number of synthetic
    /// `Role::TextRun` accesskit nodes [`attach_text_runs`] has BUILT (via
    /// [`ax_text_run_to_accesskit`]) and emitted into the incremental
    /// `TreeUpdate` since the last
    /// [`crate::test_support::ax_text_run_node_builds_for_test`] reset. The
    /// hotspot (`attach_text_runs` 14% + `ax_text_run_to_accesskit` 11% of the
    /// keystroke frame at book scale): before the per-run version gate every
    /// incremental publish rebuilt one node PER DOCUMENT BLOCK, so an
    /// active-VoiceOver keystroke re-attached the whole document's text runs;
    /// with the gate a run whose emitted content is unchanged since the last
    /// publish keeps its prior node (structure preserved via `push_child`), so
    /// only the CHANGED runs are rebuilt.
    static AX_TEXT_RUN_NODE_BUILDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Bump the text-run-node-build witness counter (compiled out unless the
/// `__test-support` feature — or a `cfg(test)` build — is active).
#[inline(always)]
fn note_text_run_node_build() {
    #[cfg(any(test, feature = "__test-support"))]
    AX_TEXT_RUN_NODE_BUILDS.with(|c| c.set(c.get() + 1));
}

/// Read-and-reset the text-run-node-build counter. Exposed to tests via
/// [`crate::test_support::ax_text_run_node_builds_for_test`].
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn ax_text_run_node_builds_take() -> u64 {
    AX_TEXT_RUN_NODE_BUILDS.with(|c| c.replace(0))
}

/// Per-window AccessKit publishing state.
///
/// All four fields are `pub` so:
///
/// 1. The diagnostic tests can construct +
///    manipulate state directly (the diagnostics seed `ax_dirty_set` /
///    `ax_published_nodes` / `ax_dropped_this_frame` via struct-literal
///    syntax).
/// 2. The per-window `Runtime` (in `crate::runtime`) holds an
///    `ax_state: WindowAxState` field; step-10 reads `ax_dirty_set` +
///    `ax_published_nodes` + `ax_dropped_this_frame` directly and the
///    step-4 dirty propagation pushes WidgetIds into `ax_dirty_set`.
///
/// # Fields
///
/// - [`ax_dirty_set`] — `HashSet<WidgetId>` accumulated during step 4
///   (dirty propagation). Drained by
///   [`publish_ax_incremental`] / [`publish_ax_incremental_with_lookup`].
///
/// - [`ax_published_nodes`] — `HashMap<WidgetId, accesskit::NodeId>`
///   tracking the AccessKit `NodeId` allocated to each widget whose
///   `accessibility()` returned `Some(_)` last frame.
///   Insertions happen in `publish_ax_incremental_with_lookup`
///   via the `or_insert_with(fresh_ak_node_id)` arm; removals happen
///   when `accessibility()` returns `None` or when the widget is
///   dropped from the slotmap arena.
///
/// - [`ax_dropped_this_frame`] — `Vec<accesskit::NodeId>` accumulated
///   by the slotmap drop-handler when a widget is removed from the
///   arena mid-frame. Drained at the end of
///   each publish step.
///
/// - [`focus_changed_this_frame`] — `bool` set by the focus-transition
///   code path. Read + cleared by the
///   publish step.
///
/// [`ax_dirty_set`]: WindowAxState::ax_dirty_set
/// [`ax_published_nodes`]: WindowAxState::ax_published_nodes
/// [`ax_dropped_this_frame`]: WindowAxState::ax_dropped_this_frame
/// [`focus_changed_this_frame`]: WindowAxState::focus_changed_this_frame
///
/// NOTE: [`Default`] deliberately delegates to [`Self::new`] rather than
/// `#[derive(Default)]`. A derived `Default` would zero-init the
/// synthetic-child allocators, so the FIRST
/// synthesized child `NodeId` would be `NodeId(0)` — which is
/// [`AX_WINDOW_ROOT_NODE_ID`], the reserved window-root id. Colliding a
/// minted child id with the root corrupts the published tree. `new()` seeds
/// the allocators at their reserved bases, so `Default` must mirror it.
pub struct WindowAxState {
    /// The set of widgets whose `accessibility_dirty: Cell<bool>` was
    /// set this frame.
    pub(crate) ax_dirty_set: HashSet<WidgetId>,
    /// smoke-round-7 — scroll-settle countdown (frames). The
    /// scroll-republish arm RE-ARMS this on every viewport offset write;
    /// the tick's post-forward arm decrements it and, on reaching zero,
    /// triggers ONE `notify_layout_changed` (the focused-element re-read)
    /// per scroll gesture. Round 5's per-frame boolean posted a
    /// view-level notification on EVERY scroll frame — at 60Hz that
    /// spammed VoiceOver into ignoring the signal instead of re-reading
    /// the moved element's frame.
    pub(crate) ax_scroll_settle_frames: u8,

    /// The map from `WidgetId` to the AccessKit `NodeId` allocated to
    /// that widget's last successful `accessibility()` publish.
    pub(crate) ax_published_nodes: HashMap<WidgetId, accesskit::NodeId>,

    /// **#05 — the AX child→parent reverse edge.** Maps each
    /// AX-publishing child `WidgetId` to the `WidgetId` of the parent
    /// whose published node last listed it as a child. Stamped by
    /// [`publish_ax_incremental_with_lookup`] every time it pushes a
    /// child NodeId onto a parent's node (the same loop that builds the
    /// parent→child links), and consumed by `Runtime::remove_widget_now`
    /// + the publish-time eviction arm to discover the SURVIVING parent
    /// that must be re-published when a child unmounts.
    ///
    /// accesskit 0.24 has no `removed_node_ids` channel: removal of a
    /// node is signalled ONLY by its parent re-publishing its children
    /// list without the dead child. This reverse edge is the
    /// authoritative record of that parentage — it survives the live
    /// re-render that clears the parent's `children()` BEFORE the
    /// deferred teardown runs, which neither the layout-level
    /// `arena.parent_of` (empty on raw-`insert` trees) nor a live-
    /// children scan can recover.
    pub(crate) ax_parent_of: HashMap<WidgetId, WidgetId>,

    /// The list of AccessKit `NodeId`s whose backing widgets were
    /// dropped from the arena mid-frame.
    pub(crate) ax_dropped_this_frame: Vec<accesskit::NodeId>,

    /// Set by the focus-transition code path when the window's
    /// focused widget changes.
    pub(crate) focus_changed_this_frame: bool,

    /// CodeArea seam #5 (full-a11y leg) — STABLE synthetic NodeIds for the
    /// `Role::TextRun` children of each text-publishing widget
    /// (`Widget::accessibility_text`), one id per run index. Stable across
    /// publishes (unlike overlay ids) so an already-active AT client's
    /// cursor/selection state survives a re-publish; allocated from
    /// [`TEXT_RUN_NODE_ID_BASE`] by [`Self::next_text_run_node_id`]. Runs
    /// beyond a shrunk run count are pushed to
    /// [`Self::ax_dropped_this_frame`] and removed here (the removal
    /// SIGNAL is the parent's re-published children list, per the
    /// accesskit-0.24 model).
    pub(crate) ax_text_run_nodes: HashMap<WidgetId, Vec<accesskit::NodeId>>,

    /// Stable semantic wrappers over the SAME TextRun IDs, sharing the text
    /// allocator and dropped with their owning widget.
    pub(crate) ax_text_heading_nodes: HashMap<WidgetId, HashMap<u64, accesskit::NodeId>>,

    /// Monotone allocator for [`Self::ax_text_run_nodes`] — starts at
    /// [`TEXT_RUN_NODE_ID_BASE`], never reused (u64 headroom makes
    /// exhaustion unreachable in practice).
    pub(crate) next_text_run_node_id: u64,

    /// Reverse edge for the INBOUND leg (Section 508 502.3.11–13 — AT-driven
    /// selection): run NodeId → (owning widget, run index). An
    /// `Action::SetTextSelection`'s `TextPosition`s reference run node
    /// ids; the runtime resolves them here back to the widget and hands
    /// `(run, character)` positions to
    /// `Widget::set_accessibility_text_selection`. Maintained by
    /// [`attach_text_runs`] (mint) and every drop site.
    pub(crate) ax_text_run_owner: HashMap<accesskit::NodeId, (AxTextOwner, usize)>,
    pub(crate) ax_text_surfaces: TextSurfaceState,

    /// **The incremental text-run RE-ATTACH gate.** Last
    /// [`TextRunEmitKey`] the incremental publisher EMITTED for each synthetic
    /// run NodeId. On the next incremental publish, a run whose recomputed key
    /// equals the stored value keeps its prior `accesskit` node —
    /// `attach_text_runs` skips the [`ax_text_run_to_accesskit`] rebuild + the
    /// `TreeUpdate` re-emit (the parent still lists the id, so the node is
    /// retained, not orphaned).
    ///
    /// **The key is NOT the producer version alone.** The emitted
    /// node's absolute `bounds` and scaled `character_positions` /
    /// `character_widths` are finished at PUBLISH time (in [`attach_text_runs`])
    /// from `scale` + the widget's window-mapped `parent_bounds` ORIGIN — inputs
    /// the producer (`accessibility_text()`) structurally cannot see, so
    /// [`openapp_a11y::AxTextRun::version`] folds neither. Skipping on the
    /// version alone would strand a stale-geometry node in the AT client on a
    /// backing-scale (Retina↔non-Retina) change or a widget window-origin move
    /// (outer scroll / sibling resize re-mapping the box) — the run's version is
    /// unchanged, but its emitted bounds/positions moved. The key therefore
    /// folds `scale` + the `parent_bounds` origin alongside the version, so a
    /// publish that moves either re-emits the run at the fresh geometry.
    ///
    /// Only touched on the INCREMENTAL path; the full-tree activation snapshot
    /// passes `None` (it must emit every node self-contained). CLEARED on every
    /// full rebuild (see `Runtime::publish_full_ax_tree`) so a content-revert
    /// straddling an activation can never leave a stale skip. A run whose
    /// version is `None` (non-opted-in producer) is never stored and never
    /// skipped — pre-P4 always-rebuild behavior.
    pub(crate) ax_text_run_versions: HashMap<accesskit::NodeId, TextRunEmitKey>,

    /// **container-item-nodes (a11y-airtight)** — STABLE synthetic NodeIds for
    /// the materialized per-item children of each collection-publishing widget
    /// (`Widget::accessibility_items`), keyed by `(owning widget, item key)`.
    /// The `key` is the producer's STABLE per-item identity (NOT the window
    /// index), so an item that survives a scroll keeps its NodeId (the AT's
    /// cursor / selection state survives) while an item whose key disappears
    /// from the materialized window is evicted (its id pushed to
    /// [`Self::ax_dropped_this_frame`]; the container's re-published children
    /// list is the accesskit-0.37 removal signal). Allocated from
    /// [`ITEM_NODE_ID_BASE`] by the item allocator.
    pub(crate) ax_item_nodes: HashMap<(WidgetId, u64), accesskit::NodeId>,

    /// Monotone allocator for [`Self::ax_item_nodes`] — starts at
    /// [`ITEM_NODE_ID_BASE`], never reused (u64 headroom makes exhaustion
    /// unreachable).
    pub(crate) next_item_node_id: u64,

    /// Reverse edge for the INBOUND item leg: item NodeId → `(owning widget,
    /// item key)`. An `Action::Click` / `Action::ScrollIntoView` targeting an
    /// item NodeId is resolved here back to the widget + the STABLE key it
    /// published, and handed to `Widget::accessibility_item_action` (mirrors
    /// [`Self::ax_text_run_owner`] for the text leg). Maintained by
    /// [`attach_items`] (mint / re-stamp) and every eviction site.
    pub(crate) ax_item_owner: HashMap<accesskit::NodeId, (WidgetId, u64)>,

    /// Each item-publishing widget's [`openapp_a11y::AxItemCollection::focus`]
    /// as last published: the item that holds its keyboard position (a
    /// `Text`'s focused link run). The tree's focus names that item's node
    /// while the widget has GUI focus ([`item_focus`]); recorded by both
    /// publish paths beside [`attach_items`].
    pub(crate) ax_item_focus: HashMap<WidgetId, u64>,

    /// **Grid item nodes** — STABLE synthetic NodeIds for the
    /// nested Grid → Row → Cell descendants each grid-hosting widget publishes
    /// (`Widget::accessibility_grids`), keyed by `(owning widget,`
    /// [`GridNodeKey`]`)` — the grid container, every row, and every cell
    /// have a STABLE identity (a cell its producer's `AxItem::key`)
    /// across a structure op (a row insert leaves the
    /// surviving rows' NodeIds intact; a deleted row's descendant ids are
    /// evicted to [`Self::ax_dropped_this_frame`], the container's re-published
    /// children list being the removal signal — the SAME discipline as
    /// [`Self::ax_item_nodes`]). Allocated from [`GRID_NODE_ID_BASE`] by the
    /// grid allocator; that base is disjoint from every other minted range.
    pub(crate) ax_grid_nodes: HashMap<(WidgetId, GridNodeKey), accesskit::NodeId>,

    /// Monotone allocator for [`Self::ax_grid_nodes`] — starts at
    /// [`GRID_NODE_ID_BASE`], never reused (u64 headroom makes exhaustion
    /// unreachable). Mirrors [`Self::next_item_node_id`].
    pub(crate) next_grid_node_id: u64,
}

impl std::fmt::Debug for WindowAxState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowAxState")
            .field("ax_dirty_set", &self.ax_dirty_set)
            .field("ax_published_nodes", &self.ax_published_nodes)
            .field("ax_parent_of", &self.ax_parent_of)
            .field("ax_dropped_this_frame", &self.ax_dropped_this_frame)
            .field("focus_changed_this_frame", &self.focus_changed_this_frame)
            .field("ax_text_run_nodes", &self.ax_text_run_nodes)
            .field("ax_text_heading_nodes", &self.ax_text_heading_nodes)
            .field("next_text_run_node_id", &self.next_text_run_node_id)
            .field("ax_text_run_owner", &self.ax_text_run_owner)
            .field("ax_text_run_versions", &self.ax_text_run_versions)
            .field("ax_item_nodes", &self.ax_item_nodes)
            .field("next_item_node_id", &self.next_item_node_id)
            .field("ax_item_owner", &self.ax_item_owner)
            .field("ax_item_focus", &self.ax_item_focus)
            .field("ax_grid_nodes", &self.ax_grid_nodes)
            .field("next_grid_node_id", &self.next_grid_node_id)
            .finish()
    }
}

/// **CodeArea seam #5 — reserved NodeId range for synthetic `TextRun`
/// children.**
///
/// Text-run nodes occupy `[TEXT_RUN_NODE_ID_BASE, 2^63)`
/// (`[2^62, 2^63)`): disjoint from widget-derived ids (raw slotmap
/// `WidgetId`s never set the top two bits in practice) and from the window
/// root (`NodeId(0)`).
/// These are STABLE per `(widget, run index)` — see
/// [`WindowAxState::ax_text_run_nodes`].
const TEXT_RUN_NODE_ID_BASE: u64 = 1u64 << 62;

/// **container-item-nodes (a11y-airtight) — reserved NodeId range for synthetic
/// per-item collection children.**
///
/// Item nodes occupy the TOP-two-bits-set quarter `[(1<<63)|(1<<62), u64::MAX]`
/// (`[3·2^62, u64::MAX]`). This is disjoint IN PRACTICE from every other minted
/// range: widget-derived ids clear the top two bits (`[1, 2^62)`); text-run ids
/// set only bit 62 (counter from `2^62`, never advancing the `2^61` steps into
/// this quarter); overlay ids set only bit 63 (counter from `2^63`, likewise
/// never advancing the `2^62` steps to `3·2^62`); the window root is `NodeId(0)`.
/// Unlike text-run ids (stable per `(widget, run index)`) these are stable per
/// `(widget, item key)` — the STABLE per-item identity, not the window index
/// (the toast lesson). See [`WindowAxState::ax_item_nodes`].
const ITEM_NODE_ID_BASE: u64 = (1u64 << 63) | (1u64 << 62);

/// **Grid item nodes — reserved NodeId range for synthetic
/// nested Grid → Row → Cell descendants.**
///
/// Grid nodes are minted from `[GRID_NODE_ID_BASE, ITEM_NODE_ID_BASE)` =
/// `[2^63 + 2^61, 3·2^62)` — a slice INSIDE the overlay quadrant (bit 63 set,
/// bit 62 clear) that starts `2^61` above the overlay counter base and ends at
/// the item-node base. It is disjoint IN PRACTICE from every other range:
/// widget-derived ids clear the top two bits; text-run ids set only bit 62;
/// overlay ids set only bit 63 and count up from `2^63` (never advancing the
/// `2^61` steps to this base); item ids set both top bits (base `3·2^62`,
/// above this range's ceiling); the window root is `NodeId(0)`. Stable per
/// `(widget,` [`GridNodeKey`]`)` — see [`WindowAxState::ax_grid_nodes`].
const GRID_NODE_ID_BASE: u64 = (1u64 << 63) | (1u64 << 61);

/// **The STABLE per-widget identity of a grid descendant** (see
/// [`WindowAxState::ax_grid_nodes`]): the grid container by its producer's
/// grid key, a row by its producer's [`openapp_a11y::AxGridRow::key`], and a CELL by its producer's
/// [`openapp_a11y::AxItem::key`] — the documented per-`(row, col)` key
/// ([`openapp_a11y::AxGridRow::cells`]), so a cell keeps its node for as long
/// as its key lives, through a scroll that moves it to another visible slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GridNodeKey {
    /// The grid container: the producer's grid key.
    Grid(u64),
    /// A row: the grid key and the producer's row key
    /// ([`openapp_a11y::AxGridRow::key`]).
    Row(u64, u64),
    /// A cell: the grid key and the cell's `AxItem::key`.
    Cell(u64, u64),
}

/// Expand a widget's [`AxTextContent`] into synthetic `Role::TextRun`
/// child nodes + the parent's `text_selection`.
///
/// - Mints/reuses STABLE run ids from `run_ids`/`next_id` (per widget, per
///   run index); a shrunk run count pushes the excess ids to `dropped`
///   (the actual removal signal is `parent`'s children list, re-published
///   by the caller with only the surviving runs pushed).
/// - Pushes run children onto `parent` FIRST (before real widget
///   children) — the children list is reading order and the text IS the
///   content.
/// - Maps the selection endpoints to `accesskit::TextPosition`s
///   referencing the run ids (positions must reference `Role::TextRun`
///   nodes, never the parent). Endpoints with out-of-range run indices
///   drop the selection (a malformed selection would panic the consumer;
///   no selection degrades to "no caret reported").
/// The stable run-id allocator handles threaded from [`WindowAxState`]
/// into the full-tree builder (see
/// [`build_full_ax_tree_with_lookup_and_text`]).
pub struct TextRunAllocator<'a> {
    /// [`WindowAxState::ax_text_run_nodes`].
    pub(crate) map: &'a mut HashMap<WidgetId, Vec<accesskit::NodeId>>,
    /// [`WindowAxState::next_text_run_node_id`].
    pub(crate) next: &'a mut u64,
    /// [`WindowAxState::ax_text_run_owner`].
    pub(crate) owner: &'a mut HashMap<accesskit::NodeId, (AxTextOwner, usize)>,
}

/// **container-item-nodes (a11y-airtight)** — the STABLE item-id allocator the
/// publish engine threads into [`attach_items`] (both builders), mirroring
/// [`TextRunAllocator`]. The activation full-tree builder must mint the SAME
/// per-`(widget, key)` ids the incremental publisher targets afterwards, or the
/// first post-activation republish would re-parent every item and reset the
/// AT's reading cursor.
pub struct ItemAllocator<'a> {
    /// [`WindowAxState::ax_item_nodes`].
    pub(crate) map: &'a mut HashMap<(WidgetId, u64), accesskit::NodeId>,
    /// [`WindowAxState::next_item_node_id`].
    pub(crate) next: &'a mut u64,
    /// [`WindowAxState::ax_item_owner`].
    pub(crate) owner: &'a mut HashMap<accesskit::NodeId, (WidgetId, u64)>,
    /// [`WindowAxState::ax_item_focus`].
    pub(crate) focus: &'a mut HashMap<WidgetId, u64>,
}

/// Record `widget`'s published item focus (or its absence) in `map`.
fn record_item_focus(map: &mut HashMap<WidgetId, u64>, widget: WidgetId, focus: Option<u64>) {
    match focus {
        Some(key) => {
            map.insert(widget, key);
        }
        None => {
            map.remove(&widget);
        }
    }
}

/// The node of the item that holds `widget`'s keyboard position, when it
/// published one that is live in the tree.
fn item_focus(
    focus: &HashMap<WidgetId, u64>,
    nodes: &HashMap<(WidgetId, u64), accesskit::NodeId>,
    grids: Option<&HashMap<(WidgetId, GridNodeKey), accesskit::NodeId>>,
    widget: WidgetId,
) -> Option<accesskit::NodeId> {
    collection_item_node(nodes, grids, widget, *focus.get(&widget)?)
}

fn collection_item_node(
    nodes: &HashMap<(WidgetId, u64), accesskit::NodeId>,
    grids: Option<&HashMap<(WidgetId, GridNodeKey), accesskit::NodeId>>,
    widget: WidgetId,
    key: u64,
) -> Option<accesskit::NodeId> {
    if let Some(id) = nodes.get(&(widget, key)) {
        return Some(*id);
    }
    let mut matches = grids?.iter().filter_map(|((owner, kind), id)| {
        matches!(kind, GridNodeKey::Cell(_, cell) if *owner == widget && *cell == key)
            .then_some(*id)
    });
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

/// **The SINGLE synthetic-child geometry composition** — map a WIDGET-LOCAL
/// logical rect `[x, y, w, h]` into the physical-px, window-relative
/// `accesskit::Rect` a synthetic child node publishes as its `bounds`.
///
/// `parent_bounds` is the OWNING widget's already-window-mapped, already-scaled
/// box (what the publishers' `bounds_of` closure returns — see
/// [`attach_bounds`]), so the child's local offset only needs the `× scale`
/// fold before being added to the parent's origin. Both synthetic-child
/// families compose through here — [`openapp_a11y::AxTextRun::bounds`] (per
/// visual line) and [`openapp_a11y::AxItem::rect`] (per collection row) — so
/// their geometry can never drift apart. `None` in EITHER input yields `None`:
/// a boundless parent cannot
/// anchor a child, and a producer that computed no local rect gets the
/// documented frameless degradation.
fn compose_local_rect(
    parent_bounds: Option<accesskit::Rect>,
    local: Option<[f32; 4]>,
    scale: f64,
) -> Option<accesskit::Rect> {
    let (pb, [x, y, w, h]) = (parent_bounds?, local?);
    Some(accesskit::Rect {
        x0: pb.x0 + x as f64 * scale,
        y0: pb.y0 + y as f64 * scale,
        x1: pb.x0 + (x + w) as f64 * scale,
        y1: pb.y0 + (y + h) as f64 * scale,
    })
}

/// The full skip key for one text-run node.
///
/// A skip is sound only when EVERY input to the emitted `accesskit` node is
/// unchanged. The producer's [`openapp_a11y::AxTextRun::version`] folds every
/// widget-LOCAL input (text + local run geometry), but the node's absolute
/// `bounds` and scaled `character_positions` / `character_widths` are finished
/// at publish time from the OS backing `scale` and the widget's window-mapped
/// `parent_bounds` ORIGIN (see [`compose_local_rect`] + the `* scale` legs in
/// [`attach_text_runs`]) — inputs the producer cannot see. The key folds those
/// two publish-time inputs alongside the version so a publish that changes
/// either (a DPI / backing-scale change, or a widget window-origin move) is
/// NOT skipped: the run re-emits at the fresh geometry.
///
/// `parent_origin_bits` is `None` when `parent_bounds` is `None` (a boundless
/// parent → no bounds set — distinct from an origin AT the raw-bit zero), so a
/// parent flipping between boundless and located also breaks the skip.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TextRunEmitKey {
    /// The producer-supplied [`openapp_a11y::AxTextRun::version`] — folds text +
    /// widget-local run geometry. Only present-version runs reach this key
    /// (a `None`-version run is never stored, never skipped).
    version: u64,
    /// `scale.to_bits()` — the publish-time backing scale the node's geometry
    /// legs were scaled by. A DPI change moves this even when `version` holds.
    scale_bits: u64,
    /// `parent_bounds` origin as `(x0.to_bits(), y0.to_bits())`, or `None` when
    /// the widget had no window-mapped box. `compose_local_rect` anchors the
    /// run's absolute rect at this origin, so a window-origin move (outer
    /// scroll / sibling resize) moves it even when `version` holds.
    parent_origin_bits: Option<(u64, u64)>,
    /// The run's direction and its two line links
    /// (`previous_on_line` from its own `continues_line`, `next_on_line` from
    /// the NEXT run's). The links depend on the neighbour, which the producer's
    /// own `version` does not fold, so the engine folds them here.
    line_shape: (openapp_a11y::AxTextDirection, bool, bool),
    geometry_shape: (bool, bool, bool),
}

/// The incremental re-attach gate handed to
/// [`attach_text_runs`]. `Some(store)` is the window's persistent
/// [`WindowAxState::ax_text_run_versions`]: a run whose recomputed
/// [`TextRunEmitKey`] equals the value the store holds for its NodeId keeps its
/// previously-emitted node (the rebuild + `TreeUpdate` re-emit are skipped;
/// structure is preserved because the parent still lists the id). `None` is the
/// FULL-tree activation path, which must emit every node self-contained and
/// therefore never skips.
type RunVersionGate<'a> = Option<&'a mut HashMap<accesskit::NodeId, TextRunEmitKey>>;

#[allow(clippy::too_many_arguments)]
fn attach_text_runs<A>(
    parent: &mut accesskit::Node,
    content: &AxTextContent,
    source: AxTextOwner,
    parent_bounds: Option<accesskit::Rect>,
    scale: f64,
    ids: &mut Vec<accesskit::NodeId>,
    next_id: &mut u64,
    owner: &mut HashMap<accesskit::NodeId, (AxTextOwner, usize)>,
    dropped: &mut Vec<accesskit::NodeId>,
    nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
    mut versions: RunVersionGate<'_>,
    heading_data: &[openapp_a11y::AxTextHeading],
    heading_ids: &mut HashMap<u64, accesskit::NodeId>,
    run_actions: &mut A,
) where
    A: FnMut(u64) -> crate::AxActionDeclarations,
{
    if ids.len() > content.runs.len() {
        for id in ids.drain(content.runs.len()..) {
            owner.remove(&id);
            // Card P4 — a shrunk run sheds its cached emit-version too, so a
            // later run that re-mints this NodeId (ids are a monotone allocator,
            // so this is not possible today, but the map must not leak either
            // way) never inherits a stale skip.
            if let Some(store) = versions.as_deref_mut() {
                store.remove(&id);
            }
            dropped.push(id);
        }
    }
    while ids.len() < content.runs.len() {
        let id = accesskit::NodeId(*next_id);
        *next_id += 1;
        owner.insert(id, (source, ids.len()));
        ids.push(id);
    }
    // P4.fix1 — the publish-time geometry inputs are loop-invariant (the same
    // `scale` + widget `parent_bounds` anchor every run), so fold them into the
    // skip key ONCE. A run is skipped only when its producer version AND both of
    // these match what we last emitted; a DPI change (moves `scale_bits`) or a
    // widget window-origin move (moves `parent_origin_bits`) breaks the skip so
    // the run re-emits at the fresh geometry instead of stranding a stale node.
    let groups = headings::attach_groups(
        content,
        heading_data,
        ids,
        heading_ids,
        next_id,
        parent_bounds,
        scale,
        dropped,
        nodes,
    );
    let mut group_index = 0;
    let scale_bits = scale.to_bits();
    let parent_origin_bits = parent_bounds.map(|pb| (pb.x0.to_bits(), pb.y0.to_bits()));
    for (i, (run, id)) in content.runs.iter().zip(ids.iter()).enumerate() {
        // Re-stamp the owner edge every publish (cheap; heals a map that
        // predates a widget re-keying its runs). Runs for EVERY run
        // regardless of the skip below — the inbound `SetTextSelection`
        // routing must resolve any run id, not just re-emitted ones.
        owner.insert(*id, (source, i));
        // Structure: the parent lists EVERY child id every publish (the
        // accesskit children-list is the retention signal). A skipped run
        // is therefore kept, not orphaned.
        while groups
            .get(group_index)
            .is_some_and(|(range, _)| i >= range.end)
        {
            group_index += 1;
        }
        if let Some((range, group)) = groups
            .get(group_index)
            .filter(|(range, _)| range.contains(&i))
        {
            if i == range.start {
                parent.push_child(*group);
            }
        } else {
            parent.push_child(*id);
        }
        // Card P4 (G76) — re-attach only what changed. When the producer
        // supplies a run version and the run's full emit key (version +
        // publish-time `scale` + `parent_bounds` origin) matches the key we
        // emitted last publish for this NodeId, the run's node is unchanged:
        // keep the consumer's existing node (skip the `ax_text_run_to_accesskit`
        // rebuild + the `TreeUpdate` re-emit). Only the INCREMENTAL path passes
        // a store; the full snapshot (`versions == None`) always emits.
        // Card `w5-141c` — the line chain: a run that continues the previous
        // run's line links back to it, and forward to the next run when that
        // one continues this line. One model line with a direction change is
        // then ONE line to the consumer (`is_line_start` reads
        // `previous_on_line`).
        let links_prev = run.continues_line && i > 0;
        let links_next = content.runs.get(i + 1).is_some_and(|n| n.continues_line);
        let emit_key = run
            .version
            .filter(|_| run.activation.is_none())
            .map(|version| TextRunEmitKey {
                version,
                scale_bits,
                parent_origin_bits,
                line_shape: (
                    openapp_a11y::__private::run_direction(run),
                    links_prev,
                    links_next,
                ),
                geometry_shape: (
                    run.bounds.is_some(),
                    run.character_positions.is_some(),
                    run.character_widths.is_some(),
                ),
            });
        if let (Some(store), Some(key)) = (versions.as_deref_mut(), emit_key) {
            if store.get(id) == Some(&key) {
                continue;
            }
        }
        note_text_run_node_build();
        let mut node = ax_text_run_to_accesskit(run);
        if let Some(key) = run.activation {
            run_actions(key).apply_to(&mut node);
        }
        if links_prev {
            node.set_previous_on_line(ids[i - 1]);
        }
        if links_next {
            node.set_next_on_line(ids[i + 1]);
        }
        // Geometry legs (AXBoundsForRange / magnifier caret tracking):
        // run `bounds` = widget window-physical rect + widget-local run
        // rect × scale (the shared [`compose_local_rect`] fold);
        // positions/widths scale into the SAME physical units (accesskit
        // measures them within the bounds rect).
        if let Some(rect) = compose_local_rect(parent_bounds, run.bounds, scale) {
            node.set_bounds(rect);
        }
        if let (Some(pos), Some(widths)) = (&run.character_positions, &run.character_widths) {
            node.set_character_positions(
                pos.iter().map(|p| p * scale as f32).collect::<Vec<f32>>(),
            );
            node.set_character_widths(
                widths
                    .iter()
                    .map(|w| w * scale as f32)
                    .collect::<Vec<f32>>(),
            );
        }
        nodes.push((*id, node));
        // Record the full emit key we just shipped so the next publish can skip
        // an unchanged re-emit. A `None`-version run (non-opted-in producer) is
        // never stored, so it never skips — pre-P4 always-rebuild behavior.
        if let (Some(store), Some(key)) = (versions.as_deref_mut(), emit_key) {
            store.insert(*id, key);
        }
    }
    if let Some((anchor, focus)) = &content.selection {
        let position = |p: &openapp_a11y::AxTextPosition| -> Option<accesskit::TextPosition> {
            let node = *ids.get(p.run)?;
            // Clamp the (producer-supplied) character index to a valid caret
            // slot for the run. Valid positions are `0..=character_lengths.len()`
            // (`len` == end-of-run). accesskit_consumer indexes
            // `character_lengths[..character_index]` UNCHECKED, so a value past
            // end panics its text engine (`Option::unwrap` on `None`) the moment
            // VoiceOver reads the selection — an AT-facing process crash. `ids`
            // is length-synced to `content.runs` above, so the run is present.
            let max_char = content.runs.get(p.run)?.character_lengths.len();
            Some(accesskit::TextPosition {
                node,
                character_index: p.character.min(max_char),
            })
        };
        if let (Some(a), Some(f)) = (position(anchor), position(focus)) {
            parent.set_text_selection(accesskit::TextSelection {
                anchor: a,
                focus: f,
            });
        }
    }
}

/// **container-item-nodes (a11y-airtight)** — expand a widget's
/// [`AxItemCollection`] into synthetic per-item `accesskit::Node` children +
/// the container's `size_of_set`.
///
/// - Stamps `size_of_set = collection.total` on the CONTAINER `parent` node so
///   an AT reports the honest full cardinality even when only a virtualized
///   window is materialized.
/// - For each materialized item: mints/reuses a STABLE NodeId keyed by
///   `(widget_id, item.key)` (the toast lesson — key on stable identity, not the
///   window index), translates `item.node` via [`ax_node_to_accesskit`] (which
///   also declares `Action::Click` for an activatable item role), STAMPS
///   raw AccessKit `position_in_set = item.position` and `size_of_set = collection.total`
///   on the item node (authoritative — derived from the absolute model index),
///   ATTACHES the item's `bounds` (see below), records the reverse owner edge
///   (item NodeId → `(widget, key)`) for inbound routing, pushes the item as a
///   child of `parent` (item order = children order), and emits
///   `(NodeId, Node)` into `nodes`.
/// - EVICTS every previously-minted id for THIS widget whose key is absent from
///   the current materialized window (scroll-out / removal): its id is removed
///   from the owner map and pushed to `dropped` (the container's re-published
///   children list — which omits it — is the accesskit-0.37 removal signal).
///
/// Item children are pushed AFTER any text-run children (a collection widget
/// carries one or the other in practice, but the ordering is defined). The
/// caller (both builders) re-invokes this on every republish of the parent, so
/// an item's position/size re-stamp stays current (the OVERWRITE discipline).
///
/// # Geometry — the item's own frame (NS-tier: frameless ⇒ unreachable)
///
/// [`openapp_a11y::AxItem::rect`] is a WIDGET-LOCAL logical rect;
/// `parent_bounds` is the container's already-window-mapped, already-scaled box
/// (the publishers' `bounds_of`). They compose through the SHARED
/// [`compose_local_rect`] fold — byte-identical to the text-run geometry leg —
/// into the item node's physical `bounds`. Without it every synthetic item is a
/// `NSRect::ZERO` element the macOS accessibility cursor SKIPS, Voice Control
/// cannot click and the magnifier cannot track (the live-VoiceOver finding: the
/// radio options were unreachable in Accessibility Inspector's cursor arrows).
///
/// **The item rect is CONTAINER-RELATIVE, exactly like a text run's**, and the
/// composed window rect comes out right whoever owns the scroll offset:
///
/// - a SELF-TRANSLATING virtualizer (`VirtualList` / `TableView` by default)
///   keeps a fixed container box and shifts its rows' local `y` by `−scroll`,
///   so a scroll DOES change every visible item's local rect and the
///   re-published items carry their moved frames;
/// - under `parent_offset_windowing` the wrapping `ScrollArea` owns the
///   translate, the CONTAINER's own window box carries the offset, and the
///   local item rects are scroll-INVARIANT.
///
/// Neither costs an extra publish: items are only ever (re-)emitted when their
/// container's node is emitted, which a scroll already triggers — the
/// O(visible-window) item fence (`cov_a11y_items_perf_fence`) is untouched.
#[allow(clippy::too_many_arguments)]
fn attach_items<A>(
    parent: &mut accesskit::Node,
    collection: &AxItemCollection,
    widget_id: WidgetId,
    parent_bounds: Option<accesskit::Rect>,
    scale: f64,
    item_nodes: &mut HashMap<(WidgetId, u64), accesskit::NodeId>,
    next_id: &mut u64,
    owner: &mut HashMap<accesskit::NodeId, (WidgetId, u64)>,
    dropped: &mut Vec<accesskit::NodeId>,
    nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
    actions_of: &mut A,
    owner_disabled: bool,
    item_children: &HashMap<u64, Vec<accesskit::NodeId>>,
) where
    A: FnMut(WidgetId, crate::AxActionTarget, &AccessibilityNode) -> crate::AxActionDeclarations,
{
    // The container advertises the honest full model size (accesskit
    // SizeOfSet), which a consumer reports even for a virtualized window.
    parent.set_size_of_set(collection.total);
    let mut seen: HashSet<u64> = HashSet::new();
    for item in &collection.items {
        seen.insert(item.key);
        let map_key = (widget_id, item.key);
        let node_id = *item_nodes.entry(map_key).or_insert_with(|| {
            let id = accesskit::NodeId(*next_id);
            *next_id += 1;
            id
        });
        // Re-stamp the owner edge every publish (cheap; heals a map that
        // predates a widget re-keying an item).
        owner.insert(node_id, (widget_id, item.key));
        let mut node = ax_node_to_accesskit_a11y(&item.node);
        let mut semantic = item.node.clone();
        semantic.state.disabled |= owner_disabled;
        actions_of(widget_id, crate::AxActionTarget::Item(item.key), &semantic).apply_to(&mut node);
        // Authoritative set-membership stamps (derived from the ABSOLUTE model
        // index + full size), OVERWRITING whatever the producer's item state
        // carried: zero-based AccessKit PositionInSet, container-wide SizeOfSet.
        // Column headers share the host's identity/geometry publication but
        // are not members of its row-selection set.
        if item.node.role != openapp_a11y::AxRole::ColumnHeader {
            node.set_position_in_set(item.position);
            node.set_size_of_set(collection.total);
        }
        // The item's OWN frame: container window-physical box + widget-local
        // item rect × scale (the SAME fold the text-run leg uses). A frameless
        // item node is unreachable by the macOS accessibility cursor.
        if let Some(rect) = compose_local_rect(parent_bounds, item.rect, scale) {
            node.set_bounds(rect);
        }
        // Card `w6-05b2-i` (Q5) — a MOUNTED row's own nodes are its item's
        // children: ONE item node per row, the row's subtree under it.
        for child in item_children.get(&item.key).into_iter().flatten() {
            node.push_child(*child);
        }
        nodes.push((node_id, node));
        parent.push_child(node_id);
    }
    // Evict this widget's item ids whose key vanished from the materialized
    // window (the container's re-published children list above is the removal
    // signal; the id is also queued on `dropped` so the incremental publisher's
    // drop-drain reconciles `ax_published_nodes`).
    item_nodes.retain(|(w, k), id| {
        if *w == widget_id && !seen.contains(k) {
            owner.remove(id);
            dropped.push(*id);
            false
        } else {
            true
        }
    });
}

/// **container-item-nodes (a11y-airtight)** — shed EVERY synthetic item id a
/// widget owns (its `accessibility_items` flipped to `None`, or the widget
/// stopped publishing entirely): each id is removed from the owner map and
/// queued on `dropped` (the parent's re-published — now item-free — children
/// list is the removal signal). Mirrors the text-run `Some → None` stale-drop.
fn shed_widget_items(
    widget_id: WidgetId,
    item_nodes: &mut HashMap<(WidgetId, u64), accesskit::NodeId>,
    owner: &mut HashMap<accesskit::NodeId, (WidgetId, u64)>,
    dropped: &mut Vec<accesskit::NodeId>,
) {
    item_nodes.retain(|(w, _k), id| {
        if *w == widget_id {
            owner.remove(id);
            dropped.push(*id);
            false
        } else {
            true
        }
    });
}

/// **Grid item nodes** — the STABLE grid-id allocator the publish
/// engine threads into [`attach_grids`] (both builders), mirroring
/// [`ItemAllocator`]. The activation full-tree builder must mint the SAME ids
/// the incremental publisher uses, so both share [`WindowAxState::ax_grid_nodes`]
/// and [`WindowAxState::next_grid_node_id`].
pub struct GridAllocator<'a> {
    /// [`WindowAxState::ax_grid_nodes`].
    pub(crate) map: &'a mut HashMap<(WidgetId, GridNodeKey), accesskit::NodeId>,
    /// [`WindowAxState::next_grid_node_id`].
    pub(crate) next: &'a mut u64,
}

/// **Grid item nodes** — expand a widget's
/// [`openapp_a11y::AxGrid`] forest into synthetic nested Grid → Row → Cell
/// `accesskit::Node` descendants parented under `parent`.
///
/// For each `(grid_key, grid)`:
/// - mints/reuses a STABLE grid-container NodeId keyed
///   `(widget, GridNodeKey::Grid(grid_key))`, translates `grid.grid` via
///   [`ax_node_to_accesskit`] (PRESERVING its own `AxState` stamps — a grid's
///   per-level cardinalities are authoritative on the producer's nodes, unlike
///   the flat [`attach_items`] path which OVERWRITES `position_in_set` /
///   `size_of_set`), pushes it as a child of `parent`, and emits it;
/// - for each row: mints/reuses a row NodeId keyed
///   `(widget, GridNodeKey::Row(grid_key, row.key))` — the row's own key, so it
///   survives a scroll that moves it to another place — translates `row.row`,
///   pushes it as a child of the grid node;
/// - for each cell: mints/reuses a cell NodeId keyed
///   `(widget, GridNodeKey::Cell(grid_key, item.key))` — the cell's own
///   key, so it survives a scroll that moves it to another slot — translates `item.node`, pushes it as a child of the row node.
///
/// After emitting the whole forest it EVICTS every previously-minted grid id for
/// THIS widget whose composite key is absent from the current forest (a deleted
/// row / column / grid): the id is removed from `grid_nodes` and pushed to
/// `dropped` (the container's re-published — now shorter — children list is the
/// accesskit removal signal), exactly the [`attach_items`] discipline.
///
/// The grid CONTAINER and ROW nodes carry no `bounds` (a table is navigated
/// structurally by row / cell + `row_index` / `col_index`). Each CELL node,
/// however, DOES publish `bounds` when its producer supplied a widget-local
/// [`openapp_a11y::AxItem::rect`]: it composes through the SAME
/// [`compose_local_rect`] fold the flat-item + text-run geometry legs use
/// (`parent_bounds` = the grid host widget's window box, `× scale`). A producer
/// with genuine per-cell geometry (a virtualized `SheetView`, whose cells ARE
/// laid out on screen) publishes reachable cells — the macOS AX cursor SKIPS a
/// frameless (`NSRect::ZERO`) node. A producer with no geometry (the model-side
/// DocTable builder, `rect: None`) degrades to the documented frameless cell,
/// exactly as before.
#[allow(clippy::too_many_arguments)]
fn attach_grids<A>(
    parent: &mut accesskit::Node,
    grids: &[(u64, openapp_a11y::AxGrid)],
    widget_id: WidgetId,
    parent_bounds: Option<accesskit::Rect>,
    scale: f64,
    grid_nodes: &mut HashMap<(WidgetId, GridNodeKey), accesskit::NodeId>,
    next_id: &mut u64,
    dropped: &mut Vec<accesskit::NodeId>,
    nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
    cell_children: &HashMap<u64, Vec<accesskit::NodeId>>,
    actions_of: &mut A,
) where
    A: FnMut(WidgetId, crate::AxActionTarget, &AccessibilityNode) -> crate::AxActionDeclarations,
{
    let mut seen: HashSet<GridNodeKey> = HashSet::new();
    let mint = |grid_nodes: &mut HashMap<(WidgetId, GridNodeKey), accesskit::NodeId>,
                next_id: &mut u64,
                seen: &mut HashSet<GridNodeKey>,
                key: GridNodeKey|
     -> accesskit::NodeId {
        seen.insert(key);
        *grid_nodes.entry((widget_id, key)).or_insert_with(|| {
            let id = accesskit::NodeId(*next_id);
            *next_id += 1;
            id
        })
    };
    for (grid_key, grid) in grids {
        let grid_id = mint(grid_nodes, next_id, &mut seen, GridNodeKey::Grid(*grid_key));
        let mut grid_node = ax_node_to_accesskit_a11y(&grid.grid);
        for row in &grid.rows {
            let row_id = mint(
                grid_nodes,
                next_id,
                &mut seen,
                GridNodeKey::Row(*grid_key, row.key),
            );
            let mut row_node = ax_node_to_accesskit_a11y(&row.row);
            for item in &row.cells.items {
                let cell_id = mint(
                    grid_nodes,
                    next_id,
                    &mut seen,
                    GridNodeKey::Cell(*grid_key, item.key),
                );
                // Translate the cell node semantics: the producer already stamped
                // position_in_set / size_of_set / row_index / col_index (the
                // p7-7-34 grid geometry), so — unlike attach_items — we do NOT
                // overwrite them.
                let mut cell_node = ax_node_to_accesskit_a11y(&item.node);
                actions_of(widget_id, crate::AxActionTarget::Item(item.key), &item.node)
                    .apply_to(&mut cell_node);
                // Per-cell geometry: compose the widget-local AxItem::rect against
                // the grid host's window box (the SAME fold the flat-item + text-run
                // legs use). A producer with no rect (rect: None) stays frameless.
                if let Some(rect) = compose_local_rect(parent_bounds, item.rect, scale) {
                    cell_node.set_bounds(rect);
                }
                // Card `w6-05b3b` — a cell whose key is a MOUNTED row's (a
                // sheet's widget cell) parents that row's publishing nodes:
                // the cell's content is its accessibility content.
                for child in cell_children.get(&item.key).into_iter().flatten() {
                    cell_node.push_child(*child);
                }
                nodes.push((cell_id, cell_node));
                row_node.push_child(cell_id);
            }
            nodes.push((row_id, row_node));
            grid_node.push_child(row_id);
        }
        nodes.push((grid_id, grid_node));
        parent.push_child(grid_id);
    }
    // Evict this widget's grid ids whose composite key vanished from the current
    // forest (a deleted row / column / grid). The re-published parent / grid /
    // row children lists above are the removal signal; the id is also queued on
    // `dropped` so the incremental publisher's drop-drain reconciles
    // `ax_published_nodes`.
    grid_nodes.retain(|(w, k), id| {
        if *w == widget_id && !seen.contains(k) {
            dropped.push(*id);
            false
        } else {
            true
        }
    });
}

/// The cell keys of `grids` — the keys a mounted row may publish under
/// (a sheet's widget cells).
fn grid_cell_keys(grids: &[(u64, openapp_a11y::AxGrid)]) -> HashSet<u64> {
    grids
        .iter()
        .flat_map(|(_, grid)| {
            grid.rows
                .iter()
                .flat_map(|row| row.cells.items.iter().map(|item| item.key))
        })
        .collect()
}

/// **grid-item-nodes (phase7.7 GR5)** — shed EVERY synthetic grid id a widget
/// owns (its `accessibility_grids` went empty, or the widget stopped publishing
/// entirely): each id is queued on `dropped` (the parent's re-published — now
/// grid-free — children list is the removal signal). Mirrors
/// [`shed_widget_items`].
fn shed_widget_grids(
    widget_id: WidgetId,
    grid_nodes: &mut HashMap<(WidgetId, GridNodeKey), accesskit::NodeId>,
    dropped: &mut Vec<accesskit::NodeId>,
) {
    grid_nodes.retain(|(w, _k), id| {
        if *w == widget_id {
            dropped.push(*id);
            false
        } else {
            true
        }
    });
}

/// **Synthesized window-root NodeId for the
/// activation full-tree snapshot.**
///
/// The per-frame incremental publish ([`publish_ax_incremental_with_lookup`])
/// never establishes a `Tree` root — it emits `tree: None` and keys nodes by
/// [`WindowAxState::node_id_for`] (`NodeId(widget_id.raw())`, always non-zero
/// because `WidgetId` packs a `NonZeroU64`). AccessKit's activation entry
/// point [`accesskit::ActivationHandler::request_initial_tree`] REQUIRES a
/// `TreeUpdate` with `tree: Some(Tree { root, .. })` and the root node present
/// in `nodes` (else `accesskit_consumer::Tree::new` panics —
/// `tree.rs:583`). [`build_full_ax_tree_with_lookup`] therefore synthesizes a
/// single `Role::Window` root at this reserved `NodeId(0)` (free: widget ids
/// are non-zero, overlays occupy the top-bit range) that parents every
/// currently-published widget node, and sets `tree: Some(Tree::new(ROOT))`.
const AX_WINDOW_ROOT_NODE_ID: accesskit::NodeId = accesskit::NodeId(0);

/// Attach committed on-screen geometry to a freshly-translated node.
///
/// **Why this is load-bearing for VoiceOver navigation.** A published
/// `accesskit::Node` with no `bounds` reports an `NSRect::ZERO` accessibility
/// frame on macOS — `accesskit_macos`'s `accessibilityFrame` returns
/// `node.bounding_box().map_or(ZERO, ..)` for every non-root node. VoiceOver
/// navigates by geometry and will not move its cursor onto a zero-frame
/// element, so a boundless control is *exposed* to Accessibility Inspector
/// (which walks the tree structurally) yet *unreachable* by the screen reader
/// — the "you are on a window, no descent" symptom.
///
/// `bounds_of` resolves the widget's committed layout rect already converted to
/// the space AccessKit expects: **physical pixels, top-left (y-down) origin,
/// relative to the tree's container (the window)** (see `accesskit::Node::bounds`
/// and `accesskit_macos::util::to_ns_rect`, which divides by the backing scale
/// factor). We attach it with NO node transform, so `bounding_box() == bounds`.
/// A widget absent from the committed-bounds map (not yet laid out) resolves to
/// `None` and is left boundless — the same safe-fail as the hit-test path.
fn attach_bounds<B>(node: &mut accesskit::Node, widget_id: WidgetId, bounds_of: &mut B)
where
    B: FnMut(WidgetId) -> Option<accesskit::Rect>,
{
    if let Some(rect) = bounds_of(widget_id) {
        node.set_bounds(rect);
    }
}

/// Attach the widget's relation edges
/// (`labelled_by` name-association, `described_by` hint, `error_message`
/// validation target) as AccessKit NODE RELATIONS (web `<label for=…>` /
/// `aria-describedby` / `aria-errormessage` parity).
///
/// `labelled_of` resolves the associations (production: `arena.get(id)
/// .and_then(|w| w.accessibility_labelled_by())` + the arena's described_by /
/// error_message sidecar maps — see `Widget::accessibility_labelled_by`). Each
/// relation targets the associate's deterministic [`WindowAxState::node_id_for`]
/// id.
///
/// # Dangling gate — `is_present`, NOT `lookup(target).is_some()`
///
/// A relation NodeId that no node in the consumer's tree provides is a
/// **process crash**: `accesskit_consumer`'s `LabelledBy` / `DescribedBy` /
/// `ErrorMessage` iterators do `node_by_id(id).unwrap()` the moment an AT
/// client (VoiceOver) reads the control's name/description — the same dangling
/// class as the fixed overlay-orphan P0. A target that merely *resolves* via
/// `lookup` is NOT sufficient: it must actually be **present in the tree the
/// consumer will hold**. `is_present(target)` answers exactly that question,
/// and its meaning differs per builder:
///
/// - FULL-TREE activation snapshot: present ⇔ the target was reached by the
///   `collect` walk and EMITTED into this self-contained snapshot (an
///   unreachable target — e.g. a closed popup's label held by id but pruned
///   from the visible children — is genuinely absent, so its relation is
///   omitted rather than dangled).
/// - INCREMENTAL publish: present ⇔ the target is LIVE in the consumer tree,
///   i.e. its `WidgetId` is a key of `state.ax_published_nodes` AFTER this
///   frame's emissions + eviction drain (a target published in an EARLIER
///   update is still live and its relation legitimately points at it; a target
///   never published — or unpublished — is absent, so its relation is omitted).
///
/// When the target is absent the relation is simply OMITTED this frame. See
/// the incremental publisher's rustdoc for why a source-republish "retry" is
/// deliberately NOT wired here (the realistic relation paths all satisfy the
/// gate, and the AX dirty set is not a wake source).
///
/// `accesskit_consumer::Node::label()` computes the control's announced name
/// by following the `labelled_by` edge to the label node's own label — so the
/// name stays reactively correct (label rename / locale flip) with zero sync
/// code, and the macOS adapter answers `accessibilityLabel` from it directly.
/// The vendored macOS field-description adapter consumes live described-by and
/// error-message relations. Native speech still requires host verification.
fn attach_relations<L, P>(
    node: &mut accesskit::Node,
    widget_id: WidgetId,
    labelled_of: &mut L,
    is_present: &mut P,
) where
    L: FnMut(WidgetId) -> AxRelations,
    P: FnMut(WidgetId) -> bool,
{
    let relations = labelled_of(widget_id);
    if let Some(label_id) = relations.labelled_by {
        if is_present(label_id) {
            openapp_a11y::__private::attach_labelled_by(
                node,
                WindowAxState::node_id_for(label_id),
                relations.name_declared,
            );
        }
    }
    if let Some(desc_id) = relations.described_by {
        if is_present(desc_id) {
            node.push_described_by(WindowAxState::node_id_for(desc_id));
        }
    }
    if let Some(err_id) = relations.error_message {
        if is_present(err_id) {
            node.set_error_message(WindowAxState::node_id_for(err_id));
        }
    }
}

/// The per-widget RELATION bundle the publish
/// resolvers return: `labelled_by` (name-association),
/// `described_by` (hint text), `error_message` (validation error). Each is
/// emitted ONLY while its target widget currently publishes (the dangling
/// gate) — so e.g. a `FormDialog` error relation appears exactly while the
/// error `Text` renders non-empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct AxRelations {
    /// Name association (`<label for=…>`).
    pub labelled_by: Option<WidgetId>,
    /// Hint/help-text association (announced after the name).
    pub described_by: Option<WidgetId>,
    /// Validation-error association (single target per AccessKit).
    pub error_message: Option<WidgetId>,
    /// The node's name was declared by the app (`accessibility_label`), not
    /// derived from the widget's content. With a `labelled_by` relation a
    /// content name yields to the label node; a declared name stays.
    pub name_declared: bool,
}

impl AxRelations {
    /// Consuming setters — the out-of-crate construction path (the struct
    /// is `#[non_exhaustive]`, so a future relation kind is a non-breaking
    /// append; literals are in-crate only).
    pub fn with_labelled_by(mut self, id: WidgetId) -> Self {
        self.labelled_by = Some(id);
        self
    }

    /// See [`Self::with_labelled_by`].
    pub fn with_described_by(mut self, id: WidgetId) -> Self {
        self.described_by = Some(id);
        self
    }

    /// See [`Self::with_labelled_by`].
    pub fn with_error_message(mut self, id: WidgetId) -> Self {
        self.error_message = Some(id);
        self
    }
}

// Test-support accessors (Q18): the witnesses read and seed the per-window
// bookkeeping.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
impl WindowAxState {
    /// Read `ax_dirty_set`.
    pub fn ax_dirty_set(&self) -> &HashSet<WidgetId> {
        &self.ax_dirty_set
    }
    /// Mutate `ax_dirty_set`.
    pub fn ax_dirty_set_mut(&mut self) -> &mut HashSet<WidgetId> {
        &mut self.ax_dirty_set
    }
    /// Read `ax_scroll_settle_frames`.
    pub fn ax_scroll_settle_frames(&self) -> &u8 {
        &self.ax_scroll_settle_frames
    }
    /// Read `ax_published_nodes`.
    pub fn ax_published_nodes(&self) -> &HashMap<WidgetId, accesskit::NodeId> {
        &self.ax_published_nodes
    }
    /// Mutate `ax_published_nodes`.
    pub fn ax_published_nodes_mut(&mut self) -> &mut HashMap<WidgetId, accesskit::NodeId> {
        &mut self.ax_published_nodes
    }
    /// Read `ax_parent_of`.
    pub fn ax_parent_of(&self) -> &HashMap<WidgetId, WidgetId> {
        &self.ax_parent_of
    }
    /// Mutate `ax_parent_of`.
    pub fn ax_parent_of_mut(&mut self) -> &mut HashMap<WidgetId, WidgetId> {
        &mut self.ax_parent_of
    }
    /// Read `ax_dropped_this_frame`.
    pub fn ax_dropped_this_frame(&self) -> &Vec<accesskit::NodeId> {
        &self.ax_dropped_this_frame
    }
    /// Mutate `ax_dropped_this_frame`.
    pub fn ax_dropped_this_frame_mut(&mut self) -> &mut Vec<accesskit::NodeId> {
        &mut self.ax_dropped_this_frame
    }
    /// Read `focus_changed_this_frame`.
    pub fn focus_changed_this_frame(&self) -> &bool {
        &self.focus_changed_this_frame
    }
    /// Mutate `focus_changed_this_frame`.
    pub fn focus_changed_this_frame_mut(&mut self) -> &mut bool {
        &mut self.focus_changed_this_frame
    }
    /// Read `ax_text_heading_nodes` (the rich-document heading map; read-only — no
    /// witness writes it).
    pub fn ax_text_heading_nodes(&self) -> &HashMap<WidgetId, HashMap<u64, accesskit::NodeId>> {
        &self.ax_text_heading_nodes
    }
    /// Read `ax_text_run_nodes`.
    pub fn ax_text_run_nodes(&self) -> &HashMap<WidgetId, Vec<accesskit::NodeId>> {
        &self.ax_text_run_nodes
    }
    /// Read `next_text_run_node_id`.
    pub fn next_text_run_node_id(&self) -> &u64 {
        &self.next_text_run_node_id
    }
    /// Read `ax_text_run_owner`.
    pub fn ax_text_run_owner(&self) -> &HashMap<accesskit::NodeId, (AxTextOwner, usize)> {
        &self.ax_text_run_owner
    }
    /// Read `ax_text_run_versions`.
    pub fn ax_text_run_versions(&self) -> &HashMap<accesskit::NodeId, TextRunEmitKey> {
        &self.ax_text_run_versions
    }
    /// Read `ax_item_nodes`.
    pub fn ax_item_nodes(&self) -> &HashMap<(WidgetId, u64), accesskit::NodeId> {
        &self.ax_item_nodes
    }
    /// Read `next_item_node_id`.
    pub fn next_item_node_id(&self) -> &u64 {
        &self.next_item_node_id
    }
    /// Read `ax_item_owner`.
    pub fn ax_item_owner(&self) -> &HashMap<accesskit::NodeId, (WidgetId, u64)> {
        &self.ax_item_owner
    }
    /// Read `ax_grid_nodes`.
    pub fn ax_grid_nodes(&self) -> &HashMap<(WidgetId, GridNodeKey), accesskit::NodeId> {
        &self.ax_grid_nodes
    }
    /// Read `next_grid_node_id`.
    pub fn next_grid_node_id(&self) -> &u64 {
        &self.next_grid_node_id
    }
    /// The three allocators over this state's own maps, split-borrowed, for
    /// driving `build_full_ax_tree_with_lookup_and_text` directly.
    pub fn allocators_for_test(
        &mut self,
    ) -> (TextRunAllocator<'_>, ItemAllocator<'_>, GridAllocator<'_>) {
        (
            TextRunAllocator {
                map: &mut self.ax_text_run_nodes,
                next: &mut self.next_text_run_node_id,
                owner: &mut self.ax_text_run_owner,
            },
            ItemAllocator {
                map: &mut self.ax_item_nodes,
                next: &mut self.next_item_node_id,
                owner: &mut self.ax_item_owner,
                focus: &mut self.ax_item_focus,
            },
            GridAllocator {
                map: &mut self.ax_grid_nodes,
                next: &mut self.next_grid_node_id,
            },
        )
    }
}

impl Default for WindowAxState {
    /// Delegates to [`WindowAxState::new`] so the node-id allocators seed at
    /// their reserved bases (never `NodeId(0)`). See the type-level note.
    fn default() -> Self {
        Self::new()
    }
}

impl WindowAxState {
    /// Resolve the existing item identity across flat and nested collections.
    /// Ambiguous keys in multiple grids cannot authorize a host-key action.
    pub(crate) fn item_node_id(&self, widget: WidgetId, key: u64) -> Option<accesskit::NodeId> {
        collection_item_node(&self.ax_item_nodes, Some(&self.ax_grid_nodes), widget, key)
    }
    pub(crate) fn item_owner(&self, id: accesskit::NodeId) -> Option<(WidgetId, u64)> {
        self.ax_item_owner.get(&id).copied().or_else(|| {
            self.ax_grid_nodes
                .iter()
                .find_map(|((widget, kind), node)| {
                    if *node != id {
                        return None;
                    }
                    if let GridNodeKey::Cell(_, key) = kind {
                        Some((*widget, *key))
                    } else {
                        None
                    }
                })
        })
    }
    /// Construct a fresh [`WindowAxState`] with empty containers and
    /// `focus_changed_this_frame = false`.
    ///
    /// Used by the per-window `Runtime::new` site + by tests that
    /// want a clean baseline.
    pub fn new() -> Self {
        Self {
            ax_dirty_set: HashSet::new(),
            ax_scroll_settle_frames: 0,
            ax_published_nodes: HashMap::new(),
            ax_parent_of: HashMap::new(),
            ax_dropped_this_frame: Vec::new(),
            focus_changed_this_frame: false,
            ax_text_run_nodes: HashMap::new(),
            ax_text_heading_nodes: HashMap::new(),
            next_text_run_node_id: TEXT_RUN_NODE_ID_BASE,
            ax_text_run_owner: HashMap::new(),
            ax_text_surfaces: TextSurfaceState::default(),
            ax_text_run_versions: HashMap::new(),
            ax_item_nodes: HashMap::new(),
            next_item_node_id: ITEM_NODE_ID_BASE,
            ax_item_owner: HashMap::new(),
            ax_item_focus: HashMap::new(),
            ax_grid_nodes: HashMap::new(),
            next_grid_node_id: GRID_NODE_ID_BASE,
        }
    }

    /// Mint a stable `accesskit::NodeId` for a `WidgetId`.
    ///
    /// The id derivation uses `widget_id.raw().get()` — the underlying
    /// `NonZeroU64` from `openapp-geo`'s opaque `WidgetId`. The
    /// slotmap-allocated `WidgetId`s never recycle within a window's
    /// lifetime (per `openapp-geo`'s NonZeroU64 niche contract), so
    /// the derived `NodeId` is stable for the widget's lifetime and
    /// AT clients never observe id reuse.
    ///
    /// # Why a function over the WidgetId rather than a counter
    ///
    /// The counter approach would require a `pub next_node_id` field
    /// (so the diagnostic-test struct literals construct cleanly) OR
    /// a `..Default::default()` update syntax in the diagnostics
    /// (which the diagnostic fixture doesn't use). Deriving the
    /// NodeId from the WidgetId keeps `WindowAxState`'s struct shape
    /// at exactly the 4 pub fields the diagnostics name + zero hidden
    /// state — the simplest construction surface.
    pub(crate) fn node_id_for(widget_id: WidgetId) -> accesskit::NodeId {
        accesskit::NodeId(widget_id.raw().get())
    }

    /// Observe whether the diagnostic snapshot bookkeeping has changes.
    /// Production runtime activation uses its own demand predicates.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    // AP#11-DEFERRED: test-support diagnostic bookkeeping reader; no WidgetApp or framework production caller.
    pub fn has_pending_ax(&self) -> bool {
        !self.ax_dirty_set.is_empty()
            || self.focus_changed_this_frame
            || !self.ax_dropped_this_frame.is_empty()
    }
}

/// Step-10 publish entry point — **diagnostic-compatible signature**.
///
/// The diagnostic tests pass a
/// `&mut WindowAxState` with NO arena reference. The function walks
/// `state.ax_dirty_set` and emits ONE placeholder
/// `accesskit::Node::new(Role::GenericContainer)` per dirty widget; the
/// per-widget `ax_published_nodes` entry is allocated-or-reused via
/// `WindowAxState::fresh_node_id`. Removal handling:
///
/// - Widgets whose entry already exists in `ax_published_nodes` and
///   whose id appears in `ax_dropped_this_frame`: the entry is evicted
///   from `ax_published_nodes` and the dropped vec is drained to empty
///   at end of publish.
///
/// # When to use this signature vs [`publish_ax_incremental_with_lookup`]
///
/// - **Diagnostic-compatible (this fn).** Used by the
///   diagnostic tests because they seed state directly without an
///   arena. Useful for unit tests of the publish shape itself
///   (`ax_dirty_set` drain, `ax_published_nodes` map management,
///   `ax_dropped_this_frame` evict).
/// - **Production ([`publish_ax_incremental_with_lookup`]).** Used by
///   the per-window `Runtime::publish_ax` site that has access to the
///   arena via a closure `|id| arena.get(id).and_then(|w| w.accessibility())`.
///   The lookup-form emits real `Node`s populated with role + label +
///   value via `openapp_a11y::__private::ax_node_to_accesskit`.
///
/// # Mechanism
///
/// The steps, for the `accesskit` API surface:
///
/// 1. Walk `state.ax_dirty_set`; for each `widget_id`, lookup-or-mint
///    an `accesskit::NodeId` via `state.ax_published_nodes` /
///    `state.fresh_node_id`; emit a placeholder
///    `accesskit::Node::new(Role::GenericContainer)`.
/// 2. For each `widget_id` whose `accesskit::NodeId` appears in
///    `state.ax_dropped_this_frame`, remove from
///    `state.ax_published_nodes`.
/// 3. Drain `state.ax_dropped_this_frame` to empty (drained payload
///    is returned implicitly via the `ax_published_nodes` eviction —
///    the runtime's `accesskit_macos::Adapter::update_if_active` site
///    composes the parent re-parenting shape).
/// 4. Reset `state.ax_dirty_set` to empty.
/// 5. Read + reset `state.focus_changed_this_frame`. The returned
///    `TreeUpdate.focus` is set to the first published `NodeId` if
///    any are published this frame, else `NodeId(0)` (a placeholder
///    that AT clients treat as "no focused element").
///
/// # Why drain `ax_dirty_set` at the END (not the beginning)
///
/// The per-window-accumulation contract requires
/// `ax_dirty_set` to remain "the set of widgets dirty THIS frame"
/// for the duration of the publish step. Draining at the end satisfies
/// the contract: callers reading `state.ax_dirty_set` before publish
/// see the live set; after publish, the set is empty for the next
/// frame's accumulation.
// Test-support seam (Q18): the runtime drives the `_and_actions` twin; the
// witnesses drive this one.
#[cfg(any(test, feature = "__test-support"))]
pub fn publish_ax_incremental(state: &mut WindowAxState) -> AxTreeUpdate {
    // Build the `(NodeId, Node)` list by walking the dirty set.
    // Placeholder nodes (GenericContainer role) suffice for the
    // diagnostic-compatible signature; the production lookup-form
    // emits real Nodes via the closure.
    let mut nodes: Vec<(accesskit::NodeId, accesskit::Node)> =
        Vec::with_capacity(state.ax_dirty_set.len());
    // Snapshot the dirty set so we can mutate `state.ax_published_nodes`
    // while iterating.
    let dirty_ids: Vec<WidgetId> = state.ax_dirty_set.iter().copied().collect();
    for widget_id in dirty_ids {
        let node_id = *state
            .ax_published_nodes
            .entry(widget_id)
            .or_insert_with(|| WindowAxState::node_id_for(widget_id));
        // Placeholder node — the diagnostic-compatible signature has
        // no arena to look up the live `AccessibilityNode`, so emit a
        // generic container per ARCH §12.6's "publish one node per
        // dirty widget" contract. The production path
        // (`publish_ax_incremental_with_lookup`) emits role-populated
        // nodes via `ax_node_to_accesskit`.
        let node = accesskit::Node::new(accesskit::Role::GenericContainer);
        nodes.push((node_id, node));
    }

    // Drop-handler arm: for each id in `ax_dropped_this_frame`, the
    // slotmap drop already removed the widget; evict from
    // `ax_published_nodes` (reverse-lookup by NodeId equality) and
    // drain the vec.
    if !state.ax_dropped_this_frame.is_empty() {
        // O(n*m) reverse-walk — n = dropped count, m =
        // ax_published_nodes size. Both small in v0.1 (~20 dirty,
        // ~100s of published total); the future optimization is a
        // reverse-map `NodeId → WidgetId` if the per-frame cost
        // becomes load-bearing.
        let dropped_set: HashSet<accesskit::NodeId> =
            state.ax_dropped_this_frame.iter().copied().collect();
        let live: HashSet<_> = state
            .ax_published_nodes
            .iter()
            .filter_map(|(widget, node)| (!dropped_set.contains(node)).then_some(*widget))
            .collect();
        state.ax_text_surfaces.shed_missing(
            &live,
            &mut state.ax_text_run_owner,
            Some(&mut state.ax_text_run_versions),
            &mut state.ax_dropped_this_frame,
        );
        state
            .ax_text_heading_nodes
            .retain(|widget, _| !dropped_set.contains(&WindowAxState::node_id_for(*widget)));
        state
            .ax_published_nodes
            .retain(|_, node_id| !dropped_set.contains(node_id));
        state.ax_dropped_this_frame.clear();
    }

    // Focus selection: if any node was published this frame, point
    // focus at the first one as a placeholder. The production form
    // overrides this with the actual focused widget's NodeId.
    let focus = nodes
        .first()
        .map(|(id, _)| *id)
        .unwrap_or(accesskit::NodeId(0));

    // Clear dirty set + focus-changed flag per the per-window-
    // accumulation contract (PLAN §8.5 #50).
    state.ax_dirty_set.clear();
    state.focus_changed_this_frame = false;

    AxTreeUpdate(accesskit::TreeUpdate {
        nodes,
        tree: None,
        // P4.11.1.1 (accesskit 0.23): `TreeUpdate` gained a required
        // `tree_id`. We publish a single root tree, so always `ROOT`.
        tree_id: accesskit::TreeId::ROOT,
        focus,
    })
}

/// Step-10 publish entry point — **production shape with arena lookup**.
///
/// Same as [`publish_ax_incremental`] but takes a closure
/// `lookup: impl FnMut(WidgetId) -> Option<AccessibilityNode>` so the
/// production wiring can resolve each dirty widget's live
/// `AccessibilityNode` via `arena.get(id).and_then(|w| w.accessibility())`
/// without coupling this module to the arena type.
///
/// # Mechanism (production path)
///
/// 1. Walk `state.ax_dirty_set`; for each `widget_id`, call
///    `lookup(widget_id)`. If `Some(node)`, lookup-or-mint the
///    `NodeId`, translate via `openapp_a11y::__private::ax_node_to_accesskit`,
///    and push into `update.nodes`. If `None`, evict from
///    `state.ax_published_nodes` (the widget no longer publishes AX).
/// 2. Drain `state.ax_dropped_this_frame` — evict every dropped
///    `NodeId` from `state.ax_published_nodes`.
/// 3. Determine focus: if `focused_widget` is `Some(id)` AND `id` is in
///    `state.ax_published_nodes`, set `update.focus` to that NodeId;
///    otherwise set `update.focus` to the neutral `NodeId(0)` window-root
///    sentinel ("no focused element"). There is NO fallback to the first
///    published node — a co-dirty node is unrelated to the focus target
///    (#07).
/// 4. Clear `state.ax_dirty_set` + `state.focus_changed_this_frame`.
///
/// # Used by
///
/// The per-window `Runtime::publish_ax` site calls this with:
///
/// ```text
/// let lookup = |id: WidgetId| -> Option<AccessibilityNode> {
///     arena.get(id).and_then(|w| w.accessibility())
/// };
/// // AX-publishing children of `id` (filtered: only children whose
/// // `accessibility()` is `Some` — the spec-correct removal model).
/// let children_of = |id: WidgetId| -> Vec<WidgetId> {
///     let mut kids = Vec::new();
///     if let Some(w) = arena.get(id) { w.children(&mut kids); }
///     kids.retain(|cid| arena.get(*cid).map_or(false, |c| c.accessibility().is_some()));
///     kids
/// };
/// publish_ax_incremental_with_lookup(&mut self.ax_state, &mut lookup, &mut children_of, self.focused_widget_id())
/// ```
///
/// `accesskit_macos::Adapter::update_if_active` then consumes the
/// returned `TreeUpdate`.
// Test-support seam (Q18): the runtime drives the `_and_actions` twin; the
// witnesses drive this one.
#[cfg(any(test, feature = "__test-support"))]
pub fn publish_ax_incremental_with_lookup<F, C, B, L>(
    state: &mut WindowAxState,
    lookup: F,
    children_of: C,
    bounds_of: B,
    labelled_of: L,
    focused_widget: Option<WidgetId>,
) -> AxTreeUpdate
where
    F: FnMut(WidgetId) -> Option<AccessibilityNode>,
    C: FnMut(WidgetId) -> Vec<WidgetId>,
    B: FnMut(WidgetId) -> Option<accesskit::Rect>,
    L: FnMut(WidgetId) -> AxRelations,
{
    // Back-compat shim: the pre-seam-#5 vocabulary (no text semantics, no
    // collection items, no grids).
    publish_ax_incremental_with_lookup_text_and_grids(
        state,
        lookup,
        children_of,
        bounds_of,
        labelled_of,
        |_| None,
        |_| None,
        |_| Vec::new(),
        1.0,
        focused_widget,
    )
}

/// [`publish_ax_incremental_with_lookup`] plus the CodeArea seam-#5 text
/// leg: `text_of` resolves a widget's [`AxTextContent`]
/// (production: `arena.get(id).and_then(|w| w.accessibility_text())`).
/// A `Some` expands into stable synthetic `Role::TextRun` children +
/// the parent's `text_selection` (see [`attach_text_runs`]); runs are
/// re-emitted whenever their parent is dirty (the same OVERWRITE
/// discipline as bounds — a republished parent re-carries everything).
///
/// Back-compat shim over [`publish_ax_incremental_with_lookup_text_and_grids`]
/// with an empty grid forest — the append-only vocabulary step (the pre-GR5
/// callers, incl. the a11y regression/coverage suites, pass no grids).
#[allow(clippy::too_many_arguments)]
// Test-support seam (Q18): the runtime drives the `_and_actions` twin; the
// witnesses drive this one.
#[cfg(any(test, feature = "__test-support"))]
pub fn publish_ax_incremental_with_lookup_and_text<F, C, B, L, T, I>(
    state: &mut WindowAxState,
    lookup: F,
    children_of: C,
    bounds_of: B,
    labelled_of: L,
    text_of: T,
    items_of: I,
    scale: f64,
    focused_widget: Option<WidgetId>,
) -> AxTreeUpdate
where
    F: FnMut(WidgetId) -> Option<AccessibilityNode>,
    C: FnMut(WidgetId) -> Vec<WidgetId>,
    B: FnMut(WidgetId) -> Option<accesskit::Rect>,
    L: FnMut(WidgetId) -> AxRelations,
    T: FnMut(WidgetId) -> Option<AxTextContent>,
    I: FnMut(WidgetId) -> Option<AxItemCollection>,
{
    publish_ax_incremental_with_lookup_text_and_grids(
        state,
        lookup,
        children_of,
        bounds_of,
        labelled_of,
        text_of,
        items_of,
        |_| Vec::new(),
        scale,
        focused_widget,
    )
}

/// [`publish_ax_incremental_with_lookup_and_text`] plus the grid
/// leg: `grids_of` resolves a widget's nested [`openapp_a11y::AxGrid`] forest
/// (production: `arena.get(id).map(|w| w.accessibility_grids())`). Each grid
/// expands into synthetic Grid → Row → Cell descendants parented under the
/// widget's node (see [`attach_grids`]); descendants are re-emitted whenever
/// their parent is dirty (the same OVERWRITE discipline as text runs / items).
#[allow(clippy::too_many_arguments)]
// Test-support seam (Q18): the runtime drives the `_and_actions` twin; the
// witnesses drive this one.
#[cfg(any(test, feature = "__test-support"))]
pub fn publish_ax_incremental_with_lookup_text_and_grids<F, C, B, L, T, I, G>(
    state: &mut WindowAxState,
    lookup: F,
    children_of: C,
    bounds_of: B,
    labelled_of: L,
    text_of: T,
    items_of: I,
    grids_of: G,
    scale: f64,
    focused_widget: Option<WidgetId>,
) -> AxTreeUpdate
where
    F: FnMut(WidgetId) -> Option<AccessibilityNode>,
    C: FnMut(WidgetId) -> Vec<WidgetId>,
    B: FnMut(WidgetId) -> Option<accesskit::Rect>,
    L: FnMut(WidgetId) -> AxRelations,
    T: FnMut(WidgetId) -> Option<AxTextContent>,
    I: FnMut(WidgetId) -> Option<AxItemCollection>,
    G: FnMut(WidgetId) -> Vec<(u64, openapp_a11y::AxGrid)>,
{
    AxTreeUpdate(
        publish_ax_incremental_with_lookup_text_and_grids_and_actions(
            state,
            lookup,
            children_of,
            bounds_of,
            labelled_of,
            text_of,
            items_of,
            grids_of,
            scale,
            focused_widget,
            |_, _, _| crate::AxActionDeclarations::default(),
            |_| Vec::new(),
            |_, _| Vec::new(),
        ),
    )
}

// main → sniff merge: production calls the `_and_surfaces` variant; this one
// serves only the __test-support wrappers above, so it carries their gate.
#[cfg(any(test, feature = "__test-support"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn publish_ax_incremental_with_lookup_text_and_grids_and_actions<
    F,
    C,
    B,
    L,
    T,
    I,
    G,
    A,
    R,
    H,
>(
    state: &mut WindowAxState,
    lookup: F,
    children_of: C,
    bounds_of: B,
    labelled_of: L,
    text_of: T,
    items_of: I,
    grids_of: G,
    scale: f64,
    focused_widget: Option<WidgetId>,
    actions_of: A,
    item_rows_of: R,
    headings_of: H,
) -> accesskit::TreeUpdate
where
    // Card `w6-05b2-i` (Q5): a host's MOUNTED rows as `(item key, the row's
    // floated publishing widgets)` — they publish under the item, not the host.
    R: FnMut(WidgetId) -> Vec<(u64, Vec<WidgetId>)>,
    H: FnMut(WidgetId, &AxTextContent) -> Vec<openapp_a11y::AxTextHeading>,
    F: FnMut(WidgetId) -> Option<AccessibilityNode>,
    C: FnMut(WidgetId) -> Vec<WidgetId>,
    B: FnMut(WidgetId) -> Option<accesskit::Rect>,
    L: FnMut(WidgetId) -> AxRelations,
    T: FnMut(WidgetId) -> Option<AxTextContent>,
    I: FnMut(WidgetId) -> Option<AxItemCollection>,
    G: FnMut(WidgetId) -> Vec<(u64, openapp_a11y::AxGrid)>,
    A: FnMut(WidgetId, crate::AxActionTarget, &AccessibilityNode) -> crate::AxActionDeclarations,
{
    publish_ax_incremental_with_lookup_text_and_grids_and_actions_and_surfaces(
        state,
        lookup,
        children_of,
        bounds_of,
        labelled_of,
        text_of,
        items_of,
        grids_of,
        scale,
        focused_widget,
        actions_of,
        item_rows_of,
        headings_of,
        |_| None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn publish_ax_incremental_with_lookup_text_and_grids_and_actions_and_surfaces<
    F,
    C,
    B,
    L,
    T,
    I,
    G,
    A,
    R,
    H,
    S,
>(
    state: &mut WindowAxState,
    mut lookup: F,
    mut children_of: C,
    mut bounds_of: B,
    mut labelled_of: L,
    mut text_of: T,
    mut items_of: I,
    mut grids_of: G,
    scale: f64,
    focused_widget: Option<WidgetId>,
    mut actions_of: A,
    mut item_rows_of: R,
    mut headings_of: H,
    mut surfaces_of: S,
) -> accesskit::TreeUpdate
where
    // Card `w6-05b2-i` (Q5): a host's MOUNTED rows as `(item key, the row's
    // floated publishing widgets)` — they publish under the item, not the host.
    R: FnMut(WidgetId) -> Vec<(u64, Vec<WidgetId>)>,
    H: FnMut(WidgetId, &AxTextContent) -> Vec<openapp_a11y::AxTextHeading>,
    F: FnMut(WidgetId) -> Option<AccessibilityNode>,
    C: FnMut(WidgetId) -> Vec<WidgetId>,
    B: FnMut(WidgetId) -> Option<accesskit::Rect>,
    L: FnMut(WidgetId) -> AxRelations,
    T: FnMut(WidgetId) -> Option<AxTextContent>,
    I: FnMut(WidgetId) -> Option<AxItemCollection>,
    G: FnMut(WidgetId) -> Vec<(u64, openapp_a11y::AxGrid)>,
    A: FnMut(WidgetId, crate::AxActionTarget, &AccessibilityNode) -> crate::AxActionDeclarations,
    S: FnMut(WidgetId) -> Option<openapp_a11y::AxTextSurfaces>,
{
    let mut nodes: Vec<(accesskit::NodeId, accesskit::Node)> = Vec::new();
    // dangling-relation gate (a11y-airtight) — relation edges are attached in a
    // SECOND pass, after the whole dirty walk + eviction drain, because a target
    // co-published later in THIS same frame is not yet a key of
    // `ax_published_nodes` when an earlier source is emitted. Each entry records
    // `(index into `nodes`, source WidgetId)`; the deferred pass re-resolves
    // `labelled_of(source)` and emits only the relations whose targets are live.
    let mut deferred_relations: Vec<(usize, WidgetId)> = Vec::new();
    let dirty_ids: Vec<WidgetId> = state.ax_dirty_set.iter().copied().collect();
    for widget_id in dirty_ids {
        match lookup(widget_id) {
            Some(ax_node) => {
                // GAPS G14 follow-on (deliverable A) — dev-warn (default) /
                // strict-panic (`OPENAPP_A11Y_STRICT=1`) when this published
                // node is an INTERACTIVE control with no accessible name. Reuses
                // the `a11y_audit` module's SSOT partition; compiled out in
                // release. See `crate::a11y_audit::debug_warn_unnamed_interactive`.
                #[cfg(debug_assertions)]
                crate::a11y_audit::debug_warn_unnamed_interactive(
                    widget_id,
                    &ax_node,
                    // Named-via-relation heuristic (debug-only warn suppressor):
                    // a label that RESOLVES is treated as a name source. This is
                    // intentionally looser than `attach_relations`'s live-set
                    // dangling gate — the warn only asks "does a name plausibly
                    // arrive by relation?", not "did the edge reach the wire".
                    labelled_of(widget_id)
                        .labelled_by
                        .is_some_and(|lid| lookup(lid).is_some()),
                );
                let node_id = *state
                    .ax_published_nodes
                    .entry(widget_id)
                    .or_insert_with(|| WindowAxState::node_id_for(widget_id));
                let mut node = ax_node_to_accesskit_a11y(&ax_node);
                // Geometry: without `bounds` this node reports NSRect::ZERO on
                // macOS and VoiceOver cannot navigate onto it (see
                // `attach_bounds`). Re-emitting a node in an incremental update
                // OVERWRITES its previous value, so bounds must be re-attached
                // every publish, not just on first appearance.
                attach_bounds(&mut node, widget_id, &mut bounds_of);
                // Relation edges (Card A/G): DEFERRED to the second pass below so
                // the dangling gate can test each target against the FULL live
                // set (a co-dirty target emitted later this frame is not yet a
                // key of `ax_published_nodes` here). Re-attached on every publish
                // for the same OVERWRITE reason as bounds.
                // P4.12.4 (ax-tree-7) — publish parent→child AxTree links.
                // `children_of(widget_id)` returns this widget's AX-PUBLISHING
                // children (filter applied at the build site, runtime.rs). Each
                // child's NodeId is the deterministic `node_id_for(child) =
                // NodeId(child.raw())` — a pure function of the WidgetId, so it
                // is order-independent (the child need not be walked first).
                // The push appends to the node's Children NodeId-vec property;
                // `tree` stays None (ARCH §12.6 incremental publish — the
                // hierarchy carrier IS the parent's children list, NOT a
                // full-tree republish). AP#18: dropping this loop re-REDs W4.
                //
                // **#05** — stamp the AX child→parent reverse edge for each
                // pushed child. This is the authoritative record of which
                // parent's children list carries each AX child NodeId, and
                // it is what `Runtime::remove_widget_now` + the `None`
                // eviction arm below read to find the surviving parent that
                // must be re-published when a child unmounts (accesskit 0.24
                // signals removal ONLY via the parent's children list). A
                // child re-parented under a new parent overwrites its old
                // entry (latest-publish-wins), keeping the edge current.
                // The container's window-mapped, scaled box — the anchor BOTH
                // synthetic-child families compose their widget-local rects
                // against (text runs + collection items). Resolved once.
                let parent_bounds = bounds_of(widget_id);
                // Seam #5 — synthetic TextRun children first (reading
                // order: the text IS the content), then real widget
                // children. A widget whose accessibility_text() flipped to
                // None gets its stale run ids dropped here (children list
                // below then omits them = the removal signal).
                let content = text_of(widget_id);
                let header_data = content
                    .as_ref()
                    .map(|c| headings_of(widget_id, c))
                    .unwrap_or_default();
                text_surfaces::attach(
                    &mut node,
                    &ax_node,
                    content,
                    &header_data,
                    surfaces_of(widget_id),
                    widget_id,
                    parent_bounds,
                    scale,
                    &mut TextRunAllocator {
                        map: &mut state.ax_text_run_nodes,
                        next: &mut state.next_text_run_node_id,
                        owner: &mut state.ax_text_run_owner,
                    },
                    &mut state.ax_text_heading_nodes,
                    &mut state.ax_text_surfaces,
                    &mut state.ax_dropped_this_frame,
                    &mut nodes,
                    Some(&mut state.ax_text_run_versions),
                    &mut actions_of,
                );
                // container-item-nodes (a11y-airtight) — synthetic per-item
                // children for a collection widget. Some ⇒ mint/reuse stable
                // ids keyed on (widget, item.key), stamp position/size, evict
                // vanished keys; None ⇒ shed every item id this widget owns.
                // w6-05b2-i — only the rows whose item is published (an
                // overscan row off screen publishes nothing).
                let collection = items_of(widget_id);
                let grids = grids_of(widget_id);
                // Card `w6-05b3b` — a mounted row publishes under a flat item
                // or under a grid cell of its key.
                let mut published_keys: HashSet<u64> = collection
                    .iter()
                    .flat_map(|c| c.items.iter().map(|item| item.key))
                    .collect();
                published_keys.extend(grid_cell_keys(&grids));
                let row_children: Vec<(u64, Vec<WidgetId>)> = item_rows_of(widget_id)
                    .into_iter()
                    .filter(|(key, _)| published_keys.contains(key))
                    .collect();
                for (_, row) in &row_children {
                    for child_id in row {
                        state.ax_parent_of.insert(*child_id, widget_id);
                    }
                }
                let item_children: HashMap<u64, Vec<accesskit::NodeId>> = row_children
                    .into_iter()
                    .map(|(key, row)| {
                        (
                            key,
                            row.into_iter().map(WindowAxState::node_id_for).collect(),
                        )
                    })
                    .collect();
                record_item_focus(
                    &mut state.ax_item_focus,
                    widget_id,
                    collection.as_ref().and_then(|c| c.focus).or_else(|| {
                        grids
                            .iter()
                            .flat_map(|(_, g)| &g.rows)
                            .find_map(|row| row.cells.focus)
                    }),
                );
                match collection {
                    Some(collection) => {
                        attach_items(
                            &mut node,
                            &collection,
                            widget_id,
                            parent_bounds,
                            scale,
                            &mut state.ax_item_nodes,
                            &mut state.next_item_node_id,
                            &mut state.ax_item_owner,
                            &mut state.ax_dropped_this_frame,
                            &mut nodes,
                            &mut actions_of,
                            ax_node.state.disabled,
                            &item_children,
                        );
                    }
                    None => {
                        shed_widget_items(
                            widget_id,
                            &mut state.ax_item_nodes,
                            &mut state.ax_item_owner,
                            &mut state.ax_dropped_this_frame,
                        );
                    }
                }
                // grid-item-nodes (phase7.7 GR5) — synthetic nested Grid → Row
                // → Cell descendants for a grid-hosting widget (a doc with
                // embedded tables). A non-empty forest mints/reuses stable ids +
                // evicts vanished keys; an empty forest sheds every grid id this
                // widget owns.
                if grids.is_empty() {
                    shed_widget_grids(
                        widget_id,
                        &mut state.ax_grid_nodes,
                        &mut state.ax_dropped_this_frame,
                    );
                } else {
                    attach_grids(
                        &mut node,
                        &grids,
                        widget_id,
                        parent_bounds,
                        scale,
                        &mut state.ax_grid_nodes,
                        &mut state.next_grid_node_id,
                        &mut state.ax_dropped_this_frame,
                        &mut nodes,
                        &item_children,
                        &mut actions_of,
                    );
                }
                for child_id in children_of(widget_id) {
                    node.push_child(WindowAxState::node_id_for(child_id));
                    state.ax_parent_of.insert(child_id, widget_id);
                }
                deferred_relations.push((nodes.len(), widget_id));
                nodes.push((node_id, node));
            }
            None => {
                // accessibility() returned None ⇒ removal path. Evict
                // from ax_published_nodes (parent re-parent at the
                // adapter site handles the removal-signalling per the
                // accesskit-0.18 model — see module rustdoc).
                let _ = state.ax_published_nodes.remove(&widget_id);
                state.ax_text_surfaces.shed(
                    widget_id,
                    &mut state.ax_text_run_owner,
                    Some(&mut state.ax_text_run_versions),
                    &mut state.ax_dropped_this_frame,
                );
                // Seam #5 — an unpublishing widget's synthetic TextRun
                // children go with it.
                headings::shed_widget(
                    widget_id,
                    &mut state.ax_text_heading_nodes,
                    &mut state.ax_dropped_this_frame,
                );
                if let Some(stale) = state.ax_text_run_nodes.remove(&widget_id) {
                    for id in &stale {
                        state.ax_text_run_owner.remove(id);
                    }
                    state.ax_dropped_this_frame.extend(stale);
                }
                // container-item-nodes — an unpublishing collection's synthetic
                // item children go with it (same removal-via-drop discipline).
                shed_widget_items(
                    widget_id,
                    &mut state.ax_item_nodes,
                    &mut state.ax_item_owner,
                    &mut state.ax_dropped_this_frame,
                );
                // grid-item-nodes — an unpublishing grid host's synthetic
                // Grid/Row/Cell descendants go with it.
                shed_widget_grids(
                    widget_id,
                    &mut state.ax_grid_nodes,
                    &mut state.ax_dropped_this_frame,
                );
                // **#05** — a RESIDENT widget that stopped publishing (its
                // `accessibility()` flipped to `None`) is a ghost in its
                // parent's children list just like an unmounted one. The
                // only accesskit-0.24 removal signal is the parent
                // re-publishing its (now-filtered) children list. Find the
                // surviving AX parent via the reverse edge and, if it is
                // still AX-publishing and was not already emitted this
                // publish, re-emit it NOW with its current `children_of`
                // (which filters out this non-publishing child). Then drop
                // this widget's own reverse edge so it does not dangle.
                if let Some(parent_id) = state.ax_parent_of.get(&widget_id).copied() {
                    let parent_node_id = WindowAxState::node_id_for(parent_id);
                    let already_emitted = nodes.iter().any(|(nid, _)| *nid == parent_node_id);
                    // A dirty parent has its complete normal publication scheduled
                    // in this walk. Emitting it here first would duplicate its
                    // node and child edges when HashSet visits the child first.
                    if !already_emitted && !state.ax_dirty_set.contains(&parent_id) {
                        if let Some(parent_ax) = lookup(parent_id) {
                            let pub_id = *state
                                .ax_published_nodes
                                .entry(parent_id)
                                .or_insert_with(|| WindowAxState::node_id_for(parent_id));
                            let mut parent_node = ax_node_to_accesskit_a11y(&parent_ax);
                            // Re-emitted parent must re-carry its geometry too.
                            attach_bounds(&mut parent_node, parent_id, &mut bounds_of);
                            // …and its relation edges — DEFERRED to the second
                            // pass (re-emit OVERWRITES; the dangling gate needs
                            // the full live set, see the main-emit arm above).
                            // container-item-nodes — a re-emitted collection
                            // parent must re-carry its synthetic item children
                            // (an empty children list would sever them in the
                            // consumer). Re-attach (reuses the stable keyed ids).
                            let parent_bounds = bounds_of(parent_id);
                            let content = text_of(parent_id);
                            let header_data = content
                                .as_ref()
                                .map(|c| headings_of(parent_id, c))
                                .unwrap_or_default();
                            text_surfaces::attach(
                                &mut parent_node,
                                &parent_ax,
                                content,
                                &header_data,
                                surfaces_of(parent_id),
                                parent_id,
                                parent_bounds,
                                scale,
                                &mut TextRunAllocator {
                                    map: &mut state.ax_text_run_nodes,
                                    next: &mut state.next_text_run_node_id,
                                    owner: &mut state.ax_text_run_owner,
                                },
                                &mut state.ax_text_heading_nodes,
                                &mut state.ax_text_surfaces,
                                &mut state.ax_dropped_this_frame,
                                &mut nodes,
                                Some(&mut state.ax_text_run_versions),
                                &mut actions_of,
                            );
                            let parent_item_children: HashMap<u64, Vec<accesskit::NodeId>> =
                                item_rows_of(parent_id)
                                    .into_iter()
                                    .map(|(key, row)| {
                                        (
                                            key,
                                            row.into_iter()
                                                .map(WindowAxState::node_id_for)
                                                .collect(),
                                        )
                                    })
                                    .collect();
                            match items_of(parent_id) {
                                Some(collection) => {
                                    attach_items(
                                        &mut parent_node,
                                        &collection,
                                        parent_id,
                                        parent_bounds,
                                        scale,
                                        &mut state.ax_item_nodes,
                                        &mut state.next_item_node_id,
                                        &mut state.ax_item_owner,
                                        &mut state.ax_dropped_this_frame,
                                        &mut nodes,
                                        &mut actions_of,
                                        parent_ax.state.disabled,
                                        &parent_item_children,
                                    );
                                }
                                None => {
                                    shed_widget_items(
                                        parent_id,
                                        &mut state.ax_item_nodes,
                                        &mut state.ax_item_owner,
                                        &mut state.ax_dropped_this_frame,
                                    );
                                }
                            }
                            // grid-item-nodes — a re-emitted grid host must
                            // re-carry its synthetic Grid/Row/Cell descendants
                            // (an empty children list would sever them).
                            let parent_grids = grids_of(parent_id);
                            if parent_grids.is_empty() {
                                shed_widget_grids(
                                    parent_id,
                                    &mut state.ax_grid_nodes,
                                    &mut state.ax_dropped_this_frame,
                                );
                            } else {
                                attach_grids(
                                    &mut parent_node,
                                    &parent_grids,
                                    parent_id,
                                    parent_bounds,
                                    scale,
                                    &mut state.ax_grid_nodes,
                                    &mut state.next_grid_node_id,
                                    &mut state.ax_dropped_this_frame,
                                    &mut nodes,
                                    &parent_item_children,
                                    &mut actions_of,
                                );
                            }
                            for child_id in children_of(parent_id) {
                                parent_node.push_child(WindowAxState::node_id_for(child_id));
                                state.ax_parent_of.insert(child_id, parent_id);
                            }
                            deferred_relations.push((nodes.len(), parent_id));
                            nodes.push((pub_id, parent_node));
                        }
                    }
                }
                let _ = state.ax_parent_of.remove(&widget_id);
            }
        }
    }

    // Drop-handler drain.
    if !state.ax_dropped_this_frame.is_empty() {
        let dropped_set: HashSet<accesskit::NodeId> =
            state.ax_dropped_this_frame.iter().copied().collect();
        let live: HashSet<_> = state
            .ax_published_nodes
            .iter()
            .filter_map(|(widget, node)| (!dropped_set.contains(node)).then_some(*widget))
            .collect();
        state.ax_text_surfaces.shed_missing(
            &live,
            &mut state.ax_text_run_owner,
            Some(&mut state.ax_text_run_versions),
            &mut state.ax_dropped_this_frame,
        );
        state
            .ax_text_heading_nodes
            .retain(|widget, _| !dropped_set.contains(&WindowAxState::node_id_for(*widget)));
        state
            .ax_published_nodes
            .retain(|_, node_id| !dropped_set.contains(node_id));
        state.ax_dropped_this_frame.clear();
    }

    // ── dangling-relation gate: attach relation edges now that the live set
    // is final ────────────────────────────────────────────────────────────
    //
    // `ax_published_nodes` now holds EXACTLY the widgets live in the consumer
    // tree after this frame (this frame's `Some` emissions inserted, `None`
    // evictions + drop-drain removed, plus every widget published in an
    // earlier still-open frame). A relation is emitted ONLY when its target is
    // one of them — the sole gate that keeps a `labelled_by`/`described_by`/
    // `error_message` NodeId from dangling and crashing `accesskit_consumer`'s
    // relation iterators when the AT client reads the control (see
    // `attach_relations`). A target not (yet) live has its relation OMITTED.
    //
    // No source-republish retry is wired for the omitted case, by design: the
    // AX dirty set is NOT one of `about_to_wait`'s wake channels
    // (`crates/openapp-widget/src/app.rs` — the wake predicate reads
    // `SignalRuntime::has_pending()` / async work / pending AX *actions* /
    // scroll-settle, never `has_pending_ax`), so re-seeding `ax_dirty_set`
    // here would not schedule the republish and could only ride an unrelated
    // later wake — a partial mechanism worse than an honest omit. The
    // realistic relation paths do not need it: co-mounted partners are
    // co-dirty (target live this frame), an already-mounted target is live
    // from its earlier frame, and a source that carries a relation to a target
    // almost always re-renders — and thus re-dirties — when that target
    // appears/changes, re-attaching the edge on that same frame.
    {
        let published = &state.ax_published_nodes;
        for (idx, source) in &deferred_relations {
            attach_relations(
                &mut nodes[*idx].1,
                *source,
                &mut labelled_of,
                &mut |target| published.contains_key(&target),
            );
        }
    }

    // Focus computation.
    //
    // **#07** — the published focus is EITHER the focused widget's own
    // published NodeId, or the neutral window-root sentinel `NodeId(0)`
    // ("no focused element", per AT-client contract). There is NO
    // fallback to `nodes.first()`: when the focused widget has no
    // published a11y node (e.g. a focusable canvas / drawing surface
    // whose `accessibility()` returns `None`, so it is absent from
    // `ax_published_nodes`), grabbing the first co-dirty node would point
    // the screen reader at an UNRELATED widget the user never focused
    // (and with `HashSet`-ordered `ax_dirty_set` iteration that identity
    // is effectively arbitrary). Reporting `NodeId(0)` instead correctly
    // says "nothing AX-publishing is focused" rather than lying about the
    // focus target.
    let focus = focused_widget
        .filter(|id| state.ax_published_nodes.contains_key(id))
        .map(|id| {
            item_focus(
                &state.ax_item_focus,
                &state.ax_item_nodes,
                Some(&state.ax_grid_nodes),
                id,
            )
            .unwrap_or_else(|| state.ax_text_surfaces.focus(id))
        })
        .unwrap_or(accesskit::NodeId(0));

    state.ax_dirty_set.clear();
    state.focus_changed_this_frame = false;

    accesskit::TreeUpdate {
        nodes,
        tree: None,
        // P4.11.1.1 (accesskit 0.23): `TreeUpdate` gained a required
        // `tree_id`. We publish a single root tree, so always `ROOT`.
        tree_id: accesskit::TreeId::ROOT,
        focus,
    }
}

/// **Lazy-publish inactive-frame drain.**
///
/// When the installed adapter reports
/// [`crate::adapter_handle::AdapterDemand::Inactive`] — macOS production
/// with no AT client activated, the common case — `Runtime::tick`'s publish
/// step builds NOTHING (the whole point of the gate: a book-scale
/// `TreeUpdate` costs milliseconds a keystroke, twice). But the per-frame
/// accumulators still fill (dirty propagation, widget removals), and left
/// undrained they would grow without bound across an app session and keep
/// `has_pending_ax` latched. This drain reproduces exactly the BOOKKEEPING
/// tail of the incremental publisher, none of its building:
///
/// - the drop-handler drain — dropped node ids evict their
///   `ax_published_nodes` entries (so a widget re-created after activation
///   is honestly FIRST-TIME again) and the accumulator clears;
/// - `ax_dirty_set` clears (nothing was built, and nothing needs to be:
///   the eventual activation forwards a fresh FULL tree, which carries the
///   current state of every widget regardless of dirty history);
/// - `focus_changed_this_frame` clears (focus, too, rides the activation
///   full tree).
///
/// Coherence argument: while the adapter is inactive NOTHING has ever been
/// forwarded, so there is no consumer state to keep in sync — the maps this
/// drain maintains only feed the first-time/orphan detectors, whose
/// contract ("has the incremental channel emitted this?") it preserves.
pub fn drain_ax_bookkeeping_inactive(state: &mut WindowAxState) {
    if !state.ax_dropped_this_frame.is_empty() {
        let dropped_set: HashSet<accesskit::NodeId> =
            state.ax_dropped_this_frame.iter().copied().collect();
        let live: HashSet<_> = state
            .ax_published_nodes
            .iter()
            .filter_map(|(widget, node)| (!dropped_set.contains(node)).then_some(*widget))
            .collect();
        state.ax_text_surfaces.shed_missing(
            &live,
            &mut state.ax_text_run_owner,
            Some(&mut state.ax_text_run_versions),
            &mut state.ax_dropped_this_frame,
        );
        state
            .ax_text_heading_nodes
            .retain(|widget, _| !dropped_set.contains(&WindowAxState::node_id_for(*widget)));
        state
            .ax_published_nodes
            .retain(|_, node_id| !dropped_set.contains(node_id));
        state.ax_dropped_this_frame.clear();
    }
    state.ax_dirty_set.clear();
    state.focus_changed_this_frame = false;
}

/// **Build the FULL-TREE activation snapshot.**
///
/// The per-frame [`publish_ax_incremental_with_lookup`] is INCREMENTAL
/// (`tree: None`, only dirty nodes) — correct for steady-state updates an
/// already-active AT client consumes, but it can NOT serve as the *initial*
/// tree handed to [`accesskit::ActivationHandler::request_initial_tree`] when
/// VoiceOver first activates the macOS `SubclassingAdapter`. That contract
/// (and `accesskit_consumer::Tree::new`, `tree.rs:583`) requires a SELF-
/// CONTAINED full tree: `tree: Some(Tree { root, .. })`, the root node present
/// in `nodes`, and every other node reachable as a child of a listed node
/// (`accesskit::TreeUpdate::nodes` doc: "It is an error for any node in this
/// list to not be either the root or a child of another node"). A `None`-tree
/// or a partial node list panics the consumer on activation.
///
/// This builder walks the arena from `root` (via the same `lookup` /
/// `children_of` closures the incremental publisher uses), collecting every
/// AX-publishing widget into a complete `(NodeId, Node)` set with their
/// parent→child links intact, then synthesizes a single [`accesskit::Role::Window`]
/// root at [`AX_WINDOW_ROOT_NODE_ID`] (`NodeId(0)`) whose children are the
/// top-level published widget nodes. The result is a stand-alone full tree
/// suitable for `request_initial_tree`.
///
/// Unlike the incremental publisher this does NOT mutate `state` (no
/// `ax_dirty_set` drain, no `ax_published_nodes` churn): the activation
/// snapshot is a READ of the current arena, computed independently of the
/// dirty bookkeeping. Node ids reuse [`WindowAxState::node_id_for`] so an
/// AT client that activates and then receives a subsequent incremental
/// update sees stable identities.
///
/// Returns a full tree with at least the synthesized `Window` root (so
/// `request_initial_tree` is never `None`-tree); when the arena has
/// AX-publishing widgets the root carries them as children
/// (`accessibility_children_count > 0` end-to-end).
///
/// # Multiple roots (a11y-menu-rows, 2026-07-16)
///
/// `roots` carries the window's CONNECTED root plus every DETACHED
/// overlay subtree root (the runtime passes its popup-stack ids —
/// mounted menus, dropdown bodies, the find bar). Detached popups are
/// standalone arena widgets never reachable from the connected root's
/// `children()` walk, so a single-root build silently omitted every
/// open popup: a VoiceOver session activating while a menu was open
/// received an initial tree WITHOUT the menu, and the first
/// incremental republish of those nodes then panicked
/// `accesskit_consumer` as an orphan. Each root's published subtrees
/// float up to the synthesized window root exactly like the connected
/// tree's; later roots append after earlier ones (stack order — the
/// topmost popup last, matching paint z-order).
// Test-support seam (Q18): the runtime drives the `_and_actions` twin; the
// witnesses drive this one.
#[cfg(any(test, feature = "__test-support"))]
pub fn build_full_ax_tree_with_lookup<F, C, B, L>(
    roots: &[WidgetId],
    lookup: F,
    children_of: C,
    bounds_of: B,
    labelled_of: L,
    focused_widget: Option<WidgetId>,
) -> AxTreeUpdate
where
    F: FnMut(WidgetId) -> Option<AccessibilityNode>,
    C: FnMut(WidgetId) -> Vec<WidgetId>,
    B: FnMut(WidgetId) -> Option<accesskit::Rect>,
    L: FnMut(WidgetId) -> AxRelations,
{
    // Back-compat shim: no text semantics, no run-id allocator, no collection
    // items, no grids.
    build_full_ax_tree_with_lookup_text_and_grids(
        roots,
        lookup,
        children_of,
        bounds_of,
        labelled_of,
        |_| None,
        None,
        |_| None,
        None,
        |_| Vec::new(),
        None,
        1.0,
        focused_widget,
    )
}

/// [`build_full_ax_tree_with_lookup`] plus the seam-#5 text leg (see
/// [`publish_ax_incremental_with_lookup_and_text`]). `run_ids` is the
/// SHARED stable-id allocator from the window's [`WindowAxState`]
/// (`(&mut ax_text_run_nodes, &mut next_text_run_node_id)`): the
/// activation snapshot must mint the SAME run ids the incremental
/// publisher uses afterwards, or the first post-activation republish
/// would re-parent every run and reset the AT client's reading cursor.
/// `None` (tests / no text producers) mints nothing — `text_of` returning
/// `Some` with no allocator publishes the parent WITHOUT runs.
///
/// Multi-root (a11y-menu-rows, 2026-07-16): `roots` = the connected root
/// plus every detached popup-stack subtree root, walked in stack order —
/// see the shim's rustdoc above for the full rationale.
///
/// Detached widget roots use this same arena-tree builder.
///
/// Back-compat shim over [`build_full_ax_tree_with_lookup_text_and_grids`] with
/// an empty grid forest (the append-only vocabulary step — pre-GR5 callers,
/// incl. the a11y regression/coverage suites, pass no grids).
#[allow(clippy::too_many_arguments)]
// Test-support seam (Q18): the runtime drives the `_and_actions` twin; the
// witnesses drive this one.
#[cfg(any(test, feature = "__test-support"))]
pub fn build_full_ax_tree_with_lookup_and_text<F, C, B, L, T, I>(
    roots: &[WidgetId],
    lookup: F,
    children_of: C,
    bounds_of: B,
    labelled_of: L,
    text_of: T,
    run_ids: Option<TextRunAllocator<'_>>,
    items_of: I,
    item_ids: Option<ItemAllocator<'_>>,
    scale: f64,
    focused_widget: Option<WidgetId>,
) -> AxTreeUpdate
where
    F: FnMut(WidgetId) -> Option<AccessibilityNode>,
    C: FnMut(WidgetId) -> Vec<WidgetId>,
    B: FnMut(WidgetId) -> Option<accesskit::Rect>,
    L: FnMut(WidgetId) -> AxRelations,
    T: FnMut(WidgetId) -> Option<AxTextContent>,
    I: FnMut(WidgetId) -> Option<AxItemCollection>,
{
    build_full_ax_tree_with_lookup_text_and_grids(
        roots,
        lookup,
        children_of,
        bounds_of,
        labelled_of,
        text_of,
        run_ids,
        items_of,
        item_ids,
        |_| Vec::new(),
        None,
        scale,
        focused_widget,
    )
}

/// [`build_full_ax_tree_with_lookup_and_text`] plus the grid leg:
/// `grids_of` resolves a widget's nested [`openapp_a11y::AxGrid`] forest and
/// `grid_ids` is the SHARED stable-id allocator from the window's
/// [`WindowAxState`] (`(&mut ax_grid_nodes, &mut next_grid_node_id)`) — the
/// activation snapshot mints the SAME grid ids the incremental publisher uses
/// afterwards. `None` (tests) mints nothing.
#[allow(clippy::too_many_arguments)]
// Test-support seam (Q18): the runtime drives the `_and_actions` twin; the
// witnesses drive this one.
#[cfg(any(test, feature = "__test-support"))]
pub fn build_full_ax_tree_with_lookup_text_and_grids<F, C, B, L, T, I, G>(
    roots: &[WidgetId],
    lookup: F,
    children_of: C,
    bounds_of: B,
    labelled_of: L,
    text_of: T,
    run_ids: Option<TextRunAllocator<'_>>,
    items_of: I,
    item_ids: Option<ItemAllocator<'_>>,
    grids_of: G,
    grid_ids: Option<GridAllocator<'_>>,
    scale: f64,
    focused_widget: Option<WidgetId>,
) -> AxTreeUpdate
where
    F: FnMut(WidgetId) -> Option<AccessibilityNode>,
    C: FnMut(WidgetId) -> Vec<WidgetId>,
    B: FnMut(WidgetId) -> Option<accesskit::Rect>,
    L: FnMut(WidgetId) -> AxRelations,
    T: FnMut(WidgetId) -> Option<AxTextContent>,
    I: FnMut(WidgetId) -> Option<AxItemCollection>,
    G: FnMut(WidgetId) -> Vec<(u64, openapp_a11y::AxGrid)>,
{
    AxTreeUpdate(build_full_ax_tree_with_lookup_text_and_grids_and_actions(
        roots,
        lookup,
        children_of,
        bounds_of,
        labelled_of,
        text_of,
        run_ids,
        items_of,
        item_ids,
        grids_of,
        grid_ids,
        scale,
        focused_widget,
        |_, _, _| crate::AxActionDeclarations::default(),
        |_| None,
        None,
        |_, _| Vec::new(),
    ))
}

// main → sniff merge: production calls the `_and_surfaces` variant; this one
// serves only the __test-support wrappers above, so it carries their gate.
#[cfg(any(test, feature = "__test-support"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_full_ax_tree_with_lookup_text_and_grids_and_actions<
    F,
    C,
    B,
    L,
    T,
    I,
    G,
    A,
    R,
    H,
>(
    roots: &[WidgetId],
    lookup: F,
    children_of: C,
    bounds_of: B,
    labelled_of: L,
    text_of: T,
    run_ids: Option<TextRunAllocator<'_>>,
    items_of: I,
    item_ids: Option<ItemAllocator<'_>>,
    grids_of: G,
    grid_ids: Option<GridAllocator<'_>>,
    scale: f64,
    focused_widget: Option<WidgetId>,
    actions_of: A,
    item_row_of: R,
    heading_nodes: Option<&mut HeadingNodeMaps>,
    headings_of: H,
) -> accesskit::TreeUpdate
where
    // Card `w6-05b2-i` (Q5): the item key of a MOUNTED row node — its floated
    // publishing nodes are its item's children, not the host's.
    R: FnMut(WidgetId) -> Option<u64>,
    H: FnMut(WidgetId, &AxTextContent) -> Vec<openapp_a11y::AxTextHeading>,
    F: FnMut(WidgetId) -> Option<AccessibilityNode>,
    C: FnMut(WidgetId) -> Vec<WidgetId>,
    B: FnMut(WidgetId) -> Option<accesskit::Rect>,
    L: FnMut(WidgetId) -> AxRelations,
    T: FnMut(WidgetId) -> Option<AxTextContent>,
    I: FnMut(WidgetId) -> Option<AxItemCollection>,
    G: FnMut(WidgetId) -> Vec<(u64, openapp_a11y::AxGrid)>,
    A: FnMut(WidgetId, crate::AxActionTarget, &AccessibilityNode) -> crate::AxActionDeclarations,
{
    build_full_ax_tree_with_lookup_text_and_grids_and_actions_and_surfaces(
        roots,
        lookup,
        children_of,
        bounds_of,
        labelled_of,
        text_of,
        run_ids,
        items_of,
        item_ids,
        grids_of,
        grid_ids,
        scale,
        focused_widget,
        actions_of,
        item_row_of,
        heading_nodes,
        headings_of,
        None,
        |_| None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_full_ax_tree_with_lookup_text_and_grids_and_actions_and_surfaces<
    F,
    C,
    B,
    L,
    T,
    I,
    G,
    A,
    R,
    H,
    S,
>(
    roots: &[WidgetId],
    mut lookup: F,
    mut children_of: C,
    mut bounds_of: B,
    mut labelled_of: L,
    mut text_of: T,
    mut run_ids: Option<TextRunAllocator<'_>>,
    mut items_of: I,
    mut item_ids: Option<ItemAllocator<'_>>,
    mut grids_of: G,
    mut grid_ids: Option<GridAllocator<'_>>,
    scale: f64,
    focused_widget: Option<WidgetId>,
    mut actions_of: A,
    mut item_row_of: R,
    mut heading_nodes: Option<&mut HeadingNodeMaps>,
    mut headings_of: H,
    mut surface_ids: Option<TextSurfaceAllocator<'_>>,
    mut surfaces_of: S,
) -> accesskit::TreeUpdate
where
    // Card `w6-05b2-i` (Q5): the item key of a MOUNTED row node — its floated
    // publishing nodes are its item's children, not the host's.
    R: FnMut(WidgetId) -> Option<u64>,
    H: FnMut(WidgetId, &AxTextContent) -> Vec<openapp_a11y::AxTextHeading>,
    F: FnMut(WidgetId) -> Option<AccessibilityNode>,
    C: FnMut(WidgetId) -> Vec<WidgetId>,
    B: FnMut(WidgetId) -> Option<accesskit::Rect>,
    L: FnMut(WidgetId) -> AxRelations,
    T: FnMut(WidgetId) -> Option<AxTextContent>,
    I: FnMut(WidgetId) -> Option<AxItemCollection>,
    G: FnMut(WidgetId) -> Vec<(u64, openapp_a11y::AxGrid)>,
    A: FnMut(WidgetId, crate::AxActionTarget, &AccessibilityNode) -> crate::AxActionDeclarations,
    S: FnMut(WidgetId) -> Option<openapp_a11y::AxTextSurfaces>,
{
    // Collected (NodeId, Node) pairs for every AX-publishing widget reached
    // in the walk, plus the synthesized window root appended at the end.
    let mut nodes: Vec<(accesskit::NodeId, accesskit::Node)> = Vec::new();
    // The window root's direct children — the AX-publishing widgets that have
    // no AX-publishing ancestor (the top of each published subtree).
    let mut root_children: Vec<accesskit::NodeId> = Vec::new();
    // Guard against cycles / re-visits in a malformed arena (defensive — the
    // arena is a tree, but `children()` impls are widget-authored).
    let mut visited: HashSet<WidgetId> = HashSet::new();
    // dangling-relation gate (a11y-airtight) — `(index into `nodes`, source)`
    // for every emitted widget node; relations are attached in the second pass
    // below, gated on the FULL emitted set.
    let mut deferred_relations: Vec<(usize, WidgetId)> = Vec::new();

    // Walk the arena subtree under `start`, emitting a Node for each
    // AX-publishing widget and wiring its AX-publishing children. Returns the
    // NodeId of `start` IFF `start` itself publishes an AX node (so the caller
    // can decide whether to attach it under the window root or recurse past
    // a non-publishing wrapper into its children). Iterative worklist over an
    // explicit stack to avoid closure-recursion borrow issues.
    //
    // Algorithm: a widget that publishes becomes a node parented under either
    // the window root (if it is a top-of-subtree publisher) or its nearest
    // publishing ancestor (handled by the parent's `push_child`). A widget
    // that does NOT publish is transparent — its AX-publishing descendants
    // float up to the nearest publishing ancestor / the window root.
    // Relation edges (`labelled_of`) are NOT resolved in the walk: they are
    // attached in a SECOND pass once the whole snapshot is collected, so the
    // dangling gate can test each target against the FULL emitted set (a label
    // reached later in the walk — or not reachable at all — is unknown at the
    // moment its source is emitted). `deferred` records `(index into `nodes`,
    // source WidgetId)` for every emitted widget node.
    #[allow(clippy::too_many_arguments)]
    fn collect<F, C, B, T, I, G, A, R, H, S>(
        start: WidgetId,
        lookup: &mut F,
        children_of: &mut C,
        bounds_of: &mut B,
        text_of: &mut T,
        run_ids: &mut Option<TextRunAllocator<'_>>,
        items_of: &mut I,
        item_ids: &mut Option<ItemAllocator<'_>>,
        grids_of: &mut G,
        grid_ids: &mut Option<GridAllocator<'_>>,
        actions_of: &mut A,
        item_row_of: &mut R,
        scale: f64,
        nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
        visited: &mut HashSet<WidgetId>,
        deferred: &mut Vec<(usize, WidgetId)>,
        routed: &mut Vec<(u64, Vec<accesskit::NodeId>)>,
        heading_nodes: &mut Option<&mut HeadingNodeMaps>,
        headings_of: &mut H,
        surface_ids: &mut Option<TextSurfaceAllocator<'_>>,
        surfaces_of: &mut S,
    ) -> Vec<accesskit::NodeId>
    where
        R: FnMut(WidgetId) -> Option<u64>,
        H: FnMut(WidgetId, &AxTextContent) -> Vec<openapp_a11y::AxTextHeading>,
        S: FnMut(WidgetId) -> Option<openapp_a11y::AxTextSurfaces>,
        F: FnMut(WidgetId) -> Option<AccessibilityNode>,
        C: FnMut(WidgetId) -> Vec<WidgetId>,
        B: FnMut(WidgetId) -> Option<accesskit::Rect>,
        T: FnMut(WidgetId) -> Option<AxTextContent>,
        I: FnMut(WidgetId) -> Option<AxItemCollection>,
        G: FnMut(WidgetId) -> Vec<(u64, openapp_a11y::AxGrid)>,
        A: FnMut(
            WidgetId,
            crate::AxActionTarget,
            &AccessibilityNode,
        ) -> crate::AxActionDeclarations,
    {
        if !visited.insert(start) {
            return Vec::new();
        }
        match lookup(start) {
            Some(ax_node) => {
                // `start` publishes: emit its node and recurse into its
                // AX-publishing children, attaching each returned child id.
                let node_id = WindowAxState::node_id_for(start);
                let mut node = ax_node_to_accesskit_a11y(&ax_node);
                if surface_ids.is_none() {
                    actions_of(start, crate::AxActionTarget::Node, &ax_node).apply_to(&mut node);
                }
                // Geometry: attach the committed on-screen rect so VoiceOver can
                // navigate onto this control (see `attach_bounds`). This is the
                // activation snapshot `request_initial_tree` hands VoiceOver.
                attach_bounds(&mut node, start, bounds_of);
                // Relation edges (Card A/G) are DEFERRED — the activation
                // snapshot must carry them so the AT client resolves names from
                // frame 1, but only to targets actually EMITTED into this
                // self-contained snapshot (see `attach_relations` + the second
                // pass after the walk).
                // The container's window-mapped, scaled box — the shared anchor
                // for BOTH synthetic-child families (see the incremental arm).
                let parent_bounds = bounds_of(start);
                // Seam #5 — synthetic TextRun children (stable ids shared
                // with the incremental publisher via `run_ids`).
                if let (Some(alloc), Some(surfaces)) = (run_ids.as_mut(), surface_ids.as_mut()) {
                    let content = text_of(start);
                    let header_data = content
                        .as_ref()
                        .map(|c| headings_of(start, c))
                        .unwrap_or_default();
                    let mut empty_headings = HashMap::new();
                    let headings = heading_nodes.as_deref_mut().unwrap_or(&mut empty_headings);
                    text_surfaces::attach(
                        &mut node,
                        &ax_node,
                        content,
                        &header_data,
                        surfaces_of(start),
                        start,
                        parent_bounds,
                        scale,
                        alloc,
                        headings,
                        surfaces.state,
                        &mut Vec::new(),
                        nodes,
                        None,
                        actions_of,
                    );
                } else {
                    if let Some(content) = text_of(start) {
                        let header_data = headings_of(start, &content);
                        let mut empty_headers = HashMap::new();
                        let header_ids = match heading_nodes.as_deref_mut() {
                            Some(map) if !header_data.is_empty() || map.contains_key(&start) => {
                                map.entry(start).or_default()
                            }
                            _ => &mut empty_headers,
                        };
                        if let Some(alloc) = run_ids.as_mut() {
                            let ids = alloc.map.entry(start).or_default();
                            // The activation snapshot has no drop channel; a
                            // shrunk run count simply truncates (the snapshot
                            // is self-contained — unreferenced ids never enter
                            // the consumer).
                            let mut dropped = Vec::new();
                            attach_text_runs(
                                &mut node,
                                &content,
                                AxTextOwner::Primary(start),
                                parent_bounds,
                                scale,
                                ids,
                                alloc.next,
                                alloc.owner,
                                &mut dropped,
                                nodes,
                                // Card P4: the full-tree activation snapshot is
                                // self-contained — it MUST emit every run node, so
                                // it passes no version gate (never skips).
                                None,
                                &header_data,
                                header_ids,
                                &mut |key| {
                                    actions_of(
                                        start,
                                        crate::AxActionTarget::InlineText(key),
                                        &ax_node,
                                    )
                                },
                            );
                        }
                    }
                }
                // container-item-nodes — attached after the children walk below
                // (card `w6-05b2-i`, Q5: it routes each MOUNTED row's nodes to
                // its item).
                // grid-item-nodes — synthetic nested Grid/Row/Cell descendants
                // (stable ids shared with the incremental publisher via
                // `grid_ids`). Self-contained snapshot (no drop channel); a
                // shrunk grid's vanished ids are simply not referenced.
                // (Attached after the children walk below, card `w6-05b3b`:
                // a grid cell parents its mounted widget cell's nodes.)
                let grids = grids_of(start);
                let mut direct: Vec<accesskit::NodeId> = Vec::new();
                let mut item_children: HashMap<u64, Vec<accesskit::NodeId>> = HashMap::new();
                // w6-05b2-i — a mounted row whose item is not published (an
                // overscan row off screen) publishes nothing: its nodes would
                // have no parent in the tree. Card `w6-05b3b` — nor does one
                // whose key is no grid cell's.
                let collection = items_of(start);
                let mut published_keys: HashSet<u64> = collection
                    .iter()
                    .flat_map(|c| c.items.iter().map(|item| item.key))
                    .collect();
                published_keys.extend(grid_cell_keys(&grids));
                // Rows found under a transparent descendant (a sheet's
                // quadrant), routed to this publishing host by their key.
                let mut routed: Vec<(u64, Vec<accesskit::NodeId>)> = Vec::new();
                for child in children_of(start) {
                    let row_key = item_row_of(child);
                    if row_key.is_some_and(|key| !published_keys.contains(&key)) {
                        continue;
                    }
                    let ids = collect(
                        child,
                        lookup,
                        children_of,
                        bounds_of,
                        text_of,
                        run_ids,
                        items_of,
                        item_ids,
                        grids_of,
                        grid_ids,
                        actions_of,
                        item_row_of,
                        scale,
                        nodes,
                        visited,
                        deferred,
                        &mut routed,
                        heading_nodes,
                        headings_of,
                        surface_ids,
                        surfaces_of,
                    );
                    match row_key {
                        Some(key) => item_children.entry(key).or_default().extend(ids),
                        None => direct.extend(ids),
                    }
                }
                for (key, ids) in routed {
                    if published_keys.contains(&key) {
                        item_children.entry(key).or_default().extend(ids);
                    }
                }
                if !grids.is_empty() {
                    if let Some(alloc) = grid_ids.as_mut() {
                        let mut dropped = Vec::new();
                        attach_grids(
                            &mut node,
                            &grids,
                            start,
                            parent_bounds,
                            scale,
                            alloc.map,
                            alloc.next,
                            &mut dropped,
                            nodes,
                            &item_children,
                            actions_of,
                        );
                    }
                }
                // container-item-nodes — synthetic per-item children (stable
                // ids shared with the incremental publisher via `item_ids`). The
                // activation snapshot is self-contained (no drop channel); a
                // shrunk window's vanished ids are simply not referenced.
                if let Some(alloc) = item_ids.as_mut() {
                    record_item_focus(
                        alloc.focus,
                        start,
                        collection.as_ref().and_then(|c| c.focus).or_else(|| {
                            grids
                                .iter()
                                .flat_map(|(_, g)| &g.rows)
                                .find_map(|row| row.cells.focus)
                        }),
                    );
                }
                if let Some(collection) = collection {
                    if let Some(alloc) = item_ids.as_mut() {
                        let mut dropped = Vec::new();
                        attach_items(
                            &mut node,
                            &collection,
                            start,
                            parent_bounds,
                            scale,
                            alloc.map,
                            alloc.next,
                            alloc.owner,
                            &mut dropped,
                            nodes,
                            actions_of,
                            ax_node.state.disabled,
                            &item_children,
                        );
                    }
                }
                for cid in direct {
                    node.push_child(cid);
                }
                deferred.push((nodes.len(), start));
                nodes.push((node_id, node));
                vec![node_id]
            }
            None => {
                // `start` is transparent: its AX-publishing descendants float
                // up to `start`'s caller (nearest publishing ancestor / root).
                let mut floated: Vec<accesskit::NodeId> = Vec::new();
                // `children_of` here is the UNFILTERED arena children (the
                // production `children_of` filters to AX-publishers; a
                // transparent wrapper must still be descended THROUGH, so the
                // runtime passes the unfiltered walker for the full-tree
                // build — see `Runtime::publish_full_ax_tree`).
                for child in children_of(start) {
                    // Card `w6-05b3b` — a mounted row under a transparent
                    // node publishes under its nearest publishing host's
                    // item or grid cell, never floated as a plain child.
                    let row_key = item_row_of(child);
                    let ids = collect(
                        child,
                        lookup,
                        children_of,
                        bounds_of,
                        text_of,
                        run_ids,
                        items_of,
                        item_ids,
                        grids_of,
                        grid_ids,
                        actions_of,
                        item_row_of,
                        scale,
                        nodes,
                        visited,
                        deferred,
                        routed,
                        heading_nodes,
                        headings_of,
                        surface_ids,
                        surfaces_of,
                    );
                    match row_key {
                        Some(key) => routed.push((key, ids)),
                        None => floated.extend(ids),
                    }
                }
                floated
            }
        }
    }

    // Walk every root subtree (connected tree first, then detached
    // popup-stack overlays in stack order); the `visited` guard makes a
    // duplicate root harmless.
    for root_id in roots {
        root_children.extend(collect(
            *root_id,
            &mut lookup,
            &mut children_of,
            &mut bounds_of,
            &mut text_of,
            &mut run_ids,
            &mut items_of,
            &mut item_ids,
            &mut grids_of,
            &mut grid_ids,
            &mut actions_of,
            &mut item_row_of,
            scale,
            &mut nodes,
            &mut visited,
            &mut deferred_relations,
            // A row with no publishing host above it publishes nothing.
            &mut Vec::new(),
            &mut heading_nodes,
            &mut headings_of,
            &mut surface_ids,
            &mut surfaces_of,
        ));
    }

    // ── dangling-relation gate: attach relation edges now that the emitted set
    // is final ────────────────────────────────────────────────────────────
    //
    // The activation snapshot is SELF-CONTAINED: every node must be the root or
    // a child of a listed node, and every relation NodeId must be provided by
    // the update or `accesskit_consumer` panics its relation iterators the
    // moment VoiceOver reads the control (the overlay-orphan P0 crash class). A
    // relation target is emitted iff its `WidgetId` was reached and published
    // by the walk above — `emitted`. A target that resolves via `lookup` but is
    // NOT reachable in this snapshot (e.g. a closed popup's label held by id
    // but pruned from the visible children) has its relation OMITTED, never
    // dangled. See `attach_relations`.
    let emitted: HashSet<WidgetId> = deferred_relations.iter().map(|(_, w)| *w).collect();
    for (idx, source) in &deferred_relations {
        attach_relations(
            &mut nodes[*idx].1,
            *source,
            &mut labelled_of,
            &mut |target| emitted.contains(&target),
        );
    }

    // Synthesize the window root that parents the top-level published nodes.
    let mut window_root = accesskit::Node::new(accesskit::Role::Window);
    for cid in &root_children {
        window_root.push_child(*cid);
    }
    nodes.push((AX_WINDOW_ROOT_NODE_ID, window_root));

    if let (Some(alloc), Some(surfaces)) = (run_ids.as_mut(), surface_ids.as_mut()) {
        surfaces
            .state
            .shed_missing(&emitted, alloc.owner, None, &mut Vec::new());
        surfaces
            .published_nodes
            .retain(|widget, _| emitted.contains(widget));
        for widget in &emitted {
            surfaces
                .published_nodes
                .insert(*widget, WindowAxState::node_id_for(*widget));
        }
        // Seed the existing reverse edges from this exact full publication.
        // Synthetic text/item/grid nodes carry the nearest publishing widget
        // through the walk; their NodeIds never become guessed WidgetIds.
        let real: HashMap<_, _> = surfaces
            .published_nodes
            .iter()
            .map(|(widget, node)| (*node, *widget))
            .collect();
        let graph: HashMap<_, _> = nodes
            .iter()
            .map(|(id, node)| (*id, node.children()))
            .collect();
        surfaces.parent_of.clear();
        let mut pending = vec![(AX_WINDOW_ROOT_NODE_ID, None)];
        while let Some((id, parent)) = pending.pop() {
            let nearest = if let Some(widget) = real.get(&id).copied() {
                if let Some(parent) = parent {
                    surfaces.parent_of.insert(widget, parent);
                }
                Some(widget)
            } else {
                parent
            };
            if let Some(children) = graph.get(&id) {
                pending.extend(children.iter().map(|child| (*child, nearest)));
            }
        }
    }

    // Focus: the focused widget's published node if it has one, else the
    // window root (the contract requires `focus` to name a node in the tree).
    let focus = focused_widget
        .filter(|id| emitted.contains(id))
        .map(|id| {
            item_ids
                .as_ref()
                .and_then(|a| item_focus(a.focus, a.map, grid_ids.as_ref().map(|g| &*g.map), id))
                .unwrap_or_else(|| {
                    surface_ids
                        .as_ref()
                        .map_or_else(|| WindowAxState::node_id_for(id), |a| a.state.focus(id))
                })
        })
        .unwrap_or(AX_WINDOW_ROOT_NODE_ID);

    accesskit::TreeUpdate {
        nodes,
        tree: Some(accesskit::Tree::new(AX_WINDOW_ROOT_NODE_ID)),
        tree_id: accesskit::TreeId::ROOT,
        focus,
    }
}

// ─────────────────────────────────────────────────────────────────────
// Channel-poll seam — AT-thread `ActionRequest` forwarding
// ─────────────────────────────────────────────────────────────────────

/// Per-window router for AccessKit `ActionRequest`s crossing the
/// AT-thread → main-thread seam.
///
/// # Internal shape
///
/// - `sender: Sender<ActionRequest>` — non-blocking channel sender.
///   Cloned into the AT-thread closure created by
///   [`register_action_handler`]; the closure invokes
///   `sender.send(req)` for every `accesskit::ActionRequest` invoked
///   from the OS's AX thread.
/// - `receiver: Mutex<Receiver<ActionRequest>>` — main-thread drain
///   point. The `Mutex` wrapper is **not** for cross-thread locking
///   (the Receiver is single-consumer); it's purely to satisfy the
///   `&self` ergonomic constraint on
///   [`drain_pending_actions`]'s `&ActionRequestRouter` signature
///   (the receiver must be borrowed mutably to drain `try_iter`, but
///   the diagnostic shape clones the router into an `Arc` and the
///   main thread drains through `&Router`). The Mutex never contends
///   because only the main thread drains; this is a `RefCell` for
///   `Send` types.
///
/// # Why `std::sync::mpsc` and not `crossbeam_channel`
///
/// See the module rustdoc's "Channel-poll seam choice" section.
pub struct ActionRequestRouter {
    sender: Sender<AxActionRequest>,
    receiver: Mutex<Receiver<AxActionRequest>>,
    /// The main-thread handler captured at registration time. Invoked
    /// once per drained `ActionRequest` by [`drain_pending_actions`].
    /// `Box<dyn Fn(...) + Send + Sync>` so the router itself is
    /// `Send + Sync` (`Arc<ActionRequestRouter>` requires both).
    handler: Box<dyn Fn(AxActionRequest) + Send + Sync + 'static>,
    /// Count of `ActionRequest`s enqueued by [`at_thread_send`] but not
    /// yet removed by [`drain_pending_actions`].
    ///
    /// # Why an atomic counter and not a channel peek
    ///
    /// `std::sync::mpsc::Receiver` has **no non-consuming poll** — the
    /// only way to learn whether anything is queued is to drain it. The
    /// `about_to_wait` wake predicate
    /// (`crates/openapp-widget/src/app.rs:1585`) must be able to ask "is
    /// an inbound action pending?" WITHOUT draining (draining is the
    /// per-frame `Runtime::tick` step-1a job, not the wake check), so the
    /// router tracks the pending count out-of-band: [`at_thread_send`]
    /// `fetch_add`s on a successful send, [`drain_pending_actions`]
    /// `fetch_sub`s the drained count, and
    /// [`ActionRequestRouter::has_pending_actions`] is a single relaxed
    /// `load != 0`. `AtomicUsize` is `Send + Sync`, so adding it keeps
    /// the router `Send + Sync` (load-bearing — the router lives behind
    /// `Arc<ActionRequestRouter>` and the Windows-correct off-thread
    /// `at_thread_send` requires `Sync`).
    pending: AtomicUsize,
}

impl std::fmt::Debug for ActionRequestRouter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Custom impl because `Box<dyn Fn(...)>` is not `Debug`. Field
        // names match the struct shape; the handler is represented as
        // an opaque `<closure>` marker per the canonical `Box<dyn Fn>`
        // debug-printing convention.
        f.debug_struct("ActionRequestRouter")
            .field("sender", &"<Sender<ActionRequest>>")
            .field("receiver", &"<Mutex<Receiver<ActionRequest>>>")
            .field("handler", &"<closure>")
            .field("pending", &self.pending.load(Ordering::Relaxed))
            .finish()
    }
}

impl ActionRequestRouter {
    /// AT-thread entry point — non-blocking channel send.
    ///
    /// Production wires `accesskit_macos::Adapter` to invoke a
    /// `Box<dyn Fn(ActionRequest) + Send>` whose body calls this
    /// method. The send is non-blocking (mpsc unbounded channel);
    /// p99 latency stays well under the 100µs budget. If the send
    /// fails (receiver dropped — the
    /// owning window closed), the request is silently dropped per
    /// the "lossy on shutdown" contract.
    ///
    /// # Re-entrancy note
    ///
    /// This method does NOT invoke any user-supplied closure or
    /// signal API — it only calls `Sender::send`, which is a pure
    /// non-blocking enqueue. Safe to call from any thread; safe to
    /// call concurrently from N threads (a diagnostic test exercises
    /// 10 threads × 10000 sends).
    pub fn at_thread_send(&self, req: impl Into<AxActionRequest>) {
        let req = req.into();
        // Silently drop on send failure (receiver closed); the
        // production contract is "AT thread never blocks", not "AT
        // thread never loses messages on shutdown".
        //
        // Bump the pending counter ONLY on a successful send so a send
        // that fails on a closed receiver does not over-count (the wake
        // predicate would otherwise spin on a phantom pending action
        // that no drain can ever subtract). `Release` so the increment
        // happens-after the enqueue is visible to a draining main thread
        // that pairs it with an `Acquire` load — see
        // [`ActionRequestRouter::has_pending_actions`].
        if self.sender.send(req).is_ok() {
            self.pending.fetch_add(1, Ordering::Release);
        }
    }

    /// Non-draining poll for the `about_to_wait` wake predicate:
    /// `true` iff at least one `ActionRequest` is
    /// queued but not yet drained.
    ///
    /// `std::sync::mpsc::Receiver` has no non-consuming poll, so this
    /// reads the out-of-band `pending` counter (`Acquire`, pairing the
    /// `Release` `fetch_add` in [`at_thread_send`](crate::accessibility_publish::ActionRequestRouter::at_thread_send)) instead of touching
    /// the channel. Cheap (a single atomic load) — same per-quiescence
    /// cost class as `SignalRuntime::has_pending`, so it is safe to call
    /// once per event-loop quiescence. The wake predicate folds this over
    /// the per-window runtimes via `Runtime::has_pending_ax_actions`.
    pub fn has_pending_actions(&self) -> bool {
        self.pending.load(Ordering::Acquire) != 0
    }
}

/// Register a per-window main-thread handler for AccessKit
/// `ActionRequest`s. Returns an [`ActionRequestRouter`] whose
/// [`ActionRequestRouter::at_thread_send`] is the channel-send entry
/// point handed to `accesskit_macos::Adapter`'s `ActionHandler`.
///
/// # Mechanism
///
/// 1. Allocate a `std::sync::mpsc::channel::<accesskit::ActionRequest>()`
///    (unbounded, non-blocking, MPSC).
/// 2. Wrap the `main_thread_handler` in a `Box<dyn Fn + Send + Sync>`
///    so [`drain_pending_actions`] can invoke it through `&self`.
/// 3. Return the router holding `(Sender, Mutex<Receiver>, handler)`.
///
/// # Bound rationale
///
/// `F: Fn(accesskit::ActionRequest) + Send + Sync + 'static`:
///
/// - `Send` — the handler is conceptually invoked on the main thread
///   but the `ActionRequestRouter` may be stored inside `Arc<...>`
///   and shared across threads (the diagnostic does this); `Send`
///   ensures the closure can cross the `Arc` boundary at construction.
/// - `Sync` — same rationale; an `Arc<Router>` requires `Router: Sync`,
///   which requires every field to be `Sync`. `Box<dyn Fn + Sync>`
///   satisfies this.
/// - `'static` — the router outlives the registration site; the
///   closure must not capture borrowed state.
pub fn register_action_handler<F>(main_thread_handler: F) -> ActionRequestRouter
where
    F: Fn(AxActionRequest) + Send + Sync + 'static,
{
    let (sender, receiver) = channel::<AxActionRequest>();
    ActionRequestRouter {
        sender,
        receiver: Mutex::new(receiver),
        handler: Box::new(main_thread_handler),
        pending: AtomicUsize::new(0),
    }
}

/// Drain every `ActionRequest` queued by AT-thread
/// [`ActionRequestRouter::at_thread_send`] calls since the last drain
/// and invoke the registered main-thread handler for each. Returns
/// the drained requests in arrival order.
///
/// # When called
///
/// Production calls this once per frame, at step 1 of frame N+1 —
/// the AT-thread sends accumulated during frame N
/// (after step 10's `update_if_active` exposed the new tree to AT
/// clients) get dispatched at the top of the next frame.
///
/// # Mechanism
///
/// 1. Acquire the `Mutex<Receiver>` (uncontended on the main thread).
/// 2. Drain via `Receiver::try_iter` (non-blocking; returns every
///    queued request without waiting).
/// 3. Invoke the captured `handler` once per request.
/// 4. Return the drained vec for callers that want to inspect the
///    drained set (e.g., the diagnostic's assertion path).
///
/// # Why return the vec instead of returning unit
///
/// The diagnostic test asserts on `drained.len()` to prove the
/// channel delivered every send (reverting
/// `register_action_handler` to a no-op makes `drained.len()
/// == 0`, failing the test). The production wiring discards the
/// returned vec but the inspection seam is the load-bearing
/// witness path.
pub fn drain_pending_actions(router: &ActionRequestRouter) -> Vec<AxActionRequest> {
    // Acquire the receiver lock. Uncontended in production (only the
    // main thread drains); the Mutex is for `&self` ergonomic
    // satisfaction, not cross-thread locking — see ActionRequestRouter
    // rustdoc § "Internal shape".
    let receiver = router
        .receiver
        .lock()
        .expect("ActionRequestRouter receiver lock poisoned");
    let drained: Vec<AxActionRequest> = receiver.try_iter().collect();
    drop(receiver);
    // Subtract exactly the number drained from the pending counter (NOT
    // `store(0)`): an `at_thread_send` racing this drain — possible on
    // Windows where `do_action` may arrive off the window thread — may
    // `fetch_add` a request AFTER `try_iter` stopped but BEFORE this
    // subtract. `fetch_sub(drained.len())` removes only what THIS drain
    // took, leaving that concurrently-added request counted so the next
    // wake check still sees it; a `store(0)` would under-count and strand
    // it on an idle window. `Release` pairs with the `Acquire` load in
    // [`ActionRequestRouter::has_pending_actions`].
    if !drained.is_empty() {
        router.pending.fetch_sub(drained.len(), Ordering::Release);
    }
    // Invoke the main-thread handler for each drained request.
    for req in &drained {
        (router.handler)(req.clone());
    }
    drained
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::WidgetId;
    use std::num::NonZeroU64;

    fn wid(raw: u64) -> WidgetId {
        WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero"))
    }

    #[test]
    fn window_ax_state_new_is_empty() {
        let state = WindowAxState::new();
        assert!(state.ax_dirty_set.is_empty());
        assert!(state.ax_published_nodes.is_empty());
        assert!(state.ax_dropped_this_frame.is_empty());
        assert!(!state.focus_changed_this_frame);
    }

    /// `Default` must NOT zero-init the node-id allocators (a derived
    /// `Default` would, minting `NodeId(0)` — the reserved window root — as
    /// the first synthesized child id). It mirrors `new()`.
    #[test]
    fn default_seeds_node_id_allocators_like_new_never_node_id_zero() {
        let d = WindowAxState::default();
        let n = WindowAxState::new();
        assert_eq!(
            d.next_text_run_node_id, n.next_text_run_node_id,
            "Default text-run allocator must match new()"
        );
        assert_eq!(d.next_item_node_id, n.next_item_node_id);
        assert_eq!(d.next_grid_node_id, n.next_grid_node_id);
        // The reserved window-root id is NodeId(0); no minted child may start
        // there. All synthetic-child allocators seed strictly above it.
        assert_eq!(AX_WINDOW_ROOT_NODE_ID, accesskit::NodeId(0));
        assert_ne!(d.next_text_run_node_id, 0, "first text-run id != root");
        assert_ne!(d.next_item_node_id, 0, "first item id != root");
        assert_ne!(d.next_grid_node_id, 0, "first grid id != root");
    }

    #[test]
    fn publish_emits_one_node_per_dirty_widget_and_clears_set() {
        let mut state = WindowAxState::new();
        state.ax_dirty_set.insert(wid(7));
        state.ax_dirty_set.insert(wid(11));
        let update = publish_ax_incremental(&mut state);
        assert_eq!(update.nodes.len(), 2, "one node per dirty widget");
        assert!(
            state.ax_dirty_set.is_empty(),
            "dirty set cleared post-publish"
        );
        assert_eq!(state.ax_published_nodes.len(), 2);
    }

    #[test]
    fn publish_drains_dropped_this_frame() {
        let mut state = WindowAxState::new();
        let widget = wid(42);
        let node_id = accesskit::NodeId(0xC0FFEE);
        state.ax_published_nodes.insert(widget, node_id);
        state.ax_dropped_this_frame.push(node_id);
        let _update = publish_ax_incremental(&mut state);
        assert!(
            !state.ax_published_nodes.contains_key(&widget),
            "dropped widget evicted"
        );
        assert!(
            state.ax_dropped_this_frame.is_empty(),
            "dropped-this-frame drained"
        );
    }

    #[test]
    fn with_lookup_emits_real_node_for_found_widget() {
        let mut state = WindowAxState::new();
        state.ax_dirty_set.insert(wid(3));
        let update = publish_ax_incremental_with_lookup(
            &mut state,
            |_id| {
                Some(
                    AccessibilityNode::new(openapp_a11y::AxRole::Button)
                        .with_name(Some("Click".to_string())),
                )
            },
            |_id| Vec::new(),
            |_id| None,
            |_id| AxRelations::default(),
            None,
        );
        assert_eq!(update.nodes.len(), 1);
        let (_node_id, node) = &update.nodes[0];
        assert_eq!(node.role(), accesskit::Role::Button);
        assert_eq!(node.label(), Some("Click"));
    }

    #[test]
    fn with_lookup_attaches_bounds_from_bounds_closure() {
        // The builder must stamp the `bounds_of`-resolved rect onto the
        // translated node (the VoiceOver-navigation fix). A boundless publish
        // would report NSRect::ZERO on macOS and be unreachable by VO.
        let mut state = WindowAxState::new();
        state.ax_dirty_set.insert(wid(7));
        let rect = accesskit::Rect {
            x0: 10.0,
            y0: 20.0,
            x1: 110.0,
            y1: 52.0,
        };
        let update = publish_ax_incremental_with_lookup(
            &mut state,
            |_id| {
                Some(
                    AccessibilityNode::new(openapp_a11y::AxRole::Button)
                        .with_name(Some("Click".to_string())),
                )
            },
            |_id| Vec::new(),
            move |_id| Some(rect),
            |_id| AxRelations::default(),
            None,
        );
        let (_node_id, node) = &update.nodes[0];
        assert_eq!(
            node.bounds(),
            Some(rect),
            "the builder must attach the bounds_of-resolved rect to the node"
        );
    }

    #[test]
    fn with_lookup_none_removes_from_published() {
        let mut state = WindowAxState::new();
        let widget = wid(5);
        let pre_node_id = accesskit::NodeId(42);
        state.ax_published_nodes.insert(widget, pre_node_id);
        state.ax_dirty_set.insert(widget);
        let _update = publish_ax_incremental_with_lookup(
            &mut state,
            |_id| None,
            |_id| Vec::new(),
            |_id| None,
            |_id| AxRelations::default(),
            None,
        );
        assert!(
            !state.ax_published_nodes.contains_key(&widget),
            "None-returning widget evicted from ax_published_nodes"
        );
    }

    #[test]
    fn channel_seam_delivers_action_requests() {
        let router = register_action_handler(|_req| {});
        for i in 1..=5_u64 {
            router.at_thread_send(accesskit::ActionRequest {
                action: accesskit::Action::Click,
                // P4.11.1.1 (accesskit 0.23): `target` split into
                // `target_tree` + `target_node`; we only read the node.
                target_tree: accesskit::TreeId::ROOT,
                target_node: accesskit::NodeId(i),
                data: None,
            });
        }
        let drained = drain_pending_actions(&router);
        assert_eq!(drained.len(), 5);
    }
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_ax_run_count_for_test() {
    AX_TEXT_RUN_NODE_BUILDS.with(|c| c.set(0));
}
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_widget::accessibility_publish::text_run_builds",
        Affinity::OwnerThread,
        &["openapp_widget::accessibility_publish::AX_TEXT_RUN_NODE_BUILDS"],
        reset_ax_run_count_for_test,
    ))
}
#[test]
#[cfg(test)]
fn w606_registered_ax_run_slot_restores_actual_values() {
    AX_TEXT_RUN_NODE_BUILDS.with(|c| c.set(17));
    let mut r = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut r, crate::__test_resets()).unwrap();
    r.reset_selected(&["openapp_widget::accessibility_publish::text_run_builds"])
        .unwrap();
    assert_eq!(ax_text_run_node_builds_take(), 0);
}
