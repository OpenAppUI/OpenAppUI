//! [`Splitter`] — the one N-pane resizable split layout and divider owner.
//!
//! `Splitter` lays **N children** into N distinct, non-overlapping regions
//! along one axis, separated by N−1 draggable gutters. Two-pane callers use
//! the same type and engine as larger layouts. [`Sidebar`](crate::Sidebar)
//! uses its shared hit, capture and cursor producer.
//!
//! # Sizes are one `Signal<Vec<f32>>` of weights
//!
//! The pane sizes are ONE reactive `Signal<Vec<f32>>` of N weights. A gutter
//! drag edits only the two adjacent weights (`sizes[i] += δ;
//! sizes[i+1] -= δ`), so dragging an outer divider of a nested layout never
//! rescales the panes that do not touch it.
//!
//! The weights are deliberately NOT flex basis / grow: the structural
//! placement pass re-stamps every structural child as an absolutely placed
//! node, discarding flex basis and grow. So `Splitter` computes its own
//! geometry in [`Splitter::compute_split_rects`] and expresses it as
//! [`openapp_widget::StructuralChildPlacement`] rects via
//! [`Widget::structural_placement`]; the style layer only carries the output.
//!
//! # The layout subscription edge
//!
//! A `sizes.set(..)` re-solves the layout only because
//! `taffy_style_contribution` (the hook the reconcile loop runs under the
//! widget's layout-affecting tracking guard) reads `self.sizes.get()` on every
//! pass. Without that read, `sizes.set` would mark nothing layout-dirty and a
//! drag would never re-split. [`Renderable::layout`] reads `self.sizes.get()`
//! too, so the unconnected and test paths carry the same edge.
//!
//! # Children storage
//!
//! The N children are held inline as boxed trait objects
//! ([`openapp_widget::ChildList`]) until this `Splitter` is inserted into a
//! [`WidgetArena`]; [`Widget::register_children`] then moves them into the
//! arena in declaration order and records their [`WidgetId`]s.
//! [`Widget::children`] reports those ids, and the paint walk paints each child
//! into the parent-local rect [`Widget::structural_placement`] computes for it
//! from the solved `Splitter` box.
//!
//! # Shared sizing contract
//!
//! Splitter uses openapp-layout's constrained-proportion pane
//! engine. Gutters are reserved first; minimums constrain, rather than augment,
//! requested shares. Drag write-back preserves the solved adjacent pair.
use openapp_widget::ChildList;
use std::cell::Cell;

use openapp_geo::space::{Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Size, WidgetId};
use openapp_platform::{CursorIcon, MouseButton};
use openapp_signals::{derived_with_eq, Signal, SignalSetFallback};
use openapp_widget::{
    EventCtx, EventResult, HairlineStyle, PaintCtx, Renderable, UiEvent, Widget, WidgetArena,
};

use crate::Orientation;
use openapp_paint::Paint;

/// Half-width of the gutter grab band along the split axis, in logical px:
/// a chrome-less default (no `divider_style`, no gutter) still needs a grabbable seam, so
/// the band is at least this wide and widens to half the configured gutter ink
/// ([`Splitter::grab_half_band`]) so a thick gutter is fully grabbable.
pub(crate) const SPLIT_HANDLE_HIT_HALF_WIDTH: f32 = 4.0;

/// In-flight `Splitter` conserved-drag bookkeeping.
///
/// Captured on the seam `MouseDown`: which of the N−1 gutters was grabbed
/// (`divider_index`), the press-time pointer coordinate along the split axis
/// (`start_mouse`), and the FULL press-time weight vector (`start_sizes`). The
/// MouseMove arm computes a CONSERVED adjacent-only update RELATIVE to these
/// captured values — `sizes[i] = start_sizes[i] + δ_weight;
/// sizes[i+1] = start_sizes[i+1] − δ_weight` — so EVERY non-adjacent pane's
/// weight is byte-unchanged (a single-fraction model would rescale the whole
/// trailing column). Held in a `Signal` on the widget because
/// `Widget::handle` takes `&self` — interior mutability is the framework-wide
/// widget-state discipline.
#[derive(Clone, Debug)]
struct PaneDrag {
    orientation: Orientation,
    /// Which of the N−1 gutters is being dragged (`0..N−1`). Seam `i` sits
    /// between pane `i` and pane `i+1`.
    divider_index: usize,
    /// Window-local pointer coordinate along the split axis at `MouseDown`.
    /// The FULL weight vector captured at `MouseDown` (`sizes.peek()`,
    /// reconciled to N non-negative weights). The conserved update is computed
    /// relative to THIS baseline so repeated MouseMoves don't accumulate
    /// rounding and so non-adjacent weights provably never change.
    start_sizes: Vec<f32>,
}

/// Resizable N-pane split layout (the N-ary successor to the retired binary divider).
///
/// Lays its N children into N distinct, non-overlapping regions along the
/// configured [`Orientation`], separated by N−1 gutters. Sizing is driven by ONE
/// reactive binding of N weights, a `SignalBinding<Vec<f32>>` (see the module
/// docs for why this is NOT a Taffy-flex model). Per-pane minimum extents ([`Splitter::mins`]) floor
/// each region; the over-subscription distribution rule is documented on
/// [`Splitter::compute_split_rects`].
///
/// # Surface
///
/// ```ignore
/// pub struct Splitter { /* ... */ }
/// impl Splitter {
///     pub fn new(panes: Vec<impl Widget>) -> Self;
///     pub fn new_boxed(panes: Vec<Box<dyn Widget>>) -> Self;  // panes of different types
///     // Horizontal or Vertical: a plain value, or a signal for a reactive axis
///     pub fn orientation(self, o: impl Into<MaybeSignal<Orientation>>) -> Self;
///     // N weights: a `Signal<Vec<f32>>`, a projection or a binding with its own writer
///     pub fn sizes(self, s: impl Into<SignalBinding<Vec<f32>>>) -> Self;
///     pub fn mins(self, m: Vec<f32>) -> Self;             // per-pane min px
///     pub fn resizable(self, on: bool) -> Self;
///     pub fn divider_style(self, style: HairlineStyle) -> Self;
///     pub fn collapsible(self, on: bool) -> Self;         // collapse-to-zero
/// }
/// pub fn splitter(panes: Vec<impl Widget>) -> Splitter;   // free fn
/// ```
///
/// # Defaults
///
/// - `orientation`: [`Orientation::Horizontal`] (split on x, side-by-side).
/// - `sizes`: a splitter-owned signal seeded with N equal weights (`1.0` each),
///   so a freshly-built `Splitter::new(panes)` lays out evenly.
/// - `mins`: empty (no minimum-extent floor on any pane).
/// - `resizable`: `true`; no `divider_style` (no gutter, zero geometry blast).
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct Splitter {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Child ownership and mounted references in declaration order.
    children: ChildList,
    /// Post-registration arena ids in declaration order. Empty until
    /// `register_children` runs. [`Widget::children`] populates `out` from
    /// this. Mirrors `Column::child_ids` (`column.rs:72`).

    /// Split axis. `Horizontal` splits on x (side-by-side); `Vertical` splits on
    /// y (stacked). Reuses the shared [`Orientation`] enum.
    orientation: openapp_widget::MaybeSignal<Orientation>,
    orientation_watch: std::cell::RefCell<Option<openapp_signals::EffectHandle>>,
    /// **The LOCKED sizing model — ONE reactive `Signal<Vec<f32>>` of N
    /// weights.** Each weight is the corresponding pane's share of the
    /// available split-axis extent (after carving the N−1 gutters); only the
    /// ratios matter (the solver normalizes). A drag (`01b`) does one
    /// `sizes.set(vec)` → one re-solve; the single `.get()` in `taffy_style_contribution`
    /// registers ONE `LayoutAffecting` edge. Seeded with N equal weights by
    /// [`Self::new`]. The user-owned signal MAY hold a vector of any length /
    /// any values; `Self::weights_clamped` reconciles it to N non-negative
    /// weights on every layout pass.
    sizes: openapp_signals::SignalBinding<Vec<f32>>,
    /// Per-pane minimum extent along the split axis, in logical px. Empty (the
    /// default) ⇒ no floor on any pane. A shorter-than-N vector floors only the
    /// leading panes it covers (the rest get `0.0`). See
    /// [`Self::compute_split_rects`] for the over-subscription rule.
    mins: Vec<f32>,
    /// (R1) Whether the gutters are draggable. Default `true`. Consumed by the
    /// drag / cursor interaction (both are gated on it).
    resizable: bool,
    /// (R2) The divider-gutter PART. `None` (default) = no gutter — zero
    /// geometry blast. `Some(part)` carves N−1 gutters, each
    /// [`split_gutter`] wide, between adjacent regions in
    /// [`Self::compute_split_rects`].
    divider_style: Option<HairlineStyle>,
    /// Whether the collapse-to-zero affordance is enabled. Default `false`.
    /// When `true`, double-clicking a gutter collapses the smaller adjacent
    /// pane and a second double-click re-expands the pair (see
    /// `Splitter::collapsible`); with `false` the gesture is inert.
    collapsible: bool,
    /// Event history only: leading share before a seam was collapsed.
    restore_shares: Signal<Vec<Option<f32>>>,
    /// Memoized pane and seam geometry derived from the mounted runtime's
    /// committed bounds and the pane weights. Painting only consumes it.
    geometry: std::rc::Rc<openapp_widget::PreparedGeometry<PreparedSplit>>,
    /// The committed bounds, bound beside the prepared geometry: the one door
    /// (`GeometryBounds::to_local`) from an event position to the LOCAL space
    /// the seams live in.
    committed_bounds: openapp_widget::GeometryBounds,
    /// Node direction captured during geometry preparation for cursor hit tests.
    /// **In-flight conserved-drag bookkeeping.** `Some` while a
    /// MouseDown-initiated seam drag is active; carries the grabbed seam index
    /// (`divider_index`) and the conserved baseline so MouseMove writes the
    /// adjacent-only update relative to the press-time state. Held in a
    /// `Signal<Option<…>>` so the drag-START edge routes its repaint through the
    /// framework's one-state path; the MouseMove arm's `sizes.set` already
    /// schedules the geometry re-solve via the `taffy_style_contribution` subscription.
    drag_state: Signal<Option<DividerDrag<PaneDrag>>>,
    /// **The seam the previous left press hit.** A press
    /// whose `click_count` is even (the second of a pair) collapses only when
    /// the press before it hit the SAME seam: after a collapse two seams can
    /// sit within the ClickCounter's 4 px slop. `None` after a press off every
    /// seam or after a collapse (so the third press of a triple-click starts
    /// afresh). `Cell` (not a `Signal`): pure event-local state.
    last_seam_press: Cell<Option<usize>>,
    /// **Which seam the KEYBOARD arrow keys drive.** The `Splitter` is
    /// now `is_focusable()`, so the runtime tab-focuses it and delivers
    /// `KeyDown` to `handle`; without a per-seam selector no gutter could be
    /// stepped. Defaults to seam `0`. A `MouseDown` on a seam syncs this to the
    /// grabbed seam (the keyboard follows the most recent pointer interaction,
    /// mirroring `RangeSlider::focused_thumb`). `Cell<usize>` (interior-mutable;
    /// `handle` is `&self`). Clamped to `0..N-1` at every read site so a seam
    /// count change (dropped pane) can never index out of range.
    focused_seam: Cell<usize>,
    /// The keyboard focus ring's painted / armed reach: the ring
    /// around the focused seam spills past the Splitter's cross-axis edges.
    effects: openapp_widget::SurfacePaintState,
}

impl Splitter {
    /// Construct a `Splitter` over the given N children (declaration order =
    /// region order along the split axis).
    ///
    /// Defaults: [`Orientation::Horizontal`]; `sizes` seeded with N equal
    /// weights (`1.0` each) so the panes lay out evenly; no per-pane mins;
    /// `resizable true`; no gutter ink. The equal-weight seed is allocated as a
    /// `Signal<Vec<f32>>` inside the active scope (construct the `Splitter`
    /// inside the app's build closure, which always provides one).
    pub fn new(panes: Vec<impl Widget>) -> Self {
        let n = panes.len();
        let mut children: Vec<Box<dyn Widget>> = Vec::with_capacity(n);
        for pane in panes {
            children.push(pane.into_boxed_widget());
        }
        Self::from_inline_children(children)
    }

    /// Construct a `Splitter` over N **already-erased** children
    /// (`Vec<Box<dyn Widget>>`), declaration order = region order.
    ///
    /// This is the boxed analog of [`Self::new`] for the genuinely
    /// heterogeneous case — `Splitter::new(Vec<impl Widget>)` requires a
    /// SINGLE `impl Widget` type for the whole vector, so a consumer mixing
    /// distinct leaf types (e.g. the DevTools frame split, which nests a
    /// flame-graph pane beside an inner `Splitter`) must erase
    /// each child to `Box<dyn Widget>` first.
    ///
    /// CRITICAL — this constructor pushes each box **directly** into the
    /// inline buffer (it does NOT `Box::new` again). Re-wrapping an
    /// already-`Box<dyn Widget>` child would store a `Box<Box<dyn Widget>>`
    /// whose OUTER box satisfies `Widget` via the blanket
    /// `impl Widget for Box<dyn Widget>`; `WidgetArena::insert_dyn` then
    /// derefs ONE level to the INNER `Box<dyn Widget>`, whose first-class
    /// `register_children` (post hook-removal, no longer forwarded by the
    /// blanket impl) binds the trait's no-op DEFAULT — silently
    /// un-registering a boxed container's children. Mirrors
    /// [`crate::Column::child_boxed`], which pushes a pre-boxed child
    /// without re-wrapping for the same reason.
    pub fn new_boxed(panes: Vec<Box<dyn Widget>>) -> Self {
        let mut children: Vec<Box<dyn Widget>> = Vec::with_capacity(panes.len());
        for pane in panes {
            // Push the box DIRECTLY — no `Box::new` re-wrap (see doc above).
            children.push(pane);
        }
        Self::from_inline_children(children)
    }

    /// Shared field-seeding for [`Self::new`] / [`Self::new_boxed`]: the two
    /// constructors differ ONLY in how they fill the inline child buffer.
    ///
    /// **Dual-mode adoption (coexistence).** Each pane
    /// routes through [`openapp_widget::ChildList::push`]: with a
    /// live ambient build cx it self-inserts through the `insert_dyn` funnel AT
    /// CONSTRUCTION and its arena id is appended to `child_ids` (declaration =
    /// region order); otherwise (the value-box fallback) it is retained in the
    /// `children` inline buffer and drained by the RETAINED `register_children`
    /// compat hook. Mode-stable ordering: a pane is adopted cx-live
    /// ONLY while no value box is pending, so cx-adopted ids always precede the
    /// drained ids — the drain appends its ids after the adopted ones,
    /// preserving declaration order (the `child_ids[i]` ↔ `compute_split_rects`
    /// rect-order zip `structural_placement` relies on). The pane count `n` is
    /// captured BEFORE the split so the `sizes` weight vector stays N-long
    /// whether panes are adopted or deferred.
    fn from_inline_children(children: Vec<Box<dyn Widget>>) -> Self {
        let n = children.len();
        let mut owned = ChildList::new();
        for pane in children {
            owned.push(pane);
        }
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            children: owned,
            orientation: openapp_widget::MaybeSignal::value(Orientation::Horizontal),
            orientation_watch: Default::default(),
            // N equal weights so a default Splitter lays out evenly. An empty
            // vector (N == 0) is harmless — the solver returns no rects.
            sizes: Signal::new(vec![1.0; n]).into(),
            mins: Vec::new(),
            resizable: true,
            divider_style: None,
            collapsible: false,
            restore_shares: Signal::new(vec![None; n.saturating_sub(1)]),
            geometry: Default::default(),
            committed_bounds: Default::default(),
            // (card `01b`) no drag in flight, no prior click.
            drag_state: Signal::new(None),
            last_seam_press: Cell::new(None),
            // (A3-21) keyboard drives seam 0 until a pointer press re-syncs it.
            focused_seam: Cell::new(0),
            effects: openapp_widget::SurfacePaintState::default(),
        }
    }

    /// Set the split axis. `Horizontal` lays the N regions side-by-side (split
    /// on x); `Vertical` stacks them top-to-bottom (split on y). A reactive
    /// axis retains mounted children and the caller's size weights. Changing
    /// axis cancels an active divider drag instead of reinterpreting its delta.
    pub fn orientation(mut self, o: impl Into<openapp_widget::MaybeSignal<Orientation>>) -> Self {
        self.orientation = o.into();
        self
    }

    /// Bind the N pane weights to state the application owns. Takes anything
    /// that converts into a
    /// [`SignalBinding<Vec<f32>>`](openapp_signals::SignalBinding): a
    /// `Signal<Vec<f32>>`, a projection of a larger model, or a binding with
    /// its own writer. The value holds one weight per pane; only the ratios
    /// matter (the solver normalizes), and a divider drag writes the new
    /// weights through the same binding. It MAY hold a vector of a
    /// different length than N or with negative entries — the widget reconciles
    /// it to N non-negative weights on every layout pass.
    pub fn sizes(mut self, s: impl Into<openapp_signals::SignalBinding<Vec<f32>>>) -> Self {
        self.sizes = s.into();
        self
    }

    /// Set the per-pane minimum extents (logical px) along the split axis — the
    /// snap-to-min floor. A vector shorter than N floors only the leading panes
    /// it covers; entries past N are ignored. See
    /// [`Self::compute_split_rects`] for the over-subscription rule.
    pub fn mins(mut self, m: Vec<f32>) -> Self {
        self.mins = m;
        self
    }

    /// (R1) Whether the gutters are draggable. Default `true`. Consumed by the
    /// drag / cursor interaction (both are gated on it).
    pub fn resizable(self, on: bool) -> Self {
        let mut this = self;
        this.resizable = on;
        this
    }

    /// (R2) **The divider-gutter PART** — a [`HairlineStyle`], exactly as on
    /// the same divider part. Calling this is what creates the
    /// N−1 gutters; with no call the regions abut (zero geometry blast). With a
    /// call: `thickness` is each gutter's width along the split axis (default
    /// `1.0`, layout-affecting — a bound `Signal` relayouts), `color` its ink
    /// (default THE derived rule color), `inset` trims the painted ink at both
    /// ends of each seam.
    pub fn divider_style(self, style: HairlineStyle) -> Self {
        let mut this = self;
        this.divider_style = Some(style);
        this
    }

    /// The per-gutter width (non-subscribing) — see [`split_gutter`].
    fn gutter(&self) -> f32 {
        split_gutter(self.divider_style.as_ref(), false)
    }

    /// Enable the collapse-to-zero affordance. Default
    /// `false`.
    ///
    /// # The default gesture
    ///
    /// When enabled, **double-clicking a gutter** toggles its two adjacent
    /// panes between collapsed and expanded (the discoverable default; the
    /// chevron affordance painted on a collapsed seam triggers the same
    /// re-expand path):
    ///
    /// - first double-click → the **smaller** of the two adjacent panes collapses
    ///   to a solved axis-extent of `0` (its weight folds into the larger
    ///   neighbor, conserved); on a tie the leading pane collapses.
    /// - second double-click → the pair **re-expands** to its remembered proportion,
    ///   restoring the collapsed pane to a non-zero extent.
    ///
    /// Collapsing is conserved and ADJACENT-ONLY — every non-adjacent pane is
    /// physically unchanged. While `collapsible` is on, a *drag* can also push a
    /// neighbor all the way to `0` (the snap floor drops from the per-pane min to
    /// zero). With `false` (the default) panes floor at their [`Self::mins`] and
    /// the double-click gesture is inert.
    pub fn collapsible(self, on: bool) -> Self {
        let mut this = self;
        this.collapsible = on;
        this
    }

    /// The number of panes (post-registration: `child_ids.len()`;
    /// pre-registration: the inline buffer length). The solver, the placement
    /// hook, and the weight reconciliation all key off this.
    fn pane_count(&self) -> usize {
        self.children.len()
    }

    /// The number of draggable gutters (`N − 1`); `0` when the
    /// Splitter has fewer than two panes (nothing to resize).
    fn seam_count(&self) -> usize {
        self.pane_count().saturating_sub(1)
    }

    /// The keyboard-focused seam index, clamped into `0..seam_count`.
    /// `None` when there is no seam (fewer than two panes), so a degenerate
    /// Splitter is neither keyboard-adjustable nor AT-navigable.
    fn focused_seam_clamped(&self) -> Option<usize> {
        let seams = self.seam_count();
        if seams == 0 {
            return None;
        }
        Some(self.focused_seam.get().min(seams - 1))
    }

    /// Nudge the focused seam by `delta_steps` keyboard steps (Arrow
    /// `±1`, Page `±10`). The pixel delta is
    /// `delta_steps * 0.02 * extent` (magnitude floored at `1px`),
    /// applied through the SAME [`Self::conserved_drag`] path the pointer drag
    /// uses — so the adjacent-only conservation + `mins`/collapse clamps hold for
    /// keyboard edits too. Writes one `sizes.set` (the `taffy_style_contribution`
    /// subscription re-solves). Returns `true` when the key is CONSUMED (a valid
    /// focused seam on a prepared box), even if the divider was already pinned and
    /// the value did not move — the focused Splitter owns its Arrow keys.
    ///
    /// **Load-bearing.** The `self.sizes.set_if_changed(new)` write is what moves the
    /// bound weights; without it they stay at their seed.
    fn nudge_focused_seam(&self, delta_steps: i32) -> bool {
        let Some(i) = self.focused_seam_clamped() else {
            return false;
        };
        let bounds = self
            .committed_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let extent = self.split_axis_extent(bounds.size);
        if extent <= 0.0 {
            return false;
        }
        let content = openapp_layout::panes::pane_space(extent, self.pane_count(), self.gutter()).0;
        let delta_px = split_step_delta(content, delta_steps);
        let start = self.current_weights();
        if let Some(new) = self.conserved_drag(&start, i, delta_px) {
            self.sizes.set_if_changed(new);
        }
        true
    }

    /// Position in pane space after minimum constraints and gutter reservation.
    fn focused_seam_fraction(&self) -> f32 {
        let Some(i) = self.focused_seam_clamped() else {
            return 0.0;
        };
        let weights = self.current_weights();
        let content = openapp_layout::panes::pane_space(
            self.split_axis_extent(
                self.committed_bounds
                    .local()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                    .size,
            ),
            weights.len(),
            self.gutter(),
        )
        .0;
        if content <= 0.0 {
            return 0.0;
        }
        let extents = self.solve_axis_extents_from(&weights, weights.len(), content);
        (extents.iter().take(i + 1).sum::<f32>() / content).clamp(0.0, 1.0)
    }

    /// The min extent for pane `i` (`0.0` if `mins` does not cover it), floored
    /// at `0.0`.
    fn min_at(&self, i: usize) -> f32 {
        self.mins.get(i).copied().unwrap_or(0.0).max(0.0)
    }

    /// Read the `sizes` signal via `.peek()` (NO subscription —
    /// [`Renderable::layout`] / [`Widget::taffy_style_contribution`] own the `.get()`
    /// edge) and reconcile it to exactly `n` NON-NEGATIVE weights:
    /// - a vector shorter than `n` is right-padded with `0.0`;
    /// - a vector longer than `n` is truncated;
    /// - each entry is floored at `0.0` (negatives → `0.0`);
    /// - a degenerate all-zero (or empty) vector falls back to N equal weights
    ///   so the panes still lay out (a zero total would otherwise be an
    ///   undefined proportional split).
    fn weights_clamped(&self, n: usize) -> Vec<f32> {
        normalized_weights(&self.sizes.peek(), n)
    }

    /// Compute the N child region rects for a parent of `parent_size`, in
    /// **parent-local** coordinates, honoring the current `sizes` weights, the
    /// per-pane `mins`, and the N−1 gutters. This is the single geometry
    /// source-of-truth the production [`Widget::structural_placement`] hook
    /// uses.
    ///
    /// Reads the weights via `Self::weights_clamped` (`.peek()`, no
    /// subscription) — [`Widget::taffy_style_contribution`] owns
    /// the single `.get()` subscription so the per-widget tracking guard records
    /// the `(Splitter, sizes-signal)` edge exactly once per pass.
    ///
    /// # The N-min over-subscription solver (the NET-NEW U2 algorithm)
    ///
    /// Returns exactly `pane_count()` rects (empty if there are no panes). Let
    /// `E` be the parent extent along the split axis (`width` for Horizontal,
    /// `height` for Vertical), `g` the per-gutter width (`split_gutter`), and
    /// `content = max(E − (N−1)·g, 0)` the extent available to the panes after
    /// carving the N−1 gutters. The cross axis spans the full parent extent for
    /// every region.
    ///
    /// Distribution rule (DETERMINISTIC, position-independent w.r.t. the
    /// weights, NOT a per-boundary clamp loop):
    ///
    /// 1. **Minimums first.** Every pane is provisionally floored at its
    ///    [`Self::mins`] entry: `ext[i] = min[i]`. Let `min_sum = Σ min[i]`.
    /// 2. **Mins over-subscribe (`min_sum ≥ content`) → LEADING-FLOOR-WINS.**
    ///    There is not enough room for all the floors, so walk the panes
    ///    left-to-right giving each its full `min[i]` until `content` is
    ///    exhausted; the first pane that does not fit takes the REMAINDER and
    ///    every pane after it gets `0.0`. (Leading floor wins: a
    ///    degenerate over-subscribed parent is the caller's sizing error,
    ///    surfaced visibly as truncation, never as an overlap.) Every pane is
    ///    still `≥ 0`.
    /// 3. **Mins fit:** distribute content proportionally. Pin any pane whose
    /// requested share is below its minimum, then redistribute the remaining
    /// content among the remaining weights. Nonbinding minimums do not alter
    /// proportions.
    ///
    /// The rects are then laid head-to-tail along the split axis: region `i`
    /// starts at `Σ_{k<i} (ext[k] + g)` and spans `ext[i]`; the gutter (if
    /// `g > 0`) sits in the `g`-wide band after each non-final region.
    /// Layout internal exposed for tests, not app API.
    #[doc(hidden)]
    pub fn compute_split_rects(
        &self,
        parent_size: Size,
    ) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        split_rects(
            self.pane_count(),
            self.orientation.get(),
            &self.mins,
            self.collapsible,
            self.gutter(),
            &self.sizes.peek(),
            parent_size,
        )
    }

    // ─────────────────────────────────────────────────────────────────────
    // Card `01b` — seam geometry + interaction helpers.
    // ─────────────────────────────────────────────────────────────────────

    /// The parent extent along the split axis (`width` for `Horizontal`,
    /// `height` for `Vertical`) for a region of `size`.
    fn split_axis_extent(&self, size: Size) -> f32 {
        match self.orientation.get() {
            Orientation::Horizontal => size.width,
            Orientation::Vertical => size.height,
        }
    }

    /// The N−1 seam offsets along the split axis, in the SAME (parent-local)
    /// frame as `parent_size` (`0..extent`). Seam `i` is the boundary between
    /// pane `i` and pane `i+1`; for a gutter of width `g` the seam-grab CENTER
    /// sits in the MIDDLE of the `g`-wide band (`region_i.end + g/2`) so a
    /// configured gutter is grabbed symmetrically. Derived from the SAME
    /// [`Self::compute_split_rects`] the renderer uses, so the grab seam sits
    /// exactly on the rendered boundary (no drift, the LOCKED R3 contract).
    /// Returns an empty Vec when `N < 2` (no draggable boundary).
    fn seam_local_offsets(&self) -> Vec<f32> {
        self.geometry
            .peek()
            .map(|geometry| geometry.seams)
            .unwrap_or_default()
    }

    /// The focused seam's grab band in the frame of `bounds` — what the
    /// keyboard ring outlines. `None` without an operable seam.
    fn focused_seam_band<S>(&self, bounds: SpaceRect<S>) -> Option<SpaceRect<S>> {
        let i = self.focused_seam_clamped()?;
        let local = *self.seam_local_offsets().get(i)?;
        let half = self.grab_half_band();
        let band = match self.orientation.get() {
            Orientation::Horizontal => SpaceRect::new(
                bounds.origin.x + local - half,
                bounds.origin.y,
                2.0 * half,
                bounds.size.height,
            ),
            Orientation::Vertical => SpaceRect::new(
                bounds.origin.x,
                bounds.origin.y + local - half,
                bounds.size.width,
                2.0 * half,
            ),
        };
        // The endpoint grab band stays inside the owner; only the ring may
        // spill.
        band.intersection(bounds)
    }

    /// The grab half-band: at least [`SPLIT_HANDLE_HIT_HALF_WIDTH`],
    /// widened to half the gutter ink so a configured gutter is
    /// fully grabbable.
    fn grab_half_band(&self) -> f32 {
        (self.gutter() / 2.0).max(SPLIT_HANDLE_HIT_HALF_WIDTH)
    }

    /// Shared bounded pair clamp (the pane engine's boundary clamp).
    fn clamp_leading_extent(raw: f32, extent: f32, min_leading: f32, min_trailing: f32) -> f32 {
        openapp_layout::panes::clamp_pane_boundary(raw, extent, min_leading, min_trailing)
    }

    /// Locate the seam grabbed by a widget-local press `pos`, if any. Returns
    /// the seam index `i` (between pane `i` and pane `i+1`) when `pos`'s
    /// split-axis coordinate is within [`Self::grab_half_band`] of a seam.
    /// `None` when the press is in a pane interior (no seam) — that is the
    /// drag-isolation contract: an interior press starts no drag.
    fn seam_hit(&self, pos: SpacePoint<Local>) -> Option<usize> {
        let bounds = self
            .committed_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let extent = self.split_axis_extent(bounds.size);
        if extent <= 0.0 {
            return None;
        }
        let origin_axis = match self.orientation.get() {
            Orientation::Horizontal => bounds.origin.x,
            Orientation::Vertical => bounds.origin.y,
        };
        let pos_axis = match self.orientation.get() {
            Orientation::Horizontal => self
                .committed_bounds
                .direction()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                .leading_offset(
                    self.committed_bounds
                        .local()
                        .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                        .size
                        .width,
                    pos.x,
                ),
            Orientation::Vertical => pos.y,
        };
        let half_band = self.grab_half_band();
        let seams = self.seam_local_offsets();
        // Pick the NEAREST seam within the band (so two seams whose bands touch
        // on a thin Splitter resolve deterministically to the closer one).
        let seams = seams
            .into_iter()
            .map(|seam| origin_axis + seam)
            .collect::<Vec<_>>();
        nearest_divider(pos_axis, &seams, half_band)
    }

    /// Read the current weights as N non-negative values via `.peek()` (NO
    /// subscription). The interaction arms write through this so the conserved
    /// baseline and the rendered geometry agree.
    fn current_weights(&self) -> Vec<f32> {
        self.weights_clamped(self.pane_count())
    }

    /// Move only the adjacent physical extents, then publish their solved
    /// proportions. Normalizing all weights is necessary when minimums bind;
    /// non-adjacent pane rectangles remain stationary.
    fn conserved_drag(&self, start: &[f32], i: usize, delta_px: f32) -> Option<Vec<f32>> {
        let n = start.len();
        if i + 1 >= n {
            return None;
        }
        let bounds = self
            .committed_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        // Solve the press-time pair extents from the BASELINE weights so the
        // boundary math matches what was rendered at grab time. We re-derive the
        // content extent the same way `compute_split_rects` does.
        let (extent, _cross) = match self.orientation.get() {
            Orientation::Horizontal => (bounds.size.width, bounds.size.height),
            Orientation::Vertical => (bounds.size.height, bounds.size.width),
        };
        if extent <= 0.0 {
            return None;
        }
        let content = openapp_layout::panes::pane_space(extent, n, self.gutter()).0;
        if content <= 0.0 {
            return None;
        }

        // The press-time pixel extents from the baseline weights (mins applied,
        // same solver path as the renderer) — we only need the adjacent pair.
        let baseline_ext = self.solve_axis_extents_from(start, n, content);
        let ext_i = baseline_ext[i];
        let ext_j = baseline_ext[i + 1];
        let pair_px = ext_i + ext_j;
        if pair_px <= 0.0 {
            return None;
        }

        // Snap-to-min (or to-zero when collapsible) on the SINGLE dragged
        // boundary, clamped within the pair's shared extent.
        let desired = ext_i + delta_px;
        let new_ext_i = if self.collapsible && desired <= 0.0 {
            0.0
        } else if self.collapsible && desired >= pair_px {
            pair_px
        } else {
            Self::clamp_leading_extent(desired, pair_px, self.min_at(i), self.min_at(i + 1))
        };
        let new_ext_j = (pair_px - new_ext_i).max(0.0);

        // Weights now describe actual pane-space proportions. Publish the
        // solved extents with only the dragged pair changed, normalized to the
        // previous total weight. This inverts constrained allocation even when
        // one or more minimums were binding at pointer-down.
        let total = start
            .iter()
            .map(|w| f64::from(openapp_geo::finitize_length(*w)))
            .sum::<f64>();
        let scale = if total > 0.0 {
            total / f64::from(content)
        } else {
            1.0
        };
        let mut out = baseline_ext;
        out[i] = new_ext_i;
        out[i + 1] = new_ext_j;
        for value in &mut out {
            *value = (f64::from(*value) * scale).min(f64::from(f32::MAX)) as f32;
        }

        Some(out)
    }

    /// The same canonical axis solver but over an EXPLICIT weight vector
    /// (the drag baseline) rather than the live `sizes` signal. Used by the
    /// conserved drag so the press-time pair extents are derived from the
    /// captured baseline, not a mid-drag re-read.
    fn solve_axis_extents_from(&self, weights: &[f32], n: usize, content: f32) -> Vec<f32> {
        split_axis_extents(&self.mins, weights, n, content, self.collapsible)
    }

    /// Toggle the smaller rendered pane, restoring its previous share on the
    /// next toggle. Minimum release is encoded by zero weight when collapsible.
    fn collapse_toggle(&self, start: &[f32], i: usize) -> Option<Vec<f32>> {
        if i + 1 >= start.len() {
            return None;
        }
        let content = openapp_layout::panes::pane_space(
            self.split_axis_extent(
                self.committed_bounds
                    .local()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                    .size,
            ),
            start.len(),
            self.gutter(),
        )
        .0;
        let extents = self.solve_axis_extents_from(start, start.len(), content);
        let pair = extents[i] + extents[i + 1];
        if pair <= 0.0 {
            return None;
        }
        let mut shares = self.restore_shares.peek();
        let target = if extents[i] == 0.0 || extents[i + 1] == 0.0 {
            shares.get_mut(i).and_then(Option::take).unwrap_or(0.5) * pair
        } else {
            shares[i] = Some(extents[i] / pair);
            if extents[i] <= extents[i + 1] {
                0.0
            } else {
                pair
            }
        };
        let result = self.conserved_drag(start, i, target - extents[i]);
        self.restore_shares.set(shares);
        result
    }
}

impl Renderable for Splitter {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // **Card `01b` — the N−1-gutter ink loop.** When a gutter part is
        // configured draw its ink in EACH carved band between adjacent
        // regions; with no `divider_style(..)` this is a no-op, preserving the
        // chrome-less shape (zero blast). Each child is otherwise painted by the
        // runtime's `paint_subtree` recursion into its region rect. The seam
        // offsets come from the SAME `compute_split_rects` the geometry uses, so
        // the ink lands exactly on the rendered boundaries.
        let Some(part) = self.divider_style.as_ref() else {
            return;
        };
        let gutter_w = split_gutter(Some(part), true);
        if gutter_w <= 0.0 {
            return;
        }
        // The seam runs ACROSS the split axis: a side-by-side split has
        // vertical seams.
        let seam_run = match self.orientation.get() {
            Orientation::Horizontal => Orientation::Vertical,
            Orientation::Vertical => Orientation::Horizontal,
        };
        let rects = self
            .geometry
            .peek()
            .map(|geometry| geometry.panes)
            .unwrap_or_default();
        for i in 0..rects.len().saturating_sub(1) {
            // The gutter band sits between region `i` and region `i+1` (the gap
            // `compute_split_rects` already carved). Clamp so a degenerate box
            // never paints outside `bounds`.
            let gutter_rect = match self.orientation.get() {
                Orientation::Horizontal => {
                    let start = rects[i].origin.x + rects[i].size.width;
                    let avail = (rects[i + 1].origin.x - start).max(0.0);
                    let g = gutter_w.min(avail);
                    if g <= 0.0 {
                        continue;
                    }
                    openapp_geo::space::Rect::new(
                        bounds.origin.x + start,
                        bounds.origin.y,
                        g,
                        bounds.size.height,
                    )
                }
                Orientation::Vertical => {
                    let start = rects[i].origin.y + rects[i].size.height;
                    let avail = (rects[i + 1].origin.y - start).max(0.0);
                    let g = gutter_w.min(avail);
                    if g <= 0.0 {
                        continue;
                    }
                    openapp_geo::space::Rect::new(
                        bounds.origin.x,
                        bounds.origin.y + start,
                        bounds.size.width,
                        g,
                    )
                }
            };
            let g = match self.orientation.get() {
                Orientation::Horizontal => gutter_rect.size.width,
                Orientation::Vertical => gutter_rect.size.height,
            };
            let local_bounds = crate::prepared_paint::local(
                ctx,
                &self.committed_bounds,
                self.geometry.is_reactive(),
            );
            let local_gutter = crate::prepared_paint::to_local_rect(
                ctx,
                &self.committed_bounds,
                self.geometry.is_reactive(),
                gutter_rect,
            );
            let gutter_rect = crate::prepared_paint::visual_rect(
                ctx,
                &self.committed_bounds,
                self.geometry.is_reactive(),
                crate::prepared_paint::visual(
                    ctx,
                    &self.committed_bounds,
                    self.geometry.is_reactive(),
                    local_bounds,
                    local_gutter,
                ),
            );
            paint_split_gutter(ctx, part, gutter_rect, seam_run, g, self.resizable);
        }
    }
}

impl openapp_widget::Sizable for Splitter {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Splitter {
    fn apply_ax_value(&self, action: openapp_a11y::AxValueAction) {
        if !self.resizable {
            return;
        }
        match action {
            openapp_a11y::AxValueAction::Increment => {
                let _ = self.nudge_focused_seam(1);
            }
            openapp_a11y::AxValueAction::Decrement => {
                let _ = self.nudge_focused_seam(-1);
            }
            openapp_a11y::AxValueAction::SetValue(v) => {
                if !v.is_finite() {
                    return;
                }
                if let Some(i) = self.focused_seam_clamped() {
                    let start = self.current_weights();
                    let content = openapp_layout::panes::pane_space(
                        self.split_axis_extent(
                            self.committed_bounds
                                .local()
                                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                                .size,
                        ),
                        start.len(),
                        self.gutter(),
                    )
                    .0;
                    let delta =
                        ((v as f32).clamp(0.0, 1.0) - self.focused_seam_fraction()) * content;
                    if let Some(new) = self.conserved_drag(&start, i, delta) {
                        self.sizes.set_if_changed(new);
                    }
                }
            }
        }
    }
}

/// The shared accessibility builders: relabel the divider ("Sidebar
/// width"), hide it, or name a non-resizable splitter as a group.
impl openapp_widget::Accessible for Splitter {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Splitter {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node
            || self
                .accessibility()
                .is_none_or(|node| node.state.numeric.is_none())
        {
            return openapp_widget::AxActionTable::default();
        }
        openapp_widget::AxActionTable::default().values(|action, _ctx| self.apply_ax_value(action))
    }

    /// The keyboard focus ring around the focused seam's grab band,
    /// through the one ring painter, keyboard-only (the focus-visible
    /// discipline). Painted OVER the panes: a chrome-less Splitter's seam is a
    /// zero-width line between them, so a ring drawn by the body would be
    /// covered by any pane that paints a fill.
    fn paint_over_children(
        &self,
        ctx: &mut PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let (ring, armed) = crate::pseudo_state_paint::default_focus_ring(psr, ctx.app_theme());
        let (band, ring) = match self.focused_seam_band(rect) {
            Some(band) if self.resizable => {
                let local = self
                    .committed_bounds
                    .local()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
                let band = self.committed_bounds.to_local_rect(band);
                (
                    self.committed_bounds
                        .to_committed_visual_rect(self.committed_bounds.visual(local, band)),
                    ring,
                )
            }
            _ => (rect, openapp_style::ResolvedOutline::NONE),
        };
        self.effects.paint_outline(ctx, band, 0.0, ring, armed);
    }

    /// The focus ring reaches past the cross-axis edges.
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.effects.outline_reach()
    }

    /// The ink outside the bounds RIGHT NOW (the painted ring).
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.effects.painted_outline_reach()
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if ctx.detached_frame().is_some() && !self.geometry.is_reactive() {
            self.geometry.set_detached(PreparedSplit::new(
                bounds.size,
                split_rects(
                    self.pane_count(),
                    self.orientation.get(),
                    &self.mins,
                    self.collapsible,
                    self.gutter(),
                    &self.sizes.peek(),
                    bounds.size,
                ),
                self.orientation.get(),
            ));
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some({
            let n = self.pane_count();
            let orientation = self.orientation.clone();
            let mins = self.mins.clone();
            let collapsible = self.collapsible;
            let divider_style = self.divider_style.clone();
            let weights = self.sizes.clone();
            openapp_widget::GeometryMount::derived(&self.geometry, move |bounds| {
                derived_with_eq(
                    |a, b| a == b,
                    move || {
                        let bounds = bounds.get()?;
                        let orientation = orientation.get();
                        let panes = split_rects(
                            n,
                            orientation,
                            &mins,
                            collapsible,
                            split_gutter(divider_style.as_ref(), true),
                            &weights.get(),
                            bounds.size,
                        );
                        Some(PreparedSplit::new(bounds.size, panes, orientation))
                    },
                )
            })
            .also_bounds(&self.committed_bounds)
        })
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// **The conserved find-seam MouseDown→Move→Up drag + the collapse
    /// double-click**, over N−1 seams:
    ///
    /// - **MouseDown** scans the N−1 seams (`Self::seam_hit`); a press on seam
    ///   `i` captures the conserved baseline (`PaneDrag`) and returns
    ///   `Handled`. The second press of a double-click (`click_count` even,
    ///   from the platform's one ClickCounter) on the SAME seam as the press
    ///   before it — when `collapsible` — fires the `Self::collapse_toggle`
    ///   gesture instead of starting a drag. A
    ///   press in a pane INTERIOR (no seam hit) returns `Ignored` so interior
    ///   child clicks keep bubbling (`drag_state` stays `None` — the
    ///   drag-isolation contract).
    /// - **MouseMove** (while dragging) writes the CONSERVED adjacent-only update
    ///   (`Self::conserved_drag`) — `sizes[i] += δ; sizes[i+1] −= δ`, snapped to
    ///   the adjacent mins (or to zero when `collapsible`) — via ONE `sizes.set`,
    ///   which the `taffy_style_contribution` subscription turns into one re-solve. Every
    ///   non-adjacent weight is byte-unchanged (the Entry 29 R4 fix,
    ///   `architectural_debt.md:1919`).
    /// - **MouseUp** clears `drag_state`.
    ///
    /// Gated on [`Self::resizable`] (a non-resizable Splitter ignores every
    /// event; children still bubble normally).
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let axis = self.orientation.clone();
        let drag = self.drag_state.clone();
        let target = mount.repaint_handle();
        *self.orientation_watch.borrow_mut() =
            Some(openapp_signals::guarded_root_effect(move || {
                let axis = axis.get();
                if drag
                    .peek()
                    .is_some_and(|drag| drag.baseline.orientation != axis)
                {
                    target.cancel_pointer_gesture();
                }
            }));
    }

    fn cancel_pointer_gesture(&self) {
        self.drag_state.set(None);
        self.last_seam_press.set(None);
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if self
            .drag_state
            .peek()
            .is_some_and(|drag| drag.baseline.orientation != self.orientation.get())
        {
            ctx.cancel_pointer_gesture();
            self.drag_state.set(None);
            return EventResult::Handled;
        }
        // R1 gate — a non-resizable Splitter ignores every event.
        if !self.resizable {
            return EventResult::Ignored;
        }
        let bounds = self
            .committed_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let extent = self.split_axis_extent(bounds.size);
        // An unprepared or degenerate box has no grabbable seam.
        if extent <= 0.0 {
            return EventResult::Ignored;
        }
        let direction = ctx.direction();
        let pos_axis = |pos: &SpacePoint<Local>| match self.orientation.get() {
            Orientation::Horizontal => direction.delta(pos.x),
            Orientation::Vertical => pos.y,
        };

        if let Some(result) = divider_pointer(
            &self.drag_state,
            ctx,
            event,
            divider_cursor(self.orientation.get()),
            |pos| pos_axis(&self.committed_bounds.to_local(pos)),
            |pos, click_count| {
                let local = self.committed_bounds.to_local(pos);
                let hit = self.seam_hit(local);
                // U6-16 — the count comes from the one ClickCounter; `% 2` keeps
                // the pairing (press 3 starts afresh, so a triple-click does not
                // collapse and then restore).
                let previous = self.last_seam_press.replace(hit);
                let i = hit?;
                self.focused_seam.set(i);
                if self.collapsible && click_count % 2 == 0 && previous == Some(i) {
                    self.last_seam_press.set(None);
                    if let Some(next) = self.collapse_toggle(&self.current_weights(), i) {
                        self.sizes.set_if_changed(next);
                    }
                    return Some(DividerStart::Handled);
                }
                Some(DividerStart::Drag(PaneDrag {
                    orientation: self.orientation.get(),
                    divider_index: i,
                    start_sizes: self.current_weights(),
                }))
            },
            |drag, delta| {
                if let Some(next) =
                    self.conserved_drag(&drag.start_sizes, drag.divider_index, delta)
                {
                    self.sizes.set_if_changed(next);
                }
            },
        ) {
            return result;
        }
        match event {
            // The splitter's own keys: an arrow that a control in a pane left
            // unhandled moves no divider.
            UiEvent::KeyDown { key, .. } if ctx.bubbled_from().is_none() => {
                let handled = split_keyboard_steps(
                    self.orientation.get(),
                    &ctx.direction().horizontal_key(key),
                )
                .is_some_and(|steps| self.nudge_focused_seam(steps));
                if handled {
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            _ => EventResult::Ignored,
        }
    }

    /// **The resize cursor over EACH of the N−1 seams.** Returns
    /// `EwResize` (Horizontal) / `NsResize` (Vertical) when `local_pos` along the
    /// split axis is within `Self::grab_half_band` of ANY seam; `None` in a
    /// pane interior (between seams). The runtime cursor walk
    /// translates the pointer to the widget's LOCAL space, so the seam is the
    /// region-local `Self::seam_local_offsets` value (NOT
    /// a window-space origin). Gated on [`Self::resizable`].
    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        if !self.resizable {
            return None;
        }
        let bounds = self
            .committed_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let extent = self.split_axis_extent(bounds.size);
        if extent <= 0.0 {
            return None;
        }
        self.seam_hit(local_pos)
            .map(|_| divider_cursor(self.orientation.get()))
    }

    /// Focusable when it is an interactive resize control — i.e.
    /// `resizable` AND it actually has a gutter (`seam_count() >= 1`). A
    /// non-resizable or single-pane Splitter has nothing to adjust, so it stays
    /// out of the tab ring (and publishes no interactive AXSplitter). This is
    /// what makes it keyboard-reachable: returning `false` would mean the
    /// runtime never tab-focuses it and KeyDown never arrives.
    fn is_focusable(&self) -> bool {
        self.resizable && self.seam_count() >= 1
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "Splitter"
    }

    /// **AccessKit node — the divider is an operable AXSplitter.**
    /// Publishes [`openapp_a11y::AxRole::Splitter`] (the operable separator,
    /// which maps to `accesskit::Role::Splitter`) carrying the focused seam's
    /// position as a navigable `AxNumeric { value, min: 0, max: 1 }`, so
    /// VoiceOver announces the divider position and is offered Focus and the
    /// adjust gesture. When there is no seam (fewer than two panes /
    /// non-resizable) a Splitter with nothing to resize publishes no
    /// interactive node: nothing at all, or a `Group` when the app declared a
    /// name or a role. (It is not the structural `Separator`, which is
    /// offered no action.)
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // Only an interactive (resizable, has-a-seam) Splitter publishes the
        // AXSplitter — matching `is_focusable()`.
        if !self.resizable || self.focused_seam_clamped().is_none() {
            return self
                .ax
                .opted_in()
                .then(|| openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Group));
        }
        // Popup insertion can publish the role before its first geometry pass.
        // Publish the constrained numeric position only after that pass owns it.
        let mut node = split_accessibility(
            self.committed_bounds
                .local()
                .map(|_| self.focused_seam_fraction()),
        );
        node.state = node.state.with_orientation(match self.orientation.get() {
            Orientation::Horizontal => openapp_widget::AxOrientation::Vertical,
            Orientation::Vertical => openapp_widget::AxOrientation::Horizontal,
        });
        Some(node)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // Q39 Path B (mirrors `Column::children`): populate `out` with the
        // registered arena ids in declaration order. The order MUST match the
        // rect order `structural_placement` returns (the runtime zips
        // `children()` ids with the returned rects).
        out.extend(self.children.ids().iter().copied());
    }

    /// The N panes sit END TO END along the split axis with an `N − 1`
    /// gutter between them. `gap` is `Self::gutter`, the same one number the
    /// pane carve reads (`openapp_layout::panes::pane_space`), so the floor
    /// and the carve cannot drift.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::sequence(
            match self.orientation.get() {
                Orientation::Horizontal => openapp_widget::FlexDirection::Row,
                Orientation::Vertical => openapp_widget::FlexDirection::Column,
            },
            self.gutter(),
            openapp_widget::FloorAxes::Both,
            self.children.ids().iter().copied(),
        ))
    }
    /// **The de-risk subscription edge + the structural-container declaration.**
    ///
    /// Reads `self.sizes.get()` so the reconcile loop's per-widget
    /// `push_widget_tracking(id, LayoutAffecting)` guard (`shadow.rs`) records
    /// the `(Splitter, sizes-signal, LayoutAffecting)` edge EVERY pass — under
    /// the connected-tree solve a structural-placement container's
    /// `Renderable::layout` is NOT invoked, so this hook is the live
    /// subscription site. Without it an interactive `sizes.set` (the drag
    /// in `01b`) marks NOTHING `layout_dirty`, the nothing-dirty skip gate
    /// re-publishes the stale region rects, and the drag never re-splits
    /// (`architectural_debt.md:1919`). `.get()` (subscribe), NOT `.peek()`;
    /// `structural_placement` then reads the same `sizes` via `.peek()` (no
    /// duplicate edge — the subscription index dedups on the full `(id, sig,
    /// tag)` tuple).
    ///
    /// Returns an own-size-only `StructuralContainer` (children EMPTY): the
    /// post-solve structural-placement pass re-stamps the children Absolute at
    /// the region rects. The children solve in flow on the FIRST solve of fresh
    /// topology ONLY — the post-solve structural-placement pass re-stamps them
    /// `Absolute` on the shadow node and that stamp PERSISTS, so from the
    /// second solve on this container has no in-flow content and its `Auto`
    /// size is content-ZERO (the runtime relies on it — a `.fill()`
    /// container has to compress to its flex share, not to its content). A
    /// container that must not collapse in a HUGGING parent therefore needs a
    /// `min_size` FLOOR, which is the only declaration that survives the
    /// freeing of `own_size`.
    /// `own_size` is `None` — the Splitter fills the area its parent assigns
    /// (`c.constrain(c.max)`). `None` only when there are NO registered children
    /// (no node to place).
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        let _ = self.orientation.get();
        let _ = self.sizes.get();
        // hairline-parts — the gutter part's `thickness` carves the N−1 gutter
        // bands, so it subscribes on this live connected-tree site too.
        let _ = split_gutter(self.divider_style.as_ref(), true);
        if self.children.ids().is_empty() {
            // Heat 3 / U5-1 c — empty, it fills the box its parent gives it.
            return Some(openapp_widget::TaffyStyleContribution::IntrinsicFill);
        }
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// **The DRIVER-INDEPENDENT structural-placement source (generalized to
    /// N).** Calls [`Self::compute_split_rects`] fed the SOLVED Splitter box
    /// (`own_solved_size`) and pushes N [`openapp_widget::StructuralChildPlacement`]
    /// by zipping `child_ids` with the rect `Vec`, in `children()` order. The
    /// substrate is already N-ary
    /// ([`openapp_widget::StructuralPlacement::children`] is a `Vec`), so this
    /// places all N rects. `own_size` is `None` (the
    /// Splitter fills the box its parent assigned). `solved_children` is unused
    /// (the regions split the solved box). `None` when there are no placeable
    /// children.
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let rects = self.compute_split_rects(own_solved_size);
        if self.children.ids().is_empty() {
            return None;
        }
        // Zip ids with rects in declaration order. `compute_split_rects`
        // returns exactly `pane_count()` rects and `child_ids.len() ==
        // pane_count()` post-registration, so the zip covers every child; a
        // defensive zip (rather than index) tolerates any transient length
        // skew without panicking.
        let children: Vec<openapp_widget::StructuralChildPlacement> = self
            .children
            .ids()
            .iter()
            .copied()
            .zip(rects)
            .map(|(id, rect)| {
                openapp_widget::StructuralChildPlacement::visual(
                    id,
                    direction.visual(
                        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                            0.0,
                            0.0,
                            own_solved_size.width,
                            own_solved_size.height,
                        ),
                        rect,
                    ),
                    false,
                )
            })
            .collect();
        if children.is_empty() {
            return None;
        }
        Some(openapp_widget::StructuralPlacement::new(children))
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.children.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        if let Some(index) = self.children.forget(id) {
            if index < self.mins.len() {
                self.mins.remove(index);
            }
            if index < self.sizes.peek().len() {
                self.sizes.update_if_changed(|sizes| {
                    sizes.remove(index);
                });
            }
            if self.drag_state.peek().is_some() {
                self.drag_state.set(None);
            }
        }
    }
}

/// Free-function shorthand for [`Splitter::new`].
///
/// Matches the rest of the `openapp-widgets` convention (`sidebar(...)`,
/// `container()`, `column()`, …): a lowercase free-fn
/// constructor re-exported from the crate root beside the type. The N children
/// lay out evenly by default (N equal weights); chain the builders
/// ([`Splitter::orientation`], [`Splitter::sizes`], [`Splitter::mins`],
/// [`Splitter::collapsible`], …) to configure.
pub fn splitter(panes: Vec<impl Widget>) -> Splitter {
    Splitter::new(panes)
}

/// One pure producer for placement, prepared interaction, and divider ink.
fn split_rects(
    n: usize,
    orientation: Orientation,
    mins: &[f32],
    collapsible: bool,
    gutter_width: f32,
    weights: &[f32],
    parent_size: Size,
) -> Vec<SpaceRect<Local>> {
    let (extent, edge) = match orientation {
        Orientation::Horizontal => (parent_size.width, openapp_geo::RectEdge::Left),
        Orientation::Vertical => (parent_size.height, openapp_geo::RectEdge::Top),
    };
    let (content, gap) = openapp_layout::panes::pane_space(extent, n, gutter_width);
    let extents = split_axis_extents(mins, weights, n, content, collapsible);
    let mut rects = vec![SpaceRect::default(); n];
    openapp_layout::panes::place_panes(
        &mut rects,
        SpaceRect {
            origin: SpacePoint::ZERO,
            size: parent_size,
        },
        edge,
        gap,
        &extents,
    );
    rects
}
fn split_axis_extents(
    mins: &[f32],
    raw_weights: &[f32],
    n: usize,
    content: f32,
    collapsible: bool,
) -> Vec<f32> {
    let effective_mins;
    let mins = if collapsible {
        effective_mins = (0..n)
            .map(|i| {
                if openapp_geo::finitize_length(raw_weights.get(i).copied().unwrap_or(0.0)) == 0.0 {
                    0.0
                } else {
                    mins.get(i).copied().unwrap_or(0.0)
                }
            })
            .collect::<Vec<_>>();
        &effective_mins[..]
    } else {
        mins
    };
    let mut extents = vec![0.0; n];
    openapp_layout::panes::resolve_pane_extents(&mut extents, content, mins, raw_weights);
    extents
}
fn normalized_weights(raw: &[f32], n: usize) -> Vec<f32> {
    if n == 0 {
        return Vec::new();
    }

    let mut w: Vec<f32> = (0..n)
        .map(|i| {
            let v = raw.get(i).copied().unwrap_or(0.0);
            // Finitize BEFORE the `.max(0.0)` floor: `NaN.max(0.0) == 0.0`
            // and a negative floors to `0.0`, but `+Inf.max(0.0) == +Inf`
            // SURVIVES — and a surviving `+Inf` weight makes
            // `slack * Inf / Σw(==Inf) == NaN` in `solve_axis_extents`,
            // escaping as a NaN pane extent. Neutralize every non-finite
            // weight to `0.0` so the asymmetric clamp is closed (the
            // layout-crate finiteness-SSOT pattern; if ALL weights are
            // non-finite/zero the `total <= 0.0` fallback below still
            // fires → equal split).
            if v.is_finite() {
                v.max(0.0)
            } else {
                0.0
            }
        })
        .collect();
    let total: f32 = w.iter().sum();
    if total <= 0.0 {
        // Degenerate: no usable ratios → equal split.
        w = vec![1.0; n];
    }
    w
}
#[derive(Clone, PartialEq)]
struct PreparedSplit {
    size: Size,
    panes: Vec<SpaceRect<Local>>,
    seams: Vec<f32>,
}
impl PreparedSplit {
    fn new(size: Size, panes: Vec<SpaceRect<Local>>, orientation: Orientation) -> Self {
        let seams = panes
            .windows(2)
            .map(|pair| match orientation {
                Orientation::Horizontal => {
                    (pair[0].origin.x + pair[0].size.width + pair[1].origin.x) / 2.0
                }
                Orientation::Vertical => {
                    (pair[0].origin.y + pair[0].size.height + pair[1].origin.y) / 2.0
                }
            })
            .collect();
        Self { size, panes, seams }
    }
}

const GUTTER_DEFAULT_THICKNESS: f32 = 1.0;

/// **The split gutter's width along the split axis** for the one divider owner.
///
/// The gutter EXISTS iff the caller gave a `divider_style(..)` part: `None` is
/// no gutter (`0.0`, the zero-gap abutting default); `Some(part)` is the part's
/// `thickness`, defaulting to [`GUTTER_DEFAULT_THICKNESS`]. So there is no
/// "styled but invisible" state — `divider_style(HairlineStyle::new().color(c))`
/// paints a 1 px gutter in `c`.
///
/// `tracked == true` reads through the kind's SUBSCRIBING resolver (layout /
/// geometry derivation: a bound thickness signal relayouts). `tracked == false`
/// PEEKS (event / placement paths that must not add subscription edges) with
/// the kind's sanitization rule (`finitize_length`), so both read the same value.
pub(crate) fn split_gutter(style: Option<&HairlineStyle>, tracked: bool) -> f32 {
    match style {
        None => 0.0,
        Some(part) if tracked => part.resolve_thickness(GUTTER_DEFAULT_THICKNESS),
        Some(part) => openapp_geo::finitize_length(
            part.thickness
                .as_ref()
                .map_or(GUTTER_DEFAULT_THICKNESS, openapp_widget::MaybeSignal::peek),
        ),
    }
}

/// Paint one split gutter band through the HAIRLINE kind's ONE rule geometry.
/// `band` is the carved gutter (full cross extent of the split), `seam_run` the
/// axis the seam runs ALONG; the part's `inset` trims the ink at both ends of
/// the seam, and its `color` fills it — by default THE derived handle ink when
/// the user drags the gutter (`grabbed`: a resizable Splitter), else THE
/// derived rule ink (a line between two panes).
pub(crate) fn paint_split_gutter(
    ctx: &mut PaintCtx<'_>,
    part: &HairlineStyle,
    band: SpaceRect<openapp_geo::space::Committed>,
    seam_run: Orientation,
    thickness: f32,
    grabbed: bool,
) {
    // A gutter the user drags is a PART of the control (card `w5-151`, WCAG
    // 1.4.11).
    let stock = if grabbed {
        openapp_style::defaults::handle(ctx.app_theme())
    } else {
        openapp_style::defaults::rule(ctx.app_theme())
    };
    let ink = part.resolve_color(stock, ctx.app_theme());
    let rule = HairlineStyle::rule_rect(band, seam_run, thickness, part.resolve_inset(0.0));
    ctx.painter.fill_rect(rule, &Paint::Solid(ink));
}

/// Shared split-control keyboard policy in physical pane coordinates.
pub(crate) fn split_keyboard_steps(
    orientation: Orientation,
    key: &openapp_platform::Key,
) -> Option<i32> {
    use openapp_platform::Key;
    match (orientation, key) {
        (Orientation::Horizontal, Key::ArrowRight) | (Orientation::Vertical, Key::ArrowDown) => {
            Some(1)
        }
        (Orientation::Horizontal, Key::ArrowLeft) | (Orientation::Vertical, Key::ArrowUp) => {
            Some(-1)
        }
        (_, Key::PageUp) => Some(10),
        (_, Key::PageDown) => Some(-10),
        _ => None,
    }
}
pub(crate) fn split_step_delta(content: f32, steps: i32) -> f32 {
    (content * 0.02).max(1.0) * steps as f32
}
pub(crate) fn split_accessibility(fraction: Option<f32>) -> openapp_widget::AccessibilityNode {
    openapp_widget::AccessibilityNode::new(
        // w3-19 — the OPERABLE separator: an AT is offered Focus and the
        // adjust gesture (`Separator` is structural and is offered nothing).
        openapp_a11y::AxRole::Splitter,
    )
    // An operable control names itself (the G14 yardstick): the default
    // name comes from the compiled-in widget catalog
    // (`split-divider-label`), localized with the other widget strings.
    .with_name(Some(crate::collection_a11y::ax_readout(
        crate::bundled_i18n::tr!("split-divider-label"),
    )))
    // Card `w5-116`: the locale's percent (catalog + the one number formatter).
    .with_value(fraction.map(crate::collection_a11y::percent_readout))
    .with_state(
        openapp_widget::AxState::default().with_numeric(Some(
            openapp_widget::AxNumeric::default()
                .with_value(fraction.map(f64::from))
                .with_min(Some(0.0))
                .with_max(Some(1.0))
                .with_step(Some(0.02)),
        )),
    )
}

/// Pointer capture shared by the pane and Sidebar adapters. Only this producer
/// owns Down/Move/Up; adapters supply their geometry and owned model write.
#[derive(Clone, Debug)]
pub(crate) struct DividerDrag<T> {
    start_mouse: f32,
    baseline: T,
}
pub(crate) enum DividerStart<T> {
    Drag(T),
    Handled,
}
pub(crate) fn divider_pointer<T: Clone + 'static>(
    state: &Signal<Option<DividerDrag<T>>>,
    ctx: &mut EventCtx<'_>,
    event: &UiEvent<openapp_geo::space::Committed>,
    cursor: CursorIcon,
    axis: impl Fn(SpacePoint<openapp_geo::space::Committed>) -> f32,
    mut begin: impl FnMut(SpacePoint<openapp_geo::space::Committed>, u8) -> Option<DividerStart<T>>,
    mut update: impl FnMut(&T, f32),
) -> Option<EventResult> {
    match event {
        UiEvent::MouseDown {
            button: MouseButton::Left,
            pos,
            click_count,
            ..
        } => Some(match begin(*pos, *click_count) {
            Some(DividerStart::Drag(baseline)) => {
                ctx.hold_cursor_until_release(cursor);
                state.set(Some(DividerDrag {
                    start_mouse: axis(*pos),
                    baseline,
                }));
                EventResult::Handled
            }
            Some(DividerStart::Handled) => EventResult::Handled,
            None => EventResult::Ignored,
        }),
        UiEvent::MouseMove { pos, .. } => Some(if let Some(drag) = state.peek() {
            update(&drag.baseline, axis(*pos) - drag.start_mouse);
            EventResult::Handled
        } else {
            EventResult::Ignored
        }),
        UiEvent::MouseUp {
            button: MouseButton::Left,
            ..
        } => Some(if state.peek().is_some() {
            state.set(None);
            EventResult::Handled
        } else {
            EventResult::Ignored
        }),
        _ => None,
    }
}
pub(crate) fn nearest_divider(axis: f32, seams: &[f32], half_band: f32) -> Option<usize> {
    seams
        .iter()
        .enumerate()
        .map(|(i, &seam)| (i, (axis - seam).abs()))
        .filter(|&(_, distance)| distance <= half_band)
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(i, _)| i)
}
pub(crate) fn divider_cursor(orientation: Orientation) -> CursorIcon {
    match orientation {
        Orientation::Horizontal => CursorIcon::EwResize,
        Orientation::Vertical => CursorIcon::NsResize,
    }
}
