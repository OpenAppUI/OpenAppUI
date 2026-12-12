//! [`FrameFlameGraphPane`] — per-frame flame-graph Widget.
//!
//! This file is the thin Widget shell: the struct, its accessors, the
//! [`PaintedBar`] rendered-structure record, and the `Widget` / `Renderable`
//! trait glue. The pure geometry + per-phase hue palette live
//! in [`super::flame_graph_layout`]; the `ctx.painter`-driving paint pass
//! lives in [`super::flame_graph_paint`]. The
//! `Renderable::paint` / `Widget::handle` bodies DELEGATE to those
//! modules, so this file stays inside the C13-panes-LOC budget while every
//! pane renders byte-identically.
//!
//! # Render shape — classic single-frame flame
//!
//! The frame's time renders as
//! "**horizontal stacked bars; outer bar = step, inner bars =
//! widgets/signals/effects**", reading "**where did this frame's time go**"
//! at a glance. The DEFAULT
//! (Recent) view is a **classic Brendan-Gregg single-frame flame**:
//! the most-recent COMPLETED `frame` span's tree, laid out as a
//! near-full-width `frame` ROOT at the base with its `widget` / signal /
//! effect descendants stacked ABOVE it (the flame grows UP), each child's
//! width ∝ its duration and clamped ≤ its parent (icicle containment), rows
//! tall enough to read and scaled to FILL the viz vertically, each bar
//! carrying its span name painted inside it, and a 16.6ms budget marker bound
//! to the bar stack. The geometry that lays this out is
//! [`super::flame_graph_layout::compute_classic_flame_layout`]; the Recent
//! selection + dispatch + per-bar labels + bar-stack-bound marker live in
//! [`super::flame_graph_paint::paint_flame_graph`].
//!
//! The wall-time TIMELINE geometry
//! ([`super::flame_graph_layout::compute_bar_layout`], which tiles every window
//! frame side-by-side along one shared X axis) serves the Timeline
//! mode; the classic geometry is a second layout function. Both share the
//! per-phase WCAG hue palette
//! ([`super::flame_graph_layout::color_for_phase`]).
//!
//! Depth is derived purely from the `parent` chain the collector hands us
//! (`panes.rs:84-146`), so the layout is **fork-agnostic**: it hardcodes no
//! span-name assumption beyond `"frame"`-selects-the-Recent-root.
//!
//! # Color mapping — distinct, WCAG-legible HUE per phase
//!
//! The per-phase hue palette + the [`super::flame_graph_layout::color_for_phase`]
//! resolver live in [`super::flame_graph_layout`]; the WCAG-legibility +
//! chroma-distinctness unit tests live there too.
//!
//! # Custom-paint escape hatch
//!
//! Visualization widgets MAY use the `Painter::fill_rect` /
//! `stroke_path` direct calls in lieu of composed widget children. The
//! FrameFlameGraph pane is the canonical visualization-widget consumer.
//!
//! # Theme witness
//!
//! Bar fill colors derive from `ctx.theme.*` per paint; the reference line
//! color is `ctx.app_theme().error` (canonical "over-budget" red). Light vs dark
//! themes produce visibly distinct rasterizations; PNG goldens pin both.

use std::cell::{Cell, RefCell};

use openapp_geo::space::Committed;
use openapp_platform::UiEvent;
use openapp_signals::Signal;
use openapp_trace::SpanId;
use openapp_widget::{AccessibilityNode, EventCtx, EventResult, PaintCtx, Renderable, Widget};

use super::flame_graph_layout::{
    compute_back_chip_rect, compute_fps_toggle_chip_rect, compute_mode_chip_rect, drill_target,
    rect_contains,
};
use super::flame_graph_paint::paint_flame_graph;
use crate::inner::subscriber::{RingDerived, RingEpochGate};

/// Number of trailing frames to render. Matches
/// [`crate::panes::FrameFlameGraph::default()`] (60 frames @ 60fps = 1
/// second of history).
const FRAME_WINDOW: usize = 60;

/// The four user-selectable Frame Flame Graph view modes,
/// surfaced as the header "mode bar" chips (`Recent | Worst | Aggregate |
/// Timeline`).
///
/// The enum, the reactive `flame_mode` state, the public accessors, the chip
/// paint and the chip hit-test form the selector; the paint pass dispatches
/// on the mode. `Worst` is the
/// `#[default]` (the constructed default view).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlameMode {
    /// The most-recent completed frame's classic single-frame flame. Retained as
    /// a programmatic view but NOT a user-selectable mode-bar chip (see
    /// `ALL_FLAME_MODES`): it re-renders the newest frame on EVERY paint, so
    /// under a busy trace stream it flashes/stutters. The stable
    /// [`FlameMode::Worst`] is the default in its place.
    Recent,
    /// The slowest frame in the window. The DEFAULT
    /// view — stable, since the slowest frame does not change on every paint.
    #[default]
    Worst,
    /// All frames merged by call path into the window's average frame
    /// (summed per path, divided by the frame count).
    Aggregate,
    /// The wall-time timeline of every window frame side-by-side.
    Timeline,
}

/// The user-selectable modes in chip order (`Worst | Aggregate | Timeline`) —
/// the single source of truth the paint pass + hit-test iterate over. `Recent`
/// is deliberately excluded: it flashes under load (see [`FlameMode::Recent`]).
pub(super) const ALL_FLAME_MODES: [FlameMode; 3] =
    [FlameMode::Worst, FlameMode::Aggregate, FlameMode::Timeline];

impl FlameMode {
    /// The chip label painted inside this mode's selector chip.
    pub(super) fn label(self) -> &'static str {
        match self {
            FlameMode::Recent => "Recent",
            FlameMode::Worst => "Worst",
            FlameMode::Aggregate => "Aggregate",
            FlameMode::Timeline => "Timeline",
        }
    }
}

/// Frame Flame Graph Widget pane — the DEFAULT (Recent) view renders the
/// most-recent COMPLETED frame's span tree as a classic Brendan-Gregg flame:
/// the `frame` span is the near-full-width root at the base with
/// its `widget` / signal / effect descendants stacked ABOVE it by ancestry
/// depth, each width ∝ duration ≤ its parent, area-filling the viz, labeled
/// inside each wide bar, plus a 16.6ms budget marker bound to the bar stack.
///
/// # FPS-overlay toggle widget
///
/// This pane's header chrome carries a "Show FPS
/// overlay" toggle chip — the canonical UI for flipping the
/// inspected-runtime overlay paint. The toggle chip lives at the right edge
/// of the header strip; the active state is rendered with the same
/// 0x33-alpha highlight fill the DirtyDiff pivot toggle uses.
///
/// **Click affordance.** The chip reads and toggles the shared overlay flag,
/// also used by the status bar, shortcuts and inspected runtime. The shared
/// setter invalidates the epoch and wakes paint; this pane has no local mirror.
/// Other pane state is constructed in the tool scope.
pub struct FrameFlameGraphPane {
    trace_epoch: std::rc::Rc<crate::inner::window::TraceEpochPublication>,
    /// Number of trailing frames to render. Default 60 (`FRAME_WINDOW`).
    pub frame_window: usize,
    /// Last-painted bounds in window-local logical pixels.
    ///
    /// Recorded by [`Renderable::paint`] each frame; consumed by
    /// [`Widget::handle`] so the FPS-toggle chip click hit-test operates
    /// on the EXACT same `Rect` the visible chip was painted at.
    geometry_bounds: openapp_widget::GeometryBounds,
    current_geometry: std::rc::Rc<
        openapp_widget::PreparedGeometry<std::rc::Rc<super::flame_graph_paint::FlameGeometry>>,
    >,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: std::rc::Rc<Cell<u64>>,
    /// **Click-to-drill** — the currently drilled-into
    /// span, or `None` for the full-window view.
    ///
    /// Scope-local `Signal` (BC #3 / BC #9). A `set()` write enqueues the
    /// canonical one-state DevTools-window repaint so the next paint observes
    /// the new filter. When `Some(id)`, `paint` renders only that span's
    /// transitive subtree and shows a "← Back" drill-out chip; when `None`,
    /// the full 60-frame window. Written via [`Self::drill_into`] /
    /// [`Self::drill_out`]; read (peek) via [`Self::focused_span`].
    focused_span: Signal<Option<SpanId>>,
    /// The currently-selected view mode (the header mode-bar
    /// selection). Default [`FlameMode::Worst`] (the stable view; `Recent`
    /// flashes under load and is no longer a mode-bar chip).
    ///
    /// Scope-local `Signal` (BC #3 / BC #9 — no process-global, no static
    /// `Signal`), mirroring [`Self::focused_span`] / [`crate::overlays::fps_overlay_enabled`]
    /// exactly. A `set()` write enqueues the canonical one-state DevTools-window
    /// repaint so the next paint observes the new mode (and re-highlights the
    /// active chip). Written via [`Self::set_flame_mode`]; peeked via
    /// [`Self::flame_mode`]; read via `Signal::get` ([`Self::flame_mode_get`])
    /// in the paint pass so the paint re-registers a subscription edge.
    flame_mode: Signal<FlameMode>,
    /// The Timeline frame-drill target (the frame the Timeline
    /// view drilled into), or `None`. A SEPARATE `Signal` from
    /// [`Self::focused_span`] (the span-subtree drill) — both are kept
    /// (the FLAME-GRAPH CONSTRAINT). The Timeline frame-click writes it.
    /// Scope-local `Signal`
    /// (BC #3 / BC #9); default `None`.
    selected_frame: Signal<Option<SpanId>>,
    /// The bar under the pointer (`None` off the bars). Written on a
    /// pointer move only when it changes; the paint reads it (outline + the
    /// readout's name and absolute duration), so a hover repaints the pane once.
    hovered: Signal<Option<SpanId>>,
    pub(super) scroll: openapp_widgets::ScrollController,
    pub(super) bar_parts: crate::inner::chrome_fallback::GraphiteBar,
    /// **Click-to-drill** — the `(SpanId, Rect)` of every
    /// flame bar painted in the most-recent `paint`, in logical pixels.
    ///
    /// Recorded by [`Renderable::paint`]; consumed by [`Widget::handle`]
    /// so a flame-body click hit-tests the EXACT rects the visible bars were
    /// painted at. Cleared + repopulated at the top of each `paint`. The
    /// hit-test scans innermost-first (the deepest matching bar wins).
    painted_bars: RefCell<
        Vec<(
            SpanId,
            openapp_geo::space::Rect<openapp_geo::space::Committed>,
        )>,
    >,
    /// **Name+ancestry-bearing painted-bar record.**
    ///
    /// The depth-resolved bar tree, recorded at the SAME paint-loop site as
    /// [`Self::painted_bars`] but carrying the bar's `name`, `parent`, and
    /// computed `depth` in addition to its rect. This is the
    /// rendered-structure accessor the pixel-witness tests consume.
    /// Cleared + repopulated each `paint` alongside `painted_bars`.
    painted_bars_detailed: RefCell<Vec<PaintedBar>>,
    /// The logical x of the 16.6ms budget boundary for the
    /// MOST-RECENT depth-0 `frame` slot painted this frame
    /// (`frame_origin_x + FRAME_BUDGET_NS · scale_x`), or `None` if no frame
    /// slot painted (empty window). The flame-witness harness reads this (via
    /// [`Self::reference_line_x`]) so its reference-line probe samples the
    /// EXACT production column, never a stale window-wide constant.
    reference_line_x: Cell<Option<f32>>,
    /// phase4.7c PART 1 — single-sourced ring-epoch repaint gate (repaint only
    /// when the ring grew; idle ⇒ idle-skip). See [`RingEpochGate`].
    epoch_gate: RingEpochGate,
    /// The bars collected from the ring, held per ring revision and
    /// `(frame_window, focused)` and shared by the scroll extent and the
    /// geometry (a resize re-lays the bars without re-querying the ring).
    pub(super) flame_bars: super::flame_graph_paint::FlameBarsCache,
}

/// **One rendered bar, with name + ancestry + depth + rect.**
///
/// The `painted_bars_detailed` record. `depth` is the ancestry-hop count the
/// icicle layout computed (0 = the local-root `frame` bar; ≥1 = nested). A
/// `signal::set` / `effect::run` / `derived::recompute` inner bar lands at
/// `depth ≥ 1` under its `frame`. This is the depth-resolved structure the
/// pixel-witness tests assert against.
#[derive(Debug, Clone)]
pub struct PaintedBar {
    /// Span/event name (`"frame"`, `"widget::paint"`, `"effect::run"`,
    /// `"signal::set"`, …).
    pub name: String,
    /// The bar's id (real `SpanId` for spans; a synthetic leaf id for a
    /// collector-minted `signal::set` event bar — see `SpanId::synthetic`).
    pub id: SpanId,
    /// Parent id, if any (the depth-walk hop).
    pub parent: Option<SpanId>,
    /// Ancestry depth (parent hops to the local-root within the rendered
    /// set). 0 = local root (`frame`); ≥1 = nested inner bar.
    pub depth: usize,
    /// The bar's wall-clock duration in nanoseconds (the
    /// `FlameBarSnapshot::duration_ns` the horizontal layout scaled to width
    /// via the window-wide `scale_x`). A degenerate point marker
    /// (`duration_ns = 0`, e.g. a synthesized `signal::set` bar) carries `0`.
    /// For a `"[other ×N]"` aggregate-remainder bar (ruling #18) this is the
    /// TRUE SUM of the collapsed members' durations (honest, never faked).
    pub duration_ns: u64,
    /// The EXACT painted rect (logical px).
    pub rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    /// **The "`other`" aggregate remainder bar's
    /// DISCOVERABLE breakdown.** `Some(member_names)` iff this bar is the
    /// synthetic `"[other ×N]"` remainder that collapsed ≥2 sub-threshold
    /// siblings (incl. `layout::commit` when it lands sub-threshold); the
    /// bundled span NAMES are surfaced via the bar's label/inspect. `None` for
    /// an ordinary bar. The remainder bar's width is the TRUE SUM of its
    /// members' honest widths — no individual phase's width is faked.
    pub other_members: Option<Vec<String>>,
}

impl FrameFlameGraphPane {
    /// Construct a new FrameFlameGraphPane with the canonical 60-frame
    /// window + the FPS-overlay toggle disabled (BC #4 default).
    #[must_use]
    pub fn new() -> Self {
        let scroll = openapp_widgets::ScrollController::new();
        Self {
            trace_epoch: crate::inner::window::trace_epoch_publication(),
            frame_window: FRAME_WINDOW,
            geometry_bounds: Default::default(),
            current_geometry: std::rc::Rc::new(Default::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: std::rc::Rc::new(Cell::new(0)),
            // P4.4.2 — no span focused at construction (full-window view).
            focused_span: Signal::new(None),
            // P4.7.14b — the default view mode is Worst (the stable `#[default]`;
            // Recent flashes under load and is no longer a mode-bar chip), and no
            // Timeline frame is drilled into at construction.
            flame_mode: Signal::new(FlameMode::Worst),
            selected_frame: Signal::new(None),
            hovered: Signal::new(None),
            scroll,
            bar_parts: crate::inner::chrome_fallback::GraphiteBar::new(),
            painted_bars: RefCell::new(Vec::new()),
            painted_bars_detailed: RefCell::new(Vec::new()),
            // P4.7.13b — no frame painted yet, so no budget boundary.
            reference_line_x: Cell::new(None),
            epoch_gate: RingEpochGate::new(),
            flame_bars: RingDerived::new(),
        }
    }

    /// **Click-to-drill** — drill into `id`: filter the
    /// rendered set to that span's subtree on the next paint. Writes the
    /// scope-local Signal (enqueuing the canonical one-state repaint).
    pub fn drill_into(&self, id: SpanId) {
        self.focused_span.set(Some(id));
    }

    /// **Click-to-drill** — drill out: restore the full
    /// 60-frame window on the next paint. Writes the scope-local Signal
    /// (one-state repaint).
    pub fn drill_out(&self) {
        self.focused_span.set(None);
    }

    /// **Click-to-drill** — read the currently
    /// drilled-into span, or `None` for the full-window view. Peeks the
    /// Signal (does NOT register a widget-side subscription edge).
    #[must_use]
    pub fn focused_span(&self) -> Option<SpanId> {
        self.focused_span.peek()
    }

    // ─── P4.7.14b — header mode-selector state + accessors ───────────────

    /// Select a view mode. Writes the scope-local `Signal`
    /// (enqueuing the canonical one-state DevTools-window repaint, the same
    /// mechanism [`crate::overlays::set_fps_overlay_enabled`] uses), so the next paint
    /// re-highlights the active chip. Leaving Timeline clears any drilled-in
    /// Timeline frame ([`Self::selected_frame`]) so a stale frame selection
    /// does not survive a mode switch.
    pub fn set_flame_mode(&self, mode: FlameMode) {
        if mode != FlameMode::Timeline {
            self.selected_frame.set(None);
        }
        self.flame_mode.set(mode);
    }

    /// Read the current view mode. Peeks the `Signal` (does
    /// NOT register a widget-side subscription edge), mirroring
    /// [`crate::overlays::fps_overlay_enabled`] / [`Self::focused_span`].
    #[must_use]
    pub fn flame_mode(&self) -> FlameMode {
        self.flame_mode.peek()
    }

    /// Drill the Timeline view into frame `id` (14c wires the
    /// Timeline frame-click that calls this). Writes the scope-local `Signal`
    /// (one-state repaint).
    pub fn select_frame(&self, id: SpanId) {
        self.selected_frame.set(Some(id));
    }

    /// Clear the Timeline frame drill (the "← Back" from a
    /// Timeline drill). Writes the scope-local `Signal` (one-state repaint).
    pub fn clear_selected_frame(&self) {
        self.selected_frame.set(None);
    }

    /// Read the Timeline frame-drill target, or `None`. Peeks
    /// the `Signal` (no subscription edge).
    #[must_use]
    pub fn selected_frame(&self) -> Option<SpanId> {
        self.selected_frame.peek()
    }

    /// The painted `Rect` of `mode`'s header chip, against the
    /// pane's last-painted bounds. SINGLE SOURCE OF TRUTH (`compute_mode_chip_rect`)
    /// the paint pass + [`Widget::handle`] hit-test share, so a witness
    /// reads the EXACT painted chip rect to synthesize a click at it.
    #[must_use]
    pub fn mode_chip_rect(
        &self,
        mode: FlameMode,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        compute_mode_chip_rect(
            self.geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG),
            mode,
        )
    }

    /// Lift a local test hit target through this pane's actual mounted owner.
    /// Foreign/stale frames or singular mappings refuse the native crossing.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn native_point_for_test(
        &self,
        frame: &openapp_widget::Frame<'_>,
        point: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Window>> {
        self.geometry_bounds.to_window(frame, point)
    }

    /// Lift a committed diagnostic paint point through the same owning publication.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn native_committed_point_for_test(
        &self,
        frame: &openapp_widget::Frame<'_>,
        point: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Window>> {
        self.geometry_bounds.get()?;
        self.geometry_bounds
            .to_window(frame, self.geometry_bounds.to_local(point))
    }

    /// The FPS toggle geometry shared by paint and hit testing.
    #[must_use]
    pub fn fps_toggle_chip_rect(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        compute_fps_toggle_chip_rect(
            self.geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG),
        )
    }

    /// Snapshot of the `(SpanId, Rect)` bars painted in the
    /// most-recent `paint`, in logical pixels — the EXACT rects the click
    /// hit-test resolves against (the single source of truth shared by paint
    /// + [`Widget::handle`]). Returns bars in paint order
    ///   (outer-to-inner within a block).
    #[must_use]
    pub fn painted_bars_snapshot(
        &self,
    ) -> Vec<(
        SpanId,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    )> {
        self.painted_bars.borrow().clone()
    }

    /// Snapshot of the name+ancestry+depth-bearing painted bars
    /// from the most-recent `paint` (the depth-resolved bar tree). Each entry
    /// carries its `name`, `id`, `parent`, computed `depth`, and `rect`.
    /// Returns bars in paint order (outer-to-inner within a block).
    #[must_use]
    pub fn painted_bars_detailed(&self) -> Vec<PaintedBar> {
        self.painted_bars_detailed.borrow().clone()
    }

    /// The logical x of the 16.6ms budget boundary for the
    /// most-recent depth-0 `frame` slot painted in the last `paint`, or
    /// `None` if no frame painted (empty window). The single source of truth
    /// for "where the line is".
    #[must_use]
    pub fn reference_line_x(&self) -> Option<f32> {
        self.reference_line_x.get()
    }

    // ─── paint-module record seam (P4.7.9a-2) ───────────────────────────
    // The paint pass lives in the sibling `flame_graph_paint` module; these
    // `pub(super)` accessors let it record the per-frame readbacks onto the
    // private struct fields. Each is a thin field write/read — the EXACT
    // operations the inline paint body did before the extraction.

    /// Record the budget-boundary x (paint-pass seam).
    pub(super) fn set_reference_line_x(&self, x: Option<f32>) {
        self.reference_line_x.set(x);
    }

    /// Mutable borrow of the `(SpanId, Rect)` hit-test rects (paint-pass
    /// seam) — cleared then pushed bar-by-bar during paint.
    pub(super) fn painted_bars_mut(
        &self,
    ) -> std::cell::RefMut<
        '_,
        Vec<(
            SpanId,
            openapp_geo::space::Rect<openapp_geo::space::Committed>,
        )>,
    > {
        self.painted_bars.borrow_mut()
    }

    /// Mutable borrow of the name/ancestry-bearing painted-bar record
    /// (paint-pass seam) — cleared then pushed bar-by-bar during paint.
    pub(super) fn painted_bars_detailed_mut(&self) -> std::cell::RefMut<'_, Vec<PaintedBar>> {
        self.painted_bars_detailed.borrow_mut()
    }

    /// Read the drill focus via `Signal::get` so the DevTools-window paint
    /// re-registers a subscription edge (paint-pass seam).
    pub(super) fn focused_span_get(&self) -> Option<SpanId> {
        self.focused_span.get()
    }

    /// Read the view mode via `Signal::get` so the
    /// DevTools-window paint re-registers a subscription edge on
    /// `flame_mode` (paint-pass seam). This is the edge that makes a later
    /// `set_flame_mode` enqueue a repaint which re-runs the paint pass (and
    /// moves the active-chip highlight).
    pub(super) fn flame_mode_get(&self) -> FlameMode {
        self.flame_mode.get()
    }

    /// Read the Timeline frame-drill target via `Signal::get`
    /// (paint-pass seam). The Timeline arm reads it to
    /// dispatch (selected → that frame's classic flame; `None` → the overview);
    /// registers the subscription edge so a `select_frame` /
    /// `clear_selected_frame` write re-renders.
    pub(super) fn selected_frame_get(&self) -> Option<SpanId> {
        self.selected_frame.get()
    }

    /// The bar under the pointer, read via `Signal::get` so a hover
    /// change repaints the pane (paint-pass seam).
    pub(super) fn hovered_span_get(&self) -> Option<SpanId> {
        self.hovered.get()
    }

    // ─── P4.7.14c — Widget::handle hit-test helpers ─────────────────

    /// Innermost-first hit-test over the recorded `painted_bars` rects (the
    /// single source of truth the paint pass records). Returns the deepest
    /// painted bar's id at `(x, y)`, or `None`. Shared by the Timeline
    /// frame-drill and the classic span-drill so both resolve against the EXACT
    /// painted rects.
    fn hit_test_current_bars(
        &self,
        point: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<SpanId> {
        let geometry = self.current_geometry.get()?;
        let bars = &geometry.layout.as_ref()?.bars;
        // The topmost ink wins: ticks paint again above full bars.
        let topmost = |tick: bool| {
            bars.iter()
                .rev()
                .find(|bar| bar.is_tick() == tick && bar.rect.contains(point))
        };
        topmost(true).or_else(|| topmost(false)).map(|bar| bar.id)
    }

    /// The span a click on the painted bar `hit` drills into: the bar's own,
    /// or for an `[other ×N]` remainder the span that holds it (see
    /// [`drill_target`]).
    fn drill_target_of(&self, hit: SpanId) -> Option<SpanId> {
        let geometry = self.current_geometry.get()?;
        let bars = &geometry.layout.as_ref()?.bars;
        drill_target(bars, hit)
    }

    /// Resolve a hit bar's depth-0 `frame` slot id by walking its
    /// `parent` chain back to the local root in the current derived bar set. Bounded by a visited-set so a
    /// malformed/cyclic ring cannot infinite-loop. If the hit bar is already a
    /// depth-0 root (the Timeline overview's `frame` bars are), it returns it
    /// unchanged; a deeper bar resolves UP to its frame slot. Falls back to the
    /// hit id itself if the chain leaves the recorded set.
    fn resolve_frame_slot(&self, hit_id: SpanId) -> SpanId {
        // id -> parent over the recorded bars.
        let Some(geometry) = self.current_geometry.get() else {
            return hit_id;
        };
        let parent_of = &geometry.parents;
        let mut cur = hit_id;
        let mut visited: Vec<SpanId> = Vec::new();
        loop {
            match parent_of.get(&cur).copied().flatten() {
                // Parent present in the recorded set — climb toward the root.
                Some(pid) if parent_of.contains_key(&pid) => {
                    if visited.contains(&cur) {
                        break;
                    }
                    visited.push(cur);
                    cur = pid;
                }
                // No parent, or parent outside the recorded set — `cur` is the
                // depth-0 frame slot.
                _ => break,
            }
        }
        cur
    }
}

impl Default for FrameFlameGraphPane {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderable for FrameFlameGraphPane {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // phase4.7c PART 1 — record the ring epoch we render at (epoch-gate).
        self.epoch_gate.mark_painted();
        // P4.7.9a-2 — the paint pass lives in `flame_graph_paint`; this is a
        // thin delegation (the same pixels, the same recorded readbacks).
        let _ = self.trace_epoch.get();
        paint_flame_graph(self, ctx, bounds);
    }
}

impl Widget for FrameFlameGraphPane {
    // U5-1 a3 — fills both axes, declared.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        super::size_door::fill()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        super::size_door::fill_both()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// "Show FPS overlay" toggle-chip click handler.
    ///
    /// Routes `MouseDown { Left, pos, .. }` events:
    ///
    /// 1. Read the current canonical owner bounds (set by `paint()` each frame). A
    ///    zero-rect (pre-first-paint) returns [`EventResult::Ignored`].
    /// 2. If `pos` falls inside the toggle chip rect, flip the FPS-overlay
    ///    state (the shared flag via
    ///    [`crate::overlays::set_fps_overlay_enabled`]) and return
    ///    [`EventResult::Handled`].
    /// 3. When a span is focused, a click on the "← Back" chip
    ///    drills out (focus → `None`) and returns [`EventResult::Handled`].
    /// 4. Otherwise the click is hit-tested against the recorded
    ///    `painted_bars` rects, scanned **innermost-first** so the deepest
    ///    bar under the pointer wins. A hit drills in (focus → that bar's
    ///    `SpanId`) and returns [`EventResult::Handled`].
    /// 5. A click hitting NEITHER chip, the back chip, NOR any bar returns
    ///    [`EventResult::Ignored`].
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let epoch = self.trace_epoch.clone();
        let mode = self.flame_mode.clone();
        let focused = self.focused_span.clone();
        let selected = self.selected_frame.clone();
        let scroll = self.scroll.offset_signal().clone();
        let window = self.frame_window;
        let flame_bars = self.flame_bars.clone();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        let derived =
            openapp_widget::GeometryMount::derived(&self.current_geometry, move |bounds| {
                openapp_signals::derived_with_eq(
                    |a: &Option<std::rc::Rc<super::flame_graph_paint::FlameGeometry>>, b| match (
                        a, b,
                    ) {
                        (None, None) => true,
                        (Some(a), Some(b)) => std::rc::Rc::ptr_eq(a, b),
                        _ => false,
                    },
                    move || {
                        let _guard = openapp_trace::DevToolsScopeGuard::new();
                        #[cfg(any(test, feature = "__test-support"))]
                        evaluations.set(evaluations.get() + 1);
                        let bounds = bounds.get()?;
                        let _ = epoch.get();
                        let focused = focused.get();
                        let bars =
                            super::flame_graph_paint::flame_bars(&flame_bars, window, focused);
                        Some(std::rc::Rc::new(
                            super::flame_graph_paint::current_flame_geometry(
                                openapp_geo::space::Rect::new(
                                    0.0,
                                    0.0,
                                    bounds.size.width,
                                    bounds.size.height,
                                ),
                                &bars,
                                mode.get(),
                                focused,
                                selected.get(),
                                scroll.get().x,
                            ),
                        ))
                    },
                )
            });
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(derived))
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        super::flame_graph_paint::declare_flame_viewport(mount, self)
    }

    fn handle(&self, _ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        // D-14 — hover: the bar under the pointer drives the readout (its name
        // and absolute duration, also for bars too narrow to label). Motion is
        // observed, never claimed.
        match event {
            UiEvent::MouseMove { pos, .. } => {
                let hit = self
                    .geometry_bounds
                    .get()
                    .and_then(|_| self.hit_test_current_bars(self.geometry_bounds.to_local(*pos)));
                self.hovered.set_if_changed(hit);
                return EventResult::Ignored;
            }
            UiEvent::MouseLeave => {
                self.hovered.set_if_changed(None);
                return EventResult::Ignored;
            }
            _ => {}
        }
        // w7-15b — the viewport keys are the declaration's `keyboard()`.
        if let UiEvent::MouseDown {
            pos,
            button: openapp_platform::MouseButton::Left,
            ..
        } = event
        {
            let local_pos = self.geometry_bounds.to_local(*pos);
            let pos = &local_pos;
            let bounds = self
                .geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
            if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
                return EventResult::Ignored;
            }
            // (0) P4.7.14b — mode-selector chips, hit-tested FIRST (the mode
            // bar is its own header row, so its chips never overlap a flame
            // bar, but ordering it first is defensive). A click inside a mode
            // chip flips `flame_mode` to that mode via the same
            // single-source-of-truth `compute_mode_chip_rect` the paint pass
            // draws — so the witness clicks the EXACT painted chip rect.
            for mode in ALL_FLAME_MODES {
                let chip = compute_mode_chip_rect(bounds, mode);
                if rect_contains(chip, pos.x, pos.y) {
                    self.set_flame_mode(mode);
                    return EventResult::Handled;
                }
            }

            // (1) FPS-overlay toggle chip — untouched P4.31 behavior.
            let chip = compute_fps_toggle_chip_rect(bounds);
            if rect_contains(chip, pos.x, pos.y) {
                let current = crate::overlays::fps_overlay_enabled();
                crate::overlays::set_fps_overlay_enabled(!current);
                return EventResult::Handled;
            }

            // (2) P4.7.14c — Timeline FRAME drill (coexists with, but is
            // SEPARATE from, the P4.4.2 span-subtree drill below). Timeline
            // drills a whole FRAME (`selected_frame`); the classic modes drill a
            // SPAN subtree (`focused_span`). When in Timeline mode this branch
            // owns the body click, so we do NOT fall through to the span-drill.
            if self.flame_mode.peek() == FlameMode::Timeline {
                if self.selected_frame.peek().is_some() {
                    // A frame is drilled in → the "← Back" chip clears it and
                    // restores the overview. Checked first (it overlaps the
                    // header strip, above any bar).
                    let back = compute_back_chip_rect(bounds);
                    if rect_contains(back, pos.x, pos.y) {
                        self.clear_selected_frame();
                        return EventResult::Handled;
                    }
                } else {
                    // The overview is showing → a frame-bar click drills into
                    // THAT frame. Hit-test the recorded painted rects
                    // innermost-first, then resolve the hit bar's depth-0
                    // `frame` slot (walk its `parent` chain back to the
                    // local-root within the rendered set) and `select_frame` it.
                    if let Some(hit_id) = self.hit_test_current_bars(*pos) {
                        let frame_id = self.resolve_frame_slot(hit_id);
                        self.select_frame(frame_id);
                        return EventResult::Handled;
                    }
                }
                // A Timeline-mode body click that hit nothing falls through to
                // Ignored (it never drills a SPAN — that is the classic modes'
                // affordance).
                return EventResult::Ignored;
            }

            // (3) P4.4.2 — "← Back" drill-out chip, only present when a span
            // is focused. Checked before the bar hit-test so the chip wins
            // over any bar that might underlap the header strip.
            if self.focused_span.peek().is_some() {
                let back = compute_back_chip_rect(bounds);
                if rect_contains(back, pos.x, pos.y) {
                    self.drill_out();
                    return EventResult::Handled;
                }
            }

            // (4) P4.4.2 — flame-bar drill-in (the SPAN-subtree drill, classic
            // modes only — Timeline returned above). Hit-test the recorded
            // painted rects innermost-first (the list is in paint order,
            // outer-to-inner within a block, so a reverse scan finds the
            // deepest bar at the click point first). On a hit, drill into that
            // bar's span.
            if let Some(target) = self
                .hit_test_current_bars(*pos)
                .and_then(|hit_id| self.drill_target_of(hit_id))
            {
                self.drill_into(target);
                return EventResult::Handled;
            }
        }
        EventResult::Ignored
    }

    /// phase4.7c PART 1 — EPOCH-GATED repaint (retires the `-> true` storm):
    /// repaint only when the trace ring grew since last paint, so an idle
    /// DevTools window idle-skips (ZERO frames). Single-sourced via
    /// `RingEpochGate`.
    fn wants_continuous_repaint(&self) -> bool {
        self.epoch_gate.wants_repaint()
    }

    fn type_name(&self) -> &'static str {
        "FrameFlameGraphPane"
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

impl FrameFlameGraphPane {
    pub(super) fn current_geometry(
        &self,
    ) -> Option<std::rc::Rc<super::flame_graph_paint::FlameGeometry>> {
        self.current_geometry.get()
    }
    pub(super) fn committed_rect(
        &self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        self.geometry_bounds
            .to_committed_rect_with_offset(rect, 0.0, 0.0)
    }
    pub(super) fn committed_point(
        &self,
        point: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
        self.geometry_bounds.to_committed(point)
    }
    /// Test-only: current local hit bands from the real trace derivation, before paint.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn current_bars_for_test(
        &self,
    ) -> Vec<(SpanId, openapp_geo::space::Rect<openapp_geo::space::Local>)> {
        self.current_geometry.get().map_or_else(Vec::new, |g| {
            g.layout.as_ref().map_or_else(Vec::new, |l| {
                l.bars.iter().map(|b| (b.id, b.rect)).collect()
            })
        })
    }
    /// Test-only: actual evaluations of the bound current trace derivation.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }
}

impl FrameFlameGraphPane {
    /// Test-only: controller state must remain unchanged by pure geometry reads.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn scroll_state_for_test(
        &self,
    ) -> (
        openapp_geo::space::Point<openapp_geo::space::Content>,
        openapp_geo::Size,
    ) {
        (
            self.scroll.offset_signal().peek(),
            self.scroll.content_size_signal().peek(),
        )
    }
}
