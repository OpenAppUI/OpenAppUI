//! The per-window **connected shadow tree** + arena-walk reconciler — the
//! AUTHORITATIVE layout tree.
//!
//! # What this is
//!
//! ONE connected [`taffy::TaffyTree`] keyed by REAL arena [`WidgetId`]s
//! (never the synthetic declaration-order mint),
//! containers as taffy parents of container nodes, the
//! **size-unpin rule** (only the root carries a definite size; every
//! non-root node is `Auto`), reconciled against the live arena topology
//! each pass and solved with ONE
//! [`taffy::TaffyTree::compute_layout_with_measure`] per root.
//!
//! # This tree IS the bounds source
//!
//! `Runtime::layout` drives this tree every pass: `reconcile` builds it
//! from the arena topology + each widget's first-class
//! `Widget::taffy_style_contribution` / `measure_context` (no old-driver
//! capture), `solve` runs the per-root `compute_layout_with_measure` (plus
//! the scroll-content, natural-measure, and structural-placement post-solve
//! passes), and the runtime's commit walk writes every `WidgetBounds` from
//! the resolved geometry and fires the re-homed commit-walk side-effect
//! hooks (commit-rect-then-fire, once per pass). The standing
//! parity harness
//! (`crates/openapp-widgets/tests/seam_14/seam_p415_shadow_parity_harness.rs`)
//! and the `shadow_*_for_test` accessors observe the same production
//! reconciler.
//!
//! # First-class style source
//!
//! Shadow styles come from each widget's own
//! `Widget::taffy_style_contribution`,
//! NOT from a capture of a separate live driver. One deliberate transform
//! remains: the container
//! size-pin is STRIPPED on every non-root node (size → `Auto`) and
//! re-applied ONLY on the root (pinned to the viewport). That is the
//! size-unpin rule: pinning a non-root container would degenerate the
//! connected solve back into frozen-pre-measure semantics.
//!
//! Distinct from the persistent per-widget `Runtime.taffy` node tree (node
//! persistence + the C61 constraints cache): this connected tree is the one
//! that resolves and commits `WidgetBounds`.
//!
//! # Overlay exclusion
//!
//! The reconciler walks the arena from the window ROOT via
//! [`crate::Widget::children`] ONLY. It never visits the popup / dialog
//! / find-bar / menu channels, so overlay content is structurally
//! EXCLUDED from the connected tree — exactly what
//! `guard_p415_overlay_window_tree_exclusion.rs` gates. Overlays remain
//! separate passes; each mounted modal retains its own tree.

use crate::WidgetInternals;
use std::cell::RefCell;
#[cfg(any(test, debug_assertions, feature = "__test-support"))]
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use openapp_geo::{finitize_length, LayoutDirection, Size, WidgetId};
use openapp_style::{ComputedStyle, ScopedTheme};

use crate::layout::{MeasureInput, Measured, WindowNodeCtx};
use crate::MeasureMemo;
use crate::WidgetArena;

#[cfg(any(test, debug_assertions, feature = "__test-support"))]
mod commit_geometry;
#[cfg(any(test, debug_assertions, feature = "__test-support"))]
pub(crate) mod owned_forest;

#[cfg(test)]
mod commit_geometry_tests;

#[cfg(test)]
thread_local! {
    static FORCE_COMMIT_GEOMETRY_CHECK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(debug_assertions)]
pub(crate) fn commit_geometry_check_enabled() -> bool {
    let enabled = openapp_env::env_flag("OPENAPP_COMMIT_DUAL_WALK", openapp_env::Default::Off);
    #[cfg(test)]
    let enabled = enabled || FORCE_COMMIT_GEOMETRY_CHECK.with(|value| value.get());
    enabled
}

/// Force the real production hook only for this test worker invocation.
/// The private guard cannot cross threads and restores nesting on unwind.
#[cfg(all(test, debug_assertions))]
fn with_commit_geometry_check<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool, std::marker::PhantomData<std::rc::Rc<()>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = FORCE_COMMIT_GEOMETRY_CHECK.try_with(|value| value.set(self.0));
        }
    }
    let previous = FORCE_COMMIT_GEOMETRY_CHECK.with(|value| value.replace(true));
    let _restore = Restore(previous, std::marker::PhantomData);
    f()
}

/// A shadow node's raw layout style, for the __test-support shadow
/// parity accessors on [`crate::Runtime`] (the parity harness compares the
/// styles the bridge stamps).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub type ShadowNodeStyle = taffy::Style;

#[cfg(any(test, debug_assertions, feature = "__test-support"))]
thread_local! {
    /// Suppression sentinel for the
    /// in-`reconcile` debug dual-walk cross-check. Set (via
    /// [`SuppressCrossCheckGuard`]) for the duration of a reconcile that must
    /// NOT itself run the cross-check:
    ///   - [`ShadowTree::scratch_full_reconcile`]'s nested reconcile — running
    ///     the cross-check there would recursively spawn yet another scratch
    ///     reconcile → unbounded recursion / stack overflow;
    ///   - the `shadow_dual_walk_divergence_for_test` accessor's own
    ///     incremental reconcile — the accessor performs the comparison itself
    ///     and returns the diff, so the in-reconcile `debug_assert!` firing on a
    ///     deliberately-corrupt node (the negative-control leg) would abort
    ///     before the accessor could report `Some`.
    /// Only a reconcile OUTSIDE any such scope evaluates the cross-check (the
    /// real production `Runtime::layout` path).
    static SUPPRESS_CROSS_CHECK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    /// **__test-support — the content-floor measure witness.**
    ///
    /// The content-floor pass measures each child ON THE LIVE TREE, and the
    /// measuring solve overwrites that child's LAYOUT RECORD (size and location,
    /// final and unrounded) — the style comes back byte-exact, the record does
    /// not. The structural-placement pass then reads `tree.layout(child)` as the
    /// child's solved size, so a record the pass left behind is a box the
    /// placement carves from (measured: two children committed 0x0 instead of
    /// 40x40 and 20x20). The re-solve after the pass repairs it.
    ///
    /// With the witness on, [`ShadowTree::solve`] runs TWICE: once as production
    /// does, then — every node marked dirty, the placement gate re-armed — again
    /// from scratch with the measure SUPPRESSED (each container re-stamps the
    /// floor the first run cached). The second run is "a solve that never
    /// measured"; every node's style, final layout, unrounded layout and dirty
    /// bit must equal the first run's. Anything else is recorded by name. The
    /// next measure anyone adds to the live tree without its repair is caught
    /// here, not in a far-away geometry arm.
    static CONTENT_FLOOR_WITNESS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CONTENT_FLOOR_VIOLATIONS: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// `(children measured, re-solves the pass caused)` since the last take.
    static CONTENT_FLOOR_COUNTS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
    /// `(ShadowTree solves, widget leaf measures)` since the last
    /// take, over EVERY shadow tree on this thread: the window's persistent
    /// tree and any detached one (a modal's overlay solve). An idle frame must
    /// read `(0, 0)` — the content-floor counts above see only the floor pass.
    static LAYOUT_WORK_COUNTS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
    /// When armed, one `(walked, visited)` entry per reconcile on
    /// this thread: the widgets the topology walk visited and the widgets the
    /// reconcile's visit set restyled. `None` = disarmed (records nothing).
    static RECONCILE_WALK_LOG: std::cell::RefCell<Option<Vec<ReconcileWalk>>> =
        const { std::cell::RefCell::new(None) };
}

/// **__test-support** — one reconcile's work: `(walked, visited)`.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) type ReconcileWalk = (Vec<WidgetId>, Vec<WidgetId>);

/// **__test-support** — arm (`true`, starting an empty log) or disarm the
/// reconcile walk log on this thread. See [`RECONCILE_WALK_LOG`].
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn arm_reconcile_walk_log(on: bool) {
    RECONCILE_WALK_LOG.with(|l| *l.borrow_mut() = on.then(Vec::new));
}

/// **__test-support** — take the reconcile walk log since the last take
/// (empty when disarmed); the log stays armed.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn take_reconcile_walk_log() -> Vec<ReconcileWalk> {
    RECONCILE_WALK_LOG.with(|l| {
        l.borrow_mut()
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    })
}

/// **__test-support** — read AND reset `(solves, leaf measures)`. See
/// [`LAYOUT_WORK_COUNTS`].
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn take_layout_work_counts() -> (u64, u64) {
    LAYOUT_WORK_COUNTS.with(|c| c.replace((0, 0)))
}

/// **__test-support** — turn the content-floor measure witness on or off
/// for this thread. See [`CONTENT_FLOOR_WITNESS`].
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn set_content_floor_witness(on: bool) {
    CONTENT_FLOOR_WITNESS.with(|w| w.set(on));
}

/// **__test-support** — drain the witness's recorded violations.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn take_content_floor_violations() -> Vec<String> {
    CONTENT_FLOOR_VIOLATIONS.with(|v| std::mem::take(&mut *v.borrow_mut()))
}

/// **__test-support** — read AND reset `(children measured, re-solves)`.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn take_content_floor_counts() -> (u64, u64) {
    CONTENT_FLOOR_COUNTS.with(|c| c.replace((0, 0)))
}

/// One structural container's content-floor bookkeeping, keyed
/// by the container in [`ShadowTree::content_floor_mins`].
#[derive(Debug, Clone)]
struct ContentFloorState {
    /// The `min_size` the floor composes ON TOP of.
    base: taffy::Size<taffy::LengthPercentageAuto>,
    /// The `min_size` the pass last wrote.
    stamped: taffy::Size<taffy::LengthPercentageAuto>,
    /// Each contributing child's extent as last MEASURED. While the container
    /// stays clean the floor is re-combined from these under the widget's
    /// CURRENT rule (a gap may change without any child changing), so an idle
    /// frame measures nothing. `None` until first measured. Keyed by child,
    /// because the rule is a tree over child ids.
    extents: Option<Vec<(WidgetId, Size)>>,
    /// The width the placement had GIVEN each contributing child when it was
    /// measured (its height is measured there). A placement that gives one a
    /// different width — a split dragged, a window resized — re-measures
    /// the container, because a wrapping child's height moved with it.
    given: Vec<(WidgetId, f32)>,
}

/// RAII guard that suppresses the in-`reconcile`
/// debug dual-walk cross-check for the current thread while it is alive
/// (restored on `Drop`, panic-safe). See [`SUPPRESS_CROSS_CHECK`].
#[cfg(any(test, debug_assertions, feature = "__test-support"))]
pub(crate) struct SuppressCrossCheckGuard(());

#[cfg(any(test, debug_assertions, feature = "__test-support"))]
impl SuppressCrossCheckGuard {
    pub(crate) fn new() -> Self {
        SUPPRESS_CROSS_CHECK.with(|f| f.set(true));
        SuppressCrossCheckGuard(())
    }
}

#[cfg(any(test, debug_assertions, feature = "__test-support"))]
impl Drop for SuppressCrossCheckGuard {
    fn drop(&mut self) {
        SUPPRESS_CROSS_CHECK.with(|f| f.set(false));
    }
}

/// Root constraint policy supplied by the owning RootSolve request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RootSizing {
    Viewport,
    Intrinsic,
    ScrollContent { horizontal: bool },
}

/// The per-window connected shadow tree (Producer B, in production).
///
/// Keyed by REAL arena [`WidgetId`]s. Owns its own connected
/// [`taffy::TaffyTree`] distinct from the live driver's per-window tree
/// (the tree-ownership caveat, above). Built / reconciled / solved on
/// demand by the `Runtime::shadow_*_for_test` accessors; commits
/// nothing to `WidgetBounds`.
pub(crate) struct ShadowTree {
    /// The CONNECTED tree (containers as taffy parents of containers) —
    /// the thing the per-container bridge never builds.
    tree: taffy::TaffyTree<WindowNodeCtx>,
    /// REAL-`WidgetId` → shadow `NodeId`. The anti-Defect-B keying
    /// discipline: one node per reachable widget, never a
    /// synthetic declaration-order id.
    nodes: crate::widget_id_map::WidgetIdMap<taffy::NodeId>,
    /// Node-resolved declarations transported to the post-solve hooks.
    resolved_sizing: crate::widget_id_map::WidgetIdMap<crate::LayoutStyle>,
    /// Facts from this solve, consumed once by the commit pass: the leaves
    /// whose size door this reconcile asked. A door can stage new inputs
    /// (the window's scale, its direction) without changing the widget's
    /// rectangle, so their commit hook fires anyway.
    pub(crate) door_measured_leaves: HashSet<WidgetId>,
    /// The window root the reconcile walk starts from. `None` until the
    /// first reconcile observes a runtime root.
    root_widget: Option<WidgetId>,
    root_sizing: RootSizing,
    independent_roots: bool,
    /// **Layout direction** — the per-window resolved base
    /// [`LayoutDirection`] this pass solves against. Set by every
    /// [`Self::reconcile`] from the runtime's resolved direction (override >
    /// locale-default, never `Auto`), and read by
    /// [`Self::style_from_contribution`] to resolve the LOGICAL main-axis
    /// reversal (a `Row` under `Rtl` → `RowReverse`) and the LOGICAL
    /// container padding (`padding_start`/`padding_end` → physical left/right
    /// under the base direction). Defaults to [`LayoutDirection::Ltr`] until
    /// the first reconcile — byte-identical to the pre-i18n physical layout.
    direction: LayoutDirection,
    /// The device scale this pass solves at, carried into
    /// every leaf's [`crate::MeasureCtx`] beside [`Self::direction`].
    scale_factor: f32,
    /// The window root's rigid intrinsic, recorded when the
    /// reconcile visits the root (read by [`Self::measure_root_intrinsic`],
    /// which has no cascade to ask the leaf with).
    rigid_root: Option<(WidgetId, Size)>,
    /// **Scroll-content roots (the "per root" in one-solve-per-root).** Each
    /// entry is
    /// `(scroll_id, content_id, horizontal)`: a `ScrollArea`'s inner child
    /// (`content_id`) is solved as a SEPARATE root rather than as a flex child
    /// of the viewport node. The MAIN (Y) axis is always `MaxContent`
    /// (unbounded) so the content reports its natural stacked height and
    /// scrolls vertically. The CROSS (X) axis is governed by `horizontal` (the
    /// ScrollArea's `.horizontal(enabled)` flag, threaded from the
    /// `ScrollViewport` contribution): `true` ⇒ `MaxContent` (unbounded — wide
    /// content overflows and scrolls horizontally); `false` (the DEFAULT) ⇒
    /// `Definite(viewport.width)` (the viewport node's solved width — a
    /// `column(...)` fills the width, text wraps, `max_x ≡ 0`, vertical-only).
    /// The cross-axis viewport-width pin is the DEFAULT (`.horizontal(false)`);
    /// `.horizontal(true)` selects the unbounded cross axis.
    /// Re-derived from the live topology on every [`Self::reconcile`] (cleared
    /// + repopulated), so a removed / re-homed ScrollArea never leaves a stale
    /// root.
    scroll_content_roots: Vec<(WidgetId, WidgetId, bool)>,
    /// Per structural container, the `min_size` its content floor
    /// composes ON TOP of (`base`) and the value this pass last wrote
    /// (`stamped`).
    ///
    /// Without the base the floor is a RATCHET: `compose_min_floor` takes the
    /// larger, so composing against the LIVE `min_size` — which is this pass's
    /// own previous stamp — can only ever raise it, and a container whose
    /// child shrank would keep its old floor forever. The RECONCILE keeps the
    /// base honest: it carries `stamped` forward while the declaration is
    /// unchanged, and records a changed declaration as the new base. (A
    /// comparison against the live value cannot: a parent's placement wipes
    /// the live `min_size` on every solve.) The pass compares a new stamp
    /// against `stamped` to know whether the floor's VALUE moved.
    content_floor_mins: HashMap<WidgetId, ContentFloorState>,
    /// Every widget whose node the RECONCILE changed in a way a
    /// content-floor measure reads, since the pass last ran: a style change
    /// beyond the placement's own fields (see [`Self::is_floor_input_change`])
    /// or new content in a measured leaf. Each makes every structural
    /// container ABOVE it stale ([`Self::content_floor_stale`]); the pass
    /// drains the set.
    ///
    /// Not taffy's dirty bit, and measured why: at the start of a solve that
    /// bit also carries what the PREVIOUS solve's own passes left behind — a
    /// placement re-stamping a dialog's children, the natural-measure pass
    /// restoring a disclosure body — so a container read as changed on every
    /// idle tick (15 measures and 15 re-solves over 5 idle ticks for a
    /// `ModalDialog`).
    /// Do not "simplify" this back to `tree.dirty(container)` at solve start:
    /// that bit carries the previous solve's leftovers, and the idle arm
    /// `an_idle_frame_measures_nothing_and_re_solves_nothing` goes red.
    content_floor_touched: HashSet<WidgetId>,
    /// Each HIDDEN subtree root the walk stopped at → its interior,
    /// read off the arena when the root was first found hidden. The
    /// interior's shadow nodes stay alive while hidden (a reveal is warm, not a
    /// cold mount): the free pass keeps a recorded widget's node while the
    /// widget is alive and frees it the moment it dies, so a hidden interior
    /// never grows. The record goes when the walk no longer stops at the root
    /// (revealed, dead, or inside another hidden interior).
    hidden_interiors: HashMap<WidgetId, HashSet<WidgetId>>,
    /// Widgets whose layout was dirtied while under a hidden root.
    /// The walk does not reach them, so their restyle is PARKED here (the
    /// frame-end sweep clears the arena's bits) and served, exactly once, by
    /// the reconcile that reveals them.
    hidden_dirt: HashSet<WidgetId>,
    /// A placement this solve SHOWED a root the reconcile's walk
    /// stopped at: its interior is missing from this pass's topology, so the
    /// runtime reconciles + solves again this frame
    /// ([`Self::settle_reveals`]).
    revealed_mid_solve: bool,
    /// The restamp set the last reconcile ran with: every round
    /// of [`Self::settle_reveals`] reconciles with this SAME set (a downgraded
    /// leaf inside a just-revealed interior was not live in the first round).
    round_restamp: HashSet<WidgetId>,
    /// The ids this round's reconcile walked (its `live` set,
    /// moved here, not copied). The solve places only WALKED structural
    /// containers: one inside a hidden interior is `display: None`, and
    /// placing it would re-record its children's hidden facts while nothing
    /// under it is solved — those facts are read when its interior is walked.
    walked: HashSet<WidgetId>,
    /// Every widget whose CHILD LIST the reconcile re-wired since
    /// the pass last ran. Unlike a touch it makes the widget ITSELF stale
    /// too — its children are what its floor is made of.
    content_floor_rewired: HashSet<WidgetId>,
    /// Structural containers whose floor must be RE-MEASURED:
    /// something at or under them changed (see [`Self::content_floor_touched`]).
    /// Drained per container when the pass measures it; a container that
    /// fills both axes is not measured and stays stale until it hugs.
    content_floor_stale: HashSet<WidgetId>,
    /// Per structurally-placed child, the extent style it had
    /// BEFORE the placement overwrote it: `(size, min_size, max_size)`, plus
    /// the `size` this stash last saw written so the entry can tell its own
    /// placement from a fresh one.
    ///
    /// `apply_structural_child_placement` clears `size`, `min_size` and
    /// `max_size` — it is entitled to, the parent's carve is authoritative for
    /// the child's rect — but that leaves the node with NO trace of the
    /// child's intrinsic extent, so the content-floor pass measured a declared
    /// 40x40 leaf as 0x0 and floored its container at zero. Measured on
    /// `behav_22::stack_two_children_overlap_at_same_origin`.
    ///
    /// Stashing at the placement is the ONE path that works for every kind of
    /// child: a no-hook leaf whose extent the reconcile stamped as `min_size`,
    /// a leaf with a `measure_context`, and a SUBTREE child whose intrinsic
    /// size is a solve of its interior. It also cannot disagree with the
    /// reconcile about what a child's intrinsic style IS, because it is a copy
    /// of what the reconcile stamped.
    pre_placement_extents: crate::widget_id_map::WidgetIdMap<PrePlacementExtent>,
    /// Per topmost layout-transparent wrapper, the flex-item
    /// fields of the child it wraps, styled as if that child sat on the
    /// wrapper's parent line ([`FlexItem`]). Recorded when the child is
    /// styled, stamped on the wrapper — in the same pass by the contribution
    /// pass's closing step when the child's fields changed.
    transparent_items: HashMap<WidgetId, FlexItem>,
    /// **Natural-measure bodies.** Each entry is
    /// `(owner_id, body_id, body_width)`: a
    /// structural container (the only owner so far is `DisclosureGroup`)
    /// whose body's NATURAL content height — solved free of the
    /// `__lay_out_children` 10,000-px measurement cap — is the value the
    /// re-homed `measured_body_height` write should carry (the
    /// animation-target source). The body shadow node is otherwise pinned
    /// to its per-pass ANIMATED rect (`StructuralChildPlacement`), so its
    /// natural extent is read by a SEPARATE `MaxContent` measure pass in
    /// [`Self::solve`] (the pin is saved, the node is temporarily
    /// `Auto`-sized + `Relative`, solved, then restored — the window-root
    /// solve below re-places it at its animated rect). Re-derived from the
    /// live topology each [`Self::reconcile`]. The natural height feeds
    /// [`crate::Widget::commit_layout_side_effect`] via the runtime's
    /// commit walk.
    natural_measure_bodies: Vec<(WidgetId, WidgetId, f32)>,
    /// Cached natural body heights from the most recent [`Self::solve`],
    /// keyed by the OWNER widget id — read by
    /// [`Self::natural_body_extents`] after the solve.
    natural_body_heights: HashMap<WidgetId, f32>,
    /// Per `(owner, body)`, the natural height the natural-measure
    /// pass last MEASURED and the owner width (bits) it measured at. While the
    /// body's subtree stays untouched by the reconcile and the width holds,
    /// the pass reuses it instead of measuring on the live tree — a measure
    /// that restyles the body there leaves its spine dirty, so every unrelated
    /// solve re-measured a settled `DisclosureGroup`.
    natural_measure_cache: HashMap<(WidgetId, WidgetId), (u32, f32)>,
    /// **Structural-placement containers.** Each entry is
    /// `(container_id, child_ids)`: a structural /
    /// overflow container (`Sidebar`/`Splitter`/`DisclosureGroup`/`Toolbar`)
    /// that overrides [`crate::Widget::structural_placement`], so its child
    /// placement is computed POST-window-solve from its SOLVED box (the
    /// driver-independent substrate that retires the old driver's
    /// `parent_size`-staged `pending_*` channel). The post-window-solve
    /// structural-placement pass in [`Self::solve`] reads each container's
    /// solved box + its children's solved sizes, calls the hook, re-stamps
    /// the returned absolute child rects (+ optional own size), and re-solves
    /// the window root so the children's committed bounds reflect the
    /// just-computed placement within the SAME pass. Re-derived from the live
    /// topology each [`Self::reconcile`] (cleared + repopulated) — same
    /// staleness discipline as the scroll-content roots + natural-measure
    /// bodies. `child_ids` is captured in `Widget::children` declaration
    /// order so the pass can pair each child node's solved size positionally
    /// for the hook (the `Toolbar` overflow membership needs it).
    structural_placement_containers: Vec<(WidgetId, Vec<WidgetId>)>,
    /// **The structural-placement-pass ONE-SHOT-per-reconcile
    /// gate.** Set `true` by [`Self::reconcile`] (a fresh topology was just
    /// recorded, so its child placements must be (re)derived from the solved
    /// box) and consumed (set `false`) by the post-window-solve
    /// structural-placement pass in [`Self::solve`] the FIRST time it runs
    /// after that reconcile. A `solve` with NO intervening reconcile (the
    /// test-only bare `shadow_solve_for_test` path) leaves the gate `false`,
    /// so the pass does NOT re-stamp — preserving the
    /// negative-control discipline that a corruption applied via
    /// `corrupt_shadow_style_for_test` survives a bare solve (only a fresh
    /// reconcile, which re-records the topology + re-sets this gate, heals
    /// it). PRODUCTION always reconciles immediately before solving, so the
    /// gate is `true` on every authoritative pass — the placement is always
    /// driver-independently re-derived from the solved box.
    structural_placement_pending: bool,
    /// **The last VIEWPORT the dirty-scoped
    /// [`Self::reconcile`] walked against.** The viewport is a GLOBAL layout
    /// input that no per-widget `DirtyBits` bit reflects: a resize (or a
    /// resolved-direction flip, tracked by [`Self::direction`]) changes the
    /// viewport-pinned root style, every `Percent` / `IntrinsicFill` node's
    /// resolved size, and the measure-leaf-root pin — with NO arena dirty
    /// widget. Under the O(tree) walk every node was re-styled every pass so
    /// this was masked; under the dirty-scoped walk a resize-only frame would
    /// have an empty dirty set and strand every viewport-dependent style at
    /// the OLD viewport (silent warm≠cold). So when the incoming viewport (or
    /// the direction) differs from what the last reconcile walked against, the
    /// visit set degrades to the FULL tree for THAT pass — correct-but-slow, a
    /// resize is not a per-keystroke event so the O(dirty-spine) typing win is
    /// untouched. `None` until the first reconcile (the first pass is a full
    /// walk anyway — every freshly-inserted widget is `new_dirty`).
    last_reconcile_viewport: Option<Size>,
    /// **`with_theme` per-node
    /// theme-scope coverage.** `node_id → covering ScopedTheme` for every node a
    /// `with_theme` scope re-roots (the scope node itself + every descendant,
    /// nearest-scope-wins). Rebuilt (cleared + repopulated) each
    /// [`Self::reconcile`] by one signal-free `theme_scope()` peek per node,
    /// parent-first over `topo`. Read at every `measure_context` stamp site (the
    /// covered node measures against `ScopedTheme::root`, not the window root)
    /// AND in [`Self::solve`]'s scroll-content re-measure. An UNSCOPED window
    /// inserts nothing (empty map, no allocation).
    scope_roots: HashMap<WidgetId, Rc<ScopedTheme>>,
    // Sparse inherited font coverage. Empty for trees without font declarations.
    font_roots: HashMap<WidgetId, Rc<ComputedStyle>>,
    /// **`with_theme` per-scope layout-rev
    /// change detection.** `scope_node_id → (Rc::as_ptr, last-seen layout_rev)`.
    /// When a visited scope node's `scope_layout_rev` (read TRACKED via
    /// [`crate::WidgetInternals::theme_scope_layout_rev`] under a `LayoutAffecting` guard)
    /// differs from the last pass's value, the reconcile extends the visit set
    /// with the scope's descendants and flips their arena `layout_dirty` bits
    /// (the `:2627` re-stamp guard's same-pass route) so their fresh (scoped)
    /// measure closures are re-stamped. A value-EQUAL pass extends nothing — the
    /// steady-state no-over-dirty contract (w14). Pruned to `live` each pass.
    scope_last_seen: HashMap<WidgetId, (usize, u64)>,
    /// **Layout-boundary taffy roots (INTERNAL-only).** Each entry is
    /// `(boundary_id, inner_root)`: a `layout_boundary()` container whose
    /// INTERIOR is solved as its OWN detached
    /// [`taffy::TaffyTree::compute_layout_with_measure`] root — exactly mirroring
    /// the `scroll_content_roots` precedent, but the second element is a BARE
    /// INTERNAL `taffy::NodeId` (`self.tree.new_leaf`, no `WidgetId`) rather than
    /// a declared content `WidgetId` (option (ii) — a declared inner-content
    /// widget — is REJECTED: it would add public surface for zero isolation
    /// gain). The boundary's OWN node stays an outer child pinned to a fixed
    /// `Length×Length` proxy (its last-solved size); its children's taffy nodes
    /// are re-parented under `inner_root`. So an interior `set_node_context`
    /// re-stamp `mark_dirty`s only up to `inner_root` (parentless in the outer
    /// tree) and STOPS — the ancestor taffy re-solve above the boundary is
    /// ELIMINATED (the residual mechanism (a) leaves; see
    /// `shadow.rs`'s `set_style`/`set_node_context` recursive-`mark_dirty`
    /// guard). Re-derived from the live topology + [`Self::layout_boundary_solved_sizes`]
    /// each [`Self::reconcile`] (visit-scoped, exactly like `scroll_content_roots`);
    /// the internal `inner_root` nodes are `self.tree.remove`'d when a boundary
    /// dies (the dead-node sweep) so no orphan taffy node leaks.
    layout_boundary_roots: Vec<(WidgetId, taffy::NodeId)>,
    /// **The measure proxy of each [`crate::OwnSize::Measured`]
    /// structural container.** taffy measures a node only while it has no
    /// children, so a container sized as a measured leaf carries its widget's
    /// measure on ONE bare internal leaf (no `WidgetId`, like
    /// [`Self::layout_boundary_roots`]' inner roots): the container's only
    /// in-flow child, so the container's box is that one auto child's box.
    /// Never in `nodes`, so no commit walk, hit test or publish sees it.
    /// Minted and reused per container; removed when the container dies or
    /// stops being `Measured`.
    measure_proxies: HashMap<WidgetId, taffy::NodeId>,
    /// Each live `layout_boundary()` container's
    /// last-committed SOLVED box, recorded by [`Self::solve`] after the
    /// window-root solve (the analog of [`Self::natural_body_heights`]). The
    /// NEXT [`Self::reconcile`] reads it to (1) decide split-eligibility (a
    /// boundary with NO recorded prior size is NOT split this pass — the (c)
    /// bootstrap fallback, correct-but-slow) and (2) pin the boundary's fixed
    /// `Length×Length` PROXY box. This one-pass-lagged bootstrap is the settled
    /// design-point behavior: on any steady frame after the first, the recorded
    /// size equals the size an Auto boundary would re-solve to under unchanged
    /// surroundings, so the outer geometry is byte-identical (the warm/cold gate
    /// `inv_p71_layout_boundary_warm_cold_equality` is the proof). Cleared of
    /// dead boundaries by the dead-node sweep.
    layout_boundary_solved_sizes: HashMap<WidgetId, Size>,
    /// **PIN-ONLY mode for the (b) dual-walk
    /// reference.** When `true`, a split-eligible boundary is PINNED to its
    /// fixed proxy box (the (4b-proxy) style override) but its children are NOT
    /// detached and NO inner root is minted — so the boundary lays out
    /// CONNECTEDLY at the proxy size. Set ONLY on the scratch tree
    /// [`Self::boundary_dual_walk_divergence`] builds: it factors out the
    /// one-pass proxy LAG (both the production split and this reference use the
    /// SAME proxy-sized boundary box), so any residual divergence is a genuine
    /// re-home / topology bug, NOT the sanctioned content-sized boundary lag.
    /// Always `false` on the production tree.
    boundary_pin_only_mode: bool,
    /// **The DEFINITENESS gate for split
    /// eligibility.** A
    /// `layout_boundary()` container is entered here IFF its OWN resolved taffy
    /// [`taffy::Style`] `size` is `Length × Length` on BOTH axes AND its
    /// `flex_grow == 0.0` AND its `flex_shrink == 0.0` (F1-D) AND its
    /// `flex_basis` is `Auto` (F1-E — a non-`Auto` basis is the flex BASE and
    /// WINS over the definite `size`; this term is LOAD-BEARING, not a no-op —
    /// F1-F: an `IntrinsicFill` + `Px × Px` `layout_style` `layout_boundary()`
    /// reaches this predicate with `flex_basis Length(0)`, so without the term
    /// the childless split proxy collapses to flex base 0) AND its
    /// `min_size`/`max_size` carry no
    /// `Percent` clamp on either axis (F1-A) — i.e. its box is FULLY DEFINITE
    /// (plain `Px` both axes; nothing content-derived, nothing
    /// `Percent`/`Auto`/flex-grow/basis, and nothing an over-full flex parent can
    /// shrink) AFTER the contribution + `layout_style` + theme cascade.
    /// The predicate is derived EXHAUSTIVELY from taffy-0.7.7 solver semantics at
    /// the decision site (the per-node loop in [`Self::reconcile`]) — see the
    /// full field-by-field derivation there. Recorded per
    /// [`Self::reconcile`] pass from the boundary's PRE-PIN resolved `style`
    /// (before the (4b-proxy) override rewrites `style.size` to `Length×Length`),
    /// read by the NEXT reconcile's split pre-scan (the SAME one-pass lag as
    /// [`Self::layout_boundary_solved_sizes`]).
    ///
    /// WHY (F1): the (4b) proxy pins the boundary's outer node to its
    /// last-RECORDED solved size, and [`Self::solve`] records that box back from
    /// the OUTER solve — which for a split boundary is the fixed proxy's OWN echo.
    /// For a NON-definite (Auto / content-sized / `Percent` / flex-grow /
    /// flex-shrink) boundary there is no path feeding the inner-root solve's
    /// natural size back to the proxy, so the recorded size could FREEZE forever
    /// (an interior growth would never re-size the outer box → interior overflows
    /// / sibling overlap → warm ≠ cold). For a DEFINITE boundary the pin IS the
    /// style: the recorded size can never diverge from truth, so the split is
    /// safe. A `Percent`/flex-grow/flex-shrink boundary is EXCLUDED too (an OUTER
    /// change — viewport resize / sibling removal / an over-full flex parent
    /// COMPRESSING a shrink-capable box — re-sizes it, which the frozen pin would
    /// also freeze against);
    /// such a boundary keeps the cascade-stop semantics ONLY (taffy's
    /// own `mark_dirty` still reaches the taffy root so the outer solve re-sizes
    /// it naturally — "missed optimization, never frozen", the docs contract).
    /// Cleared of dead boundaries by the dead-node sweep.
    layout_boundary_definite: HashSet<WidgetId>,
    /// **The INTERIOR-COMPOSITION FENCE for split eligibility.** A
    /// `layout_boundary()` container is entered here IFF its
    /// INTERIOR subtree (its descendants, EXCLUDING itself) contains NONE of:
    ///   (a) a scroll-content root (any descendant that is a `scroll_id` or
    ///       `content_id` in [`Self::scroll_content_roots`]) — a `ScrollArea`
    ///       inside a split boundary would be anchored at the WINDOW origin,
    ///       because the scroll re-home loop runs BEFORE the boundary re-home
    ///       and `out.get(scroll_id)` misses;
    ///   (b) a structural-placement container (any descendant that is a
    ///       `container` in [`Self::structural_placement_containers`]) — the
    ///       pre-solve structural pass would stamp STALE detached-tree rects
    ///       over the fresh interior, and the nothing-dirty skip gate would
    ///       freeze the result;
    ///   (c) another FLAGGED `layout_boundary()` widget (any descendant `d != b`
    ///       with `arena.get(d).layout_boundary() == true`) — a staggered
    ///       nested-boundary mint order would strand the inner boundary's
    ///       interior; an ancestor that DETECTS the flagged descendant is
    ///       excluded and keeps the cascade-stop, so the inner split never
    ///       composes with an ancestor split and no staggered-mint ordering
    ///       ever arises.
    /// An EXCLUDED boundary keeps the cascade-stop semantics ONLY
    /// (the same "missed optimization, never frozen" contract as an F1-excluded
    /// non-definite boundary). The fence is the interior-composition analog of
    /// the F1 definiteness gate ([`Self::layout_boundary_definite`]): recorded
    /// per [`Self::reconcile`] pass (computed from the FRESH topology-flag scan +
    /// the refreshed `scroll_content_roots` / `structural_placement_containers`
    /// pre-scan sets) and read by the NEXT reconcile's split pre-scan (the SAME
    /// one-pass lag). The fence is DYNAMIC with the SAME exit discipline as
    /// definiteness: a `ScrollArea`/structural container/nested boundary mounted
    /// INTO a split boundary's interior is caught by the fresh-fence recompute in
    /// the per-node loop and EAGER-UNSPLIT on the mount pass itself (the F1-B
    /// machinery, reused — the split-eligibility gate is
    /// `definite && composition_simple`). Seeded into the dual-walk scratch trees
    /// exactly like `layout_boundary_definite` so both walks apply the SAME fence
    /// (a fenced-out boundary is split in NEITHER tree). Cleared of dead
    /// boundaries by the dead-node sweep.
    layout_boundary_composition_simple: HashSet<WidgetId>,
    /// **`pending_*`-staging-channel UNREAD counter (__test-support).**
    /// Incremented once for every
    /// structural / overflow container that, during a [`Self::solve`],
    /// sourced its child placement from a staged `pending_*`
    /// value (the `StructuralContainer` contribution read PRE-solve from
    /// `taffy_style_contribution`) AS THE AUTHORITATIVE placement source — i.e. that did
    /// NOT supply a driver-independent [`crate::Widget::structural_placement`]
    /// the post-window-solve pass could re-place from. The
    /// four families' placements come from the post-solve hook (computed from
    /// the SOLVED box), so this reads ZERO across the corpus. The pass
    /// OVERWRITES any pre-solve `StructuralContainer` placement of a
    /// `structural_placement` container from the solved box. The counter is a
    /// `Cell`-observed-non-reach witness.
    #[cfg(any(test, feature = "__test-support"))]
    structural_pending_read_count: std::cell::Cell<usize>,
}

/// The bound on [`ShadowTree::settle_reveals`]'s rounds: one per
/// level of nested hidden subtrees a single frame can reveal.
const MAX_REVEAL_ROUNDS: u64 = 4;

/// The reconcile's topology walk: `(topo, live, hidden roots)`.
type TopologySnapshot = (
    Vec<(WidgetId, Vec<WidgetId>)>,
    HashSet<WidgetId>,
    Vec<WidgetId>,
);

/// What [`ShadowTree::pre_placement_extents`] keeps per structurally placed
/// child: the reconcile's `(size, min_size, max_size)` stamp, then the `size`
/// the placement last wrote (so a later re-stamp can tell ours from theirs).
/// What [`ShadowTree::measure_content_floor`] returns: each
/// contributing child's extent, the width its placement gave it, and how many
/// children it measured on the live tree.
type MeasuredFloor = (Vec<(WidgetId, Size)>, Vec<(WidgetId, f32)>, usize);

type PrePlacementExtent = (
    taffy::Size<taffy::Dimension>,
    taffy::Size<taffy::LengthPercentageAuto>,
    taffy::Size<taffy::LengthPercentageAuto>,
    taffy::Size<taffy::Dimension>,
);

/// A runtime-id-INDEPENDENT structural digest of
/// a connected [`ShadowTree`], the comparable form the dual-walk cross-check
/// diffs. Every surface is keyed by [`WidgetId`] raw `u64` (NEVER raw taffy
/// `NodeId`, which differs between two independently-built trees for identical
/// topology) and sorted, so two digests compare byte-for-byte iff the two trees
/// are structurally identical. Produced by `ShadowTree::dual_walk_digest`.
#[cfg(any(test, debug_assertions, feature = "__test-support"))]
struct DualWalkDigest {
    /// The sorted SET of `WidgetId`s that own a shadow node (mapping keys).
    mapping: Vec<u64>,
    /// Per-`WidgetId`, its sorted child `WidgetId`s in the connected tree.
    children: BTreeMap<u64, Vec<u64>>,
    /// Per-`WidgetId`, the stamped `taffy::Style` rendered `{:?}` (the
    /// `set_style` value; `taffy::Style: PartialEq + Debug`).
    styles: BTreeMap<u64, String>,
    /// `scroll_content_roots` as sorted `(scroll_id, content_id, horizontal)`
    /// raw triples — the `horizontal` cross-axis flag is part of the recorded
    /// root identity (the scroll opt-in flip), so a dirty-scoped walk that
    /// records a different flag than the full walk diverges here.
    scroll: Vec<(u64, u64, bool)>,
    /// `natural_measure_bodies` as sorted `(owner, body, height_bits)` triples
    /// (`f32::to_bits` on the body height for a bit-exact compare).
    natural: Vec<(u64, u64, u32)>,
    /// `structural_placement_containers` as sorted `(container, child_ids)`.
    structural: Vec<(u64, Vec<u64>)>,
}

/// The result of the dirty-scoped commit
/// walk [`ShadowTree::absolute_rects_pruned`]: the complete
/// `WidgetId -> Rect` map for EVERY live node (so `self.bounds` / hit-test /
/// paint stay geometry-complete) PLUS the `descended` set — exactly the nodes
/// the DFS genuinely descended (pushed children of). The runtime commit loop
/// writes `bounds.insert` for every `out` entry but fires the per-node
/// side-effects (`commit_layout_side_effect` / the `SizeReporter` publish)
/// ONLY for `descended` members. Re-published (pruned) nodes — a prune-eligible
/// root and its whole descendant subtree — are present in `out` for correctness
/// but ABSENT from `descended` (R3: computing a rect to evaluate the prune
/// predicate is predicate evaluation, not a descent).
pub(crate) struct PruneResult {
    pub(crate) out: HashMap<WidgetId, openapp_geo::space::Rect<openapp_geo::space::Popup>>,
    pub(crate) descended: HashSet<WidgetId>,
}

/// The four rect fields as raw `f32` bit
/// patterns, for the byte-exact commit dual-walk compare (and its diagnostic
/// messages). `[x, y, w, h]` bit patterns.
#[cfg_attr(not(any(test, debug_assertions)), allow(dead_code))]
fn rect_bits<S>(r: openapp_geo::space::Rect<S>) -> [u32; 4] {
    [
        r.origin.x.to_bits(),
        r.origin.y.to_bits(),
        r.size.width.to_bits(),
        r.size.height.to_bits(),
    ]
}

/// Bit-pattern equality on all four rect fields
/// (`f32::to_bits`), the same byte-exact compare the warm/cold gate uses. Two
/// rects are equal iff every field's bit pattern matches (so a `NaN` / `-0.0`
/// mismatch is caught, and there is no epsilon slack for a mis-prune to hide
/// in).
#[cfg_attr(not(any(test, debug_assertions)), allow(dead_code))]
fn rect_bits_eq<S>(a: openapp_geo::space::Rect<S>, b: openapp_geo::space::Rect<S>) -> bool {
    rect_bits(a) == rect_bits(b)
}

/// **No-hook content-root leaf re-measure change-gate epsilon.**
/// Mirrors `openapp_widgets::scroll::CONTENT_SIZE_CHANGE_EPS = 0.5` (and the
/// `runtime.rs` `CONTAINER_SIZE_CHANGE_EPS` mirror): sized to absorb
/// same-process recompute jitter ONLY — a genuine viewport-width change (the
/// sidebar opening/closing, a window resize) is ≫ 0.5px. A viewport-width delta
/// at or below this is treated as UNCHANGED, so the re-measure + restamp are
/// skipped and steady-state (typing/scrolling) costs one `f32` compare per
/// scroll content root.
const LEAF_REMEASURE_EPS: f32 = 0.5;

/// **CARD Z6** — the layout-boundary split plan produced by
/// [`ShadowTree::reconcile_plan_split_boundaries`]: the split membership, the
/// proxy sizes, the full boundary set, and the child-node detach set. Bundled so
/// the reconcile stage boundary stays a single named call.
struct SplitBoundaryPlan {
    split_boundaries: Vec<(WidgetId, Size)>,
    split_boundary_ids: HashSet<WidgetId>,
    split_boundary_size: HashMap<WidgetId, Size>,
    all_boundary_ids: HashSet<WidgetId>,
    layout_boundary_child_node_ids: HashSet<WidgetId>,
}

impl ShadowTree {
    /// A fresh, empty shadow tree. No nodes until the first
    /// [`Self::reconcile`].
    pub(crate) fn new() -> Self {
        let mut tree = taffy::TaffyTree::new();
        // **P4.15.13 — disable taffy's layout rounding on the connected
        // tree.** taffy's default `round_layout` rounds a measured Auto
        // leaf's WIDTH DOWN below its natural single-line width (157.44 →
        // 157.00) AFTER the height was solved at the un-rounded width,
        // freezing a 1-line height on a box `Text::paint` then re-shapes to
        // 2 lines — the `redx_p413_round-boundary-extra-line` spill (the G1
        // #6/#7 commit-rounding inconsistency the P4.15.6 corpus flagged as
        // the SHARED P4.15.13 concern). With rounding OFF the committed box
        // width == the measured width, so the reserved height matches the
        // width paint shapes at (no extra line) AND a measured leaf never
        // grows past the parent content box its connected solve allocated
        // (L-INV2 containment holds). Geometry is logical-pixel fractional
        // (the same unit `bounds_for_test_support` already uses); the
        // sub-pixel-to-integer snap is a paint/golden concern (P4.15.19),
        // not a layout-engine one.
        tree.disable_rounding();
        Self {
            tree,
            nodes: crate::widget_id_map::WidgetIdMap::default(),
            resolved_sizing: crate::widget_id_map::WidgetIdMap::default(),
            door_measured_leaves: HashSet::new(),
            root_widget: None,
            root_sizing: RootSizing::Viewport,
            independent_roots: true,
            // p5i18n-20 — Ltr until the first reconcile threads the
            // per-window resolved direction (byte-identical to pre-i18n).
            direction: LayoutDirection::Ltr,
            scale_factor: 1.0,
            rigid_root: None,
            scroll_content_roots: Vec::new(),
            // G13 Card B — no leaf re-measured yet; the first solve of each
            // content root is an unconditional re-measure (miss on the map).
            content_floor_mins: HashMap::new(),
            content_floor_touched: HashSet::new(),
            hidden_interiors: HashMap::new(),
            hidden_dirt: HashSet::new(),
            revealed_mid_solve: false,
            round_restamp: HashSet::new(),
            walked: HashSet::new(),
            content_floor_rewired: HashSet::new(),
            content_floor_stale: HashSet::new(),
            pre_placement_extents: crate::widget_id_map::WidgetIdMap::default(),
            transparent_items: HashMap::new(),
            natural_measure_bodies: Vec::new(),
            natural_body_heights: HashMap::new(),
            natural_measure_cache: HashMap::new(),
            structural_placement_containers: Vec::new(),
            structural_placement_pending: false,
            // Phase 7.1 T2-a (p7-1-10) — no prior reconcile viewport yet; the
            // first reconcile is a full walk (every widget is `new_dirty`).
            last_reconcile_viewport: None,
            // `with_theme` C7 — no scope coverage / no per-scope rev seen yet;
            // an unscoped window keeps both maps empty (no allocation).
            scope_roots: HashMap::new(),
            font_roots: HashMap::new(),
            scope_last_seen: HashMap::new(),
            // Phase 7.1 T4-b (p7-1-32) — no boundary roots / no recorded
            // boundary sizes yet; a boundary is split only once it has a prior
            // solved size (the one-pass-lagged bootstrap).
            layout_boundary_roots: Vec::new(),
            measure_proxies: HashMap::new(),
            layout_boundary_solved_sizes: HashMap::new(),
            boundary_pin_only_mode: false,
            // Phase 7.1 T4-b (p7-1-32), F1 fix — no boundary definiteness
            // recorded yet; a boundary is split-eligible only once a prior pass
            // recorded its OWN resolved box as `Length×Length`+`flex_grow 0`.
            layout_boundary_definite: HashSet::new(),
            // Phase 7.1 T4-b (p7-1-32), D123 fix — no boundary
            // composition-simplicity recorded yet; a boundary is split-eligible
            // only once a prior pass recorded its interior as free of scroll
            // roots / structural containers / nested flagged boundaries.
            layout_boundary_composition_simple: HashSet::new(),
            #[cfg(any(test, feature = "__test-support"))]
            structural_pending_read_count: std::cell::Cell::new(0),
        }
    }

    /// Reconcile the shadow tree against the LIVE arena topology, with
    /// styles CAPTURED from the live (authoritative) per-window tree.
    ///
    /// - `arena` — the live widget arena (topology snapshot source, via
    ///   [`crate::Widget::children`]).
    /// - `root` — the window root the walk starts from (overlay roots
    ///   are never visited; see the module docs on overlay exclusion).
    /// - `live_tree` / `live_nodes` — the AUTHORITATIVE per-window
    ///   `Runtime.taffy` tree + its `widget_to_node` sidecar, the
    ///   capture-from-bridge style source.
    /// - `viewport` — the window content size; the root is pinned to it
    ///   (size-unpin rule, root half).
    /// - `theme` — the per-window cascaded [`ComputedStyle`], threaded to
    ///   each content-sized leaf's [`crate::Widget::measure_context`] so
    ///   a `Text` / `ChipGroup` shadow leaf resolves its shaping style from
    ///   the SAME cascade the live driver shaped at.
    /// - `direction` — the per-window resolved base [`LayoutDirection`]:
    ///   a `Row` under `Rtl` solves as `RowReverse` and a
    ///   `Container`'s logical `padding_start`/`padding_end` resolve to the
    ///   physical left/right edges against it (`style_from_contribution`).
    ///
    /// Upserts one node per reachable widget (reuse arm keeps NodeIds
    /// stable across passes — the stability observable), frees nodes
    /// whose widgets left the arena (the removal observable), and wires
    /// `parent → children` edges in declaration order via
    /// [`taffy::TaffyTree::set_children`] (the connected edges).
    ///
    /// **The defensive trio guarding the dirty-scoped walk ("no error-prone
    /// designs"):**
    /// - **(a) warm/cold equality** — pinned by
    ///   `inv_p71_reconcile_warm_cold_equality_mixed_sequence` (external
    ///   witness): warm incremental geometry is `to_bits`-equal to a cold
    ///   from-scratch solve across randomized mixed edit sequences.
    /// - **(b) debug dual-walk cross-check** — after the dirty-scoped walk, a
    ///   `cfg(debug_assertions)` + `OPENAPP_SHADOW_DUAL_WALK`-env-gated scratch
    ///   FULL reconcile (`Self::scratch_full_reconcile`) of the same arena
    ///   state is run and `Self::dual_walk_divergence` `debug_assert!`s the
    ///   two agree across mapping + per-node child WidgetIds + per-node
    ///   `taffy::Style` + the three pre-scan sets (naming the diverging surface).
    ///   Gated OFF by default (env unset) so it never re-inflates the
    ///   O(dirty-spine) visit count. Surfaced on demand by the
    ///   `shadow_dual_walk_divergence_for_test` accessor (`runtime.rs`).
    /// - **(c) fallback-to-full-walk** — on any dirty-scoped-walk invariant
    ///   violation (a `layout_dirty` widget with no `parent_of` edge, a visited
    ///   container referencing an unknown child node, or a pre-scan-set
    ///   desync), the visit set degrades to the FULL live tree for THIS pass
    ///   (correct-but-slow, never wrong). A fallback is a perf regression only —
    ///   the warm/cold gate stays green and the dual-walk sees agreement.
    // P4.15.14-a — the old-driver capture inputs (`live_tree` / `live_nodes`
    // / the `live_bounds` fallback) were RETIRED with the bridge: every leaf
    // now carries a first-class `taffy_style_contribution` (P4.15.7/8 containers +
    // P4.15.14-a0 intrinsic leaves) or a `measure_context`, and the
    // FILL/viewport GROW-FILL containers express their grow/shrink intent
    // directly (the `style_from_contribution` arms below), so NO node sources
    // its style from the (now-deleted) old per-container driver. `reconcile`
    // takes only the live arena + root/viewport/theme; the connected
    // per-window tree it builds is the sole style source.
    // Nine parameters, each an independently-documented pass input (see the
    // per-param comments) — a params struct would churn the central layout
    // seam and every caller without changing any behavior.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn reconcile_owned(
        &mut self,
        arena: &WidgetArena,
        root: WidgetId,
        viewport: Size,
        theme: &ComputedStyle,
        direction: LayoutDirection,
        scale_factor: f32,
        memo: &Rc<RefCell<MeasureMemo>>,
        restamp: &HashSet<WidgetId>,
        detached: &HashSet<WidgetId>,
        sizing: RootSizing,
    ) {
        if !self.independent_roots || self.root_sizing != sizing {
            self.last_reconcile_viewport = None;
        }
        self.independent_roots = true;
        self.root_sizing = sizing;
        self.reconcile(
            arena,
            root,
            viewport,
            theme,
            direction,
            scale_factor,
            memo,
            restamp,
            detached,
        );
    }

    pub(crate) fn root_widget_id(&self) -> Option<WidgetId> {
        self.root_widget
    }

    fn prepare_root_measure(&mut self, arena: &WidgetArena, viewport: Size) {
        if let RootSizing::ScrollContent { horizontal } = self.root_sizing {
            self.stamp_scroll_root(arena, viewport, horizontal);
        }
    }

    fn viewport_root(&self, id: WidgetId, root: WidgetId) -> bool {
        id == root
            && matches!(
                self.root_sizing,
                RootSizing::Viewport | RootSizing::Intrinsic
            )
    }

    pub(crate) fn invalidate_root_inputs(&mut self) {
        self.last_reconcile_viewport = None;
    }

    #[cfg(any(test, debug_assertions, feature = "__test-support"))]
    pub(crate) fn owned_root_facts(
        &self,
        registered: WidgetId,
        anchored_by: Option<WidgetId>,
        previous: &crate::root_geometry::PopupBounds,
        published_contents: &HashSet<WidgetId>,
        hidden_contents: &impl Fn(WidgetId) -> bool,
    ) -> Result<owned_forest::OwnedRootFacts, String> {
        let mut contract = self
            .prepare_commit_geometry(previous)
            .map_err(|error| error.to_string())?;
        self.owned_root_facts_from_contract(
            registered,
            anchored_by,
            &mut contract,
            published_contents,
            hidden_contents,
        )
    }

    #[cfg(any(test, debug_assertions, feature = "__test-support"))]
    fn owned_root_facts_from_contract(
        &self,
        registered: WidgetId,
        anchored_by: Option<WidgetId>,
        contract: &mut commit_geometry::CommitGeometryContract<'_>,
        published_contents: &HashSet<WidgetId>,
        hidden_contents: &impl Fn(WidgetId) -> bool,
    ) -> Result<owned_forest::OwnedRootFacts, String> {
        let root = self
            .root_widget
            .ok_or_else(|| format!("InvalidInput: owned root {:?} has no raw root", registered))?;
        let (active, preflight_work) =
            contract.active_owned_viewports(self.scroll_content_roots.iter().map(
                |&(viewport, content, _)| {
                    (
                        viewport,
                        published_contents.contains(&content),
                        hidden_contents(content),
                    )
                },
            ));
        let active = active.map_err(|error| error.to_string())?;
        Ok(owned_forest::OwnedRootFacts {
            registered,
            root,
            anchored_by,
            preflight_work,
            members: self.nodes.keys().copied().collect(),
            children: self
                .scroll_content_roots
                .iter()
                .filter(|(viewport, _, _)| active.contains(viewport))
                .map(|&(viewport, content, _)| (viewport, content))
                .collect(),
        })
    }

    pub(crate) fn child_scroll_roots(&self) -> &[(WidgetId, WidgetId, bool)] {
        &self.scroll_content_roots
    }

    /// Producer-side participation from the already completed topology walk.
    /// No widget declaration or model read occurs for a parked root.
    pub(crate) fn scroll_root_layout_active(
        &self,
        viewport: WidgetId,
        content: WidgetId,
        arena: &WidgetArena,
    ) -> bool {
        self.walked.contains(&viewport)
            && !(arena.visibility(viewport) != crate::Visibility::Shown)
            && !(arena.visibility(content) != crate::Visibility::Shown)
    }

    pub(crate) fn inherited_root_theme(
        &self,
        viewport: WidgetId,
        fallback: &ComputedStyle,
    ) -> ComputedStyle {
        self.font_roots
            .get(&viewport)
            .map(Rc::as_ref)
            .or_else(|| self.scope_roots.get(&viewport).map(|scope| &scope.root))
            .unwrap_or(fallback)
            .clone()
    }

    pub(crate) fn owned_layout_revisions(
        &self,
        arena: &WidgetArena,
    ) -> crate::widget_id_map::WidgetIdMap<u64> {
        self.nodes
            .keys()
            .filter_map(|id| {
                arena
                    .dirty_bits_for(*id)
                    .map(|bits| (*id, bits.layout_revision()))
            })
            .collect()
    }

    /// Compare live owned revisions directly, including missing dirty records.
    /// The served map is captured after a solve; a clean query needs no new map.
    pub(crate) fn owned_layout_revisions_match(
        &self,
        arena: &WidgetArena,
        served: &crate::widget_id_map::WidgetIdMap<u64>,
    ) -> bool {
        let dirty = arena.dirty.borrow();
        let mut present = 0;
        for id in self.nodes.keys() {
            if let Some(bits) = dirty.get(id) {
                present += 1;
                if served.get(id) != Some(&bits.layout_revision()) {
                    return false;
                }
            }
        }
        present == served.len()
    }

    fn stamp_scroll_root(&mut self, arena: &WidgetArena, viewport: Size, horizontal: bool) {
        let Some(id) = self.root_widget else {
            return;
        };
        let Some(&node) = self.nodes.get(&id) else {
            return;
        };
        let _tracking = openapp_signals::SignalRuntime::push_widget_tracking(
            id,
            openapp_signals::FieldTag::LayoutAffecting,
        );
        if !horizontal {
            let declared = arena
                .get(id)
                .map(|widget| widget.layout_style())
                .and_then(|style| style.width)
                .is_some_and(dimension_is_definite_extent);
            if let Ok(mut style) = self.tree.style(node).cloned() {
                let cap = taffy::LengthPercentageAuto::length(viewport.width);
                let width = if declared {
                    style.size.width
                } else {
                    taffy::Dimension::length(viewport.width)
                };
                if style.size.width != width || style.max_size.width != cap {
                    style.size.width = width;
                    style.max_size.width = cap;
                    let _ = self.tree.set_style(node, style);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn reconcile(
        &mut self,
        arena: &WidgetArena,
        root: WidgetId,
        viewport: Size,
        theme: &ComputedStyle,
        direction: LayoutDirection,
        scale_factor: f32,
        // Phase 7.1 T1 (p7-1-01) — the measure-memo sink. Each content-leaf
        // measure-closure invocation records its raw `(proposed → size)` pair
        // here (via the wrapper below), so the flush-time short-circuit can
        // compare a fresh re-measure against the last solve's raw size at the
        // committed width. Threaded as an `Rc` clone so the closure (invoked
        // later, inside `compute_layout_with_measure`) can hold it.
        memo_sink: &std::rc::Rc<std::cell::RefCell<MeasureMemo>>,
        // Phase 7.1 T1 R1b (p7-1-01) — the drained downgrade-restamp queue for
        // THIS pass (read-only). A leaf in this set was downgraded to
        // paint-only by an earlier equal-size flush and is arena-`layout_dirty`
        // clear; the `set_node_context` re-stamp guard below is extended with
        // `|| restamp.contains(id)` so its FRESH closure (over the NEW content)
        // is re-stamped this pass and taffy re-measures the spine.
        restamp: &std::collections::HashSet<WidgetId>,
        // Fix #2 (C) M2 — the set of DETACHED-ROOT ids for THIS pass (read-only,
        // mirrors `restamp` above). Each id is a mounted modal whose subtree is
        // WINDOW-anchored + solved + committed by
        // `Runtime::anchor_modal_overlays` in its OWN detached pass. The connected
        // walk must therefore treat each such id as a LEAF: the modal id itself
        // stays live (its parent still references it, so it still gets its own
        // constraint-driven box), but its DESCENDANTS are pruned from the topo
        // descent — they never enter `live`, never get a shadow node, never solve,
        // and never land in `connected_rects`. This kills the double-solve of the
        // modal subtree (the anchor pass is now the SOLE solver/committer/
        // subscriber) AND removes the collapsed descendant rects whose stale-diff
        // (vs the window-anchored `prev_bounds`) is the M1 perpetual-dirty churn.
        // The `structural_placement_containers` child list below is already
        // `.filter(|c| live.contains(c))`, so a pruned descendant drops out with
        // no dangling-id hazard. Fed IDENTICALLY into both debug dual-walks
        // (`scratch_full_reconcile` for OPENAPP_SHADOW_DUAL_WALK and
        // `boundary_dual_walk_divergence` for OPENAPP_BOUNDARY_DUAL_WALK) so their
        // scratch trees prune the same way (else a false divergence).
        detached_roots: &std::collections::HashSet<WidgetId>,
    ) {
        self.root_widget = Some(root);
        self.door_measured_leaves.clear();
        // Phase 7.1 T2-a (p7-1-10) — GLOBAL-INPUT CHANGE ⇒ FULL-WALK trigger.
        // The viewport + resolved direction are global layout inputs no
        // per-widget `DirtyBits` bit reflects. When either differs from what
        // the last reconcile walked against (or this is the first reconcile),
        // every viewport-pinned / `Percent` / `IntrinsicFill` / direction-
        // sensitive style must be re-derived, so the dirty-scoped visit set
        // degrades to the FULL tree for THIS pass (a resize / RTL flip is not
        // a per-keystroke event — the O(dirty-spine) typing win is untouched).
        // w5-75 — a reveal flag belongs to the round it was raised in, and
        // `settle_reveals` consumes it. Set here, a solve site skipped the door.
        debug_assert!(
            !self.revealed_mid_solve,
            "a reconcile started with a reveal flag no `settle_reveals` consumed — a \
             reconcile + solve site skips the door"
        );
        self.round_restamp.clone_from(restamp);
        let global_input_changed = self.last_reconcile_viewport != Some(viewport)
            || self.direction != direction
            || self.scale_factor != scale_factor;
        // p5i18n-20 — record the per-window resolved base direction this pass
        // solves against, so `style_from_contribution` resolves the logical
        // main-axis reversal ((Row, Rtl) → `RowReverse`) and the logical
        // container padding (`padding_start`/`padding_end`) against it.
        self.direction = direction;
        self.scale_factor = scale_factor;
        self.last_reconcile_viewport = Some(viewport);
        // Phase 7.1 T2-a (p7-1-10) — INCREMENTAL PRE-SCAN MAINTENANCE.
        // The three pre-scan sets are NO LONGER `.clear()`'d + re-derived
        // wholesale each pass. Under the dirty-scoped walk below only the
        // VISIT SET's per-node reads run, so a clear-all would DROP every
        // clean scroll-root / natural-measure-body / structural-container
        // entry outside the dirty spine (they would never be re-derived,
        // since their owners are not visited). Instead the entries are
        // maintained incrementally: a VISITED node's entry is dropped +
        // re-derived by the scoped pre-scan passes below (so a node that
        // stopped being a scroll root / structural container loses its stale
        // entry), and a DEAD node's entry is dropped by the dead-node sweep
        // (the removal-staleness discipline the old `.clear()` provided —
        // preserved, but keyed on removal, not on every pass). A clean owner
        // outside the dirty spine keeps its prior-pass entry VERBATIM.
        //
        // P4.15.14-a1 — the one-shot structural-placement gate stays armed
        // every reconcile: the NEXT `solve` (re)derives the structural child
        // placements for the WHOLE (persisted + refreshed) container set from
        // the solved box, so a clean structural container outside the spine
        // is still re-placed. A bare `solve` with no intervening reconcile
        // leaves the gate disarmed (the P4.15.9 negative-control bare-solve
        // discipline is unchanged).
        self.structural_placement_pending = true;

        // ── Topology snapshot (see `Self::reconcile_topology_snapshot`) ──
        let (topo, live, hidden_roots) =
            Self::reconcile_topology_snapshot(arena, root, detached_roots, self.independent_roots);

        // hook-removal — the per-node `Widget::taffy_style_contribution`
        // reads that drive the rest of this reconcile used to be invisible to
        // the event log (they were dispatched through the `Box<dyn Widget>`
        // forward of the old `__taffy_style` hook). With that read now a
        // first-class declarative method, the reconcile pass it feeds is
        // surfaced as one `layout::reconcile` span per pass, carrying the
        // window root id + the live node count it reads contributions over.
        // Mirrors the sibling `layout::natural_measure` span (P4.15.17) that
        // surfaced the `natural_measure_body` first-class read.
        let reconcile_span = openapp_trace::span_enter!(
            "layout::reconcile",
            "root" => root.raw().get(),
            "n_nodes" => live.len() as u64,
        );

        // ── Parent map (P4.15.7) ──────────────────────────────────
        // The full-bleed child (`InlineFilePicker`) is encoded on the CHILD's
        // node (`Percent(1.0) × Percent(1.0)`), so a child must know
        // whether its parent is a `FillContainer { full_bleed_child:
        // true }`. Build a `child → parent` map from the topology snapshot.
        let mut parent_of: HashMap<WidgetId, WidgetId> = HashMap::new();
        for (id, kids) in &topo {
            for kid in kids {
                parent_of.insert(*kid, *id);
            }
        }

        // ── kids_of map (parent → children), reused by the visit set, theme
        //    scope, and composition-simplicity recompute below ──
        let mut kids_of: HashMap<WidgetId, &Vec<WidgetId>> = HashMap::with_capacity(topo.len());
        for (id, kids) in &topo {
            kids_of.insert(*id, kids);
        }
        // ── w5-75 — hidden interiors: record the newly hidden, release the
        //    revealed (see `Self::reconcile_hidden_interiors`). BEFORE the
        //    free pass, so a root hidden this walk keeps its interior warm. ──
        let revealed_interior =
            self.reconcile_hidden_interiors(arena, &live, &hidden_roots, &kids_of, detached_roots);
        // ── Free nodes for departed widgets (see `Self::reconcile_free_dead_nodes`) ──
        self.reconcile_free_dead_nodes(arena, &live);
        // ── Phase 7.1 T2-a (p7-1-10) — DIRTY-SCOPED VISIT SET
        //    (see `Self::reconcile_compute_visit_set`) ──
        let mut visit = self.reconcile_compute_visit_set(
            arena,
            root,
            global_input_changed,
            restamp,
            &live,
            &kids_of,
        );
        // w5-75 — park the layout dirt the walk did not reach (under a hidden
        // root), and serve what a reveal brings back into the walk: each such
        // widget is restyled exactly once, by the reconcile that reveals it.
        {
            // Only dirt with a recorded hidden root above it: detached roots
            // (a modal's, a popup's content) are skipped by the walk too, and
            // are never revealed here.
            let independent_contents: HashSet<_> = self
                .scroll_content_roots
                .iter()
                .filter(|_| self.independent_roots)
                .map(|(_, content, _)| *content)
                .collect();
            let dirty = arena.dirty.borrow();
            for (id, bits) in dirty.iter() {
                if !bits.layout_dirty() || live.contains(id) || arena.get(*id).is_none() {
                    continue;
                }
                if independent_contents.contains(id) {
                    continue;
                }
                let mut at = arena.parent_of(*id);
                while let Some(p) = at {
                    if independent_contents.contains(&p) {
                        break;
                    }
                    if self.hidden_interiors.contains_key(&p) {
                        self.hidden_dirt.insert(*id);
                        break;
                    }
                    at = arena.parent_of(p);
                }
            }
        }
        if global_input_changed {
            // A global input change (theme, scale, direction) restyles every
            // live widget; a hidden interior gets it at its reveal.
            for interior in self.hidden_interiors.values() {
                self.hidden_dirt.extend(interior.iter().copied());
            }
        }
        for id in &revealed_interior {
            if self.hidden_dirt.remove(id) {
                visit.insert(*id);
            }
        }
        self.hidden_dirt.retain(|id| arena.get(*id).is_some());
        // ── Phase 7.1 T4-b (p7-1-32) — LAYOUT-BOUNDARY split membership + pin
        //    (see `Self::reconcile_plan_split_boundaries`) ──
        let SplitBoundaryPlan {
            split_boundaries,
            split_boundary_ids,
            split_boundary_size,
            all_boundary_ids,
            mut layout_boundary_child_node_ids,
        } = self.reconcile_plan_split_boundaries(arena, &topo, &live, &mut visit);
        // ── F1 / D123 — per-pass boundary accumulators (filled by the
        //    contribution pass + composition recompute, applied post-loop) ──
        let mut boundary_definite_this_pass: Vec<(WidgetId, bool)> = Vec::new();
        let mut boundary_composition_simple_this_pass: Vec<(WidgetId, bool)> = Vec::new();
        let mut eagerly_unsplit_this_pass: HashSet<WidgetId> = HashSet::new();
        // ── F1 / D123 — cfg-gated PRE-SCAN snapshots seeding the tail dual-walk
        //    cross-check (cloned BEFORE the contribution pass mutates the fields) ──
        #[cfg(debug_assertions)]
        let boundary_definite_pre_scan = self.layout_boundary_definite.clone();
        #[cfg(debug_assertions)]
        let boundary_composition_simple_pre_scan = self.layout_boundary_composition_simple.clone();

        // ── `with_theme` C7 — theme-scope coverage + layout-rev change detection
        //    (see `Self::reconcile_theme_scope`) ──
        let stage = openapp_trace::span_enter!("layout::reconcile_theme");
        let scope_of = self.reconcile_theme_scope(arena, root, &topo, &kids_of, &live, &mut visit);
        openapp_trace::span_exit!(stage);
        let stage = openapp_trace::span_enter!("layout::reconcile_font");
        let font_of =
            self.reconcile_font_cascade(arena, theme, &topo, &parent_of, &scope_of, &mut visit);
        openapp_trace::span_exit!(stage);
        // ── Pre-scan sets: scroll-content roots + natural-measure bodies +
        //    structural-placement containers (see `Self::reconcile_refresh_prescan_sets`) ──
        let stage = openapp_trace::span_enter!("layout::reconcile_prescan");
        let scroll_content_node_ids =
            self.reconcile_refresh_prescan_sets(arena, theme, &topo, &visit, &live, &scope_of);
        openapp_trace::span_exit!(stage);
        // ── FRESH composition-simplicity recompute for every layout boundary
        //    (see `Self::reconcile_recompute_composition_simplicity`) ──
        let composition_simple_now = self.reconcile_recompute_composition_simplicity(
            &all_boundary_ids,
            &kids_of,
            &mut boundary_composition_simple_this_pass,
        );
        // ── Upsert per-widget nodes — the seven contribution arms + measure
        //    wrap + W1b overlay + split-boundary pin + change-guarded set_style /
        //    set_node_context (see `Self::reconcile_contribution_pass`) ──
        let stage = openapp_trace::span_enter!("layout::reconcile_upsert");
        self.reconcile_contribution_pass(
            arena,
            root,
            viewport,
            theme,
            &topo,
            &visit,
            &parent_of,
            &scope_of,
            &font_of,
            memo_sink,
            restamp,
            &split_boundary_ids,
            &split_boundary_size,
            &all_boundary_ids,
            &composition_simple_now,
            &mut boundary_definite_this_pass,
            &mut eagerly_unsplit_this_pass,
        );
        openapp_trace::span_exit!(stage);

        // ── F1-B fix (council block F1-B) — RE-ATTACH an eagerly-unsplit
        //    boundary's children. A boundary the lagged pre-scan added to the
        //    detach set (`layout_boundary_child_node_ids`) but that the per-node
        //    loop just eagerly UN-split (its definiteness flipped false this pass)
        //    must keep its children under its OWN outer node — so DROP its child
        //    nodes from the detach set BEFORE the connected-edge wiring below,
        //    which re-attaches everything not in the set. The inner-root
        //    maintenance block further down skips (and frees) the boundary's
        //    inner root, so nothing double-parents. Done over the eagerly-unsplit
        //    set from the loop above (empty on every normal pass). ──────────────
        if !eagerly_unsplit_this_pass.is_empty() {
            for boundary_id in &eagerly_unsplit_this_pass {
                for kid in children_of(arena, *boundary_id) {
                    layout_boundary_child_node_ids.remove(&kid);
                }
            }
        }

        // ── Wire the CONNECTED topology (see `Self::reconcile_wire_connected_topology`) ──
        let stage = openapp_trace::span_enter!("layout::reconcile_wire");
        self.reconcile_wire_connected_topology(
            arena,
            &topo,
            &visit,
            &scroll_content_node_ids,
            &layout_boundary_child_node_ids,
        );
        openapp_trace::span_exit!(stage);

        // ── F1 fix — APPLY the per-pass boundary definiteness IN PLACE (only for
        //    the boundaries VISITED this pass, so an unvisited boundary keeps its
        //    last-recorded value — the map persists across settle frames like
        //    `layout_boundary_solved_sizes`). Read NEXT pass by the split
        //    pre-scan (council block F1). Skipped on the (b) dual-walk PIN-ONLY
        //    reference: it never splits/re-homes, and it must not perturb the
        //    production tree's definiteness (it builds a FRESH scratch anyway). ──
        if !self.boundary_pin_only_mode {
            for (id, definite) in boundary_definite_this_pass {
                if definite {
                    self.layout_boundary_definite.insert(id);
                } else {
                    self.layout_boundary_definite.remove(&id);
                }
            }
        }

        // ── D123 fix — APPLY the per-pass boundary COMPOSITION-SIMPLICITY IN
        //    PLACE. Unlike definiteness (recorded in the per-node loop, so only
        //    for VISITED boundaries), the fence recompute above ran over the WHOLE
        //    topology (its (a)/(b)/(c) tests are cheap topo scans), so this
        //    refreshes EVERY boundary each pass — an unvisited boundary whose
        //    interior composition is unchanged simply re-records the same value.
        //    Read NEXT pass by the split pre-scan (council blocks D1/D2/D3).
        //    Skipped on the (b) dual-walk PIN-ONLY reference (it never
        //    splits/re-homes and must not perturb the production tree). ───────────
        if !self.boundary_pin_only_mode {
            for (id, simple) in boundary_composition_simple_this_pass {
                if simple {
                    self.layout_boundary_composition_simple.insert(id);
                } else {
                    self.layout_boundary_composition_simple.remove(&id);
                }
            }
        }

        // ── Maintain the internal inner root per split boundary
        //    (see `Self::reconcile_maintain_inner_roots`) ──
        self.reconcile_maintain_inner_roots(
            arena,
            &live,
            &split_boundaries,
            &split_boundary_ids,
            &eagerly_unsplit_this_pass,
            &scroll_content_node_ids,
        );

        // ── Phase 7.1 T2-b (p7-1-11) — DEBUG DUAL-WALK CROSS-CHECK
        //    (ruling-3(b)): the incremental walk must agree with a scratch
        //    FULL walk of the same arena state ─────────────────────────────
        //
        // After the dirty-scoped (incremental) walk above produced this pass's
        // connected tree, run the UNPRUNED full reconcile into a SCRATCH
        // `ShadowTree` over the identical arena state and `debug_assert!` the
        // two agree across the four surfaces the divergence compare checks
        // (mapping key set + per-widget child WidgetIds + per-node `taffy::Style`
        // + the three pre-scan sets). A mis-reconciled arm (a stranded
        // scroll-content root, a stale full-bleed/grid child style, a pre-scan
        // entry not dropped for a removed widget) is caught THE INSTANT it
        // happens in a debug run, naming the diverging `WidgetId`, instead of
        // being silently committed and only surfacing as a downstream geometry
        // bug.
        //
        // Gated by BOTH `cfg(debug_assertions)` AND the `OPENAPP_SHADOW_DUAL_WALK`
        // env var so it is OFF by default in every normal debug test / `cargo
        // run` (it re-styles + re-measures EVERY node, so leaving it on would
        // re-inflate the O(dirty-spine) visit count p7-1-10's perf witness
        // measures — the perf witness runs in debug with the env var UNSET, so
        // it stays GREEN). Turn it on with `OPENAPP_SHADOW_DUAL_WALK=1` to have
        // every production reconcile self-check. The always-on
        // `shadow_dual_walk_divergence_for_test` accessor (`runtime.rs`) is the
        // separate, explicit test seam that surfaces the same diff on demand.
        #[cfg(debug_assertions)]
        {
            // SUPPRESSION GUARD: skip the cross-check when we are already inside
            // a scratch reconcile (`scratch_full_reconcile` would otherwise spawn
            // ANOTHER scratch → unbounded recursion) or inside the accessor's own
            // incremental reconcile (the accessor performs + reports the compare
            // itself). Only the OUTER real reconcile evaluates it. See
            // `SUPPRESS_CROSS_CHECK`.
            if openapp_env::env_flag("OPENAPP_SHADOW_DUAL_WALK", openapp_env::Default::Off)
                && !SUPPRESS_CROSS_CHECK.with(|f| f.get())
            {
                // Phase 7.1 T4-b (p7-1-32) — seed the scratch with THIS tree's
                // recorded boundary sizes AND the PRE-SCAN definiteness (F1) AND
                // the PRE-SCAN composition-simplicity (D123) so it splits the same
                // boundaries (the digest stays equal; see `scratch_full_reconcile`).
                // `layout_boundary_solved_sizes` is not mutated during reconcile
                // (only in `solve`), so a tail clone is fine; the DEFINITENESS +
                // COMPOSITION-SIMPLICITY sets ARE mutated by the per-node
                // loop / fence apply, so we seed the PRE-SCAN snapshots (the values
                // that drove the production split), never the post-loop clones.
                let boundary_sizes = self.layout_boundary_solved_sizes.clone();
                let scratch = Self::scratch_full_reconcile(
                    arena,
                    root,
                    viewport,
                    theme,
                    direction,
                    scale_factor,
                    memo_sink,
                    restamp,
                    // Fix #2 (C) M2 — prune the SAME detached-root subtrees in the
                    // scratch oracle, else its connected tree would carry the
                    // modal descendants the live (pruned) tree dropped → a false
                    // T2-b divergence.
                    detached_roots,
                    &boundary_sizes,
                    &boundary_definite_pre_scan,
                    &boundary_composition_simple_pre_scan,
                    self.independent_roots.then_some(self.root_sizing),
                );
                if let Some(diff) = self.dual_walk_divergence(&scratch) {
                    debug_assert!(
                        false,
                        "PHASE 7.1 T2-b DUAL-WALK DIVERGENCE (in-reconcile debug \
                         cross-check): the dirty-scoped incremental reconcile \
                         produced a DIFFERENT connected tree than a scratch FULL \
                         reconcile of the identical arena state. The dirty-scoped \
                         walk stranded or mangled a special-case arm (scroll-content \
                         root, natural-measure body, structural placement, \
                         full-bleed/grid child) or failed to drop a removed widget \
                         from a pre-scan set.\n\n  diff = {diff}"
                    );
                }
            }
        }

        #[cfg(any(test, feature = "__test-support"))]
        RECONCILE_WALK_LOG.with(|l| {
            if let Some(log) = l.borrow_mut().as_mut() {
                log.push((
                    topo.iter().map(|(id, _)| *id).collect(),
                    visit.iter().copied().collect(),
                ));
            }
        });

        self.walked = live;
        openapp_trace::span_exit!(reconcile_span);
    }

    /// **CARD Z6** — reconcile stage: topology snapshot over the REAL
    /// arena ids; returns `(topo, live, hidden roots walked)`.
    ///
    /// **A hidden subtree's ROOT is walked (it carries the placement
    /// fact teardown and reveal read; its child list keeps the interior wired
    /// under it), its INTERIOR is not:** the root is `display: None` and
    /// nothing under it is solved, so the walk — and every pass over `topo` —
    /// costs N + H per reconcile, not N + H·M. A placement that SHOWS a root
    /// the walk stopped at flips its fact mid-solve; the solve records it
    /// ([`Self::take_revealed_mid_solve`]) and the runtime reconciles + solves
    /// again in the same frame ([`Self::settle_reveals`]), so the revealed
    /// interior is in that pass's topology (placement order, fixed point)
    /// exactly as a shown subtree.
    fn reconcile_topology_snapshot(
        arena: &WidgetArena,
        root: WidgetId,
        detached_roots: &std::collections::HashSet<WidgetId>,
        independent_roots: bool,
    ) -> TopologySnapshot {
        // ── Topology snapshot over REAL arena ids ──────────────────
        // Pre-order walk from the window root via `Widget::children`.
        // Overlay channels (popup/dialog/find-bar/menu) are NOT
        // reachable from `children`, so they are excluded by
        // construction (ADR §(d)).
        let mut topo: Vec<(WidgetId, Vec<WidgetId>)> = Vec::new();
        let mut live: HashSet<WidgetId> = HashSet::new();
        let mut hidden_roots: Vec<WidgetId> = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            // **P4.15.13 — skip a stale child-list entry whose arena slot is
            // gone.** A container's `Widget::children` re-emits its own
            // `Vec<WidgetId>`; a container that does NOT override
            // `forget_child` (e.g. a bare test fixture) leaves a removed
            // child's id in that Vec for one frame after `Runtime::remove_widget`
            // drops the arena slot. The old per-container driver tolerates
            // this — `layout_subtree`'s `arena.get(id)` returns `None` and it
            // skips the id (no bounds written). The connected reconcile must
            // tolerate it identically: an id with no live arena slot is NOT a
            // real node, so do not create a phantom shadow node for it (which
            // would commit a degenerate rect under the removed id, defeating
            // the bounds-drop on removal —
            // `runtime.rs` `container_removal_sweeps_*` pins this). The
            // dead-node sweep below then frees any prior-frame shadow node for
            // the now-absent id.
            if arena.get(id).is_none() {
                continue;
            }
            if !live.insert(id) {
                // Defensive: an arena cycle would otherwise loop
                // forever. The arena is a tree by construction, so this
                // never trips in practice; it keeps the walk total.
                continue;
            }
            // Fix #2 (C) M2 — a DETACHED ROOT (a mounted modal) enters `live`
            // (so it keeps its own constraint-driven shadow node + box) but is
            // recorded as a LEAF: its children are NOT pushed onto the walk
            // stack, so its whole descendant subtree is pruned from the
            // connected tree. `anchor_modal_overlays` is the sole solver +
            // committer of that subtree.
            if detached_roots.contains(&id) {
                topo.push((id, Vec::new()));
                continue;
            }
            // Child participation is itself a layout input. Track the read on
            // its actual container owner before deciding the owned-root cuts;
            // the contribution pass runs only after this topology is fixed.
            let _tracking_guard = openapp_signals::SignalRuntime::push_widget_tracking(
                id,
                openapp_signals::FieldTag::LayoutAffecting,
            );
            let mut kids = children_of(arena, id);
            // An empty child list cannot contain a root to cut. Avoid reading
            // clean leaf declarations merely to discover that fact again.
            if independent_roots && !kids.is_empty() {
                if let Some(crate::TaffyStyleContribution::ScrollViewport {
                    content_id: Some(content),
                    ..
                }) = arena
                    .get(id)
                    .and_then(|widget| widget.taffy_style_contribution())
                {
                    kids.retain(|child| *child != content);
                }
            }
            if id != root && (arena.visibility(id) != crate::Visibility::Shown) {
                hidden_roots.push(id);
            } else {
                stack.extend(kids.iter().copied());
            }
            topo.push((id, kids));
        }
        (topo, live, hidden_roots)
    }

    /// Take (and reset) whether the last solve showed a root the
    /// walk stopped at. `true` asks for one more reconcile + solve; callers go
    /// through [`Self::settle_reveals`].
    pub(crate) fn take_revealed_mid_solve(&mut self) -> bool {
        std::mem::take(&mut self.revealed_mid_solve)
    }

    /// __test-support — the layout dirt parked under hidden roots.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn parked_dirt_for_test(&self) -> Vec<WidgetId> {
        self.hidden_dirt.iter().copied().collect()
    }

    /// **The one door for "reconcile + solve until no reveal".** Call
    /// it right after a reconcile + solve, with the same reconcile arguments;
    /// the restamp set is the one that reconcile ran with (kept by the tree, so
    /// no caller can hand a later round a different one). While the last solve's placement
    /// showed a root the walk stopped at, it reconciles (now walking that
    /// interior), runs `before_solve` (a caller's root pin) and solves again. A
    /// nested reveal — a hidden subtree whose own hidden child's fact changed
    /// while hidden — takes one round per level; the rounds are bounded, and an
    /// exhausted bound is reported (`layout::reveal_rounds_exhausted`) and
    /// returns `true`: the reveal is still PENDING (this frame commits without
    /// that interior), and the caller owes the window another layout — the
    /// next frame's walk descends the root the placement now shows, so the
    /// reveal converges over the following frames and then idles.
    #[allow(clippy::too_many_arguments)]
    #[must_use = "an exhausted settle owes the window another layout"]
    pub(crate) fn settle_reveals(
        &mut self,
        arena: &WidgetArena,
        root: WidgetId,
        viewport: Size,
        theme: &ComputedStyle,
        direction: LayoutDirection,
        scale_factor: f32,
        memo_sink: &std::rc::Rc<std::cell::RefCell<MeasureMemo>>,
        detached_roots: &std::collections::HashSet<WidgetId>,
        mut before_solve: impl FnMut(&mut Self) -> Size,
    ) -> bool {
        let mut rounds = 0u64;
        while self.take_revealed_mid_solve() {
            if rounds == MAX_REVEAL_ROUNDS {
                openapp_trace::event!(
                    "layout::reveal_rounds_exhausted",
                    "root" => root.raw().get(),
                    "rounds" => rounds,
                );
                return true;
            }
            rounds += 1;
            let restamp = std::mem::take(&mut self.round_restamp);
            self.reconcile(
                arena,
                root,
                viewport,
                theme,
                direction,
                scale_factor,
                memo_sink,
                &restamp,
                detached_roots,
            );
            self.round_restamp = restamp;
            let solve_viewport = before_solve(self);
            self.solve(solve_viewport, arena, theme);
        }
        false
    }

    /// **The hidden-interior bookkeeping, once per reconcile.** A root
    /// hidden this walk and not yet recorded gets its interior recorded off the
    /// ARENA (its whole subtree, stopping at detached roots). A recorded root
    /// the walk now DESCENDED (revealed) loses its record and returns its
    /// interior — the caller serves the layout dirt parked under it while
    /// hidden ([`Self::hidden_dirt`]), each widget exactly once. Every other
    /// record the walk did not stop at goes too (a dead root, or one inside
    /// another hidden interior — whose nodes the outer record keeps warm, and
    /// which the walk records again when it reaches it hidden).
    fn reconcile_hidden_interiors(
        &mut self,
        arena: &WidgetArena,
        live: &HashSet<WidgetId>,
        hidden_roots: &[WidgetId],
        kids_of: &HashMap<WidgetId, &Vec<WidgetId>>,
        detached_roots: &std::collections::HashSet<WidgetId>,
    ) -> Vec<WidgetId> {
        let independent_contents: HashSet<_> = self
            .scroll_content_roots
            .iter()
            .filter(|_| self.independent_roots)
            .map(|(_, content, _)| *content)
            .collect();
        let hidden: HashSet<WidgetId> = hidden_roots.iter().copied().collect();
        let revealed: Vec<WidgetId> = self
            .hidden_interiors
            .keys()
            .filter(|r| live.contains(*r) && !hidden.contains(*r))
            .copied()
            .collect();
        // A revealed subtree's layout is new this frame: its root is layout
        // dirty, so the commit descends it rather than re-publishing the
        // (absent or hidden-time) bounds a clean subtree would copy.
        for r in &revealed {
            arena.with_dirty_bits(*r, |bits| bits.mark_layout());
        }
        // A record lives while the walk stops at its root. A hidden root nested
        // inside another hidden interior loses it; its nodes stay warm under
        // the outer record, and it is recorded again, off the arena, by the
        // reconcile that walks it as a hidden root — before that round's solve
        // can reveal it.
        self.hidden_interiors.retain(|r, _| hidden.contains(r));
        for root in hidden_roots {
            if self.hidden_interiors.contains_key(root) {
                continue;
            }
            // The interior is read off the ARENA (once, when the root is first
            // found hidden), not off the last walk: a hidden root found under a
            // just-revealed one was last walked before that one hid, or never.
            let mut interior = HashSet::new();
            let mut stack: Vec<WidgetId> = children_of(arena, *root);
            while let Some(id) = stack.pop() {
                if independent_contents.contains(&id) {
                    continue;
                }
                if arena.get(id).is_some() && interior.insert(id) && !detached_roots.contains(&id) {
                    stack.extend(children_of(arena, id));
                }
            }
            self.hidden_interiors.insert(*root, interior);
        }
        let mut interior = Vec::new();
        let mut stack: Vec<WidgetId> = revealed
            .iter()
            .filter_map(|r| kids_of.get(r))
            .flat_map(|kids| kids.iter().copied())
            .collect();
        while let Some(id) = stack.pop() {
            if live.contains(&id) {
                interior.push(id);
                if let Some(kids) = kids_of.get(&id) {
                    stack.extend(kids.iter().copied());
                }
            }
        }
        // w5-81 — a revealed subtree APPEARS: every declared viewport in it
        // (a revealed root included) owes its appearance flash at its next
        // commit while shown.
        for id in revealed.iter().chain(interior.iter()) {
            if let Some(viewport) = arena.scroll_viewport_for(*id) {
                viewport.note_appearance();
            }
        }
        interior
    }

    /// **CARD Z6** — reconcile stage: free nodes for departed widgets
    /// (removal observable) + the removal half of incremental pre-scan
    /// maintenance. Verbatim extraction of the inlined block.
    fn reconcile_free_dead_nodes(&mut self, arena: &WidgetArena, live: &HashSet<WidgetId>) {
        // ── Free nodes for departed widgets (removal observable) ───
        // w5-75 — a hidden interior is not walked, so it is not `live`; its
        // nodes and bookkeeping are KEPT while its widgets are alive (a warm
        // reveal) and freed the moment one dies (no growth while hidden).
        let warm: HashSet<WidgetId> = self
            .hidden_interiors
            .values()
            .flat_map(|interior| interior.iter().copied())
            .filter(|id| arena.get(*id).is_some())
            .collect();
        let kept = |id: &WidgetId| live.contains(id) || warm.contains(id);
        let dead: Vec<WidgetId> = self.nodes.keys().copied().filter(|id| !kept(id)).collect();
        for id in &dead {
            self.resolved_sizing.remove(id);
            if let Some(proxy) = self.measure_proxies.remove(id) {
                let _ = self.tree.remove(proxy);
            }
            if let Some(node) = self.nodes.remove(id) {
                // `Err` fires only for an unknown NodeId — benign (the
                // mapping entry is gone regardless), matching the live
                // driver's `remove_widget` swallow.
                let _ = self.tree.remove(node);
            }
        }
        // Phase 7.1 T2-a (p7-1-10) — INCREMENTAL PRE-SCAN MAINTENANCE, removal
        // half. Under the dirty-scoped walk the three pre-scan sets are no
        // longer `.clear()`'d each pass, so the removal-staleness discipline
        // the old clear provided is preserved HERE: drop every pre-scan entry
        // that references a dead widget (as owner OR as its content/body/child
        // reference). A removed ScrollArea / structural container / natural-
        // measure body thus never leaves a stale entry — the exact guarantee
        // the P4.15.10/13/14 `.clear()` gave, keyed on removal instead of on
        // every pass. `live.contains` is the fast membership test (a departed
        // node is absent from `live`).
        if !dead.is_empty() {
            self.scroll_content_roots
                .retain(|(scroll_id, content_id, _)| {
                    kept(scroll_id) && (self.independent_roots || kept(content_id))
                });
            self.natural_measure_bodies
                .retain(|(owner, body, _)| kept(owner) && kept(body));
            self.structural_placement_containers
                .retain(|(container, _)| kept(container));
            // w3-12 — same discipline for the content-floor bases: a removed
            // structural container must not leave its floor behind for a
            // later widget that happens to reuse the id.
            self.content_floor_mins
                .retain(|container, _| kept(container));
            self.content_floor_stale.retain(|container| kept(container));
            self.content_floor_touched.retain(|id| kept(id));
            self.content_floor_rewired.retain(|id| kept(id));
            self.pre_placement_extents.retain(|child, _| kept(child));
            self.transparent_items.retain(|wrapper, _| kept(wrapper));
            // Phase 7.1 T4-b (p7-1-32) — dead-boundary sweep. A removed
            // `layout_boundary()` widget's INTERNAL inner-root taffy node
            // (option (i): a bare `taffy::NodeId` with no `WidgetId`, so the
            // `dead` set above — keyed on `self.nodes` `WidgetId`s — never
            // catches it) must be `self.tree.remove`'d here so no orphan taffy
            // node leaks (mirror the `self.tree.remove` in the dead-node sweep
            // above). Its re-parented children's nodes are freed by that
            // dead-node sweep when THEY die; here we only free the internal
            // root + drop the boundary's `layout_boundary_roots` /
            // `layout_boundary_solved_sizes` entries.
            self.layout_boundary_roots
                .retain(|(boundary_id, inner_root)| {
                    if kept(boundary_id) {
                        true
                    } else {
                        let _ = self.tree.remove(*inner_root);
                        false
                    }
                });
            self.layout_boundary_solved_sizes
                .retain(|boundary_id, _| kept(boundary_id));
            // Phase 7.1 T4-b (p7-1-32), F1 fix — drop dead boundaries'
            // definiteness so a re-used `WidgetId` never inherits a stale gate.
            self.layout_boundary_definite
                .retain(|boundary_id| kept(boundary_id));
            // Phase 7.1 T4-b (p7-1-32), D123 fix — drop dead boundaries'
            // composition-simplicity for the SAME reason (a re-used `WidgetId`
            // must never inherit a stale fence).
            self.layout_boundary_composition_simple
                .retain(|boundary_id| kept(boundary_id));
        }
    }

    /// **CARD Z6** — reconcile stage: the per-widget upsert loop — the
    /// seven contribution arms + measure-context wrap + W1b overlay + the (4b)
    /// split-boundary proxy pin + the change-guarded `set_style` /
    /// `set_node_context`. Verbatim extraction of the inlined loop; the produced
    /// per-pass boundary-definiteness and eager-unsplit sets are returned through
    /// the `&mut` accumulators.
    #[allow(clippy::too_many_arguments)]
    fn reconcile_contribution_pass(
        &mut self,
        arena: &WidgetArena,
        root: WidgetId,
        viewport: Size,
        theme: &ComputedStyle,
        topo: &[(WidgetId, Vec<WidgetId>)],
        visit: &HashSet<WidgetId>,
        parent_of: &HashMap<WidgetId, WidgetId>,
        scope_of: &HashMap<WidgetId, Rc<ScopedTheme>>,
        font_of: &HashMap<WidgetId, Rc<ComputedStyle>>,
        memo_sink: &std::rc::Rc<std::cell::RefCell<MeasureMemo>>,
        restamp: &std::collections::HashSet<WidgetId>,
        split_boundary_ids: &HashSet<WidgetId>,
        split_boundary_size: &HashMap<WidgetId, Size>,
        all_boundary_ids: &HashSet<WidgetId>,
        composition_simple_now: &HashSet<WidgetId>,
        boundary_definite_this_pass: &mut Vec<(WidgetId, bool)>,
        eagerly_unsplit_this_pass: &mut HashSet<WidgetId>,
    ) {
        // ── Upsert per-widget nodes ────────────────────────────────
        // (reuse arm keeps NodeIds stable — the stability observable).
        //
        // P4.15.7 — the STYLE SOURCE for flex containers / spacers / fills
        // is now the widget's own `Widget::taffy_style_contribution` contribution (the
        // persistent per-widget style), NOT the wave-2 capture-from-bridge.
        // A widget that returns `None` (intrinsic leaf: `Text`, `Button`,
        // `TestBox`, …) keeps the captured-from-bridge intrinsic style,
        // composed with the `measure_context` content-sized override.
        //
        // Phase 7.1 T2-a (p7-1-10) — DIRTY-SCOPED: iterate ONLY the visit set,
        // not all of `topo`. A clean node outside the dirty spine keeps its
        // persistent shadow node + taffy style + `node_context` (never re-read,
        // never re-stamped, never re-marked dirty), so this loop's expensive
        // per-node `taffy_style_contribution` / parent-contribution /
        // `measure_context` reads run ONLY for the dirty spine + its
        // parent-owned clean children. This is the read the perf witness
        // observes zeroing for clean flex siblings.
        //
        // w5-150 — the topmost transparent wrappers whose child's flex-item
        // fields changed in this pass (stamped by the closing step below).
        let mut transparent_changed: Vec<WidgetId> = Vec::new();
        for (id, kids) in topo {
            if !visit.contains(id) {
                continue;
            }
            // ── P4.15.14-a3 — the re-homed `LayoutAffecting` tracking guard
            // (site 1: reconcile-time per-widget hook reads) ──────────────
            //
            // The old driver's `layout_subtree` pushed
            // `(id, FieldTag::LayoutAffecting)` around each widget's
            // `layout()` body (`runtime.rs` — the SOLE pre-a3 LayoutAffecting
            // registration site, deleted by P4.15.14-a). On the connected
            // pass the per-widget LAYOUT-FEEDING signal reads are the
            // first-class hook reads this iteration performs: the widget's
            // own `taffy_style_contribution()`, the PARENT's `taffy_style_contribution()` (the
            // full-bleed / grid-cell / structural-rect placement channels —
            // a parent-signal change re-styles THIS child's node, so the
            // `(child, parent_signal)` edge is layout-correct), the
            // `measure_context(theme)` construction (where e.g. `Text`
            // reads `self.content.get()`), and `grid_child_content_floor`'s
            // measure-context invocation. ALL of them run under THIS
            // per-widget RAII guard so every such read registers a
            // `(id, sig, LayoutAffecting)` edge EVERY pass — without it,
            // post-deletion `Signal::set` marks nothing `layout_dirty` and
            // the P4.15.15 skip gate re-publishes stale bounds forever.
            //
            // Tag discipline (maker-ruled, a3): the guard spans the WHOLE
            // iteration; every signal read inside it — including any
            // theme-derived signal a hook chooses to read — is by
            // construction a STYLE/MEASURE input of this node, i.e.
            // layout-feeding, so it registers `LayoutAffecting`. No read is
            // selectively excluded. On the still-bridged A-side the old
            // `layout_subtree` guard registers the same `(id, sig, tag)`
            // tuples; the subscription index dedups on the FULL tuple
            // (P3.6 SD-4), so double-registration is edge-set idempotent
            // (BT-2 `two_edges` stays exactly 2).
            //
            // Fully-qualified path (no new `use`): keeps the import block
            // byte-identical so the pinned 14-a deletion diff (`f7fcdef7`)
            // still applies cleanly onto this file (hazard (ii)).
            let _tracking_guard = openapp_signals::SignalRuntime::push_widget_tracking(
                *id,
                openapp_signals::FieldTag::LayoutAffecting,
            );
            // The size-unpin discriminator is STRUCTURAL: a node WITH
            // children is a container (unpin its captured size-pin to
            // `Auto`); a childless node is a leaf (keep its captured
            // `Length(w)×Length(h)` intrinsic). Keying on
            // `taffy::Display` is WRONG here — a fixed-leaf style is
            // built with `..Default::default()`, whose `Display`
            // defaults to `Flex`, so a `Display`-based check would
            // mis-unpin every leaf and collapse it.
            // **Phase 6.6 A7** — the per-node declared sizing, threaded into
            // `style_from_contribution` so the `C::ScrollViewport` arm can pin a
            // sized ScrollArea's viewport clip box. This is the SAME read the
            // W1b overlay block performs below (`arena.get(*id).layout_style()`),
            // sourced ONCE here because the viewport overlay is suppressed — so
            // the declared sizing must reach the arm through this param instead.
            // CARD A4 — the node's covering-scope cascade: the SAME `scope_of`
            // resolution the content-leaf `measure_context` read uses (the
            // scope's cascade root when a `with_theme` scope covers this node,
            // else the window root `theme`). Threaded to `layout_style_resolved`
            // so a type-derived extent (a menu row's pitch) is laid at the
            // resolved type the paint walk draws at — layout and paint cannot
            // disagree. A borrow: zero clone, zero per-node allocation.
            //
            // Card `padding-defaults` — read BEFORE this node's own
            // `taffy_style_contribution()`: the documented order
            // (`Widget::layout_style_resolved`) that lets a widget resolve
            // cascade-dependent geometry (a spacing-token gap, a stock
            // padding) which its cascade-less contribution and
            // `structural_placement` then read in the SAME pass.
            let node_cascade = resolved_node_cascade(
                font_of.get(id).map(Rc::as_ref),
                scope_of.get(id).map(Rc::as_ref),
                theme,
            );
            let node_sizing = arena
                .get(*id)
                .map(|w| w.layout_style_resolved(node_cascade))
                .unwrap_or_default();
            self.resolved_sizing.insert(*id, node_sizing);
            let contribution = arena.get(*id).and_then(|w| w.taffy_style_contribution());
            // w3-33 — an `OwnSize::Measured` structural container is styled as
            // the MEASURED LEAF it sizes like: its own node goes through the
            // very code a contribution-less, childless leaf goes through (the
            // leaf family row, the CSZ-1 suppression, margin / aspect / min /
            // max, the measure block), and only its measure moves — onto its
            // proxy (`measure_proxies`), below. Its children are placed out of
            // flow by the structural pass (it stays a placement container: the
            // pre-scan reads the arena's contribution, not this one).
            let measured = matches!(
                contribution,
                Some(crate::TaffyStyleContribution::StructuralContainer {
                    own_size: crate::OwnSize::Measured,
                    ..
                })
            );
            // An Auto structural container may also measure its OWN chrome.
            // Keep its structural style and real-child floor; only its own
            // preferred content rides the existing private measuring leaf.
            let auto_structural = matches!(
                contribution,
                Some(crate::TaffyStyleContribution::StructuralContainer {
                    own_size: crate::OwnSize::Auto,
                    ..
                })
            );
            let contribution = if measured { None } else { contribution };
            // EVERY leaf answers the one size door
            // (`intrinsic_size` / `measure_context`) or declares a
            // `taffy_style_contribution`: `Renderable` is paint-only, and the
            // no-hook `Renderable::layout` fallback that sized a door-less
            // leaf is gone. A door-less childless widget is refused here, in
            // every position (flex child, grid cell, full-bleed child, root)
            // and in every build: a release build must not lay it out at zero
            // size without a word.
            if contribution.is_none() && kids.is_empty() && !measured {
                if let Some(w) = arena.get(*id) {
                    let door = w.measure_context(&crate::MeasureCtx::new(
                        font_of
                            .get(id)
                            .map(Rc::as_ref)
                            .unwrap_or_else(|| scope_of.get(id).map(|s| &s.root).unwrap_or(theme)),
                        self.direction,
                        self.scale_factor,
                    ));
                    assert!(
                        door.is_some(),
                        "`{}` is a childless widget with no size door: answer `intrinsic_size` / \
                         `measure_context`, or declare a `taffy_style_contribution` — `Renderable` \
                         is paint-only",
                        w.type_name(),
                    );
                }
            }
            // A childless leaf whose one size door answers
            // `IntrinsicSize::rigid` keeps the definite shape the retired
            // `IntrinsicLeaf` contribution gave it (`Self::rigid_leaf_style`).
            let rigid = if contribution.is_none() && kids.is_empty() {
                arena
                    .get(*id)
                    .and_then(|w| {
                        w.intrinsic_size(&crate::MeasureCtx::new(
                            font_of.get(id).map(Rc::as_ref).unwrap_or_else(|| {
                                scope_of.get(id).map(|s| &s.root).unwrap_or(theme)
                            }),
                            self.direction,
                            self.scale_factor,
                        ))
                    })
                    .filter(crate::IntrinsicSize::is_rigid)
                    .map(|i| i.size())
            } else {
                None
            };
            if *id == root {
                self.rigid_root = rigid.map(|size| (*id, size));
            }
            let has_children = !kids.is_empty() && !measured;
            // P4.15.7 — the full-bleed child (`InlineFilePicker`): a CHILD whose
            // parent is a `FillContainer { full_bleed_child: true }` is sized
            // `Percent(1.0) × Percent(1.0)` (local (0,0), sized to the parent),
            // which OVERRIDES both its captured
            // intrinsic leaf size AND the measure-context Auto override below
            // (the full-bleed Percent governs the child's size, not its
            // intrinsic measure).
            // w5-150 — a wrapped child is styled as if it sat on its
            // transparent wrapper's parent line (`line_parent`): its fill, its
            // full-bleed and its main axis are that parent's.
            let line_parent_id = line_parent(arena, parent_of, *id);
            let parent_full_bleed = line_parent_id
                .and_then(|p| arena.get(p))
                .and_then(|w| w.taffy_style_contribution())
                .is_some_and(|c| {
                    matches!(
                        c,
                        crate::TaffyStyleContribution::FillContainer {
                            full_bleed_child: true,
                            ..
                        }
                    )
                });
            // ── sizing-ssot-21 (S2) — the sole-child MAIN-axis fill
            //    discriminator (".fill() means fill", C4-narrow). ──────────
            //
            // `true` ⇔ this node is the SOLE arena child of a `None`-regime
            // deliberate FILL parent (`FillContainer { full_bleed_child:
            // false, pass_through: false, align: None }` — a bare
            // `container()`; the `pass_through: false` key is R3, the
            // `align: None` key is the -21 regime discriminator, and a
            // full-bleed parent keeps its pre-existing `Percent(1)` child
            // stamp) AND this node's own family is fill-base-eligible:
            //   * `None` contribution (measure-context / no-hook leaf),
            //   * `FlexContainer` (a nested `column()`/`row()`),
            //   * `FillContainer { pass_through: false }` (a nested
            //     deliberate fill — grow already `1.0`, so the stamp is a
            //     genuine no-op; a `pass_through: true` reactive wrapper is
            //     EXCLUDED so its S1 derived-from-built-child grow is never
            //     clobbered — wrapper transparency outranks the fill base).
            // NOT eligible (D5): `IntrinsicLeaf` / `FixedSpacer` carry a
            // definite `Length × Length` basis taffy would grow PAST (and
            // CSZ-1 reads only declared LayoutStyle, so it cannot see the
            // contribution-definite extent — this family gate is what keeps
            // `behav_container_align` green); `GrowSpacer` is already `1.0`;
            // `ScrollViewport` / `IntrinsicFill` are fill-family (grow
            // already `1.0` in-arm — no-op, and their W1b overlay is
            // suppressed so a post-arm stamp would clobber the in-arm
            // declared-flex composition); `StructuralContainer` /
            // `GridContainer` likewise compose declared flex in-arm /
            // own their placement.
            //
            // CONSUMED at the sole-child `flex_grow = 1.0` BASE stamp below
            // (after the measure-context block, before the W1b overlay), so
            // declared `.hug()` / `.flex_grow(0)` / widths keep winning via
            // the Some-gated `resolve_child_sizing` compose + CSZ-1.
            let parent_fill_stretches_child = {
                let eligible_family = match contribution.as_ref() {
                    None => rigid.is_none(),
                    Some(crate::TaffyStyleContribution::FlexContainer { .. }) => true,
                    Some(crate::TaffyStyleContribution::FillContainer { pass_through, .. }) => {
                        !pass_through
                    }
                    Some(_) => false,
                };
                eligible_family
                    && line_parent_id.is_some_and(|p| {
                        arena
                            .get(p)
                            .and_then(|w| w.taffy_style_contribution())
                            .is_some_and(|c| {
                                matches!(
                                    c,
                                    crate::TaffyStyleContribution::FillContainer {
                                        full_bleed_child: false,
                                        pass_through: false,
                                        align: None,
                                        ..
                                    }
                                )
                            })
                            && children_of(arena, p).len() == 1
                    })
            };
            // ── P4.15.8 — GRID CHILD PLACEMENT (parent → child) ────────
            // A grid child's cell is owned by the PARENT `Grid` (the
            // `GridContainer { placements, .. }` contribution), not the
            // child widget — a `test_box`/`Text` leaf has no idea what
            // cell it occupies (GAP §2). So, like the
            // full-bleed encoding above, read the PARENT's contribution
            // and, if it is a `GridContainer`, pull THIS child's
            // real-id-keyed placement + the parent's tracks (needed for
            // the per-axis intrinsic gate). `None` ⇒ not a grid child.
            let grid_child: Option<GridChildLeaf> = parent_of
                .get(id)
                .and_then(|p| arena.get(*p))
                .and_then(|w| w.taffy_style_contribution())
                .and_then(|c| match c {
                    crate::TaffyStyleContribution::GridContainer {
                        columns,
                        rows,
                        placements,
                        ..
                    } => placements
                        .iter()
                        .find(|p| p.id == *id)
                        .copied()
                        .map(|placement| {
                            GridChildLeaf::directed(
                                placement,
                                &columns,
                                &placements,
                                rows,
                                self.direction,
                            )
                        }),
                    _ => None,
                });
            // ── P4.15.9 — STRUCTURAL CHILD PLACEMENT (parent → child) ──
            // A structural container's child rect is owned by the PARENT
            // (`Sidebar` content / `Splitter` region / `DisclosureGroup`
            // body) — the child is an opaque content leaf/subtree with no
            // idea of its imperative per-pass rect. Like the grid-child
            // encoding above, read the PARENT's contribution and, if it is
            // a `StructuralContainer`, pull THIS child's real-id-keyed
            // absolute rect. `None` ⇒ not a structural child. The child is
            // stamped `position: Absolute` + `inset { left, top }` +
            // `size: Length × Length` so the connected solve places it at
            // the EXACT parent-local rect the live `__lay_out_children`
            // returned (shadow == live byte-for-byte). A `StructuralChild`
            // OVERRIDES any flex contribution the child might also carry
            // (e.g. a `Column` content widget): the parent's imperative
            // placement is authoritative for the child's own rect, while
            // the child's flex contribution still governs ITS OWN
            // descendants' layout INSIDE the absolutely-placed box.
            let structural_child: Option<openapp_geo::space::Rect<openapp_geo::space::Local>> =
                parent_of
                    .get(id)
                    .and_then(|p| arena.get(*p))
                    .and_then(|w| w.taffy_style_contribution())
                    .and_then(|c| match c {
                        crate::TaffyStyleContribution::StructuralContainer { children, .. } => {
                            children.iter().find(|p| p.id == *id).map(|p| p.rect)
                        }
                        _ => None,
                    });
            // ── W1b — LAYOUT-STYLE OVERLAY GATE ───────────────────────
            // Whether THIS node takes the `Widget::layout_style()` overlay
            // (margin / min / max), computed HERE — before the
            // `match contribution` below MOVES `contribution` (the
            // contribution enum is Clone-not-Copy). The gate is a `bool`
            // (Copy), so it survives to the stamp site after the move.
            //
            // APPLY for leaves + `FlexContainer` + `FillContainer` +
            // `GridContainer` (the in-flow, size-resolved families whose
            // outer rect the overlay legitimately shapes). SUPPRESS for a
            // `StructuralContainer` / `ScrollViewport` contribution and for
            // any structural-child / grid-child PLACEMENT: those paths are
            // size/placement-authoritative — a structural child's rect is
            // the parent's imperative absolute placement (and
            // `apply_structural_child_placement` already clears min/max to
            // `Auto`), a grid child's outer rect is its cell, and a scroll
            // viewport is the clip box / its content a separate root. The
            // suppression is defense-in-depth: stamping a margin/min/max on
            // a definitely-placed node would fight the authoritative rect.
            let layout_overlay_applies = structural_child.is_none()
                && grid_child.is_none()
                && !matches!(
                    contribution.as_ref(),
                    Some(crate::TaffyStyleContribution::StructuralContainer { .. })
                        | Some(crate::TaffyStyleContribution::ScrollViewport { .. })
                );
            // Child CROSS-axis `align_items` this node applies to its in-flow
            // children (`None` ⇒ taffy's `Stretch` default — HEAD behavior).
            // Read off the CONCRETE inner widget (never the `Box` blanket impl,
            // which does NOT forward it — mirrors `layout_style` above), and
            // consumed ONLY by the `C::StructuralContainer` arm so a container
            // whose `structural_placement` reads its children's SOLVED cross
            // extents (Toolbar) can keep them at intrinsic height for centering.
            let structural_children_align =
                arena.get(*id).and_then(|w| w.structural_children_align());
            // **Phase 6.6 AIRTIGHT** — the MAIN flex axis THIS node's parent lays
            // its children along (`None` ⇒ no flex-line parent). `flex_grow` /
            // `flex_shrink` govern ONLY the parent's MAIN axis, so the
            // declared-extent flex-zeroing in the `C::ScrollViewport` arm (and the
            // W1b overlay below) must be scoped to a declaration on THIS axis — a
            // CROSS-axis-only declaration keeps the undeclared main axis's
            // grow-fill (SA-ARM-1 / CSZ-1). Sourced once here from the topology
            // (`parent_of` + the parent's contribution).
            let parent_main_axis = parent_flex_main_axis(arena, parent_of, *id);
            // ── IntrinsicFill × measure_context COMPOSE (the hug-preferred
            // mechanism) — captured here because the `match` below consumes
            // `contribution`. Consumed by the measure block after the match:
            // an `IntrinsicFill` leaf that ALSO carries a `measure_context`
            // keeps its fill facets (grow 1 / shrink 1 / basis 0 / Stretch)
            // while the closure feeds taffy's INTRINSIC sizing only, so a
            // hug-sized ancestor reads a real preferred ("max-content") extent
            // instead of 0 — the desktop-toolkit sizeHint idiom.
            // w5-105b — a structural container's `size` belongs to its own-size
            // pin (`own_size_pin_size`: a measured guess, then `Length` or the
            // stretch-tracking `Percent(1.0)`); only its DECLARED width says it
            // cannot stretch. Read before the `match` consumes `contribution`.
            let pin_managed_width = measured
                || matches!(
                    contribution,
                    Some(crate::TaffyStyleContribution::StructuralContainer { .. })
                );
            let is_intrinsic_fill = matches!(
                contribution,
                Some(crate::TaffyStyleContribution::IntrinsicFill)
            );
            let mut style = match contribution {
                // ── P4.15.9 — a child that is ITSELF a flex/grid/structural
                // container BUT is also a structural child of its parent:
                // the parent's absolute placement governs this node's OWN
                // rect; its container contribution still shapes the
                // subtree inside that box. We build the container style
                // (so descendants lay out correctly), then overlay the
                // absolute position + definite size below.
                Some(contrib) if structural_child.is_some() => {
                    let r = structural_child.expect("structural_child is Some");
                    let mut s = self.style_from_contribution(
                        *id,
                        root,
                        contrib,
                        viewport,
                        node_sizing,
                        parent_main_axis,
                        structural_children_align,
                    );
                    apply_structural_child_placement(&mut s, r);
                    s
                }
                None if rigid.is_some() && structural_child.is_some() => {
                    let mut s =
                        self.rigid_leaf_style(*id, root, rigid.expect("rigid is Some"), viewport);
                    apply_structural_child_placement(
                        &mut s,
                        structural_child.expect("structural_child is Some"),
                    );
                    s
                }
                None if structural_child.is_some() => {
                    // A plain content leaf placed absolutely by its
                    // structural parent. Start from the (now driver-
                    // independent) leaf style (size-unpin / default), then
                    // overlay the absolute placement + definite size from
                    // the parent rect. A leaf that declares
                    // its size (`measure_context` / `intrinsic_size` — a
                    // PopupWhen host in an owner popup) starts from
                    // `Style::default()` directly, the style `captured_style`
                    // gives a non-root childless leaf, so only an undeclared
                    // leaf enters the capture arm's leaf counter.
                    let declared = !has_children
                        && arena
                            .get(*id)
                            .and_then(|w| {
                                w.measure_context(&crate::MeasureCtx::new(
                                    font_of.get(id).map(Rc::as_ref).unwrap_or_else(|| {
                                        scope_of.get(id).map(|s| &s.root).unwrap_or(theme)
                                    }),
                                    self.direction,
                                    self.scale_factor,
                                ))
                            })
                            .is_some();
                    let mut s = if declared {
                        taffy::Style::default()
                    } else {
                        self.captured_style(*id, root, has_children, viewport)
                    };
                    apply_structural_child_placement(
                        &mut s,
                        structural_child.expect("structural_child is Some"),
                    );
                    s
                }
                // ── P4.15.13 fix1 — a GRID CHILD that is ITSELF a flex/grid/
                // structural container (it carries its OWN contribution, e.g.
                // a `Container`'s `FillContainer`). The driver swap made the
                // connected tree authoritative; before this arm such a child
                // fell through to the generic `Some(contrib)` arm below and
                // was stamped WITHOUT its `grid_column` / `grid_row` — so
                // taffy auto-flowed it to the origin (cell (0,0)), collapsing
                // every explicitly-placed `(col>0,row>0)` child onto the
                // first cell (RED probe
                // `probe_p413_cov_layout_grid_diagonal_cells_paint_separate_quadrants`).
                // Mirror the `structural_child` precedent above: build the
                // container style (so the box's OWN descendants lay out),
                // then overlay the grid-cell placement + cell-fitting size,
                // exactly as the live driver builds every grid child node.
                Some(contrib) if grid_child.is_some() => {
                    let gc = grid_child.as_ref().expect("grid_child is Some");
                    // C7 — grid-child content floor under the covering scope's
                    // root (window root when unscoped).
                    let content = grid_child_content_floor(
                        arena,
                        *id,
                        &crate::MeasureCtx::new(
                            font_of.get(id).map(Rc::as_ref).unwrap_or_else(|| {
                                scope_of.get(id).map(|s| &s.root).unwrap_or(theme)
                            }),
                            self.direction,
                            self.scale_factor,
                        ),
                    );
                    let mut s = self.style_from_contribution(
                        *id,
                        root,
                        contrib,
                        viewport,
                        node_sizing,
                        parent_main_axis,
                        structural_children_align,
                    );
                    apply_grid_child_placement(&mut s, gc, content);
                    s
                }
                Some(contrib) => self.style_from_contribution(
                    *id,
                    root,
                    contrib,
                    viewport,
                    node_sizing,
                    parent_main_axis,
                    structural_children_align,
                ),
                None if rigid.is_some() && grid_child.is_some() => {
                    let gc = grid_child.as_ref().expect("grid_child is Some");
                    let mut s =
                        self.rigid_leaf_style(*id, root, rigid.expect("rigid is Some"), viewport);
                    apply_grid_child_placement(&mut s, gc, rigid);
                    s
                }
                None if rigid.is_some() => {
                    self.rigid_leaf_style(*id, root, rigid.expect("rigid is Some"), viewport)
                }
                None if grid_child.is_some() => {
                    // ── P4.15.8 — GRID CHILD LEAF ─────────────────────
                    // 1:1 with the bridge's `grid_leaf_style`
                    // (`layout_ctx.rs:1161-1211`): `size: Auto × Auto` +
                    // the declared `grid_column` / `grid_row` placement +
                    // a per-axis `min_size` content floor stamped ONLY on
                    // an intrinsic (`Auto`-max) axis. The leaf stays
                    // `Auto`-sized so a fixed `Px` / flexible `Fr` axis
                    // CLAMPS/STRETCHES the child to its cell (the
                    // per-axis gate is the load-bearing parity subtlety —
                    // GAP §3 / Wiring §3: a floor on an Fr/Px axis would
                    // overflow the leaf, e.g. fixture 2's 100 → 150).
                    //
                    // THE SWAP (mechanism retired, behavior preserved):
                    // the floor's SOURCE is the child's own width→`Size`
                    // measure context (`Widget::measure_context`, the
                    // P4.15.6 leaf contract) — measured live, not a frozen
                    // pre-measure from a separate per-container solve. The
                    // closure is NOT attached to the node (`measure` is
                    // forced `None` below): a grid item carrying a
                    // min-content closure would impose content on the Fr/Px
                    // axis too (taffy measures the item for track sizing on
                    // ALL axes), re-introducing the overflow the per-axis
                    // gate exists to prevent. The floor `min_size` IS the
                    // content contribution, gated per-axis exactly as the
                    // bridge gates it.
                    let gc = grid_child.as_ref().expect("grid_child is Some");
                    // The Auto-track content floor = the leaf's intrinsic
                    // content (the same extent the bridge's loose pre-measure
                    // `compute_child_layouts_from_arena` at the parent content
                    // box froze) — from the leaf's `measure_context`
                    // (Mechanism B) OR its `IntrinsicLeaf` size (Mechanism A,
                    // P4.15.14-a0); see [`grid_child_content_floor`].
                    // C7 — grid-child content floor under the covering scope's
                    // root (window root when unscoped).
                    let content = grid_child_content_floor(
                        arena,
                        *id,
                        &crate::MeasureCtx::new(
                            font_of.get(id).map(Rc::as_ref).unwrap_or_else(|| {
                                scope_of.get(id).map(|s| &s.root).unwrap_or(theme)
                            }),
                            self.direction,
                            self.scale_factor,
                        ),
                    );
                    grid_leaf_shadow_style(gc, content)
                }
                None => {
                    // **P4.15.14-a0 — Mechanism-B seam-zero skip.** A leaf
                    // that carries a first-class `measure_context`
                    // (the P4.15.6 contract, now extended to the
                    // content/theme/width-dependent intrinsic leaves) is
                    // about to have its `size` / `min_size` / `flex_*`
                    // OVERWRITTEN to the `Auto × Auto` content-leaf shape by
                    // the measure block below — every field
                    // `captured_style` would set is discarded. So SKIP the
                    // capture-from-bridge read entirely and start from
                    // `Style::default()`: the post-measure-block style is
                    // BYTE-IDENTICAL to the prior `captured_style`-then-
                    // override result, but the leaf no longer reaches
                    // `captured_style` (the fallback-unreached counter reads
                    // ZERO for it — the P4.15.14-a deletion precondition).
                    // The full-bleed leg keeps the captured path (its
                    // `Percent(1.0)` size is authoritative and is NOT a
                    // measure leaf). `grid_child` / `structural_child` are
                    // `None` in this arm by construction. `has_children` is
                    // `false` here (a child-bearing node would carry a
                    // container contribution or hit the size-unpin via
                    // `captured_style` with `has_children`), so the
                    // measure-context filter on `!has_children` is satisfied.
                    let leaf_measure_present = !parent_full_bleed
                        && !has_children
                        && arena
                            .get(*id)
                            .and_then(|w| {
                                // C7 — covering scope root (window root unscoped).
                                w.measure_context(&crate::MeasureCtx::new(
                                    font_of.get(id).map(Rc::as_ref).unwrap_or_else(|| {
                                        scope_of.get(id).map(|s| &s.root).unwrap_or(theme)
                                    }),
                                    self.direction,
                                    self.scale_factor,
                                ))
                            })
                            .is_some();
                    if leaf_measure_present {
                        taffy::Style::default()
                    } else {
                        let mut s = self.captured_style(*id, root, has_children, viewport);
                        if parent_full_bleed {
                            s.size = taffy::Size {
                                width: taffy::Dimension::percent(1.0),
                                height: taffy::Dimension::percent(1.0),
                            };
                        }
                        s
                    }
                }
            };

            // ── P4.15.6 — TEXT / CHIPGROUP MEASURE CONTEXT ─────────────
            // Ask the widget for its width→`Size` measure context
            // (`Widget::measure_context`): `Some` for a `Text` leaf
            // (re-shape at the proposed width) or a `ChipGroup` (re-wrap
            // at the proposed width), `None` for every container and
            // fixed-size leaf. When present, this content-sized leaf is an
            // `Auto × Auto` node carrying the closure — the ARCH §6.2
            // mechanism — NOT a frozen `Length` pre-measure. We OVERRIDE
            // the captured leaf size (the bridge stamps a frozen
            // `Length(w)×Length(h)` it pre-measured at ONE width) with
            // `Auto × Auto` so the connected solve measures it at the
            // RESOLVED width (mirrors `measure.rs:103-110`). A widget can
            // only carry a context if it is a leaf (childless): a
            // `ChipGroup` paints its chips inline and exposes no arena
            // children, and a `Text` is a leaf — so this never collides
            // with the container size-unpin above.
            // Hook-removal: `measure_context` is now a first-class
            // declarative method (no longer forwarded through the
            // `impl Widget for Box<dyn Widget>` blanket impl). The connected
            // reconciler reads it directly here, on the CONCRETE inner
            // `&dyn Widget` handed back by `WidgetArena::get`. Surfacing the
            // read in a `layout::measure_context` span makes the
            // content-sized-leaf construction visible to the openapp-trace
            // event log (it was invisible while the read went through the
            // `Box<dyn Widget>` forward) — one span per node carrying the
            // widget's real arena id + type, mirroring the sibling
            // `layout::natural_measure` / `layout::reconcile` spans.
            // C7 — the LOAD-BEARING content-leaf measure site: stamp the closure
            // over the covering scope's cascade root (its scoped `font_size` etc.),
            // NOT the window root, when this node is covered by a `with_theme`
            // scope. `theme` (the window root) is the unscoped fallback.
            let node_measure_theme = font_of
                .get(id)
                .map(Rc::as_ref)
                .unwrap_or_else(|| scope_of.get(id).map(|s| &s.root).unwrap_or(theme));
            let measure = arena
                .get(*id)
                .and_then(|w| {
                    let mc_span = openapp_trace::span_enter!(
                        "layout::measure_context",
                        "id" => id.raw().get(),
                        "type_name" => w.type_name(),
                    );
                    let ctx = w.measure_context(&crate::MeasureCtx::new(
                        node_measure_theme,
                        self.direction,
                        self.scale_factor,
                    ));
                    openapp_trace::span_exit!(mc_span);
                    ctx
                })
                .filter(|_| !has_children || auto_structural)
                .filter(|_| rigid.is_none())
                // A full-bleed FILL child's `Percent(1.0)` size is
                // authoritative (it fills the row); do NOT let the
                // measure-context Auto override replace it with the child's
                // intrinsic (P4.15.7).
                .filter(|_| !parent_full_bleed)
                // A GRID child carries its closure too (w3-31). Without it a
                // cell on an `Fr` axis contributed NOTHING to the grid's
                // intrinsic track sizing (its only content was the `min_size`
                // floor, stamped on `Auto`-max axes alone), so a grid that
                // sized itself gave its Fr column zero width — every `Form`'s
                // field column vanished. With the closure taffy sizes the
                // tracks from the item's own min/max-content, exactly as CSS
                // does: an `Fr` track (`minmax(auto, 1fr)`) contributes its
                // content's max-content and keeps its min-content minimum; a
                // `Px` track (fixed min) still clamps the item to its cell,
                // since the automatic minimum applies only to an `auto`-min
                // track.
                // A STRUCTURAL child's size is the parent's imperative
                // absolute placement (`Length × Length` at a definite
                // inset — P4.15.9), NOT a content-sized `Auto` leaf. The
                // measure-context Auto override below would replace that
                // definite size and let the solve re-derive the child's
                // extent from its content, diverging from the committed
                // (target-width / region / animated-height) rect. So a
                // structural child carries NO node-context closure.
                .filter(|_| structural_child.is_none());
            // A leaf whose door this reconcile asked may have staged new inputs
            // (the window's scale, its direction) its rectangle does not show;
            // the commit pass fires its hook anyway.
            if !has_children && (measure.is_some() || rigid.is_some()) {
                self.door_measured_leaves.insert(*id);
            }
            // ── P4.15.14-a3 — the re-homed `LayoutAffecting` tracking guard
            // (site 2: the measure-closure INVOCATIONS) ───────────────────
            //
            // The closure attached to this node is invoked LATER than this
            // reconcile loop — inside `compute_layout_with_measure`
            // (`measure_node` calls `measure(width)` during the solve, for
            // the window root AND the scroll-content / natural-measure
            // sub-roots) — so its signal reads (`Text` re-shaping reads
            // `self.content.get()` at the proposed width) are NOT covered by
            // the reconcile-time guard above. Wrap the closure so EVERY
            // invocation, on every solve path present or future, pushes the
            // per-leaf `(id, LayoutAffecting)` guard around the read.
            // Maker-ruled expression (the card's stated alternative): the id
            // is captured INTO the closure rather than carried as a new
            // `WindowNodeCtx` field — zero struct/API change, `measure_node`
            // stays byte-untouched, and the only other `WindowNodeCtx`
            // construction site (the `seam_p415_window_node_context_attach`
            // witness) keeps compiling unchanged (lower blast, and no
            // hazard-(ii) collision surface).
            let measure = measure.map(|m| {
                let widget_id = *id;
                // Phase 7.1 T1 (p7-1-01) — capture an `Rc` clone of the memo so
                // EVERY invocation of this closure (on every solve path, present
                // or future) records the raw `(proposed → measured Size)` pair
                // for this widget. The single choke point that sees every
                // `(proposed_width → measured_Size)` pair on every solve.
                let memo = std::rc::Rc::clone(memo_sink);
                Box::new(move |proposed: MeasureInput| {
                    let _tracking_guard = openapp_signals::SignalRuntime::push_widget_tracking(
                        widget_id,
                        openapp_signals::FieldTag::LayoutAffecting,
                    );
                    let size = m(proposed);
                    // Record this (proposed → size) pair (width None → sentinel
                    // key) so the flush short-circuit can look it up at the
                    // committed width. Populated ONLY here at solve time; the
                    // memo is rotated in lockstep with `bounds` by the caller.
                    // An Auto container's own chrome is only a PART of its
                    // size. Its real-child floor and structural height can
                    // change while this answer stays equal. Recording it as
                    // the whole widget would let T1 suppress that layout work.
                    if !auto_structural {
                        memo.borrow_mut().record(widget_id, proposed, size);
                    }
                    size
                }) as Box<dyn Fn(MeasureInput) -> Measured>
            });
            if measure.is_some() && auto_structural {
                // Only the own-chrome proxy remains in flow; real children
                // are structurally placed. A row's auto main size sums its
                // max-content flex bases even under a finite width. Use the
                // cross-axis measurement path so this width-dependent proxy
                // receives the actual inline constraint, just like a measured
                // leaf, while an unconstrained parent still reads max-content.
                style.flex_direction = taffy::FlexDirection::Column;
            }
            if measure.is_some() && is_intrinsic_fill {
                // ── IntrinsicFill × measure_context COMPOSE — the
                // hug-preferred mechanism (editors: TextArea / RichTextArea /
                // CodeArea / RichDocArea). ────────────────────────────────
                //
                // An `IntrinsicFill` leaf is a zero-intrinsic fill box (`Auto
                // × Auto` + grow 1 / shrink 1 / basis 0 / Stretch): perfect in
                // fill/definite contexts, but a HUG-sized ancestor chain (a
                // bare non-root `column()` — with or without a reactive
                // wrapper) reads its content as 0 and the editor silently
                // renders 0-area (the hug-collapse footgun; probe: nested
                // bare column → 900×0, wrapper + column → 0×0).
                //
                // When such a leaf ALSO declares a `measure_context`, the
                // closure feeds taffy's INTRINSIC sizing only — taffy's
                // min/max-content item contribution comes from
                // `measure_child_size` (flexbox.rs `content_contribution`,
                // the generic arm), NOT from `flex_basis` — so a hug parent
                // now reads the widget's PREFERRED extent (the Qt-sizeHint /
                // NSTextView idiom: a few line boxes) while the fill facets
                // stamped by the `C::IntrinsicFill` arm stay UNTOUCHED:
                // `basis 0` keeps fill-context flex distribution
                // byte-identical to the measure-less node.
                //
                // The explicit ZERO `min_size` is LOAD-BEARING: without it,
                // taffy's `min-size: auto` resolves the measured content as
                // the automatic minimum, and the preferred height becomes a
                // shrink FLOOR — a short fill cell could no longer compress
                // the editor (the bounded-displacement regression the
                // fill-leaf displacer fix exists to prevent). `Length(0)`
                // keeps min-content at 0 on both axes: the editor still
                // shrinks to any assigned box, and the fixed/fill/fixed
                // displacement witnesses hold.
                //
                // The window-ROOT arm is deliberately untouched — the
                // `C::IntrinsicFill` root half already pins `Length(viewport)`
                // (the wave-5 root-collapse cure) and a definite root size
                // makes the solve commit the viewport rect regardless of the
                // attached closure.
                if *id != root {
                    style.min_size = taffy::Size {
                        width: taffy::LengthPercentageAuto::length(0.0),
                        height: taffy::LengthPercentageAuto::length(0.0),
                    };
                    // `basis: Auto` (CSS `flex: 1 1 auto` over real content):
                    // under DEFINITE available space taffy sums items' flex
                    // BASES for a container's auto size — a `Length(0)` basis
                    // kept the preferred invisible on that path (probe P2: the
                    // wrapper's cross-measured column solved 0-high while the
                    // Min/MaxContent path already saw 78). An auto basis
                    // resolves from the measure (the preferred), and the
                    // grow-from-basis / shrink-to-zero-min arithmetic keeps
                    // every fill-context outcome identical where the editor is
                    // the sole flexible or splits symmetrically (probes
                    // P5/P6/P7 byte-stable across the flip).
                    style.flex_basis = taffy::Dimension::auto();
                }
            } else if measure.is_some() && !auto_structural {
                // The §6.2 content-sized leaf shape (`measure.rs:103-110`):
                // `Auto × Auto` so the solve sizes it from the measure
                // callback at the proposed width. Restore taffy's DEFAULT
                // flex (`flex_grow 0`, `flex_shrink 1`): the leaf must be
                // SHRINKABLE so a Row/Column shrinks its main axis to the
                // resolved width and the closure reflows there. The
                // bridge's `flex_shrink: 0.0` (the Defect-A floor it
                // stamped because the bridge gave text NO measure context →
                // no content floor → a shrink would crush height) is
                // OBSOLETE here: the attached measure CONTEXT is the
                // content floor (taffy never shrinks a measured leaf below
                // its min-content), so the shrink resolves the width
                // WITHOUT crushing the reflow height. Without restoring
                // shrink the leaf would keep its max-content main extent
                // and overflow the container (never re-wrapping) — the
                // opposite of the migration's intent.
                // ── P4.15.18-c — measure-context leaf AS THE WINDOW ROOT
                // (size-unpin rule, ROOT half). ──────────────────────────
                //
                // A measure-context leaf (`Text`, `ChipGroup`, `Button`,
                // `TextField`, `Slider`, …) can be the WINDOW ROOT itself —
                // `WidgetApp::new(Box::new(button(..).build()))`, a
                // single-widget body. The `Auto × Auto` content-leaf shape
                // below is correct for a NON-root measure leaf (the connected
                // solve sizes it from the measure callback at the proposed
                // width, and a flex parent shrinks it). But the WINDOW ROOT
                // has NO parent to propose a width: the root is solved at the
                // viewport as its available space, and `Auto × Auto` lets the
                // root collapse to the leaf's INTRINSIC content extent at
                // `(0,0)` (e.g. a `Button` root → its `~87 × 28.8` intrinsic,
                // not the `200 × 60` viewport). Pre-14-a the old per-container
                // driver committed a leaf root at its `c.max` == the viewport
                // regardless of the shadow style; the 14-a bridge retirement
                // made the connected commit walk authoritative, but this path
                // never honored `id == root`, so a measure-leaf window root
                // started committing its intrinsic — and a centroid
                // `MouseMove`/`MouseDown` against the collapsed box misses,
                // breaking hover/click/focus for any single-leaf body
                // (`crates/openapp-widgets/tests/misc_20/button_state_machine.rs`).
                // This is the THIRD instance of the root-pin gap (after the
                // wave-4 focus-ring and the wave-5 `IntrinsicFill`-root
                // collapse). CURE: when the measure leaf IS the root, take the
                // ROOT half of the size-unpin rule — pin `size` to the
                // viewport (mirroring `captured_style:953`, the
                // `FlexContainer` arm, and especially the `IntrinsicFill`
                // root arm). The root's available space == the viewport, so a
                // viewport-pinned root reproduces the live `c.max` fill; the
                // leaf's own content still PAINTS inside (the measure closure
                // stays attached — harmless: a root leaf's callback returns
                // its intrinsic, but the definite root size makes the SOLVE
                // commit the viewport rect). NON-root measure leaves keep the
                // `Auto × Auto` shrinkable shape below, byte-identical to the
                // pre-fix path (`id != root` takes the unchanged branch).
                if self.viewport_root(*id, root) {
                    style.size = taffy::Size {
                        width: taffy::Dimension::length(viewport.width),
                        height: taffy::Dimension::length(viewport.height),
                    };
                } else {
                    style.size = taffy::Size {
                        width: taffy::Dimension::auto(),
                        height: taffy::Dimension::auto(),
                    };
                }
                style.min_size = taffy::Size {
                    width: taffy::LengthPercentageAuto::auto(),
                    height: taffy::LengthPercentageAuto::auto(),
                };
                // No-contribution measure leaf — the ARENA `None` row of the
                // ONE table (`family_sizing_defaults`, sizing-ssot-40):
                // `grow 0.0 / shrink 1.0`. The leaf must be MAIN-axis
                // shrinkable so a Row/Column resolves it to the proposed width
                // and the measure context reflows there (the
                // `redx_p413_row-shrink-rewrap-spill` greening). The
                // whole-pixel MAX-CONTENT reconciliation (`measure_node`, the
                // `known.width == None` arm) keeps the leaf's max-content
                // measurement SELF-CONSISTENT, so a Start-packed container
                // sizes the leaf to a box that holds it (no round-boundary
                // extra line / L-INV2 spill) without pinning its width (which
                // would foreclose legitimate narrow-wrap reflow —
                // `inv_p413_layout_no_overlap_siblings`). NOTE: this row is
                // one of the two NAMED None-leaf table entries (INDEX §D8) —
                // the DETACHED ephemeral path pins its measure leaf tight
                // (`shrink 0.0`), a pinned divergence, not a mirror bug.
                let leaf_fam =
                    family_sizing_defaults(None, self.viewport_root(*id, root), SizingPath::Arena);
                style.flex_grow = leaf_fam.grow;
                style.flex_shrink = leaf_fam.shrink;
            }
            // ── sizing-ssot-21 (S2) — the sole-child MAIN-axis fill BASE. ──
            // A bare (`align: None`) deliberate FILL distributes its
            // content-box MAIN extent (width — the FILL is a `Row` flex) to
            // its sole fill-base-eligible child via `flex_grow: 1`, stamped
            // as a BASE: positioned AFTER the measure-context block above
            // (which resets a measure leaf to the family `grow 0`) and
            // BEFORE the W1b overlay below, whose `resolve_child_sizing`
            // composes the declared `LayoutStyle` OVER this base (Some-gated
            // — `.hug()`/`.flex_grow(0)` win) and applies CSZ-1 (a declared
            // main-axis extent zeroes it). `flex_shrink` / cross `align_self`
            // are untouched — the cross half is the arm's `align_items:
            // Stretch` regime (Half 1).
            if parent_fill_stretches_child {
                style.flex_grow = 1.0;
            }
            // ── W1b — LAYOUT-STYLE OVERLAY STAMP (margin / min / max) ──
            // Runs AFTER the measure-context block above (which resets
            // `style.min_size` to `Auto × Auto`) and AFTER every
            // contribution / placement arm built `style`, but BEFORE the
            // node create/update below — so the overlay is the LAST writer
            // of these fields and is never clobbered. `margin` is a direct
            // set (finitized per side); each `min` axis COMPOSES with the
            // existing content-floor `min_size` via a per-axis max
            // (`compose_min_floor`) so the overlay NEVER weakens the
            // reconciler's content floor (the no-hook leaf / grid-leaf
            // floor); each `max` axis is a direct ceiling set, and because
            // it is written ONLY when the field is `Some`, an unset max
            // leaves taffy's `Auto` (no ceiling) — a genuine no-op. The
            // gate (`layout_overlay_applies`) keeps this off the
            // size/placement-authoritative structural / scroll / grid-child
            // / structural-child paths. `dim_to_taffy` / `insets_to_taffy_margin`
            // route every numeric through `finitize_length` so a
            // NaN/±Inf/negative overlay length cannot reach (and hang) the
            // taffy solve.
            let mut content_aspect = None;
            if layout_overlay_applies {
                // CARD A4 — the min/max overlay is a GEOMETRY read too, so it
                // resolves against the same `node_cascade` as the size read
                // above (a type-derived min-height is laid at the resolved
                // type). Margin / clamps that do not derive from type are
                // byte-identical (the default forwards to `layout_style`).
                let ls = arena
                    .get(*id)
                    .map(|w| w.layout_style_resolved(node_cascade))
                    .unwrap_or_default();
                if let Some(m) = ls.margin {
                    style.margin = insets_to_taffy_margin(m.resolve(&node_cascade.spacing));
                }
                // Declarative preferred size: per-axis `Some`-gated so an unset
                // axis leaves taffy's `Auto` (byte-identical to HEAD). As the
                // LAST writer of `style.size`, these override the FillContainer
                // grow-fill writes; taffy then clamps this PREFERRED size by the
                // min/max stamps below. Routed through `dim_to_taffy` so a
                // NaN/±Inf/negative declared length cannot hang the solve.
                if let Some(w) = ls.width {
                    style.size.width = dim_to_taffy(w);
                }
                if let Some(h) = ls.height {
                    style.size.height = dim_to_taffy(h);
                }
                // Declarative aspect ratio (width ÷ height): the engine derives
                // an open axis from a known one. Hardened by
                // `aspect_ratio_to_taffy` — a degenerate ratio is no ratio.
                let ratio = aspect_ratio_to_taffy(ls.aspect_ratio);
                content_aspect = ratio.zip(ls.aspect_ratio_insets);
                style.aspect_ratio = if content_aspect.is_some() {
                    None
                } else {
                    ratio
                };
                if let Some(min_w) = ls.min_width {
                    style.min_size.width =
                        compose_min_floor(style.min_size.width, clamp_to_taffy(min_w));
                }
                if let Some(min_h) = ls.min_height {
                    style.min_size.height =
                        compose_min_floor(style.min_size.height, clamp_to_taffy(min_h));
                }
                if let Some(max_w) = ls.max_width {
                    style.max_size.width = clamp_to_taffy(max_w);
                }
                if let Some(max_h) = ls.max_height {
                    style.max_size.height = clamp_to_taffy(max_h);
                }
                // ── FLEX-CHILD COMPOSITION (F2b + CSZ-1) — the ONE composition
                //    point (`resolve_child_sizing`, sizing-ssot-40), also routed
                //    by the StructuralContainer / ScrollViewport arms (G11
                //    unify) and the detached ephemeral solve. ──────────────────
                // Compose the declared `flex_grow`/`flex_shrink`/`align_self`
                // over the family base with the CSZ-1 main-axis suppression
                // (`Csz1Policy::Suppress`). The family grow/shrink base is
                // whatever the contribution arm stamped from the
                // `family_sizing_defaults` table (already on `style`), so it is
                // fed back in from `style`; the family `align_self` base is fed
                // back the SAME way (`taffy_to_self_align`, sizing-ssot-43) so
                // the resolver's inert-family-stretch rule can SEE — and drop —
                // an arm-stamped `Stretch` that a declared definite cross
                // extent makes inert, and the output is applied UNconditionally
                // for the same reason (a `None` result must be able to CLEAR
                // the stamp; every non-inert case echoes the fed-back base, so
                // it is byte-identical). Runs AFTER the size/min/max
                // stamps above (the CSZ-1 gate reads the declared extent, and a
                // definite `style.size` is a flex BASIS taffy would still grow
                // past without the zeroing).
                let resolved = resolve_child_sizing(
                    FamilySizingDefaults {
                        grow: style.flex_grow,
                        shrink: style.flex_shrink,
                        align_self: style.align_self.map(taffy_to_self_align),
                    },
                    &ls,
                    parent_main_axis,
                    Csz1Policy::Suppress,
                );
                style.flex_grow = resolved.grow;
                style.flex_shrink = resolved.shrink;
                style.align_self = resolved.align_self.map(self_align_to_taffy);
            }
            // Baseline rows need the item's own block extent rather than a
            // percentage fill that cyclically depends on the auto row. The
            // parent still owns the cell; the engine owns baseline placement.
            if grid_child.is_some()
                && parent_of
                    .get(id)
                    .and_then(|parent| arena.get(*parent))
                    .and_then(|parent| parent.taffy_style_contribution())
                    .is_some_and(|parent| {
                        matches!(
                            parent,
                            crate::TaffyStyleContribution::GridContainer {
                                align_items: Some(crate::SelfAlign::Baseline),
                                ..
                            }
                        )
                    })
            {
                let declared = arena
                    .get(*id)
                    .map(|widget| widget.layout_style_resolved(node_cascade))
                    .unwrap_or_default();
                style.align_self = declared.align_self.map(self_align_to_taffy);
                style.size.height = declared
                    .height
                    .map(dim_to_taffy)
                    .unwrap_or_else(taffy::Dimension::auto);
            }
            // ── Phase 7.1 T4-b (p7-1-32) — (4b-proxy) PIN A SPLIT BOUNDARY'S
            //    OWN NODE TO A FIXED `Length×Length` PROXY BOX ─────────────────
            //
            // A split `layout_boundary()` container's own taffy node STAYS an
            // outer child (option (i)), but its children are DETACHED (re-parented
            // under the internal inner root by the connected wiring below), so the
            // outer solve would otherwise see a childless Auto/flex node and
            // collapse it. Pin it to a FIXED `Length×Length` = its last-committed
            // solved size (the (4b) proxy — the scroll viewport's clip-box role,
            // exactly). This is WHERE-not-WHAT: the fixed size equals the size the
            // boundary would have solved to as an Auto node under unchanged
            // surroundings (§Design-point; proven by the warm/cold gate). Because
            // the proxy is UNCHANGED on an interior-only edit, the change-guarded
            // `set_style` below is a no-op ⇒ the outer proxy node is not
            // `mark_dirty`'d ⇒ the outer solve cache-hits (the b-witness zero).
            // Flex grow/shrink are zeroed so a flex parent honors the fixed box.
            //
            // ── F1 fix — RECORD this boundary's DEFINITENESS from the PRE-PIN
            //    resolved `style` (BEFORE the (4b) proxy override below rewrites
            //    `style.size` to `Length×Length`), read NEXT pass by the split
            //    pre-scan (council block F1). A boundary is DEFINITE iff its own
            //    resolved box is `Length` on BOTH axes AND `flex_grow == 0.0` —
            //    plain `Px` both axes; nothing content-derived, nothing
            //    `Percent`/`Auto`/grow. This is the "after contribution /
            //    layout_style / theme resolution" size the ruling names: the
            //    contribution arm set it (root viewport / non-root `Auto`), the
            //    measure-context block reset it, and the `layout_style` overlay
            //    stamped any declared `Px`/`Percent` width/height — all ABOVE, so
            //    `style.size` here is the final resolved own-box (the proxy pin
            //    has NOT yet run for `id`). For a definite boundary this equals
            //    the `Length×Length` the proxy pins to, so the pin can never
            //    freeze against truth; a non-definite boundary is EXCLUDED from
            //    the split and keeps T4-a cascade-stop only.
            //
            // ── F1-A fix (council block F1-A, BINDING) — the `min_size`/
            //    `max_size` CLAMPS must ALSO be non-outer-driven. The
            //    `layout_style` overlay above (:1813-1826) stamps `min_size`/
            //    `max_size` from the public [`LayoutStyle`], which accepts a
            //    `Percent` (routed through `dim_to_taffy` → `taffy::Percent`).
            //    A `Percent` clamp resolves against the PARENT box, so it can be
            //    INACTIVE at one viewport (box = `style.size`) and ACTIVE at
            //    another (box = fraction × parent) — the boundary's SOLVED box
            //    then changes with an OUTER resize while the (4b) proxy freezes
            //    it at the first-recorded value (warm ≠ cold — the exact
            //    outer-driven freeze RULING F1 orders excluded). So a boundary is
            //    DEFINITE only when, in addition to `Length×Length` size +
            //    `flex_grow 0`, BOTH `min_size` axes AND BOTH `max_size` axes are
            //    `Auto` or `Length` (never `Percent`). A STATIC `Length` clamp
            //    stays eligible: `solve()`'s :3122 record reads the CLAMPED box
            //    and the pin stamps exactly that clamped `Length` (min/max reset
            //    to `Auto`), so the pin equals the clamped truth — no freeze.
            //
            // ── F1-D fix (council block F1-D, orchestrator ruling BINDING) — the
            //    boundary's own `flex_shrink` must ALSO be 0. A `flex_shrink != 0`
            //    box is OUTER-DRIVEN in the SAME class F1-A excluded for a
            //    `Percent` clamp: an OVER-FULL flex parent COMPRESSES a shrink-
            //    capable item below its declared basis (taffy distributes the line
            //    deficit proportional to `flex_shrink · flex_basis`), so the
            //    boundary's SOLVED width changes with a SIBLING's presence — not
            //    with its own content. The (4b) pin (:2035-2038) zeroes
            //    `flex_shrink` on the SPLIT side ONLY and pins the DECLARED box, so
            //    a wrongly-split shrink-capable boundary FREEZES uncompressed while
            //    the unflagged cold path compresses (warm ≠ cold — the F1-D
            //    defect). REACHABILITY: no stock widget path — a `FlexContainer`/
            //    `GridContainer` boundary that declares a `Length` on the parent's
            //    MAIN axis gets CSZ-1 (:1868-1871) to zero its shrink, and a
            //    CROSS-axis-only declaration leaves the MAIN axis non-`Length` so
            //    the `size` predicate rejects it; `IntrinsicLeaf`/`FixedSpacer`
            //    carry shrink 0; the gated `ScrollViewport` arm zeroes it. Only a
            //    `StructuralContainer` contribution reaches here shrink-1 (SWEEP-01
            //    :3143-3168 stamps a `Length×Length` `size` but `..Default::
            //    default()` = `flex_shrink 1.0`, and the W1b/CSZ-1 overlay is
            //    SUPPRESSED for `StructuralContainer` at :1381-1387) — a
            //    custom-`Widget`-trait implementor (public API). So a boundary is
            //    DEFINITE only when, in addition to `Length×Length` size +
            //    `flex_grow 0` + non-`Percent` min/max clamps, its `flex_shrink`
            //    is 0. Witness:
            //    tests/inv_p71_boundary_shrink_outer_pressure_warm_cold_equal.rs.
            //
            // ── THE DEFINITE CLASS, DERIVED EXHAUSTIVELY FROM taffy-0.7.7 SOLVER
            //    SEMANTICS (council block F1-D mandate 2; F1-F precision). A
            //    `layout_boundary()` is DEFINITE — its FINAL solved box is a
            //    STYLE-CONSTANT function of its OWN style under EVERY parent context
            //    OpenApp can build (flex row/column under- & over-full, grid,
            //    block/root), so it is warm/cold-IDENTICAL and the (4b) proxy can
            //    never freeze it against a moving truth — IFF the predicate below
            //    holds. PRECISELY (F1-F): the solved box is not literally the
            //    declared `Length × Length` but `max(size, padding+border)` per
            //    axis — taffy floors the used main (and cross) size at the box's own
            //    `padding+border` sum even ABOVE the declared `size` (`flexbox.rs:
            //    792-794` min-content arm; the general size floor at `:209`
            //    `.maybe_max(padding_border_sum)`), e.g. a `size 100 × 100` boundary
            //    with `padding 60`/side solves to `120 × 120`. This is a
            //    DIVERGENCE-FREE deviation: `padding`/`border` are style constants
            //    on the boundary's OWN node, so the floor is the SAME value in the
            //    warm split proxy and the cold connected solve (it never depends on
            //    the parent/viewport), and the recorded proxy pins that same floored
            //    box — no warm≠cold. IFF the predicate below holds — the predicate is
            //    complete against the FULL
            //    `taffy::Style` on the boundary's OWN node. Enumerate every field
            //    that can deviate a `Length × Length` box; each is either EXCLUDED
            //    by a predicate term or PROVEN inert (taffy cannot deviate the box
            //    through it), with the (4b) pin KEEPING the declared clamps where
            //    noted (F1-C: the pin is the FRESH declared style — it no longer
            //    resets min/max to `Auto`):
            //   • size (w,h): EXCLUDED unless `Length` on BOTH axes — the whole
            //     point; an `Auto`/`Percent` axis is content-/parent-driven.
            //   • min_size / max_size: EXCLUDED if ANY axis is `Percent` (F1-A —
            //     outer-driven); a `Length` clamp is inert because `solve()`
            //     records the CLAMPED box and the (4b) F1-C pin KEEPS the `Length`
            //     clamp intact (the fresh-style pin below does NOT reset min/max to
            //     `Auto` — see "The fix stamps the FRESH resolved style: we DO NOT
            //     overwrite `style.size` and DO NOT reset `min_size`/`max_size`";
            //     it stamps the freshly-resolved style whose
            //     `Length` `min_size`/`max_size` make the outer solve re-clamp the
            //     box to exactly the same value every pass), so pin == clamped
            //     truth; an `Auto` clamp is a no-op. (A `Length` clamp NARROWER than
            //     `size` is thus still definite — the pin's kept clamp re-clamps to
            //     the narrower solved box.)
            //   • flex_grow: EXCLUDED unless 0 — a positive grow makes an
            //     UNDER-full flex line EXPAND the item past its basis.
            //   • flex_shrink: EXCLUDED unless 0 (F1-D) — a positive shrink makes
            //     an OVER-full flex line COMPRESS the item below its basis.
            //   • flex_basis: EXCLUDED unless `Auto` (F1-E). The TRUE taffy-0.7.7
            //     semantics (NOT the pre-F1-E "size wins" claim, which was
            //     factually INVERTED): the flex BASE size is
            //     `flex_basis.or(main_size)` (`compute/flexbox.rs:695`), so a
            //     RESOLVED non-`Auto` `basis` WINS over a definite main-axis `size`
            //     — and a grow-0/shrink-0 item's used main size IS its clamped flex
            //     base, so "cannot flex anyway" protects NOTHING: a `Length(300)`
            //     basis on an `800`-wide grow-0/shrink-0 box solves to 300, not 800.
            //     PLUS the automatic-minimum channel: with `min_size: Auto` taffy
            //     floors the used main size at the item's min-content contribution,
            //     capped by the specified `size` (`flexbox.rs:770-800`), so a
            //     min-content child WIDER than the basis raises the box ABOVE the
            //     basis (up to `size`). Either channel deviates a basis-carrying
            //     box off its declared `Length × Length` — the F1 freeze class.
            //     This term is **LOAD-BEARING** (council block F1-F — the
            //     round-4/round-5 "CURRENTLY A NO-OP / UNCONSTRUCTIBLE" claim was
            //     REFUTED by probe): a non-`Auto` `flex_basis` **IS** reachable on a
            //     boundary-eligible node via the `IntrinsicFill` + overlay channel.
            //     The `IntrinsicFill` non-root arm (:3616-3626) stamps `flex_basis:
            //     Length(0.0)` on an `Auto × Auto` + `flex_grow 1` + `flex_shrink 1`
            //     BASE stamp — the round-4 argument evaluated THAT stamp, which
            //     indeed fails the size + grow + shrink terms. But the predicate
            //     reads the FINAL OVERLAY-MUTATED style, not the base stamp: the W1b
            //     overlay (the `layout_overlay_applies` block, LAST writer of
            //     `style.size`) stamps `style.size = Length × Length` from a `Px ×
            //     Px` `layout_style`, and CSZ-1 (same block) zeroes `flex_grow` +
            //     `flex_shrink` when the declared extent is on the parent's MAIN axis
            //     (width in a `Row`). NOTHING resets `flex_basis` — it stays
            //     `Length(0)`. So an `IntrinsicFill` + `Px × Px` `layout_style` +
            //     `layout_boundary()` widget in a `Row` (all three PUBLIC `Widget`
            //     trait hooks) reaches this predicate with `size Length × Length` +
            //     `flex_grow 0` + `flex_shrink 0` + `flex_basis Length(0)` — the
            //     size + grow + shrink terms PASS, and only THIS `flex_basis == Auto`
            //     term rejects it. Delete the term and the boundary is wrongly
            //     admitted DEFINITE + SPLIT; the split detaches its children, and the
            //     childless outer proxy's used MAIN size clamps to its flex base
            //     `flex_basis.or(main_size) == Length(0)` (no child min-content
            //     floor survives the detach to raise it), so the boundary COLLAPSES
            //     to width 0 (`[0,0,0,120]`-class) while the connected cold oracle
            //     — children intact, min-content-floored — holds at the declared
            //     width. AP#18-proven RED witness:
            //     tests/inv_p71_boundary_intrinsic_fill_basis_warm_cold_equal.rs
            //     (neutralize this term → the flagged boundary collapses vs cold;
            //     the unflagged control stays green — attribution). The taffy flex-
            //     base semantics the collapse rests on are pinned DIRECTLY (no
            //     `Runtime`/arena) by
            //     tests/seam_p71_taffy_flex_basis_wins_over_size.rs.
            //   • aspect_ratio: taffy applies it only to size an axis whose
            //     `size`/min/max leaves it UNDER-determined (an `Auto` axis); with
            //     `Length` on BOTH axes both are determined, so `aspect_ratio` is
            //     never consulted. INERT.
            //   • align_self / justify_self (Stretch): stretch RESIZES a child only
            //     on an axis whose size is `Auto`; a `Length` axis is never
            //     stretched (taffy clamps the stretch target to the definite size).
            //     With `Length × Length` both axes are immune. INERT.
            //   • margin (incl. `auto`): margin OFFSETS the box within its
            //     container; `auto` margins CONSUME free space as POSITION, never
            //     resizing the border box. A `Percent` margin resolves against the
            //     parent but still only positions. INERT for the box's own SIZE
            //     (the (4b) proxy is WHERE-not-WHAT: it pins size, and margin's
            //     position effect is reproduced identically by the connected
            //     reference — the dual-walk holds). NOTE: the W1b overlay CAN stamp
            //     a `margin` on a `FlexContainer`/`GridContainer` boundary, so this
            //     inertness is load-bearing; a `StructuralContainer` boundary keeps
            //     the default zero margin.
            //   • position / inset: `Relative` (default) with `inset: auto` is a
            //     no-op; `position: Absolute` + `inset` MOVES the box against its
            //     containing block, never SIZES it (a definite `size` still wins).
            //     No OpenApp path stamps `Absolute` on a boundary's OWN node (only
            //     on absolutely-placed STRUCTURAL CHILDREN, which are not the
            //     boundary). INERT for size.
            //   • padding / border: `box_sizing` is taffy's default `BorderBox`
            //     (never overridden — no OpenApp code sets `box_sizing`), so
            //     padding/border are drawn INSIDE the definite border box and do
            //     NOT change the outer box the pin records. INERT.
            //   • box_sizing: never set by any OpenApp path (stays `BorderBox`);
            //     were it `ContentBox`, padding/border WOULD enlarge the box — but
            //     it is not exposed, and if a future path exposes it this predicate
            //     must gate it (documented here as the tripwire). INERT today.
            //   • display / overflow / scrollbar_width / gap / padding-as-gap /
            //     align_items / justify_items / align_content / justify_content /
            //     text_align / flex_direction / flex_wrap / grid_* : these shape the
            //     boundary's INTERIOR (how its CHILDREN are placed), which the split
            //     solves in the detached inner root; NONE feeds back to the
            //     boundary's OWN outer box. `scrollbar_width` reserves space inside
            //     an `overflow: Scroll` box, but no OpenApp boundary sets
            //     `overflow` away from the default `Visible`. INERT for the own box.
            //   Nothing outside the excluded terms (size, grow, shrink, non-`Auto`
            //   flex_basis, Percent min/max) can deviate a `Length × Length`
            //   boundary box under any constructible parent → the predicate is
            //   COMPLETE. Any FUTURE OpenApp path that stamps `box_sizing:
            //   ContentBox`, a positive `flex_grow`/`flex_shrink`, a non-`Auto`
            //   `flex_basis` (F1-E), a `Percent` size, or `overflow: Scroll` with
            //   `scrollbar_width` on a boundary's OWN node MUST extend this
            //   predicate (the tripwires above name each).
            //
            // ── DEFINITENESS-TRANSITION MATRIX (flagged, split-engaged boundary) —
            //    FULLY ADJUDICATED. Each cell names its witness file: ─────────────
            //   (1) definite → SAME definite (pin static, cache-hit):
            //         tests/perf_p71_t4b_boundary_root_zero_outer_taffy_resolve.rs
            //   (2) definite → DIFFERENT definite (fresh-style pin re-places — F1-C):
            //         tests/inv_p71_boundary_definite_reflip_warm_cold_equal.rs
            //   (3) definite → NON-definite (eager-unsplit flip-exit — F1-B):
            //         tests/inv_p71_boundary_split_exit_flip_warm_cold_equal.rs
            //   (4) NON-definite → definite (split re-entry, bootstrap lag):
            //         tests/inv_p71_boundary_definite_reflip_warm_cold_equal.rs
            //         (`nondefinite_to_definite_split_reentry_warm_cold_equal`)
            //   (5) NON-definite → NON-definite (never split; T4-a cascade-stop):
            //         tests/behav_p71_layout_boundary_cascade_stops_at_root.rs
            //         + tests/behav_p71_layout_boundary_interior_still_reflows.rs
            //   (also excluded, all matrix-cell (5) — a definite `size` that is
            //    NEVERTHELESS outer-driven, so NON-definite, never split:
            //    · a `Percent` min/max clamp (F1-A):
            //      tests/inv_p71_boundary_percent_clamp_outer_resize_warm_cold_equal.rs
            //    · `flex_shrink != 0` in an over-full flex parent (F1-D):
            //      tests/inv_p71_boundary_shrink_outer_pressure_warm_cold_equal.rs)
            let mut definite_this_pass = false;
            if all_boundary_ids.contains(id) {
                let definite = matches!(style.size.width.expand(), taffy::ExpandedDimension::Length(_))
                    && matches!(style.size.height.expand(), taffy::ExpandedDimension::Length(_))
                    && style.flex_grow == 0.0
                    && style.flex_shrink == 0.0
                    // ── F1-E term / F1-F fix (council block F1-F, orchestrator
                    //    ruling BINDING). A non-`Auto` `flex_basis` is the flex BASE
                    //    size — it WINS over the definite `size` (taffy
                    //    `flexbox.rs:695`, `flex_basis.or(main_size)`), so a
                    //    grow-0/shrink-0 boundary's used main size would be the
                    //    clamped basis, NOT its declared `size` (and a min-content
                    //    child could floor it higher still, `flexbox.rs:770-800`).
                    //    Such a boundary is outer-/content-driven off its declared
                    //    box → NON-definite. This term is **LOAD-BEARING** (NOT the
                    //    dead no-op the round-4/round-5 prose claimed — REFUTED by
                    //    probe, council block F1-F): an `IntrinsicFill` +
                    //    `Px × Px` `layout_style` + `layout_boundary()` widget in a
                    //    `Row` (all three PUBLIC `Widget` hooks) reaches HERE with
                    //    `flex_basis Length(0)` — the `IntrinsicFill` non-root arm
                    //    stamps that basis, the W1b overlay stamps `size Length ×
                    //    Length` + CSZ-1 zeroes grow/shrink, and NOTHING resets the
                    //    basis (see the derivation below). Without this conjunct the
                    //    boundary is admitted DEFINITE + SPLIT and the childless
                    //    proxy collapses to width 0. AP#18-proven RED witness:
                    //    tests/inv_p71_boundary_intrinsic_fill_basis_warm_cold_equal.rs;
                    //    the taffy flex-base semantics tripwire:
                    //    tests/seam_p71_taffy_flex_basis_wins_over_size.rs.
                    && style.flex_basis.is_auto()
                    && dim_non_outer_driven(style.min_size.width)
                    && dim_non_outer_driven(style.min_size.height)
                    && dim_non_outer_driven(style.max_size.width)
                    && dim_non_outer_driven(style.max_size.height);
                definite_this_pass = definite;
                boundary_definite_this_pass.push((*id, definite));
            }
            // ── F1-B fix (council block F1-B) + D123 fix — EAGER-UNSPLIT gate. A
            //    boundary the lagged pre-scan SPLIT (`split_boundary_size` holds
            //    its proxy) but whose CURRENT-pass split-eligibility is NO LONGER
            //    satisfied — either its style flipped `Px×Px → Auto` (definiteness
            //    LOSS, F1-B) OR a scroll root / structural container / nested
            //    flagged boundary was MOUNTED into its interior this pass
            //    (composition-simplicity LOSS, D123) — is un-split ON THIS PASS.
            //    Do NOT pin it (skip the (4b) proxy so the freshly-resolved FLOW
            //    style stands) and record it for the post-loop RE-ATTACH +
            //    inner-root FREE. This closes the one-pass-lag freeze IN-PLACE
            //    (see `eagerly_unsplit_this_pass` doc) — no deferred second pass
            //    the P4.15.15 skip gate would swallow.
            //
            //    D123 DYNAMIC-FENCE: the split-eligibility gate is
            //    `definite && composition_simple`, evaluated against BOTH fresh
            //    values (`definite_this_pass`, `composition_simple_now`). The
            //    composition-simple recompute above ran AFTER the scroll +
            //    structural pre-scans, so a ScrollArea mounted into the interior
            //    THIS pass is already registered in `self.scroll_content_roots` and
            //    the interior scan sees it → `composition_simple_now` excludes the
            //    boundary → it eager-unsplits here (the "mount-into-split-interior
            //    un-splits cleanly" transition). The dual-walk stays in lockstep:
            //    the scratch is a FRESH reconcile whose per-node loop ALSO computes
            //    the same fresh fence from the same refreshed sets, so it un-splits
            //    the SAME boundary identically.
            let split_eligible_now = definite_this_pass && composition_simple_now.contains(id);
            let eager_unsplit = split_boundary_size.contains_key(id) && !split_eligible_now;
            if eager_unsplit {
                eagerly_unsplit_this_pass.insert(*id);
            }
            let is_split_boundary = split_boundary_ids.contains(id) && !eager_unsplit;
            // ── F1-C fix (council block F1-C, orchestrator ruling BINDING) —
            //    THE PIN IS THE FRESH DECLARED STYLE, NEVER THE STALE RECORDED
            //    PROXY. ──────────────────────────────────────────────────────
            //
            // A split boundary that reaches this pin is GUARANTEED definite this
            // pass: `is_split_boundary` ⟺ `split_boundary_ids.contains(id) &&
            // !eager_unsplit`, and `eager_unsplit ⟺ (in the split set) &&
            // !(definite_this_pass && composition_simple_now)`, so
            // `is_split_boundary ⟹ definite_this_pass` (AND composition-simple
            // this pass — the D123 conjunct, which does not affect the OWN-box
            // stability the pin argument below rests on: the fence gates the
            // INTERIOR, never the boundary's own box).
            // For a DEFINITE boundary the freshly-resolved own box is already a
            // childless-STABLE `Length × Length` (`flex_grow == 0`,
            // `flex_shrink == 0` (F1-D), no `Percent` clamp): a childless node at
            // that size does NOT collapse, expand, or compress, so the fresh
            // declared style IS a valid proxy — WITHOUT any recorded-box override.
            // That was the whole F1 restriction argument ("for a definite boundary
            // the pin IS the style"); the recorded box is a CACHE of it, not an
            // authority.
            //
            // The pre-F1-C code overwrote `style.size` with the LAGGED recorded
            // proxy (`split_boundary_size`) unconditionally. On a TRACKED
            // `layout_style` flip between TWO DEFINITE sizes (`Px(200)×Px(100) →
            // Px(320)×Px(140)`), definiteness stays true so eager-unsplit (which
            // only fires on definiteness LOSS) does NOT engage — the stale proxy
            // then CLOBBERED the freshly-declared `320×140` back to `200×100`,
            // `solve()` recorded the pin's own echo (so the proxy never updated),
            // and the runtime's nothing-dirty skip gate swallowed every settle
            // frame ⇒ the boundary FROZE at `200×100` permanently (a subsequent
            // interior edit does NOT rescue it — the pre-scan re-splits with the
            // echo proxy every pass). Violates the container.rs "if this
            // container's own resolved size changes, everything reflows exactly
            // as today" contract.
            //
            // The fix stamps the FRESH resolved style: we DO NOT overwrite
            // `style.size` and DO NOT reset `min_size`/`max_size`. So:
            //   * STATIC definite (unchanged): `style` is byte-identical to last
            //     pass ⇒ the change-guarded `set_style` no-ops ⇒ the outer solve
            //     cache-hits (the b-witness zero + `perf_p71_t4b` short-circuit
            //     preserved).
            //   * DEFINITE→DIFFERENT-DEFINITE flip: `style.size` differs from last
            //     pass ⇒ `style_changed` fires ⇒ the outer solve RE-PLACES the
            //     boundary at the fresh box ⇒ `solve()` records the NEW box (no
            //     echo, no freeze) ⇒ the sibling reflows (the F1-C witness).
            //   * STATIC `Length` clamp (F1-A eligible): keeping the `Length`
            //     `max_size` intact means the outer solve clamps the fresh size
            //     exactly as before — the pin equals the CLAMPED truth (which the
            //     old code reproduced by pinning `size = clamped proxy`, `min/max
            //     = Auto`). Byte-stable across passes, so no perf regression.
            // A `Percent` clamp is `Percent`-rejected upstream (F1-A) ⇒ the
            // boundary is NON-definite ⇒ never split ⇒ never here.
            //
            // We STILL zero `flex_grow`/`flex_shrink` (DEFENSIVE, byte-stable): a
            // split boundary is GUARANTEED definite this pass
            // (`is_split_boundary ⟹ definite_this_pass`), and the F1-D predicate
            // requires BOTH `flex_grow == 0` AND `flex_shrink == 0`, so both are
            // ALREADY 0 here — the zeroing is a no-op that can never change
            // `style` (so the change-guarded `set_style` cache-hit is preserved).
            // It is kept as defense-in-depth: it makes the childless outer proxy's
            // stability under an over-full flex parent LOCAL to the pin (not
            // reliant on the upstream predicate), so a future predicate slip
            // cannot silently mint a shrinkable split proxy. (Pre-F1-D this
            // zeroing was load-bearing for a `StructuralContainer` boundary whose
            // shrink was 1.0; F1-D now excludes that boundary from the split
            // entirely, so the pin never sees a shrink-1 box — but the zeroing
            // stays as the belt to the predicate's braces.)
            //
            // DUAL-WALK LOCKSTEP (council note: the dual-walk was BLIND to F1-C
            // because both walks seeded the same lagged proxy): this pin block
            // runs IDENTICALLY under `boundary_pin_only_mode` (the (b) dual-walk
            // reference), so the pin-only CONNECTED reference now also pins the
            // FRESH box. On the flip pass the production split solve and the
            // connected reference therefore BOTH pin `320×140` and agree — the
            // reference validates the split against FRESH truth (the "assert
            // pin==fresh inside the existing dual-walk leg" strengthening falls
            // out for free; NO new machinery). Were the reference left seeded at
            // the lagged `200×100`, it would now FALSE-diverge on the sanctioned
            // transition.
            if is_split_boundary {
                style.flex_grow = 0.0;
                style.flex_shrink = 0.0;
            }
            // w3-12 — a structural container's CONTENT FLOOR is part of its
            // style between passes. The reconcile derives `min_size` from the
            // declarations alone; if that is still the base the floor composed
            // on, carry the floor forward, so a revisit reproduces the live style
            // instead of dropping the floor for the pass to stamp back — a
            // ping-pong that re-dirtied the container on every frame its spine
            // was visited. A changed declaration differs from the base and wins:
            // it BECOMES the base, which is how the pass learns of it — the
            // reconcile is the one place that knows a declaration, and the live
            // `min_size` is not (a parent's placement wipes it every solve).
            // EXACT comparison: an epsilon here swallows a small but real
            // declaration change. Measured: a Sidebar's animated `min_width`
            // settles in sub-pixel steps, and the last one was dropped — the
            // expand tween stopped at 198 instead of 199.
            if let Some(state) = self.content_floor_mins.get_mut(id) {
                if style.min_size == state.base {
                    style.min_size = state.stamped;
                } else {
                    state.base = style.min_size;
                }
            }
            // w3-32 — the HIDDEN fact's LAYOUT consumer: a hidden node is
            // `display: None`, so the solve descends into nothing under it.
            // Computed from the fact at every write, never saved — un-hiding is
            // just the next write (here, or `sync_hidden_display` at placement).
            style.display = lifecycle_display(arena, *id, style.display);
            // w3-33 — a `Measured` container's measure (and the content
            // aspect that reads it) rides its proxy; the container node itself
            // measures nothing (it has children, so taffy would not ask it).
            // The full-bleed child of a `FillContainer` is the exception the
            // measure filter above makes for every node: its parent's
            // `Percent(1.0)` box governs, so it carries no measure.
            debug_assert!(
                !measured || measure.is_some() || parent_full_bleed,
                "an `OwnSize::Measured` container must return a `measure_context` ({})",
                arena.get(*id).map_or("?", |w| w.type_name()),
            );
            let uses_measure_proxy = measured || (auto_structural && measure.is_some());
            let (measure, content_aspect, mut proxy_ctx) = if uses_measure_proxy {
                (
                    None,
                    None,
                    Some(WindowNodeCtx {
                        measure,
                        content_aspect,
                    }),
                )
            } else {
                (measure, content_aspect, None)
            };
            let ctx = WindowNodeCtx {
                measure,
                content_aspect,
            };

            // ── w5-105b — a right-to-left column's cross axis. ─────────────
            // taffy has no direction: a Column's horizontal cross axis is
            // physical (START = left). Under Rtl a child's effective cross
            // alignment (its `align_self`, else the column's `align_items`) is
            // mirrored here, before a transparent wrapper takes the child's
            // fields. A node its grid / structural parent places keeps its box.
            if self.direction.is_rtl()
                && parent_main_axis == Some(crate::FlexDirection::Column)
                && structural_child.is_none()
                && grid_child.is_none()
            {
                let column_align = line_parent_id
                    .and_then(|p| arena.get(p))
                    .and_then(|w| w.taffy_style_contribution())
                    .and_then(|c| match c {
                        crate::TaffyStyleContribution::FlexContainer { align, .. } => {
                            Some(to_taffy_align(align))
                        }
                        _ => None,
                    });
                if let Some(column_align) = column_align {
                    let definite_width = if pin_managed_width {
                        node_sizing.width.is_some_and(dimension_is_definite_extent)
                    } else {
                        let width = style.size.width;
                        !width.is_auto() && width != taffy::Dimension::percent(1.0)
                    };
                    mirror_column_cross_alignment(&mut style, column_align, definite_width);
                }
            }

            // ── w5-150 — a transparent wrapper IS its child's box. ──────────
            // The wrapped child was styled as if it sat on its wrapper's parent
            // line (`line_parent`): its flex-item fields move to the topmost
            // wrapper, and the child — like every wrapper between — takes the
            // wrapper's whole box. A node its grid / structural parent places,
            // and the window root (the viewport pin), keep their own box.
            if structural_child.is_none() && grid_child.is_none() && *id != root {
                let is_wrapper = arena.get(*id).is_some_and(is_transparent_wrapper);
                match under_wrapper(arena, parent_of, *id) {
                    // Under a wrapper that is the solve's ROOT: bare, the child
                    // would be the root and fill it — it fills the root, and
                    // keeps its own size and clamps (a detached popup root is
                    // measured from its content, `measure_root_intrinsic`).
                    UnderWrapper::Wrapped { top } if top == root => {
                        style.flex_grow = 1.0;
                        style.flex_shrink = 1.0;
                        style.align_self = Some(taffy::AlignSelf::STRETCH);
                    }
                    UnderWrapper::Wrapped { top } => {
                        if !is_wrapper {
                            let item = FlexItem::of(&style);
                            if self.transparent_items.get(&top) != Some(&item) {
                                self.transparent_items.insert(top, item);
                                transparent_changed.push(top);
                            }
                        }
                        FlexItem::fill().stamp(&mut style);
                    }
                    UnderWrapper::Overlay => FlexItem::overlay(&mut style),
                    UnderWrapper::No if is_wrapper => {
                        if transparent_child(arena, *id).is_none() {
                            self.transparent_items.remove(id);
                        } else if let Some(item) = self.transparent_items.get(id) {
                            let own = FlexItem::of(&style);
                            item.clone()
                                .keep_declared(&own, &node_sizing)
                                .stamp(&mut style);
                        }
                    }
                    UnderWrapper::No => {}
                }
            }

            // ── Typing-perf — GUARD the per-node taffy mutations ──────────
            // `set_style` AND `set_node_context` BOTH `mark_dirty` in taffy
            // 0.7.7, and `mark_dirty` propagates RECURSIVELY up to the root.
            // Re-stamping every node unconditionally each pass therefore
            // dirtied the WHOLE tree and forced a full re-measure / re-solve of
            // all ~N nodes on EVERY frame — even a pure-paint keystroke — which
            // is the dominant half of the per-keystroke layout cost. We now
            // re-stamp ONLY when the computed `taffy::Style` actually changed OR
            // the widget is arena-`layout_dirty` (its content / measure input
            // changed this frame). A content-sized leaf (`Text`) keeps an
            // unchanged `Style` (its size is `Auto`) while its CONTENT changes,
            // so the `layout_dirty` term is load-bearing — style-equality alone
            // would skip its required re-measure. Clean, unchanged nodes keep
            // their cached taffy layout (the persistent `nodes` NodeId + taffy's
            // own per-node cache), so the next solve cache-hits them.
            //
            // Subscription provenance is UNAFFECTED: the per-widget signal
            // reads above (`taffy_style_contribution` / `measure_context`) still
            // run every pass under `_tracking_guard`, re-registering the
            // (widget, signal, LayoutAffecting) edges (idempotent, dedup'd) —
            // only the taffy WRITES are gated here.
            let node_layout_dirty = {
                let mut d = false;
                arena.with_dirty_bits(*id, |bits| d = bits.layout_dirty());
                d
            };
            // ── Phase 7.1 T4-b (p7-1-32) — the interior-dirty REDIRECTION (the
            //    load-bearing greenability detail). A SPLIT boundary that p7-1-30
            //    left `mark_layout_only`'d (i.e. arena-`layout_dirty`) must NOT
            //    force `set_node_context`/`set_style` on its OUTER PROXY node just
            //    because it is `layout_dirty` — else taffy would `mark_dirty` the
            //    proxy and recurse that mark to the outer root (a definite-size
            //    node that is `mark_dirty`'d STILL propagates the dirty flag to
            //    its parent), re-invoking the outer spy and leaving the b-witness
            //    RED. A `layout_dirty` boundary means "re-solve my INTERIOR",
            //    which is the DETACHED inner root — the interior leaf's own
            //    `set_node_context` (its taffy node lives under the inner root)
            //    already `mark_dirty`s that inner root, contained. The outer proxy
            //    is legitimately re-marked ONLY when its OWN fixed size changes
            //    (the (4b) proxy differs from last pass ⇒ `style_changed` fires ⇒
            //    the safe-by-default resize path). So for a split boundary, drop
            //    the `layout_dirty` re-stamp term. (The boundary is a container,
            //    so `ctx.measure == None` anyway — the redirect only avoids the
            //    `mark_dirty`.)
            let node_layout_dirty = node_layout_dirty && !is_split_boundary;
            match self.nodes.get(id).copied() {
                Some(node) => {
                    // `set_style` re-stamps + marks the node dirty (taffy 0.7.7,
                    // recursive up). Skip it when the style is byte-identical so
                    // an unchanged node's cached layout survives.
                    let style_changed = self.tree.style(node).map(|s| *s != style).unwrap_or(true);
                    if style_changed {
                        if self.is_floor_input_change(*id, node, &style) {
                            self.content_floor_touched.insert(*id);
                        }
                        // The floor and hidden-reveal passes run before the next
                        // placement. Keep their existing intrinsic stash current
                        // when reconcile has supplied a new natural declaration;
                        // otherwise reveal can restore the previous (even zero)
                        // extent over this freshly resolved size. Legacy structural
                        // and grid placements are parent-owned, not natural input. Preserve the
                        // last placed size used by given_width's other reader.
                        if structural_child.is_none() && grid_child.is_none() {
                            if let Some(extent) = self.pre_placement_extents.get_mut(id) {
                                extent.0 = style.size;
                                extent.1 = style.min_size;
                                extent.2 = style.max_size;
                            }
                        }
                        let _ = self.tree.set_style(node, style);
                    }
                    // Re-stamp the measure context (closing over the widget's
                    // CURRENT content/style) ONLY when this node will actually
                    // re-measure — i.e. its style changed or it is layout_dirty.
                    // `set_node_context` itself marks the node dirty, so a clean
                    // node must NOT reach it (that is exactly the bug). A
                    // content-sized leaf whose content changed is `layout_dirty`,
                    // so its new closure IS re-stamped and Taffy re-measures it.
                    //
                    // Phase 7.1 T1 R1b (p7-1-01) — `|| restamp.contains(id)`: a
                    // leaf downgraded to paint-only by an earlier equal-size
                    // flush is arena-`layout_dirty` CLEAR and its `Auto×Auto`
                    // style is unchanged, so neither term above fires — yet its
                    // taffy closure still closes over the OLD content
                    // (`text.rs` captures content at closure-creation). The
                    // downgrade enqueued it in `downgrade_restamp`; consuming
                    // that queue here re-stamps its FRESH closure (over the NEW
                    // content, rebuilt from the leaf's CURRENT `measure_context`
                    // this pass) and `set_node_context` `mark_dirty`s the node +
                    // spine, so the solve re-measures from fresh content at every
                    // probed width (coherence by construction across widths).
                    if style_changed || node_layout_dirty || restamp.contains(id) {
                        // w3-12 — new CONTENT in a measured leaf changes what a
                        // content-floor measure reads; a container re-stamped only
                        // because it is on a dirty spine does not.
                        let measures = ctx.measure.is_some()
                            || proxy_ctx.as_ref().is_some_and(|c| c.measure.is_some());
                        if measures && (node_layout_dirty || restamp.contains(id)) {
                            self.content_floor_touched.insert(*id);
                        }
                        let _ = self.tree.set_node_context(node, Some(ctx));
                        if let Some(proxy_ctx) = proxy_ctx.take() {
                            self.stamp_measure_proxy(*id, proxy_ctx, !auto_structural);
                        }
                    }
                    // ARCH §3.10 row 150 — per-flip layout-dirty EVENT for a
                    // node whose OWN taffy style changed (e.g. a `Sidebar`
                    // resize re-widths its frame, or any reactive
                    // `layout_style` edit). The reactive CONTENT-dirty path is
                    // already traced at its `mark_layout` flip in
                    // `Runtime::apply_pending_signal_dirty`; this complements it
                    // for the self-size / style path, which re-solves via
                    // taffy's `set_style` WITHOUT flipping the arena dirty bit.
                    // Gated on `style_changed && !node_layout_dirty` so every
                    // layout-dirty flip emits EXACTLY once across the two sites
                    // (no double-count). Bounded: fires only for a node that
                    // actually re-styles, never on a steady/idle pass.
                    if style_changed && !node_layout_dirty {
                        openapp_trace::event!(
                            "widget::dirty_propagation",
                            "widget" => id.raw().get(),
                            "dirty_kind" => "layout",
                            "origin" => "style",
                        );
                    }
                }
                None => {
                    // `new_leaf_with_context` stores the context entry
                    // (`None` for the fixed-leaf corpus → the measure-less
                    // `Size::ZERO` default, bit-equivalent to `new_leaf`).
                    if let Ok(node) = self.tree.new_leaf_with_context(style, ctx) {
                        self.nodes.insert(*id, node);
                    }
                    if let Some(proxy_ctx) = proxy_ctx.take() {
                        self.stamp_measure_proxy(*id, proxy_ctx, !auto_structural);
                    }
                }
            }
            // Drop a proxy when neither measured ownership nor an explicit
            // Auto-container own-chrome measure still consumes it. Wiring
            // below then leaves it out of the real child list.
            if !uses_measure_proxy {
                if let Some(proxy) = self.measure_proxies.remove(id) {
                    let _ = self.tree.remove(proxy);
                }
            }
        }
        // ── w5-150 — the closing step. A topmost transparent wrapper is styled
        // before the child it wraps (from the last pass's record); when the
        // child's flex-item fields changed in this pass the wrapper takes them
        // now, so it is never a pass behind its child.
        for top in transparent_changed {
            if top == root || placed_by_parent(arena, parent_of, top) {
                continue;
            }
            let (Some(&node), Some(item)) =
                (self.nodes.get(&top), self.transparent_items.get(&top))
            else {
                continue;
            };
            let Ok(mut style) = self.tree.style(node).cloned() else {
                continue;
            };
            // The fields the wrapper declares were its own at its last stamp.
            let own = FlexItem::of(&style);
            let declared = self.resolved_sizing.get(&top).copied().unwrap_or_default();
            item.clone()
                .keep_declared(&own, &declared)
                .stamp(&mut style);
            if self.tree.style(node).map(|s| *s != style).unwrap_or(true) {
                if self.is_floor_input_change(top, node, &style) {
                    self.content_floor_touched.insert(top);
                }
                let _ = self.tree.set_style(node, style);
            }
        }
    }

    /// Mint (first time) or re-stamp the measure proxy of the
    /// `Measured` container `id` with the container's current measure. The
    /// proxy grows AND shrinks along the container's main axis (`flex: 1 1
    /// auto`), so it always spans the container's width: a measure whose
    /// height depends on the width is then asked at the width the container
    /// actually has — exactly what the leaf was asked — rather than at its own
    /// max-content width inside a wider (stretched) box. Its automatic minimum
    /// is its min-content, so the container keeps the leaf's shrink floor.
    fn stamp_measure_proxy(&mut self, id: WidgetId, ctx: WindowNodeCtx, fill_main_axis: bool) {
        // Measured containers use a row proxy that fills their measured width.
        // Auto own-chrome uses a column flow: its proxy must keep its natural
        // height, not grow into the separately owned/animated body allocation.
        // Cross-axis stretch still carries the assigned inline constraint.
        let grow = if fill_main_axis { 1.0 } else { 0.0 };
        match self.measure_proxies.get(&id).copied() {
            Some(proxy) => {
                if let Some(mut style) = self
                    .tree
                    .style(proxy)
                    .ok()
                    .filter(|style| style.flex_grow != grow)
                    .cloned()
                {
                    style.flex_grow = grow;
                    let _ = self.tree.set_style(proxy, style);
                }
                let _ = self.tree.set_node_context(proxy, Some(ctx));
            }
            None => {
                let style = taffy::Style {
                    flex_grow: grow,
                    flex_shrink: 1.0,
                    ..Default::default()
                };
                if let Ok(proxy) = self.tree.new_leaf_with_context(style, ctx) {
                    self.measure_proxies.insert(id, proxy);
                }
            }
        }
    }

    /// **CARD Z6** — reconcile stage: wire the CONNECTED topology
    /// (declaration order), dirty-scoped to the visit set. Verbatim extraction of
    /// the inlined block.
    fn reconcile_wire_connected_topology(
        &mut self,
        arena: &WidgetArena,
        topo: &[(WidgetId, Vec<WidgetId>)],
        visit: &HashSet<WidgetId>,
        scroll_content_node_ids: &HashSet<WidgetId>,
        layout_boundary_child_node_ids: &HashSet<WidgetId>,
    ) {
        // ── Wire the CONNECTED topology (declaration order) ────────
        // P4.15.10 — a scroll-content child (its node is in
        // `scroll_content_node_ids`) is DETACHED from its viewport parent:
        // the content subtree is its OWN MaxContent root (ADR §(b)), not a
        // flex child of the clip-box viewport node. Skipping the edge here
        // leaves the content node parentless (a separate root) for the
        // per-content-root solve below; the content node's OWN children
        // (the inner Column's Text leaves) are still wired by their own
        // `(id, kids)` iteration, so the content subtree stays connected
        // beneath its root.
        //
        // Phase 7.1 T2-a (p7-1-10) — DIRTY-SCOPED: re-wire ONLY visited
        // containers. A container whose child LIST changed (insert / remove /
        // reorder) is `layout_dirty` (the reactive rebuild self-marks its
        // container — `Dynamic`/`CrossFade`/`ForEach::rebuild`; an insert marks
        // the parent), so it is ALWAYS in the visit set and its stale edge is
        // re-wired. An unvisited container's child list did NOT change, so its
        // prior-pass taffy children stay correct (skipping `set_children` also
        // avoids the `mark_dirty` recursion that would re-dirty the whole
        // spine). The `children_changed` guard below is still the inner gate,
        // so a visited-but-unchanged container remains a cache-hit.
        for (id, kids) in topo {
            if !visit.contains(id) {
                continue;
            }
            let Some(&parent) = self.nodes.get(id) else {
                continue;
            };
            let kid_nodes: Vec<taffy::NodeId> = kids
                .iter()
                .filter(|k| !scroll_content_node_ids.contains(*k))
                // Phase 7.1 T4-b (p7-1-32) — (4b) detach: a split boundary's
                // CHILD nodes are removed from the boundary's OWN taffy children
                // (they are re-parented under the internal inner root below),
                // leaving the boundary node an emptied, fixed-proxy outer child.
                // Mirrors the `scroll_content_node_ids` viewport→content detach.
                .filter(|k| !layout_boundary_child_node_ids.contains(*k))
                .filter_map(|k| self.nodes.get(k).copied())
                .collect();
            // An Auto owner's proxy is its in-flow chrome. Its real children
            // already belong to structural placement, even before the first
            // placement has produced their final rectangles. Otherwise the
            // first row solve ADDS their widths to the proxy, then the owner's
            // self-pin preserves that inflated width. Leave intrinsic extents
            // and contexts intact for the independent real-child floor and
            // natural-body measure; only remove the initial flow contribution.
            // Measured owners are re-solved from their measure after the
            // restamp, so a child's in-flow contribution never reaches a
            // committed frame.
            let owns_chrome_flow = self.measure_proxies.contains_key(id) && {
                let _tracking_guard = openapp_signals::SignalRuntime::push_widget_tracking(
                    *id,
                    openapp_signals::FieldTag::LayoutAffecting,
                );
                matches!(
                    arena.get(*id).and_then(|w| w.taffy_style_contribution()),
                    Some(crate::TaffyStyleContribution::StructuralContainer {
                        own_size: crate::OwnSize::Auto,
                        ..
                    })
                )
            };
            if owns_chrome_flow {
                for child_id in kids {
                    // The same actual connected-child partition as above:
                    // independently owned roots are not placed in this tree.
                    if scroll_content_node_ids.contains(child_id)
                        || layout_boundary_child_node_ids.contains(child_id)
                    {
                        continue;
                    }
                    let Some(&child) = self.nodes.get(child_id) else {
                        continue;
                    };
                    let Ok(mut style) = self.tree.style(child).cloned() else {
                        continue;
                    };
                    if style.position == taffy::Position::Absolute {
                        continue;
                    }
                    // ContentFloor runs before final placement. Preserve
                    // the actual reconciled intrinsic declaration now,
                    // at the first out-of-flow ownership transition;
                    // an IntrinsicLeaf need not have a measure callback
                    // or repeat its width through Sizable.
                    self.pre_placement_extents.entry(*child_id).or_insert((
                        style.size,
                        style.min_size,
                        style.max_size,
                        style.size,
                    ));
                    style.position = taffy::Position::Absolute;
                    let _ = self.tree.set_style(child, style);
                }
            }
            // The container's own-content proxy comes first; real children
            // retain declaration order and go out of flow at placement.
            // Auto containers retain their independent real-child floor.
            let kid_nodes: Vec<taffy::NodeId> = self
                .measure_proxies
                .get(id)
                .copied()
                .into_iter()
                .chain(kid_nodes)
                .collect();
            // Typing-perf — only re-wire when the child node list actually
            // changed. `set_children` `mark_dirty`s the parent (recursive up to
            // root), so an unconditional call every pass re-dirtied every
            // container even on a no-topology-change frame. The common steady
            // state (typing, blink, idle) has identical children → cache-hit.
            let children_changed = self
                .tree
                .children(parent)
                .map(|cur| cur != kid_nodes)
                .unwrap_or(true);
            if children_changed {
                let _ = self.tree.set_children(parent, &kid_nodes);
                self.content_floor_rewired.insert(*id);
            }
        }
    }

    /// **CARD Z6** — reconcile stage: maintain the internal inner root
    /// per split boundary + re-parent its children under it. Verbatim extraction
    /// of the inlined block (the `boundary_pin_only_mode` guard moves with it).
    #[allow(clippy::too_many_arguments)]
    fn reconcile_maintain_inner_roots(
        &mut self,
        arena: &WidgetArena,
        live: &HashSet<WidgetId>,
        split_boundaries: &[(WidgetId, Size)],
        split_boundary_ids: &HashSet<WidgetId>,
        eagerly_unsplit_this_pass: &HashSet<WidgetId>,
        scroll_content_node_ids: &HashSet<WidgetId>,
    ) {
        // ── Phase 7.1 T4-b (p7-1-32) — MAINTAIN the internal inner root per
        //    split boundary + re-parent its children under it (ENTRIES.md T4
        //    mechanism (b); ruling R4 option (i), INTERNAL-only). Mirrors the
        //    scroll-content precedent's separate-root STRUCTURE, but the root is
        //    a BARE internal `taffy::NodeId` (no `WidgetId`) ────────────────────
        //
        // The boundary's children were detached from the boundary's OWN taffy
        // children above; here we ensure ONE bare internal taffy node per split
        // boundary (`self.tree.new_leaf` — the SAME `TaffyTree` handle
        // `set_children`/`new_leaf_with_context` use; NOT an arena widget, NOT a
        // `WidgetId`), recorded in `layout_boundary_roots`, and re-parent the
        // boundary's child taffy nodes under it. The inner root is the separate
        // solve root (4c, in `solve`) and the re-home anchor (4d, in
        // `absolute_rects*`).
        //
        // IDEMPOTENT maintenance (mirrors scroll's re-derive discipline): an
        // inner root is REUSED across passes (not re-minted), so `set_children`
        // is a taffy cache-hit on a steady frame (no `mark_dirty` churn). First
        // FREE stale entries — a boundary that is no longer split (unsplit /
        // dead) has its inner root `self.tree.remove`'d so no orphan taffy node
        // leaks; then for each split boundary REUSE its existing inner root or
        // mint one, and re-set its children (change-guarded).
        //
        // PIN-ONLY (the (b) dual-walk reference): skip the mint/re-parent
        // entirely (the boundary stays connected at the proxy size), so
        // `layout_boundary_roots` stays empty ⇒ no inner solve, no re-home.
        if !self.boundary_pin_only_mode {
            // F1-B fix: an EAGERLY-UNSPLIT boundary (still in the lagged
            // `split_boundary_ids`/`split_boundaries` but un-split THIS pass) must
            // NOT keep or mint an inner root — its children were re-attached to
            // its own outer node above. Free its inner root here and skip it in
            // the re-parent loop below.
            self.layout_boundary_roots.retain(|(bid, inner)| {
                if split_boundary_ids.contains(bid)
                    && live.contains(bid)
                    && !eagerly_unsplit_this_pass.contains(bid)
                {
                    true
                } else {
                    let _ = self.tree.remove(*inner);
                    false
                }
            });
            for (boundary_id, _proxy) in split_boundaries {
                if eagerly_unsplit_this_pass.contains(boundary_id) {
                    continue;
                }
                // The boundary's live child taffy nodes (declaration order), the
                // subtree the inner root owns. Skip a scroll-content child (already
                // its own root) if a boundary ever wraps one — the two detach
                // mechanisms compose (a scroll content child stays a scroll root).
                let child_nodes: Vec<taffy::NodeId> = children_of(arena, *boundary_id)
                    .iter()
                    .filter(|k| !scroll_content_node_ids.contains(*k))
                    .filter_map(|k| self.nodes.get(k).copied())
                    .collect();
                if child_nodes.is_empty() {
                    // No live children to detach ⇒ nothing to split (the boundary
                    // solves trivially in the window-root pass). Drop any stale
                    // inner root and do not mint an empty one.
                    self.layout_boundary_roots.retain(|(bid, inner)| {
                        if bid == boundary_id {
                            let _ = self.tree.remove(*inner);
                            false
                        } else {
                            true
                        }
                    });
                    continue;
                }
                // REUSE the existing inner root iff one is recorded for this
                // boundary; else MINT one (`new_leaf` failure ⇒ the (c) fallback:
                // the boundary is left unsplit this pass, its children re-wired
                // under it next pass via the connected wiring).
                let existing = self
                    .layout_boundary_roots
                    .iter()
                    .find(|(bid, _)| bid == boundary_id)
                    .map(|(_, inner)| *inner);
                let inner_root = match existing {
                    Some(inner) => inner,
                    None => match self.tree.new_leaf(taffy::Style::default()) {
                        Ok(n) => {
                            self.layout_boundary_roots.push((*boundary_id, n));
                            n
                        }
                        Err(_) => continue,
                    },
                };
                // Re-parent the boundary's children under the inner root, only when
                // the child node list actually changed (typing-perf: `set_children`
                // `mark_dirty`s the inner root — which is parentless in the outer
                // tree, so the mark stops there, but an unconditional call every
                // pass is still needless churn).
                let children_changed = self
                    .tree
                    .children(inner_root)
                    .map(|cur| cur != child_nodes)
                    .unwrap_or(true);
                if children_changed {
                    let _ = self.tree.set_children(inner_root, &child_nodes);
                }
            }
        } // end `if !self.boundary_pin_only_mode`
    }

    /// **CARD Z6** — reconcile stage: `with_theme` C7 theme-scope
    /// coverage map + per-scope layout-rev change detection (same-pass visit
    /// extension). Verbatim extraction of the inlined block; returns `scope_of`.
    fn reconcile_theme_scope(
        &mut self,
        arena: &WidgetArena,
        root: WidgetId,
        topo: &[(WidgetId, Vec<WidgetId>)],
        kids_of: &HashMap<WidgetId, &Vec<WidgetId>>,
        live: &HashSet<WidgetId>,
        visit: &mut HashSet<WidgetId>,
    ) -> HashMap<WidgetId, Rc<ScopedTheme>> {
        // ── `with_theme` C7 — theme-scope coverage + layout-rev change
        //    detection (SPEC §Q5 layout side / §Mechanism item 6 / [N2] /
        //    [AMEND-1]). ──────────────────────────────────────────────────
        //
        // Build the per-node covering-scope map parent-first over `topo` (one
        // signal-free `theme_scope()` peek per node): a node's coverage is its
        // OWN scope if it is a `ThemeScope`, else its parent's coverage
        // (nearest-scope-wins). Every `measure_context` stamp site below reads
        // `scope_of` so a covered leaf measures against the scope's `root`
        // `ComputedStyle` (the scoped `font_size_body` etc.), not the window
        // root — the load-bearing channel-1 layout integration (w4). An unscoped
        // window inserts nothing (the maps stay empty, no allocation).
        let mut scope_of: HashMap<WidgetId, Rc<ScopedTheme>> = HashMap::new();
        if let Some(sc) = arena.get(root).and_then(|w| w.theme_scope()) {
            scope_of.insert(root, sc);
        }
        for (id, kids) in topo {
            // `id`'s coverage (set when its parent was processed, or the root
            // seed above) also covers its children — UNLESS a child is itself a
            // scope, which overrides (innermost-wins, SPEC §Q8).
            let cover = scope_of.get(id).cloned();
            for kid in kids {
                let kid_cover = arena
                    .get(*kid)
                    .and_then(|w| w.theme_scope())
                    .or_else(|| cover.clone());
                if let Some(sc) = kid_cover {
                    scope_of.insert(*kid, sc);
                }
            }
        }
        // Mirror the coverage onto the field so `solve`'s scroll-content
        // re-measure ([N3]-adjacent) can consult it — a plain clone of the
        // small map (empty for an unscoped window).
        self.scope_roots.clear();
        for (id, sc) in &scope_of {
            self.scope_roots.insert(*id, Rc::clone(sc));
        }
        // Prune the per-scope last-seen map to live scope nodes (a removed scope
        // drops its entry — the removal-staleness discipline).
        if !self.scope_last_seen.is_empty() {
            self.scope_last_seen.retain(|id, _| live.contains(id));
        }
        // Per-scope layout-rev change detection + SAME-PASS visit extension.
        // For each ACTUAL scope node (`theme_scope()` is `Some`): read
        // `scope_layout_rev` TRACKED via `theme_scope_layout_rev()` under a
        // `LayoutAffecting` guard — this registers `(scope_id, scope_layout_rev,
        // LayoutAffecting)` so a FUTURE bump marks the scope node `layout_dirty`
        // (the delivery that keeps `Runtime::layout`'s nothing-dirty skip gate
        // from freezing a scoped re-measure). On a value CHANGE vs the last
        // pass, EXTEND the visit set with the scope's descendants and flip their
        // arena `layout_dirty` bits so the `:2627` re-stamp guard rebuilds their
        // fresh (scoped) measure closures THIS pass ([AMEND-1] — the pre-drained
        // `restamp` set is read-only in-pass, so the `node_layout_dirty` arm is
        // the chosen same-pass route). First sighting (mount) records the
        // baseline WITHOUT extending — the fresh subtree is already insert-dirty,
        // so it measures scoped without help.
        //
        // SAFETY (mid-iteration visit extension): sound ONLY because every loop
        // that consumes `visit` below iterates parent-first `topo` with a
        // `visit.contains` check, so a descendant inserted here (a child — always
        // LATER in `topo` than its scope ancestor) is seen when reached. The
        // discriminant is the layout-rev VALUE (not the `Rc` identity alone): a
        // PaintOnly recolor mints a new `Rc` but never bumps `scope_layout_rev`,
        // so it extends nothing (w14 steady-state / w4 color arm).
        for (id, _kids) in topo {
            let Some(sc) = arena.get(*id).and_then(|w| w.theme_scope()) else {
                continue;
            };
            let rev = {
                let _guard = openapp_signals::SignalRuntime::push_widget_tracking(
                    *id,
                    openapp_signals::FieldTag::LayoutAffecting,
                );
                arena
                    .get(*id)
                    .map(|w| w.theme_scope_layout_rev())
                    .unwrap_or(0)
            };
            let ptr = Rc::as_ptr(&sc) as usize;
            let changed = match self.scope_last_seen.get(id) {
                Some(&(_prev_ptr, prev_rev)) => prev_rev != rev,
                None => false,
            };
            self.scope_last_seen.insert(*id, (ptr, rev));
            if changed {
                let mut stack: Vec<WidgetId> =
                    kids_of.get(id).map(|k| k.to_vec()).unwrap_or_default();
                while let Some(d) = stack.pop() {
                    if !live.contains(&d) {
                        continue;
                    }
                    visit.insert(d);
                    // `mark_layout_only` (layout + a11y, NOT paint): the scope's
                    // own `scope_paint_rev` paint-dirty already damages the
                    // subtree, so a redundant paint flip is avoided.
                    arena.with_dirty_bits(d, |bits| bits.mark_layout_only());
                    if let Some(gk) = kids_of.get(&d) {
                        stack.extend(gk.iter().copied());
                    }
                }
            }
        }

        scope_of
    }

    // Propagate explicit font properties parent-first without freezing child
    // measurements. Reuse Rc values for descendants; only declarations allocate
    // a new computed style. A real theme scope resets inherited coverage.
    #[allow(clippy::too_many_arguments)]
    fn reconcile_font_cascade(
        &mut self,
        arena: &WidgetArena,
        theme: &ComputedStyle,
        topo: &[(WidgetId, Vec<WidgetId>)],
        parents: &HashMap<WidgetId, WidgetId>,
        scopes: &HashMap<WidgetId, Rc<ScopedTheme>>,
        visit: &mut HashSet<WidgetId>,
    ) -> HashMap<WidgetId, Rc<ComputedStyle>> {
        let mut fonts: HashMap<WidgetId, Rc<ComputedStyle>> = HashMap::new();
        for (id, _) in topo {
            let Some(widget) = arena.get(*id) else {
                continue;
            };
            let is_scope = widget.theme_scope().is_some();
            let inherited = if is_scope {
                None
            } else {
                parents.get(id).and_then(|p| fonts.get(p)).cloned()
            };
            // w5-82 — a typographic root resets the inherited size, so it
            // carries its own font root like a node that declares one.
            let declares = widget
                .style_properties()
                .is_some_and(crate::StyleProps::declares_inherited)
                || arena.is_typographic_root(*id);
            let next = if declares {
                let parent = inherited
                    .as_deref()
                    .unwrap_or_else(|| scopes.get(id).map(|s| &s.root).unwrap_or(theme));
                let _tracking = openapp_signals::SignalRuntime::push_widget_tracking(
                    *id,
                    openapp_signals::FieldTag::LayoutAffecting,
                );
                Some(Rc::new(crate::styled::cascade_node_font(
                    widget,
                    parent,
                    crate::styled::StyleRead::Layout,
                    arena.is_typographic_root(*id),
                )))
            } else {
                inherited
            };
            let old_size = self.font_roots.get(id).map(|s| s.as_ref());
            let new_size = next.as_deref();
            if old_size != new_size && (old_size.is_some() || new_size.is_some()) {
                visit.insert(*id);
                arena.with_dirty_bits(*id, |bits| bits.mark_layout_only());
            }
            if let Some(next) = next {
                fonts.insert(*id, next);
            }
        }
        // Replacing the map prunes removed/reparented nodes, and retains the
        // same resolved values for scroll-content remeasurement during solve.
        self.font_roots = fonts.clone();
        fonts
    }

    /// **CARD Z6** — reconcile stage: refresh the three incremental
    /// pre-scan sets (scroll-content roots, natural-measure bodies, structural-
    /// placement containers), dirty-scoped to the visit set. Verbatim extraction
    /// of the inlined block; returns the scroll-content detach set.
    fn reconcile_refresh_prescan_sets(
        &mut self,
        arena: &WidgetArena,
        theme: &ComputedStyle,
        topo: &[(WidgetId, Vec<WidgetId>)],
        visit: &HashSet<WidgetId>,
        live: &HashSet<WidgetId>,
        scope_of: &HashMap<WidgetId, Rc<ScopedTheme>>,
    ) -> HashSet<WidgetId> {
        // ── P4.15.10 + hscroll-D1 — scroll-content roots (ADR §(b) / §3.9) ─
        // Pre-scan the topology for `ScrollViewport` contributions: a
        // ScrollArea's inner child (`content_id`) is solved as a SEPARATE
        // `MaxContent × MaxContent` root, NOT as a taffy child of the
        // viewport node. We record `(scroll_id, content_id)` for the
        // separate solve and collect the set of content-node ids so the
        // CONNECTED-edge wiring below skips the viewport → content edge
        // (the content stays parentless = a root). `content_id == None`
        // (pre-registration) records no content root (an empty clip box).
        // Phase 7.1 T2-a (p7-1-10) — INCREMENTAL, scoped to the VISIT SET. A
        // VISITED viewport drops its prior `(scroll_id, *)` entry + re-derives
        // it (so a viewport that stopped being a scroll root, or re-homed its
        // content, loses the stale entry); a CLEAN viewport outside the spine
        // keeps its prior entry verbatim. `scroll_content_node_ids` — the
        // detach set the CONNECTED-edge wiring below skips the viewport →
        // content edge with — is then derived from the FULL (persisted +
        // refreshed) `self.scroll_content_roots`, so an unvisited viewport's
        // content is still detached (its own `set_children` is skipped this
        // pass, keeping its prior-pass detached wiring).
        // Removing each visited owner inside the loops made a wide scene
        // scan every retained container once per widget. Retire the refreshed
        // owners once, preserving the clean prefix and appending refreshed
        // entries in the same topology order as before. Only walked owners
        // count: dirty-but-hidden interiors must retain their warm records.
        let refreshed: crate::widget_id_map::WidgetIdSet = topo
            .iter()
            .filter(|(id, _)| visit.contains(id))
            .map(|(id, _)| *id)
            .collect();
        let tracing = openapp_trace::is_active();
        let mut scanned = 0u64;
        self.scroll_content_roots.retain(|(id, _, _)| {
            if tracing {
                scanned += 1;
            }
            !refreshed.contains(id)
        });
        self.natural_measure_bodies.retain(|(id, _, _)| {
            if tracing {
                scanned += 1;
            }
            !refreshed.contains(id)
        });
        self.structural_placement_containers.retain(|(id, _)| {
            if tracing {
                scanned += 1;
            }
            !refreshed.contains(id)
        });
        openapp_trace::event!("layout::prescan_retention",
            "entries_scanned" => scanned,
            "owners_refreshed" => refreshed.len() as u64);
        for (id, _kids) in topo {
            if !visit.contains(id) {
                continue;
            }
            if let Some(crate::TaffyStyleContribution::ScrollViewport {
                content_id: Some(content_id),
                horizontal,
            }) = arena.get(*id).and_then(|w| w.taffy_style_contribution())
            {
                if live.contains(&content_id)
                    || (self.independent_roots && arena.get(content_id).is_some())
                {
                    self.scroll_content_roots
                        .push((*id, content_id, horizontal));
                }
            }
        }
        let mut scroll_content_node_ids: HashSet<WidgetId> = HashSet::new();
        for (_scroll_id, content_id, _horizontal) in &self.scroll_content_roots {
            scroll_content_node_ids.insert(*content_id);
        }

        // ── P4.15.13 — natural-measure bodies (G7 cap-leak greening) ──
        // A structural container (DisclosureGroup) declares its body for
        // NATURAL measurement: the body's content height solved free of
        // the `__lay_out_children` 10,000-px cap. The body NODE itself is
        // still pinned to its per-pass animated rect (the
        // `StructuralChildPlacement` arm below); its natural extent is
        // measured by a SEPARATE `MaxContent` pass in `solve` and re-homed
        // into `measured_body_height` (the animation-target source) via
        // the commit walk. We record `(owner, body, body_width)` where
        // `body_width` is the owner's committed content width (= the
        // structural placement rect's width, the same cross extent the
        // live `__lay_out_children` measured the body against).
        // Phase 7.1 T2-a (p7-1-10) — INCREMENTAL, scoped to the VISIT SET. A
        // VISITED structural owner drops its prior `(owner, *, *)` entry +
        // re-derives it; a CLEAN owner outside the spine keeps its prior entry
        // verbatim (removal drops it via the dead-node sweep above).
        for (id, _kids) in topo {
            if !visit.contains(id) {
                continue;
            }
            if let Some(body) = arena.get(*id).and_then(|w| w.natural_measure_body()) {
                if !live.contains(&body) {
                    continue;
                }
                // A CONTAINER body (one with children) can leak the
                // `Column::layout` `any_grow` 10,000-px cap (the G7 defect):
                // a flex-grow leaf in the body makes `Column::layout`
                // substitute `c.max.height` for the content sum — its natural
                // (cap-free) extent must be measured here.
                //
                // P4.15.14-a — leaf-body intrinsic re-home (ruling #13 (i),
                // the named "extend the natural-measure pass to leaf bodies"
                // cure). Pre-deletion the PLANNING comment skipped a LEAF body
                // here, on the premise its (now-DELETED) `__lay_out_children`
                // pre-measure already staged the real intrinsic into
                // `pending_measured_body_height`. With `__lay_out_children`
                // retired by this card, NOTHING stages a leaf body's intrinsic
                // during the measure phase, and reading its IN-FLOW solved
                // height inside the own-size-only `StructuralContainer` node
                // yields the STRETCHED cross-axis extent (the viewport height),
                // NOT the leaf intrinsic. So a leaf body must ALSO go through
                // the natural-measure pass: un-pinned to `Auto × Auto` and
                // solved `MaxContent`, the body node's own `measure_context`
                // (the channel `Text`/`Button`/`TestBox` carry) reports the
                // genuine intrinsic at the solved width. The ONLY leaf the old
                // skip rationale correctly guarded — a captured-`Length` leaf
                // with NO measure context (which would zero under the `Auto`
                // un-pin: `measure_node`'s `None` arm → `Size::ZERO`) — is
                // skipped here by the same `measure_context.is_none()` test,
                // so it keeps whatever the deletion leaves it (a leaf body with
                // neither children nor a measure context has no intrinsic to
                // re-home, and the animated-rect commit is unaffected).
                if children_of(arena, body).is_empty()
                    && arena
                        .get(body)
                        .and_then(|w| {
                            // C7 — measure the body under its covering scope's
                            // root (window root when unscoped).
                            w.measure_context(&crate::MeasureCtx::new(
                                self.font_roots
                                    .get(&body)
                                    .map(Rc::as_ref)
                                    .unwrap_or_else(|| {
                                        scope_of.get(&body).map(|s| &s.root).unwrap_or(theme)
                                    }),
                                self.direction,
                                self.scale_factor,
                            ))
                        })
                        .is_none()
                {
                    continue;
                }
                // P4.15.14-a1 — the cross-axis the body is measured against =
                // the OWNER group's content width. The `taffy_style_contribution`
                // `StructuralContainer` is now own-size-only (children EMPTY —
                // the placement moved to the post-solve `structural_placement`
                // hook), so we no longer read the staged body-rect width here.
                // `body_width` is derived from the group's SOLVED width inside
                // `solve` (post-window-solve, when it is known); the recorded
                // placeholder `0.0` means "use the solved owner width" there
                // (a `MaxContent` fallback only if the group has no solved
                // width yet). This keeps the natural-measure cross-axis
                // driver-independent of the retired `pending_*` channel.
                self.natural_measure_bodies.push((*id, body, 0.0));
            }
        }

        // ── P4.15.14-a1 — structural-placement containers (ruling #8) ──
        // Pre-scan the topology for structural / overflow containers — the
        // widgets whose `taffy_style_contribution` is a `StructuralContainer` (the
        // P4.15.9/13 set: `Sidebar`/`Splitter`/`DisclosureGroup`/`Toolbar`).
        // These are exactly the families whose child placement is a function
        // of the box the solve assigns the container, so it must be computed
        // POST-window-solve from the SOLVED box (the driver-independent
        // substrate). We record `(container_id, child_ids)` — the child ids
        // in `Widget::children` declaration order — so the post-solve pass in
        // `solve` can read each container's solved box + its children's solved
        // sizes and call `structural_placement`. Using the
        // `StructuralContainer` contribution as the discriminator is the
        // cheapest non-allocating probe (it runs no geometry — the hook itself
        // runs the geometry, once, in the solve pass); it is the precise set
        // (every structural/overflow container emits it, no leaf does).
        // Phase 7.1 T2-a (p7-1-10) — INCREMENTAL, scoped to the VISIT SET. A
        // VISITED structural container drops its prior `(container, *)` entry +
        // re-derives its child list; a CLEAN container outside the spine keeps
        // its prior entry verbatim (removal drops it via the dead-node sweep).
        // The `solve`'s one-shot placement pass then re-derives placements for
        // the WHOLE (persisted + refreshed) set from the solved box, so a clean
        // structural container is still re-placed.
        for (id, kids) in topo {
            if !visit.contains(id) {
                continue;
            }
            let is_structural = matches!(
                arena.get(*id).and_then(|w| w.taffy_style_contribution()),
                Some(crate::TaffyStyleContribution::StructuralContainer { .. })
            );
            if is_structural {
                // Children in declaration order; the pass pairs each child
                // node's solved size positionally for the hook.
                let child_ids: Vec<WidgetId> =
                    kids.iter().copied().filter(|c| live.contains(c)).collect();
                self.structural_placement_containers.push((*id, child_ids));
            }
        }

        scroll_content_node_ids
    }

    /// **CARD Z6** — reconcile stage: fresh composition-simplicity
    /// recompute for every `layout_boundary()` widget (the D123 interior fence).
    /// Verbatim extraction of the inlined block; returns `composition_simple_now`
    /// and fills the per-pass accumulator.
    fn reconcile_recompute_composition_simplicity(
        &mut self,
        all_boundary_ids: &HashSet<WidgetId>,
        kids_of: &HashMap<WidgetId, &Vec<WidgetId>>,
        boundary_composition_simple_this_pass: &mut Vec<(WidgetId, bool)>,
    ) -> HashSet<WidgetId> {
        // ── Phase 7.1 T4-b (p7-1-32), D123 fix — FRESH COMPOSITION-SIMPLICITY
        //    RECOMPUTE (council blocks D1/D2/D3, orchestrator ruling BINDING) ────
        //
        // Compute, for EVERY `layout_boundary()` widget, whether its INTERIOR
        // subtree (its descendants, EXCLUDING itself) is COMPOSITION-SIMPLE — free
        // of (a) a scroll-content root, (b) a structural-placement container, and
        // (c) another flagged boundary. This runs HERE — AFTER the scroll +
        // structural pre-scans refreshed `self.scroll_content_roots` /
        // `self.structural_placement_containers` for this pass — so the (a)/(b)
        // membership tests see this pass's FULL (persisted + refreshed) sets (the
        // same sets the detach wiring + the digest read). The (c) flagged-boundary
        // membership is a FRESH arena-flag scan (no lag). Recorded into the
        // `boundary_composition_simple_this_pass` accumulator (applied post-loop to
        // `self.layout_boundary_composition_simple`, read NEXT pass at the split
        // pre-scan) AND consumed THIS pass by the per-node loop's eager-unsplit
        // gate (`composition_simple_now`), so a scroll/structural/nested-boundary
        // MOUNTED into a split boundary's interior un-splits it on the mount pass
        // itself — the F1-B exit machinery, reused (NO second path). No extra full
        // walk: the descendant tests reuse `topo` / `kids_of`, which the reconcile
        // already built.
        //
        // The membership sets are computed ONCE (not per boundary): the union of
        // scroll ids + content ids, the set of structural container ids, and the
        // set of ALL flagged-boundary ids. A boundary's interior is then scanned
        // via an iterative DFS from its children (its OWN id is EXCLUDED — a
        // boundary that is itself a structural container / has its own contribution
        // is not fenced by itself; only its DESCENDANTS matter).
        let mut composition_simple_now: HashSet<WidgetId> = HashSet::new();
        if !all_boundary_ids.is_empty() {
            // (a) scroll-root ids — both the viewport (`scroll_id`) and the
            //     content (`content_id`) of every registered scroll-content root.
            let mut scroll_root_ids: HashSet<WidgetId> = HashSet::new();
            for (scroll_id, content_id, _horizontal) in &self.scroll_content_roots {
                scroll_root_ids.insert(*scroll_id);
                scroll_root_ids.insert(*content_id);
            }
            // (b) structural-placement container ids.
            let structural_container_ids: HashSet<WidgetId> = self
                .structural_placement_containers
                .iter()
                .map(|(container, _)| *container)
                .collect();
            // (c) flagged-boundary ids (the whole membership; a boundary's OWN id
            //     is excluded from its interior scan, so a self-hit is impossible).
            //     `all_boundary_ids` is exactly this set.
            for boundary_id in all_boundary_ids {
                // Iterative DFS over the boundary's descendants (interior only —
                // start from its CHILDREN, never the boundary itself). A hit on
                // any of the three membership sets fences the boundary out.
                let mut simple = true;
                let mut stack: Vec<WidgetId> = kids_of
                    .get(boundary_id)
                    .map(|kids| kids.to_vec())
                    .unwrap_or_default();
                let mut seen: HashSet<WidgetId> = HashSet::new();
                while let Some(d) = stack.pop() {
                    if !seen.insert(d) {
                        // Defensive: the arena is a tree, but a self-referential
                        // child-list entry would otherwise loop forever.
                        continue;
                    }
                    if scroll_root_ids.contains(&d)
                        || structural_container_ids.contains(&d)
                        || all_boundary_ids.contains(&d)
                    {
                        simple = false;
                        break;
                    }
                    if let Some(kids) = kids_of.get(&d) {
                        stack.extend(kids.iter().copied());
                    }
                }
                if simple {
                    composition_simple_now.insert(*boundary_id);
                }
                boundary_composition_simple_this_pass.push((*boundary_id, simple));
            }
        }

        composition_simple_now
    }

    /// Reconcile stage: the dirty-scoped
    /// VISIT SET (with the fallback-to-full-walk). Verbatim
    /// extraction of the inlined block; read-only on `self` and the arena,
    /// returns the visit set.
    fn reconcile_compute_visit_set(
        &self,
        arena: &WidgetArena,
        root: WidgetId,
        global_input_changed: bool,
        restamp: &std::collections::HashSet<WidgetId>,
        live: &HashSet<WidgetId>,
        kids_of: &HashMap<WidgetId, &Vec<WidgetId>>,
    ) -> HashSet<WidgetId> {
        // ── Phase 7.1 T2-a (p7-1-10) — DIRTY-SCOPED VISIT SET ──────────────
        //
        // Today's reconcile reads every node's `taffy_style_contribution` /
        // `measure_context` over ALL of `topo` (six whole-`topo` pre-scans +
        // the per-node main loop), i.e. O(tree) every pass regardless of how
        // small the dirty set is. Here we compute the VISIT SET — the nodes
        // whose expensive per-node reads actually run this pass — so a clean
        // node outside the dirty spine keeps its persistent shadow node +
        // taffy style + node_context and is never re-read (taffy re-solves
        // its position through the persistent edges).
        //
        // CLASSIFY each `layout_dirty` arena widget by its `DirtyBits`
        // signature (re-derived on `b9313ab4d`; `mark_layout`/`new_dirty`
        // set all three bits, the ancestor cascade's `mark_layout_only` sets
        // layout+a11y but NOT paint — `dirty.rs`):
        //   - SELF-DIRTY     = `layout_dirty && paint_dirty`  (the widget's
        //     OWN state changed — every genuine self-change routes through
        //     `mark_layout`/`new_dirty`, both set paint);
        //   - CASCADE-MARKED = `layout_dirty && !paint_dirty` (marked ONLY by
        //     the ancestor intrinsic-size walk's `mark_layout_only`).
        //
        // VISIT RULE:
        //   - every `layout_dirty` widget (BOTH classes) is visited — its own
        //     contribution + `measure_context` are re-read, its pre-scan-set
        //     entry refreshed, and its children-edge compare run;
        //   - a SELF-DIRTY widget additionally re-reads its PARENT-OWNED clean
        //     children — the full-bleed / grid / structural / scroll-viewport
        //     children whose shadow node is a FUNCTION OF THE PARENT's
        //     contribution (they read their rect/cell/percent off the parent,
        //     so a re-read of the parent forces a re-read of those children).
        //     A plain flex container's clean children are NOT parent-owned:
        //     each keeps its own persistent shadow style and taffy re-solves
        //     its position — so a CASCADE-MARKED (or SELF-DIRTY plain-flex)
        //     container does NOT cascade a re-read into its clean flex
        //     subtree (this is exactly why the perf witness's 7 clean flex
        //     siblings record 0).
        //
        // SOUNDNESS: misclassification is OVER-VISIT-safe, under-visit is
        // impossible (a widget whose own state changed always sets paint via
        // `mark_layout`/`new_dirty`, so it can never present as CASCADE-MARKED
        // and be wrongly pruned; a CASCADE-MARKED widget changed nothing of
        // its own, so pruning its clean descendants is correct). See the card
        // § SAFETY ARGUMENT.
        //
        // T1 R1b (p7-1-01) coherence: a `restamp` leaf is arena-`layout_dirty`
        // CLEAR (its downgrade dropped the bit) but MUST be visited so the
        // `set_node_context` re-stamp guard (below, `|| restamp.contains(id)`)
        // re-stamps its FRESH closure this pass — so it joins the visit set
        // (decision D-T2-VISIT-SET-INCLUDES-T1-RESTAMP-QUEUE).
        // Does `id`'s OWN contribution OWN its children's shadow nodes? (The
        // full-bleed / grid / structural / scroll-viewport families whose
        // child rect/cell/percent is read off the PARENT's contribution, and —
        // w5-150 — a transparent wrapper: its children's flex-item fields are
        // its whole box (`FlexItem::fill`) or an overlay of it
        // (`FlexItem::overlay`), by their place in its child list. A
        // cross-fade's swap turns its incoming child into the outgoing overlay
        // without that child changing: unvisited, it kept its in-flow fill and
        // tiled beside the new child.)
        let owns_children_shadow = |id: WidgetId| -> bool {
            matches!(
                arena.get(id).and_then(|w| w.taffy_style_contribution()),
                Some(
                    crate::TaffyStyleContribution::FillContainer {
                        full_bleed_child: true,
                        ..
                    } | crate::TaffyStyleContribution::FillContainer {
                        pass_through: true,
                        ..
                    } | crate::TaffyStyleContribution::GridContainer { .. }
                        | crate::TaffyStyleContribution::StructuralContainer { .. }
                        | crate::TaffyStyleContribution::ScrollViewport { .. }
                )
            )
        };
        let mut visit: HashSet<WidgetId> = HashSet::new();
        if global_input_changed {
            // FULL WALK — a resize / direction flip re-styles every
            // viewport-dependent node; visit the whole live tree this pass.
            visit.extend(live.iter().copied());
        } else {
            // Enumerate the `layout_dirty` arena widgets — the SAME
            // `arena.dirty` map the selective taffy `mark_dirty` loop reads at
            // `runtime.rs` (a `RefCell<HashMap<WidgetId, DirtyBits>>` borrow).
            // Collect `(id, self_dirty)` releasing the borrow before touching
            // `arena.get`.
            let dirty_widgets: Vec<(WidgetId, bool)> = {
                let dirty = arena.dirty.borrow();
                let mut out = Vec::with_capacity(dirty.len());
                for (id, bits) in dirty.iter() {
                    if bits.layout_dirty() {
                        // SELF-DIRTY (own change) vs CASCADE-MARKED (ancestor
                        // intrinsic-size walk). paint_dirty discriminates.
                        out.push((*id, bits.paint_dirty()));
                    }
                }
                out
            };
            for (id, self_dirty) in dirty_widgets {
                // A dirty id whose arena slot is gone (removed this frame) is
                // not a live node; the dead-node sweep frees its shadow node.
                if !live.contains(&id) {
                    continue;
                }
                visit.insert(id);
                // A SELF-DIRTY parent-owning container re-reads its clean
                // parent-owned children (arm (a)). For a container whose own
                // contribution ALSO changed (arm (b)), those same children are
                // exactly the parent-owned ones; a plain flex container owns
                // none, so its clean children are never added here.
                if self_dirty && owns_children_shadow(id) {
                    if let Some(kids) = kids_of.get(&id) {
                        for kid in kids.iter() {
                            if live.contains(kid) {
                                visit.insert(*kid);
                            }
                        }
                    }
                }
            }
            // T1 R1b restamp queue (arena-clean leaves owed a fresh closure).
            for id in restamp {
                if live.contains(id) {
                    visit.insert(*id);
                }
            }

            // ── Phase 7.1 T2-b (p7-1-11) — FALLBACK-TO-FULL-WALK (ruling-3(c)):
            //    degrade to correct-but-slow, NEVER wrong ─────────────────────
            //
            // The dirty-scoped visit set above is only SOUND while three
            // invariants hold. On ANY violation the reconcile degrades to a
            // FULL walk for THIS pass — the exact O(tree) reconcile that ships
            // correct topology/style — rather than committing a stranded arm.
            // A fallback is a PERF regression, never a correctness one: the
            // warm/cold gate (ruling-3(a)) stays GREEN when a fallback fires
            // (the geometry is still cold-equal, the fallback just paid the
            // full cost) and the dual-walk cross-check (ruling-3(b)) sees
            // agreement (both walked full). The path re-derives NOTHING from
            // stale state.
            //
            // ── T2X (council block T2-strand) — MECHANISM CHOICE + JUSTIFICATION ─
            // The orchestrator offered two ways to make trigger 2's "never wrong"
            // contract TRUE for a LIVE-but-node-less-and-unvisited re-exposed
            // child (a signal-gated `children()` over pre-registered hidden static
            // subtrees stranded the child + its whole subtree rect-less): (a) WIDEN
            // TRIGGER 2 to also fire on `!self.nodes.contains_key(kid) &&
            // !visit.contains(kid)`, degrading to the designed ruling-3(c) full
            // walk; or (b) a VISIT-SET ADDITION that seeds the re-exposed subtree
            // into `visit` so the scoped upsert creates its nodes in the same pass.
            // CHOSEN: (a). Rationale — (a) routes the strand shape into the EXISTING,
            // already-certified full-walk degradation (the same path the warm/cold
            // gate + dual-walk cross-check already prove correct), so it adds ONE
            // predicate term with ZERO new machinery and no risk of a partial
            // transitive-seed bug (b) would carry (b must seed the WHOLE re-exposed
            // subtree, not just the immediate child, and keep the scratch/dual-walk
            // seeding in lockstep). The reachability is narrow (real apps re-expose
            // via reactive mints, which are visited, or via full-visit frames), so
            // the correct-but-slow degradation almost never fires — doctrine-aligned
            // (favor the robust path over the cheap one; ADR "no error-prone
            // design"). Trigger 2's shape below is now UNREPRESENTABLE-as-wrong: any
            // node-less child a scoped `set_children` would drop forces the full
            // walk that creates + wires it this pass.
            //
            // Triggers (from the T2 investigation's ruling-3(c) spec):
            //   1. a `layout_dirty` widget with no `parent_of` edge that is not
            //      the root — the incremental walk builds the visit set by
            //      walking child→parent from each dirty widget; a dirty widget
            //      whose `parent_of` is `None` yet is not the root cannot be
            //      placed in the visit tree ⇒ fail safe toward correctness;
            //   2. a visited container whose connected child list references a
            //      child that CANNOT be correctly wired by the scoped
            //      `set_children` this pass. TWO shapes, unified by
            //      `!self.nodes.contains_key(kid)` — a child with no shadow node
            //      the scoped upsert must have created for the wiring to succeed:
            //        2a. a STALE-SLOT strand — the child is absent from `live`
            //            (its arena slot is gone) AND has no `self.nodes` entry,
            //            so it is beyond the tolerated stale-slot case (a child
            //            absent from `live` that still owns a node IS tolerated;
            //            the scoped `set_children`'s `filter_map` drops the id
            //            and the dead-node sweep frees the node — correct);
            //        2b. a RE-EXPOSURE strand (council block T2-strand) — the
            //            child IS `live` (a pre-registered, arena-resident child
            //            a signal-gated `children()` just re-exposed) but has NO
            //            shadow node AND is NOT in the `visit` set, so the scoped
            //            upsert loop below (which iterates `visit` only) never
            //            CREATES its node and the scoped `set_children`'s
            //            `filter_map` then silently DROPS it — stranding the
            //            child and its ENTIRE subtree rect-less across further
            //            real reconciles. The full-walk degradation visits every
            //            live node, so the upsert creates the whole re-exposed
            //            subtree's nodes and the wiring succeeds — the child
            //            HEALS in THIS pass. (Reactive mints — `Dynamic` /
            //            `CrossFade` / `ForEach` — never hit 2b: a freshly minted
            //            child is `layout_dirty`, hence VISITED, hence upserted
            //            in-pass; only a pre-registered STATIC child re-exposed
            //            with cleared dirty bits is `live && node-less &&
            //            unvisited`.);
            //   3. a pre-scan-set desync — an incrementally-maintained pre-scan
            //      entry that references a widget absent from `live` (the
            //      dead-node sweep above should have dropped it; a survivor here
            //      is a desync the full walk re-derives all three sets against).
            let mut fallback_reason: Option<&'static str> = None;
            for id in visit.iter().copied() {
                // Trigger 1 — a visited widget that is not the root must have a
                // resolvable parent edge (a dirty leaf/container is reached from
                // the root through `parent_of`).
                if id != root && arena.parent_of(id).is_none() {
                    fallback_reason = Some("dirty widget with no parent_of edge");
                    break;
                }
                // Trigger 2 — a visited container's declared children must each
                // be wireable by the scoped `set_children` this pass. The
                // predicate is `!self.nodes.contains_key(kid)` — a child with no
                // shadow node that the scoped upsert must have created — split
                // into two strand shapes (2a stale-slot, 2b re-exposure; see the
                // ruling-3(c) contract above). A node-less child that is either
                // arena-DEAD (2a: `!live`) OR arena-LIVE-but-UNVISITED (2b:
                // `live && !visit`) cannot be wired incrementally: the scoped
                // upsert did not / will not create its node. A node-less child
                // that IS visited (a reactive mint) is fine — the upsert creates
                // it this pass — so `visit.contains(kid)` is the exemption. The
                // `!live.contains(kid) && self.nodes.contains_key(kid)` shape (a
                // tolerated stale slot that still owns a node) does NOT trip:
                // `self.nodes.contains_key(kid)` is true there, so the guard is
                // false. Trigger-2 firing degrades to the ruling-3(c) full walk,
                // which visits every live node ⇒ the whole re-exposed subtree is
                // upserted + wired in THIS pass (correct-but-slow; the narrow
                // reachability means this degradation almost never fires — a
                // real app's containers re-expose via reactive mints, which are
                // visited, or via full-visit frames like a viewport resize).
                if let Some(kids) = kids_of.get(&id) {
                    for kid in kids.iter() {
                        // w5-75 — a hidden root's children are not walked (not
                        // live) and not wired this pass: not a strand.
                        if live.contains(kid)
                            && !self.nodes.contains_key(kid)
                            && !visit.contains(kid)
                        {
                            fallback_reason = Some(
                                "visited container references a node-less child the scoped \
                                 upsert cannot wire (stale-slot or re-exposure strand)",
                            );
                            break;
                        }
                    }
                    if fallback_reason.is_some() {
                        break;
                    }
                }
            }
            // Trigger 3 — pre-scan-set desync (a stale entry the dead-node
            // sweep did not drop). Checked against the CURRENT (pre-refresh)
            // sets; the scoped pre-scan passes below only refresh VISITED
            // owners, so a stale entry on an unvisited owner would strand
            // otherwise.
            if fallback_reason.is_none() {
                // w5-75 — an entry inside a hidden interior is not walked (not
                // live) but alive and warm: not a dead reference.
                let present = |id: &WidgetId| {
                    live.contains(id)
                        || (arena.get(*id).is_some()
                            && self.hidden_interiors.values().any(|i| i.contains(id)))
                };
                // A scroll area's content is laid out in a tree of its own
                // (`independent_roots`), so it is never among this tree's
                // widgets: only the scroll area itself can be missing here,
                // the same rule the dead-widget sweep keeps these entries by.
                let scroll_desync = self
                    .scroll_content_roots
                    .iter()
                    .any(|(s, c, _)| !present(s) || !(self.independent_roots || present(c)));
                let natural_desync = self
                    .natural_measure_bodies
                    .iter()
                    .any(|(owner, body, _)| !present(owner) || !present(body));
                let structural_desync = self
                    .structural_placement_containers
                    .iter()
                    .any(|(container, _)| !present(container));
                if scroll_desync || natural_desync || structural_desync {
                    fallback_reason = Some("pre-scan set references a dead widget (desync)");
                }
            }
            if let Some(reason) = fallback_reason {
                // Degrade to the FULL O(tree) walk for THIS pass. Every live
                // node is re-styled / re-measured / re-wired exactly as the
                // pre-p7-1-10 reconcile did — correct-but-slow.
                openapp_trace::event!(
                    "widget::reconcile_fallback",
                    "reason" => reason,
                );
                visit.clear();
                visit.extend(live.iter().copied());
            }
        }

        visit
    }

    /// Reconcile stage: layout-boundary
    /// split membership + the VISIT-forcing + the child detach-set build.
    /// Verbatim extraction of the inlined block (the per-pass accumulators and
    /// the cfg dual-walk snapshots stay in `reconcile`); mutates `visit`.
    fn reconcile_plan_split_boundaries(
        &self,
        arena: &WidgetArena,
        topo: &[(WidgetId, Vec<WidgetId>)],
        live: &HashSet<WidgetId>,
        visit: &mut HashSet<WidgetId>,
    ) -> SplitBoundaryPlan {
        // ── Phase 7.1 T4-b (p7-1-32) — LAYOUT-BOUNDARY split membership +
        //    VISIT-forcing (ENTRIES.md T4 mechanism (b); ruling R4 option (i)) ──
        //
        // A `layout_boundary()` container that has a prior committed solved size
        // (`self.layout_boundary_solved_sizes`) AND a prior DEFINITE box
        // (`self.layout_boundary_definite`, the F1 gate) is SPLIT: its INTERIOR
        // is solved as its OWN detached taffy root, so an interior `mark_dirty`
        // never reaches the outer tree. Split membership is computed over the
        // WHOLE topology (independent of the dirty-scoped `visit` set) so it
        // engages even on a SETTLE frame (an empty dirty set the pass the
        // boundary first gains a recorded size). Every split boundary is FORCED
        // into `visit` (like the T1 restamp queue forces arena-clean leaves) so
        // its outer detach-wiring (`set_children` stripping the boundary's
        // children) + the (4b-proxy) pin + the re-stamp-redirect all run
        // consistently — else an unvisited split boundary would mint an inner
        // root but leave its children ALSO wired under its own outer node (a
        // double-parent taffy hazard that leaves the interior in the outer tree ⇒
        // the b-witness stays RED).
        //
        // ── F1 RESTRICTION (council block F1, orchestrator ruling BINDING) ──
        // Only a boundary whose OWN resolved box is FULLY DEFINITE (taffy
        // `Length` on BOTH axes + `flex_grow 0` + `flex_shrink 0` + no `Percent`
        // min/max clamp — plain `Px` both axes; nothing content-derived, nothing
        // `Percent`/`Auto`/grow/shrink) is split. For a definite boundary the (4b)
        // proxy IS the style: the recorded size can never diverge from truth, so
        // the outer box never freezes. A NON-definite (Auto / content-sized /
        // `Percent` / flex-grow / flex-shrink) boundary is EXCLUDED — its box CAN
        // change (interior growth for Auto; an OUTER change for `Percent`/grow, or
        // an over-full flex parent COMPRESSING a shrink-capable box — F1-D), which
        // the fixed proxy would FREEZE against (warm ≠ cold, the F1 defect). The
        // full field-by-field derivation of the definite class from taffy solver
        // semantics lives at the per-node recording site below. An excluded
        // boundary keeps p7-1-30's T4-a
        // cascade-stop ONLY: taffy's own `mark_dirty` still reaches the taffy root
        // so the outer solve re-sizes it naturally — "missed optimization, never
        // frozen", exactly the docs contract. Definiteness is recorded per pass
        // from the boundary's PRE-PIN resolved `style` (see the per-node loop
        // below) and read here with the SAME one-pass lag as the solved size.
        //
        // ── D123 INTERIOR-COMPOSITION FENCE (council blocks D1/D2/D3,
        //    orchestrator ruling BINDING) ──────────────────────────────────────
        // In ADDITION to the F1 definiteness gate, a boundary is split-eligible
        // ONLY IF its INTERIOR subtree is COMPOSITION-SIMPLE: it contains NONE of
        // (a) a scroll-content root, (b) a structural-placement container, or
        // (c) another flagged `layout_boundary()` widget (see
        // `self.layout_boundary_composition_simple`'s field doc for why each
        // exclusion is load-bearing — D2 scroll re-home ordering, D3 structural
        // pre-solve staleness, D1 staggered nested-mint stranding). The fence
        // makes the excluded compositions UNREPRESENTABLE (the interior never
        // detaches), rather than re-ordering the shared re-home / structural
        // passes (which would risk the non-boundary paths). Recorded per pass
        // (the per-node loop's fresh recompute below) and read HERE with the SAME
        // one-pass lag as definiteness — the discipline of every F1 term.
        //
        // (4a)/(4c) bootstrap fallback: a boundary with NO recorded prior size
        // OR no recorded definiteness OR no recorded composition-simplicity
        // (first pass) is NOT split — it solves in the window-root pass exactly
        // as the pre-T4-b path (correct-but-slow); next pass, if it recorded a
        // DEFINITE + composition-simple box, the split engages (the one-pass
        // lag, §Design-point).
        let split_boundaries: Vec<(WidgetId, Size)> = topo
            .iter()
            .filter_map(|(id, _kids)| {
                let is_boundary = arena.get(*id).map(|w| w.layout_boundary()).unwrap_or(false);
                if !is_boundary {
                    return None;
                }
                // F1 gate — only a boundary whose LAST-recorded own box was
                // FULLY DEFINITE is split-eligible (see the field doc + the
                // per-node record below).
                if !self.layout_boundary_definite.contains(id) {
                    return None;
                }
                // D123 gate — only a boundary whose LAST-recorded INTERIOR was
                // COMPOSITION-SIMPLE (no scroll root / structural container /
                // nested flagged boundary) is split-eligible (see the field doc
                // + the per-node record below). SAME one-pass lag as F1.
                if !self.layout_boundary_composition_simple.contains(id) {
                    return None;
                }
                // (c) bootstrap fallback — no prior size ⇒ not split this pass.
                self.layout_boundary_solved_sizes
                    .get(id)
                    .map(|proxy| (*id, *proxy))
            })
            .collect();
        let split_boundary_ids: HashSet<WidgetId> =
            split_boundaries.iter().map(|(id, _)| *id).collect();
        let split_boundary_size: HashMap<WidgetId, Size> =
            split_boundaries.iter().copied().collect();
        // ── F1 fix — the FULL `layout_boundary()` membership (split-eligible or
        //    not), so the per-node loop can RECORD each boundary's own resolved
        //    definiteness this pass (read NEXT pass for split eligibility). This
        //    is a superset of `split_boundary_ids` (it includes a NON-definite /
        //    bootstrap boundary that is not split THIS pass). Derived over the
        //    whole topology so a boundary is measured for definiteness even on a
        //    settle frame it is not otherwise split on. ─────────────────────────
        let all_boundary_ids: HashSet<WidgetId> = topo
            .iter()
            .filter_map(|(id, _kids)| {
                arena
                    .get(*id)
                    .map(|w| w.layout_boundary())
                    .unwrap_or(false)
                    .then_some(*id)
            })
            .collect();
        // The detach set: the CHILD widget ids of every split boundary — the
        // connected-edge wiring strips these from the boundary's OWN taffy
        // children (re-parented under the internal inner root). Derived over the
        // whole topology so an unvisited boundary's children stay detached.
        let mut layout_boundary_child_node_ids: HashSet<WidgetId> = HashSet::new();
        for (boundary_id, _proxy) in &split_boundaries {
            // FORCE the split boundary into the visit set so its outer wiring +
            // proxy + re-stamp-redirect all run this pass.
            if live.contains(boundary_id) {
                visit.insert(*boundary_id);
            }
            // PIN-ONLY (the (b) dual-walk reference): apply the proxy pin but do
            // NOT detach the children (leave them wired under the boundary), so
            // the boundary lays out CONNECTEDLY at the proxy size. The detach set
            // stays empty ⇒ the connected wiring keeps the children + the mint
            // block below is skipped ⇒ no inner root ⇒ the re-home is a no-op.
            if self.boundary_pin_only_mode {
                continue;
            }
            let kids = children_of(arena, *boundary_id);
            for kid in kids {
                if live.contains(&kid) {
                    layout_boundary_child_node_ids.insert(kid);
                }
            }
        }
        SplitBoundaryPlan {
            split_boundaries,
            split_boundary_ids,
            split_boundary_size,
            all_boundary_ids,
            layout_boundary_child_node_ids,
        }
    }

    /// Reconcile a fresh SCRATCH [`ShadowTree`]
    /// FULL (unpruned) over the given arena state and return it. A fresh tree
    /// has `last_reconcile_viewport == None`, so its FIRST (and only)
    /// `reconcile` takes the `global_input_changed` full-walk branch
    /// automatically — the scratch walk visits EVERY live node. This REUSES the
    /// exact `reconcile` body (no fork of the style/geometry math), so the
    /// cross-check compares the SAME computation the incremental walk runs, just
    /// unpruned. Used by the in-`reconcile` debug cross-check above and by the
    /// `shadow_dual_walk_divergence_for_test` accessor.
    #[allow(clippy::too_many_arguments)]
    #[cfg(any(test, debug_assertions, feature = "__test-support"))]
    pub(crate) fn scratch_full_reconcile(
        arena: &WidgetArena,
        root: WidgetId,
        viewport: Size,
        theme: &ComputedStyle,
        direction: LayoutDirection,
        scale_factor: f32,
        memo_sink: &std::rc::Rc<std::cell::RefCell<MeasureMemo>>,
        restamp: &std::collections::HashSet<WidgetId>,
        // Fix #2 (C) M2 — the detached-root set, forwarded verbatim to the
        // scratch `reconcile` so the oracle prunes the mounted-modal subtrees
        // identically to the live tree (else a false T2-b divergence).
        detached_roots: &std::collections::HashSet<WidgetId>,
        // Phase 7.1 T4-b (p7-1-32) — SEED the scratch tree's recorded boundary
        // solved sizes from the LIVE tree, so the scratch reconcile splits the
        // SAME boundaries the live incremental walk does. Without this seed a
        // fresh scratch (empty sizes) would never split, and its connected-tree
        // `children` digest would spuriously diverge from the live (split) tree's
        // (the boundary's children are detached under an inner root iff split) —
        // a false T2-b dual-walk divergence. Passing the live sizes makes both
        // trees split identically ⇒ the digest stays equal (the boundary's
        // re-parented children are orphaned under the id-less inner root in BOTH
        // trees, so they leave the WidgetId-keyed `children` surface identically).
        boundary_sizes: &HashMap<WidgetId, Size>,
        // Phase 7.1 T4-b (p7-1-32), F1 fix — SEED the scratch tree's recorded
        // boundary DEFINITENESS from the LIVE tree too, so the scratch's split
        // pre-scan applies the SAME F1 restriction (a NON-definite boundary is
        // excluded from the split in BOTH trees). Without this seed the fresh
        // scratch (empty definiteness) would split NO boundary even where the
        // live tree DID (a definite boundary) — a false T2-b divergence.
        boundary_definite: &HashSet<WidgetId>,
        // Phase 7.1 T4-b (p7-1-32), D123 fix — SEED the scratch tree's recorded
        // boundary COMPOSITION-SIMPLICITY from the LIVE tree too, so the scratch's
        // split pre-scan applies the SAME D123 fence (a fenced-out boundary is
        // excluded from the split in BOTH trees). Without this seed the fresh
        // scratch (empty fence) would split NO boundary even where the live tree
        // DID (a definite, composition-simple boundary) — a false T2-b divergence.
        boundary_composition_simple: &HashSet<WidgetId>,
        ownership: Option<RootSizing>,
    ) -> Self {
        let mut scratch = Self::new();
        scratch.independent_roots = ownership.is_some();
        scratch.root_sizing = ownership.unwrap_or(RootSizing::Viewport);
        scratch.layout_boundary_solved_sizes = boundary_sizes.clone();
        scratch.layout_boundary_definite = boundary_definite.clone();
        scratch.layout_boundary_composition_simple = boundary_composition_simple.clone();
        // Suppress the in-`reconcile` debug dual-walk cross-check for the nested
        // scratch walk (it would spawn another scratch → infinite recursion).
        // The guard restores the flag on `Drop`, even if the reconcile panics.
        let _suppress = SuppressCrossCheckGuard::new();
        scratch.reconcile(
            arena,
            root,
            viewport,
            theme,
            direction,
            scale_factor,
            memo_sink,
            restamp,
            detached_roots,
        );
        scratch
    }

    /// A runtime-id-INDEPENDENT structural
    /// digest of this connected tree, for the dual-walk cross-check. Two
    /// independently-built trees mint DIFFERENT taffy `NodeId`s for the same
    /// topology, so the digest is keyed by [`WidgetId`] (never raw `NodeId`):
    ///
    /// 1. the SET of `WidgetId`s that own a shadow node (the mapping key set);
    /// 2. per-`WidgetId`, its child `WidgetId`s in the connected tree (the
    ///    NodeId child list translated back through the NodeId→WidgetId reverse
    ///    map, sorted for a canonical compare);
    /// 3. per-`WidgetId`, the stamped `taffy::Style` rendered `{:?}` (the value
    ///    fed to `set_style`; `taffy::Style: PartialEq + Debug`);
    /// 4. the three pre-scan sets, `WidgetId`-keyed and sorted.
    #[cfg(any(test, debug_assertions, feature = "__test-support"))]
    fn dual_walk_digest(&self) -> DualWalkDigest {
        // NodeId → WidgetId reverse map (child NodeId lists translate back to
        // WidgetIds so the child surface is id-independent).
        let reverse: HashMap<u64, WidgetId> = self
            .nodes
            .iter()
            .map(|(wid, node)| (u64::from(*node), *wid))
            .collect();

        let mut mapping: Vec<u64> = self.nodes.keys().map(|w| w.raw().get()).collect();
        mapping.sort_unstable();

        // ── Phase 7.1 F2 (fix-tail) — SOLVE-STATE-AWARE placement normalization
        //    ──────────────────────────────────────────────────────────────────
        // The per-node `taffy::Style` surface of a node whose placement is owned
        // by the POST-solve `structural_placement` pass (a child of a registered
        // `structural_placement_containers` entry — the SAME set the pass applies
        // to at `shadow.rs`'s structural loop via `apply_structural_child_placement`)
        // is a TWO-LIFECYCLE snapshot, and the two dual-walk trees legitimately
        // hold DIFFERENT snapshots of it:
        //
        //   * the LIVE (incremental) tree: a CLEAN placed child left unvisited by
        //     the dirty-scoped walk (the common typing scenario) keeps the
        //     PREVIOUS pass's POST-solve stamp — `Absolute` + the carved inset +
        //     the carved size (`apply_structural_child_placement`);
        //   * the SCRATCH full tree: `scratch_full_reconcile` is a fresh
        //     `reconcile` and the structural pass runs only in `solve` (which the
        //     cross-check never calls — it runs PRE-solve), so the scratch stamps
        //     the PRE-solve FLOW style (`Relative`/`Auto`, its contribution box).
        //
        // Comparing those two different lifecycle snapshots is a FALSE divergence
        // in the fail-safe direction (geometry is unaffected — it is re-carved by
        // the structural pass on the very next solve regardless of which pre-solve
        // flow style the digest saw). Running the scratch through the structural
        // pass is not an option: the pass needs SOLVED geometry and the
        // cross-check runs pre-solve. So we EXCLUDE the placement-OWNED fields
        // (position kind, inset, size, and the min/max the pass clears to `Auto`)
        // from the per-node `Style` digest for these nodes, on BOTH sides — every
        // OTHER field of these nodes, and every field of every non-placed node,
        // still compares exactly. The placed children's GEOMETRY equality is
        // already pinned by the warm/cold oracles (`inv_p71_layout_boundary_*` /
        // `inv_p71_reconcile_warm_cold_*`) and the structural-placement behavior
        // witnesses (`behav_p71_layout_boundary_interior_still_reflows` etc.), so
        // dropping these fields from the STRUCTURAL cross-check loses no coverage.
        let placement_owned: std::collections::HashSet<WidgetId> = self
            .structural_placement_containers
            .iter()
            .flat_map(|(_container, kids)| kids.iter().copied())
            .collect();

        // ── Phase 7.1 F2-RESIDUE (fix-tail round 2) — the SAME two-lifecycle
        //    hazard, one level up: the CONTAINER'S OWN size stamp
        //    ──────────────────────────────────────────────────────────────────
        // The structural pass ALSO post-solve-stamps the CONTAINER node itself:
        // the `placement.own_size` arm (the structural loop's `if let Some(own) =
        // placement.own_size` block) writes the container's `style.size`
        // (per axis: `Auto` for a flex-filled axis, `Length` otherwise — G59)
        // when a driver returns `own_size: Some` (the real
        // `DisclosureGroup` / `Toolbar` / `Stack` contract — they pin their own footprint).
        // That stamp is EXACTLY the same two-lifecycle snapshot as the children's:
        //
        //   * the LIVE (incremental) tree: a CLEAN own-size-pinned container left
        //     unvisited by the dirty-scoped walk keeps the PREVIOUS pass's
        //     POST-solve `Length × Length` size stamp;
        //   * the SCRATCH full tree: `scratch_full_reconcile` is a fresh
        //     `reconcile`; the structural pass runs only in `solve` (never in the
        //     pre-solve cross-check), so the container holds its PRE-solve FLOW
        //     size (`Auto × Auto` / its contribution size).
        //
        // Comparing those two snapshots is the SAME false divergence in the SAME
        // fail-safe direction (the pass re-stamps `own_size` on the next solve
        // regardless). So we normalize the own-size-stamped surface for the
        // registered CONTAINER nodes too, on BOTH sides — but ONLY the field the
        // `own_size` arm writes: `size` (see `normalize_own_size_stamped_style`).
        // Every OTHER field of the container node — position, inset, margin,
        // padding, flex, gap, and its children edges + pre-scan membership — still
        // compares byte-for-byte. The container's placed GEOMETRY equality is
        // already pinned by the warm/cold oracles (`inv_p71_*`) and the
        // structural-placement behavior witnesses, so dropping `size` from the
        // STRUCTURAL cross-check for these container nodes loses no coverage.
        let placement_container: std::collections::HashSet<WidgetId> = self
            .structural_placement_containers
            .iter()
            .map(|(container, _kids)| *container)
            .collect();

        let mut children: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        let mut styles: BTreeMap<u64, String> = BTreeMap::new();
        for (wid, node) in &self.nodes {
            let mut kids: Vec<u64> = self
                .tree
                .children(*node)
                .map(|v| {
                    v.into_iter()
                        .filter_map(|n| reverse.get(&u64::from(n)).map(|w| w.raw().get()))
                        .collect()
                })
                .unwrap_or_default();
            kids.sort_unstable();
            children.insert(wid.raw().get(), kids);
            let style = match self.tree.style(*node) {
                Ok(s) => {
                    if placement_owned.contains(wid) {
                        // A placement-OWNED child: reset the five placement-owned
                        // fields to a canonical value so the post-solve stamp
                        // (LIVE) and the pre-solve flow style (SCRATCH) format
                        // identically; every non-placement field is preserved
                        // verbatim. (This is a SUPERSET of the container `size`
                        // normalization below — a node that is BOTH a placed child
                        // and a container is fully covered here, so this arm wins.)
                        let mut normalized = s.clone();
                        normalize_placement_owned_style(&mut normalized);
                        format!("{normalized:?}")
                    } else if placement_container.contains(wid) {
                        // A registered structural-placement CONTAINER node: reset
                        // ONLY `size` (the sole field the `placement.own_size` arm
                        // stamps), so a clean own-size-pinned container's post-solve
                        // `Length × Length` (LIVE) and its pre-solve flow size
                        // (SCRATCH) format identically. Every OTHER field of the
                        // container — position, inset, margin, padding, flex, gap —
                        // is preserved verbatim.
                        let mut normalized = s.clone();
                        normalize_own_size_stamped_style(&mut normalized);
                        format!("{normalized:?}")
                    } else {
                        format!("{s:?}")
                    }
                }
                Err(_) => "<no-style>".to_string(),
            };
            styles.insert(wid.raw().get(), style);
        }

        let mut scroll: Vec<(u64, u64, bool)> = self
            .scroll_content_roots
            .iter()
            .map(|(s, c, h)| (s.raw().get(), c.raw().get(), *h))
            .collect();
        scroll.sort_unstable();
        let mut natural: Vec<(u64, u64, u32)> = self
            .natural_measure_bodies
            .iter()
            .map(|(owner, body, h)| (owner.raw().get(), body.raw().get(), h.to_bits()))
            .collect();
        natural.sort_unstable();
        let mut structural: Vec<(u64, Vec<u64>)> = self
            .structural_placement_containers
            .iter()
            .map(|(c, kids)| (c.raw().get(), kids.iter().map(|k| k.raw().get()).collect()))
            .collect();
        structural.sort_unstable();

        DualWalkDigest {
            mapping,
            children,
            styles,
            scroll,
            natural,
            structural,
        }
    }

    /// The dual-walk divergence compare: does
    /// THIS (incremental) tree's structural digest differ from `full`'s (the
    /// scratch full-walk tree)? Returns `Some(diff)` describing the FIRST
    /// diverging surface / `WidgetId`, `None` on total agreement. The
    /// transparency invariant: a correct dirty-scoped walk changes only WHICH
    /// nodes reconcile visits, never WHAT connected tree it produces.
    #[cfg(any(test, debug_assertions, feature = "__test-support"))]
    pub(crate) fn dual_walk_divergence(&self, full: &Self) -> Option<String> {
        let a = self.dual_walk_digest();
        let b = full.dual_walk_digest();

        if a.mapping != b.mapping {
            let only_incr: Vec<u64> = a
                .mapping
                .iter()
                .filter(|w| !b.mapping.contains(w))
                .copied()
                .collect();
            let only_full: Vec<u64> = b
                .mapping
                .iter()
                .filter(|w| !a.mapping.contains(w))
                .copied()
                .collect();
            return Some(format!(
                "mapping key set differs — WidgetIds only in the incremental tree: \
                 {only_incr:?}; only in the full tree: {only_full:?}"
            ));
        }
        for (wid, incr_kids) in &a.children {
            let full_kids = b.children.get(wid);
            if full_kids != Some(incr_kids) {
                return Some(format!(
                    "children differ at WidgetId {wid}: incremental={incr_kids:?} \
                     full={full_kids:?}"
                ));
            }
        }
        for (wid, incr_style) in &a.styles {
            let full_style = b.styles.get(wid);
            if full_style != Some(incr_style) {
                return Some(format!(
                    "per-node taffy Style differs at WidgetId {wid}:\n  incremental = \
                     {incr_style}\n  full = {full_style:?}"
                ));
            }
        }
        if a.scroll != b.scroll {
            return Some(format!(
                "scroll_content_roots differ: incremental={:?} full={:?}",
                a.scroll, b.scroll
            ));
        }
        if a.natural != b.natural {
            return Some(format!(
                "natural_measure_bodies differ: incremental={:?} full={:?}",
                a.natural, b.natural
            ));
        }
        if a.structural != b.structural {
            return Some(format!(
                "structural_placement_containers differ: incremental={:?} full={:?}",
                a.structural, b.structural
            ));
        }
        None
    }

    /// The capture-from-bridge style for one widget, with the
    /// size-unpin rule applied.
    ///
    /// Reads the genuine [`taffy::Style`] the live per-container driver
    /// stamped on the authoritative tree for this widget's real id, and:
    /// - if `id == root`: pins `size` to the viewport (size-unpin rule,
    ///   root half — only the root carries a definite size);
    /// - otherwise: strips the bridge's container size-pin
    ///   (`layout_ctx.rs:436-439`) back to `Auto` so the connected solve
    ///   sizes the node, not a frozen pre-measure.
    ///
    /// Fixed-size LEAF styles (`leaf_style_from_constraints`:
    /// `Length(w)×Length(h)`, `flex_grow 0`, `flex_shrink 0`) are
    /// captured verbatim — a genuine-intrinsic leaf's size IS its real
    /// content size, so it is preserved (not unpinned).
    fn captured_style(
        &self,
        id: WidgetId,
        root: WidgetId,
        has_children: bool,
        viewport: Size,
    ) -> taffy::Style {
        // **P4.15.14-a0 — LEAF-reach counter (permanent guard).** The old
        // per-container driver that this arm used to clone a leaf's size from
        // (the `live_node_style` clone / `live_bounds` fallback) was DELETED
        // at P4.15.14-a, so a LEAF (`!has_children && id != root`) reaching
        // here now starts from `Style::default()` → `Auto` → `Size::ZERO`
        // (no size source) — a regression. Every layout-participating leaf
        // carries a first-class `IntrinsicLeaf` / `measure_context` (a0) or
        // `taffy_style_contribution` source and is dispatched BEFORE this `None`/
        // `captured_style` arm (the reconcile's `Some(contrib)` arm + the
        // measure-context skip), so this counter MUST read ZERO across the
        // enumerated leaf set (the `par_p415_intrinsic_leaf_parity` corpus
        // asserts it). Container / structural / root nodes legitimately reach
        // here and are size-unpinned below — they are outside the leaf
        // counter's `!has_children && id != root` predicate.
        // P4.15.14-a — capture-from-bridge RETIRED: start from
        // `Style::default()` (no old-driver `live_tree` clone / `live_bounds`
        // fallback). The size is then governed purely by the driver-
        // independent size-unpin rule below.
        let mut style = taffy::Style::default();

        if self.viewport_root(id, root) {
            // Size-unpin rule, ROOT half: only the root carries a definite
            // size — the viewport (the live driver's tight root constraints).
            style.size = taffy::Size {
                width: taffy::Dimension::length(viewport.width),
                height: taffy::Dimension::length(viewport.height),
            };
        } else if has_children {
            // Size-unpin rule, NON-ROOT half: an `Auto × Auto` container so
            // the connected solve resolves its size from its children. (A
            // childless content leaf placed by a structural parent keeps the
            // default `Auto`; the structural placement overlays a definite
            // `Length` rect on top, so the `Auto` never collapses it.)
            style.size = taffy::Size {
                width: taffy::Dimension::auto(),
                height: taffy::Dimension::auto(),
            };
        }

        style
    }

    /// **The rigid leaf's style** (an `IntrinsicSize::rigid`
    /// answer): a
    /// definite `Length × Length` leaf with `flex_grow 0` + `flex_shrink 0`,
    /// and the viewport when the leaf IS the window root.
    fn rigid_leaf_style(
        &self,
        id: WidgetId,
        root: WidgetId,
        size: Size,
        viewport: Size,
    ) -> taffy::Style {
        if self.viewport_root(id, root) {
            taffy::Style {
                size: taffy::Size {
                    width: taffy::Dimension::length(viewport.width),
                    height: taffy::Dimension::length(viewport.height),
                },
                ..Default::default()
            }
        } else {
            taffy::Style {
                size: taffy::Size {
                    width: taffy::Dimension::length(finitize_length(size.width)),
                    height: taffy::Dimension::length(finitize_length(size.height)),
                },
                flex_grow: 0.0,
                flex_shrink: 0.0,
                ..Default::default()
            }
        }
    }

    /// The persistent flex `taffy::Style` for one widget,
    /// derived from its [`crate::TaffyStyleContribution`] (the per-widget
    /// style source that replaces capture-from-bridge for flex containers,
    /// spacers, and fills).
    ///
    /// Each arm mirrors 1:1 the `taffy::Style` the live per-container
    /// bridge stamps today, so the connected solve reproduces the live
    /// driver's committed geometry (the `par_p415_flex_container_styles_parity`
    /// seam):
    /// - [`FlexContainer`] → `display: Flex` + `flex_direction` + both-axes
    ///   `gap` + `padding` + `align_items` + `justify_content`; SIZE
    ///   governed by the size-unpin rule (root → viewport, non-root →
    ///   `Auto`), exactly as [`Self::captured_style`] unpins a Row/Column
    ///   container node.
    /// - [`FillContainer`] → the same flex-container shape with `Row` dir +
    ///   child-facing `align/justify Start` + padding, but the node KEEPS
    ///   its captured `Length(content-box) + flex_grow 0 + flex_shrink 1`
    ///   GROW-FILL size (NOT unpinned) — that captured size is the FILL's
    ///   pre-measured parent-content-box basis, which `flex_shrink 1`
    ///   resolves to the FILL's flex share, reproducing the live bridge.
    /// - [`GrowSpacer`] → `Length(0,0)` + `flex_grow 1` + `flex_shrink 1`.
    /// - [`FixedSpacer { size }`] → `Length(size, size)` BOTH axes +
    ///   `flex_grow 0` + `flex_shrink 0`.
    ///
    /// [`FlexContainer`]: crate::TaffyStyleContribution::FlexContainer
    /// [`FillContainer`]: crate::TaffyStyleContribution::FillContainer
    /// [`GrowSpacer`]: crate::TaffyStyleContribution::GrowSpacer
    /// [`FixedSpacer { size }`]: crate::TaffyStyleContribution::FixedSpacer
    // The trailing params are per-node reconcile-threading CONTEXT the callers
    // read off the arena (`node_sizing` / `parent_main_axis` /
    // `structural_children_align`) and hand down because this helper has no
    // arena handle — the same positional-threading pattern the whole reconcile
    // path uses (cf. `reconcile` itself). Bundling them into a struct to shave
    // one arg past clippy's threshold would churn every arm/call site for no
    // real clarity, so allow the count here.
    #[allow(clippy::too_many_arguments)]
    fn style_from_contribution(
        &self,
        id: WidgetId,
        root: WidgetId,
        contrib: crate::TaffyStyleContribution,
        viewport: Size,
        // **Phase 6.6 A7** — the per-node declared sizing, sourced at every call
        // site from `arena.get(*id).map(|w| w.layout_style()).unwrap_or_default()`
        // (the SAME read the W1b overlay block performs). Only the
        // `C::ScrollViewport` arm consumes it (it pins a sized ScrollArea's
        // viewport clip box, which the W1b overlay cannot reach — that path is
        // suppressed for the viewport node); every other arm ignores it.
        node_sizing: crate::LayoutStyle,
        // **Phase 6.6 AIRTIGHT** — the MAIN flex axis this node's PARENT lays
        // its children along (`None` ⇒ no flex-line parent). Threaded so the
        // `C::ScrollViewport` / `C::StructuralContainer` arms can scope the
        // `flex_grow` / `flex_shrink` zeroing (and the structural own-size
        // override) to a declaration on the parent's MAIN axis only — a
        // CROSS-axis-only declaration must keep the undeclared main axis's
        // grow-fill (SA-ARM-1 / CSZ-1 / SWEEP-01).
        parent_main_axis: Option<crate::FlexDirection>,
        // The child CROSS-axis `align_items` this node declares
        // ([`crate::Widget::structural_children_align`], `None` ⇒ taffy's
        // `Stretch` default). Consumed ONLY by the `C::StructuralContainer`
        // arm; every other arm ignores it (a `StructuralContainer` whose
        // `structural_placement` reads its children's SOLVED cross extents —
        // `Toolbar` — passes `Some(Center)` so those children stay at intrinsic
        // height for the band-centering placement instead of cross-stretching).
        structural_children_align: Option<crate::AlignItems>,
    ) -> taffy::Style {
        use crate::TaffyStyleContribution as C;
        // ── sizing-ssot-40 (S4) — the per-family `(grow, shrink, align_self)`
        //    base now reads THE one defaults-as-data table. Every arm below
        //    stamps `fam.*` instead of its former inline literal, so a family
        //    policy change is a single-table edit reaching the arena AND the
        //    detached ephemeral path (which reads the same table) in lockstep.
        let fam = family_sizing_defaults(
            Some(&contrib),
            self.viewport_root(id, root),
            SizingPath::Arena,
        );
        match contrib {
            C::FlexContainer {
                axis,
                gap,
                padding,
                align,
                justify,
            } => {
                let size = if self.viewport_root(id, root) {
                    // Size-unpin rule, ROOT half — only the root carries a
                    // definite size (the viewport).
                    taffy::Size {
                        width: taffy::Dimension::length(viewport.width),
                        height: taffy::Dimension::length(viewport.height),
                    }
                } else {
                    // Size-unpin rule, NON-ROOT half — the connected solve
                    // sizes the container from its children.
                    taffy::Size {
                        width: taffy::Dimension::auto(),
                        height: taffy::Dimension::auto(),
                    }
                };
                taffy::Style {
                    display: taffy::Display::Flex,
                    // p5i18n-20 — LOGICAL main-axis reversal. taffy 0.7 has no
                    // native direction support, so the embedder owns the
                    // right-to-left flip: a horizontal `Row` under `Rtl` maps
                    // to `RowReverse` (children lay out right→left, first
                    // logical child → trailing/RIGHT half); `Column` is
                    // direction-INVARIANT (RTL flips only the inline axis).
                    flex_direction: to_taffy_axis_with_direction(axis, self.direction),
                    size,
                    // FIX (Phase 6.6 AIRTIGHT, critic flex-gap-finitize) —
                    // finitize the inter-child gap, the connected-solve twin of
                    // the GRID arm's `finitize_length(column_gap/row_gap)` below.
                    // `Row::gap`/`Column::gap` finitize at the BUILDER boundary,
                    // so this is defense-in-depth (belt-and-suspenders, matching
                    // the grid arm which finitizes despite grid.rs also doing so):
                    // it guarantees the arm cannot stamp a non-finite gap onto the
                    // solve regardless of the contribution's source, closing the
                    // one finitization gap that diverged from the grid path.
                    gap: taffy::Size {
                        width: taffy::LengthPercentage::length(finitize_length(gap)),
                        height: taffy::LengthPercentage::length(finitize_length(gap)),
                    },
                    padding: insets_to_taffy(padding),
                    align_items: Some(to_taffy_align(align)),
                    justify_content: Some(to_taffy_justify(justify)),
                    // ── Cross-fill UNIFY — `align_self` is NOT emitted here. ──
                    //
                    // A `Row`/`Column` opting into cross-axis stretch declares
                    // it like every other node does: `.align_self(Stretch)` (or
                    // `.fill()`), which the generic W1b overlay composes via
                    // `resolve_child_sizing` AFTER this arm returns.
                    // This arm used to carry a SECOND, parallel channel for the
                    // same taffy field — a `cross_fill: bool` on the
                    // contribution, set by a `Row/Column::fill_cross()` builder
                    // — which produced byte-identical geometry to the declared
                    // route and existed only because F2b's flex composition was
                    // (falsely) documented as unwired when P4.15.18-d needed the
                    // capability. `LayoutStyle::align_self` is now the single
                    // channel. Note the overlay is suppressed for a
                    // `structural_child`/`grid_child`, where absolute placement
                    // governs the rect and `align_self` is meaningless anyway.
                    ..Default::default()
                }
            }
            C::FillContainer {
                border,
                padding,
                padding_start,
                padding_end,
                full_bleed_child: _,
                align,
                // A transparent wrapper hugs here; with a child it takes the
                // child's flex-item style (w5-150, `FlexItem`).
                pass_through,
            } => {
                // p5i18n-20 — LOGICAL container padding. The connected solve
                // places a `Container`'s child inside its PADDED content box,
                // so the logical `padding_start`/`padding_end` are resolved to
                // the physical left/right edges against the per-window base
                // direction (under `Ltr` start→left/end→right; under `Rtl`
                // they swap) and ADDED onto the physical `padding` before the
                // taffy conversion. The old per-container `__lay_out_children`
                // driver (where this resolution used to live) was retired by
                // the Taffy migration — the connected tree's padded content
                // box is now the single placement source. The horizontal
                // total is direction-symmetric (only WHICH physical edge gets
                // the start strip flips), so the inner content width is
                // invariant; `0.0`/`0.0` keeps the physical padding
                // byte-identical to the pre-i18n style.
                let padding = openapp_geo::ContentInsets::directed(
                    padding,
                    padding_start,
                    padding_end,
                    self.direction,
                )
                .edges();
                // **P4.15.14-a — FILL size first-class (capture-from-bridge
                // retired).** The old driver stamped the FILL's GROW-FILL leaf
                // size onto the live tree (`Length(content-box) + flex_grow 0
                // + flex_shrink 1`) and this arm cloned it back. With the
                // bridge deleted, the FILL's size is the ADR §(a) size-unpin
                // rule (root → viewport, non-root → `Auto`): the connected
                // solve sizes the container from its child + the flex context
                // its parent assigns. The child-facing FILL policy (Row dir +
                // padding + align/justify Start) is preserved. `flex_grow 1 +
                // flex_shrink 1` expresses the GROW-FILL intent DIRECTLY on the
                // connected tree (absorb the flex share of the parent's main
                // axis, yield proportionally under competition) — the same
                // committed geometry the captured `Length(content-box) +
                // flex_shrink 1` resolved to, now stated rather than read back.
                let size = if self.viewport_root(id, root) {
                    taffy::Size {
                        width: taffy::Dimension::length(viewport.width),
                        height: taffy::Dimension::length(viewport.height),
                    }
                } else {
                    taffy::Size {
                        width: taffy::Dimension::auto(),
                        height: taffy::Dimension::auto(),
                    }
                };
                // ── sizing-ssot-21 (S2) — the `Option<Alignment>` regime
                //    split (R2: implemented EXACTLY ONCE, here). ──────────
                //
                // `None` (the emitter never called `.align()` — a bare
                // `Container` as of -21): the FILL regime. Child-facing
                // `align_items: Stretch` cross-stretches a hug-natural sole
                // child to the (padded) content-box cross extent (a definite
                // child cross `Length` keeps defeating Stretch — the
                // documented taffy law); `justify_content: Start` packs the
                // main axis, where the reconcile loop's sole-child
                // `flex_grow: 1` BASE (`parent_fill_stretches_child`) fills.
                //
                // `Some(a)`: today's anchored-hug behavior BYTE-IDENTICALLY
                // via `fill_align_to_taffy` (`Some(TopLeft)` == the old
                // hardcoded `Start`/`Start`).
                // w5-105b — the anchor reads the direction: the FILL regime packs
                // at the LOGICAL start (the right edge under Rtl; the inner Row is
                // physical), and a logical `Start*`/`End*` resolves against it.
                let (child_align_items, child_justify_content) = match align {
                    None if self.direction.is_rtl() => {
                        (taffy::AlignItems::STRETCH, taffy::JustifyContent::END)
                    }
                    None => (taffy::AlignItems::STRETCH, taffy::JustifyContent::START),
                    Some(a) => fill_align_to_taffy(a, self.direction),
                };
                // ── The transparent wrapper's grow (w5-150). ──
                //
                // A DELIBERATE fill (`pass_through: false` — Container /
                // Form / …) keeps the unconditional FILL-family
                // grow base from the ONE table (`family_sizing_defaults`,
                // sizing-ssot-40): `1.0`.
                //
                // A TRANSPARENT wrapper (`pass_through: true`) hugs: grow 0.
                // That is its style only while it wraps nothing — with a child
                // it takes the child's whole flex-item style, the child styled
                // as if it sat on this wrapper's parent line (`FlexItem`, the
                // contribution pass's closing step).
                taffy::Style {
                    display: taffy::Display::Flex,
                    flex_direction: taffy::FlexDirection::Row,
                    size,
                    // FILL-family grow base — from the ONE table
                    // (`family_sizing_defaults`, sizing-ssot-40): `1.0` — for
                    // a deliberate fill; hug for a transparent wrapper (above).
                    flex_grow: if pass_through { 0.0 } else { fam.grow },
                    flex_shrink: fam.shrink,
                    // ── P4.15.18-d (ruling #22(a)) — FILL family cross-fills
                    //    by DEFAULT (table row: `Stretch` non-root). ──────
                    //
                    // A `Container` is a "fill the
                    // parent-assigned box" widget on BOTH axes (the live
                    // bridge sized it `Length(content_w, content_h)` = the
                    // parent's content box, per
                    // `par_p415_flex_container_styles_parity`'s banner). The
                    // `flex_grow 1` above fills the MAIN axis its flex parent
                    // assigns; `align_self: Stretch` fills the CROSS axis —
                    // mirroring the blessed `IntrinsicFill` non-root arm
                    // (`:1408`). Without it, a NON-root FILL under a
                    // `Start`-aligned flex parent (or a `Row` `Container`
                    // wrapping a `ScrollArea`) collapsed to extent 0 on the
                    // cross axis at the 14-a bridge retirement — the
                    // regression `IntrinsicFill` was spared only because it
                    // already carried `Stretch`. This restores the old-bridge
                    // cross-fill and (with the `ScrollViewport` arm below)
                    // fixes the Container-nested ScrollArea height-0 collapse
                    // (`seam_input_scroll_inside_container`, 18-e gate-1).
                    //
                    // ROOT half: `align_self` is INERT at the window root (no
                    // parent flex line), and the definite `Length × Length`
                    // viewport pin above already governs the root box — so a
                    // ROOT `FillContainer` is BYTE-IDENTICAL to HEAD. The
                    // table emits `None` at root to make that explicit (it is
                    // the same value `..Default::default()` produced before).
                    //
                    // NON-root refinement (sizing-ssot-43): this stamp is the
                    // arm's BASE; the W1b overlay's `resolve_child_sizing`
                    // compose drops it iff the node declares a definite CROSS
                    // extent (stretch can do no work there and would only
                    // degenerate to flex-start, silently defeating a parent's
                    // declared `align_items` — the Sonata-divider bug class).
                    align_self: fam.align_self.map(self_align_to_taffy),
                    border: insets_to_taffy(openapp_geo::ContentInsets::new(border).edges()),
                    padding: insets_to_taffy(padding),
                    // ── `Container::align` ergonomic amendment — child anchor.
                    //    The `Row`-flex FILL places its single child on the
                    //    MAIN axis via `justify_content` (horizontal ← the
                    //    alignment's `ax`) and the CROSS axis via `align_items`
                    //    (vertical ← `ay`), resolved once by
                    //    `fill_align_to_taffy`. Default `TopLeft` yields
                    //    `Start`/`Start` — BYTE-IDENTICAL to the pre-amendment
                    //    hardcode, so every pre-existing FILL node is unchanged.
                    //    `align_self` (the container's OWN cross-fill in ITS
                    //    parent, above) + `flex_grow 1` are unrelated and kept.
                    align_items: Some(child_align_items),
                    justify_content: Some(child_justify_content),
                    ..Default::default()
                }
            }
            C::GrowSpacer => taffy::Style {
                size: taffy::Size {
                    width: taffy::Dimension::length(0.0),
                    height: taffy::Dimension::length(0.0),
                },
                // GrowSpacer table row (`family_sizing_defaults`): 1.0/1.0.
                flex_grow: fam.grow,
                flex_shrink: fam.shrink,
                ..Default::default()
            },
            C::FixedSpacer { size } => taffy::Style {
                // FIX (Phase 6.6 AIRTIGHT, critic flex-gap-finitize) — finitize
                // the spacer extent, defense-in-depth twin of the FlexContainer
                // gap above (a `spacer_of(n)` value reaches the solve here).
                size: taffy::Size {
                    width: taffy::Dimension::length(finitize_length(size)),
                    height: taffy::Dimension::length(finitize_length(size)),
                },
                // FixedSpacer table row (`family_sizing_defaults`): 0.0/0.0.
                flex_grow: fam.grow,
                flex_shrink: fam.shrink,
                ..Default::default()
            },
            C::GridContainer {
                align_items,
                columns,
                rows,
                column_gap,
                row_gap,
                // `placements` is consumed on the CHILD nodes (the
                // reconciler reads the PARENT's contribution to stamp
                // each child's `grid_column` / `grid_row`); the container
                // node itself carries only tracks + gap + justify. Read here
                // only for the Rtl column mirror's track count (w5-105b).
                placements,
            } => {
                // `display: Grid` + the track templates + per-axis gap
                // (`column_gap`/`row_gap`) + the inline-axis Start-pack — 1:1
                // with the bridge's `compute_grid_inner` container style
                // (display from `LayoutCtxExt::grid`, tracks via
                // `grid_track_to_taffy`, per-axis gap via
                // `GridBuilder::column_gap`/`row_gap`, `justify_content: Start` at
                // `layout_ctx.rs:955`). The block axis (`align_content`)
                // is left at the stretch default so `Auto` rows absorb
                // leftover height (the deliberate asymmetry the parity
                // witness pins). SIZE via the ADR §(a) size-unpin rule
                // (root → viewport, non-root → `Auto`), exactly as the
                // bridge container node is unpinned by `captured_style`.
                let size = if self.viewport_root(id, root) {
                    taffy::Size {
                        width: taffy::Dimension::length(viewport.width),
                        height: taffy::Dimension::length(viewport.height),
                    }
                } else {
                    taffy::Size {
                        width: taffy::Dimension::auto(),
                        height: taffy::Dimension::auto(),
                    }
                };
                taffy::Style {
                    display: taffy::Display::Grid,
                    align_items: align_items.map(self_align_to_taffy),
                    size,
                    // **w5-105b family 4** — under Rtl the column template is
                    // mirrored (`grid_directed_columns`) and the tracks pack at
                    // the inline END, so every cell stands at its mirror.
                    grid_template_columns: grid_directed_columns(
                        &columns,
                        &placements,
                        self.direction,
                    )
                    .iter()
                    .map(grid_track_to_taffy)
                    .collect(),
                    grid_template_rows: rows.iter().map(grid_track_to_taffy).collect(),
                    // PER-AXIS gap (the OBSERVABLE STAMP): `column_gap` feeds the
                    // Taffy inline axis (`gap.width`) and `row_gap` the block axis
                    // (`gap.height`), so the connected solve produces a horizontal
                    // inter-cell stride that differs from the vertical one when the
                    // two gaps differ. Mirrors the FlexContainer arm above.
                    //
                    // FIX (grid_gap-4) — finitize each axis gap via
                    // `finitize_length` (the connected-solve twin of the bridge's
                    // FIX-3 `GridBuilder::column_gap`/`row_gap`): a raw `-50` gap
                    // drives the next child's origin BACKWARD (overlap), a `NaN` /
                    // `+Inf` gap makes the origin non-finite — both reach
                    // `bounds_for_test_support` + paint. Flooring here keeps the
                    // adversarial gap out of the connected solve (belt-and-
                    // suspenders with the widget-builder finitize in grid.rs).
                    gap: taffy::Size {
                        width: taffy::LengthPercentage::length(finitize_length(column_gap)),
                        height: taffy::LengthPercentage::length(finitize_length(row_gap)),
                    },
                    justify_content: Some(if self.direction.is_rtl() {
                        taffy::AlignContent::END
                    } else {
                        taffy::AlignContent::START
                    }),
                    ..Default::default()
                }
            }
            C::StructuralContainer {
                own_size,
                // `children` is consumed on the CHILD nodes (the reconciler
                // reads the PARENT's contribution to stamp each child's
                // absolute placement); the container node itself carries
                // only its own size + the relative-positioning context its
                // absolutely-placed children inset against.
                children: _,
            } => {
                // The container's OWN size: a definite override
                // (`DisclosureGroup`'s imperative `HEADER_HEIGHT +
                // rendered_h`) or the ADR §(a) size-unpin rule (root →
                // viewport, non-root → `Auto` for `Sidebar`/`Splitter`,
                // which fill the area their parent assigns). The container
                // is `position: Relative` (taffy default) so its
                // `position: Absolute` children inset against ITS padded
                // content box (here zero padding — the rects are already
                // parent-local).
                // `Measured` never reaches this arm from the reconcile (its own
                // node is styled as a leaf there); a caller that styles one
                // anyway gets the size-unpin rule, as `Auto`.
                let mut size = match own_size.fixed() {
                    Some(s) => taffy::Size {
                        width: taffy::Dimension::length(s.width),
                        height: taffy::Dimension::length(s.height),
                    },
                    None if self.viewport_root(id, root) => taffy::Size {
                        width: taffy::Dimension::length(viewport.width),
                        height: taffy::Dimension::length(viewport.height),
                    },
                    None => taffy::Size {
                        width: taffy::Dimension::auto(),
                        height: taffy::Dimension::auto(),
                    },
                };
                let mut min_size = taffy::Size {
                    width: taffy::LengthPercentageAuto::auto(),
                    height: taffy::LengthPercentageAuto::auto(),
                };
                let mut max_size = taffy::Size {
                    width: taffy::LengthPercentageAuto::auto(),
                    height: taffy::LengthPercentageAuto::auto(),
                };
                // ── SWEEP-01 (Phase 6.6 AIRTIGHT) — honor the declared
                //    `Sizable` size on a StructuralContainer. ────────────────
                // The A6 sweep made every `StructuralContainer` widget (Stack,
                // Sidebar, Splitter, TabPanel, DisclosureGroup, Wizard,
                // Toolbar, FormDialog, DockArea, Splitter) `Sizable`, but the
                // generic W1b overlay that stamps `layout_style()` is SUPPRESSED
                // for this contribution (`layout_overlay_applies == false`,
                // size/placement-authoritative), so the declared width/height/
                // min/max had no consumer and were silently dropped (a
                // Stack-WITH-children filled the viewport instead of honoring
                // `.width(200)`). Mirror the A7 `C::ScrollViewport` rescue: stamp
                // `node_sizing` per axis HERE. An imperative `own_size` pin
                // (DisclosureGroup/Toolbar) WINS over a declared width/height on
                // that axis (the imperative box is authoritative — the post-solve
                // structural pass re-stamps it anyway); the declared min/max
                // always compose. For the `own_size: None` families the declared
                // size is the whole fix. `Auto`/non-finite are filtered by
                // `dim_to_taffy` / `dimension_is_definite_extent`.
                let ls = node_sizing;
                // An imperative `own_size` pins BOTH axes (it is a `Size`), so it
                // is authoritative over a declared width/height; only the
                // `own_size: None` families take the declared-size override.
                let own_pins = own_size.fixed().is_some();
                if !own_pins {
                    if let Some(w) = ls.width.filter(|d| dimension_is_definite_extent(*d)) {
                        size.width = dim_to_taffy(w);
                    }
                    if let Some(h) = ls.height.filter(|d| dimension_is_definite_extent(*d)) {
                        size.height = dim_to_taffy(h);
                    }
                }
                if let Some(min_w) = ls.min_width {
                    min_size.width = compose_min_floor(min_size.width, clamp_to_taffy(min_w));
                }
                if let Some(min_h) = ls.min_height {
                    min_size.height = compose_min_floor(min_size.height, clamp_to_taffy(min_h));
                }
                if let Some(max_w) = ls.max_width {
                    max_size.width = clamp_to_taffy(max_w);
                }
                if let Some(max_h) = ls.max_height {
                    max_size.height = clamp_to_taffy(max_h);
                }
                // ── G11 — FLEX-CHILD OVERRIDE COMPOSITION (the fix). ─────────
                // A `StructuralContainer` (Stack/Sidebar/Splitter/…) is an
                // IN-FLOW node in its parent's flex line, so its declared
                // `.fill()` (`flex_grow 1`/`flex_shrink 1`/`align_self Stretch`)
                // MUST reach the taffy node — otherwise a `stack().fill()` in a
                // `row()` keeps taffy's `flex_grow 0` default and collapses to
                // 0×0 (G11). Before this it dropped the flex entirely: the W1b
                // overlay that would have composed it is SUPPRESSED for this
                // size-authoritative contribution (`layout_overlay_applies ==
                // false`), and SWEEP-01 re-implemented only the SIZE half. Route
                // through the ONE composition point `resolve_child_sizing`
                // (sizing-ssot-40) — the SAME path the overlay routes — so an
                // unset flex field is a no-op (byte-identical: a plain `stack()`
                // keeps `flex_grow 0`, so every existing non-`.fill()` container
                // is unchanged) and a declared `.fill()` grows it.
                //
                // CRITICAL — this arm routes with `Csz1Policy::
                // SkipShrinkableBoundary` (the F1-D exception AS DATA, unlike
                // the overlay / ScrollViewport `Suppress` routes). A
                // `StructuralContainer` that declares a `Length × Length` size via
                // SWEEP-01 must keep taffy's default `flex_shrink 1.0` so it stays
                // SHRINK-CAPABLE: the Phase 7.1 T4-b F1-D boundary-definiteness
                // predicate treats such a box as OUTER-DRIVEN and excludes it from
                // the boundary-split freeze, so it compresses under over-full
                // sibling pressure like an unflagged box
                // (`inv_p71_boundary_shrink_outer_pressure_warm_cold_equal`).
                // Applying the CSZ-1 zeroing here would freeze it uncompressed
                // (warm ≠ cold). Nested structural containers are re-stamped
                // `position: absolute` by the post-solve pass (out of flex flow),
                // so flex on them is inert — DevTools' nested Splitters are
                // untouched.
                let mut style = taffy::Style {
                    size,
                    min_size,
                    max_size,
                    ..Default::default()
                };
                // Family feed-back + unconditional apply — the sizing-ssot-43
                // callsite shape (see the W1b overlay). This arm's family
                // `align_self` is `None` (StructuralContainer table row), so
                // the inert-stretch rule can never fire here and the compose
                // stays declared-over-None, byte-identical.
                let resolved = resolve_child_sizing(
                    FamilySizingDefaults {
                        grow: style.flex_grow,
                        shrink: style.flex_shrink,
                        align_self: style.align_self.map(taffy_to_self_align),
                    },
                    &ls,
                    parent_main_axis,
                    Csz1Policy::SkipShrinkableBoundary,
                );
                style.flex_grow = resolved.grow;
                style.flex_shrink = resolved.shrink;
                style.align_self = resolved.align_self.map(self_align_to_taffy);
                // ── FILL structural container — ZERO the automatic minimum. ──
                // A `.fill()` StructuralContainer (grow > 0) takes its box from
                // the PARENT by declaration; its own placement hook then carves
                // that box into child regions. But on the FIRST solve of fresh
                // topology its children are still IN-FLOW (the post-solve
                // structural pass has not yet re-stamped them `Absolute`), so
                // taffy's `min-size: auto` resolves the CONTENT extent as the
                // automatic minimum — a Splitter whose pane holds a tall
                // measured leaf refuses to shrink below the leaf (the split
                // solved 840 high in a 340 box), the placement pass then pins
                // the pane rects to that stale over-tall box, and the committed
                // panes overflow until an unrelated relayout re-solves (its
                // children NOW Absolute ⇒ content 0 ⇒ the fill share) — the
                // Support-Desk "queue only scrolls after a click" finding. An
                // explicit `Length(0)` min (the `C::IntrinsicFill` + measure
                // compose precedent, `:2340`) kills the automatic minimum so
                // the FIRST solve already compresses the container to its flex
                // share and the placement pass reads the true box. A DECLARED
                // `.min_width()`/`.min_height()` still composes (checked per
                // axis); a non-fill (hug) structural container — Toolbar,
                // DisclosureGroup — keeps its content-driven automatic min.
                if resolved.grow > 0.0 {
                    if ls.min_width.is_none() {
                        style.min_size.width = taffy::LengthPercentageAuto::length(0.0);
                    }
                    if ls.min_height.is_none() {
                        style.min_size.height = taffy::LengthPercentageAuto::length(0.0);
                    }
                }
                // Child CROSS-axis alignment override. `None` (the default for
                // every widget except an opting-in container) leaves taffy's
                // `Stretch` — so a `StructuralContainer`'s in-flow children fill
                // its cross axis BYTE-IDENTICALLY to HEAD. `Some(align)` (only
                // `Toolbar` today) stops the cross-stretch so each in-flow child
                // keeps its intrinsic cross extent; the container's
                // `structural_placement` reads those true per-child extents to
                // center them (a plain `text(...)` label against a taller band).
                // Inert once the children are re-stamped `position: Absolute` by
                // the post-solve pass (align_items governs in-flow items only).
                if let Some(align) = structural_children_align {
                    style.align_items = Some(to_taffy_align(align));
                }
                style
            }
            C::ScrollViewport {
                // `content_id` AND `horizontal` are both consumed in
                // `reconcile` (recording the separate content root + its
                // cross-axis flag); the viewport NODE itself carries only its
                // clip-box size.
                content_id: _,
                horizontal: _,
            } => {
                // **P4.15.10 — the VIEWPORT node (the clip box, ADR §(b)).**
                // The viewport != the content: it FILLS the space its parent
                // allocates (the connected-tree successor to today's
                // `c.constrain(c.max)` return at `scroll.rs:492`), and its
                // inner content is a SEPARATE MaxContent root (recorded in
                // `reconcile`, NOT a flex child of this node). The node carries
                // no children (the content is detached), so no flex layout
                // happens inside it.
                //
                // **P4.15.14-a — viewport FILL size first-class.** The old
                // driver stamped the ScrollArea node's GROW-FILL size onto the
                // live tree and this arm cloned it back; the bridge is deleted,
                // so the viewport's DEFAULT size is the ADR §(a) size-unpin rule
                // (root → viewport, non-root → `Auto`) and `flex_grow 1 +
                // flex_shrink 1` expresses the GROW-FILL intent DIRECTLY — the
                // same committed clip box the captured `Length(content-box) +
                // flex_shrink 1` resolved to.
                //
                // **Phase 6.6 A7 — DECLARED-sizing override (Some-gated).** A
                // sized `ScrollArea` (`scroll_area(c).height(250.0)…`) routes its
                // declared size through `Widget::layout_style()` into
                // `node_sizing` here. The generic W1b overlay STAMP that honors
                // `layout_style()` for most widgets is SUPPRESSED for the
                // `ScrollViewport` contribution (`layout_overlay_applies` is
                // `false`; the viewport is the size-authoritative clip box), so
                // the declared size MUST be honored INSIDE this arm. Per axis
                // when declared we override the viewport node's `style.size`,
                // stamp the `style.min_size` / `style.max_size` clamps, and —
                // CRITICAL — zero `flex_grow`/`flex_shrink` so taffy honors the
                // declared extent instead of growing the item to fill the
                // parent's free MAIN-axis space (the Taffy-0.7.7 fact:
                // `flex_grow: 1.0` + `size.height = Length(250)` solves to the
                // fill height ~440, NOT 250). An UNSET axis leaves the grow-fill
                // selection unchanged → a ScrollArea that declares no size is
                // BYTE-IDENTICAL to pre-A7 (a ROOT/DIRECT ScrollArea declares
                // nothing → unchanged). Every override routes through the
                // finitizing `dim_to_taffy` so a NaN/±Inf/negative declared
                // length cannot reach (and hang) the taffy solve.
                let size = if self.viewport_root(id, root) {
                    taffy::Size {
                        width: taffy::Dimension::length(viewport.width),
                        height: taffy::Dimension::length(viewport.height),
                    }
                } else {
                    taffy::Size {
                        width: taffy::Dimension::auto(),
                        height: taffy::Dimension::auto(),
                    }
                };
                let ls = node_sizing;

                let mut style = taffy::Style {
                    size,
                    // FILL-family grow/shrink base — from the ONE table
                    // (`family_sizing_defaults`, sizing-ssot-40): `1.0/1.0`.
                    flex_grow: fam.grow,
                    flex_shrink: fam.shrink,
                    // ── P4.15.18-d (ruling #22(a)) — viewport cross-fills by
                    //    DEFAULT (table row: `Stretch` non-root). ──────────
                    //
                    // The viewport FILLS the box its parent allocates: the
                    // `flex_grow 1` above fills the MAIN axis;
                    // `align_self: Stretch` fills the CROSS axis. A NON-root
                    // ScrollArea nested in a `Container`/`Row`/`Column`
                    // (`align_items: Start`) otherwise collapsed to extent 0
                    // on the cross axis → never painted → `viewport_size`
                    // never set → offset clamp pinned at 0
                    // (`seam_input_scroll_inside_container`, 18-e gate-1).
                    // Mirrors the blessed `IntrinsicFill` non-root arm
                    // (`:1408`).
                    //
                    // ROOT half: `align_self` is INERT at the window root, and
                    // the definite `Length × Length` viewport pin above
                    // governs the root box — so a ROOT/DIRECT ScrollArea is
                    // BYTE-IDENTICAL to HEAD (the no-direct-change fence
                    // `redx_p415_scrollarea-content-size-write-during-layout`
                    // mounts the area as the window root → stays GREEN
                    // unedited). The table emits `None` at root to make the
                    // byte-identity explicit.
                    align_self: fam.align_self.map(self_align_to_taffy),
                    ..Default::default()
                };

                // A7 — DEFINITE size override (per-axis Some-gated). An unset
                // axis — OR an explicit `Dimension::Auto` (SA-ARM-2: Auto means
                // "defer to the layout engine", semantically identical to
                // declaring nothing) — keeps the grow-fill `Auto` size above so
                // the childless viewport leaf does not collapse to 0. Only a
                // genuine `Px`/`Percent` extent overrides the size.
                if let Some(w) = ls.width.filter(|d| dimension_is_definite_extent(*d)) {
                    style.size.width = dim_to_taffy(w);
                }
                if let Some(h) = ls.height.filter(|d| dimension_is_definite_extent(*d)) {
                    style.size.height = dim_to_taffy(h);
                }

                // A7 — min/max clamps. `min_size` composes through
                // `compose_min_floor` (never weakens a content floor — `Auto`
                // start = "no floor"); `max_size` stamps directly. Taffy clamps
                // the preferred `style.size` by these NATIVELY (preferred-size,
                // NOT min==max), so a `min_height(300)` floors a short declared
                // box UP to 300.
                if let Some(min_w) = ls.min_width {
                    style.min_size.width =
                        compose_min_floor(style.min_size.width, clamp_to_taffy(min_w));
                }
                if let Some(min_h) = ls.min_height {
                    style.min_size.height =
                        compose_min_floor(style.min_size.height, clamp_to_taffy(min_h));
                }
                if let Some(max_w) = ls.max_width {
                    style.max_size.width = clamp_to_taffy(max_w);
                }
                if let Some(max_h) = ls.max_height {
                    style.max_size.height = clamp_to_taffy(max_h);
                }

                // ── FLEX-CHILD COMPOSITION (SA-ARM-1/2 + declared overrides) —
                //    the ONE composition point (`resolve_child_sizing`,
                //    sizing-ssot-40; G11 unify). ────────────────────────────────
                // Compose declared flex OVER the arm's grow-fill DEFAULT (`1.0`
                // above, from the `family_sizing_defaults` table), with the SAME
                // main-axis-aware CSZ-1 zeroing the arm did inline — it fires
                // ONLY on a definite/min declaration of the PARENT's MAIN axis
                // (SA-ARM-1: a cross-axis-only `.height()` in a Row keeps the
                // undeclared main axis's grow-fill; SA-ARM-2: `Auto` is excluded;
                // no flex parent never zeroes). A ScrollArea that declares only a
                // SIZE (`.height(250)`) sets no flex field, so the `1.0` default
                // survives → BYTE-IDENTICAL to the old inline arm. A ScrollArea
                // that declares its OWN flex — `.fill()` (already the default, so
                // a no-op) or `.flex_grow(0)` to opt OUT of grow-fill — has it
                // honored. (Unlike the StructuralContainer arm, the
                // ScrollViewport routes with `Csz1Policy::Suppress` — its
                // viewport clip box is genuinely size-authoritative, not a
                // shrink-capable boundary.)
                // Family feed-back + unconditional apply — the sizing-ssot-43
                // callsite shape (see the W1b overlay): this arm stamped the
                // fill family's `Stretch` above, and a ScrollArea that declares
                // a definite CROSS extent makes it inert, so the resolver must
                // see the stamp to drop it (the viewport then inherits the
                // parent's `align_items`, like the sized-container twin —
                // pinned by `behav_inert_family_stretch_defers_to_parent_align`
                // arm (d)).
                let resolved = resolve_child_sizing(
                    FamilySizingDefaults {
                        grow: style.flex_grow,
                        shrink: style.flex_shrink,
                        align_self: style.align_self.map(taffy_to_self_align),
                    },
                    &ls,
                    parent_main_axis,
                    Csz1Policy::Suppress,
                );
                style.flex_grow = resolved.grow;
                style.flex_shrink = resolved.shrink;
                style.align_self = resolved.align_self.map(self_align_to_taffy);

                style
            }
            C::IntrinsicFill => {
                // **P4.15.14-a0c — Mechanism A FILL variant (ruling #7).** A
                // `c.max`-returning fill leaf (`TextArea`) whose intrinsic IS
                // the parent-assigned box on BOTH axes. The size is a circular
                // dependency on the parent's assignment — unrepresentable as a
                // definite `Length` (the available HEIGHT is invisible to
                // `taffy_style_contribution(&self)`) or a width→`Size` measure context
                // (the D7 fence never hands a proposed HEIGHT). So instead of a
                // frozen extent we express "fill the parent-assigned box on
                // both axes" with flex/stretch style: `flex_grow 1` fills the
                // MAIN axis (absorbs the flex parent's free main extent),
                // `align_self: Stretch` + `Auto` cross size fills the CROSS
                // axis. This reproduces the live `c.max` fill the old driver
                // committed — parity-arbitrated against the live bridge solo
                // (400×300 in a 400×300 Column), flex-row (368×300 beside a
                // 24px spacer + 8px gap), and grid-cell (0×cell_height; the
                // grid arm overlays `apply_grid_child_placement`, so the flex
                // facets are inert and the cell governs the outer rect). The
                // size-unpin rule does NOT apply (a leaf has no children).
                //
                // ── P4.15.17 council-fix1 — `IntrinsicFill` AS THE WINDOW
                // ROOT (size-unpin rule, ROOT half). ──────────────────────
                //
                // An `IntrinsicFill` leaf (a `TextArea`) can be the WINDOW
                // ROOT itself — `WidgetApp::new(Box::new(text_area(..)
                // .build()))`, a single-widget body. The fill style above
                // expresses "fill the parent-assigned box": `flex_grow 1`
                // absorbs the parent flex line's free MAIN extent and
                // `align_self: Stretch` fills the CROSS axis. But the WINDOW
                // ROOT has NO parent flex line — `flex_grow 1` has nothing
                // to absorb (main axis collapses to `flex_basis Length(0)` =
                // 0) and `Stretch` is inert (cross axis stays `Auto` =
                // content = 0). So a root `IntrinsicFill` solved `Auto ×
                // Auto` collapses to a degenerate 0×0 box.
                //
                // Pre-14-a (wave-4) the old per-container driver committed
                // the root at the viewport (`TextArea::layout` returns
                // `c.max`, and the root's `c.max` IS the viewport),
                // regardless of any shadow style. The 14-a bridge retirement
                // (5b949c6d) made the connected solve's commit walk
                // authoritative, but this arm never honored `id == root`, so
                // a `TextArea` window root started committing 0×0 — breaking
                // focus/keyboard routing for a single-leaf body: a MouseDown
                // hit-test against the 0×0 root never lands focus, so a
                // subsequent KeyDown is `Ignored` (the
                // `seam_workspace_widget_signal_repaint::textarea_arrow_caret_move`
                // green→red regression; GREEN at fab4ab88, RED from
                // 5b949c6d).
                //
                // CURE: when the `IntrinsicFill` leaf IS the root, take the
                // ROOT half of the size-unpin rule — pin `size` to the
                // viewport (mirroring the `id == root` arm in
                // `captured_style` and the `FlexContainer` arm above). The
                // root's `c.max` == the viewport, so a viewport-pinned root
                // reproduces the live `c.max` fill exactly (parity: the
                // pre-14-a driver committed the SAME viewport rect). NON-root
                // `IntrinsicFill` leaves keep the `flex_grow`/`Stretch` fill
                // style below, byte-identical to the pre-fix arm.
                if self.viewport_root(id, root) {
                    taffy::Style {
                        size: taffy::Size {
                            width: taffy::Dimension::length(viewport.width),
                            height: taffy::Dimension::length(viewport.height),
                        },
                        ..Default::default()
                    }
                } else {
                    taffy::Style {
                        size: taffy::Size {
                            width: taffy::Dimension::auto(),
                            height: taffy::Dimension::auto(),
                        },
                        // FILL-family table row (`family_sizing_defaults`,
                        // sizing-ssot-40): 1.0/1.0 + non-root `Stretch`.
                        flex_grow: fam.grow,
                        flex_shrink: fam.shrink,
                        flex_basis: taffy::Dimension::length(0.0),
                        align_self: fam.align_self.map(self_align_to_taffy),
                        ..Default::default()
                    }
                }
            }
        }
    }

    /// ONE [`taffy::TaffyTree::compute_layout_with_measure`] on the
    /// connected window root — the exact production solve shape. The
    /// measure closure consults each node's
    /// [`WindowNodeCtx`] (when present); on the fixed-leaf corpus every
    /// leaf has definite `Length` dimensions so the closure is never
    /// consulted (it returns `Size::ZERO`, bit-equivalent to taffy's
    /// measure-less `compute_layout`). Text corpora plug their
    /// width→`Size` contexts into this SAME seam.
    ///
    /// **One solve PER ROOT.** After the window-root
    /// solve, each recorded scroll-content root is solved as its OWN
    /// `compute_layout_with_measure` with a `MaxContent` MAIN-axis
    /// constraint (cross axis = the viewport width; vertical scroll only) so
    /// its `Text` leaves report natural stacked height — the content extent
    /// the live driver writes to `controller.content_size` at
    /// `scroll.rs:987`, re-homed here.
    // P4.15.14-a1 — `solve` now takes the live `arena` so the post-window-
    // solve structural-placement pass can call each structural/overflow
    // container's `Widget::structural_placement` hook (the hook lives on the
    // widget, the connected tree here). The arena is the same topology
    // snapshot source `reconcile` already borrows; the pass reads it only to
    // dispatch the hook (no topology mutation).
    //
    // G13 Card B — `solve` now also takes the per-window `theme` (threaded the
    // same way `arena` is: from the caller's `self.theme.borrow()`), so the
    // scroll-content-root solve can re-measure a no-hook custom `Renderable`
    // content-root leaf via `no_hook_leaf_measure` at the ScrollArea's viewport
    // width — CORRECTING the reconcile-time window-width freeze that otherwise
    // produces a phantom cross-axis scrollbar. The re-measure uses the SAME
    // theme the reconcile measure used, so the two stay consistent.
    /// **The structural self-pin's `own_size` `size` stamp,
    /// per axis.** A `structural_placement` that returns `own_size: Some` pins
    /// the container's `size` so it does not collapse to 0×0 once its children
    /// are re-stamped `position: Absolute` (the Stack self-pin). The
    /// naive stamp is a definite `Length × Length` on BOTH axes — but a definite
    /// size DEFEATS `flex_shrink`, and because the reconcile is dirty-scoped it
    /// PERSISTS on a clean-unvisited container across solves. So a `.fill()`
    /// `Stack` (the consumer's `workspace`, wrapping a `c.max`-reporting paged
    /// `RichDocArea`) froze at its FIRST-solve height: when a sibling
    /// `NotificationBanner` grew post-mount, the `.fill()` editor row could not
    /// shrink, the column overflowed the window, and the band inked over the
    /// footer (GAPS G59 — `workspace_bottom` stuck at 966 instead of 925).
    ///
    /// The pin is only needed on an axis the parent flex line does NOT drive: a
    /// flex-FILLED axis (the MAIN axis when the container `flex_grow`s, the CROSS
    /// axis when it `align_self: Stretch`es — explicitly, or by inheriting the
    /// parent's `Stretch` `align_items`) is re-assigned by flex every solve and
    /// never content-collapses (grow/stretch fills it even with all children
    /// `Absolute`), so we leave that axis `Auto` and let flex redistribute it.
    /// Only a genuinely content-derived axis keeps the definite `Length` pin. On
    /// the SAME solve this is identity (the filled axis flex-resolves back to the
    /// solved box the naive `Length` would have pinned — the existing "for a
    /// flex-assigned Stack the pin is identity" note); across solves it is what
    /// lets the container participate in redistribution.
    ///
    /// The two fill mechanisms are handled DIFFERENTLY, because they occupy
    /// different flex axes:
    ///
    /// - **MAIN axis, `flex_grow > 0`** → stamp `Auto`. `flex_grow` (with the
    ///   reconcile's `basis 0` / zero automatic-minimum for a fill container)
    ///   fills the free main extent every solve and shrinks under overflow via
    ///   `flex_shrink`; an `Auto` main box never collapses (grow fills it even
    ///   with all children `Absolute`).
    /// - **CROSS axis, stretch** → stamp `Percent(1.0)`. The cross axis is NOT
    ///   governed by `flex_shrink` (that shrinks the MAIN axis only), so a
    ///   definite `Length` FREEZES it — the exact G59 defect: the `.fill()`
    ///   `Stack`'s HEIGHT is its cross axis in the row, and a frozen `Length`
    ///   could not follow the row as the column squeezed it. A bare `Auto`
    ///   cross box COLLAPSES to 0 once the children are `Absolute` (stretch does
    ///   not re-inflate an emptied box here). `Percent(1.0)` is the cure: the
    ///   box TRACKS the parent's resolved cross extent every solve (so it
    ///   follows the redistribution) and never collapses (a definite fraction of
    ///   a non-zero parent).
    /// - **Otherwise** (a non-grow main axis, or a non-stretch cross axis) →
    ///   keep the definite `Length` pin: that axis is genuinely content-derived
    ///   and WOULD collapse to 0 once the children go `Absolute`, so the pin is
    ///   load-bearing (the `behav_structural_column_intrinsic_advance` hug
    ///   column advance; the `DisclosureGroup`/`Toolbar` footprint pins).
    ///
    /// **A DEVELOPER-DECLARED definite size is authoritative and
    /// is NEVER freed.** The freeing above is only correct for a SELF-DERIVED
    /// (echoed) pin — the `.fill()` Stack whose `own_size` is just its own stale
    /// solved box. When the developer has EXPLICITLY declared a definite extent
    /// on an axis (`Sizable::width`/`height` → a `Px`/`Percent` `layout_style`,
    /// NOT `Auto`), that declaration is the source of truth and must survive the
    /// flex-axis freeing. A `stack().width(Px(300))` mounted as a stretch
    /// cross-child of a `column()` would otherwise have its 300px overwritten by
    /// `Percent(1.0)` and stretch to the full viewport (the benchmark
    /// regression). So a declared axis keeps the definite `Length` pin
    /// (identical to pre-G59 behavior on that axis) regardless of the flex
    /// mechanism; only an UNDECLARED flex-filled axis is freed. The declared
    /// extent is read from the widget's `layout_style()` (stable across solves —
    /// the DECLARATION, not the taffy node's prior-pass mutated `size`), and the
    /// solve already honored it, so `own.<axis>` already carries the declared
    /// value (`own.width == 300` for the toolbar/stack case).
    ///
    /// Writes ONLY `style.size` (the field
    /// `normalize_own_size_stamped_style` canonicalizes) — keep the two in
    /// lockstep.
    fn own_size_pin_size(
        &self,
        container_node: taffy::NodeId,
        line_item: taffy::NodeId,
        own: Size,
        declared: &crate::LayoutStyle,
    ) -> taffy::Size<taffy::Dimension> {
        let Ok(style) = self.tree.style(container_node) else {
            return taffy::Size {
                width: taffy::Dimension::length(own.width),
                height: taffy::Dimension::length(own.height),
            };
        };
        // w5-118 — a container its structural parent PLACED (re-stamped
        // `position: Absolute` at a rect) takes its box from that placement: it
        // sits on no flex line, so neither `grow` nor `stretch` may free an axis
        // of its pin. The parent's display is no witness here — a structural
        // parent is itself a flex node.
        if style.position == taffy::Position::Absolute {
            return taffy::Size {
                width: taffy::Dimension::length(own.width),
                height: taffy::Dimension::length(own.height),
            };
        }
        // `line_item` is the node on the parent's flex line: the container
        // itself, or the topmost layout-transparent wrapper around it. The
        // wrapper carries the flex-item fields and the wrapped container takes
        // the wrapper's whole box, so `grow` and `stretch` are read there —
        // against the wrapper's own row a hug-height container would pin
        // "all of my parent's height" to a parent that hugs it, and collapse.
        let style = if line_item == container_node {
            style
        } else {
            match self.tree.style(line_item) {
                Ok(item) if item.position != taffy::Position::Absolute => item,
                _ => {
                    return taffy::Size {
                        width: taffy::Dimension::length(own.width),
                        height: taffy::Dimension::length(own.height),
                    };
                }
            }
        };
        let grows = style.flex_grow > 0.0;
        let Some(parent_style) = self
            .tree
            .parent(line_item)
            .and_then(|p| self.tree.style(p).ok().cloned())
        else {
            // No parent (a window-root / detached StructuralContainer): `grow`
            // and `align_self` are INERT with no flex line to drive them, so
            // neither axis is flex-filled. Keep the definite pin on BOTH axes —
            // the `own_size` IS the root's footprint (e.g. a `DisclosureGroup`
            // mounted as the runtime root pins `400 × 32` collapsed; freeing an
            // axis would let it fill the viewport).
            return taffy::Size {
                width: taffy::Dimension::length(own.width),
                height: taffy::Dimension::length(own.height),
            };
        };
        // A non-flex parent (a `Grid`/`Block` container, or a structural parent
        // that re-stamps this child `position: Absolute`) does not drive `grow`
        // / `stretch` either — the child's box comes from that parent's own
        // placement, NOT a flex line. Keep the definite pin on both axes.
        if !matches!(parent_style.display, taffy::Display::Flex) {
            return taffy::Size {
                width: taffy::Dimension::length(own.width),
                height: taffy::Dimension::length(own.height),
            };
        }
        // The parent flex line's MAIN axis: Row(-reverse) ⇒ width, else height.
        let parent_is_row = matches!(
            parent_style.flex_direction,
            taffy::FlexDirection::Row | taffy::FlexDirection::RowReverse
        );
        // The CROSS axis is stretch-filled when the container stretches — its
        // own `align_self: Stretch`, or `align_self: None` inheriting the
        // parent's `align_items` (taffy's `None` default IS `Stretch`).
        let stretches = match style.align_self {
            Some(a) => matches!(a, taffy::AlignItems::STRETCH),
            None => match parent_style.align_items {
                Some(a) => matches!(a, taffy::AlignItems::STRETCH),
                None => true,
            },
        };
        // FT1 (K9) — a developer-DECLARED definite extent on an axis is
        // authoritative and is NEVER freed (only a self-derived / echoed pin
        // participates in the flex-axis freeing). `Auto` is the cascade-reset
        // default ("defer to the layout engine"), NOT a declaration, so it does
        // not spare the axis.
        let width_declared = declared.width.is_some_and(dimension_is_definite_extent);
        let height_declared = declared.height.is_some_and(dimension_is_definite_extent);
        // The MAIN-axis dimension: `Auto` when grow drives it (and the developer
        // did NOT declare it), else the definite pin.
        let main_dim = |extent: f32, declared_axis: bool| {
            if grows && !declared_axis {
                taffy::Dimension::auto()
            } else {
                taffy::Dimension::length(extent)
            }
        };
        // The CROSS-axis dimension: `Percent(1.0)` when stretch drives it (and
        // the developer did NOT declare it) — track the parent, never freeze,
        // never collapse — else the definite pin.
        let cross_dim = |extent: f32, declared_axis: bool| {
            if stretches && !declared_axis {
                taffy::Dimension::percent(1.0)
            } else {
                taffy::Dimension::length(extent)
            }
        };
        if parent_is_row {
            taffy::Size {
                width: main_dim(own.width, width_declared),
                height: cross_dim(own.height, height_declared),
            }
        } else {
            taffy::Size {
                width: cross_dim(own.width, width_declared),
                height: main_dim(own.height, height_declared),
            }
        }
    }

    /// One cached native-body measurement path, shared by the early intrinsic
    /// solve and the final-width validation after structural placement.
    fn measure_natural_bodies(&mut self, arena: &WidgetArena, placed: bool) -> bool {
        if !placed {
            self.natural_body_heights.clear();
        }
        let bodies: Vec<(WidgetId, WidgetId, f32)> = self.natural_measure_bodies.clone();
        self.natural_measure_cache
            .retain(|key, _| bodies.iter().any(|(o, b, _)| (*o, *b) == *key));
        let mut natural_measured = false;
        for (owner, body, recorded_width) in bodies {
            let Some(&body_node) = self.nodes.get(&body) else {
                continue;
            };
            let Ok(saved) = self.tree.style(body_node).cloned() else {
                continue;
            };
            // Hidden/collapsed bodies retain the early intrinsic result. A
            // zero-height placement has no new visible width to validate yet.
            if placed
                && self
                    .tree
                    .layout(body_node)
                    .is_ok_and(|l| l.size.height <= 0.0)
            {
                continue;
            }
            // P4.15.14-a1 — the body's cross-axis is the OWNER group's SOLVED
            // width (the structural placement's `pending_*` width source is
            // retired). Fall back to the recorded width (0.0 ⇒ MaxContent) if
            // the owner has no solved box yet (pre-first-solve).
            let owner_solved_width = self
                .nodes
                .get(&owner)
                .and_then(|&on| self.tree.layout(on).ok())
                .map(|l| l.size.width)
                .filter(|w| *w > 0.0)
                .unwrap_or(recorded_width);
            {
                if let Some(&(width_bits, height)) = self.natural_measure_cache.get(&(owner, body))
                {
                    if width_bits == owner_solved_width.to_bits() {
                        self.natural_body_heights.insert(owner, height);
                        continue;
                    }
                }
            }
            natural_measured = true;
            let mut natural = saved.clone();
            natural.position = taffy::Position::Relative;
            natural.inset = taffy::Rect::auto();
            // w3-32 — a HIDDEN body (a collapsed group's) is measured as it
            // would lay out shown: its natural height is what an open animates to.
            if natural.display == taffy::Display::None {
                natural.display = shown_display(arena, body);
            }
            // AvailableSpace alone is an offer: an Auto flex root may take
            // its max-content width and undercount wrapped paragraph height.
            // Measure at the same definite width its owner actually assigned.
            natural.size = taffy::Size {
                width: if owner_solved_width > 0.0 {
                    taffy::Dimension::length(owner_solved_width)
                } else {
                    taffy::Dimension::auto()
                },
                height: taffy::Dimension::auto(),
            };
            // Structural bodies keep their intrinsic floor in the shared
            // floor cache after their parent's placement clears live minima.
            if let Some(floor) = self.content_floor_mins.get(&body) {
                natural.min_size = taffy::Size {
                    width: natural.min_size.width,
                    height: compose_min_floor(natural.min_size.height, floor.stamped.height),
                };
            }
            let _ = self.tree.set_style(body_node, natural);
            let avail = taffy::Size {
                width: if owner_solved_width > 0.0 {
                    taffy::AvailableSpace::Definite(owner_solved_width)
                } else {
                    taffy::AvailableSpace::MaxContent
                },
                height: taffy::AvailableSpace::MaxContent,
            };
            // P4.15.17 — natural-measure reconcile span. The cap-free
            // `MaxContent` body solve was an INVISIBLE step in the connected
            // solve (the `natural_measure_body` declaration was read through
            // the `Box<dyn Widget>` forward, never traced). With the read now
            // a first-class method, the reconcile its result drives is also
            // surfaced to the event log: one span per (owner, body) carrying
            // the real arena ids + the natural height it re-homes.
            let nm_span = openapp_trace::span_enter!(
                "layout::natural_measure",
                "owner" => owner.raw().get(),
                "body" => body.raw().get(),
            );
            if solve_measured(&mut self.tree, body_node, avail).is_ok() {
                if let Ok(l) = self.tree.layout(body_node) {
                    self.natural_body_heights.insert(owner, l.size.height);
                    self.natural_measure_cache
                        .insert((owner, body), (owner_solved_width.to_bits(), l.size.height));
                }
            }
            openapp_trace::span_exit!(nm_span);
            // Restore the saved style; the structural-placement pass + window
            // re-solve below re-place this node at its animated rect.
            let _ = self.tree.set_style(body_node, saved);
        }
        natural_measured
    }

    /// **Stamp each hugging structural container's CONTENT FLOOR.**
    ///
    /// See the call site in [`Self::solve`] for why a floor and not a
    /// size. One `min_size` stamp per container, composed with whatever is
    /// already there (a caller's declared `.min_width()` still wins when it is
    /// larger), and only on an axis the container does not FILL.
    ///
    /// The measurement un-pins each child to `Relative` with its intrinsic
    /// extent style, solves it as its own `MaxContent` root, and restores the
    /// saved style. The STYLE comes back byte-exact; the child's LAYOUT RECORD
    /// does not — the measuring solve overwrote it (size and location, final
    /// and unrounded) and dirtied the path to its root. Returns how many
    /// children it measured and the taffy ROOT of each — the window root, or a
    /// detached root (a scroll area's content, a layout boundary's interior)
    /// — because every such root must be re-solved before anything reads
    /// `tree.layout(child)` under it.
    ///
    /// A container is re-MEASURED only when its floor can have moved: the
    /// reconcile changed something at or under it
    /// ([`Self::content_floor_touched`]), a container nested inside it moved
    /// its floor earlier in this pass, or it has never been measured. Every
    /// other container re-combines its cached extents — so an idle frame
    /// measures nothing and causes no re-solve.
    fn stamp_content_floors(&mut self, arena: &WidgetArena) -> (usize, HashSet<taffy::NodeId>) {
        let mut measured = 0usize;
        let mut touched_roots: HashSet<taffy::NodeId> = HashSet::new();
        // Every ancestor of a container whose stamp MOVED this pass. The
        // stamp lands after the window solve, so an outer container that was
        // clean at solve start is nonetheless stale once an inner floor moves.
        let mut floor_moved_below: HashSet<taffy::NodeId> = HashSet::new();
        // What the reconcile changed makes structural containers STALE: every
        // one ABOVE a touched node, and a re-wired node ITSELF too (its child
        // list is what its floor is made of).
        // A window with no structural container walks nothing (a cold layout
        // touches every node).
        let touched = std::mem::take(&mut self.content_floor_touched);
        let rewired = std::mem::take(&mut self.content_floor_rewired);
        if !self.structural_placement_containers.is_empty()
            && (!touched.is_empty() || !rewired.is_empty())
        {
            let container_of: HashMap<taffy::NodeId, WidgetId> = self
                .structural_placement_containers
                .iter()
                .filter_map(|(c, _kids)| self.nodes.get(c).map(|&n| (n, *c)))
                .collect();
            let mut seen: HashSet<taffy::NodeId> = HashSet::new();
            let starts: Vec<taffy::NodeId> = touched
                .iter()
                .filter_map(|id| self.nodes.get(id).and_then(|&n| self.tree.parent(n)))
                .chain(rewired.iter().filter_map(|id| self.nodes.get(id).copied()))
                .collect();
            for start in starts {
                let mut at = Some(start);
                while let Some(node) = at {
                    if !seen.insert(node) {
                        break;
                    }
                    if let Some(container) = container_of.get(&node) {
                        self.content_floor_stale.insert(*container);
                    }
                    at = self.tree.parent(node);
                }
            }
        }
        // DEEPEST FIRST. `structural_placement_containers` is built in TOPO
        // order (parents before children), and measuring a parent whose pane
        // is ITSELF an unfloored structural container would read that pane as
        // zero — the outer floor would then be one frame behind the inner one
        // (DevTools' nested Splitters). Reversed, an inner container is
        // floored BEFORE its parent measures it, and because taffy honours
        // `min_size` in a `MaxContent` solve the parent reads the real extent.
        let mut containers: Vec<WidgetId> = self
            .structural_placement_containers
            .iter()
            .map(|(container, _kids)| *container)
            .collect();
        containers.reverse();
        let placed_by: HashMap<taffy::NodeId, usize> = self
            .structural_placement_containers
            .iter()
            .enumerate()
            .filter_map(|(index, (container, _kids))| {
                self.nodes.get(container).map(|&node| (node, index))
            })
            .collect();
        for container in containers {
            let Some(floor_rule) = arena.get(container).and_then(|w| w.content_floor()) else {
                // Undeclared, or not a structural container at all. The roster
                // sweep `behav_22::behav_structural_widget_intrinsic_size`
                // names a production widget that lands here.
                continue;
            };
            let (floor_tree, cross_only) = match floor_rule {
                // The box is the window's, not the parent's — there is nothing
                // for a floor to hold up.
                crate::ContentFloor::WindowRooted { .. } => continue,
                crate::ContentFloor::Tree(node, axes) => {
                    (node, axes == crate::FloorAxes::CrossOnly)
                }
            };
            let axis = floor_tree.axis();
            debug_assert!(
                !cross_only || axis.is_some(),
                "{}: `FloorAxes::CrossOnly` on a floor tree whose root packs along no axis",
                arena.get(container).map_or("?", |w| w.type_name())
            );
            let Some(&container_node) = self.nodes.get(&container) else {
                continue;
            };
            // Hug axes FIRST: a container that fills both axes has nothing to
            // floor, so it is not measured at all.
            let (hugs_w, hugs_h) = self.structural_hug_axes(arena, container_node, &placed_by);
            // `CrossOnly`: the axis the children pack along is the widget's own.
            // The axis is matched at home (geo's per-variant table): a new
            // main axis is a new field here, never a silent fall-through.
            let (hugs_w, hugs_h) = match (cross_only, axis) {
                (true, Some(axis)) => openapp_geo::__private::FlexDirectionTable {
                    row: (false, hugs_h),
                    column: (hugs_w, false),
                }
                .pick(axis),
                _ => (hugs_w, hugs_h),
            };
            let cached = self
                .content_floor_mins
                .get(&container)
                .and_then(|s| s.extents.as_deref())
                .map(|extents| combine_content_floor(extents, &floor_tree));
            let given_moved = self
                .content_floor_mins
                .get(&container)
                .is_some_and(|state| {
                    state.given.iter().any(|(kid, width)| {
                        self.nodes.get(kid).is_some_and(|&node| {
                            (self.given_width(*kid, node) - width).abs() > LEAF_REMEASURE_EPS
                        })
                    })
                });
            let must_measure = (hugs_w || hugs_h)
                && (cached.is_none()
                    || given_moved
                    || self.content_floor_stale.contains(&container)
                    || floor_moved_below.contains(&container_node));

            let mut fresh_extents = None;
            let floor = if must_measure {
                self.content_floor_stale.remove(&container);
                let (extents, given, count) =
                    self.measure_content_floor(arena, container, &mut touched_roots);
                measured += count;
                let floor = combine_content_floor(&extents, &floor_tree);
                fresh_extents = Some((extents, given));
                floor
            } else {
                cached.flatten()
            };
            let Some(floor) = floor else {
                continue;
            };

            // STAMP — hug axes only, composed with what is already there.
            // One span per floored container, so the stamp is visible in the
            // event log rather than hidden inside the solve (the same reason
            // `structural_placement` carries one).
            let cf_span = openapp_trace::span_enter!(
                "layout::content_floor",
                "container" => container.raw().get(),
                "w" => floor.width as u64,
                "h" => floor.height as u64,
                "measured" => u64::from(must_measure),
            );
            let Ok(mut style) = self.tree.style(container_node).cloned() else {
                openapp_trace::span_exit!(cf_span);
                continue;
            };
            // The value to compose ON TOP OF: the container's DECLARED
            // `min_size`, which the reconcile records as the base whenever it
            // changes. Not the LIVE value: that is this pass's own previous
            // stamp (composing on it is a ratchet — `compose_min_floor` takes
            // the larger, so a container whose child SHRANK would keep its old
            // floor forever), and a parent's placement wipes it on every solve
            // (`apply_structural_child_placement` clears `min_size`). Before
            // the first stamp the live value IS the declaration.
            let live = style.min_size;
            let previous = self
                .content_floor_mins
                .get(&container)
                .map(|s| (s.base, s.stamped));
            let base = previous.map_or(live, |(base, _)| base);
            let mut next = base;
            if hugs_w && floor.width > 0.0 {
                next.width =
                    compose_min_floor(base.width, taffy::LengthPercentageAuto::length(floor.width));
            }
            if hugs_h && floor.height > 0.0 {
                next.height = compose_min_floor(
                    base.height,
                    taffy::LengthPercentageAuto::length(floor.height),
                );
            }
            let (extents, given) = match fresh_extents {
                Some((extents, given)) => (Some(extents), given),
                None => self
                    .content_floor_mins
                    .remove(&container)
                    .map_or((None, Vec::new()), |s| (s.extents, s.given)),
            };
            self.content_floor_mins.insert(
                container,
                ContentFloorState {
                    base,
                    stamped: next,
                    extents,
                    given,
                },
            );
            // A container its structural PARENT has placed gets its box from
            // that placement: the placement cleared its `min_size`, and writing
            // the floor back would let it beat the placed rect. Measured: an
            // inner Splitter placed 150 wide re-floored itself to 226 and
            // overlapped its parent's trailing pane. Its floor reaches the
            // parent through the parent's MEASURE instead (see
            // `measure_content_floor`), which is the only reader that needs it.
            let placed_by_parent = style.position == taffy::Position::Absolute
                && self
                    .tree
                    .parent(container_node)
                    .is_some_and(|parent| placed_by.contains_key(&parent));
            if !placed_by_parent
                && (min_length_differs(live.width, next.width)
                    || min_length_differs(live.height, next.height))
            {
                style.min_size = next;
                let _ = self.tree.set_style(container_node, style);
            }
            // Every structural container above this one must re-measure when
            // the floor's VALUE moved — not when a parent's placement merely
            // wiped it and it was written back. Measured: a DisclosureGroup in a
            // Splitter pane was wiped and restored every frame, and the split
            // re-measured (and re-solved) on every idle tick.
            let moved = previous.is_none_or(|(_, stamped)| {
                min_length_differs(stamped.width, next.width)
                    || min_length_differs(stamped.height, next.height)
            });
            if moved {
                // A natural body above this floor must observe its new native
                // extent even when no body declaration itself was revisited.
                self.natural_measure_cache.retain(|(_, body), _| {
                    let Some(&body_node) = self.nodes.get(body) else {
                        return false;
                    };
                    let mut at = Some(container_node);
                    while let Some(node) = at {
                        if node == body_node {
                            return false;
                        }
                        at = self.tree.parent(node);
                    }
                    true
                });
                let mut up = self.tree.parent(container_node);
                while let Some(node) = up {
                    if !floor_moved_below.insert(node) {
                        break;
                    }
                    up = self.tree.parent(node);
                }
            }
            openapp_trace::span_exit!(cf_span);
        }
        (measured, touched_roots)
    }

    /// **Measure one container's contributing children.** Returns
    /// each contributing child's extent, the width the placement GAVE it
    /// (what its height was measured at), and how many children it measured
    /// ON THE LIVE TREE — each one leaves its layout record overwritten, which
    /// is the caller's to repair.
    ///
    /// WIDTH is the child's `MaxContent` width: what its content asks for.
    /// HEIGHT is its height AT THE WIDTH IT IS GIVEN, when that is narrower:
    /// a text that fits on one line at its natural width wraps once a split
    /// carves its pane narrower, and a `MaxContent` height is then one line
    /// short per wrap. Measured: a Splitter floored at 14px over a pane whose
    /// text wrapped to 28px
    /// (`behav_22::…::a_wrapping_pane_floors_its_split_at_its_wrapped_height`).
    /// The taffy root of every measured child is added to `touched_roots`.
    fn measure_content_floor(
        &mut self,
        arena: &WidgetArena,
        container: WidgetId,
        touched_roots: &mut HashSet<taffy::NodeId>,
    ) -> MeasuredFloor {
        let kids = children_of(arena, container);
        let mut measured = 0usize;
        let mut extents: Vec<(WidgetId, Size)> = Vec::with_capacity(kids.len());
        let mut given: Vec<(WidgetId, f32)> = Vec::with_capacity(kids.len());
        for kid in &kids {
            let Some(&kid_node) = self.nodes.get(kid) else {
                continue;
            };
            let Ok(saved) = self.tree.style(kid_node).cloned() else {
                continue;
            };
            // A child that FILLS contributes NO floor. Measuring one in
            // isolation does not report its content — it reports whatever
            // space it was offered, which under `MaxContent` is unbounded and
            // under a definite offer is the offer. Measured: a `ThemeScope`
            // wrapping a `stack().fill()` floored itself at 180px, the fill's
            // share of its parent. A fill takes what it is given; it has no
            // intrinsic size to put under its container.
            if saved.flex_grow > 0.0 {
                continue;
            }
            // The width the placement gave this child, read BEFORE the measure
            // overwrites the record.
            let given_width = self.given_width(*kid, kid_node);
            // Measure with the child's INTRINSIC extent style — the one the
            // reconcile stamped, stashed by [`Self::place_structural_child`]
            // before the placement overwrote it. Reading it off the live node
            // cannot work: the placement clears `size`, `min_size` AND
            // `max_size`, so a no-hook leaf whose extent lives in `min_size`
            // measures 0x0 and floors its container at zero — a second
            // fixpoint under the first
            // (`behav_22::stack_two_children_overlap_at_same_origin`).
            //
            // The stash is ONE path for every kind of child: a no-hook leaf, a
            // leaf with a `measure_context`, and a SUBTREE child whose
            // intrinsic size is a solve of its own interior. With no stash yet
            // (a child not placed this generation) fall back to the child's
            // own declaration.
            let mut natural = saved.clone();
            natural.position = taffy::Position::Relative;
            natural.inset = taffy::Rect::auto();
            // w3-32 — a HIDDEN child still floors its container (a wizard
            // floors itself by all of its pages): measure it as it would lay out
            // shown.
            if natural.display == taffy::Display::None {
                natural.display = shown_display(arena, *kid);
            }
            match self.pre_placement_extents.get(kid) {
                Some((size, min, max, _)) => {
                    natural.size = *size;
                    natural.min_size = *min;
                    natural.max_size = *max;
                }
                None => {
                    let declared = arena.get(*kid).map(|w| w.layout_style());
                    let declared_dim = |d: Option<crate::Dimension>| {
                        d.filter(|d| dimension_is_definite_extent(*d))
                            .map_or(taffy::Dimension::auto(), dim_to_taffy)
                    };
                    natural.size = taffy::Size {
                        width: declared_dim(declared.as_ref().and_then(|d| d.width)),
                        height: declared_dim(declared.as_ref().and_then(|d| d.height)),
                    };
                }
            }
            // A child that is itself a floored structural container brings its
            // CURRENT floor: it was re-floored earlier in this pass (deepest
            // first), while the stash still holds the reconcile's copy from
            // before — and once its parent placed it, its live node carries no
            // floor at all.
            if let Some(state) = self.content_floor_mins.get(kid) {
                natural.min_size = taffy::Size {
                    width: compose_min_floor(natural.min_size.width, state.stamped.width),
                    height: compose_min_floor(natural.min_size.height, state.stamped.height),
                };
            }
            measured += 1;
            let mut root = kid_node;
            while let Some(parent) = self.tree.parent(root) {
                root = parent;
            }
            touched_roots.insert(root);
            if self.tree.set_style(kid_node, natural).is_ok()
                && solve_measured(
                    &mut self.tree,
                    kid_node,
                    taffy::Size {
                        width: taffy::AvailableSpace::MaxContent,
                        height: taffy::AvailableSpace::MaxContent,
                    },
                )
                .is_ok()
            {
                if let Ok(l) = self.tree.layout(kid_node) {
                    let mut extent = Size {
                        width: l.size.width,
                        height: l.size.height,
                    };
                    if given_width.is_finite()
                        && given_width > 0.0
                        && given_width + LEAF_REMEASURE_EPS < extent.width
                        && solve_measured(
                            &mut self.tree,
                            kid_node,
                            taffy::Size {
                                width: taffy::AvailableSpace::Definite(given_width),
                                height: taffy::AvailableSpace::MaxContent,
                            },
                        )
                        .is_ok()
                    {
                        if let Ok(at) = self.tree.layout(kid_node) {
                            extent.height = extent.height.max(at.size.height);
                        }
                    }
                    extents.push((*kid, extent));
                    given.push((*kid, given_width));
                }
            }
            // The style comes back byte-exact. The layout record does NOT —
            // see the re-solve at the call site.
            let _ = self.tree.set_style(kid_node, saved);
        }

        (extents, given, measured)
    }

    /// **The width the placement last GAVE `kid`**: the `size` its
    /// own stamp wrote (the stash's post-placement half), or, before its first
    /// placement, its solved in-flow width. NOT the live record: a reconcile
    /// that revisits the child every frame puts it back in flow before the
    /// floor pass reads it, and its in-flow width then reads as a move.
    /// Measured: a DisclosureGroup pane re-measured, and re-solved twice, on
    /// every idle frame.
    fn given_width(&self, kid: WidgetId, node: taffy::NodeId) -> f32 {
        match self
            .pre_placement_extents
            .get(&kid)
            .map(|e| e.3.width.expand())
        {
            Some(taffy::ExpandedDimension::Length(width)) => width,
            _ => self.tree.layout(node).map_or(0.0, |l| l.size.width),
        }
    }

    /// **__test-support — the measure witness at one root.** Called right
    /// after the solve that is supposed to have repaired every layout record
    /// under `root` (see [`CONTENT_FLOOR_WITNESS`]). Snapshots each node's
    /// final layout, unrounded layout and dirty bit, re-solves `root` FROM
    /// SCRATCH with the same `avail` and the same styles (every node under it
    /// dirtied, so no cache entry survives), and records every node whose
    /// state differs — a record some measure left behind. A no-op unless the
    /// witness is on. Styles are not compared: nothing between the two solves
    /// can change one.
    #[cfg(any(test, feature = "__test-support"))]
    fn witness_root_from_scratch(
        &mut self,
        arena: &WidgetArena,
        root: taffy::NodeId,
        avail: taffy::Size<taffy::AvailableSpace>,
        at: &'static str,
    ) {
        if !CONTENT_FLOOR_WITNESS.with(|w| w.get()) {
            return;
        }
        let mut under = Vec::new();
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            under.push(node);
            if let Ok(kids) = self.tree.children(node) {
                pending.extend(kids);
            }
        }
        let record = |this: &Self, node: taffy::NodeId| {
            (
                this.tree
                    .layout(node)
                    .map(|l| format!("{l:?}"))
                    .unwrap_or_default(),
                format!("{:?}", this.tree.unrounded_layout(node)),
                this.tree.dirty(node).unwrap_or(true),
            )
        };
        let live: Vec<_> = under.iter().map(|&n| record(self, n)).collect();
        for &node in &under {
            let _ = self.tree.mark_dirty(node);
        }
        let _ = solve_measured(&mut self.tree, root, avail);
        let reference: Vec<_> = under.iter().map(|&n| record(self, n)).collect();

        let widget_of: HashMap<taffy::NodeId, WidgetId> =
            self.nodes.iter().map(|(id, &node)| (node, *id)).collect();
        let mut found = Vec::new();
        for ((node, live), want) in under.iter().zip(&live).zip(&reference) {
            let who = match widget_of.get(node) {
                Some(id) => format!("{id:?} {}", arena.get(*id).map_or("?", |w| w.type_name())),
                None => format!("{node:?} (no widget)"),
            };
            if live.0 != want.0 {
                found.push(format!(
                    "[{at}] {who}: layout {} != from scratch {}",
                    live.0, want.0
                ));
            }
            if live.1 != want.1 {
                found.push(format!(
                    "[{at}] {who}: unrounded layout {} != from scratch {}",
                    live.1, want.1
                ));
            }
            if live.2 != want.2 {
                found.push(format!(
                    "[{at}] {who}: dirty {} != from scratch {}",
                    live.2, want.2
                ));
            }
        }
        CONTENT_FLOOR_VIOLATIONS.with(|v| v.borrow_mut().extend(found));
    }

    /// **Place a structural child, stashing the extent style the
    /// placement is about to overwrite.**
    ///
    /// The ONE path every post-solve placement site goes through, so the
    /// content-floor pass has an intrinsic style to measure with for EVERY
    /// kind of child (see [`Self::pre_placement_extents`]). An entry whose
    /// recorded post-placement `size` still matches the live one is this
    /// pass's own work and keeps its stash; anything else is the reconcile
    /// having re-stamped the node, so the stash is refreshed from it.
    fn place_structural_child(
        &mut self,
        arena: &WidgetArena,
        id: WidgetId,
        node: taffy::NodeId,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> bool {
        let Ok(mut style) = self.tree.style(node).cloned() else {
            return false;
        };
        let still_ours = self.pre_placement_extents.get(&id).is_some_and(|e| {
            !min_length_differs(e.3.width, style.size.width)
                && !min_length_differs(e.3.height, style.size.height)
        });
        if !still_ours {
            self.pre_placement_extents
                .insert(id, (style.size, style.min_size, style.max_size, style.size));
        }
        apply_structural_child_placement(&mut style, rect);
        if let Some(entry) = self.pre_placement_extents.get_mut(&id) {
            entry.3 = style.size;
        }
        // Re-stamping identical placement dirties the Taffy ancestors and
        // makes the caller solve the whole window again for every child.
        let mut changed = self.tree.style(node).is_ok_and(|current| *current != style);
        if changed {
            let _ = self.tree.set_style(node, style);
        }
        // w5-118 — the ONE hand-down rule: a placement reaches through every
        // layout-transparent wrapper (a `FillContainer { pass_through: true }`
        // — a reactive branch, a menu-bar group, an attach wrapper) to the node
        // it wraps. The wrapper has no geometry of its own, so its one child
        // takes the placed box too, at the wrapper's origin; a chain of
        // wrappers is followed to its end.
        if let Some(child) = transparent_child(arena, id) {
            if let Some(&child_node) = self.nodes.get(&child) {
                let full = openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::ZERO,
                    size: rect.size,
                };
                // Descendants can change even when their wrapper did not.
                changed |= self.place_structural_child(arena, child, child_node, full);
            }
        }
        changed
    }

    /// **Is a reconcile re-stamp of `node` a change a content-floor
    /// measure reads?**
    ///
    /// After every solve the placement stamps a structurally placed child
    /// `Absolute` at its rect — position, inset, size, min and max — and a
    /// reconcile that revisits the child stamps its in-flow style back. That
    /// ping-pong changes nothing the measure reads: the measure un-pins
    /// position and inset, and takes the extents from the stash, which IS the
    /// reconcile's previous stamp ([`Self::pre_placement_extents`]). So for a
    /// placed child only an extent that differs from the stash, or a
    /// difference in any other field, is a change. Measured: a
    /// `DisclosureGroup` inside a `Splitter` pane was revisited — and read as
    /// changed — on every idle frame. Anything that is not a placed child
    /// changes whenever its style does.
    fn is_floor_input_change(
        &self,
        id: WidgetId,
        node: taffy::NodeId,
        next: &taffy::Style,
    ) -> bool {
        let Some((size, min, max, _)) = self.pre_placement_extents.get(&id) else {
            return true;
        };
        let Ok(live) = self.tree.style(node) else {
            return true;
        };
        if next.size != *size || next.min_size != *min || next.max_size != *max {
            return true;
        }
        let without_placement = |style: &taffy::Style| {
            let mut s = style.clone();
            s.position = taffy::Position::Relative;
            s.inset = taffy::Rect::auto();
            s.size = taffy::Size::auto();
            s.min_size = taffy::Size::auto();
            s.max_size = taffy::Size::auto();
            s
        };
        without_placement(live) != without_placement(next)
    }

    /// **The two axes a structural container HUGS**, as
    /// `(width, height)`: the axes nothing OUTSIDE it determines, so its box
    /// there comes from its content and must be floored by it.
    ///
    /// See [`Self::axis_is_determined`]. Reading one parent's STYLE is not
    /// enough, and the truth table
    /// (`behav_22::…::the_hug_predicate_floors_exactly_the_axes_nothing_outside_determines`)
    /// measured both ways it fails: a container that GROWS inside a parent
    /// that hugs was read as filling and collapsed to zero on its main axis
    /// (the fixpoint again), and one that stretches inside a parent whose
    /// style is `Auto` but whose box its own parent sets was read as hugging
    /// and floored where it should fill (40px in a 20px parent).
    fn structural_hug_axes(
        &self,
        arena: &WidgetArena,
        container_node: taffy::NodeId,
        placed_by: &HashMap<taffy::NodeId, usize>,
    ) -> (bool, bool) {
        (
            !self.axis_is_determined(arena, container_node, true, placed_by),
            !self.axis_is_determined(arena, container_node, false, placed_by),
        )
    }

    /// **Is `node`'s extent on this axis determined from OUTSIDE
    /// it?** (`horizontal`: the width; otherwise the height.)
    ///
    /// * The tree's ROOT is pinned by its solve (the window, a popup, a
    ///   modal's overlay tree): determined. A scroll area's content root is
    ///   pinned to the viewport width when it scrolls vertically; its scroll
    ///   axis is its own.
    /// * A child a STRUCTURAL container places is carved from that
    ///   container's box, so it is determined exactly when the container is —
    ///   unless it declares its own extent (read from the stash, because the
    ///   placement overwrote the live one). `placed_by` maps each structural
    ///   container's node to its index in `structural_placement_containers`.
    /// * A declared `Length` is the node's own; a `Percent` is its parent's.
    /// * Otherwise it is a flex item: its parent's MAIN axis is determined
    ///   for it only if it GROWS and the parent's main extent is itself
    ///   determined; the CROSS axis only if it STRETCHES and the parent's
    ///   cross extent is. A non-flex parent determines nothing.
    fn axis_is_determined(
        &self,
        arena: &WidgetArena,
        node: taffy::NodeId,
        horizontal: bool,
        placed_by: &HashMap<taffy::NodeId, usize>,
    ) -> bool {
        let is_tree_root = self
            .root_widget
            .as_ref()
            .and_then(|rw| self.nodes.get(rw))
            .is_some_and(|&root| root == node);
        if is_tree_root {
            return match self.root_sizing {
                RootSizing::Viewport | RootSizing::Intrinsic => true,
                RootSizing::ScrollContent {
                    horizontal: scrolls_horizontally,
                } => {
                    if horizontal && !scrolls_horizontally {
                        return true;
                    }
                    // Unbounded available space does not erase an explicit
                    // content-root declaration. Read the resolved declaration,
                    // never a structural placement's echoed live size pin.
                    let declared = self
                        .root_widget
                        .and_then(|id| self.resolved_sizing.get(&id));
                    declared.is_some_and(|sizing| {
                        let (size, min, max) = if horizontal {
                            (sizing.width, sizing.min_width, sizing.max_width)
                        } else {
                            (sizing.height, sizing.min_height, sizing.max_height)
                        };
                        size.is_some_and(|size| dim_to_taffy(size).into_option().is_some())
                            || matches!((min.and_then(|v| dim_to_taffy(v).into_option()),
                                         max.and_then(|v| dim_to_taffy(v).into_option())),
                                (Some(a), Some(b)) if a.is_finite() && a == b)
                    })
                }
            };
        }
        if let Some((_, _, scrolls_horizontally)) = self
            .scroll_content_roots
            .iter()
            .find(|(_, content, _)| self.nodes.get(content) == Some(&node))
        {
            return horizontal && !*scrolls_horizontally;
        }
        let Ok(style) = self.tree.style(node) else {
            return false;
        };
        let Some(parent) = self.tree.parent(node) else {
            return false;
        };
        let pick = |size: &taffy::Size<taffy::Dimension>| {
            if horizontal {
                size.width
            } else {
                size.height
            }
        };

        if let Some(&index) = placed_by.get(&parent) {
            // Placed by a structural container. Its own declaration, if any,
            // lives in the stash (the placement overwrote the live `size`);
            // before the first placement the live style is still its own.
            let (_, kids) = &self.structural_placement_containers[index];
            let own = kids
                .iter()
                .find(|kid| self.nodes.get(kid) == Some(&node))
                .and_then(|kid| self.pre_placement_extents.get(kid))
                .map_or(pick(&style.size), |(size, ..)| pick(size));
            return matches!(own.expand(), taffy::ExpandedDimension::Length(_))
                || self.axis_is_determined(arena, parent, horizontal, placed_by);
        }

        // A structural container's live `size` is, after its first
        // placement, its OWN placement's pin (`own_size_pin_size`) — an echo
        // of the very box this predicate decides. Read its DECLARATION.
        // Measured: in the placement's fixed point a Stack's echoed pin read
        // as "determined" and dropped its floor (20 instead of 40).
        let own_size = match placed_by.get(&node) {
            Some(&index) => {
                let id = self.structural_placement_containers[index].0;
                let declared = arena.get(id).map(|w| w.layout_style()).unwrap_or_default();
                let dim = if horizontal {
                    declared.width
                } else {
                    declared.height
                };
                dim.map_or(taffy::Dimension::auto(), dim_to_taffy)
            }
            None => pick(&style.size),
        };
        match own_size.expand() {
            taffy::ExpandedDimension::Length(_) => return true,
            taffy::ExpandedDimension::Percent(_) => {
                return self.axis_is_determined(arena, parent, horizontal, placed_by);
            }
            _ => {}
        }
        let Ok(parent_style) = self.tree.style(parent) else {
            return false;
        };
        if !matches!(parent_style.display, taffy::Display::Flex) {
            return false;
        }
        let parent_is_row = matches!(
            parent_style.flex_direction,
            taffy::FlexDirection::Row | taffy::FlexDirection::RowReverse
        );
        let driven = if parent_is_row == horizontal {
            style.flex_grow > 0.0
        } else {
            match style.align_self {
                Some(a) => matches!(a, taffy::AlignItems::STRETCH),
                // taffy's `None` default IS `Stretch`.
                None => parent_style
                    .align_items
                    .is_none_or(|a| matches!(a, taffy::AlignItems::STRETCH)),
            }
        };
        driven && self.axis_is_determined(arena, parent, horizontal, placed_by)
    }

    /// Solve the connected tree the last reconcile built: the window root, each
    /// scroll-content root, each split boundary's interior, then the structural
    /// placement sweep and its fixed points (the content floor's; the window
    /// pass's placement fixed point; the rounds for the scroll-scoped
    /// containers).
    ///
    /// **The walk invariant.** The reconcile before this solve walked
    /// every shown widget and each hidden subtree's ROOT — never a hidden
    /// interior (`display: None`, nothing under it is solved): N + H per
    /// reconcile, not N + H·M. A hidden interior's shadow nodes stay warm and
    /// its layout dirt is parked. When this solve's placement SHOWS such a root
    /// (a tab / workspace switch flips the fact mid-solve), it records that
    /// ([`Self::take_revealed_mid_solve`]); the runtime then reconciles — now
    /// walking the interior and serving its parked dirt exactly once — and
    /// solves again in the same frame ([`Self::settle_reveals`], one round per
    /// nested level, bounded), so the committed placement and fixed points run
    /// with the interior in the topology, as for a shown subtree. Only WALKED
    /// structural containers are placed ([`Self::walked`]).
    pub(crate) fn solve(&mut self, viewport: Size, arena: &WidgetArena, theme: &ComputedStyle) {
        self.prepare_root_measure(arena, viewport);
        #[cfg(any(test, feature = "__test-support"))]
        LAYOUT_WORK_COUNTS.with(|c| {
            let (solves, measures) = c.get();
            c.set((solves + 1, measures));
        });
        // Window root — Definite × Definite (pinned to the viewport). This
        // first solve gives every container its SOLVED box — the input both
        // the natural-measure pass (the body's cross-axis width) AND the
        // P4.15.14-a1 structural-placement pass (the box each container's
        // child placement is a function of) read post-solve.
        // Placement changes styles, never topology. Compute the recursive
        // solver's stack allowance once for this solve, not once per container.
        let window_stack_budget = self
            .root_widget
            .as_ref()
            .and_then(|id| self.nodes.get(id))
            .and_then(|root| solve_stack_budget(&self.tree, *root).ok());
        let solve_window_root = |this: &mut Self| {
            if let Some(&root) = this.root_widget.as_ref().and_then(|rw| this.nodes.get(rw)) {
                let avail = taffy::Size {
                    width: match this.root_sizing {
                        RootSizing::ScrollContent { horizontal: true } => {
                            taffy::AvailableSpace::MaxContent
                        }
                        _ => taffy::AvailableSpace::Definite(viewport.width),
                    },
                    height: match this.root_sizing {
                        RootSizing::ScrollContent { .. } => taffy::AvailableSpace::MaxContent,
                        RootSizing::Viewport | RootSizing::Intrinsic => {
                            taffy::AvailableSpace::Definite(viewport.height)
                        }
                    },
                };
                if let Some(budget) = window_stack_budget {
                    let _ = solve_measured_with_budget(&mut this.tree, root, avail, budget);
                }
            }
        };
        solve_window_root(self);

        // ── Phase 7.1 T4-b (p7-1-32) — RECORD each live `layout_boundary()`
        //    container's SOLVED box (the analog of the natural-measure /
        //    scroll-content post-window-solve reads). The NEXT reconcile reads
        //    this to pin the boundary's fixed proxy + decide split-eligibility
        //    (the one-pass-lagged bootstrap). Recorded from the OUTER solve: for
        //    a SPLIT boundary this is its fixed-proxy box (unchanged on an
        //    interior edit — the WHERE-not-WHAT invariant); for an UNSPLIT (first
        //    pass / bootstrap) boundary it is its Auto/flex solved box, which is
        //    the size the proxy pins to next pass (byte-identical, §Design-point).
        //    Keyed on the boundary `WidgetId`. A dead boundary's entry is dropped
        //    by the reconcile dead-node sweep. ──────────────────────────────────
        {
            let boundary_ids: Vec<WidgetId> = self
                .nodes
                .keys()
                .copied()
                .filter(|id| arena.get(*id).map(|w| w.layout_boundary()).unwrap_or(false))
                .collect();
            for id in boundary_ids {
                if let Some(&node) = self.nodes.get(&id) {
                    if let Ok(l) = self.tree.layout(node) {
                        self.layout_boundary_solved_sizes.insert(
                            id,
                            Size {
                                width: l.size.width,
                                height: l.size.height,
                            },
                        );
                    }
                }
            }
        }

        let changed_nodes: Vec<taffy::NodeId> = self
            .content_floor_touched
            .iter()
            .chain(self.content_floor_rewired.iter())
            .filter_map(|id| self.nodes.get(id).copied())
            .collect();
        // Invalidate from the reconcile's existing touched set before the
        // floor pass consumes it. Measurement runs after native placement.
        self.natural_measure_cache.retain(|(_, body), _| {
            let Some(&body_node) = self.nodes.get(body) else {
                return false;
            };
            !changed_nodes.iter().any(|&changed| {
                let mut at = Some(changed);
                while let Some(node) = at {
                    if node == body_node {
                        return true;
                    }
                    at = self.tree.parent(node);
                }
                false
            })
        });
        if self.measure_natural_bodies(arena, false) {
            solve_window_root(self);
        }

        // ── w3-12 — CONTENT-FLOOR pass ────────────────────────────────
        // The FOURTH post-window-solve pass. A structural container's
        // children are `position: Absolute` from the second solve on, so its
        // `Auto` size is content-ZERO — and in a HUGGING parent that is a
        // FIXPOINT AT ZERO, because `own_size_pin_size` (G59) frees the
        // container's stretch-inheriting cross axis to `Percent(1.0)` of a
        // parent whose own extent comes from this very child. A `size` pin
        // cannot break it (that is the value being freed); a `min_size` FLOOR
        // can, because it composes with the freeing instead of replacing it.
        //
        // The widget states the RULE (`Widget::content_floor`); this pass does
        // the MEASURING, by the same technique as the natural-measure pass
        // above: temporarily un-pin each child (`Relative`, its intrinsic
        // extent style), solve it as its own `MaxContent` root, read its size,
        // restore the saved style.
        //
        // The floor is stamped ONLY on an axis the container HUGS. Where it
        // FILLS, its parent hands it a box and flooring it would re-create the
        // Support-Desk defect (`9796d7a01`) in the very field whose `Length(0)`
        // cured it — a `.fill()` split holding a tall leaf must compress to its
        // flex share, not to its content.
        //
        // It runs under the SAME one-shot gate as the placement below, because
        // the floor exists only to feed that placement — and measuring without
        // a placement and a re-solve after it is exactly the perturbation this
        // pass must never leave behind (a bare solve neither measures nor
        // stamps).
        // One content-floor STEP: measure what changed, stamp, and repair. It
        // runs here, before the placement, and again at the top of every round
        // of the placement's fixed point below — a child's height is measured
        // at the width the placement GIVES it, and on fresh topology that width
        // exists only after the first placement.
        let floor_step = |this: &mut Self, at: &'static str, witness_always: bool| {
            let stage = openapp_trace::span_enter!("layout::floor_scan");
            let (measured, touched_roots) = this.stamp_content_floors(arena);
            openapp_trace::span_exit!(stage);
            #[cfg(any(test, feature = "__test-support"))]
            CONTENT_FLOOR_COUNTS.with(|c| {
                let (m, r) = c.get();
                c.set((m + measured as u64, r));
            });
            // REPAIR. Measuring a child on the live tree overwrote its LAYOUT
            // RECORD — size and location, final and unrounded — and the
            // placement below reads `tree.layout(child)` as that child's solved
            // size, so without this solve it carves the MEASURE's box (two
            // 40x40 / 20x20 children committed 0x0). The styles came back
            // byte-exact, so one window solve rewrites exactly the records the
            // measure touched and lands the new floors in THIS pass. It runs
            // only when something was measured — never on an idle frame.
            //
            // Repair this owned root before its structural placement reads the
            // measured records. Separate ScrollContent owners run this same body
            // in their own persistent tree; the runtime schedules them after
            // publishing the parent's viewport. A layout-boundary split interior
            // cannot hold a structural container (the D123 fence un-splits it).
            // The witness checks every root.
            let window_root = this
                .root_widget
                .as_ref()
                .and_then(|rw| this.nodes.get(rw))
                .copied();
            debug_assert!(
                touched_roots.iter().all(|root| {
                    Some(*root) == window_root
                        || this
                            .scroll_content_roots
                            .iter()
                            .any(|(_, content, _)| this.nodes.get(content) == Some(root))
                }),
                "the content-floor pass measured under a root that is neither the \
                 window root nor a scroll area's content, and nothing re-solves it before \
                 the placement reads it"
            );
            let resolved = window_root.is_some_and(|root| touched_roots.contains(&root));
            if resolved {
                let resolve_span = openapp_trace::span_enter!(
                    "layout::content_floor_resolve",
                    "measured" => measured as u64,
                );
                solve_window_root(this);
                openapp_trace::span_exit!(resolve_span);
                #[cfg(any(test, feature = "__test-support"))]
                CONTENT_FLOOR_COUNTS.with(|c| {
                    let (m, r) = c.get();
                    c.set((m, r + 1));
                });
            }
            // The witness reads the tree where the step LEAVES it. In the
            // placement's fixed point that is only meaningful after the step
            // re-solved: otherwise the round's own placement stamps are still
            // pending, by design, for the round's own re-solve.
            #[cfg(any(test, feature = "__test-support"))]
            if let Some(&root) = this
                .root_widget
                .as_ref()
                .and_then(|rw| this.nodes.get(rw))
                .filter(|_| witness_always || resolved)
            {
                let avail = taffy::Size {
                    width: taffy::AvailableSpace::Definite(viewport.width),
                    height: taffy::AvailableSpace::Definite(viewport.height),
                };
                this.witness_root_from_scratch(arena, root, avail, at);
            }
            #[cfg(not(any(test, feature = "__test-support")))]
            let _ = (at, witness_always, resolved);
        };
        if self.structural_placement_pending {
            floor_step(self, "window root after the content-floor pass", true);
        }

        // ── P4.15.14-a1 — structural-placement pass (ruling #8) ────────
        // The THIRD post-window-solve pass, joining the natural-measure +
        // scroll-content-root passes. Each structural / overflow container's
        // child placement is a function of the box the solve assigns it
        // (`Sidebar` content width clamps it; `Splitter` regions split it;
        // `DisclosureGroup`'s body spans it; `Toolbar`'s overflow membership
        // depends on whether the children fit it). That box is known only NOW
        // (after the window-root solve), so we read each container's SOLVED
        // size + its children's solved sizes, call `structural_placement`,
        // re-stamp the returned child rects (Absolute + Length — the SAME
        // shape the reconcile's `StructuralContainer` arm produces, via
        // `apply_structural_child_placement`) + the optional own size, so the
        // children's committed bounds reflect the just-computed placement
        // WITHIN this pass (no frame lag). This is the driver-independent
        // substrate: the placement comes from the SOLVED box, not the old
        // driver's `parent_size`-staged `pending_*` channel — proven by the
        // `structural_pending_read_count` counter reading ZERO (a container
        // that supplies the hook is NOT sourcing from the stage). 14-a deletes
        // the now-unread producer.
        //
        // Nested containers must read their parent's newly solved placement.
        // The scheduler below preserves that dependency while batching
        // independent fixed-size branches at the same tree depth.
        // The one-shot gate: run the structural-placement re-stamp only when
        // a reconcile armed it (consume it here). A bare `solve` (the P4.15.9
        // negative-control path) leaves the gate disarmed, so a corruption
        // applied between reconcile and bare-solve survives — the substrate
        // does NOT silently heal it. Production reconciles every pass, so the
        // gate is always armed on the authoritative path.
        let run_structural_pass = self.structural_placement_pending;
        self.structural_placement_pending = false;
        let containers: Vec<(WidgetId, Vec<WidgetId>)> = if run_structural_pass {
            // w5-75 — only containers this round walked (see `Self::walked`).
            self.structural_placement_containers
                .iter()
                .filter(|(container, _)| self.walked.contains(container))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        // This tree contains only the structural containers owned by this root.
        // ScrollContent children are topology cuts with their own RootLayout;
        // the runtime schedules each through this same placement/fixed-point
        // body using its published parent viewport. No second scroll-scoped
        // placement pass runs over these containers.
        // Fixed-point bookkeeping — the `own_solved_size` each container's
        // placement was LAST computed from (recorded only when the hook
        // returned `Some`). Read by the convergence rounds below.
        let mut placed_from_size: HashMap<WidgetId, Size> = HashMap::new();
        // Visit independent branches by depth. A pinned absolute container's
        // child placement cannot change its siblings' allocation; defer that
        // solve until the next depth reads the newly placed descendants.
        // Unpinned containers and own-style changes keep the immediate solve.
        let mut levels = HashMap::new();
        let mut pending = self
            .root_widget
            .as_ref()
            .filter(|_| containers.len() > 1)
            .and_then(|id| self.nodes.get(id))
            .map(|node| vec![(*node, 0usize)])
            .unwrap_or_default();
        while let Some((node, depth)) = pending.pop() {
            levels.insert(node, depth);
            if let Ok(children) = self.tree.children(node) {
                pending.extend(children.into_iter().map(|child| (child, depth + 1)));
            }
        }
        let mut scheduled: Vec<_> = containers
            .iter()
            .map(|entry| {
                let depth = self
                    .nodes
                    .get(&entry.0)
                    .and_then(|node| levels.get(node))
                    .copied()
                    .unwrap_or(usize::MAX);
                (depth, entry)
            })
            .collect();
        scheduled.sort_by_key(|(depth, _)| *depth);
        let mut pending_depth = None;
        for (depth, (container_id, child_ids)) in scheduled {
            if pending_depth.is_some_and(|previous| previous != depth) {
                solve_window_root(self);
                pending_depth = None;
            }
            let node = self.nodes.get(container_id).copied();
            let before = node.and_then(|node| self.tree.style(node).ok()).cloned();
            let restamped = self.place_structural_container(
                arena,
                container_id,
                child_ids,
                &mut placed_from_size,
                true,
                theme,
            );
            if !restamped {
                continue;
            }
            let isolated = before.as_ref().is_some_and(|style| {
                style.position == taffy::Position::Absolute
                    && style.size.width.into_option().is_some()
                    && style.size.height.into_option().is_some()
                    && node.and_then(|node| self.tree.style(node).ok()) == Some(style)
            });
            if isolated {
                pending_depth = Some(depth);
            } else {
                solve_window_root(self);
                pending_depth = None;
            }
        }
        if pending_depth.is_some() {
            solve_window_root(self);
        }

        // ── Structural-placement FIXED POINT (bounded) ─────────────────────
        // The absolute child pins DO feed back into the flex sizing of the
        // CONTAINER ITSELF: pinning a container's children `Absolute` takes
        // them out of flow, so its `flex_basis: Auto` content extent and its
        // automatic minimum both drop — on the FIRST solve of freshly-swapped
        // topology (children still in-flow, no prior-pass pins) a `.fill()`
        // Splitter holding a tall measured pane solves CONTENT-tall (840 in a
        // 340 box), the placement above carves THAT stale box into pane rects,
        // and the trailing re-solve then corrects the container's own box
        // (282) while the pane pins keep the stale 840-high rects — committed
        // panes overflow their split until an unrelated relayout re-places
        // them (the Support-Desk "queue only scrolls after a click" finding).
        // Cure: after the trailing re-solve, RE-PLACE every container whose
        // solved box moved off the box its placement was computed from, then
        // re-solve; iterate to the fixed point (bounded — each round is one
        // placement sweep + one window solve; 2 rounds close the one-level
        // feedback, the bound guards a pathological oscillator).
        let window_containers: Vec<_> = containers.to_vec();
        self.converge_structural_placement(
            &window_containers,
            |(id, _)| *id,
            &mut placed_from_size,
            |this| {
                if run_structural_pass {
                    floor_step(
                        this,
                        "window root after a content-floor fixed-point round",
                        false,
                    );
                }
            },
            |this, diverged, placed_from| {
                let mut restamped = false;
                for (id, children) in diverged.iter().copied() {
                    restamped |= this.place_structural_container(
                        arena,
                        id,
                        children,
                        placed_from,
                        false,
                        theme,
                    );
                }
                if restamped {
                    solve_window_root(this);
                }
                restamped
            },
        );

        // Validate visible bodies at the widths their native placement assigned.
        // The early result still sizes collapsed bodies without opening them.
        if self.measure_natural_bodies(arena, true) {
            solve_window_root(self);
        }

        // ── Phase 7.1 T4-b (p7-1-32) — (4c) SEPARATE SOLVE per boundary root
        //    (ENTRIES.md T4 mechanism (b); ruling R4 option (i)). Mirrors the
        //    scroll-content-root solve loop above ─────────────────────────────
        //
        // After the window-root solve determined each boundary's OWN box (the
        // fixed proxy for a split boundary), solve each boundary's DETACHED
        // interior as its own `compute_layout_with_measure(inner_root, avail)`
        // root — where `inner_root` is the INTERNAL taffy node minted in
        // `reconcile` (NOT a `WidgetId`) and `avail` = the boundary's solved box
        // (Definite×Definite, since the outer solve determined it; NOT scroll's
        // `MaxContent` overflow semantics). Reuse the SAME `measure_node` closure
        // so interior content-sized leaves measure identically to the connected
        // solve. Guard each iteration like scroll's `else { continue }` (the (c)
        // fallback: an inner root absent from the tree is skipped). The interior
        // absolute rects are re-homed by `absolute_rects*` (4d).
        let boundary_roots: Vec<(WidgetId, taffy::NodeId)> = self.layout_boundary_roots.clone();
        for (boundary_id, inner_root) in boundary_roots {
            let Some(&boundary_node) = self.nodes.get(&boundary_id) else {
                continue;
            };
            // Read the boundary's OUTER-solved box in a TIGHT scope so the
            // `&Layout` borrow of `self.tree` is dropped before the `set_style`
            // mutable borrow below (`solved` copies the values out).
            let solved = {
                let Ok(bl) = self.tree.layout(boundary_node) else {
                    continue;
                };
                // Skip a non-finite / zero boundary box before the inner solve
                // (defensive-trio (c): degrade to no interior solve rather than
                // feed taffy a degenerate available space — the interior keeps
                // its prior rects, correct-but-slow).
                if !(bl.size.width.is_finite() && bl.size.height.is_finite()) {
                    continue;
                }
                Size {
                    width: bl.size.width,
                    height: bl.size.height,
                }
            };
            // ── Phase 7.1 T4-b F1-G (fix-tail round 6) — STYLE the inner root
            //    with the boundary's OWN container context (council block F1-G,
            //    orchestrator ruling BINDING) ───────────────────────────────────
            //
            // The inner root was minted `taffy::Style::default()` (flex `Row`,
            // gap `0`, padding `0`, `align_items` Stretch) and, pre-F1-G, was
            // NEVER re-styled — so this detached interior solve ran WITHOUT the
            // boundary's `flex_direction` / `gap` / `padding` / `align_items` /
            // `justify_content` (and a `GridContainer` boundary's whole grid
            // template), scrambling every padded / gapped / multi-child / grid
            // boundary the pass the split engaged (the connected solve places its
            // children under the boundary's REAL container style; the split
            // placed them under taffy defaults). Derive the inner-root style from
            // the boundary's OWN final resolved outer style — the proxy node's
            // style HERE carries the full container context: the `captured_style`
            // `FlexContainer`/`GridContainer` arm stamped `display`/
            // `flex_direction`/`gap`/`padding`/`align_items`/`justify_content`/
            // grid template, the W1b overlay any margin, and the (4b) F1-C pin
            // preserved ALL of it (it only zeroed `flex_grow`/`flex_shrink` and
            // stamped the fresh `Length × Length` `size`). `boundary_inner_root_style`
            // COPIES that whole style (so the grid template + any future style
            // field ride along) then resets the OUTER-FACING fields + sets `size`
            // to THIS-pass's solved box (flip-correct: it reads `bl.size`, not the
            // one-pass-lagged recorded proxy, so a definite→different-definite
            // flip re-extents the interior the SAME pass the outer box re-places).
            //
            // ── EQUIVALENCE SWEEP (mandatory, F1-G-class closure) — every INPUT
            //    the detached interior solve consumes, and the mechanism that
            //    guarantees it MATCHES the connected solve ─────────────────────
            //   • root STYLE: `boundary_inner_root_style(outer, solved)` copies the
            //     boundary's full resolved container style (interior-context fields
            //     kept verbatim: `display`/`flex_direction`/`flex_wrap`/`gap`/
            //     `padding`/`border`/`align_items`/`justify_items`/`align_content`/
            //     `justify_content`/`text_align`/`box_sizing`/`overflow`/
            //     `scrollbar_width`/grid template+auto+flow) and neutralizes ONLY
            //     the parent-only fields (`position`/`inset`/`margin`/`flex_*`/
            //     `align_self`/`justify_self`/`aspect_ratio`/`grid_row`/
            //     `grid_column`/min+max). The connected solve places children under
            //     that SAME container style on the boundary NODE — witness (a)/(b)/(c)
            //     (multi-child flex-Column gap+padding, justify End/SpaceBetween,
            //     GridContainer template) + the (b) dual-walk reference prove the
            //     interior rects now bit-match.
            //   • root SIZE / available_space: `size = Length(solved)` +
            //     `avail = Definite(solved)`, both = `bl.size` = the boundary's
            //     THIS-pass OUTER-solved box. The connected boundary node solves
            //     to that same box (F1-C: the split boundary is definite this pass,
            //     so its outer box is its clamped `Length × Length`), and its
            //     content box (size − padding) drives child distribution
            //     identically. Non-finite box ⇒ skipped above ((c) fallback).
            //   • children EDGES: `reconcile`'s idempotent `set_children(inner_root,
            //     child_nodes)` re-parents the boundary's live child taffy nodes in
            //     DECLARATION ORDER (the same order the connected wiring gives the
            //     boundary node); a scroll-content child stays its own root in BOTH
            //     paths (the two detaches compose).
            //   • node MEASURE contexts: the SAME `measure_node` closure is passed
            //     here and to the window-root/scroll-content solves, so an interior
            //     content-sized leaf (`Text`, `IntrinsicLeaf`) measures byte-
            //     identically to the connected solve at the same proposed extent.
            //   • ROUNDING (corrected — F1-F-era prose wrongly claimed taffy's
            //     `round_layout_nodes` runs per root): taffy layout rounding is
            //     DISABLED on this tree (`ShadowTree::new` calls
            //     `tree.disable_rounding()`, shadow.rs:418-433 — the P4.15.13
            //     unrounded-commit contract), so NO per-root rounding runs at all.
            //     The real mechanism is STRONGER: the inner root solves at a
            //     definite `Length × Length` box equal to the boundary's committed
            //     box and emits BIT-EXACT unrounded child offsets, which the re-home
            //     ((4d)) composes with the boundary's (also unrounded) outer origin
            //     by plain `f32` addition — the connected solve emits the identical
            //     unrounded child offsets under the same definite container box and
            //     composes them the same way, so the two are `f32::to_bits`-equal by
            //     construction (no rounding-mode divergence is even possible). (The
            //     warm/cold `to_bits` gates confirm the bit-exact composition.)
            //   • (4d) RE-HOME COMPOSITION + PASS ORDERING (D123): the interior's
            //     absolute rects are composed by the (4d) re-home walk
            //     (`absolute_rects*`), which runs AFTER the scroll-content re-home
            //     and the pre-solve structural-placement pass. Those shared passes
            //     are NOT re-ordered for the boundary path (re-ordering them in a
            //     fix-tail would risk the non-boundary trees); instead the D123
            //     interior-composition FENCE makes the hazardous compositions
            //     UNREPRESENTABLE — a boundary whose interior holds a scroll root
            //     (D2: the scroll re-home would anchor it at the window origin), a
            //     structural container (D3: the pre-solve pass would stamp stale
            //     detached-tree rects), or a nested flagged boundary (D1: a
            //     staggered mint order would strand the inner interior) is FENCED
            //     OUT of the split (stays T4-a cascade-stop), so its interior never
            //     detaches and the ordering never bites. Every boundary that DOES
            //     reach this (4c) solve has a composition-simple interior (plain
            //     flow/flex/grid leaves + containers), for which the re-home is a
            //     pure origin-offset compose that bit-matches the connected solve.
            //   • CHANGE-GUARD: `set_style` only when the derived style differs, so
            //     a steady-state split pass is a taffy cache-hit — the inner root is
            //     parentless in the outer tree, so even when it DOES fire the
            //     `mark_dirty` stops at the inner root and never reaches the outer
            //     spy (perf_p71_t4b's zero-outer-resolve payoff survives).
            if let Ok(outer) = self.tree.style(boundary_node).cloned() {
                let inner_style = boundary_inner_root_style(&outer, solved);
                let inner_changed = self
                    .tree
                    .style(inner_root)
                    .map(|s| *s != inner_style)
                    .unwrap_or(true);
                if inner_changed {
                    let _ = self.tree.set_style(inner_root, inner_style);
                }
            }
            let avail = taffy::Size {
                width: taffy::AvailableSpace::Definite(solved.width),
                height: taffy::AvailableSpace::Definite(solved.height),
            };
            let _ = solve_measured(&mut self.tree, inner_root, avail);
            #[cfg(any(test, feature = "__test-support"))]
            self.witness_root_from_scratch(arena, inner_root, avail, "layout boundary interior");
        }
    }

    /// phase7.3-popup-arena-migration — measure the detached content root's
    /// INTRINSIC size (its natural content extent), clamped to `max`.
    ///
    /// A single `MaxContent × MaxContent` [`compute_layout_with_measure`] on
    /// the reconciled root, so an `Auto` / `Percent` / `flex-grow` root
    /// SHRINKS to its content sum instead of FILLING the solve viewport. The
    /// overlay pass MUST size an anchored popup to THIS, not to
    /// [`Self::solve`]'s window-root box: `solve` pins the root to
    /// `Definite(viewport)`, which forces a fill-declaring content root to the
    /// whole viewport — so `resolve_anchor(.., popup_size == viewport, ..)`
    /// overflows and `clamp_to_viewport` pins EVERY anchored popup (menu /
    /// dropdown / context-menu / picker / overflow) to the window origin.
    ///
    /// Call AFTER [`Self::reconcile`] and BEFORE [`Self::solve`]; then re-solve
    /// pinned to the returned intrinsic size so the descendant rects the
    /// overlay commits are laid out within the natural box.
    ///
    /// [`compute_layout_with_measure`]: taffy::TaffyTree::compute_layout_with_measure
    pub(crate) fn measure_root_intrinsic(&mut self, max: Size) -> Size {
        let Some(&root) = self.root_widget.as_ref().and_then(|rw| self.nodes.get(rw)) else {
            return Size::default();
        };
        // The reconcile stamps the SHADOW ROOT with a window-FILL style (the
        // window body fills the viewport), so a bare `MaxContent` solve of the
        // root still reports the solve viewport, NOT the content's intrinsic
        // size. UN-PIN the root exactly as `solve`'s natural-measure-body pass
        // un-pins a body: `Relative` position, `auto` inset, `Auto × Auto`
        // (+ `Auto` min so a `Percent`/viewport min cannot re-inflate), so the
        // root shrinks to its content sum under `MaxContent`. RESTORE the saved
        // style before returning; the caller pins the root to the (now
        // intrinsic) popup box with `pin_root` before its `solve`.
        let Ok(saved) = self.tree.style(root).cloned() else {
            return Size::default();
        };
        let mut natural = saved.clone();
        natural.position = taffy::Position::Relative;
        natural.inset = taffy::Rect::auto();
        natural.size = taffy::Size {
            width: taffy::Dimension::auto(),
            height: taffy::Dimension::auto(),
        };
        natural.min_size = taffy::Size {
            width: taffy::LengthPercentageAuto::auto(),
            height: taffy::LengthPercentageAuto::auto(),
        };
        natural.flex_grow = 0.0;
        // A rigid intrinsic leaf has no Taffy children or measure callback:
        // its declared size IS its natural size. Reconcile pinned the window
        // root over that size; restoring Auto would erase the declaration and
        // falsely report zero, including for a non-empty leaf. The reconcile
        // recorded the root's rigid answer when it read it.
        if let Some(id) = self.root_widget {
            if let Some((_, size)) = self.rigid_root.filter(|(rigid, _)| *rigid == id) {
                natural.size = taffy::Size {
                    width: taffy::Dimension::length(finitize_length(size.width)),
                    height: taffy::Dimension::length(finitize_length(size.height)),
                };
            }
        }
        // w3-33 — un-pin only the reconcile's window-FILL stamp. A definite
        // extent the root widget DECLARES (its own `width` / `height`) is its
        // intrinsic size on that axis: a popup whose content pins its box (the
        // command palette's body, `PALETTE_WIDTH × intrinsic_height`) must not
        // shrink to its in-flow children.
        if let Some(declared) = self
            .root_widget
            .and_then(|rw| self.resolved_sizing.get(&rw))
        {
            let definite = |d: Option<openapp_style::Dimension>| {
                d.and_then(openapp_style::Dimension::px)
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .map(taffy::Dimension::length)
            };
            if let Some(w) = definite(declared.width) {
                natural.size.width = w;
            }
            if let Some(h) = definite(declared.height) {
                natural.size.height = h;
            }
        }
        let _ = self.tree.set_style(root, natural);
        let avail = taffy::Size {
            width: taffy::AvailableSpace::MaxContent,
            height: taffy::AvailableSpace::MaxContent,
        };
        let solved = if solve_measured(&mut self.tree, root, avail).is_ok() {
            self.tree
                .layout(root)
                .map(|l| Size {
                    width: l.size.width,
                    height: l.size.height,
                })
                .unwrap_or_default()
        } else {
            Size::default()
        };
        // Restore the reconcile-stamped style; the caller re-pins the root to
        // the returned box with [`Self::pin_root`] before [`Self::solve`].
        let _ = self.tree.set_style(root, saved);
        Size {
            width: solved.width.min(max.width),
            height: solved.height.min(max.height),
        }
    }

    /// Pin the root to `size`, the popup box [`Self::measure_root_intrinsic`]
    /// returned. The reconcile stamps the root `Length(viewport)` on both axes,
    /// and [`Self::solve`] only changes the AVAILABLE space, so without this a
    /// composite popup's root solved at the whole viewport while the runtime
    /// committed it at the popup box: its children laid out (and painted) at
    /// the window's width — the ColorWell's SV plane ran past its 160 px popup
    /// to the window's right edge.
    pub(crate) fn pin_root(&mut self, size: Size) {
        let Some(&root) = self.root_widget.as_ref().and_then(|rw| self.nodes.get(rw)) else {
            return;
        };
        let Ok(mut style) = self.tree.style(root).cloned() else {
            return;
        };
        style.size = taffy::Size {
            width: taffy::Dimension::length(size.width),
            height: taffy::Dimension::length(size.height),
        };
        let _ = self.tree.set_style(root, style);
    }

    /// **The natural body height of each natural-measure body**
    /// (the G7 cap-free measurement), keyed by the OWNER widget's real id.
    /// This is the value the re-homed `measured_body_height` write carries
    /// (the DisclosureGroup animation-target source). Read after
    /// [`Self::solve`].
    pub(crate) fn natural_body_extents(&self) -> HashMap<WidgetId, f32> {
        self.natural_body_heights.clone()
    }

    /// The recorded `layout_boundary()` solved
    /// sizes (the fixed-proxy source + split-eligibility oracle). Read by the
    /// dual-walk accessor so the scratch full reconcile seeds the SAME
    /// boundary split as the live tree (else the connected-tree digest
    /// spuriously diverges). `pub(crate)` — invisible outside the crate.
    #[cfg(any(test, debug_assertions, feature = "__test-support"))]
    pub(crate) fn layout_boundary_solved_sizes(&self) -> &HashMap<WidgetId, Size> {
        &self.layout_boundary_solved_sizes
    }

    /// The recorded `layout_boundary()`
    /// DEFINITENESS set (the split-eligibility gate). Read by the
    /// dual-walk accessor + the `boundary_dual_walk_divergence` reference so
    /// the scratch full/pin-only reconcile applies the SAME restriction as the
    /// live tree (a NON-definite boundary is excluded from the split in the
    /// scratch too; else the connected-tree digest / split-rect map spuriously
    /// diverges). `pub(crate)` — invisible outside the crate.
    #[cfg(any(test, debug_assertions, feature = "__test-support"))]
    pub(crate) fn layout_boundary_definite(&self) -> &HashSet<WidgetId> {
        &self.layout_boundary_definite
    }

    /// The recorded `layout_boundary()`
    /// COMPOSITION-SIMPLICITY set (the interior-composition fence). Read by
    /// the dual-walk accessor + the `boundary_dual_walk_divergence`
    /// reference so the scratch full/pin-only reconcile applies the SAME fence as
    /// the live tree (a fenced-out boundary is excluded from the split in the
    /// scratch too; else the connected-tree digest / split-rect map spuriously
    /// diverges). `pub(crate)` — invisible outside the crate.
    #[cfg(any(test, debug_assertions, feature = "__test-support"))]
    pub(crate) fn layout_boundary_composition_simple(&self) -> &HashSet<WidgetId> {
        &self.layout_boundary_composition_simple
    }

    /// Full absolute geometry for test/parity accessors. Fresh previous bounds
    /// prevent pruning and omit hidden descendants that have no current solve.
    /// The shared walk commits nothing; callers compare it with runtime bounds.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn absolute_rects(
        &self,
        arena: &WidgetArena,
    ) -> HashMap<WidgetId, openapp_geo::space::Rect<openapp_geo::space::Popup>> {
        self.absolute_rects_pruned(&crate::root_geometry::PopupBounds::new(), arena)
            .out
    }

    /// **Dirty-scoped commit descent prune.**
    ///
    /// The shared absolute-geometry walk, also used with empty previous bounds
    /// by [`Self::absolute_rects`]: it builds the complete `WidgetId -> Rect` map (so `self.bounds` / hit-test / paint
    /// stay geometry-complete for EVERY node), but it PRUNES the DFS descent
    /// into any clean subtree so the runtime commit loop can fire the
    /// per-node side-effects (`commit_layout_side_effect` / the
    /// `SizeReporter` publish) ONLY for the nodes the DFS genuinely descended.
    /// That set is returned as [`PruneResult::descended`].
    ///
    /// The prune predicate (settled, `D-PREDICATE`): a subtree root is
    /// PRUNE-ELIGIBLE iff its computed **absolute** rect equals its
    /// `prev_bounds` rect (origin AND size — the same `Rect` equality the
    /// commit loop's `commit_cache_hit` uses) AND its subtree reaches NO
    /// `layout_dirty` widget (`subtree_has_dirty(node) == false`, built once
    /// per pass from `arena.dirty` + the shadow `tree.children` edges — NOT
    /// taffy cache introspection, which taffy 0.7.7 does not cleanly expose
    /// per-pass). **Any rect change (origin OR size) at the root, OR any dirty
    /// descendant ⇒ full descent** (the classic pruning-bug guard: a moved
    /// parent shifts every descendant's absolute position even when each
    /// descendant's LOCAL rect is byte-identical, so the equality is on the
    /// ABSOLUTE rect, which FAILS when the parent moved — pinned by
    /// `behav_p71_t3_parent_move_updates_all_descendant_bounds`).
    ///
    /// **Predicate sufficiency:** taffy's solve is deterministic and an
    /// UNMARKED subtree's relative layout is preserved across the pass
    /// (change-guarded `set_style` / `set_node_context` / `set_children`, the
    /// typing-perf campaign). "No `layout_dirty` descendant" ⇒ no descendant's
    /// taffy inputs changed ⇒ every descendant's relative offset is unchanged;
    /// composed under an unchanged root absolute origin ⇒ every descendant's
    /// absolute rect is unchanged, so re-publishing the prior rects verbatim is
    /// byte-identical to a full descent. The residual risk (a descendant solved
    /// differently WITHOUT being marked) is exactly what the defensive
    /// trio (warm/cold gate + debug dual-walk + fallback-to-full-descent) backs
    /// up; this method lands the predicate in the fallback-ready shape (an
    /// absent `prev_bounds` entry for a would-be-pruned root falls to full
    /// descent — see the `prev_bounds.get(wid)` predicate leg below).
    ///
    /// **R3 boundary (`D-DESCENDED-EXCLUDES-PRUNE-ROOTS`, BINDING):** computing
    /// a node's rect to EVALUATE the predicate is predicate evaluation, NOT a
    /// descent. A node is recorded in `descended` at the ONE site the DFS
    /// pushes its children (the full-descent branch), never at the top-of-loop
    /// `out.insert`. So a prune-eligible root — popped and `tree.layout()`-
    /// computed only to test the predicate — is EXCLUDED from `descended`; its
    /// own `out` entry is already correct (it equals `prev_bounds` by the
    /// predicate) and its descendant subtree is re-published verbatim via
    /// [`Self::copy_subtree_from_prev`] (never popped, never `tree.layout()`-
    /// touched). The commit loop then writes `bounds.insert` for EVERY `out`
    /// entry but fires the side-effects ONLY for `descended` members —
    /// behavior-identical because a rect-unchanged/clean-subtree node's
    /// side-effect would only re-publish its already-committed value.
    ///
    /// **The defensive trio ("no error-prone designs").** The prune above is
    /// wrapped by the three guards that make it
    /// safe to ship, gating on the transparency invariant that the prune only
    /// changes **WHEN** geometry is committed, never **WHAT**:
    /// - **(a) warm/cold equality** — pinned by the external witness
    ///   `inv_p71_t3_commit_warm_cold_equality`: warm incremental committed
    ///   bounds are `f32::to_bits`-bit-equal to a cold from-scratch solve across
    ///   randomized mixed edit sequences (incl. the moved-but-same-size regime
    ///   the size-only-prune mutant would strand).
    /// - **(b) independent commit contract check** — after every production
    ///   collection, the optional debug checker validates exact membership and
    ///   anchored geometry against raw solved facts. It does not call this
    ///   accumulator, its prune predicate, or the previous-subtree copier.
    ///   Literal scene fixtures separately check the shared-input trust boundary.
    ///   Enable with the presence of `OPENAPP_COMMIT_DUAL_WALK`; the historical
    ///   name is retained, but there is no second full accumulation map.
    ///   It is off by default so diagnostic work does not alter the normal
    ///   O(dirty-spine) commit-visit measurement. Private unit tests enable and
    ///   exercise the real hook with an unwind-safe thread-local guard.
    /// - **(c) fallback-to-full-descent** — on any prune invariant violation the
    ///   descent degrades to a FULL descent for that subtree/pass
    ///   (correct-but-slow, never wrong): (1) a would-be-prune root whose
    ///   `prev_bounds` is ABSENT (a first-ever / newly-inserted subtree — the
    ///   `prev_bounds.get(wid) == Some(..)` predicate leg is `false`, so it
    ///   descends fully); (2) a structurally-unavailable predicate input — a
    ///   `subtree_has_dirty` query whose `tree.children` edge cannot be resolved
    ///   for a node the walk reached ⇒ ASSUME DIRTY ⇒ full descent (see
    ///   [`Self::subtree_has_dirty`]'s `Err`-arm). A fallback is a PERF
    ///   regression only: the warm/cold gate (a) stays GREEN when it fires (the
    ///   geometry is still cold-equal — the fallback just paid the full cost).
    /// **The boundary-split defensive-trio (b)
    /// DEBUG DUAL-WALK CROSS-CHECK.** Does the production SPLIT
    /// absolute-rect map (`split_rects`, from the detached boundary-root solve +
    /// re-home) differ from a scratch CONNECTED solve of the identical arena
    /// state (every boundary as an ORDINARY outer child — the pre-(b) path)?
    /// Returns `Some(diff)` describing the FIRST diverging `WidgetId`, `None` on
    /// total byte-identity (`f32::to_bits` on all four rect fields at every key).
    ///
    /// The scratch is a FRESH [`ShadowTree`] with EMPTY
    /// `layout_boundary_solved_sizes`, so its first-and-only `reconcile` splits
    /// NO boundary (the bootstrap fallback) ⇒ it is the fully-CONNECTED reference
    /// the split map must byte-match. NON-DEGENERATE by construction: the
    /// production map came from the split path, the scratch from the connected
    /// path, so a green requires a real split that AGREES with the connected
    /// solve (never connected-vs-connected). Env/`cfg(debug_assertions)`-gated by
    /// the caller ([`crate::Runtime::layout`] under `OPENAPP_BOUNDARY_DUAL_WALK`)
    /// so it is OFF by default (it re-reconciles + re-solves the WHOLE tree). The
    /// teeth: a mis-homed interior rect (wrong re-home origin, or a dropped
    /// re-home walk) diverges the interior widget's rect here, caught the instant
    /// it happens rather than surfacing downstream.
    #[cfg(debug_assertions)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn boundary_dual_walk_divergence(
        split_rects: &HashMap<WidgetId, openapp_geo::space::Rect<openapp_geo::space::Popup>>,
        arena: &WidgetArena,
        root: WidgetId,
        viewport: Size,
        theme: &ComputedStyle,
        direction: LayoutDirection,
        scale_factor: f32,
        boundary_sizes: &HashMap<WidgetId, Size>,
        // Phase 7.1 T4-b (p7-1-32), F1 fix — the live tree's recorded boundary
        // DEFINITENESS. The pin-only reference must apply the SAME F1 restriction
        // (pin ONLY the DEFINITE boundaries the production split pinned) so it
        // stays a faithful CONNECTED counterpart — a NON-definite boundary is
        // split in NEITHER tree, so seeding this keeps the two split memberships
        // identical (ruling: "the T4 dual-walk reference agrees with the
        // restriction").
        boundary_definite: &HashSet<WidgetId>,
        // Phase 7.1 T4-b (p7-1-32), D123 fix — the live tree's recorded boundary
        // COMPOSITION-SIMPLICITY. The pin-only reference must apply the SAME D123
        // fence (pin ONLY the composition-simple boundaries the production split
        // pinned) so it stays a faithful CONNECTED counterpart — a fenced-out
        // boundary is split in NEITHER tree, keeping the two split memberships
        // identical.
        boundary_composition_simple: &HashSet<WidgetId>,
        // Fix #2 (C) M2 — the detached-root set, so this CONNECTED reference
        // prunes the mounted-modal subtrees identically to the production
        // (split) commit it is cross-checked against (else a false divergence:
        // the reference would carry modal descendants the production tree
        // dropped).
        detached_roots: &HashSet<WidgetId>,
        ownership: Option<RootSizing>,
    ) -> Option<String> {
        // Build a CONNECTED-but-PROXY-PINNED reference. Seed it with the SAME
        // recorded boundary sizes + DEFINITENESS + COMPOSITION-SIMPLICITY the
        // production split used + set PIN-ONLY mode, so each eligible boundary
        // lays out CONNECTEDLY at its proxy box (children attached, no inner
        // root). Both the production split and this reference thus use the SAME
        // (one-pass-lagged) boundary box + the SAME F1/D123 split membership, so
        // the lag is factored out and any residual divergence is a genuine
        // re-home / topology bug — never the sanctioned content-sized boundary lag.
        let mut scratch = Self::new();
        scratch.independent_roots = ownership.is_some();
        scratch.root_sizing = ownership.unwrap_or(RootSizing::Viewport);
        scratch.boundary_pin_only_mode = true;
        scratch.layout_boundary_solved_sizes = boundary_sizes.clone();
        scratch.layout_boundary_definite = boundary_definite.clone();
        scratch.layout_boundary_composition_simple = boundary_composition_simple.clone();
        let scratch_sink = std::rc::Rc::new(std::cell::RefCell::new(MeasureMemo::default()));
        let empty_restamp: std::collections::HashSet<WidgetId> = std::collections::HashSet::new();
        {
            // Suppress the in-`reconcile` T2-b cross-check for this nested walk.
            let _suppress = SuppressCrossCheckGuard::new();
            scratch.reconcile(
                arena,
                root,
                viewport,
                theme,
                direction,
                scale_factor,
                &scratch_sink,
                &empty_restamp,
                detached_roots,
            );
        }
        scratch.solve(viewport, arena, theme);
        let _suppress = SuppressCrossCheckGuard::new();
        // The cross-check compares one frame's solve; an exhausted settle
        // reads as a divergence there, which is what it is.
        let _ = scratch.settle_reveals(
            arena,
            root,
            viewport,
            theme,
            direction,
            scale_factor,
            &scratch_sink,
            detached_roots,
            |_| viewport,
        );
        // A fresh scratch has NO prior bounds, so every subtree's
        // `prev_bounds.get()` misses ⇒ the (c) prune fallback descends FULLY (no
        // prune) ⇒ `absolute_rects_pruned` here is a complete connected walk. We
        // use it (not the `__test-support`-gated `absolute_rects`) so this compiles
        // in a plain debug lib build.
        let empty_prev = crate::root_geometry::PopupBounds::new();
        let connected = scratch.absolute_rects_pruned(&empty_prev, arena).out;

        // Byte-identity compare (both directions of the key set + `to_bits`).
        for (wid, connected_rect) in &connected {
            // Fix #2 (C) M2 — a DETACHED ROOT (a mounted modal) keeps its own
            // connected node, but its committed geometry is OWNED by
            // `anchor_modal_overlays` (window-anchored), NOT the connected solve.
            // The production `split_rects` re-publishes the modal id's STALE
            // window-anchored `prev_bounds` (via the T3 commit prune of its
            // clean-in-tree parent) while this fresh reference (empty prev)
            // computes its pure collapsed in-tree rect — a BENIGN divergence the
            // anchor pass overwrites anyway. Skip the detached-root ids so the
            // cross-check stays a faithful check of the NON-anchor geometry.
            if detached_roots.contains(wid) {
                continue;
            }
            match split_rects.get(wid) {
                None => {
                    return Some(format!(
                        "WidgetId {} is in the CONNECTED reference but ABSENT from the SPLIT map \
                         (the boundary-root split stranded a node — a missing re-home walk?): \
                         connected = {:?}",
                        wid.raw().get(),
                        rect_bits(*connected_rect),
                    ));
                }
                Some(split_rect) => {
                    if !rect_bits_eq(*split_rect, *connected_rect) {
                        return Some(format!(
                            "WidgetId {} differs BIT-PATTERN between the boundary-root SPLIT solve \
                             and the CONNECTED reference: split = {:?}, connected = {:?} (the \
                             detached boundary-root solve committed a DIFFERENT absolute rect than \
                             the connected solve — a mis-homed interior rect or a mis-pinned proxy)",
                            wid.raw().get(),
                            rect_bits(*split_rect),
                            rect_bits(*connected_rect),
                        ));
                    }
                }
            }
        }
        for wid in split_rects.keys() {
            // Fix #2 (C) M2 — skip detached roots (see the forward-direction
            // comment): the split re-publishes the modal id's stale anchored
            // rect, which the fresh reference legitimately lacks/differs on.
            if detached_roots.contains(wid) {
                continue;
            }
            if !connected.contains_key(wid) {
                return Some(format!(
                    "WidgetId {} is in the SPLIT map but ABSENT from the CONNECTED reference \
                     (the split invented a node the connected solve never reached)",
                    wid.raw().get(),
                ));
            }
        }
        None
    }

    pub(crate) fn absolute_rects_pruned(
        &self,
        prev_bounds: &crate::root_geometry::PopupBounds,
        arena: &WidgetArena,
    ) -> PruneResult {
        // Prepare independent raw-graph facts before walking: malformed cycles
        // must fail before the collector can follow them. No candidate data is
        // available to define the expected keys or anchors in this phase.
        #[cfg(debug_assertions)]
        let contract = if commit_geometry_check_enabled() {
            Some(
                self.prepare_commit_geometry(prev_bounds)
                    .unwrap_or_else(|violation| {
                        panic!("COMMIT GEOMETRY CONTRACT VIOLATION: {violation}")
                    }),
            )
        } else {
            None
        };
        let result = self.collect_absolute_rects_pruned(prev_bounds, arena);
        // One completion hook covers every collector return, including no root.
        // The legacy env name remains presence-based (even a value of `0`).
        #[cfg(debug_assertions)]
        if let Some(contract) = contract {
            if let Err(violation) = contract.validate(&result.out) {
                panic!("COMMIT GEOMETRY CONTRACT VIOLATION: {violation}");
            }
        }
        result
    }

    fn collect_absolute_rects_pruned(
        &self,
        prev_bounds: &crate::root_geometry::PopupBounds,
        arena: &WidgetArena,
    ) -> PruneResult {
        let mut out = HashMap::new();
        let mut descended: HashSet<WidgetId> = HashSet::new();
        let Some(root_widget) = self.root_widget else {
            return PruneResult { out, descended };
        };
        let Some(&root) = self.nodes.get(&root_widget) else {
            return PruneResult { out, descended };
        };
        let reverse: HashMap<u64, WidgetId> = self
            .nodes
            .iter()
            .map(|(wid, node)| (u64::from(*node), *wid))
            .collect();
        // The per-pass subtree-dirty reachability memo, built ONCE (bottom-up
        // over `tree.children`, reading `arena.dirty` via `reverse`). The DFS
        // reads it O(1). Keyed on the raw taffy node token to avoid needing a
        // NodeId `Hash` bound and to mirror `reverse`'s keying.
        let mut dirty_memo: HashMap<u64, bool> = HashMap::new();

        // Window-root walk (the viewport node and every non-scroll subtree).
        self.accumulate_subtree_pruned(
            root,
            openapp_geo::space::Point::<openapp_geo::space::Popup>::new(0.0, 0.0),
            &reverse,
            prev_bounds,
            arena,
            &mut dirty_memo,
            &mut out,
            &mut descended,
        );

        // ── Phase 7.1 T4-b (p7-1-32) — (4d) RE-HOME each boundary's DETACHED
        //    interior from the boundary's committed OUTER origin (ENTRIES.md T4
        //    mechanism (b); ruling R4 option (i)). Mirrors the scroll-content
        //    re-home walk above ────────────────────────────────────────────────
        //
        // The internal inner root is NOT a taffy child of the outer tree, so the
        // window-root walk above did not reach the boundary's interior. Walk each
        // inner root from the boundary node's committed OUTER origin
        // (`out[boundary]`), so every interior widget lands in the committed
        // `bounds` map at its correct absolute position — identical placement to
        // the connected solve (what the warm/cold gate + the (b) dual-walk
        // cross-check assert). Option-(i) specific: the inner root itself is a
        // bare taffy node with NO `WidgetId`, so `accumulate_subtree_pruned`'s
        // reverse-map lookup yields nothing for the root node (it commits no
        // `WidgetBounds` — invisible to the arena), while its taffy CHILDREN (the
        // boundary's real child widgets) commit normally. A growing/dirty
        // interior carries a `layout_dirty` node so its subtree is never pruned;
        // a clean interior is re-published from `prev_bounds` verbatim.
        for (boundary_id, inner_root) in &self.layout_boundary_roots {
            let boundary_rect = match out.get(boundary_id).copied() {
                Some(r) => r,
                None => continue, // (c) fallback — boundary uncommitted this pass.
            };
            self.accumulate_subtree_pruned(
                *inner_root,
                boundary_rect.origin,
                &reverse,
                prev_bounds,
                arena,
                &mut dirty_memo,
                &mut out,
                &mut descended,
            );
        }

        PruneResult { out, descended }
    }

    /// The single absolute-geometry DFS behind [`Self::absolute_rects_pruned`].
    /// It accumulates parent-relative locations on a `(node, parent_origin)`
    /// stack, with two deliberate T3 pruning rules:
    ///
    /// * before pushing a node's children it evaluates the prune predicate
    ///   (`prev_bounds`-equal absolute rect AND `!subtree_has_dirty`); on a
    ///   PASS it re-publishes the DESCENDANT subtree via
    ///   [`Self::copy_subtree_from_prev`] and does NOT push the children (and
    ///   does NOT record `wid` in `descended` — R3: predicate evaluation is not
    ///   a descent);
    /// * on a FAIL (any rect change or a dirty descendant, or a would-be-prune
    ///   root whose `prev_bounds` is absent — the fallback seam) it descends
    ///   fully: pushes the children AND records `wid` in `descended` at that
    ///   same child-push site, so "in `descended`" and "children pushed" are
    ///   the same predicate by construction.
    ///
    /// Debug verification is independent: `validate_commit_geometry` checks
    /// anchored relations and membership without calling this accumulator.
    #[allow(clippy::too_many_arguments)]
    fn accumulate_subtree_pruned(
        &self,
        node: taffy::NodeId,
        parent_origin: openapp_geo::space::Point<openapp_geo::space::Popup>,
        reverse: &HashMap<u64, WidgetId>,
        prev_bounds: &crate::root_geometry::PopupBounds,
        arena: &WidgetArena,
        dirty_memo: &mut HashMap<u64, bool>,
        out: &mut HashMap<WidgetId, openapp_geo::space::Rect<openapp_geo::space::Popup>>,
        descended: &mut HashSet<WidgetId>,
    ) {
        let mut stack = vec![(node, parent_origin)];
        while let Some((node, parent_origin)) = stack.pop() {
            let Ok(l) = self.tree.layout(node) else {
                continue;
            };
            let origin = openapp_geo::space::Point::<openapp_geo::space::Popup>::new(
                parent_origin.x + l.location.x,
                parent_origin.y + l.location.y,
            );
            let committed_abs = openapp_geo::space::Rect::<openapp_geo::space::Popup> {
                origin,
                size: Size {
                    width: l.size.width,
                    height: l.size.height,
                },
            };
            let wid = reverse.get(&u64::from(node)).copied();
            // w3-32 — a HIDDEN node (`display: None`, see `sync_hidden_display`)
            // was not solved: commit it at the rect its container placed it at,
            // and its descendants at their LAST solve (a subtree never shown has
            // none). Nothing under it is descended.
            if let Some(placed) = self.hidden_placed_rect(node, parent_origin) {
                if let Some(wid) = wid {
                    out.insert(wid, placed);
                }
                self.copy_subtree_from_prev(node, reverse, prev_bounds, out);
                continue;
            }
            if let Some(wid) = wid {
                out.insert(wid, committed_abs);
            }

            // ── THE PRUNE (D-PREDICATE + R3) ─────────────────────────────────
            // Prune-eligible iff this node maps to a widget whose ABSOLUTE rect
            // equals `prev_bounds` (origin AND size — the same `openapp_geo::space::Rect<openapp_geo::space::Popup>` equality
            // the commit loop's `commit_cache_hit` uses) AND its subtree reaches
            // no `layout_dirty` widget. An absent `prev_bounds` entry (a
            // first-ever subtree) falls THROUGH to full descent — the
            // fallback-ready seam p7-1-21 formalizes (ruling-3(c) trigger 1).
            //
            let prune = match wid {
                Some(wid) => {
                    prev_bounds.get(wid) == Some(committed_abs)
                        && self.children_committed_before(node, reverse, prev_bounds)
                        && !self.subtree_has_dirty(node, reverse, arena, dirty_memo)
                }
                // An unmapped internal node (no widget) is never a prune
                // root; descend it structurally so its mapped descendants
                // are reached.
                None => false,
            };

            if prune {
                // R3: predicate PASS — the root's own `out` entry is already
                // correct (it equals `prev_bounds` by the predicate). Re-publish
                // the DESCENDANT subtree verbatim from `prev_bounds` and DO NOT
                // push the children — and DO NOT record `wid` in `descended`
                // (predicate evaluation is not a descent).
                self.copy_subtree_from_prev(node, reverse, prev_bounds, out);
                continue;
            }

            // Full descent: push the children AND (R3) record `wid` in
            // `descended` at this ONE child-push site.
            if let Some(wid) = wid {
                descended.insert(wid);
            }
            if let Ok(kids) = self.tree.children(node) {
                for kid in kids {
                    stack.push((kid, origin));
                }
            }
        }
    }

    /// Whether every mapped direct child of `node` has a previous commit — the
    /// prune can re-publish a subtree from `prev_bounds` only if the previous
    /// commit descended it. A node that was HIDDEN (`display: None`) last
    /// commit had its descendants skipped, so shown again at the SAME rect it
    /// must be descended, not re-published from nothing.
    fn children_committed_before(
        &self,
        node: taffy::NodeId,
        reverse: &HashMap<u64, WidgetId>,
        prev_bounds: &crate::root_geometry::PopupBounds,
    ) -> bool {
        self.tree.children(node).is_ok_and(|kids| {
            kids.iter().all(|kid| {
                reverse
                    .get(&u64::from(*kid))
                    .is_none_or(|wid| prev_bounds.get(*wid).is_some())
            })
        })
    }

    /// **Per-pass subtree-dirty reachability**, memoized on the
    /// raw taffy node token. A shadow node is "subtree-dirty" iff its mapped
    /// widget has `DirtyBits.layout_dirty()` set OR any child (via
    /// `tree.children`) is subtree-dirty. Built lazily bottom-up and cached in
    /// `dirty_memo` so the DFS reads it O(1). Reads `arena.dirty` through the
    /// `&WidgetArena` the solve already holds — NO taffy cache introspection.
    ///
    /// **Fail-safe toward correctness.** A structurally-unavailable
    /// predicate input MUST degrade to
    /// "assume dirty" so the caller descends fully rather than prunes. If
    /// `tree.children(node)` returns `Err` (the child edge cannot be resolved
    /// for a node the walk reached), this ASSUMES the subtree is dirty
    /// (`result = true`) — never "clean" — so an unresolvable node is never a
    /// prune root. Degrading toward the correct-but-slow full descent is exactly
    /// the ruling-3(c) contract: a fallback is a perf regression, never a
    /// correctness one.
    fn subtree_has_dirty(
        &self,
        node: taffy::NodeId,
        reverse: &HashMap<u64, WidgetId>,
        arena: &WidgetArena,
        dirty_memo: &mut HashMap<u64, bool>,
    ) -> bool {
        let key = u64::from(node);
        if let Some(&cached) = dirty_memo.get(&key) {
            return cached;
        }
        // This node's OWN widget dirty?
        let self_dirty = reverse
            .get(&key)
            .and_then(|wid| arena.dirty_bits_for(*wid))
            .map(|bits| bits.layout_dirty())
            .unwrap_or(false);
        let mut result = self_dirty;
        if !result {
            match self.tree.children(node) {
                Ok(kids) => {
                    for kid in kids {
                        if self.subtree_has_dirty(kid, reverse, arena, dirty_memo) {
                            result = true;
                            break;
                        }
                    }
                }
                // T3-c FALLBACK (ruling-3(c) trigger 3): the child edge for a
                // reached node is structurally unavailable ⇒ we cannot prove the
                // subtree clean ⇒ ASSUME DIRTY ⇒ the caller descends fully
                // (correct-but-slow), never prunes on an unverifiable predicate.
                Err(_) => {
                    result = true;
                }
            }
        }
        dirty_memo.insert(key, result);
        result
    }

    /// Stamp one container from its solved box. Root scheduling belongs to the
    /// caller; geometry, hidden state and own-size policy have one implementation.
    fn place_structural_container(
        &mut self,
        arena: &WidgetArena,
        container_id: &WidgetId,
        child_ids: &[WidgetId],
        placed_from: &mut HashMap<WidgetId, Size>,
        _count_pending: bool,
        root_cascade: &ComputedStyle,
    ) -> bool {
        let Some(&container_node) = self.nodes.get(container_id) else {
            return false;
        };
        let Ok(container_layout) = self.tree.layout(container_node) else {
            return false;
        };
        let own_solved_size = Size {
            width: container_layout.size.width,
            height: container_layout.size.height,
        };
        let solved_children: Vec<crate::SolvedChild> = child_ids
            .iter()
            .map(|cid| {
                let size = self
                    .nodes
                    .get(cid)
                    .and_then(|&cn| self.tree.layout(cn).ok())
                    .map(|l| Size {
                        width: l.size.width,
                        height: l.size.height,
                    })
                    .unwrap_or(Size {
                        width: 0.0,
                        height: 0.0,
                    });
                crate::SolvedChild {
                    id: *cid,
                    size,
                    sizing: self.resolved_sizing.get(cid).copied().unwrap_or_default(),
                }
            })
            .collect();
        let sp_span = openapp_trace::span_enter!(
            "layout::structural_placement",
            "container" => container_id.raw().get(),
        );
        let placement = self.placement_revealing_hidden(
            arena,
            *container_id,
            own_solved_size,
            solved_children,
            root_cascade,
        );
        openapp_trace::span_exit!(sp_span);
        let Some(placement) = placement else {
            #[cfg(any(test, feature = "__test-support"))]
            if _count_pending {
                self.structural_pending_read_count
                    .set(self.structural_pending_read_count.get() + 1);
            }
            return false;
        };
        // w5-73 — the box this placement is computed from, for the fixed point.
        placed_from.insert(*container_id, own_solved_size);
        let mut restamped_this_container = false;
        for child in &placement.children {
            // Card `w7-01b2b` — a container places only what its structural
            // view lists: a child lent away is its borrower's to place.
            if !child_ids.contains(&child.id) {
                continue;
            }
            if !child.hidden && self.hidden_interiors.contains_key(&child.id) {
                self.revealed_mid_solve = true;
            }
            let Some(&child_node) = self.nodes.get(&child.id) else {
                continue;
            };
            let placed = self.place_structural_child(arena, child.id, child_node, child.rect);
            let masked = self.sync_hidden_display(arena, child.id, child_node);
            if !placed && !masked {
                continue;
            }
            restamped_this_container = true;
        }
        if let Some(own) = placement.own_size {
            if let Ok(mut style) = self.tree.style(container_node).cloned() {
                // G59 — per-axis pin (see `own_size_pin_size`); the
                // shared placement frees a flex-filled axis so a
                // structural container redistributes across solves.
                // FT1/K9 — a developer-DECLARED axis is spared the freeing.
                let declared = arena
                    .get(*container_id)
                    .map(|w| w.layout_style())
                    .unwrap_or_default();
                // A layout-transparent wrapper (a `dynamic`) is not the
                // line this container sits on: the topmost wrapper around it
                // is the flex item, and that wrapper's parent the line.
                let mut line_item = container_node;
                let mut wrapped = *container_id;
                while let Some(wrapper) = arena.parent_of(wrapped) {
                    if transparent_child(arena, wrapper) != Some(wrapped) {
                        break;
                    }
                    let Some(&node) = self.nodes.get(&wrapper) else {
                        break;
                    };
                    line_item = node;
                    wrapped = wrapper;
                }
                let size = self.own_size_pin_size(container_node, line_item, own, &declared);
                if style.size != size {
                    style.size = size;
                    let _ = self.tree.set_style(container_node, style);
                    restamped_this_container = true;
                }
            }
        }
        restamped_this_container
    }

    /// Shared bounded convergence for a pre-ordered set of structural containers.
    /// Callers retain their existing floor and resolve schedule until RootSolve
    /// owns that schedule. The threshold and two-round bound are unchanged.
    fn converge_structural_placement<T>(
        &mut self,
        containers: &[T],
        container_id: impl Fn(&T) -> WidgetId,
        placed_from: &mut HashMap<WidgetId, Size>,
        mut before_round: impl FnMut(&mut Self),
        mut place_round: impl FnMut(&mut Self, &[&T], &mut HashMap<WidgetId, Size>) -> bool,
    ) {
        for _fp_round in 0..2 {
            before_round(self);
            let diverged: Vec<_> = containers
                .iter()
                .filter(|entry| {
                    let id = container_id(entry);
                    let Some(used) = placed_from.get(&id) else {
                        return false;
                    };
                    self.nodes
                        .get(&id)
                        .and_then(|&node| self.tree.layout(node).ok())
                        .is_some_and(|layout| {
                            (layout.size.width - used.width).abs() > 0.5
                                || (layout.size.height - used.height).abs() > 0.5
                        })
                })
                .collect();
            if diverged.is_empty() || !place_round(self, &diverged, placed_from) {
                break;
            }
        }
    }

    /// **Placement with its current hidden membership solved.**
    /// Calls the container's [`crate::Widget::structural_placement`] under its
    /// `LayoutAffecting` guard. A child that placement shows but that was
    /// HIDDEN in the solve it read (`display: None`) was solved at zero, and a
    /// container that sizes a child from its solved size (a wizard's active
    /// page, a tab panel's promoted body) would place it at zero. So each such
    /// child is put back in flow — the way fresh topology solves before its
    /// first placement — its tree is re-solved once, and the placement is
    /// asked again with those sizes: a revealed child is laid out in the SAME
    /// frame. Hiding a child also changes the remaining in-flow constraints.
    /// Re-solve that membership with shown siblings un-placed, then refresh ALL
    /// solved inputs so the first placement and later forced frames agree.
    fn placement_revealing_hidden(
        &mut self,
        arena: &WidgetArena,
        container_id: WidgetId,
        own_solved_size: Size,
        mut solved_children: Vec<crate::SolvedChild>,
        root_cascade: &ComputedStyle,
    ) -> Option<crate::StructuralPlacement> {
        let direction = self.direction;
        // Keep only cheap shared ownership across the hidden-child retry's
        // mutable tree solve; select the same canonical cascade as reconcile.
        let font = self.font_roots.get(&container_id).cloned();
        let scope = self.scope_roots.get(&container_id).cloned();
        let cascade = resolved_node_cascade(font.as_deref(), scope.as_deref(), root_cascade);
        let place = |solved: &[crate::SolvedChild]| {
            arena.get(container_id).and_then(|w| {
                let _tracking_guard = openapp_signals::SignalRuntime::push_widget_tracking(
                    container_id,
                    openapp_signals::FieldTag::LayoutAffecting,
                );
                w.structural_placement(direction, cascade, own_solved_size, solved)
            })
        };
        let placement = place(&solved_children)?;
        let solved_ids: HashSet<_> = solved_children.iter().map(|child| child.id).collect();
        // One membership producer for both the retry and its final result;
        // display encoding still belongs solely to lifecycle_display.
        let record_membership = |placement: &crate::StructuralPlacement| {
            for child in placement
                .children
                .iter()
                .filter(|child| solved_ids.contains(&child.id))
            {
                arena.record_hidden(container_id, child.id, child.hidden);
            }
        };
        record_membership(&placement);
        let changed: Vec<(WidgetId, taffy::NodeId, bool)> = placement
            .children
            .iter()
            .filter(|child| solved_ids.contains(&child.id))
            .filter_map(|child| {
                let node = *self.nodes.get(&child.id)?;
                let hidden_now = self
                    .tree
                    .style(node)
                    .is_ok_and(|s| s.display == taffy::Display::None);
                (hidden_now != child.hidden).then_some((child.id, node, child.hidden))
            })
            .collect();
        if changed.is_empty() {
            return Some(placement);
        }
        // Hiding also changes an intrinsic root's natural extent. Its first
        // measure included the now-hidden child, so finish through the same
        // bounded root transaction that admits a revealed interior. Otherwise
        // a cold popup retains that obsolete width while a warm reveal shrinks.
        self.revealed_mid_solve |= self.root_sizing == RootSizing::Intrinsic
            && changed.iter().any(|(_, _, hidden)| *hidden);
        let revealed: Vec<_> = changed
            .iter()
            .filter(|(_, _, hidden)| !hidden)
            .map(|&(id, node, _)| (id, node))
            .collect();
        // Put each revealed child back IN FLOW (shown, un-placed, at its
        // intrinsic extents) — exactly how a child of fresh topology solves
        // before its first placement — and re-solve the tree it lives in once,
        // at that tree's current size.
        //
        // w5-68 (B) — its DESCENDANTS too: a structural container inside the
        // hidden subtree kept placing its children from the zero it solved to
        // while hidden, and those zero pins would outlive the reveal (the
        // solved size a container reads back IS the pin). Un-placed, they
        // solve at their intrinsic, and the placement sweep re-pins them.
        let reverse: HashMap<u64, WidgetId> = self
            .nodes
            .iter()
            .map(|(id, node)| (u64::from(*node), *id))
            .collect();
        for &(_, node) in &revealed {
            let mut stack: Vec<taffy::NodeId> = self.tree.children(node).unwrap_or_default();
            while let Some(n) = stack.pop() {
                if let Some(id) = reverse.get(&u64::from(n)) {
                    if let (Some(&(size, min, max, _)), Ok(style)) =
                        (self.pre_placement_extents.get(id), self.tree.style(n))
                    {
                        let mut style = style.clone();
                        style.position = taffy::Position::Relative;
                        style.inset = taffy::Rect::auto();
                        style.size = size;
                        style.min_size = min;
                        style.max_size = max;
                        let _ = self.tree.set_style(n, style);
                    }
                }
                stack.extend(self.tree.children(n).unwrap_or_default());
            }
        }
        let mut root = None;
        for child in placement
            .children
            .iter()
            .filter(|child| solved_ids.contains(&child.id))
        {
            let Some(&node) = self.nodes.get(&child.id) else {
                continue;
            };
            self.sync_hidden_display(arena, child.id, node);
            let Ok(mut style) = self.tree.style(node).cloned() else {
                continue;
            };
            if !child.hidden {
                style.position = taffy::Position::Relative;
                style.inset = taffy::Rect::auto();
                if let Some((size, min, max, _)) = self.pre_placement_extents.get(&child.id) {
                    style.size = *size;
                    style.min_size = *min;
                    style.max_size = *max;
                }
            }
            let _ = self.tree.set_style(node, style);
            let mut top = node;
            while let Some(parent) = self.tree.parent(top) {
                top = parent;
            }
            root = Some(top);
        }
        if let Some(root) = root {
            let at = self.tree.layout(root).map(|l| l.size).unwrap_or_default();
            let avail = taffy::Size {
                width: taffy::AvailableSpace::Definite(at.width),
                height: taffy::AvailableSpace::Definite(at.height),
            };
            let _ = solve_measured(&mut self.tree, root, avail);
        }
        for entry in &mut solved_children {
            if let Some(&node) = self.nodes.get(&entry.id) {
                if let Ok(layout) = self.tree.layout(node) {
                    entry.size = Size {
                        width: layout.size.width,
                        height: layout.size.height,
                    };
                }
            }
        }
        let placement = place(&solved_children)?;
        record_membership(&placement);
        Some(placement)
    }

    /// **The HIDDEN fact's layout consumer, at placement.** A child its
    /// container placed hidden is `display: None` (taffy solves nothing under
    /// it); a shown child has the display its widget's contribution gives
    /// ([`shown_display`]). Computed from the fact on every write, never
    /// saved. Returns whether the style changed (the pass then re-solves, so a
    /// newly shown child is laid out in the SAME frame).
    fn sync_hidden_display(
        &mut self,
        arena: &WidgetArena,
        id: WidgetId,
        node: taffy::NodeId,
    ) -> bool {
        let Ok(mut style) = self.tree.style(node).cloned() else {
            return false;
        };
        let shown = if style.display == taffy::Display::None {
            shown_display(arena, id)
        } else {
            style.display
        };
        let want = lifecycle_display(arena, id, shown);
        if style.display == want {
            return false;
        }
        style.display = want;
        self.tree.set_style(node, style).is_ok()
    }

    /// The parent-local rect a HIDDEN node was placed at (its absolute
    /// placement stamp: `inset` + `size`), offset by `parent_origin` — `None`
    /// for a node that is not hidden. taffy lays a `display: None` node out at
    /// zero, so its committed rect comes from its placement instead.
    fn hidden_placed_rect(
        &self,
        node: taffy::NodeId,
        parent_origin: openapp_geo::space::Point<openapp_geo::space::Popup>,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Popup>> {
        let style = self.tree.style(node).ok()?;
        if style.display != taffy::Display::None {
            return None;
        }
        let at = |v: taffy::LengthPercentageAuto| match v.expand() {
            taffy::ExpandedLengthPercentageAuto::Length(v) => v,
            _ => 0.0,
        };
        let len = |d: taffy::Dimension| match d.expand() {
            taffy::ExpandedDimension::Length(v) => v,
            _ => 0.0,
        };
        Some(openapp_geo::space::Rect::<openapp_geo::space::Popup> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Popup>::new(
                parent_origin.x + at(style.inset.left),
                parent_origin.y + at(style.inset.top),
            ),
            size: Size {
                width: len(style.size.width),
                height: len(style.size.height),
            },
        })
    }

    /// **Verbatim prior-rect re-publish for a pruned subtree.**
    /// Copies every DESCENDANT widget's rect from `prev_bounds` into `out`
    /// (the prune ROOT's own entry was already inserted by the caller). Touches
    /// only descendant `WidgetId`s — NO taffy `layout` reads, NO `descended`
    /// insertions (these nodes were never genuinely descended). A descendant
    /// missing from `prev_bounds` (should not occur once the root passed the
    /// predicate — a first-ever subtree fails the root's `prev_bounds` lookup
    /// and never prunes) is simply skipped; the geometry it lacks is caught by
    /// the parity harness / the dual-walk, never silently served stale.
    fn copy_subtree_from_prev(
        &self,
        node: taffy::NodeId,
        reverse: &HashMap<u64, WidgetId>,
        prev_bounds: &crate::root_geometry::PopupBounds,
        out: &mut HashMap<WidgetId, openapp_geo::space::Rect<openapp_geo::space::Popup>>,
    ) {
        let mut stack = Vec::new();
        if let Ok(kids) = self.tree.children(node) {
            stack.extend(kids);
        }
        while let Some(node) = stack.pop() {
            if let Some(&wid) = reverse.get(&u64::from(node)) {
                if let Some(rect) = prev_bounds.get(wid) {
                    out.insert(wid, rect);
                }
            }
            if let Ok(kids) = self.tree.children(node) {
                stack.extend(kids);
            }
        }
    }

    /// Sorted `(widget raw id, node raw id)` snapshot — the stability
    /// observable (identical across two reconcile passes over an
    /// unchanged tree).
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn mapping_snapshot(&self) -> Vec<(u64, u64)> {
        let mut v: Vec<(u64, u64)> = self
            .nodes
            .iter()
            .map(|(wid, node)| (wid.raw().get(), u64::from(*node)))
            .collect();
        v.sort_unstable();
        v
    }

    /// Total live node count in the connected tree (the
    /// one-node-per-committed-widget completeness observable).
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn total_node_count(&self) -> usize {
        self.tree.total_node_count()
    }

    /// Whether the given widget currently has a shadow node (the
    /// removal observable reads this to confirm a freed node).
    pub(crate) fn contains(&self, id: WidgetId) -> bool {
        self.nodes.contains_key(&id)
    }

    /// **__test-support** — the connected tree's per-node
    /// taffy `dirty` flag for the given widget, or `None` when the
    /// widget has no shadow node.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn node_dirty(&self, id: WidgetId) -> Option<bool> {
        let node = self.nodes.get(&id)?;
        self.tree.dirty(*node).ok()
    }

    /// **__test-support** — mark the given widget's shadow
    /// node dirty in the connected tree (taffy propagates the mark up
    /// the ancestor chain, exactly as on the old per-window tree).
    /// Returns `false` (no-op) when the widget has no shadow node.
    /// Consumed by `Runtime::run_selective_mark_dirty_for_test`, the
    /// arena-DirtyBits → connected-tree propagation shim the
    /// determinism/cache witnesses observe `Some(true)` through.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn mark_node_dirty(&mut self, id: WidgetId) -> bool {
        match self.nodes.get(&id) {
            Some(&node) => self.tree.mark_dirty(node).is_ok(),
            None => false,
        }
    }

    /// **__test-support** — for each shadow node, the raw
    /// `u64` tokens of its direct children in the connected tree:
    /// `Vec<(parent_node, child_nodes)>`. The real-id keying fence's
    /// one-parent-per-node leg reads this topology.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn children_snapshot(&self) -> Vec<(u64, Vec<u64>)> {
        self.nodes
            .values()
            .map(|node| {
                let kids = self
                    .tree
                    .children(*node)
                    .map(|v| v.into_iter().map(u64::from).collect())
                    .unwrap_or_default();
                (u64::from(*node), kids)
            })
            .collect()
    }

    /// NEGATIVE-CONTROL hook — overwrite one live shadow node's style so
    /// the next [`Self::solve`] diverges; the parity comparator MUST see
    /// it. The production twin of the in-test
    /// `corrupt_shadow_style_for_test`. A no-op if the widget has no
    /// shadow node.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn corrupt_style(&mut self, id: WidgetId, style: taffy::Style) {
        if let Some(&node) = self.nodes.get(&id) {
            let _ = self.tree.set_style(node, style);
        }
    }

    /// **__test-support** — the count of structural / overflow
    /// containers that, during a [`Self::solve`] since the last
    /// [`Self::reset_structural_pending_read_count`], sourced their child
    /// placement from a staged `pending_*`
    /// `StructuralContainer` contribution (i.e. supplied NO driver-independent
    /// [`crate::Widget::structural_placement`] the post-window-solve pass
    /// could re-place from). The substrate corpus asserts this reads ZERO
    /// across the four families + ScrollArea.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn structural_pending_read_count(&self) -> usize {
        self.structural_pending_read_count.get()
    }

    /// **__test-support** — zero the `pending_*`-unread counter so
    /// the corpus can measure the reach of a SINGLE reconcile+solve in
    /// isolation (reset BEFORE the solve).
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn reset_structural_pending_read_count(&self) {
        self.structural_pending_read_count.set(0);
    }

    /// **__test-support** — the PLACEMENT-OWNED child set: every
    /// child `WidgetId` of a registered `structural_placement_containers` entry
    /// (the exact set `Self::dual_walk_digest` normalizes the placement-owned
    /// style fields for). The F2 regression witness asserts its fixture's clean
    /// placed child is a member (so the normalization actually applies to it).
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn structural_placement_child_set(&self) -> Vec<WidgetId> {
        self.structural_placement_containers
            .iter()
            .flat_map(|(_c, kids)| kids.iter().copied())
            .collect()
    }

    /// **__test-support** — the registered structural-placement
    /// CONTAINER set: every container `WidgetId` of `structural_placement_containers`
    /// (the exact set `Self::dual_walk_digest` normalizes the `own_size`-stamped
    /// `size` field for). The F2-RESIDUE witness asserts its own-size-pinned
    /// container is a member (so the container-side normalization applies to it).
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn structural_placement_container_set(&self) -> Vec<WidgetId> {
        self.structural_placement_containers
            .iter()
            .map(|(c, _kids)| *c)
            .collect()
    }

    /// **__test-support** — the live `taffy::Style` stamped on a
    /// widget's shadow node (`None` if it owns no node). The F2 negative-control
    /// leg reads it so it can corrupt ONLY a NON-placement field (margin) on top
    /// of the live style, proving the normalization drops nothing else.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn node_style(&self, id: WidgetId) -> Option<taffy::Style> {
        let node = *self.nodes.get(&id)?;
        self.tree.style(node).ok().cloned()
    }
}

/// The `display` a node has when it is NOT hidden: the one its
/// widget's contribution gives (the reconcile's source), `Grid` for a grid
/// container and taffy's `Flex` otherwise. Derived, never stored, so it cannot
/// go stale while the node is hidden.
// The one layout encoding of lifecycle visibility; both reconcile and placement
// read this after the producer transition.
fn lifecycle_display(arena: &WidgetArena, id: WidgetId, shown: taffy::Display) -> taffy::Display {
    if arena.visibility(id) == crate::Visibility::Shown {
        shown
    } else {
        taffy::Display::None
    }
}

fn shown_display(arena: &WidgetArena, id: WidgetId) -> taffy::Display {
    match arena.get(id).and_then(|w| w.taffy_style_contribution()) {
        Some(crate::TaffyStyleContribution::GridContainer { .. }) => taffy::Display::Grid,
        _ => taffy::Display::Flex,
    }
}

/// Combine a structural container's measured child
/// extents by the [`crate::FloorNode`] tree it declared. No contributing
/// child is a floor of zero, so a container whose children all left drops its
/// old floor instead of keeping it. `None` when an extent is not finite.
fn combine_content_floor(extents: &[(WidgetId, Size)], tree: &crate::FloorNode) -> Option<Size> {
    let floor = combine_floor_node(extents, tree).unwrap_or_default();
    (floor.width.is_finite() && floor.height.is_finite()).then_some(floor)
}

/// One [`crate::FloorNode`]'s extent, or `None` when no child under it
/// contributed (a filling child is not measured, an unmounted one has no
/// node) — such a node takes no gap in its parent's sequence.
fn combine_floor_node(extents: &[(WidgetId, Size)], node: &crate::FloorNode) -> Option<Size> {
    let parts = |items: &[crate::FloorNode]| -> Vec<Size> {
        items
            .iter()
            .filter_map(|item| combine_floor_node(extents, item))
            .collect()
    };
    let floor = match node {
        crate::FloorNode::Child(id) => {
            return extents.iter().find(|(kid, _)| kid == id).map(|(_, e)| *e);
        }
        crate::FloorNode::Overlay(items) => {
            let extents = parts(items);
            if extents.is_empty() {
                return None;
            }
            extents.iter().fold(Size::default(), |acc, e| Size {
                width: acc.width.max(e.width),
                height: acc.height.max(e.height),
            })
        }
        crate::FloorNode::Sequence { axis, gap, items } => {
            let extents = parts(items);
            if extents.is_empty() {
                return None;
            }
            let gaps = gap * (extents.len().saturating_sub(1)) as f32;
            let along = |main: fn(&Size) -> f32| extents.iter().map(main).sum::<f32>() + gaps;
            let across =
                |cross: fn(&Size) -> f32| extents.iter().fold(0.0f32, |a, e| a.max(cross(e)));
            openapp_geo::__private::FlexDirectionTable {
                row: Size {
                    width: along(|e| e.width),
                    height: across(|e| e.height),
                },
                column: Size {
                    width: across(|e| e.width),
                    height: along(|e| e.height),
                },
            }
            .pick(*axis)
        }
        crate::FloorNode::Weighted { axis, gap, items } => {
            // Every item takes a slot (and a gap) in the carve; only an item
            // with weight and a contributing child floors it.
            let total: f32 = items.iter().map(|(w, _)| *w).sum();
            let gaps = gap * (items.len().saturating_sub(1)) as f32;
            let mut along = None::<f32>;
            let mut across = 0.0f32;
            for (weight, item) in items {
                if weight.is_nan() || *weight <= 0.0 {
                    continue;
                }
                let Some(e) = combine_floor_node(extents, item) else {
                    continue;
                };
                let (a, c) = openapp_geo::__private::FlexDirectionTable {
                    row: (e.width, e.height),
                    column: (e.height, e.width),
                }
                .pick(*axis);
                along = Some(along.unwrap_or(0.0).max(a * total / weight));
                across = across.max(c);
            }
            let along = along? + gaps;
            openapp_geo::__private::FlexDirectionTable {
                row: Size {
                    width: along,
                    height: across,
                },
                column: Size {
                    width: across,
                    height: along,
                },
            }
            .pick(*axis)
        }
        crate::FloorNode::Band { axis, extent, item } => {
            // The band is placed whatever it holds.
            let e = combine_floor_node(extents, item).unwrap_or_default();
            openapp_geo::__private::FlexDirectionTable {
                row: Size {
                    width: *extent,
                    height: e.height,
                },
                column: Size {
                    width: e.width,
                    height: *extent,
                },
            }
            .pick(*axis)
        }
    };
    Some(floor)
}

/// **The one compute entry of the shadow bridge.** Every solve on a
/// shadow tree — the window root, each scroll-content root, each layout
/// boundary interior, the natural-size and body probes — goes through here,
/// with [`measure_node`] as the leaf measure. Before taffy 0.11 taffy runs a
/// measured leaf through its own leaf algorithm (`compute_leaf_layout`: style
/// sizes, min/max clamps, padding + border around the measured content); from
/// 0.11 the callback IS the leaf algorithm and its output is taken literally,
/// so this function runs [`measure_node`] inside `taffy::compute_leaf_layout`
/// — the version drift lives here and nowhere else. The calc resolver is
/// taffy's own default (`0.0`, what `TaffyTree::compute_layout` passes): the
/// bridge never emits a `calc()` length (taffy's `calc` feature is off).
fn solve_measured(
    tree: &mut taffy::TaffyTree<WindowNodeCtx>,
    node: taffy::NodeId,
    available: taffy::Size<taffy::AvailableSpace>,
) -> Result<(), taffy::TaffyError> {
    let stack_budget = solve_stack_budget(tree, node)?;
    solve_measured_with_budget(tree, node, available, stack_budget)
}

fn solve_stack_budget(
    tree: &taffy::TaffyTree<WindowNodeCtx>,
    node: taffy::NodeId,
) -> Result<usize, taffy::TaffyError> {
    // Taffy's recursive flex/grid solve has substantially larger frames than
    // the arena walks. Budget from actual depth, not width, and keep the solve
    // on this thread so widget scopes and measurement TLS remain intact.
    let mut depth = tree.total_node_count();
    if depth > 64 {
        depth = 0;
        let mut pending = vec![(node, 1usize)];
        while let Some((node, level)) = pending.pop() {
            depth = depth.max(level);
            pending.extend(
                tree.children(node)?
                    .into_iter()
                    .map(|child| (child, level + 1)),
            );
        }
    }
    Ok(depth.saturating_mul(16 * 1024).saturating_add(128 * 1024))
}

fn solve_measured_with_budget(
    tree: &mut taffy::TaffyTree<WindowNodeCtx>,
    node: taffy::NodeId,
    available: taffy::Size<taffy::AvailableSpace>,
    stack_budget: usize,
) -> Result<(), taffy::TaffyError> {
    let span = openapp_trace::span_enter!("layout::taffy_compute");
    let result = stacker::maybe_grow(stack_budget, stack_budget.max(2 * 1024 * 1024), || {
        tree.compute_layout_with_measure(node, available, |inputs, node, mut ctx, style| {
            let mut output = taffy::compute_leaf_layout(
                inputs,
                style,
                |_, _| 0.0,
                |known, available| measure_node(known, available, node, ctx.as_deref_mut(), style),
            );
            if let Some(measure) = ctx
                .as_ref()
                .and_then(|ctx| ctx.measure.as_ref())
                .filter(|_| inputs.run_mode == taffy::RunMode::PerformLayout)
            {
                // Taffy requests baseline participants with PerformLayout.
                // Preserve the intrinsic answer for the size-equality short circuit,
                // then resolve the truthful baseline in the final known box.
                let _ = measure(MeasureInput::new(Some(output.size.width), None));
                let measured = measure(MeasureInput::new(
                    Some(output.size.width),
                    Some(output.size.height),
                ));
                output.baselines = taffy::Baselines::from_first(
                    measured
                        .first_baseline
                        .filter(|baseline| baseline.is_finite()),
                );
            }
            output
        })
    });
    openapp_trace::span_exit!(span);
    result
}

/// The shared taffy measure closure for the connected solve (window root
/// AND each scroll-content root). Consults a node's
/// [`WindowNodeCtx`] when present (a `Text`/`ChipGroup` width→`Size`
/// measure context), returning `Size::ZERO` for a measure-less
/// node (bit-equivalent to taffy's measure-less `compute_layout`).
///
/// Resolves the width to MEASURE AT honoring taffy's intrinsic-sizing
/// protocol so a shrinkable text/chip leaf has a correct min-content floor
/// (else taffy treats max-content as the floor and never shrinks it):
/// `known.width = Some(w)` → `w`; else `Definite(w)` → `w`; else
/// `MinContent` → `0.0` (maximal wrap → longest-token width); else
/// `MaxContent` → `None` (single-line / no wrap budget). The single-leaf
/// driver (`measure.rs:144`) only ran a Definite root so it never needed
/// the Min/Max split; the connected tree does, because the text leaf is a
/// flex CHILD whose shrink resolves from its intrinsic min/max widths.
fn measure_node(
    known: taffy::Size<Option<f32>>,
    available: taffy::Size<taffy::AvailableSpace>,
    _node: taffy::NodeId,
    ctx: Option<&mut WindowNodeCtx>,
    _style: &taffy::Style,
) -> taffy::Size<f32> {
    #[cfg(any(test, feature = "__test-support"))]
    if ctx.as_ref().is_some_and(|c| c.measure.is_some()) {
        LAYOUT_WORK_COUNTS.with(|c| {
            let (solves, measures) = c.get();
            c.set((solves, measures + 1));
        });
    }
    if let Some(ctx) = ctx.as_deref() {
        if let (Some((ratio, insets)), Some(measure)) = (ctx.content_aspect, ctx.measure.as_ref()) {
            return measure_content_aspect(
                known,
                available,
                _style,
                measure.as_ref(),
                ratio,
                insets,
            );
        }
    }
    match ctx.as_ref().and_then(|c| c.measure.as_ref()) {
        Some(measure) => {
            let width = match known.width {
                Some(w) => Some(w),
                None => match available.width {
                    taffy::AvailableSpace::Definite(w) => Some(w),
                    taffy::AvailableSpace::MinContent => Some(0.0),
                    taffy::AvailableSpace::MaxContent => None,
                },
            };
            let size = measure(MeasureInput::new(width, known.height)).size;
            // **P4.15.13 — whole-pixel "fits" reconciliation (G1 #6/#7
            // round-boundary + the L-INV2 max-content-width-wraps
            // containment family).** A `Text`/`ChipGroup` reports the
            // longest LINE's glyph extent as its width
            // (`intrinsic_size().width`). Shaping a box at THAT exact
            // fractional width can WRAP one more line — the reported width
            // is a hair narrower than the width that actually holds the line
            // without a soft break. So when a container sizes the leaf to
            // its reported (fits-without-wrapping) width, the leaf re-wraps
            // taller at paint than the height the container reserved:
            //   - `redx_p413_round-boundary-extra-line` — a 1-line box at
            //     the natural width re-wraps to 2 lines;
            //   - `inv_p413_layout_child_in_parent_content_box` (L-INV2) — a
            //     Start-packed Column child spills past the content box.
            // FIX: when the content FITS the proposed width WITHOUT using
            // the full budget (`size.width < budget` — it did not wrap to
            // the budget, so the reported width IS its max-content extent),
            // report a WHOLE-PIXEL width (`ceil`) and the height the leaf
            // has at that whole-pixel width, so a box of the reported width
            // holds exactly the reported height (self-consistent). When the
            // content WRAPS to the budget (`size.width >= budget`, the
            // legitimate narrow-reflow case — `redx_p413_row-shrink-rewrap-spill`,
            // `inv_p413_layout_no_overlap_siblings`), the width is honored
            // exactly so the reflow is unchanged. A definite budget that the
            // content exactly fills, and the MinContent floor, pass through.
            let budget = width.unwrap_or(f32::INFINITY);
            if size.width < budget {
                let ceil_w = size.width.ceil();
                // Re-measure the height at the whole-pixel width so the
                // (width, height) pair is consistent. `ceil_w >= size.width`
                // so the line still fits → same-or-fewer lines (never more).
                let consistent = measure(MeasureInput::new(Some(ceil_w), known.height)).size;
                // A2-02 — a NON-root leaf whose `measure_context` returns a
                // non-finite/negative size forwards its `Size` here verbatim;
                // finitize both axes through the SSOT so no `NaN`/`±Inf`/
                // negative reaches a taffy `Length` (and thence a committed
                // rect). Finite inputs are unchanged (`finitize_length` is the
                // identity on a non-negative finite value).
                taffy::Size {
                    width: finitize_length(ceil_w),
                    height: finitize_length(consistent.height),
                }
            } else {
                // `WindowNodeCtx::measure` returns `openapp_geo::Size`;
                // taffy's closure expects `taffy::Size<f32>` (the canonical
                // conversion mirrors `openapp_layout::measure::measure_text`).
                // A2-02 — finitize both axes (the `NaN`/`±Inf`/negative
                // measure lands in this else arm since the `< budget` compare
                // is false for those).
                taffy::Size {
                    width: finitize_length(size.width),
                    height: finitize_length(size.height),
                }
            }
        }
        None => taffy::Size::ZERO,
    }
}

/// Measure a replaced leaf's content ratio in the engine. Declarations and
/// available space are OUTER sizes; the ratio describes only the content.
/// No Taffy padding is stamped: a large inset must not inflate an explicit box.
fn measure_content_aspect(
    known: taffy::Size<Option<f32>>,
    available: taffy::Size<taffy::AvailableSpace>,
    style: &taffy::Style,
    measure: &dyn Fn(MeasureInput) -> Measured,
    ratio: f32,
    insets: openapp_geo::Insets,
) -> taffy::Size<f32> {
    let edges = openapp_geo::ContentInsets::new(insets);
    let reserve = edges.expand(Size::default());
    let definite = |d: taffy::Dimension, space: taffy::AvailableSpace| match d.expand() {
        taffy::ExpandedDimension::Length(v) => Some(finitize_length(v)),
        taffy::ExpandedDimension::Percent(_) => match space {
            taffy::AvailableSpace::Definite(v) => Some(finitize_length(v)),
            _ => None,
        },
        _ => None,
    };
    let width = known
        .width
        .or_else(|| definite(style.size.width, available.width));
    let height = known
        .height
        .or_else(|| definite(style.size.height, available.height));
    let proposed = width.or_else(|| match available.width {
        taffy::AvailableSpace::Definite(w) => Some(w.max(0.0)),
        taffy::AvailableSpace::MinContent => Some(0.0),
        taffy::AvailableSpace::MaxContent => None,
    });
    let natural = measure(MeasureInput::new(proposed, known.height)).size;
    let mut size = match (width, height) {
        (Some(w), Some(h)) => Size {
            width: w,
            height: h,
        },
        (Some(w), None) => Size {
            width: w,
            height: (w - reserve.width).max(0.0) / ratio + reserve.height,
        },
        (None, Some(h)) => Size {
            width: (h - reserve.height).max(0.0) * ratio + reserve.width,
            height: h,
        },
        (None, None) => {
            let width = match available.width {
                taffy::AvailableSpace::Definite(w) => natural.width.min(w.max(0.0)),
                taffy::AvailableSpace::MinContent => reserve.width,
                taffy::AvailableSpace::MaxContent => natural.width,
            };
            Size {
                width,
                height: (width - reserve.width).max(0.0) / ratio + reserve.height,
            }
        }
    };
    // Taffy applies the final clamps too; deriving from a definite clamp here
    // keeps an otherwise open partner axis proportional to the content.
    let min_w = definite(style.min_size.width.into(), available.width).unwrap_or(0.0);
    let max_w = definite(style.max_size.width.into(), available.width)
        .unwrap_or(f32::MAX)
        .max(min_w);
    let min_h = definite(style.min_size.height.into(), available.height).unwrap_or(0.0);
    let max_h = definite(style.max_size.height.into(), available.height)
        .unwrap_or(f32::MAX)
        .max(min_h);
    let w = size.width.clamp(min_w, max_w);
    if height.is_none() && w != size.width {
        size.height = (w - reserve.width).max(0.0) / ratio + reserve.height;
    }
    size.width = w;
    let h = size.height.clamp(min_h, max_h);
    if width.is_none() && h != size.height {
        size.width = ((h - reserve.height).max(0.0) * ratio + reserve.width).clamp(min_w, max_w);
    }
    size.height = h;
    taffy::Size {
        width: finitize_length(size.width),
        height: finitize_length(size.height),
    }
}

/// The direct children of `id` in the live arena, in declaration order.
fn children_of(arena: &WidgetArena, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    arena.structural_children(id, &mut out);
    out
}

/// **Eps-compare two `min_size` dimensions for the leaf-restamp
/// gate.** Returns `true` when the corrected `min_size` genuinely differs from
/// the currently-stamped one (so a `set_style` is warranted): two
/// `Length(a)`/`Length(b)` differ iff `|a − b| > LEAF_REMEASURE_EPS`; any
/// variant mismatch (a `Length` where an `Auto`/`Percent` was stamped, or vice
/// versa) always differs. The re-measure path only ever stamps `Length`, so in
/// practice this is the `Length`-vs-`Length` eps compare — but the
/// variant-mismatch arm keeps it correct if a future arm stamps otherwise.
///
/// For two sides of ONE lineage (a floor against the floor it replaces, a
/// stash against the style it stashed).
fn min_length_differs(a: impl Into<taffy::Dimension>, b: impl Into<taffy::Dimension>) -> bool {
    let (a, b): (taffy::Dimension, taffy::Dimension) = (a.into(), b.into());
    match (a.expand(), b.expand()) {
        (taffy::ExpandedDimension::Length(x), taffy::ExpandedDimension::Length(y)) => {
            (x - y).abs() > LEAF_REMEASURE_EPS
        }
        _ => a != b,
    }
}

/// The child a layout-transparent wrapper wraps, if `id` is one:
/// a node whose layout contribution is the transparent pass-through
/// (`FillContainer { pass_through: true }`). A structural placement of the
/// wrapper is handed down to it ([`ShadowTree::place_structural_child`]), and
/// the wrapper takes its flex-item fields ([`FlexItem`]).
///
/// The FIRST child: a wrapper wraps one child, and a `CrossFade`
/// lists its incoming child first; any further child (the outgoing one, while
/// the fade runs) is an overlay at the wrapper's box
/// ([`FlexItem::overlay`]).
fn transparent_child(arena: &WidgetArena, id: WidgetId) -> Option<WidgetId> {
    let w = arena.get(id)?;
    if !is_transparent_wrapper(w) {
        return None;
    }
    let mut kids = Vec::new();
    arena.structural_children(id, &mut kids);
    kids.first().copied()
}

/// Whether `w` is a layout-transparent wrapper: its layout
/// contribution is the transparent pass-through.
fn is_transparent_wrapper(w: &dyn crate::Widget) -> bool {
    matches!(
        w.taffy_style_contribution(),
        Some(crate::TaffyStyleContribution::FillContainer {
            pass_through: true,
            ..
        })
    )
}

/// How `id` sits under a layout-transparent wrapper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnderWrapper {
    /// Not under a transparent wrapper.
    No,
    /// The wrapped child of the chain of transparent wrappers whose topmost
    /// member is `top`: the node takes the wrapper's whole box.
    Wrapped {
        /// The topmost wrapper of the chain — the one on its parent's line.
        top: WidgetId,
    },
    /// A further child of a transparent wrapper (a `CrossFade`'s outgoing
    /// child while the fade runs): an overlay at the wrapper's box.
    Overlay,
}

/// How `id` sits under a layout-transparent wrapper
/// ([`UnderWrapper`]).
fn under_wrapper(
    arena: &WidgetArena,
    parent_of: &HashMap<WidgetId, WidgetId>,
    id: WidgetId,
) -> UnderWrapper {
    let Some(&parent) = parent_of.get(&id) else {
        return UnderWrapper::No;
    };
    match transparent_child(arena, parent) {
        None => UnderWrapper::No,
        Some(first) if first != id => UnderWrapper::Overlay,
        Some(_) => {
            let mut top = parent;
            while let Some(&up) = parent_of.get(&top) {
                if transparent_child(arena, up) != Some(top) {
                    break;
                }
                top = up;
            }
            UnderWrapper::Wrapped { top }
        }
    }
}

/// The parent whose line `id` sits on: its arena parent, or —
/// when `id` is the wrapped child of a chain of layout-transparent wrappers —
/// the parent of the topmost wrapper. A wrapped child is styled as if it sat
/// there bare (its fill, its main axis, its full-bleed), and the topmost
/// wrapper takes the resulting flex-item fields ([`FlexItem`]).
fn line_parent(
    arena: &WidgetArena,
    parent_of: &HashMap<WidgetId, WidgetId>,
    id: WidgetId,
) -> Option<WidgetId> {
    match under_wrapper(arena, parent_of, id) {
        UnderWrapper::Wrapped { top } => parent_of.get(&top).copied(),
        UnderWrapper::No | UnderWrapper::Overlay => parent_of.get(&id).copied(),
    }
}

/// Whether `id`'s parent places it itself: a grid cell, or a
/// structural container's pre-solve placement. Such a node keeps the box its
/// parent gives it — the same test as the contribution pass's `grid_child` /
/// `structural_child`.
fn placed_by_parent(
    arena: &WidgetArena,
    parent_of: &HashMap<WidgetId, WidgetId>,
    id: WidgetId,
) -> bool {
    let Some(contribution) = parent_of
        .get(&id)
        .and_then(|p| arena.get(*p))
        .and_then(|w| w.taffy_style_contribution())
    else {
        return false;
    };
    match contribution {
        crate::TaffyStyleContribution::GridContainer { placements, .. } => {
            placements.iter().any(|p| p.id == id)
        }
        crate::TaffyStyleContribution::StructuralContainer { children, .. } => {
            children.iter().any(|p| p.id == id)
        }
        _ => false,
    }
}

/// **A layout-transparent wrapper IS its child's box.** The fields
/// of a node's style that its parent's line reads to size and place it: its
/// preferred size and clamps, its flex share, its cross alignment, its margin,
/// its aspect.
///
/// The wrapped child is styled as if it sat on the wrapper's parent line
/// ([`line_parent`]); its flex-item fields are then moved onto the topmost
/// wrapper ([`ShadowTree::transparent_items`]), and the child — and every
/// wrapper between — takes [`Self::fill`]: the wrapper's whole box. So the
/// wrapper box is the box the child takes bare, and the child takes it.
/// The three named exceptions (the `pass_through` field's doc,
/// `TaffyStyleContribution::FillContainer`): a wrapper its grid / structural
/// parent places ([`placed_by_parent`]) and a wrapper at the solve's root keep
/// their box; a wrapper that declares its own layout keeps what it declares
/// ([`Self::keep_declared`]). The child fills the wrapper in all three.
#[derive(Clone, Debug, PartialEq)]
struct FlexItem {
    size: taffy::Size<taffy::Dimension>,
    min_size: taffy::Size<taffy::LengthPercentageAuto>,
    max_size: taffy::Size<taffy::LengthPercentageAuto>,
    flex_basis: taffy::Dimension,
    flex_grow: f32,
    flex_shrink: f32,
    align_self: Option<taffy::AlignSelf>,
    margin: taffy::Rect<taffy::LengthPercentageAuto>,
    aspect_ratio: Option<f32>,
}

impl FlexItem {
    /// The flex-item fields of `style`.
    fn of(style: &taffy::Style) -> Self {
        Self {
            size: style.size,
            min_size: style.min_size,
            max_size: style.max_size,
            flex_basis: style.flex_basis,
            flex_grow: style.flex_grow,
            flex_shrink: style.flex_shrink,
            align_self: style.align_self,
            margin: style.margin,
            aspect_ratio: style.aspect_ratio,
        }
    }

    /// Write these fields onto `style`.
    fn stamp(&self, style: &mut taffy::Style) {
        style.size = self.size;
        style.min_size = self.min_size;
        style.max_size = self.max_size;
        style.flex_basis = self.flex_basis;
        style.flex_grow = self.flex_grow;
        style.flex_shrink = self.flex_shrink;
        style.align_self = self.align_self;
        style.margin = self.margin;
        style.aspect_ratio = self.aspect_ratio;
    }

    /// The wrapped child's fields: its wrapper's whole box. The wrapper lays
    /// its child out on a row (`FillContainer`), so the child grows along it
    /// and stretches across it; a zero minimum keeps it from overflowing a box
    /// its wrapper was shrunk to (the clamps now sit on the wrapper).
    fn fill() -> Self {
        Self {
            size: taffy::Size {
                width: taffy::Dimension::auto(),
                height: taffy::Dimension::auto(),
            },
            min_size: taffy::Size {
                width: taffy::LengthPercentageAuto::length(0.0),
                height: taffy::LengthPercentageAuto::length(0.0),
            },
            max_size: taffy::Size {
                width: taffy::LengthPercentageAuto::auto(),
                height: taffy::LengthPercentageAuto::auto(),
            },
            flex_basis: taffy::Dimension::auto(),
            flex_grow: 1.0,
            flex_shrink: 1.0,
            align_self: Some(taffy::AlignSelf::STRETCH),
            margin: taffy::Rect::zero(),
            aspect_ratio: None,
        }
    }

    /// Exception 2 — the wrapper's OWN declaration `declared` wins over its
    /// child's fields: a declared size or clamp (or aspect) keeps the
    /// wrapper's whole box `own` (`dynamic(..).width(300)` is 300 wide, grow
    /// and all — the child fills it); a declared `flex_grow` / `flex_shrink` /
    /// `align_self` / `margin` keeps that field alone (`.badge(..)
    /// .align_self(Start)` hugs at the start, at its child's size).
    fn keep_declared(mut self, own: &FlexItem, declared: &crate::LayoutStyle) -> Self {
        let declares_box = declared.width.is_some()
            || declared.height.is_some()
            || declared.min_width.is_some()
            || declared.min_height.is_some()
            || declared.max_width.is_some()
            || declared.max_height.is_some()
            || declared.aspect_ratio.is_some();
        if declares_box {
            self.size = own.size;
            self.min_size = own.min_size;
            self.max_size = own.max_size;
            self.flex_basis = own.flex_basis;
            self.flex_grow = own.flex_grow;
            self.flex_shrink = own.flex_shrink;
            self.aspect_ratio = own.aspect_ratio;
        }
        if declared.flex_grow.is_some() {
            self.flex_grow = own.flex_grow;
        }
        if declared.flex_shrink.is_some() {
            self.flex_shrink = own.flex_shrink;
        }
        if declared.align_self.is_some() {
            self.align_self = own.align_self;
        }
        if declared.margin.is_some() {
            self.margin = own.margin;
        }
        self
    }

    /// A further child of a transparent wrapper (a `CrossFade`'s outgoing
    /// child): out of flow, at the wrapper's whole box.
    fn overlay(style: &mut taffy::Style) {
        Self::fill().stamp(style);
        style.position = taffy::Position::Absolute;
        style.inset = taffy::Rect {
            left: taffy::LengthPercentageAuto::length(0.0),
            top: taffy::LengthPercentageAuto::length(0.0),
            right: taffy::LengthPercentageAuto::length(0.0),
            bottom: taffy::LengthPercentageAuto::length(0.0),
        };
    }
}

/// Overlay a structural container's per-pass absolute
/// placement onto a child's shadow `taffy::Style`. Sets
/// `position: Absolute` + `inset { left, top }` from the rect origin +
/// `size: Length × Length` from the rect extent, so the connected solve
/// places the child at the EXACT parent-local rect the live
/// `__lay_out_children` returned (shadow == live byte-for-byte). The
/// child's other style fields (its container display/flex for shaping its
/// OWN descendants) are preserved; only the position + size — the fields
/// that determine the child's OWN rect within its structural parent — are
/// overwritten. The parent container node is `position: Relative` (taffy
/// default), so the child insets against the parent's (zero-padding)
/// content box, i.e. the parent-local frame the rect is expressed in.
fn apply_structural_child_placement(
    style: &mut taffy::Style,
    rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
) {
    // The parent supplies the final border-box rect, including any margin it
    // consumed. Retaining the flow margin would offset that rect a second time.
    style.margin = taffy::Rect::zero();
    style.position = taffy::Position::Absolute;
    style.inset = taffy::Rect {
        left: taffy::LengthPercentageAuto::length(rect.origin.x),
        top: taffy::LengthPercentageAuto::length(rect.origin.y),
        right: taffy::LengthPercentageAuto::auto(),
        bottom: taffy::LengthPercentageAuto::auto(),
    };
    style.size = taffy::Size {
        width: taffy::Dimension::length(rect.size.width),
        height: taffy::Dimension::length(rect.size.height),
    };
    // **Phase 5.4 — the parent's imperative rect is AUTHORITATIVE for the
    // child's own extent.** A structural child is out-of-flow (`Absolute`) and
    // occupies EXACTLY the rect its structural parent computed — so any
    // content-derived `min_size` / `max_size` the child carries must NOT clamp
    // the definite `size` set above. The P4.15.18-f no-hook leaf fallback
    // stamps `min_size = Renderable::layout(viewport)` (a CONTENT floor that
    // exists so an in-FLOW Stretch leaf stays hittable); for a `Renderable`
    // GROW leaf (`layout` returns `constraints.max`) that floor equals the FULL
    // viewport, which — if left in place — overrides the carved `size` and
    // makes every structurally-placed grow leaf fill its parent (the DevTools
    // `Splitter`/`Splitter` panes overlapping at full-window width). Clearing
    // the per-axis content min/max here makes the structural rect the sole size
    // source, exactly the intent of a parent-imperative placement. Measure-
    // context leaves (`TestBox`, `Text`) carry no such floor, so this is a
    // no-op for them; an in-flow (non-structurally-placed) leaf never reaches
    // this function, so its Stretch/hittability floor is untouched.
    style.min_size = taffy::Size {
        width: taffy::LengthPercentageAuto::auto(),
        height: taffy::LengthPercentageAuto::auto(),
    };
    style.max_size = taffy::Size {
        width: taffy::LengthPercentageAuto::auto(),
        height: taffy::LengthPercentageAuto::auto(),
    };
}

/// Canonicalize the placement-OWNED `taffy::Style`
/// fields of a structural-placement child so the dual-walk digest
/// (`ShadowTree::dual_walk_digest`) does not compare two different lifecycle
/// snapshots of them.
///
/// A child of a registered `structural_placement_containers` entry has its
/// `position`/`inset`/`size` (and the `min_size`/`max_size` the pass clears)
/// STAMPED by the POST-solve structural pass ([`apply_structural_child_placement`],
/// this exact field set). Between two dual-walk trees these fields legitimately
/// differ (the live tree keeps a prior pass's post-solve `Absolute` stamp on a
/// clean-unvisited placed child; a fresh scratch reconcile holds the pre-solve
/// flow style) — a false divergence in the fail-safe direction (see the
/// `dual_walk_digest` normalization comment). Resetting these fields to
/// `taffy::Style::default()`'s values on BOTH sides makes them format identically
/// while leaving every OTHER style field intact for the compare.
///
/// Normalize the placement-owned fields and the margin the absolute stamp
/// consumes. Only a PRE-placement margin is normalized: a nonzero margin on an
/// already absolute child remains visible as a corrupted stamp. The two functions are deliberately adjacent so
/// the field set stays in lockstep. The CONTAINER-side counterpart is
/// `normalize_own_size_stamped_style` (the same hazard for the container's own
/// `own_size` stamp).
#[cfg(any(test, debug_assertions, feature = "__test-support"))]
fn normalize_placement_owned_style(style: &mut taffy::Style) {
    // A pre-placement flow margin will be consumed by the absolute stamp.
    // Preserve an unexpected nonzero POST-placement margin: the existing
    // corruption oracle must still catch that geometry-affecting error.
    if style.position != taffy::Position::Absolute {
        style.margin = taffy::Rect::zero();
    }
    let default = <taffy::Style>::default();
    style.position = default.position;
    style.inset = default.inset;
    style.size = default.size;
    style.min_size = default.min_size;
    style.max_size = default.max_size;
}

/// Canonicalize the ONE
/// `own_size`-stamped `taffy::Style` field of a structural-placement CONTAINER
/// node so the dual-walk digest (`ShadowTree::dual_walk_digest`) does not
/// compare two different lifecycle snapshots of it. The container-side twin of
/// `normalize_placement_owned_style`.
///
/// A registered `structural_placement_containers` entry's CONTAINER node has its
/// `size` STAMPED by the POST-solve structural pass's own-size arm (the
/// `if let Some(own) = placement.own_size` block in [`ShadowTree::solve`], which
/// writes `style.size` — per-axis `Auto` (a flex-filled axis, G59) or
/// `Length` (a content-derived axis) via [`ShadowTree::own_size_pin_size`] —
/// and NOTHING else. Between two dual-walk
/// trees this one field legitimately differs (the live tree keeps a prior pass's
/// post-solve `Length × Length` stamp on a clean-unvisited container; a fresh
/// scratch reconcile holds the pre-solve flow size) — the SAME false divergence
/// in the SAME fail-safe direction as the child-side (see the `dual_walk_digest`
/// normalization comment). Resetting `size` to `taffy::Style::default()`'s value
/// on BOTH sides makes it format identically while leaving EVERY OTHER style
/// field of the container intact for the compare.
///
/// This MUST reset EXACTLY the field the own-size arm writes — `size` and NOTHING
/// else: no more (else a genuine non-size divergence on a container is masked — a
/// container that gains a real margin/padding/flex divergence must still surface),
/// no fewer (else the false divergence survives). If the own-size arm is ever
/// extended to stamp additional fields, extend this in lockstep. The arm and this
/// function are cross-documented so the field set stays aligned.
#[cfg(any(test, debug_assertions, feature = "__test-support"))]
fn normalize_own_size_stamped_style(style: &mut taffy::Style) {
    style.size = <taffy::Style>::default().size;
}

/// Derive a split
/// `layout_boundary()`'s DETACHED inner-root [`taffy::Style`] from the boundary's
/// OWN final resolved outer style + its solved box.
///
/// The inner root (minted `taffy::Style::default()` in [`ShadowTree::reconcile`],
/// styled here by [`ShadowTree::solve`]'s `(4c)` arm before each detached
/// interior solve) is the container the boundary's children lay out under in the
/// SPLIT path. It MUST present the SAME layout context to those children as the
/// CONNECTED boundary node does — else `flex_direction` / `gap` / `padding` /
/// `align_items` / `justify_content` (and a `GridContainer` boundary's ENTIRE
/// grid template) are silently replaced by taffy defaults (flex `Row`, gap `0`,
/// padding `0`, `align_items` Stretch), scrambling every padded / gapped /
/// multi-child / grid boundary the pass the split engages (council block F1-G).
///
/// **COPY-then-override (REQUIRED over field enumeration).** We CLONE the whole
/// resolved `outer` style so every INTERIOR-context field (incl. the grid
/// template `Vec`s and any future style field) rides along AUTOMATICALLY, then
/// reset ONLY the OUTER-FACING fields — the ones that matter solely to the
/// boundary's PARENT, never to how the boundary places its own children — to
/// their [`taffy::Style::default`] values, and set `size` to the solved box as
/// `Length × Length` (so `justify_content` End/SpaceBetween/Center and
/// percent-sized children resolve against the boundary's TRUE extent, not a
/// content-collapsed root box). A future style field is therefore KEPT by
/// default (the safe direction: it shapes the interior) unless it is a new
/// OUTER-facing field, in which case it must be added to the reset list below —
/// the tripwire the `(4c)`-site EQUIVALENCE-SWEEP comment names.
///
/// ── EVERY OUTER-FACING FIELD, and why it is PARENT-only (so resetting it on the
///    parentless inner root cannot change the interior solve) ──
///   • `position` / `inset`: place the boundary's OWN box within its containing
///     block. The inner root is a solve ROOT (parentless in the outer tree), so
///     its own position is `(0,0)` regardless; the re-home ((4d),
///     `absolute_rects*`) adds the boundary's committed outer origin. Reset to
///     `Relative` / `auto` = default.
///   • `margin`: offsets the boundary within its parent's line. INERT for the
///     interior; a root's margin does not inset its own content. Reset to zero.
///   • `flex_grow` / `flex_shrink` / `flex_basis`: the boundary's flex behavior
///     in its PARENT's flex line. A solve root has no flex line, so these are
///     inert — but reset (grow `0`, shrink `0`, basis `Auto`) for byte-stability
///     and to match the outer proxy pin's own grow/shrink zeroing.
///   • `align_self` / `justify_self`: how the PARENT aligns the boundary within
///     its track/line. A root aligns nothing about ITSELF. Reset to `None`.
///   • `aspect_ratio`: sizes an axis left under-determined by `size`/min/max
///     against the containing block. With a definite `Length × Length` `size`
///     both axes are determined, so it is never consulted — reset to `None`
///     defensively (a future non-`Length` inner size must not let it re-open).
///   • `grid_row` / `grid_column`: the boundary's placement within its PARENT's
///     grid. Irrelevant to a solve root. Reset to `Auto`/`Auto` = default.
///   • `size`: OVERRIDE to the solved box (`Length × Length`) — the extent the
///     interior resolves against. `min_size` / `max_size`: reset to `Auto`; the
///     SOLVED box already reflects any static `Length` clamp the outer solve
///     applied (F1-A rejects a `Percent` clamp from the split entirely), so
///     re-imposing the clamps on the root would be redundant at best and, for a
///     clamp that resolves against a now-absent parent, wrong.
///
/// INTERIOR-context fields KEPT verbatim (each shapes how CHILDREN are placed
/// INSIDE the boundary, identically in the connected and split solves): `display`
/// (Flex/Grid — a grid boundary stays Grid), `item_is_table`, `box_sizing`,
/// `overflow`, `scrollbar_width`, `padding`, `border`, `align_items`,
/// `justify_items`, `align_content`, `justify_content`, `gap`, `text_align`,
/// `flex_direction`, `flex_wrap`, `grid_template_rows`/`grid_template_columns`,
/// `grid_auto_rows`/`grid_auto_columns`/`grid_auto_flow`.
fn boundary_inner_root_style(outer: &taffy::Style, solved: Size) -> taffy::Style {
    let default = taffy::Style::default();
    let mut inner = outer.clone();
    // OUTER-FACING resets (parent-only; inert-or-wrong on the parentless root).
    inner.position = default.position;
    inner.inset = default.inset;
    inner.margin = default.margin;
    inner.flex_grow = 0.0;
    inner.flex_shrink = 0.0;
    inner.flex_basis = default.flex_basis;
    inner.align_self = default.align_self;
    inner.justify_self = default.justify_self;
    inner.aspect_ratio = default.aspect_ratio;
    inner.grid_row = default.grid_row;
    inner.grid_column = default.grid_column;
    // SIZE := the solved boundary box as `Length × Length` (the true extent the
    // interior — justify End/SpaceBetween/Center, percent children — resolves
    // against). Reset min/max to `Auto` (the solved box already reflects clamps).
    inner.size = taffy::Size {
        width: taffy::Dimension::length(solved.width),
        height: taffy::Dimension::length(solved.height),
    };
    inner.min_size = default.min_size;
    inner.max_size = default.max_size;
    inner
}

// ── P4.15.7 — `TaffyStyleContribution` → `taffy::*` translation ──────
// 1:1 with the bridge's `to_taffy_*` maps (`taffy_integration.rs:72-99`),
// re-expressed here because `openapp-widget` cannot depend on
// `openapp-layout` (inverted edge) and the contribution enums are
// `openapp-widget`-local.

/// [`crate::FlexDirection`] → `taffy::FlexDirection`, resolving the LOGICAL
/// main-axis order against the base [`LayoutDirection`].
///
/// **Logical main-axis reversal.**
/// taffy 0.7 has NO native direction support, so the embedder owns the
/// right-to-left reversal (1:1 with the carried-from-`main`
/// `openapp_layout::taffy_integration::to_taffy_flex_direction`): a logical
/// `Row` (horizontal axis) under [`LayoutDirection::Rtl`] maps to
/// `taffy::FlexDirection::RowReverse`, laying its children right→left so the
/// first logical child lands in the trailing (RIGHT) half. Under `Ltr` /
/// `Auto` a `Row` stays `taffy::FlexDirection::Row` (unchanged). `Column`
/// (vertical/block axis) is direction-INVARIANT — RTL flips only the
/// horizontal/inline axis — so it maps to `Column` regardless of `direction`.
fn to_taffy_axis_with_direction(
    axis: crate::FlexDirection,
    direction: LayoutDirection,
) -> taffy::FlexDirection {
    // Matched at home (geo's per-variant table): a new main axis is a new
    // field here, not a wildcard arm.
    openapp_geo::__private::FlexDirectionTable {
        // Logical Row reverses under RTL; Auto resolves to the Ltr default.
        row: if direction.is_rtl() {
            taffy::FlexDirection::RowReverse
        } else {
            taffy::FlexDirection::Row
        },
        // Column is direction-invariant (vertical/block main axis).
        column: taffy::FlexDirection::Column,
    }
    .pick(axis)
}

/// Mirror a child's effective horizontal cross alignment in a
/// right-to-left Column (`style.align_self`, else the column's `column_align`):
/// START ↔ END; a STRETCH child with a definite width narrower than the column
/// (which taffy places at the physical start, since it cannot stretch) → END. A
/// stretching child, a full-width one, a centred one and a baseline one are
/// unchanged — they are their own mirror.
///
/// `definite_width` — the child cannot stretch: a definite `size.width` other
/// than the full width (`Percent(1.0)`, its own mirror); for a structural
/// container only its DECLARED width counts, since its `size` is its own-size
/// pin's (a measured guess, then the stretch-tracking `Percent(1.0)`) — reading
/// the pin turned a stretching NumberField into an END-hugging one (measured).
fn mirror_column_cross_alignment(
    style: &mut taffy::Style,
    column_align: taffy::AlignItems,
    definite_width: bool,
) {
    use taffy::AlignItemsKeyword as K;
    let effective = style.align_self.unwrap_or(column_align);
    let mirrored = match effective.keyword {
        K::Start | K::FlexStart | K::SelfStart => Some(taffy::AlignSelf::END),
        K::End | K::FlexEnd | K::SelfEnd => Some(taffy::AlignSelf::START),
        K::Stretch if definite_width => Some(taffy::AlignSelf::END),
        K::Stretch | K::Center | K::Baseline => None,
    };
    if let Some(mirrored) = mirrored {
        style.align_self = Some(mirrored);
    }
}

/// [`crate::AlignItems`] → `taffy::AlignItems`.
fn to_taffy_align(align: crate::AlignItems) -> taffy::AlignItems {
    openapp_geo::__private::AlignItemsTable {
        start: taffy::AlignItems::START,
        center: taffy::AlignItems::CENTER,
        end: taffy::AlignItems::END,
        stretch: taffy::AlignItems::STRETCH,
    }
    .pick(align)
}

/// [`crate::SelfAlign`] → `taffy::AlignSelf` (CARD F2b).
///
/// The reconciler's SINGLE `align_self` translation for a declared
/// [`crate::LayoutStyle::align_self`]. `taffy::AlignSelf` is a type alias for
/// `taffy::AlignItems`, so the five variants map 1:1 onto the same cross-axis
/// placements `to_taffy_align` produces for a container's `align_items`, plus
/// `Baseline` (a per-item alignment with no container-`align_items` analog).
/// `Stretch` is the fill law `.fill()` requests (grow the item to fill its
/// line's cross axis).
pub(crate) fn self_align_to_taffy(align: crate::SelfAlign) -> taffy::AlignSelf {
    match align {
        crate::SelfAlign::Start => taffy::AlignSelf::START,
        crate::SelfAlign::Center => taffy::AlignSelf::CENTER,
        crate::SelfAlign::End => taffy::AlignSelf::END,
        crate::SelfAlign::Stretch => taffy::AlignSelf::STRETCH,
        crate::SelfAlign::Baseline => taffy::AlignSelf::BASELINE,
    }
}

/// Inverse of [`self_align_to_taffy`] — feeds a stamped taffy `align_self`
/// BACK into the taffy-free resolver, the same feed-back the W1b overlay /
/// `ScrollViewport` / `StructuralContainer` callsites already do for
/// `flex_grow`/`flex_shrink` (`FamilySizingDefaults { grow: style.flex_grow,
/// .. }`). [`resolve_child_sizing`] needs it to SEE the
/// arm's family `Stretch` stamp and drop it when a declared definite cross
/// extent makes it inert. The `FlexStart`/`FlexEnd` arms are unreachable from
/// [`self_align_to_taffy`] output but total-mapped to their logical twins so a
/// future direct taffy stamp cannot panic here.
fn taffy_to_self_align(align: taffy::AlignSelf) -> crate::SelfAlign {
    // By keyword: the overflow `safety` taffy 0.14 carries beside it does not
    // change which edge the item anchors to.
    use taffy::AlignItemsKeyword as K;
    match align.keyword {
        K::Start | K::FlexStart | K::SelfStart => crate::SelfAlign::Start,
        K::Center => crate::SelfAlign::Center,
        K::End | K::FlexEnd | K::SelfEnd => crate::SelfAlign::End,
        K::Stretch => crate::SelfAlign::Stretch,
        K::Baseline => crate::SelfAlign::Baseline,
    }
}

/// [`crate::JustifyContent`] → `taffy::JustifyContent`.
///
/// **LOGICAL main-axis anchoring under RTL — the shadow-tree half of FIX-5.**
///
/// `Start`/`End` map to the *flex-relative* `FlexStart`/`FlexEnd`, NOT the
/// *absolute* `Start`/`End`. This mirrors `openapp_layout::taffy_integration::
/// to_taffy_justify_content`, which FIX-5 moved to the flex-relative variants;
/// the shadow tree was left behind, and the shadow tree is what governs
/// committed bounds — so until now an RTL `Row` PAINTED with a reverse-blind
/// anchor even though the live layout path resolved it correctly.
///
/// The [`FlexContainer` arm](Self) already resolves the axis through
/// [`to_taffy_axis_with_direction`] (a logical `Row` under `Rtl` becomes
/// `RowReverse`), so the child ORDER reversed correctly; only the cluster
/// ANCHOR stayed physical. taffy's *absolute* `Start`/`End` are reverse-BLIND
/// (they always anchor at physical offset `0` / `free_space`), whereas
/// `FlexStart`/`FlexEnd` follow the reversed main axis — so a logical
/// `Start` now packs the cluster at the trailing (physical RIGHT) edge under
/// `Rtl`, and `End` at the leading (physical LEFT) edge.
///
/// **LTR is byte-identical.** taffy defines `FlexStart ≡ Start` and
/// `FlexEnd ≡ End` whenever `flex_direction` is NOT `RowReverse`/
/// `ColumnReverse`, which covers every logical `Row` under `Ltr`/`Auto` and
/// every `Column`. This change is therefore RTL-only by construction — pinned
/// by the non-regression arm of
/// `openapp-widgets/tests/behav_justify_start_end_rtl_anchor.rs`.
///
/// `Center` / `SpaceBetween` / `SpaceAround` / `SpaceEvenly` are axis-symmetric
/// (each distribution maps onto itself under a main-axis reversal), so they map
/// straight through and were never affected by the defect.
fn to_taffy_justify(justify: crate::JustifyContent) -> taffy::JustifyContent {
    openapp_geo::__private::JustifyContentTable {
        // Logical (flex-relative) anchoring — direction-resolved under
        // RowReverse; byte-identical to absolute Start/End under LTR.
        start: taffy::JustifyContent::FLEX_START,
        end: taffy::JustifyContent::FLEX_END,
        // Symmetric distributions — invariant under a main-axis reversal.
        center: taffy::JustifyContent::CENTER,
        space_between: taffy::JustifyContent::SPACE_BETWEEN,
        space_around: taffy::JustifyContent::SPACE_AROUND,
        space_evenly: taffy::JustifyContent::SPACE_EVENLY,
    }
    .pick(justify)
}

/// **`Container::align` ergonomic amendment** — the single-child anchor of a
/// [`crate::TaffyStyleContribution::FillContainer`] → `(align_items,
/// justify_content)` for its `Row`-flex conversion (`solve`'s `FillContainer`
/// arm).
///
/// **Anchor idiom (from the `Button::label_align` fix).** Rather than a
/// 15-arm match, resolve the alignment's normalized anchor once via
/// [`openapp_geo::Alignment::resolve_directed`] against a unit parent and a
/// zero-size child: it returns the `(ax, ay)` anchor in `[0, 1]` for EVERY
/// variant — a physical cardinal as itself in any direction, a logical
/// `Start*`/`End*` against `direction` (`StartTop` is the reading-start edge,
/// the right one in a right-to-left window) — so a future `Alignment` variant
/// is handled without a new arm.
/// `ax` is the HORIZONTAL fraction and `ay` the VERTICAL fraction.
///
/// A `Container`/… FILL is a `Row` flex, so the MAIN axis is
/// HORIZONTAL and the CROSS axis is VERTICAL:
///   • `ax` (horizontal) → `justify_content` (main-axis distribution),
///   • `ay` (vertical)   → `align_items`     (cross-axis alignment).
/// Each fraction is bucketed `< 0.25 → Start`, `< 0.75 → Center`, else `End`
/// (robust against float rounding of the `0.0`/`0.5`/`1.0` anchors). Returns
/// `(align_items, justify_content)` — the tuple order the FILL arm consumes.
///
/// `Alignment::TopLeft` → `(ax, ay) = (0.0, 0.0)` → `(Start, Start)` —
/// BYTE-IDENTICAL to the pre-amendment hardcode, so the FILL default is
/// non-breaking.
fn fill_align_to_taffy(
    align: openapp_geo::Alignment,
    direction: LayoutDirection,
) -> (taffy::AlignItems, taffy::JustifyContent) {
    let anchor = align.resolve_directed(
        openapp_geo::Size {
            width: 1.0,
            height: 1.0,
        },
        openapp_geo::Size {
            width: 0.0,
            height: 0.0,
        },
        direction,
    );
    // `ax` = horizontal fraction (→ main-axis justify_content on a Row flex);
    // `ay` = vertical fraction (→ cross-axis align_items).
    let justify = if anchor.x < 0.25 {
        taffy::JustifyContent::START
    } else if anchor.x < 0.75 {
        taffy::JustifyContent::CENTER
    } else {
        taffy::JustifyContent::END
    };
    let items = if anchor.y < 0.25 {
        taffy::AlignItems::START
    } else if anchor.y < 0.75 {
        taffy::AlignItems::CENTER
    } else {
        taffy::AlignItems::END
    };
    (items, justify)
}

/// [`openapp_geo::Insets`] → `taffy::Rect<taffy::LengthPercentage>` — 1:1
/// with `openapp_layout`'s `insets_to_taffy_padding`.
///
/// This is the SINGLE chokepoint every container's padding funnels through:
/// the `FlexContainer` arm (`Row` / `Column`) and the `FillContainer` arm
/// (`Container` / `GroupBox`, after their physical +
/// logical `padding_start`/`padding_end` have been STACKED into the physical
/// insets) both call it. Each side is routed through [`finitize_length`]
/// (`NaN` / `±Inf` / negative → `0.0`) — padding is a non-negative CSS length,
/// and taffy does NOT defend a non-finite / negative `LengthPercentage::Length`:
/// the connected solve SUBTRACTS the padding to form the content box, so a
/// `NaN` padding → `NaN` content box → `NaN` committed child rect (paint-
/// nowhere, dead hit-test), and a large-negative padding inflates the content
/// box ABOVE the border box (child origin driven backward off the box). This
/// closes the last gap where a length reached the solve unfinitized — gap
/// (flex builders + arm), margin / min / max ([`insets_to_taffy_margin`] /
/// [`dim_to_taffy`]) and the grid tracks all already floor. Flooring the
/// STACKED sum (rather than each summand) preserves the additive
/// `padding_start`/`padding_end` stacking semantics exactly.
fn insets_to_taffy(insets: openapp_geo::Insets) -> taffy::Rect<taffy::LengthPercentage> {
    let insets = openapp_geo::ContentInsets::new(insets).edges();
    taffy::Rect {
        top: taffy::LengthPercentage::length(insets.top),
        right: taffy::LengthPercentage::length(insets.right),
        bottom: taffy::LengthPercentage::length(insets.bottom),
        left: taffy::LengthPercentage::length(insets.left),
    }
}

// ── W1b — `LayoutStyle` overlay → `taffy::*` translation ──────────────
// The `Widget::layout_style()` overlay (margin / min / max) is stamped onto
// each connected node AFTER its contribution/measure style is built. These
// helpers map the overlay's `openapp_geo::Insets` / `openapp_style::Dimension`
// into the taffy field types, routing EVERY numeric through the existing
// [`finitize_length`] so a `NaN` / `±Inf` / negative overlay length cannot
// reach the solve (a non-finite `margin` / `min_size` / `max_size` makes the
// taffy distribution non-finite → the same near-infinite HANG the gap/track
// finitize guards against). The padding [`insets_to_taffy`] above finitizes
// each side the same way (via the same [`finitize_length`]); the margin map
// here does the identical flooring for the overlay's margin field.

/// [`openapp_geo::Insets`] → `taffy::Rect<taffy::LengthPercentageAuto>` (the
/// taffy `margin` field type), each side finitized via [`finitize_length`].
fn insets_to_taffy_margin(insets: openapp_geo::Insets) -> taffy::Rect<taffy::LengthPercentageAuto> {
    taffy::Rect {
        top: taffy::LengthPercentageAuto::length(finitize_length(insets.top)),
        right: taffy::LengthPercentageAuto::length(finitize_length(insets.right)),
        bottom: taffy::LengthPercentageAuto::length(finitize_length(insets.bottom)),
        left: taffy::LengthPercentageAuto::length(finitize_length(insets.left)),
    }
}

/// The MAIN flex axis a node's PARENT lays its children along, or `None` when
/// the node has no flex-line parent (root, or a parent that is not a flex
/// container). A `FlexContainer` / `FillContainer` parent establishes a flex
/// line whose MAIN axis `flex_grow` / `flex_shrink` govern, and so does a
/// `StructuralContainer`: it solves its children IN FLOW on a flex row
/// (its node's `flex_direction` is taffy's `Row` default) before its placement
/// re-stamps them, and that solve is what its placement reads. A Grid /
/// ScrollViewport / absent parent does NOT, so a flex grow/shrink override on
/// THIS node would be meaningless there (`None`).
///
/// This is the load-bearing input for the main-axis-aware
/// sizing rule (CSZ-1 / SA-ARM-1): `flex_grow` / `flex_shrink` may be zeroed to
/// honor a declared extent ONLY when that extent is on the parent's MAIN axis
/// (width for a `Row`, height for a `Column`). A `FillContainer` parent always
/// lays out as a `Row` (`style_from_contribution`'s `C::FillContainer` arm),
/// so its main axis is [`crate::FlexDirection::Row`]. RTL (`RowReverse`) is
/// still a horizontal line, so the LOGICAL main axis (width vs height) is
/// direction-invariant and need not be threaded here.
fn parent_flex_main_axis(
    arena: &WidgetArena,
    parent_of: &HashMap<WidgetId, WidgetId>,
    id: WidgetId,
) -> Option<crate::FlexDirection> {
    // w5-150 — the line a wrapped child sits on is its transparent wrapper's
    // parent's (`line_parent`).
    let parent = line_parent(arena, parent_of, id)?;
    match arena
        .get(parent)
        .and_then(|w| w.taffy_style_contribution())?
    {
        crate::TaffyStyleContribution::FlexContainer { axis, .. } => Some(axis),
        // A `Container` (`FillContainer`) always lays its child
        // out along a `Row` (`flex_direction: Row` in the `C::FillContainer`
        // arm), so its child's MAIN axis is the X axis.
        crate::TaffyStyleContribution::FillContainer { .. } => Some(crate::FlexDirection::Row),
        // w5-150 (H3) — a structural container's in-flow solve is a flex row.
        crate::TaffyStyleContribution::StructuralContainer { .. } => {
            Some(crate::FlexDirection::Row)
        }
        _ => None,
    }
}

/// Whether a declared [`openapp_style::Dimension`] is a REAL finite extent
/// (`Px` / `Percent`) as opposed to `Auto`. `Dimension::Auto` is the
/// cascade-reset default ("defer to the layout engine") and is semantically
/// identical to declaring nothing, so it must NOT trip the flex-zeroing gate
/// or override a node's size (SA-ARM-2: `.height(Dimension::Auto)` is a no-op,
/// not a collapse). `Px` and `Percent` are genuine declared extents.
fn dimension_is_definite_extent(dim: openapp_style::Dimension) -> bool {
    !matches!(dim, openapp_style::Dimension::Auto)
}

/// Whether the declared `node_sizing` pins a DEFINITE extent on the flex MAIN
/// axis its parent assigns. Used to gate the `flex_grow` / `flex_shrink`
/// zeroing so it fires ONLY when the declaration is on the axis `flex_grow`
/// actually governs — a CROSS-axis-only declaration leaves the grow-fill
/// intact (its size is honored via `style.size` + `align_self: Stretch`).
/// Returns `false` when there is no flex parent (`main_axis` is `None`) — the
/// grow/shrink override is meaningless without a flex line. `Auto`
/// declarations are excluded ([`dimension_is_definite_extent`]).
///
/// **A `min_*` is NOT a declared extent.** A minimum clamps; it never
/// stops a node from growing (CSS `min-width`). Counting it here zeroed the
/// grow of every widget whose documented size band floors through
/// `min_width`: a `container().width(300)` — whose fill reaches its child by
/// grow — left an `InlineFilePicker` at its 224 floor. The "min counts" half
/// came in with p66-airtight (c978fa8ce) alongside the main-axis gate, without
/// an argument of its own.
fn declares_main_axis_extent(
    ls: &crate::LayoutStyle,
    main_axis: Option<crate::FlexDirection>,
) -> bool {
    let Some(size) = main_axis.map(|axis| {
        openapp_geo::__private::FlexDirectionTable {
            row: ls.width,
            column: ls.height,
        }
        .pick(axis)
    }) else {
        return false;
    };
    size.is_some_and(dimension_is_definite_extent)
}

/// Whether the declared `node_sizing` pins a DEFINITE
/// (`Px`/`Percent`) size on the flex CROSS axis its parent's line governs —
/// height under a `Row` parent, width under a `Column` parent. The gate for
/// the inert-family-stretch rule in [`resolve_child_sizing`].
///
/// Deliberately NARROWER than the CSZ-1 twin [`declares_main_axis_extent`]:
/// only the exact `size` counts, never `min_*`/`max_*` — CSS Flexbox
/// stretches any **auto** cross size (min/max merely clamp the stretched
/// extent, so stretch still does real work there), while a definite cross
/// size makes stretch degenerate to flex-start. `Auto` declarations are
/// excluded ([`dimension_is_definite_extent`], SA-ARM-2), and no flex parent
/// (`None`) never fires — `align_self` is inert off a flex line.
fn declares_cross_axis_definite_extent(
    ls: &crate::LayoutStyle,
    main_axis: Option<crate::FlexDirection>,
) -> bool {
    let Some(size) = main_axis.map(|axis| {
        openapp_geo::__private::FlexDirectionTable {
            row: ls.height,
            column: ls.width,
        }
        .pick(axis)
    }) else {
        return false;
    };
    size.is_some_and(dimension_is_definite_extent)
}

/// **CARD-B SSOT — the pure flex-child grow/shrink composition RULE.**
///
/// Composes a flex child's final `(flex_grow, flex_shrink)` from three inputs,
/// with NO `taffy::*` / `openapp_style::*` dependency — plain `f32`s and
/// `Option<f32>`s so BOTH the arena reconciler (which writes `taffy::Style`) AND
/// the detached ephemeral flex path (which feeds `openapp_layout::FlexBuilder`)
/// route the exact same arithmetic:
///
/// * `base_*` — the node's FAMILY default (already on the built `taffy::Style`
///   for the reconciler: `1.0/1.0` for the FILL family, `0.0/…` for a leaf; the
///   ephemeral path derives it from the child's `taffy_style_contribution`);
/// * `decl_*` — the per-child DECLARED override from `LayoutStyle`, each
///   `Some`-gated so an unset field keeps the family default and a set value
///   WINS over it (`.fill()` grows a `Stack`; `.flex_grow(0)` un-grows a
///   `FillContainer`);
/// * `suppress_main_axis` — the CSZ-1 gate ([`declares_main_axis_extent`] /
///   [`layout_style_declares_main_axis_extent`]): `true` iff the node declares a
///   definite extent on its PARENT's MAIN axis (a `min_*` is not
///   one), which zeroes BOTH factors so the declared box wins over the flex
///   intent.
///
/// This is the ONE place the override + CSZ-1 arithmetic lives; the CARD-B
/// equivalence lock pins that the two paths cannot drift.
pub fn compose_flex_grow_shrink(
    base_grow: f32,
    base_shrink: f32,
    decl_grow: Option<f32>,
    decl_shrink: Option<f32>,
    suppress_main_axis: bool,
) -> (f32, f32) {
    let mut grow = decl_grow.unwrap_or(base_grow);
    let mut shrink = decl_shrink.unwrap_or(base_shrink);
    if suppress_main_axis {
        grow = 0.0;
        shrink = 0.0;
    }
    (grow, shrink)
}

/// **CARD-B** — public wrapper over the crate-private CSZ-1 gate
/// [`declares_main_axis_extent`], so the detached ephemeral flex path
/// (`openapp_widgets::flex_helper`) evaluates the SAME "declares a definite
/// extent on the parent's MAIN axis" predicate the reconciler's W1b overlay uses.
// AP#11-DEFERRED: exported detached-flex seam (umbrella re-export, lib.rs) pinned by the spec_red_p66 source-presence witness; downstream custom containers evaluate the same CSZ-1 predicate through it — no in-tree call site by design.
pub fn layout_style_declares_main_axis_extent(
    ls: &crate::LayoutStyle,
    main_axis: Option<crate::FlexDirection>,
) -> bool {
    declares_main_axis_extent(ls, main_axis)
}

/// **A flex child's FAMILY-default sizing facets, as
/// DATA.** The `(grow, shrink, align_self)` base a node starts from BEFORE its
/// declared [`crate::LayoutStyle`] composes on top — one row per
/// [`crate::TaffyStyleContribution`] family, returned by the ONE table
/// [`family_sizing_defaults`] and composed by the ONE resolver
/// [`resolve_child_sizing`].
///
/// Types are taffy-free (`f32` / [`crate::SelfAlign`], exactly like
/// [`compose_flex_grow_shrink`]) so the detached ephemeral flex path
/// (`openapp_widgets::flex_helper`) consumes the SAME table without a
/// dependency inversion; the arena reconciler converts `align_self` at its
/// edge via [`self_align_to_taffy`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FamilySizingDefaults {
    /// Family-default `flex_grow`.
    pub grow: f32,
    /// Family-default `flex_shrink`.
    pub shrink: f32,
    /// Family-default cross-axis `align_self` (`Some(Stretch)` for the
    /// non-root fill family; `None` ⇒ inherit the parent's `align_items`).
    pub align_self: Option<crate::SelfAlign>,
}

/// Which solve path is reading the family table.
///
/// The two paths agree on EVERY `Some(contribution)` family row; they diverge
/// on exactly ONE cell — the no-contribution measure-leaf `shrink` (see the
/// two named `None` entries in [`family_sizing_defaults`]). Making the path a
/// table INPUT turns that today-silent divergence into visible, pinned data
/// instead of a hand-maintained mirror.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizingPath {
    /// The connected arena reconciler (the per-window `taffy` shadow tree).
    Arena,
    /// The strictly detached ephemeral flex solve
    /// (`openapp_widgets::flex_helper`, item/cell templates).
    Detached,
}

/// **THE one family-defaults-as-data table.** Every
/// per-family `(grow, shrink, align_self)` literal the arena reconciler used
/// to stamp inline in `style_from_contribution` — and the detached mirror
/// `flex_helper::family_default_flex` used to hand-copy — now reads from HERE:
///
/// | family | grow | shrink | align_self |
/// |---|---|---|---|
/// | `FillContainer { pass_through: true }` — **detached only** | 0.0 | 1.0 | `Stretch` non-root / `None` at root |
/// | `FillContainer` / `ScrollViewport` / `IntrinsicFill` | 1.0 | 1.0 | `Stretch` non-root / `None` at root |
/// | `GrowSpacer` | 1.0 | 1.0 | `None` |
/// | `IntrinsicLeaf` / `FixedSpacer` | 0.0 | 0.0 | `None` |
/// | `FlexContainer` / `GridContainer` / `StructuralContainer` | 0.0 | 1.0 | `None` |
/// | `None` (measure leaf) — **arena** | 0.0 | **1.0** | `None` |
/// | `None` (measure leaf) — **detached** | 0.0 | **0.0** | `None` |
///
/// The fill family cross-fills by default (`Stretch`); at the window ROOT
/// `align_self` is inert (no parent flex line) and
/// the table emits `None` to make the byte-identity with the old root arms
/// explicit. The TABLE row is the base only — [`resolve_child_sizing`]'s
/// inert-family-stretch rule drops a family `Stretch` that a declared definite
/// CROSS extent makes inert, so the table stays declaration-free while the
/// degenerate flex-start case cannot silently defeat a parent's `align_items`. `GrowSpacer` grows but does not cross-fill (its cross extent
/// stays 0). `IntrinsicLeaf`/`FixedSpacer` carry a definite `Length × Length`
/// box and neither grow nor Taffy-shrink (the DEFECT-A floor).
/// `FlexContainer`/`GridContainer`/`StructuralContainer` keep taffy's in-flow
/// default `0.0/1.0`.
///
/// **The TWO NAMED `None`-leaf entries (the load-bearing
/// decision).** The no-contribution measure leaf diverges by path, ON PURPOSE
/// and AS PINNED DATA (behavioral unification is out of S4 scope):
/// * **arena** `shrink 1.0` — the leaf must stay MAIN-axis shrinkable so a
///   Row/Column resolves it to the proposed width and the measure context
///   REWRAPS there (the `redx_p413_row-shrink-rewrap-spill` greening; the
///   reconciler's measure-context block);
/// * **detached** `shrink 0.0` — the ephemeral leaf's pre-measured intrinsic
///   is pinned tight (`min == max`), the CARD-B tight-constraint contract.
/// Both tuples are locked by the table-tuple unit test
/// (`unit_ssot_family_sizing_defaults_table.rs`).
pub fn family_sizing_defaults(
    contribution: Option<&crate::TaffyStyleContribution>,
    is_root: bool,
    path: SizingPath,
) -> FamilySizingDefaults {
    use crate::TaffyStyleContribution as C;
    match contribution {
        // ── sizing-ssot-01 (S1) — the DETACHED pass-through hug entry. ──────
        // A transparent reactive wrapper (`Dynamic`/`ReactiveBranch`,
        // `pass_through: true`) on the DETACHED ephemeral path is always the
        // CHILDLESS shape (a mounted wrapper cannot occur there — its `paint`
        // is a no-op; it renders only via the arena `children()` recursion),
        // so its fill intent is unknowable and the base is HUG: grow 0 (hug
        // main), shrink 1 (hug means grow 0, NOT shrink 0 — D3), cross
        // `align_self: Stretch` kept (visually inert; preserves the
        // scroll-wrap/severance contract). This entry is the parity anchor the
        // arena arm's childless wrapper is pinned EQUAL to (the
        // `C::FillContainer` arm stamps grow 0 for a transparent wrapper; with a
        // child the wrapper takes the child's flex-item style, w5-150).
        //
        // The ARENA cell deliberately stays on the FILL row below — PERMANENTLY,
        // not just at -01: a pass-through wrapper's arena grow is NOT a blanket
        // table cell at all: the `C::FillContainer` arm stamps hug for a
        // childless wrapper, and a wrapper with a child takes the child's whole
        // flex-item style (w5-150, `FlexItem`) — `fam.shrink`/`fam.align_self`
        // from this fill row reach only the childless wrapper.
        Some(C::FillContainer {
            pass_through: true, ..
        }) if path == SizingPath::Detached => FamilySizingDefaults {
            grow: 0.0,
            shrink: 1.0,
            align_self: if is_root {
                None
            } else {
                Some(crate::SelfAlign::Stretch)
            },
        },
        // The FILL family: grow-to-fill on the main axis, cross-fill via
        // `Stretch` off-root (inert + omitted at the root, whose definite
        // viewport pin governs).
        Some(C::FillContainer { .. }) | Some(C::ScrollViewport { .. }) | Some(C::IntrinsicFill) => {
            FamilySizingDefaults {
                grow: 1.0,
                shrink: 1.0,
                align_self: if is_root {
                    None
                } else {
                    Some(crate::SelfAlign::Stretch)
                },
            }
        }
        Some(C::GrowSpacer) => FamilySizingDefaults {
            grow: 1.0,
            shrink: 1.0,
            align_self: None,
        },
        Some(C::FixedSpacer { .. }) => FamilySizingDefaults {
            grow: 0.0,
            shrink: 0.0,
            align_self: None,
        },
        Some(C::FlexContainer { .. })
        | Some(C::GridContainer { .. })
        | Some(C::StructuralContainer { .. }) => FamilySizingDefaults {
            grow: 0.0,
            shrink: 1.0,
            align_self: None,
        },
        // ── The TWO NAMED None-leaf entries (§D8) — co-located, divergent by
        //    design; see the rustdoc table above. ─────────────────────────────
        None => match path {
            // ARENA measure leaf: shrinkable (rewrap contract).
            SizingPath::Arena => FamilySizingDefaults {
                grow: 0.0,
                shrink: 1.0,
                align_self: None,
            },
            // DETACHED measure leaf: intrinsic-tight (CARD-B contract).
            SizingPath::Detached => FamilySizingDefaults {
                grow: 0.0,
                shrink: 0.0,
                align_self: None,
            },
        },
    }
}

/// **THE builder-default cross-align policy const.**
/// The single source of the cross-axis alignment a bare
/// `openapp_widgets::column()` / `row()` seeds into its stored
/// `align: AlignItems` field (via the `openapp_widgets::flex_helper`
/// `style_to_align` mapping — the builders' field is an
/// `openapp_layout::AlignItems`, which this crate cannot name in production
/// code: `openapp-layout` depends on `openapp-widget`, not the reverse).
///
/// Deliberately typed as the contribution-side vocabulary
/// [`crate::AlignItems`] — the one cross-align type that CAN express
/// `Stretch` and that co-locates with [`family_sizing_defaults`] /
/// [`resolve_child_sizing`] — so that this ONE value is `Stretch` (flexbox
/// parity) and reaches BOTH production paths at once through the stored
/// field: the
/// retained arena path (`FlexContainer { align }` → `to_taffy_align` → the
/// connected solve) and the detached ephemeral path
/// (`constrain_child_for_flex`'s `Stretch` branch). The sanctioned opt-outs
/// — explicit `.align(AlignItems::Start)`, child `.align_self(Start)`, a
/// declared cross extent — pre-existed the flip and keep winning, in that
/// precedence order (pinned by `behav_s3_stretch_optout_precedence_pin`).
///
/// `openapp_widgets::Container` is deliberately NOT sourced from this const:
/// its `align` field is an `openapp_geo::Alignment` child-*anchor* (which
/// cannot express `Stretch` at all — see `fill_align_to_taffy`), and its
/// cross-stretch story rides the FillContainer `Option<Alignment>` regime
/// plus the [`family_sizing_defaults`] table, never this
/// const.
pub const DEFAULT_FLEX_CROSS_ALIGN: crate::AlignItems = crate::AlignItems::Stretch;

/// **The CSZ-1 exception policy, as DATA.**
/// Whether [`resolve_child_sizing`] applies the CSZ-1 main-axis grow/shrink
/// suppression (the retired `suppress_flex_on_declared_main_axis` behavior) —
/// the formerly-implicit "which arms call the suppress helper" split, now a
/// greppable enum argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Csz1Policy {
    /// The default: a declared definite extent (a `min_*` is not one)
    /// on the parent's MAIN axis zeroes `flex_grow`/`flex_shrink` so the declared box WINS over the
    /// flex intent (`container().width(200)` in a Row honors 200 even with
    /// `.fill()`; a `FillContainer`/`ScrollViewport` stops growing past its
    /// declared main extent). Applied by the generic W1b overlay and the
    /// `C::ScrollViewport` arm (whose clip box is genuinely
    /// size-authoritative).
    Suppress,
    /// The `C::StructuralContainer` F1-D exception: a structural boundary
    /// (Stack/Sidebar/Splitter/…) that declares a `Length × Length` size via
    /// SWEEP-01 must keep taffy's DEFAULT `flex_shrink 1.0` so it stays
    /// SHRINK-CAPABLE — the boundary definiteness predicate
    /// classifies such a declared-but-shrinkable boundary as OUTER-DRIVEN and
    /// EXCLUDES it from the boundary-split freeze, so it compresses under
    /// over-full sibling pressure exactly like an unflagged box (witness
    /// `inv_p71_boundary_shrink_outer_pressure_warm_cold_equal`). Zeroing its
    /// shrink would freeze it uncompressed → warm ≠ cold.
    SkipShrinkableBoundary,
}

/// The final `(grow, shrink, align_self)` a flex
/// child participates in its parent's flex line with, returned by the ONE
/// composition point [`resolve_child_sizing`]. Taffy-free like its inputs; the
/// arena converts `align_self` via [`self_align_to_taffy`], the detached path
/// consumes the native [`crate::SelfAlign`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedChildSizing {
    /// Final `flex_grow`.
    pub grow: f32,
    /// Final `flex_shrink`.
    pub shrink: f32,
    /// Final cross-axis `align_self` (declared beats family; `None` ⇒ inherit
    /// the parent's `align_items`).
    pub align_self: Option<crate::SelfAlign>,
}

/// **THE one flex-child sizing composition point.**
/// Composes a child's final `(grow, shrink, align_self)` from its FAMILY base
/// ([`family_sizing_defaults`]) ∘ its DECLARED [`crate::LayoutStyle`] ∘ the
/// CSZ-1 main-axis suppression ([`Csz1Policy`]):
///
/// * grow/shrink — seeded on the CARD-B SSOT [`compose_flex_grow_shrink`]
///   (declared `Some`-gated over family; CSZ-1 zeroes both when it fires);
/// * CSZ-1 — fires iff `csz1` is [`Csz1Policy::Suppress`] AND the node
///   declares a definite extent on its PARENT's MAIN axis (a `min_*`
///   is not one)
///   ([`declares_main_axis_extent`]; `Auto` excluded; no flex parent never
///   fires). This IS the retired `suppress_flex_on_declared_main_axis`
///   behavior — the [`Csz1Policy::SkipShrinkableBoundary`] path is the
///   `C::StructuralContainer` arm's documented no-suppress exception,
///   expressed as data rather than an omitted call;
/// * `align_self` — declared beats family (the Some-gated composition the W1b
///   overlay used to do inline via `apply_declared_flex_overrides`), with ONE
///   refinement — **the inert-family-stretch rule**: a FAMILY
///   `Stretch` is dropped to `None` (inherit the parent's `align_items`) when
///   the node declares a definite extent on the parent's CROSS axis
///   ([`declares_cross_axis_definite_extent`]). Stretch exists to cross-fill
///   an auto cross size; with a definite one, CSS/taffy stretch does no work
///   and only degenerates to flex-start — silently defeating a parent's
///   declared `Center`/`End` (the Sonata top-bar-divider bug class). A
///   DECLARED `.align_self(Stretch)` is never dropped (declarations always
///   win), min/max-only clamps keep the family stretch (it still does real
///   work, clamped), and parents that declare no `align` are byte-identical
///   (their child-facing default `Stretch` degenerates to the same
///   flex-start). Pinned by `unit_ssot_inert_family_stretch_rule` +
///   `behav_inert_family_stretch_defers_to_parent_align`.
///
/// This is how a node participates in its PARENT's flex line — a concern
/// ORTHOGONAL to how the node sizes ITSELF, and UNIFORM across every in-flow
/// path: the generic W1b overlay, the `C::StructuralContainer` and
/// `C::ScrollViewport` arms (which the suppressed overlay cannot reach), and
/// the detached ephemeral solve (`flex_helper::constrain_child_ephemeral`)
/// ALL route through this one function, so the override + CSZ-1 + align
/// composition cannot drift between paths (the G11 / CARD-B drift class).
///
/// Callsite ordering contract (unchanged from the retired helpers): run AFTER
/// the arm's `size`/`min`/`max` stamps — a definite `style.size` is a flex
/// BASIS taffy would still grow past without the CSZ-1 zeroing.
pub fn resolve_child_sizing(
    family: FamilySizingDefaults,
    declared: &crate::LayoutStyle,
    parent_main_axis: Option<crate::FlexDirection>,
    csz1: Csz1Policy,
) -> ResolvedChildSizing {
    // CSZ-1 gate: policy says Suppress AND the declaration is on the parent's
    // MAIN axis. The zeroing itself is `compose_flex_grow_shrink`'s
    // `suppress_main_axis` branch — ONE zeroing site.
    let suppress = matches!(csz1, Csz1Policy::Suppress)
        && declares_main_axis_extent(declared, parent_main_axis);
    let (grow, shrink) = compose_flex_grow_shrink(
        family.grow,
        family.shrink,
        declared.flex_grow,
        declared.flex_shrink,
        suppress,
    );
    // ── sizing-ssot-43 — the inert-family-stretch rule. A FAMILY `Stretch`
    // that cannot stretch (declared definite CROSS extent) is dropped so the
    // child inherits its parent's `align_items` instead of the CSS degenerate
    // flex-start. Keys on `Stretch` SPECIFICALLY and only on the FAMILY base —
    // a declaration always survives (see the rustdoc above).
    let family_align = match family.align_self {
        Some(crate::SelfAlign::Stretch)
            if declared.align_self.is_none()
                && declares_cross_axis_definite_extent(declared, parent_main_axis) =>
        {
            None
        }
        other => other,
    };
    ResolvedChildSizing {
        grow,
        shrink,
        align_self: declared.align_self.or(family_align),
    }
}

/// [`openapp_style::Dimension`] → `taffy::Dimension` (the `size` field
/// type). The `Px` arm is finitized via [`finitize_length`] (`NaN` / `±Inf` /
/// negative → `0.0`); the `Percent` arm is guarded the SAME way
/// ([`openapp_geo::finitize_length`]) so neither can drive a non-finite or negative extent
/// into the solve. `Auto` ⇒ `Auto`. The variant match lives in
/// `openapp-style` (`__private::lower_dimension`), which cannot name taffy.
fn dim_to_taffy(dim: openapp_style::Dimension) -> taffy::Dimension {
    openapp_style::__private::lower_dimension(
        dim,
        |v| taffy::Dimension::length(finitize_length(v)),
        |f| taffy::Dimension::percent(finitize_length(f)),
        taffy::Dimension::auto,
    )
}

/// [`openapp_style::Dimension`] → `taffy::LengthPercentageAuto` (the
/// `min_size` / `max_size` field type — taffy 0.14 types the clamps apart from
/// `size`). Guarded exactly as [`dim_to_taffy`]; `Auto` ⇒ `Auto` (no floor / no
/// ceiling).
fn clamp_to_taffy(dim: openapp_style::Dimension) -> taffy::LengthPercentageAuto {
    openapp_style::__private::lower_dimension(
        dim,
        |v| taffy::LengthPercentageAuto::length(finitize_length(v)),
        |f| taffy::LengthPercentageAuto::percent(finitize_length(f)),
        taffy::LengthPercentageAuto::auto,
    )
}

/// The widest and the tallest box an aspect ratio may ask for: a ratio outside
/// `1 / ASPECT_RATIO_LIMIT ..= ASPECT_RATIO_LIMIT` is degenerate. Finiteness
/// alone is not enough — the engine DERIVES an axis by dividing or multiplying
/// by the ratio, so `80 / f32::MIN_POSITIVE` is `inf`. Within this band a
/// derived axis stays finite for any declared length up to `~3e32` px.
const ASPECT_RATIO_LIMIT: f32 = 1e6;

/// [`crate::LayoutStyle::aspect_ratio`] → taffy's `aspect_ratio`, hardened:
/// only a finite ratio within `1 / ASPECT_RATIO_LIMIT ..= ASPECT_RATIO_LIMIT`
/// survives. `NaN` / `±Inf` / `≤ 0` / out-of-band resolve to `None` (no
/// ratio), so a degenerate ratio can never derive a `NaN`, zero or infinite
/// axis in the solve.
fn aspect_ratio_to_taffy(ratio: Option<f32>) -> Option<f32> {
    ratio.filter(|r| (1.0 / ASPECT_RATIO_LIMIT..=ASPECT_RATIO_LIMIT).contains(r))
}

/// Is a taffy
/// [`taffy::Dimension`] NON-outer-driven (its resolved px does NOT depend on
/// the parent/viewport box)? `Length` (a fixed px) and `Auto` (no clamp — the
/// (4b) proxy resets the field to `Auto` anyway) are non-outer-driven; a
/// `Percent` is OUTER-DRIVEN (its resolved px = fraction × parent extent, which
/// an outer resize changes). Used by the definiteness predicate to REJECT a
/// boundary whose OWN `min_size`/`max_size` carries a `Percent` clamp on either
/// axis: such a clamp can become active at one viewport and inactive at another,
/// so the boundary's SOLVED box changes with the outer viewport while the (4b)
/// proxy would FREEZE it at the first-recorded clamped value (warm ≠ cold — the
/// F1-A defect). A static `Length` clamp is eligible because `solve()` records
/// the CLAMPED resolved box and the pin stamps exactly that clamped value (with
/// min/max reset to `Auto`), so the pinned box equals the clamped truth and can
/// never diverge.
#[inline]
fn dim_non_outer_driven(d: impl Into<taffy::Dimension>) -> bool {
    !matches!(d.into().expand(), taffy::ExpandedDimension::Percent(_))
}

/// Compose an overlay `min` with the reconciler's existing per-axis content
/// floor: take the LARGER (the overlay min must never weaken the content
/// floor stamped at the no-hook-leaf / grid-leaf path). `Auto` is treated as
/// "no floor" (the smaller), so an `Auto` on either side yields the other.
/// Two comparable `Length`s (or two `Percent`s) take the max; a mixed
/// `Length`/`Percent` pair cannot be compared at stamp time (the percent's
/// resolved px depends on the parent box, unknown here), so the EXISTING
/// content floor is kept authoritative.
fn compose_min_floor(
    existing: taffy::LengthPercentageAuto,
    overlay: taffy::LengthPercentageAuto,
) -> taffy::LengthPercentageAuto {
    use taffy::ExpandedLengthPercentageAuto as E;
    match (existing.expand(), overlay.expand()) {
        (E::Auto, _) => overlay,
        (_, E::Auto) => existing,
        (E::Length(a), E::Length(b)) => taffy::LengthPercentageAuto::length(a.max(b)),
        (E::Percent(a), E::Percent(b)) => taffy::LengthPercentageAuto::percent(a.max(b)),
        // Mixed Length/Percent — keep the existing content floor.
        _ => existing,
    }
}

// ── P4.15.8 — grid container/child `taffy::*` translation ────────────
// 1:1 with the bridge's `grid_track_to_taffy` / `grid_track_to_minmax`
// (`layout_ctx.rs:1246-1303`) + `grid_leaf_style` (`:1161-1211`),
// re-expressed here because `openapp-widget` cannot depend on
// `openapp-layout` (inverted edge) and the contribution enums are
// `openapp-widget`-local.

/// Absolute hard ceiling for a clamped grid line index AND a clamped span —
/// the connected-solve twin of the bridge's `GRID_MAX_LINE`. Chosen so a
/// worst-case placement (a child anchored at the ceiling line spanning the
/// ceiling number of tracks) keeps the resulting Taffy end line
/// `(line + 1) + span` comfortably below `i16::MAX` (32767), making the
/// `as i16` / `as u16` conversions in [`grid_leaf_shadow_style`] total (no
/// silent wrap, no negative line, no truncation-to-zero span) AND bounding
/// the implicit-track allocation taffy performs for an out-of-range cell
/// (an in-range column index of millions would otherwise force millions of
/// implicit tracks — an O(index) memory blow-up). MUST stay in lockstep
/// with the bridge `GRID_MAX_LINE` so the two paths cannot drift.
const GRID_MAX_LINE: usize = 4096;

/// Per-axis implicit-track budget added above the declared track count —
/// the connected-solve twin of the bridge's `GRID_IMPLICIT_TRACK_BUDGET`.
const GRID_IMPLICIT_TRACK_BUDGET: usize = 256;

/// Maximum `MinMax` nesting depth honored on the connected path — the twin
/// of the bridge's `GRID_MINMAX_MAX_DEPTH`. Past this the over-deep
/// remainder collapses to the unconstrained `Auto` track so a
/// pathologically-deep `MinMax(MinMax(MinMax(...)))` tower cannot
/// stack-overflow the recursive track map.
const GRID_MINMAX_MAX_DEPTH: usize = openapp_geo::grid_limits::MINMAX_MAX_DEPTH;

/// Clamp a 0-based cell index into a sane, cast-safe range relative to the
/// declared track count — the connected-solve twin of the bridge's
/// `clamp_grid_cell_index`. Ceiling = `declared + budget`, capped at the
/// absolute [`GRID_MAX_LINE`]. A clamp (not a panic) keeps the infallible
/// connected solve total.
fn clamp_grid_cell_index(index: usize, declared_tracks: usize) -> usize {
    let ceiling = declared_tracks
        .saturating_add(GRID_IMPLICIT_TRACK_BUDGET)
        .min(GRID_MAX_LINE);
    index.min(ceiling)
}

/// Clamp a span into `[1, GRID_MAX_LINE]` — the connected-solve twin of the
/// bridge's `clamp_grid_span`. Prevents a `Span(0)` (which makes taffy slice
/// an empty `(K+1)..K` track range and PANIC) and an over-`u16` span. The
/// `.max(1)` post-cast floor at the emit site is the belt-and-suspenders
/// guard against a span that is an exact multiple of 65536 truncating to 0.
fn clamp_grid_span(span: usize) -> usize {
    span.clamp(1, GRID_MAX_LINE)
}

/// The parent-grid context a grid CHILD node needs: its real-id-keyed
/// cell placement + the parent's track lists (for the per-axis intrinsic
/// gate). Built by the reconciler from the parent's
/// [`crate::TaffyStyleContribution::GridContainer`] contribution.
struct GridChildLeaf {
    placement: crate::GridChildPlacement,
    columns: Vec<crate::GridTrackContribution>,
    rows: Vec<crate::GridTrackContribution>,
}

impl GridChildLeaf {
    /// The grid child's leaf in the window's direction: under Rtl the
    /// columns are the mirrored template
    /// ([`grid_directed_columns`]) and the placement's column is its mirror
    /// in it (`count − column − span`, on the SAME clamped column/span the
    /// leaf stamp uses), so the child's cell is the mirror of its Ltr cell.
    /// Under Ltr it is the parent's placement and tracks unchanged.
    fn directed(
        placement: crate::GridChildPlacement,
        columns: &[crate::GridTrackContribution],
        placements: &[crate::GridChildPlacement],
        rows: Vec<crate::GridTrackContribution>,
        direction: LayoutDirection,
    ) -> Self {
        if !direction.is_rtl() {
            return Self {
                placement,
                columns: columns.to_vec(),
                rows,
            };
        }
        let count = grid_mirror_column_count(columns, placements);
        let column = clamp_grid_cell_index(placement.column, columns.len());
        let span = clamp_grid_span(placement.col_span);
        Self {
            placement: crate::GridChildPlacement {
                column: count - column - span,
                col_span: span,
                ..placement
            },
            columns: grid_directed_columns(columns, placements, direction),
            rows,
        }
    }
}

/// The column count a grid mirrors about under Rtl:
/// its declared tracks, widened to the furthest placed column (the implicit
/// tracks taffy appends), each column / span clamped exactly as
/// [`grid_leaf_shadow_style`] clamps it. Every placement then satisfies
/// `column + span <= count`, so its mirror `count − column − span` is a cell.
fn grid_mirror_column_count(
    columns: &[crate::GridTrackContribution],
    placements: &[crate::GridChildPlacement],
) -> usize {
    placements.iter().fold(columns.len(), |count, p| {
        let end = clamp_grid_cell_index(p.column, columns.len())
            .saturating_add(clamp_grid_span(p.col_span));
        count.max(end)
    })
}

/// The column template a grid lays out in
/// `direction`: under Ltr its declared tracks; under Rtl the declared tracks
/// padded with the `Auto` tracks taffy would append implicitly (up to
/// [`grid_mirror_column_count`]) and reversed, so logical column `c` is the
/// physical track `count − 1 − c` (the twin of Row → RowReverse).
fn grid_directed_columns(
    columns: &[crate::GridTrackContribution],
    placements: &[crate::GridChildPlacement],
    direction: LayoutDirection,
) -> Vec<crate::GridTrackContribution> {
    if !direction.is_rtl() {
        return columns.to_vec();
    }
    let count = grid_mirror_column_count(columns, placements);
    let mut tracks = columns.to_vec();
    tracks.resize(count, crate::GridTrackContribution::Auto);
    tracks.reverse();
    tracks
}

/// [`crate::GridTrackContribution`] → `taffy::TrackSizingFunction` — the
/// CSS shortcut equivalences the bridge's `grid_track_to_taffy` uses:
/// `Px(v)` → `minmax(Fixed(v), Fixed(v))`, `Fr(v)` → `minmax(0,
/// Fraction(v))`, `Auto` → `minmax(Auto, Auto)`, `MinMax(min, max)` →
/// recursively map both bounds.
fn grid_track_to_taffy<S: taffy::CheapCloneStr>(
    t: &crate::GridTrackContribution,
) -> taffy::GridTemplateComponent<S> {
    taffy::GridTemplateComponent::Single(grid_track_to_minmax(t))
}

/// Map a [`crate::GridTrackContribution`] to its `(min, max)`
/// sizing-function pair (1:1 with the bridge's `grid_track_to_minmax`).
///
/// **FIX (grid_gap-3 / grid_gap-5) — totality.** The `Px` / `Fr` arms are
/// finitized via [`finitize_length`] (the connected-solve twin of the
/// bridge's FIX-6): a `Px(Inf)` no longer leaks a non-finite track length
/// into committed bounds, and a `Fr(NaN)` / `Fr(-Inf)` / negative-fraction
/// weight — which makes taffy's "11.7 Expand Flexible Tracks" loop NEVER
/// converge (a near-infinite HANG) — collapses to a finite `>= 0` weight.
/// The `MinMax` recursion is depth-bounded by [`GRID_MINMAX_MAX_DEPTH`]
/// (the twin of the bridge's `grid_track_to_minmax_bounded`) so an
/// adversarial deeply-nested `MinMax` tower returns a finite `taffy::MinMax`
/// rather than overflowing the stack.
fn grid_track_to_minmax(
    t: &crate::GridTrackContribution,
) -> taffy::MinMax<taffy::MinTrackSizingFunction, taffy::MaxTrackSizingFunction> {
    grid_track_to_minmax_bounded(t, 0)
}

/// Depth-tracked inner of [`grid_track_to_minmax`].
fn grid_track_to_minmax_bounded(
    t: &crate::GridTrackContribution,
    depth: usize,
) -> taffy::MinMax<taffy::MinTrackSizingFunction, taffy::MaxTrackSizingFunction> {
    use taffy::{MaxTrackSizingFunction, MinTrackSizingFunction};
    match t {
        crate::GridTrackContribution::Px(v) => {
            // FIX-6 twin — sanitize the track LENGTH before taffy. A
            // non-finite / negative `Px` (e.g. a widget computing a NaN/Inf
            // size) is finitized to a finite, non-negative length.
            let v = finitize_length(*v);
            taffy::MinMax {
                min: MinTrackSizingFunction::length(v),
                max: MaxTrackSizingFunction::length(v),
            }
        }
        crate::GridTrackContribution::Fr(v) => taffy::MinMax {
            // w3-31 — `minmax(0, fr)`, not CSS's `minmax(auto, fr)`: grid
            // cells carry their measure (so a grid that sizes itself reads an
            // Fr column's max-content), and an `auto` minimum would then let
            // a cell's content widen its Fr column inside a DEFINITE split —
            // the pinned P4.15.8 contract is that an Fr split divides the box
            // by weight alone (`fr_split`: 100 / 300, content overflowing its
            // cell rather than moving the seam).
            min: MinTrackSizingFunction::length(0.0),
            // FIX-6 twin — sanitize the FRACTION before taffy. A `Fr(NaN)` /
            // `Fr(-Inf)` / negative-fraction weight makes taffy's "11.7
            // Expand Flexible Tracks" distribution loop NEVER converge (the
            // NaN/negative weight breaks the free-space comparison) — a
            // near-infinite HANG (not a panic). `finitize_length` collapses
            // any non-finite / negative weight to a finite `>= 0` value (a
            // 0-weight `Fr` track simply receives no free space — safe).
            max: MaxTrackSizingFunction::fr(finitize_length(*v)),
        },
        crate::GridTrackContribution::Auto => taffy::MinMax {
            min: MinTrackSizingFunction::auto(),
            max: MaxTrackSizingFunction::auto(),
        },
        // Nested MinMax collapses to the outer min/max — the bridge's
        // recursion takes the inner min's MIN and the inner max's MAX.
        crate::GridTrackContribution::MinMax(min_t, max_t) => {
            if depth >= GRID_MINMAX_MAX_DEPTH {
                // Over-deep tower — collapse to the unconstrained Auto bound
                // rather than descend further (FIX: totality).
                return taffy::MinMax {
                    min: MinTrackSizingFunction::auto(),
                    max: MaxTrackSizingFunction::auto(),
                };
            }
            let inner_min = grid_track_to_minmax_bounded(min_t, depth + 1);
            let inner_max = grid_track_to_minmax_bounded(max_t, depth + 1);
            taffy::MinMax {
                min: inner_min.min,
                max: inner_max.max,
            }
        }
    }
}

/// Whether EVERY track a child spans on one axis is `Auto`-max — the
/// per-axis intrinsic gate (1:1 with the bridge's `span_is_intrinsic`,
/// `layout_ctx.rs:973-978`): a span past the declared track list rides
/// taffy's implicit `Auto` tracks, counted as intrinsic via the
/// `None ⇒ true` arm (the implicit-track contract, fixture 6).
fn span_is_intrinsic(tracks: &[crate::GridTrackContribution], start: usize, span: usize) -> bool {
    (start..start + span.max(1)).all(|i| match tracks.get(i) {
        Some(t) => t.max_is_auto(),
        None => true, // implicit track ⇒ Auto-max
    })
}

/// Build a grid child's leaf `taffy::Style` — 1:1 with the bridge's
/// `grid_leaf_style` (`layout_ctx.rs:1161-1211`): `size: Auto × Auto`,
/// the declared `grid_column` / `grid_row` placement (Taffy lines are
/// 1-based, so 0-based cell `c` anchors at line `c + 1`; the `end` is a
/// `Span(n)`), and a per-axis `min_size` content floor stamped ONLY on an
/// intrinsic (`Auto`-max) axis. `content` is the child's intrinsic size
/// from its measure context (`None` ⇒ no floor on either axis — the
/// measure-less leaf, byte-identical to a `child_at` caller).
/// The per-axis `Auto`-track CONTENT FLOOR for a grid
/// child, sourced FIRST-CLASS from the child widget's own intrinsic.
///
/// 1:1 with the live grid driver's per-child pre-measure
/// (`Grid::__lay_out_children` → `compute_child_layouts_from_arena`, which
/// runs each child's `Renderable::layout` at loose constraints and threads
/// the result as the leaf's `min_size`), but sourced from the connected-tree
/// style hooks instead of a separate per-container solve:
/// - a content/theme/width-dependent leaf (Mechanism B) reports its
///   max-content / single-line extent via `measure_context(theme)(None)`
///   (the measure-context contract);
/// - a theme- and width-independent intrinsic leaf (Mechanism A —
///   `Avatar`/`ProgressSpinner`/`Badge`) has NO measure context, so its
///   floor is its rigid [`crate::IntrinsicSize`] size —
///   the SAME pre-measure the bridge's loose `layout` froze. Without this
///   arm a Mechanism-A leaf in an `Auto` cell would carry `min_size: Auto`
///   (no floor) and collapse to 0, diverging from the live driver.
///
/// The floor is gated per-axis by `grid_leaf_shadow_style` (`Length` only
/// on an intrinsic / `Auto`-max track; `Auto` on a fixed `Px` / flexible
/// `Fr` axis), so this never overflows a leaf past a fixed cell.
fn grid_child_content_floor(
    arena: &WidgetArena,
    id: WidgetId,
    ctx: &crate::MeasureCtx<'_>,
) -> Option<Size> {
    let w = arena.get(id)?;
    if let Some(m) = w.measure_context(ctx) {
        // `measure(crate::MeasureInput::new(None,None)).size` is the MaxContent ask (the solve closure maps
        // `MaxContent ⇒ None`) — the single-line / un-wrapped extent.
        return Some(m(MeasureInput::default()).size);
    }
    match w.taffy_style_contribution() {
        // **P4.15.14-a0c.** An `IntrinsicFill` leaf (`TextArea`) contributes
        // NO content floor: it FILLS its assigned cell rather than pushing an
        // intrinsic extent, so an `Auto` track sizes to 0 (then a definite /
        // `Fr` track stretches it) — exactly the live `0 × cell_height` the
        // bridge committed for a `c.max` leaf in an `Auto`/`Px` grid.
        Some(crate::TaffyStyleContribution::IntrinsicFill) => None,
        _ => None,
    }
}

fn grid_leaf_shadow_style(gc: &GridChildLeaf, content: Option<Size>) -> taffy::Style {
    use taffy::style_helpers::TaffyGridLine;
    let p = &gc.placement;
    // FIX (grid_gap-1 / grid_gap-6) — clamp the 0-based cell index into the
    // cast-safe `[0, declared + budget]` band (capped at GRID_MAX_LINE) BEFORE
    // the `as i16` conversion, the connected-solve twin of the bridge's
    // `clamp_grid_cell_index`. Without this a `child_at(40000, ..)` truncates to
    // a negative Taffy line (silent mis-placement / off-grid render) and a
    // `child_at(usize::MAX, ..)` overflow-panics on `+ 1` in a debug build; even
    // an in-range index in the low thousands forces O(index) implicit-track
    // allocation (memory blow-up). `saturating_add(1).min(GRID_MAX_LINE + 1)`
    // keeps the 1-based line cast-safe (the in-function second floor the bridge
    // `grid_leaf_style` also applies). Same clamp threads the intrinsic-gate
    // lookups so they read the clamped (not raw) index/span.
    let col_cell = clamp_grid_cell_index(p.column, gc.columns.len());
    let row_cell = clamp_grid_cell_index(p.row, gc.rows.len());
    let col_span = clamp_grid_span(p.col_span);
    let row_span = clamp_grid_span(p.row_span);
    let col_line = col_cell.saturating_add(1).min(GRID_MAX_LINE + 1) as i16;
    let row_line = row_cell.saturating_add(1).min(GRID_MAX_LINE + 1) as i16;
    let col_start = taffy::GridPlacement::from_line_index(col_line);
    let row_start = taffy::GridPlacement::from_line_index(row_line);
    let col_is_intrinsic = span_is_intrinsic(&gc.columns, col_cell, col_span);
    let row_is_intrinsic = span_is_intrinsic(&gc.rows, row_cell, row_span);
    // DLS-2 (Phase 6.6 AIRTIGHT) — finitize the content floor before stamping
    // it as the intrinsic-axis `min_size`. `grid_child_content_floor` returns
    // the child's own `measure_context(None)` / `IntrinsicLeaf` size UNFINITIZED
    // (`measure_context` / `taffy_style_contribution` are PUBLIC `Widget`
    // methods — a custom Widget can return a non-finite size). On an `Auto`-max
    // track this `min_size` IS the content floor that drives the track's size,
    // so a raw `±Inf` floor makes the Auto track resolve to `Inf` and the
    // container + downstream sibling origins go non-finite (the committed
    // `WidgetBounds` + shadow solve leak `Inf`). Route through `finitize_length`
    // — the SAME defense the sibling track `Px` (`grid_track_to_taffy`), gaps
    // (`column_gap`/`row_gap`), and the W1b overlay (`dim_to_taffy`) already
    // apply; the content-floor stamp was the one path that omitted it.
    let min_w = match (content, col_is_intrinsic) {
        (Some(s), true) => taffy::LengthPercentageAuto::length(finitize_length(s.width)),
        _ => taffy::LengthPercentageAuto::auto(),
    };
    let min_h = match (content, row_is_intrinsic) {
        (Some(s), true) => taffy::LengthPercentageAuto::length(finitize_length(s.height)),
        _ => taffy::LengthPercentageAuto::auto(),
    };
    taffy::Style {
        size: taffy::Size {
            width: taffy::Dimension::auto(),
            height: taffy::Dimension::auto(),
        },
        min_size: taffy::Size {
            width: min_w,
            height: min_h,
        },
        // FIX (grid_gap-2) — apply `clamp_grid_span` [1, GRID_MAX_LINE] AND the
        // `.max(1)` floor AFTER the `as u16` cast: a `col_span` that is an exact
        // multiple of 65536 (e.g. 65536) passes a pre-cast `.max(1)` then
        // `65536 as u16 == 0` → `Span(0)` → taffy slices an empty `(K+1)..K`
        // range and PANICs. `clamp_grid_span` bounds the value below `u16` first;
        // `.max(1)` is the post-cast belt-and-suspenders floor (the bridge's
        // `grid_leaf_style` ordering).
        grid_column: taffy::Line {
            start: col_start,
            end: taffy::GridPlacement::Span((col_span as u16).max(1)),
        },
        grid_row: taffy::Line {
            start: row_start,
            end: taffy::GridPlacement::Span((row_span as u16).max(1)),
        },
        ..Default::default()
    }
}

/// Overlay a grid child's cell placement onto an
/// existing `style` that was built from the child's OWN container
/// contribution (`FillContainer` / flex / nested grid). A grid child that
/// is ITSELF a container hits the `Some(contrib)` reconciler arm — without
/// this overlay it lands as an UN-PLACED grid item that taffy auto-flows to
/// the origin (cell (0,0)), collapsing every explicitly-placed
/// `(col>0,row>0)` child onto the first cell (the swap-introduced
/// diagonal-placement regression).
///
/// The overlay is the grid-ITEM half of `grid_leaf_shadow_style`: the
/// `grid_column` / `grid_row` placement + the cell-fitting `size: Auto ×
/// Auto` + the per-axis gated `min_size` content floor. It DELIBERATELY
/// overwrites the container contribution's own `size` / `min_size` /
/// `grid_*` fields (a grid item's cell, not its intrinsic FILL size, is
/// authoritative for its outer rect — a `Px`/`Fr` cell clamps/stretches
/// it; this is exactly how the live driver builds every grid child node,
/// `layout_ctx.rs:981` `grid_leaf_style`, regardless of widget type). All
/// OTHER fields of `style` (display, tracks, padding, justify/align,
/// flex_direction) are preserved so the container's OWN descendants still
/// lay out correctly INSIDE the placed cell box — the same
/// build-then-overlay shape `apply_structural_child_placement` uses for a
/// structural child that is itself a container.
fn apply_grid_child_placement(style: &mut taffy::Style, gc: &GridChildLeaf, content: Option<Size>) {
    let leaf = grid_leaf_shadow_style(gc, content);
    style.size = leaf.size;
    style.min_size = leaf.min_size;
    style.grid_column = leaf.grid_column;
    style.grid_row = leaf.grid_row;
}

#[cfg(test)]
mod layout_overlay_helper_tests {
    //! Pure-function pins for the `LayoutStyle` overlay mappers. The
    //! integration witness `seam_layout_margin_minmax_real_geometry.rs`
    //! exercises these on SOLVED geometry, but the `compose_min_floor`
    //! NON-WEAKENING contract (an overlay `min` must never shrink an existing
    //! content floor, and the floor must never shrink the overlay `min`) is
    //! currently UNREACHABLE through the public widget surface — only
    //! Container/Row/Column expose `min_*`, and those emit FILL/flex nodes
    //! whose pre-overlay `min_size` is `Auto`, so `compose_min_floor(Auto, x)`
    //! and a plain assignment are observationally identical there. This unit
    //! test pins the helper's `.max()` semantics DIRECTLY so a regression
    //! (e.g. replacing the compose with a plain set, which the adversarial
    //! review confirmed leaves every integration witness GREEN) is caught.

    use super::{compose_min_floor, dim_to_taffy, finitize_length, insets_to_taffy};
    use openapp_style::Dimension;
    use taffy::Dimension as TD;
    use taffy::LengthPercentage as LP;
    use taffy::LengthPercentageAuto as LPA;

    #[test]
    fn insets_to_taffy_finitizes_and_floors_every_side() {
        // Non-finite / negative on EACH side floors to a finite non-negative
        // `Length(0.0)`; a finite non-negative passes through unchanged.
        let out = insets_to_taffy(openapp_geo::Insets {
            top: f32::NAN,
            right: f32::INFINITY,
            bottom: -42.0,
            left: 12.0,
        });
        assert_eq!(out.top, LP::length(0.0), "NaN top → 0");
        assert_eq!(out.right, LP::length(0.0), "+Inf right → 0");
        assert_eq!(out.bottom, LP::length(0.0), "negative bottom → 0");
        assert_eq!(out.left, LP::length(12.0), "finite left preserved");

        let neg_inf = insets_to_taffy(openapp_geo::Insets {
            top: f32::NEG_INFINITY,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        });
        assert_eq!(neg_inf.top, LP::length(0.0), "-Inf top → 0");
    }

    proptest::proptest! {
        /// For ANY `Insets`, every stamped taffy padding side is a finite,
        /// non-negative `Length` — no `NaN` / `±Inf` / negative can reach the
        /// connected solve regardless of the container/builder that produced it.
        #[test]
        fn insets_to_taffy_side_is_always_finite_nonnegative(
            top in proptest::num::f32::ANY,
            right in proptest::num::f32::ANY,
            bottom in proptest::num::f32::ANY,
            left in proptest::num::f32::ANY,
        ) {
            let out = insets_to_taffy(openapp_geo::Insets { top, right, bottom, left });
            for side in [out.top, out.right, out.bottom, out.left] {
                let taffy::ExpandedLengthPercentage::Length(v) = side.expand() else {
                    proptest::prop_assert!(false, "expected Length variant");
                    unreachable!()
                };
                proptest::prop_assert!(v.is_finite() && v >= 0.0, "leaked {v}");
            }
        }
    }

    #[test]
    fn compose_min_floor_takes_the_larger_and_never_weakens() {
        // overlay > floor → overlay wins.
        assert_eq!(
            compose_min_floor(LPA::length(50.0), LPA::length(120.0)),
            LPA::length(120.0)
        );
        // floor > overlay → floor wins (the overlay must NOT weaken it).
        assert_eq!(
            compose_min_floor(LPA::length(120.0), LPA::length(50.0)),
            LPA::length(120.0)
        );
        // Auto on either side = "no floor" → the other side passes through.
        assert_eq!(
            compose_min_floor(LPA::auto(), LPA::length(80.0)),
            LPA::length(80.0)
        );
        assert_eq!(
            compose_min_floor(LPA::length(80.0), LPA::auto()),
            LPA::length(80.0)
        );
        // Two percents take the max.
        assert_eq!(
            compose_min_floor(LPA::percent(0.2), LPA::percent(0.5)),
            LPA::percent(0.5)
        );
        // Mixed Length/Percent are incomparable at stamp time → the EXISTING
        // content floor stays authoritative (never silently dropped).
        assert_eq!(
            compose_min_floor(LPA::length(64.0), LPA::percent(0.5)),
            LPA::length(64.0)
        );
    }

    #[test]
    fn finitize_length_floors_non_finite_and_negative_to_zero() {
        assert_eq!(finitize_length(40.0), 40.0);
        assert_eq!(finitize_length(0.0), 0.0);
        assert_eq!(finitize_length(-12.0), 0.0);
        assert_eq!(finitize_length(f32::NAN), 0.0);
        assert_eq!(finitize_length(f32::INFINITY), 0.0);
        assert_eq!(finitize_length(f32::NEG_INFINITY), 0.0);
    }

    #[test]
    fn dim_to_taffy_finitizes_px_and_percent() {
        assert_eq!(dim_to_taffy(Dimension::Px(120.0)), TD::length(120.0));
        assert_eq!(dim_to_taffy(Dimension::Px(-5.0)), TD::length(0.0));
        assert_eq!(dim_to_taffy(Dimension::Px(f32::NAN)), TD::length(0.0));
        assert_eq!(dim_to_taffy(Dimension::Auto), TD::auto());
        // Percent is now guarded the SAME way as Px (negative / non-finite → 0).
        assert_eq!(dim_to_taffy(Dimension::Percent(0.5)), TD::percent(0.5));
        assert_eq!(dim_to_taffy(Dimension::Percent(-0.5)), TD::percent(0.0));
        assert_eq!(
            dim_to_taffy(Dimension::Percent(f32::INFINITY)),
            TD::percent(0.0)
        );
    }
}

#[cfg(test)]
mod main_axis_gate_tests {
    //! Pure-function pins for the main-axis-aware sizing
    //! helpers. The behavioral acceptance gates live in
    //! `seam_p66_shadow_sizing_main_axis.rs` (real solved geometry); these pin
    //! the gate predicates DIRECTLY so a regression that re-broadens the gate
    //! to "any axis is_some" (SA-ARM-1) or trips on `Auto` (SA-ARM-2) is caught
    //! even if the integration fixtures were ever weakened.

    use super::{declares_main_axis_extent, dimension_is_definite_extent};
    use crate::{FlexDirection, LayoutStyle};
    use openapp_style::Dimension;

    #[test]
    fn definite_extent_excludes_auto() {
        assert!(dimension_is_definite_extent(Dimension::Px(10.0)));
        assert!(dimension_is_definite_extent(Dimension::Percent(0.5)));
        // SA-ARM-2: Auto is NOT a definite extent (defer-to-engine == declare
        // nothing).
        assert!(!dimension_is_definite_extent(Dimension::Auto));
    }

    #[test]
    fn main_axis_gate_fires_only_on_parent_main_axis_definite_or_min() {
        // width-only declaration in a Row (main axis = Row) → fires.
        let ls = LayoutStyle {
            width: Some(Dimension::Px(200.0)),
            ..Default::default()
        };
        assert!(declares_main_axis_extent(&ls, Some(FlexDirection::Row)));
        // SA-ARM-1: the SAME width-only declaration in a Column (main axis =
        // height/Column) is a CROSS-axis declaration → must NOT fire (keeps
        // grow-fill on the undeclared main axis).
        assert!(!declares_main_axis_extent(&ls, Some(FlexDirection::Column)));

        // w3-34: a min_height-only declaration in a Column does NOT fire — a
        // minimum clamps, it never stops grow (CSS).
        let ls_min = LayoutStyle {
            min_height: Some(Dimension::Px(300.0)),
            ..Default::default()
        };
        assert!(!declares_main_axis_extent(
            &ls_min,
            Some(FlexDirection::Column)
        ));
        assert!(!declares_main_axis_extent(
            &ls_min,
            Some(FlexDirection::Row)
        ));
    }

    #[test]
    fn main_axis_gate_excludes_auto_and_no_flex_parent() {
        // SA-ARM-2: an explicit Auto on the main axis does NOT fire.
        let ls_auto = LayoutStyle {
            height: Some(Dimension::Auto),
            ..Default::default()
        };
        assert!(!declares_main_axis_extent(
            &ls_auto,
            Some(FlexDirection::Column)
        ));

        // No flex parent → never fires (grow/shrink override is meaningless).
        let ls_def = LayoutStyle {
            width: Some(Dimension::Px(200.0)),
            height: Some(Dimension::Px(100.0)),
            ..Default::default()
        };
        assert!(!declares_main_axis_extent(&ls_def, None));
    }
}

#[cfg(test)]
mod flex_gap_finitize_tests {
    //! White-box pins for the flex-gap / spacer
    //! finitization. `Row::gap`/`Column::gap` finitize at the BUILDER boundary,
    //! so a non-finite gap is unreachable through the public widget surface —
    //! these pin the ARM-level defense-in-depth (the twin of the GRID arm's
    //! `finitize_length(column_gap/row_gap)`, which finitizes despite grid.rs
    //! also doing so) DIRECTLY, calling `style_from_contribution` with an
    //! adversarial contribution. A regression that drops the arm-level
    //! `finitize_length` wrap re-leaks a non-finite gap/spacer extent into the
    //! stamped `taffy::Style`.

    use super::ShadowTree;
    use crate::TaffyStyleContribution as C;
    use openapp_geo::{Size, WidgetId};
    use std::num::NonZeroU64;

    fn wid(raw: u64) -> WidgetId {
        WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero id"))
    }

    const VIEW: Size = Size {
        width: 400.0,
        height: 200.0,
    };

    /// A non-finite `FlexContainer { gap }` must be finitized to `0.0` in the
    /// stamped style (the arm's defense-in-depth twin of the grid gap finitize).
    #[test]
    fn flex_container_gap_is_finitized_in_the_arm() {
        let st = ShadowTree::new();
        // NON-root so the arm takes the `Auto` size branch (irrelevant to gap).
        let id = wid(2);
        let root = wid(1);
        for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, -50.0] {
            let contrib = C::FlexContainer {
                axis: crate::FlexDirection::Row,
                gap: bad,
                padding: openapp_geo::Insets::default(),
                align: crate::AlignItems::Start,
                justify: crate::JustifyContent::Start,
            };
            let style =
                st.style_from_contribution(id, root, contrib, VIEW, Default::default(), None, None);
            let taffy::ExpandedLengthPercentage::Length(gw) = style.gap.width.expand() else {
                panic!("flex gap must be a Length");
            };
            let taffy::ExpandedLengthPercentage::Length(gh) = style.gap.height.expand() else {
                panic!("flex gap must be a Length");
            };
            assert_eq!(
                gw, 0.0,
                "flex gap.width must finitize {bad} → 0.0 in the arm (defense-in-depth)"
            );
            assert_eq!(
                gh, 0.0,
                "flex gap.height must finitize {bad} → 0.0 in the arm"
            );
        }
    }

    /// A non-finite `FixedSpacer { size }` must be finitized to `0.0`.
    #[test]
    fn fixed_spacer_size_is_finitized_in_the_arm() {
        let st = ShadowTree::new();
        let id = wid(2);
        let root = wid(1);
        for bad in [f32::INFINITY, f32::NAN, -10.0] {
            let contrib = C::FixedSpacer { size: bad };
            let style =
                st.style_from_contribution(id, root, contrib, VIEW, Default::default(), None, None);
            assert_eq!(
                style.size.width,
                taffy::Dimension::length(0.0),
                "spacer size.width must finitize {bad} → 0.0"
            );
            assert_eq!(
                style.size.height,
                taffy::Dimension::length(0.0),
                "spacer size.height must finitize {bad} → 0.0"
            );
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// `to_taffy_justify` DIRECT unit witnesses (in-crate; private seam)
// ─────────────────────────────────────────────────────────────────────
//
// TEST CODE ONLY. `to_taffy_justify` is a private fn, so this in-crate
// `#[cfg(test)] mod` is its only direct test surface. Until now it was covered
// ONLY indirectly (via `openapp-widgets`' behavioral Row/Column witnesses),
// which means an arm-swap here surfaced as a wrong pixel coordinate in another
// crate rather than as a named mapper failure.
//
// This mapper is the SHADOW-tree half of the justify pipeline, and the shadow
// tree is what governs committed bounds — so an arm-swap here is user-visible
// even when `openapp-layout`'s converter is perfectly correct.
#[cfg(test)]
mod to_taffy_justify_units {
    use super::to_taffy_justify;
    use crate::JustifyContent;

    /// Exhaustive 1:1 arm equality. `JustifyContent` is NOT `#[non_exhaustive]`
    /// and lives in this crate, so the match IS compiler-checked for
    /// exhaustiveness — a new variant is a hard error, not a silent fallback.
    /// What the compiler can NOT catch is an arm-SWAP; that is what this kills.
    ///
    /// `Start`/`End` pin the FIX-5 LOGICAL mapping (`FlexStart`/`FlexEnd`), the
    /// shadow-side half that was missing until the RTL-anchor fix. They RE-RED
    /// if anyone reverts to the absolute, reverse-blind `Start`/`End`.
    #[test]
    fn maps_each_arm_one_to_one() {
        assert_eq!(
            to_taffy_justify(JustifyContent::Start),
            taffy::JustifyContent::FLEX_START,
            "logical Start must map to the flex-relative FlexStart so it follows the \
             Rtl -> RowReverse main-axis reversal (mirrors openapp-layout's FIX-5)",
        );
        assert_eq!(
            to_taffy_justify(JustifyContent::End),
            taffy::JustifyContent::FLEX_END,
            "logical End must map to the flex-relative FlexEnd",
        );
        assert_eq!(
            to_taffy_justify(JustifyContent::Center),
            taffy::JustifyContent::CENTER,
        );
        assert_eq!(
            to_taffy_justify(JustifyContent::SpaceBetween),
            taffy::JustifyContent::SPACE_BETWEEN,
        );
        assert_eq!(
            to_taffy_justify(JustifyContent::SpaceAround),
            taffy::JustifyContent::SPACE_AROUND,
        );
        assert_eq!(
            to_taffy_justify(JustifyContent::SpaceEvenly),
            taffy::JustifyContent::SPACE_EVENLY,
        );
    }

    /// Negative control for the RTL-anchor fix: `Start`/`End` must NOT be the
    /// ABSOLUTE (reverse-blind) taffy variants any more. That physical mapping
    /// is exactly the defect — it anchored an `Rtl` cluster at the wrong
    /// physical edge because it ignores `RowReverse`.
    #[test]
    fn start_end_are_not_the_absolute_reverse_blind_variants() {
        assert_ne!(
            to_taffy_justify(JustifyContent::Start),
            taffy::JustifyContent::START,
            "REGRESSION: shadow-tree Start mapped back to the ABSOLUTE (physical, \
             reverse-blind) taffy Start — an Rtl Row will again pack its cluster at the \
             physical LEFT instead of the trailing edge",
        );
        assert_ne!(
            to_taffy_justify(JustifyContent::End),
            taffy::JustifyContent::END,
            "REGRESSION: shadow-tree End mapped back to the ABSOLUTE (physical, \
             reverse-blind) taffy End",
        );
    }

    /// The shadow mapper and `openapp-layout`'s live converter must now agree on
    /// EVERY mode. They are independent chains into taffy that both feed the
    /// same user-facing `Row::justify`, and their disagreement on `Start`/`End`
    /// WAS the RTL bug. This pins the parity that closes it.
    ///
    /// (`openapp-layout` depends on this crate, not the reverse, so the live
    /// converter is not importable here — its mapping is restated as the
    /// expected value. Its own in-crate unit,
    /// `justify_content_maps_start_end_to_flex_relative`, pins the other side.)
    #[test]
    fn agrees_with_the_openapp_layout_live_converter_on_every_mode() {
        // (shadow mapping, the live `to_taffy_justify_content` mapping)
        let pairs = [
            (
                "Start",
                to_taffy_justify(JustifyContent::Start),
                taffy::JustifyContent::FLEX_START,
            ),
            (
                "End",
                to_taffy_justify(JustifyContent::End),
                taffy::JustifyContent::FLEX_END,
            ),
            (
                "Center",
                to_taffy_justify(JustifyContent::Center),
                taffy::JustifyContent::CENTER,
            ),
            (
                "SpaceBetween",
                to_taffy_justify(JustifyContent::SpaceBetween),
                taffy::JustifyContent::SPACE_BETWEEN,
            ),
            (
                "SpaceAround",
                to_taffy_justify(JustifyContent::SpaceAround),
                taffy::JustifyContent::SPACE_AROUND,
            ),
            (
                "SpaceEvenly",
                to_taffy_justify(JustifyContent::SpaceEvenly),
                taffy::JustifyContent::SPACE_EVENLY,
            ),
        ];
        for (name, shadow, live) in pairs {
            assert_eq!(
                shadow, live,
                "PARITY: the shadow mapper resolved {name} to {shadow:?} while \
                 `openapp_layout::to_taffy_justify_content` resolves it to {live:?}. These \
                 two chains both serve `Row::justify` and MUST agree — a divergence means \
                 the live layout pass and the painted frame disagree about where children \
                 go (exactly the RTL Start/End defect).",
            );
        }
    }

    /// Anti-fallback: neither space-distribution mode may collapse onto an
    /// already-shipped variant, nor onto the other. This is the shadow-side
    /// mirror of the `openapp-layout` converter's anti-fallback arms — the two
    /// mappers are independent and each needs its own. (Verified: swapping the
    /// `SpaceAround` arm to `SpaceEvenly` fires both asserts here.)
    #[test]
    fn space_modes_do_not_collapse_onto_a_shipped_variant() {
        for (name, got) in [
            ("SpaceAround", to_taffy_justify(JustifyContent::SpaceAround)),
            ("SpaceEvenly", to_taffy_justify(JustifyContent::SpaceEvenly)),
        ] {
            assert_ne!(
                got,
                taffy::JustifyContent::SPACE_BETWEEN,
                "{name} fell back to taffy SpaceBetween",
            );
            assert_ne!(
                got,
                taffy::JustifyContent::START,
                "{name} fell back to taffy Start (the flex default)",
            );
            assert_ne!(
                got,
                taffy::JustifyContent::CENTER,
                "{name} fell back to taffy Center",
            );
        }
        assert_ne!(
            to_taffy_justify(JustifyContent::SpaceAround),
            to_taffy_justify(JustifyContent::SpaceEvenly),
            "SpaceAround and SpaceEvenly are different CSS distributions \
             (half-edge vs equal-gap) and must not collapse onto one another",
        );
    }
}

/// The existing resolved layout cascade precedence, shared by declaration reads
/// and structural placement. Inputs are already computed by reconciliation.
fn resolved_node_cascade<'a>(
    font: Option<&'a ComputedStyle>,
    scope: Option<&'a ScopedTheme>,
    root: &'a ComputedStyle,
) -> &'a ComputedStyle {
    font.unwrap_or_else(|| scope.map(|scope| &scope.root).unwrap_or(root))
}

#[cfg(test)]
mod logical_fill_alignment_controls {
    use super::*;
    #[test]
    fn logical_start_flips_but_physical_left_remains_left() {
        use openapp_geo::Alignment;
        let top_start = (taffy::AlignItems::START, taffy::JustifyContent::START);
        let top_end = (taffy::AlignItems::START, taffy::JustifyContent::END);
        assert_eq!(
            fill_align_to_taffy(Alignment::StartTop, LayoutDirection::Ltr),
            top_start
        );
        assert_eq!(
            fill_align_to_taffy(Alignment::StartTop, LayoutDirection::Rtl),
            top_end
        );
        assert_eq!(
            fill_align_to_taffy(Alignment::TopLeft, LayoutDirection::Ltr),
            top_start
        );
        assert_eq!(
            fill_align_to_taffy(Alignment::TopLeft, LayoutDirection::Rtl),
            top_start
        );
        assert_eq!(
            fill_align_to_taffy(Alignment::EndTop, LayoutDirection::Rtl),
            top_start
        );
    }
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_shadow_observations_for_test() {
    LAYOUT_WORK_COUNTS.with(|c| c.set((0, 0)));
    CONTENT_FLOOR_WITNESS.with(|c| c.set(false));
    CONTENT_FLOOR_COUNTS.with(|c| c.set((0, 0)));
    CONTENT_FLOOR_VIOLATIONS.with(|c| c.borrow_mut().clear());
    RECONCILE_WALK_LOG.with(|c| *c.borrow_mut() = None);
}
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_widget::shadow::observations",
        Affinity::OwnerThread,
        &[
            "openapp_widget::shadow::LAYOUT_WORK_COUNTS",
            "openapp_widget::shadow::CONTENT_FLOOR_WITNESS",
            "openapp_widget::shadow::CONTENT_FLOOR_COUNTS",
            "openapp_widget::shadow::CONTENT_FLOOR_VIOLATIONS",
            "openapp_widget::shadow::RECONCILE_WALK_LOG",
        ],
        reset_shadow_observations_for_test,
    ))
}
#[test]
#[cfg(test)]
fn w606_registered_shadow_slots_restore_actual_values() {
    LAYOUT_WORK_COUNTS.with(|c| c.set((17, 19)));
    CONTENT_FLOOR_WITNESS.with(|c| c.set(true));
    CONTENT_FLOOR_COUNTS.with(|c| c.set((23, 29)));
    CONTENT_FLOOR_VIOLATIONS.with(|c| c.borrow_mut().push("fixture".into()));
    RECONCILE_WALK_LOG.with(|c| *c.borrow_mut() = Some(Vec::new()));
    let mut r = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut r, crate::__test_resets()).unwrap();
    r.reset_selected(&["openapp_widget::shadow::observations"])
        .unwrap();
    assert_eq!(take_layout_work_counts(), (0, 0));
    assert!(!CONTENT_FLOOR_WITNESS.with(|c| c.get()));
    assert_eq!(take_content_floor_counts(), (0, 0));
    assert!(take_content_floor_violations().is_empty());
    assert!(RECONCILE_WALK_LOG.with(|c| c.borrow().is_none()));
}
