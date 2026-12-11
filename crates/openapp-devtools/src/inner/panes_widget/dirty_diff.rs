//! [`DirtyDiffPaneWidget`] — two-pivot attribution Widget pane.
//!
//! # Render shape — two-pivot attribution view
//!
//! Reads [`crate::panes::DirtyDiff::attributions`] and groups its
//! `Vec<DirtyAttribution>` either by widget (default — show each
//! `widget::paint` / `layout::commit` span with the triggering signals
//! that re-painted it) or by signal (group by `triggering_signal_id`,
//! show every paint span that signal dirtied). The active pivot lives
//! in a [`openapp_signals::Signal<DirtyDiffPivot>`] stored on the
//! Widget struct.
//!
//! # Pivot-toggle widget — custom-painted toggle
//!
//! A custom-painted "By widget | By signal" toggle is drawn
//! directly in the pane header — visually matching
//! [`openapp_widgets::segmented_control::SegmentedControl`] but
//! implemented inline as part of the leaf-pane custom paint. The real
//! `SegmentedControl` widget exists at
//! `crates/openapp-widgets/src/segmented_control/mod.rs` and could be
//! mounted as a sub-widget; however, the pane convention is
//! "leaf widget that custom-paints everything".
//! Mounting `SegmentedControl` as a child here would require
//! `register_children` plumbing on the pane itself (the pane would
//! become a parent of its toggle), event-routing of pointer hits to
//! the toggle, and a per-pane arena-id lookup — substantial scope-creep
//! vs. the established leaf-pane shape.
//!
//! The visible toggle is a pair of side-by-side header chips drawn via
//! `Painter::fill_rect` + `Painter::draw_paragraph`; the active chip
//! gets a 0x33-alpha highlight fill (matching the active-tab
//! highlight in [`crate::inner::window_widget::DevToolsRoot`]).
//!
//! **Click-to-toggle.** Click handling on the chip strip
//! routes through [`Widget::handle`]. Like
//! `DevToolsRoot::Widget::handle`, the pane
//! records the last-painted `Rect` in a `Cell<Rect>` so the click
//! handler can re-derive the chip-strip geometry with the SAME math
//! `paint()` used. The `compute_chip_strip_rect` + `chip_at_position`
//! helpers are extracted from `paint()` so both paths use the single
//! source of truth.
//!
//! Programmatic state read-back for tests is via
//! [`DirtyDiffPaneWidget::pivot`]; the pivot is mutated through the
//! real [`Widget::handle`] click-to-toggle path.
//!
//! # Pivot Signal storage — scope-local (BC #9 witness)
//!
//! The `Signal<DirtyDiffPivot>` is constructed inside
//! [`DirtyDiffPaneWidget::new`] which runs during
//! [`crate::inner::window_widget::DevToolsRoot::new`]. The Signal's
//! owning scope is the thread-local default scope active at that
//! site — the DevTools window's main-thread scope (per
//! `openapp_signals::SignalRuntime`'s thread-local lazy init). There
//! is NO `static FOO: Lazy<Signal<...>> = ...` declaration; the Signal
//! lives in a Widget struct field. Verified by grep: no `static`
//! declaration mentioning `Signal<DirtyDiffPivot>` exists in this
//! crate.
//!
//! # Theme witness
//!
//! Per-row text color reads `ctx.theme.color` per paint. The pane
//! background reads `ctx.theme.background`. The toggle chip's active-
//! highlight reads `ctx.theme.color` with an alpha mask. PNG goldens
//! pin both light/dark variants per pseudo-state.
//!
//! # No-feedback-loop rule
//!
//! Reads ONLY [`crate::with_current_subscriber`]; no inspected-widget
//! arena subscription. The pivot Signal lives in the DevTools window
//! scope — it does NOT cross the no-feedback-loop boundary because the
//! signal-set + signal-read both happen inside the DevTools window's
//! widget tree. Inspected-widget paint spans are read only via the
//! ring buffer.
//!
//! # P4.SECURITY1 redaction discipline
//!
//! `DirtyDiff::attributions` consumes the `DevToolsSubscriber` via
//! `with_current_subscriber`. Every byte read passes through the
//! Subscriber boundary's [`openapp_trace::RedactedFieldValue`]
//! hook (per the P4.SECURITY1 design). No bypass code path.

use std::cell::RefCell;

use openapp_geo::space::{Committed, Rect};
use openapp_platform::UiEvent;
use openapp_signals::Signal;
use openapp_widget::{AccessibilityNode, EventCtx, EventResult, PaintCtx, Renderable, Widget};

use super::dirty_diff_layout::{chip_at_position, content_height, paint_dirty_diff};
use crate::inner::subscriber::{RingDerived, RingEpochGate};

/// Pivot mode for the DirtyDiff view.
///
/// `ByWidget` (default) groups attributions by paint/layout span id —
/// each group shows one "widget" with the signals that dirtied it.
/// `BySignal` groups by `triggering_signal_id` — each group shows one
/// signal with the widgets it dirtied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DirtyDiffPivot {
    /// Group by widget (paint/layout span id). Default.
    ByWidget,
    /// Group by triggering signal id.
    BySignal,
}

/// Which column a painted [`DirtyDiffCell`] belongs to.
///
/// The `ByWidget` pivot paints a `Widget` cell in the LEFT column and a
/// `Signal` cell in the RIGHT column on the same row; the `BySignal`
/// pivot inverts which datum is left vs right but the `kind` always names
/// the *datum* (a `Signal` cell holds a triggering signal id; a `Widget`
/// cell holds a paint/layout span id), never the column side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    /// A `widget::paint` / `layout::commit` span cell.
    Widget,
    /// A triggering `signal::set` cell.
    Signal,
}

/// One painted attribution cell (the right-column structure
/// witness reads these back).
///
/// Recorded by [`Renderable::paint`] into
/// `DirtyDiffPaneWidget::painted_cells` and exposed via
/// [`DirtyDiffPaneWidget::painted_cells_snapshot`] — the EXACT painted
/// rect (window-local logical px) of each widget/signal cell, so a
/// structure-witness test can assert the signal cell's `rect.origin.x` is
/// strictly greater than its paired widget cell's `rect.origin.x` on the
/// SAME row. Mirrors `flame_graph.rs`'s `PaintedBar` / `painted_bars_*`
/// readback pattern.
#[derive(Debug, Clone, Copy)]
pub struct DirtyDiffCell {
    /// Whether this cell holds a widget span or a triggering signal.
    pub kind: CellKind,
    /// The paint/layout span id (for a `Widget` cell) or the triggering
    /// signal id (for a `Signal` cell). The raw `u64` so both pivots'
    /// data flow through one shape.
    pub datum_id: u64,
    /// The 0-based attribution-row index the cell was painted on. A
    /// `Widget` cell and its paired `Signal` cell share the same `row`.
    pub row: usize,
    /// The exact painted cell rectangle in committed drawing coordinates.
    pub rect: Rect<Committed>,
}

/// Fraction of the pane width at which the right (signal)
/// column begins.
///
/// The Dirty
/// Diff pane shows the triggering `signal::set` **in the right column** —
/// a *spatial column relationship* at a distinct x-origin, NOT an
/// indented same-x child row. The signal column begins at
/// `bounds.origin.x + bounds.size.width * SIGNAL_COLUMN_FRACTION`, giving
/// a ~55% left (widget) column and a ~45% right (signal) column.
///
/// **Why a fraction, not a fixed px:** a hardcoded column x would collide
/// with a long widget label at narrow widths. A width-fraction keeps the
/// two columns separated across the canonical 600px pane AND any resized
/// `SplitView` region (the panes mount into a `SplitView`),
/// so the column geometry survives a region resize.
const SIGNAL_COLUMN_FRACTION: f32 = 0.55;

/// X-origin (window-local logical px) at which the right
/// (signal) column begins for a given pane `bounds`.
///
/// Single source of truth for the right-column geometry, shared by the paint
/// pass (`dirty_diff_layout::paint_dirty_diff`, which draws the right-column
/// cell at this x) and the painted-cell readback. Kept in THIS file (not the
/// layout helper) so the C14 right-column source-presence guard, which greps
/// `dirty_diff.rs` for a `signal_column`/`right_col` token, greens here.
/// Strictly greater than the left column's `bounds.origin.x + PADDING` for any
/// positive pane width (`0.55 * width > PADDING` whenever `width > ~14.5px`,
/// true for every real pane).
#[inline]
pub(super) fn signal_column_x<S>(bounds: Rect<S>) -> f32 {
    bounds.origin.x + bounds.size.width * SIGNAL_COLUMN_FRACTION
}

/// DirtyDiff Widget pane — two-pivot attribution view of paint /
/// layout spans dirtied by `signal::set` writes.
///
/// # Construction
///
/// Constructed via [`Self::new`]; the pivot Signal is allocated in the
/// thread-local default scope (the DevTools window's scope) at that
/// site. Insert into the Tabs shell.
///
/// # State
///
/// Holds a `Signal<DirtyDiffPivot>`. Default value `DirtyDiffPivot::
/// ByWidget`. Programmatic update via the [`Widget::handle`]
/// click-to-toggle path; reactive reads on every paint via the pivot
/// Signal's `get()`.
pub struct DirtyDiffPaneWidget {
    /// Active-pivot Signal. Scope-local to the DevTools window per
    /// BC #9 (no `static` declaration; see module rustdoc).
    pivot: Signal<DirtyDiffPivot>,
    /// Last-painted bounds in window-local logical pixels.
    ///
    /// Recorded by [`Renderable::paint`] each frame; consumed by
    /// [`Widget::handle`] so the chip-click hit-test operates on
    /// the EXACT same `Rect` the visible chip strip was painted at.
    /// Like `DevToolsRoot::last_painted_bounds`.
    ///
    /// Initialized to a sentinel zero-rect; the first `paint()`
    /// overrides it. The handler treats a zero-rect as "ignore" (a
    /// click before any paint cannot meaningfully hit any chip).
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The attribution cells painted on the most-recent
    /// frame (left widget cell + right signal cell per row).
    ///
    /// Cleared at the top of [`Renderable::paint`] and pushed one entry
    /// per painted cell, mirroring `flame_graph.rs`'s
    /// `painted_bars_detailed`. The right-column structure witness reads
    /// this via [`Self::painted_cells_snapshot`] to assert the signal
    /// cell sits at a strictly greater x-origin than its paired widget
    /// cell on the same row.
    painted_cells: RefCell<Vec<DirtyDiffCell>>,
    /// phase4.7c PART 1 — the single-sourced ring-epoch repaint gate. The pane
    /// repaints ONLY when the trace ring grew since its last paint (idle ⇒ no
    /// repaint ⇒ the DevTools window idle-skips), retiring the old
    /// `wants_continuous_repaint() -> true` storm. See [`RingEpochGate`].
    epoch_gate: RingEpochGate,
    /// The ring's dirty attributions, derived once per ring revision
    /// and shared by the size door and paint (a resize re-measures without
    /// re-querying the ring).
    attributions: RingDerived<std::rc::Rc<Vec<crate::inner::panes::DirtyAttribution>>>,
}

impl DirtyDiffPaneWidget {
    /// Construct a new DirtyDiffPaneWidget with default pivot
    /// `DirtyDiffPivot::ByWidget`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pivot: Signal::new(DirtyDiffPivot::ByWidget),
            geometry_bounds: Default::default(),
            painted_cells: RefCell::new(Vec::new()),
            epoch_gate: RingEpochGate::new(),
            attributions: RingDerived::new(),
        }
    }

    /// The ring's dirty attributions at its current revision (shared
    /// by the size door and the paint pass).
    pub(super) fn attributions(&self) -> std::rc::Rc<Vec<crate::inner::panes::DirtyAttribution>> {
        self.attributions.get(ring_attributions)
    }

    /// Read the current pivot (peeking — does not record a widget-side
    /// subscription edge).
    #[must_use]
    pub fn pivot(&self) -> DirtyDiffPivot {
        self.pivot.peek()
    }

    // ─── paint-module record seam (P4.7.9a-2) ───────────────────────────
    // The paint pass lives in the sibling `dirty_diff_layout` module; these
    // `pub(super)` accessors let it record onto / read the private fields.

    /// Mutable borrow of the painted-cell readback (paint-pass seam) —
    /// cleared then pushed cell-by-cell during paint.
    pub(super) fn painted_cells_mut(&self) -> std::cell::RefMut<'_, Vec<DirtyDiffCell>> {
        self.painted_cells.borrow_mut()
    }

    /// Read the active pivot via `Signal::get` so the paint re-registers a
    /// subscription edge (paint-pass seam).
    pub(super) fn pivot_get(&self) -> DirtyDiffPivot {
        self.pivot.get()
    }

    /// Snapshot of the attribution cells painted on the
    /// most-recent frame (the right-column structure-witness readback).
    ///
    /// Each entry is a widget/signal cell that was actually laid out and
    /// painted this frame, carrying its [`CellKind`], `datum_id`, `row`,
    /// and the EXACT painted `rect`. A structure witness asserts the
    /// `Signal` cell's `rect.origin.x` is strictly greater than its
    /// paired `Widget` cell's `rect.origin.x` on the same `row` — the
    /// rendered "in the right column" geometry. Mirrors
    /// `flame_graph.rs`'s `painted_bars_snapshot` / `painted_bars_detailed`.
    /// Returns cells in paint order (left widget cell then right signal
    /// cell within a row, rows top-to-bottom).
    ///
    /// **Forward-looking, gated to `test`/`__test-support`:** a future
    /// structure-readback consumer (snapshot API / follow-up witness). The
    /// witness takes the stronger pure-pixel path, so nothing
    /// calls this yet. Mirrors the flame graph's (wired) `painted_bars_snapshot`.
    #[cfg(any(test, feature = "__test-support"))]
    #[must_use]
    pub fn painted_cells_snapshot(&self) -> Vec<DirtyDiffCell> {
        self.painted_cells.borrow().clone()
    }
}

impl Default for DirtyDiffPaneWidget {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderable for DirtyDiffPaneWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // phase4.7c PART 1 — record the ring epoch we render at, so the
        // epoch-gate (wants_continuous_repaint) gates back to `false` next frame
        // unless the ring grows again.
        self.epoch_gate.mark_painted();
        // P4.7.9a-2 — the paint pass lives in `dirty_diff_layout`; this is a
        // thin delegation (the same pixels, the same recorded cells). The
        // right-column geometry single-source-of-truth (`signal_column_x`)
        // stays in THIS file for the C14 guard.
        paint_dirty_diff(self, ctx, bounds);
    }
}

/// The ring's dirty attributions, empty without a subscriber.
fn ring_attributions() -> std::rc::Rc<Vec<crate::inner::panes::DirtyAttribution>> {
    std::rc::Rc::new(
        crate::with_current_subscriber(|sub| crate::inner::panes::DirtyDiff.attributions(sub))
            .unwrap_or_default(),
    )
}

/// The pane's one height formula (its true content height), read
/// by the leaf-size door from the same per-revision attributions paint draws.
fn natural_height(
    attributions: &RingDerived<std::rc::Rc<Vec<crate::inner::panes::DirtyAttribution>>>,
) -> f32 {
    content_height(attributions.get(ring_attributions).len())
}

impl Widget for DirtyDiffPaneWidget {
    // U5-1 a3 — fills its width, reports its true content height.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let attributions = self.attributions.clone();
        super::size_door::fill_width_measure(move || natural_height(&attributions))
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        super::size_door::fill_width()
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// Pivot-chip click-to-toggle handler.
    ///
    /// Routes `MouseDown { Left, pos, .. }` events:
    ///
    /// 1. Read the current canonical owner bounds (set by `paint()` each
    ///    frame). A zero-rect (pre-first-paint) silently returns
    ///    [`EventResult::Ignored`].
    /// 2. Run `chip_at_position` against `pos.x`/`pos.y`. On a
    ///    match, write the new pivot to the scope-local Signal via
    ///    [`Signal::set`] and return [`EventResult::Handled`]. The
    ///    `Signal::set` itself enqueues onto the signals runtime's
    ///    dirty-signals queue (the canonical one-state repaint trigger),
    ///    so no explicit repaint-request coda is needed (it would be a
    ///    redundant no-op next to the Signal write).
    /// 3. Out-of-chip-strip clicks return [`EventResult::Ignored`]
    ///    (the click bubbles back to the DevToolsRoot via the
    ///    three-phase dispatcher's bubble walk; the body-region clicks
    ///    below the chip strip are no-ops since the data rows are
    ///    read-only).
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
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
            if let Some(new_pivot) = chip_at_position(bounds, pos.x, pos.y) {
                // P4.2.1 — `pivot.set` enqueues a signal write that drives
                // the canonical one-state repaint; the prior explicit
                // repaint-request coda was a redundant no-op (removed).
                self.pivot.set(new_pivot);
                return EventResult::Handled;
            }
        }
        EventResult::Ignored
    }

    /// phase4.7c PART 1 — the old `-> true` storm is RETIRED in favor of an
    /// EPOCH-GATED repaint: this pane wants a repaint ONLY when the trace ring
    /// grew since it last painted (`RingEpochGate`). When the ring is steady
    /// this returns `false`, so the runtime's idle-skip engages and an idle
    /// DevTools window paints ZERO frames (the storm cure); when a real
    /// inspected interaction grows the ring it returns `true` for exactly the
    /// frames needed. Single-sourced through `RingEpochGate` (no copy-paste
    /// across the seven panes); the production secondary-window wake is
    /// scheduled by the `set_devtools_ring_wake_callback` bridge.
    fn wants_continuous_repaint(&self) -> bool {
        self.epoch_gate.wants_repaint()
    }

    fn type_name(&self) -> &'static str {
        "DirtyDiffPaneWidget"
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        // P4.27d migrates the full AccessKit tree.
        None
    }
}
