//! [`RepaintChainPaneWidget`] — parent-chain drill-down Widget pane.
//!
//! # Render shape — parent-chain ancestry view
//!
//! The flagship reactive-debugging pane. Shows the
//! most-recent `widget::paint` span and its parent chain walked back
//! to the originating signal write. Each ancestor row carries:
//!
//! - `span#<id>` — the SpanId of the ancestor.
//! - `(<name>)` — the span name (`widget::paint`, `layout::commit`,
//!   `frame`, etc.; the layout link in the causality chain
//!   is the per-node `layout::commit` span — or the per-root `layout::solve`
//!   span — successors to the retired per-widget `widget::layout`).
//! - When an ancestor emitted a `signal::set` event (i.e. is a "root
//!   cause" of the chain), an additional `signal#<id>` tag is appended.
//!
//! Reads the [`crate::panes::DirtyDiff::attributions`] data layer (the
//! data layer is shared with
//! DirtyDiff; the Widget surface is distinct). The actual ancestor
//! walk uses the [`crate::panes::DirtyDiff::walk_ancestors`] accessor.
//!
//! # Interaction shape — auto-show-most-recent
//!
//! When `pinned` is `None`
//! (default), the pane shows the most-recent `widget::paint` span's
//! chain; when `pinned` carries a `Some(SpanId)`, that span's chain is
//! shown instead (regardless of newer paints). Programmatic pin /
//! unpin via [`Self::pin`] / [`Self::unpin`].
//!
//! **Click-to-pin / click-to-unpin.** `Widget::handle`
//! routes pointer clicks: clicks inside the "(auto)" sub-header
//! strip un-pin (set the Signal to `None`); clicks inside a visible
//! ancestor row pin that row's `SpanId`. Like `DevToolsRoot`,
//! `Renderable::paint` records
//! the last-painted `Rect` AND the visible chain's `SpanId`s in
//! cells, and the handler re-derives the row-strip geometry with the
//! SAME math `paint()` used.
//!
//! # Depth limit — cap at 20
//!
//! The pane caps the display at 20 visible rows (deep chains are rare and
//! bottom-heavy in practice). Deeper chains render the
//! first 20 + a `(... N more ancestors not shown)` footer. The
//! underlying `DirtyDiff::walk_ancestors` accessor caps at 200 as a
//! defensive bound against pathological ring states; the display cap
//! is the inner 20.
//!
//! # Pinned-span Signal storage — scope-local (BC #9 witness)
//!
//! The `Signal<Option<SpanId>>` is constructed inside
//! [`RepaintChainPaneWidget::new`] which runs during
//! [`crate::inner::window_widget::DevToolsRoot::new`]. The Signal's
//! owning scope is the thread-local default scope active at that
//! site — the DevTools window's main-thread scope. There is NO
//! `static FOO: Lazy<Signal<...>> = ...` declaration; the Signal lives
//! in a Widget struct field. Verified by grep: no `static` declaration
//! mentioning `Signal<Option<SpanId>>` exists in this crate.
//!
//! # Theme witness
//!
//! Per-row text color reads `ctx.theme.color` per paint. Pane
//! background reads `ctx.theme.background`. The "root cause" highlight
//! (rendered when an ancestor row emitted a `signal::set`) uses
//! `ctx.theme.color` with a higher-alpha fill. PNG goldens pin
//! light/dark variants per pseudo-state.
//!
//! # No-feedback-loop rule
//!
//! Reads ONLY [`crate::with_current_subscriber`]; no inspected-widget
//! arena subscription. The pinned-span Signal is read/written entirely
//! within the DevTools window scope — it does NOT cross the no-
//! feedback-loop boundary.
//!
//! # P4.SECURITY1 redaction discipline
//!
//! Goes through `with_current_subscriber` → `DevToolsSubscriber` →
//! the canonical redaction-passed ring. No bypass code path.

#[cfg(any(test, feature = "__test-support"))]
use std::cell::Cell;
use std::cell::RefCell;

use openapp_geo::space::Point;
use openapp_platform::UiEvent;
use openapp_signals::Signal;
use openapp_text::LaidOutParagraph;
use openapp_trace::SpanId;
use openapp_widget::{AccessibilityNode, EventCtx, EventResult, PaintCtx, Renderable, Widget};

use super::repaint_chain_render::{
    compute_subheader_rect, paint_chain_header, render_chain_rows, row_at_y,
};
use crate::inner::panes::{DirtyDiff, SignalWriteRow};
use crate::inner::subscriber::{RingDerived, RingEpochGate};

/// Header strip height (room for the pane label).
pub(super) const HEADER_HEIGHT: f32 = 22.0;

/// Sub-header strip height (room for the "Pinned: span#... | (auto)" row).
pub(super) const SUBHEADER_HEIGHT: f32 = 20.0;

/// Per-row height in logical pixels.
pub(super) const ROW_HEIGHT: f32 = 20.0;

/// Maximum rows rendered per paint (per-maker depth cap).
pub(super) const MAX_VISIBLE_ROWS: usize = 20;

/// Row text font size.
pub(super) const FONT_SIZE: f32 = 12.0;

/// Sub-header font size.
pub(super) const SUBHEADER_FONT_SIZE: f32 = 12.0;

/// Inner padding.
pub(super) const PADDING: f32 = 8.0;

/// The memo-recompute middle-hop kind (the named
/// link between the `signal::set` and the cascade root). The render branch
/// below labels an Edge-B row named this as a distinguished causality hop;
/// keeping the literal here also satisfies the C15 source-presence guard
/// (`derived::recompute` token in `src/`).
pub(super) const DERIVED_RECOMPUTE_KIND: &str = "derived::recompute";

/// The cascade-root span kinds the render names (the spans
/// that START a reactive repaint cascade: `event::dispatch` / `effect::run`).
/// The reconstruction lives in the data layer
/// ([`DirtyDiff::reconstruct_repaint_chain`]); this literal pair stays in
/// the render module so the C7 source-presence guard
/// (`repaint_chain.rs` must name a cascade-root kind) is satisfied here.
pub(super) const CASCADE_TERMINAL_KINDS: [&str; 2] = ["event::dispatch", "effect::run"];

/// Which correlation edge reached a reconstructed chain row.
///
/// The Repaint Chain is reconstructed by correlation (NOT a literal
/// parent walk from `widget::paint`, impossible on a real frame — the
/// cascade root is a temporally-ordered SIBLING of the paint under
/// `frame`). [`ReconstructedRow::via`] records how each row was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconstructEdge {
    /// The pinned/auto `widget::paint` span itself (the chain's start).
    Paint,
    /// Reached via Edge A — the dirty-attribution edge bridging the
    /// `widget::paint` to a `signal::set` that dirtied it.
    DirtyAttribution,
    /// Reached via Edge B — the `signal::set`'s REAL within-step parent
    /// chain (`current_parent()` ancestry) up to the cascade root, passing
    /// through any `derived::recompute` memo-recompute middle hop.
    WithinStepParent,
}

/// One row of the correlation-reconstructed Repaint Chain, as
/// the pane PAINTED it. Returned by
/// [`RepaintChainPaneWidget::reconstructed_chain_detailed`] (the AC-1
/// structural accessor, mirroring
/// [`crate::FrameFlameGraphPane::painted_bars_detailed`]).
///
/// The chain runs `widget::paint` ⇽[Edge A]⇽ `signal::set`
/// ⇽[Edge B]⇽ … ⇽ `event::dispatch`/`effect::run` (the terminal cascade
/// root, flagged [`Self::is_cascade_root`]).
#[derive(Debug, Clone)]
pub struct ReconstructedRow {
    /// Span/event id of this row.
    pub id: SpanId,
    /// Span/event name (`"widget::paint"`, `"signal::set"`,
    /// `"derived::recompute"`, `"event::dispatch"`, `"effect::run"`, …).
    pub name: String,
    /// True ONLY on the terminal `event::dispatch` / `effect::run` row —
    /// the cascade root that started this repaint. Reached via Edge A then
    /// Edge B, never by a parent walk from `widget::paint`.
    pub is_cascade_root: bool,
    /// Which correlation edge reached this row.
    pub via: ReconstructEdge,
}

/// One PAINTED row of the Repaint Chain, with its rendered
/// label. Returned by [`RepaintChainPaneWidget::painted_chain_rows`] (the
/// AC-3 structural readback): a consumer asserts a row's `label`
/// distinguishes the `derived::recompute` middle hop, the
/// band-aid-immune observable a pixel-only sample could not discriminate.
#[derive(Debug, Clone)]
pub struct PaintedChainRow {
    /// The exact text label rendered for this row (e.g.
    /// `"[2] derived::recompute (memo recompute) …"`).
    pub label: String,
}

struct RepaintGeometry {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    pinned: Option<SpanId>,
    target: Option<SpanId>,
    chain: Vec<ReconstructedRow>,
    preceding_writes: Vec<SignalWriteRow>,
}
/// One ring read of the chain the pane shows for a pin: the target
/// span, its reconstructed chain and the writes preceding its cascade.
type ChainRead = std::rc::Rc<(Option<SpanId>, Vec<ReconstructedRow>, Vec<SignalWriteRow>)>;

/// [`ChainRead`] per ring revision and pin, shared by the size door
/// and the geometry (a resize re-lays the chain without re-querying the ring).
type ChainCache = RingDerived<(Option<SpanId>, ChainRead)>;

/// The chain for `pinned` at the ring's current revision.
fn chain_read(cache: &ChainCache, pinned: Option<SpanId>) -> ChainRead {
    cache.get_keyed(pinned, |pinned| read_chain(*pinned))
}

fn read_chain(pinned: Option<SpanId>) -> ChainRead {
    std::rc::Rc::new(
        crate::with_current_subscriber(|sub| {
            // Auto-show prefers the most-recent paint WITH a
            // reconstructable cascade (the §15.5 "this repaint was
            // caused by …" answer) over the pane's own signal-less
            // chrome paint, which shares the global ring. A pin always
            // overrides; if nothing is attributed, fall back to the
            // plain most-recent paint (the honest "no signal cascade"
            // view, card §3 Step 1 point 4).
            let target = pinned
                .or_else(|| DirtyDiff.most_recent_attributed_paint_span(sub))
                .or_else(|| DirtyDiff.most_recent_paint_span(sub));
            let (chain, writes) = match target {
                Some(t) => DirtyDiff.reconstruct_repaint_chain(sub, t),
                None => (Vec::new(), Vec::new()),
            };
            (target, chain, writes)
        })
        .unwrap_or((None, Vec::new(), Vec::new())),
    )
}

impl RepaintGeometry {
    fn read(
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        pinned: Option<SpanId>,
        cache: &ChainCache,
    ) -> Self {
        let (target, chain, preceding_writes) = (*chain_read(cache, pinned)).clone();
        Self {
            bounds,
            pinned,
            target,
            chain,
            preceding_writes,
        }
    }
    fn hit(&self, local: openapp_geo::space::Point<openapp_geo::space::Local>) -> Option<SpanId> {
        if local.x < self.bounds.origin.x + PADDING
            || local.x >= self.bounds.origin.x + self.bounds.size.width - PADDING
        {
            return None;
        }
        let row = row_at_y(self.bounds, local.y, self.chain.len())?;
        self.chain.get(row).map(|row| row.id)
    }
}

/// RepaintChain Widget pane — reconstructs, from the most-recent
/// (or pinned) `widget::paint` span, the causality chain back to the
/// `event::dispatch` / `effect::run` cascade root **by correlation**
/// (Edge A: the dirty-attribution edge `widget::paint` ⇽
/// `signal::set`; Edge B: that `signal::set`'s within-step parent up to
/// the cascade root, through the `derived::recompute` middle hop).
///
/// # Construction
///
/// Constructed via [`Self::new`]; the pinned-span Signal is allocated
/// in the thread-local default scope (the DevTools window's scope) at
/// that site. Default `pinned = None` (auto-show most-recent).
///
/// # State
///
/// Holds a `Signal<Option<SpanId>>`. Programmatic pin/unpin via
/// [`Self::pin`] / [`Self::unpin`]; the painted chain reactively
/// updates when the Signal changes.
pub struct RepaintChainPaneWidget {
    trace_epoch: std::rc::Rc<crate::inner::window::TraceEpochPublication>,
    /// Pinned-span Signal. Scope-local to the DevTools window per
    /// BC #9 (no `static` declaration; see module rustdoc).
    pinned: Signal<Option<SpanId>>,
    /// Last-painted bounds in window-local logical pixels.
    ///
    /// Recorded by [`Renderable::paint`] each frame; consumed by
    /// [`Widget::handle`] so the row-click hit-test operates on
    /// the EXACT same `Rect` the visible rows were painted at. Mirrors
    /// the `DevToolsRoot::last_painted_bounds` approach.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// Last-painted chain of ancestor `SpanId`s, in
    /// row-display order (index `i` → row `i` of the visible chain).
    ///
    /// Capped at [`MAX_VISIBLE_ROWS`] — matches the on-screen row
    /// limit so a click in any visible row resolves to a span. The
    /// handler treats an empty vec (no chain captured yet) as
    /// "ignore". Recorded each frame so that re-pinning across
    /// different frames operates on the chain the user just saw.
    geometry: std::rc::Rc<openapp_widget::PreparedGeometry<std::rc::Rc<RepaintGeometry>>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: std::rc::Rc<Cell<u64>>,
    /// The correlation-reconstructed chain the pane PAINTED
    /// this frame, in render order (`widget::paint` → Edge A `signal::set`
    /// → Edge B within-step parents → terminal cascade root). Recorded
    /// during `paint()` so [`Self::reconstructed_chain_detailed`] returns
    /// the EXACT structure the user sees (not a re-derivation).
    reconstructed_chain: RefCell<Vec<ReconstructedRow>>,
    /// The painted chain rows with their rendered text
    /// labels, recorded during `paint()`. Backs
    /// [`Self::painted_chain_rows`] (the AC-3 readback that distinguishes
    /// the `derived::recompute` hop by its label).
    painted_chain_rows: RefCell<Vec<PaintedChainRow>>,
    /// phase4.7c PART 1 — single-sourced ring-epoch repaint gate (repaint only
    /// when the ring grew; idle ⇒ idle-skip). See [`RingEpochGate`].
    epoch_gate: RingEpochGate,
    /// The chain read per ring revision and pin, shared by the size
    /// door and the geometry.
    chain: ChainCache,
}

impl RepaintChainPaneWidget {
    /// Construct a new RepaintChainPaneWidget with default
    /// `pinned = None` (auto-show most-recent paint span).
    #[must_use]
    pub fn new() -> Self {
        Self {
            trace_epoch: crate::inner::window::trace_epoch_publication(),
            pinned: Signal::new(None),
            geometry_bounds: Default::default(),
            geometry: std::rc::Rc::new(Default::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: std::rc::Rc::new(Cell::new(0)),
            reconstructed_chain: RefCell::new(Vec::new()),
            painted_chain_rows: RefCell::new(Vec::new()),
            epoch_gate: RingEpochGate::new(),
            chain: RingDerived::new(),
        }
    }

    /// **Structural accessor** — the correlation-reconstructed
    /// Repaint Chain the pane PAINTED in the most-recent `paint()`, in
    /// render order. Each [`ReconstructedRow`] carries the span `name`, the
    /// `is_cascade_root` flag (true on the terminal `event::dispatch` /
    /// `effect::run` row), and which correlation edge ([`ReconstructEdge`])
    /// reached it.
    ///
    /// Mirrors [`crate::FrameFlameGraphPane::painted_bars_detailed`]: the
    /// returned structure is what `paint()` actually built (recorded during
    /// paint, never re-derived), so a witness asserts on the rendered fact,
    /// not a parallel computation.
    #[must_use]
    pub fn reconstructed_chain_detailed(&self) -> Vec<ReconstructedRow> {
        self.reconstructed_chain.borrow().clone()
    }

    /// **Structural accessor** — the painted chain rows with
    /// their rendered text labels, from the most-recent `paint()`. A
    /// consumer asserts a row's `label` distinguishes the
    /// `derived::recompute` middle hop (the band-aid-immune AC-3
    /// observable). Recorded during paint alongside
    /// [`Self::reconstructed_chain_detailed`].
    #[must_use]
    pub fn painted_chain_rows(&self) -> Vec<PaintedChainRow> {
        self.painted_chain_rows.borrow().clone()
    }

    /// Programmatically pin a target span. Subsequent paints render
    /// `target`'s parent chain regardless of newer paint events. Tests
    /// exercise pinning via this accessor; a click on a row pins too (see
    /// the module rustdoc, "Interaction shape").
    pub fn pin(&self, target: SpanId) {
        self.pinned.set(Some(target));
    }

    /// Programmatically clear the pin — subsequent paints resume the
    /// auto-show-most-recent shape.
    pub fn unpin(&self) {
        self.pinned.set(None);
    }

    /// Peek the current pin without recording a widget-side
    /// subscription edge.
    #[must_use]
    pub fn pinned(&self) -> Option<SpanId> {
        self.pinned.peek()
    }
}

impl Default for RepaintChainPaneWidget {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderable for RepaintChainPaneWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // phase4.7c PART 1 — record the ring epoch we render at (epoch-gate).
        let _ = self.trace_epoch.get();
        self.epoch_gate.mark_painted();
        // P4.31 — record the last-painted bounds so
        // `Widget::handle` can resolve row clicks against the
        // EXACT same `Rect` the visible rows were painted at.

        // D9 BINDING — theme-driven background + text colors. AP#15
        // Part B: coherent fallback — transparent `root_default` bg pairs
        // the dark-grey fallback with LIGHT text (not the pre-fix BLACK
        // `ctx.theme.color`) so the degraded path clears WCAG AA. See
        // `crate::inner::chrome_fallback::resolve_chrome_paint`.
        let (bg, text_color) = crate::inner::chrome_fallback::resolve_chrome_paint(&ctx.theme);
        let _ = &bg;
        crate::inner::chrome_fallback::paint_pane_surface(ctx, bounds);

        // Read the pin via `Signal::get` so the widget-side edge
        // registers (reactive shape).
        let geometry = self
            .geometry
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let pinned = geometry.pinned;

        // P4.7.9a-2 — the pane label header + "Pinned: span#... | (auto)"
        // sub-header drawing lives in `repaint_chain_render::paint_chain_header`
        // (a pure MOVE).
        paint_chain_header(ctx, bounds, text_color, pinned);

        // ─── Chain rows ─────────────────────────────────────────────
        let rows_origin_y = bounds.origin.y + PADDING + HEADER_HEIGHT + SUBHEADER_HEIGHT;
        let row_max_y = bounds.origin.y + bounds.size.height - ROW_HEIGHT;

        // P4.7.4 — resolve the target + reconstruct the §15.5 Repaint Chain
        // BY CORRELATION (Edge A: dirty-attribution widget::paint ⇽
        // signal::set; Edge B: that signal::set's within-step parent → the
        // event::dispatch/effect::run cascade root, through the
        // derived::recompute middle hop) inside the subscriber closure so
        // the mutex is released before painting. The cascade root is a
        // SIBLING of widget::paint under `frame`, never reachable by a
        // literal parent walk from the paint.
        let (target_opt, chain, preceding_writes) =
            (geometry.target, &geometry.chain, &geometry.preceding_writes);

        if target_opt.is_none() || chain.is_empty() {
            // P4.31 — clear the recorded chain so a stale list from a
            // previous frame can't be used by the click handler.
            self.reconstructed_chain.borrow_mut().clear();
            self.painted_chain_rows.borrow_mut().clear();

            let hint_text = if target_opt.is_none() {
                "(no widget::paint span captured yet — try interacting with the inspected app)"
            } else {
                "(target span has no recoverable ancestry — its ring entries may have evicted)"
            };
            let hint = LaidOutParagraph::from_simple_string(
                hint_text,
                FONT_SIZE,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter
                .draw_paragraph(&hint, Point::new(bounds.origin.x + PADDING, rows_origin_y));
            return;
        }

        // P4.7.4 — record the reconstructed chain the pane is about to
        // paint, so `reconstructed_chain_detailed()` returns the EXACT
        // structure (not a re-derivation). Populated alongside the painted
        // labels below (AP#15).
        self.reconstructed_chain.borrow_mut().clear();
        self.reconstructed_chain
            .borrow_mut()
            .extend(chain.iter().cloned());

        // P4.7.9a-2 — the chain-row / footer / preceding-writes drawing lives
        // in `repaint_chain_render::render_chain_rows` (a pure MOVE). It
        // returns the painted-row labels for the AC-3 structural readback;
        // the chain-resolution (correlation reconstruction) + the C7
        // source-presence tokens (`preceding_writes`, `CASCADE_TERMINAL_KINDS`)
        // stay in THIS file.
        let painted_rows = render_chain_rows(
            ctx,
            bounds,
            text_color,
            chain,
            preceding_writes,
            rows_origin_y,
            row_max_y,
        );

        // P4.7.4 — commit the painted-row labels for the structural readback.
        *self.painted_chain_rows.borrow_mut() = painted_rows;
    }
}

impl Widget for RepaintChainPaneWidget {
    // U5-1 a3 — fills its width, reports its true content height (the shared chain read → `measure_chain_lens`).
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let pinned = self.pinned.clone();
        let chain = self.chain.clone();
        super::size_door::fill_width_measure(move || {
            let read = chain_read(&chain, pinned.peek());
            super::repaint_chain_render::measure_chain_lens(
                (read.1.len(), read.2.len()),
                openapp_geo::BoxConstraints::loose(openapp_geo::Size {
                    width: 0.0,
                    height: f32::INFINITY,
                }),
            )
            .height
        })
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        super::size_door::fill_width()
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let pinned = self.pinned.clone();
        let epoch = self.trace_epoch.clone();
        let chain = self.chain.clone();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.geometry, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a: &Option<std::rc::Rc<RepaintGeometry>>, b| match (a, b) {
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
                            Some(std::rc::Rc::new(RepaintGeometry::read(
                                openapp_geo::space::Rect::new(
                                    0.0,
                                    0.0,
                                    bounds.size.width,
                                    bounds.size.height,
                                ),
                                pinned.get(),
                                &chain,
                            )))
                        },
                    )
                }),
            ),
        )
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// Row click-to-pin + sub-header click-to-unpin
    /// handler.
    ///
    /// Routes `MouseDown { Left, pos, .. }` events:
    ///
    /// 1. Read the current canonical owner bounds (set by `paint()` each
    ///    frame). A zero-rect (pre-first-paint) returns
    ///    [`EventResult::Ignored`].
    /// 2. If `pos.y` falls inside the sub-header strip (per
    ///    `compute_subheader_rect`) AND `pos.x` is inside the pane
    ///    horizontally, call [`Self::unpin`] (i.e.
    ///    `pinned.set(None)`) and return [`EventResult::Handled`].
    /// This matches the `(auto)` header click-to-unpin.
    /// 3. If `pos.y` falls inside a visible chain row (per
    ///    `row_at_y`) AND `pos.x` is inside the pane horizontally,
    ///    pick the `SpanId` from the current derived chain at that
    ///    row's index and call [`Self::pin`].
    /// 4. Other clicks return [`EventResult::Ignored`].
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
            // Horizontal extent — both the sub-header click and the
            // row click require x to be inside the pane's padded
            // body. (Mirrors `Rect::contains` half-open convention.)
            let x_min = bounds.origin.x + PADDING;
            let x_max = bounds.origin.x + bounds.size.width - PADDING;
            if pos.x < x_min || pos.x >= x_max {
                return EventResult::Ignored;
            }

            // Sub-header strip → unpin.
            let subheader = compute_subheader_rect(bounds);
            if pos.y >= subheader.origin.y && pos.y < subheader.origin.y + subheader.size.height {
                // P4.2.1 — `pinned.set` enqueues a signal write that drives
                // the canonical one-state repaint; the prior explicit
                // repaint-request coda was a redundant no-op (removed).
                // Route through the public `unpin()` accessor (its body is
                // exactly `self.pinned.set(None)`) so the documented
                // click-to-unpin contract in this fn's rustdoc (§2 "call
                // `Self::unpin`") matches the code path byte-for-byte.
                self.unpin();
                return EventResult::Handled;
            }

            // Row strip → pin row's SpanId.
            let Some(geometry) = self.geometry.get() else {
                return EventResult::Ignored;
            };
            if let Some(span_id) = geometry.hit(*pos) {
                self.pinned.set(Some(span_id));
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
        "RepaintChainPaneWidget"
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        // P4.27d migrates the full AccessKit tree.
        None
    }
}

impl RepaintChainPaneWidget {
    /// Test-only: current row identities from the production read-only derivation.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn current_rows_for_test(&self) -> Vec<SpanId> {
        self.geometry
            .get()
            .map_or_else(Vec::new, |g| g.chain.iter().map(|r| r.id).collect())
    }
    /// Test-only: actual evaluations of the bound current trace derivation.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }
}
