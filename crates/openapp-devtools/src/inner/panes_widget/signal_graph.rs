//! [`SignalGraphPaneWidget`] — the Cmd+8 Signal Graph DevTools pane:
//! a real signal **dependency-graph** render.
//!
//! # Render shape — dependency-graph render (nodes + edges)
//!
//! The pane paints a real signal dependency GRAPH over
//! [`crate::panes::SignalGraph`]'s node/edge model (NOT the former flat
//! table):
//!   - **Nodes = actual readers and their transitive inputs**, admitted by
//!     the inspected window before the node cap. Each label names its actual
//!     owning widget type, arena id and declared name; shared readers retain
//!     separate lines. Recorded writes supply the value/count; an unwritten
//!     live input has an honest zero count.
//!   - **Edges = actual subscription dependencies.** Both endpoints must be
//!     admitted. The generic trace model retains its historical same-span
//!     causal API, but same-event writes do not invent mounted dependencies.
//!
//! Layout is a deterministic layered placement (columns by dependency
//! depth, area-filling; see [`super::signal_graph_layout`]) so the golden
//! is stable; bounded for a 10k ring.
//!
//! # Painted-geometry readback (recorded, never re-derived)
//!
//! During each `paint` the pane records the EXACT painted geometry — the
//! node Rects ([`PaintedSignalNode`]) + the edge connector endpoints
//! ([`PaintedSignalEdge`]) — into per-paint RefCells, exposed clone-on-read
//! via [`SignalGraphPaneWidget::painted_nodes`] /
//! [`SignalGraphPaneWidget::painted_edges`], exactly mirroring
//! [`crate::panes_widget::flame_graph::FrameFlameGraphPane`]'s
//! `painted_bars_detailed`. This recorded geometry is the band-aid-immune
//! witness observable AND the single source of truth a future click
//! hit-test resolves against — what the pane DREW, never a
//! re-derived geometry that could drift under rounding.
//!
//! # most_recent_value / `—`
//!
//! A node's value label reuses the `prev`/`new` Debug payload
//! plumbing. `—` is shown ONLY when the value is genuinely absent — a
//! non-`Debug` `.set()` (the `SignalSetFallback` path) or an `update()`
//! write, both of which emit only the `signal` key and no value payload.
//! For those writes `—` is correct, not a defect.
//!
//! # Composition
//!
//! Leaf widget that custom-paints the graph (node Rects via `fill_rrect`,
//! labels via `draw_paragraph`, edge connectors via a thin `fill_path` quad
//! laid along the start→end axis, so the connector covers only the line,
//! never the area between the nodes).
//!
//! # Theme witness
//!
//! Node fill / label color / edge stroke read `ctx.theme` per paint (the
//! `resolve_chrome_paint(&ctx.theme)` pattern). Pane background reads the
//! theme background. PNG goldens pin light/dark variants per pseudo-state.
//!
//! # No-feedback-loop rule
//!
//! Reads copied owner metadata and the trace ring. It never retains an
//! inspected signal or widget; active-group demand enables publication.

use std::cell::RefCell;

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Size;
use openapp_paint::{Paint, PathBuilder};
use openapp_text::LaidOutParagraph;
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Widget};

use super::signal_graph_layout::{layout_graph_with_heights, MIN_NODE_H};
use super::text_elide::elide_to_chars;
use crate::inner::devtools_palette as dp;
use crate::inner::panes::{SignalGraph, SignalGraphEdge, SignalGraphNode};
use crate::inner::subscriber::{RingDerived, RingEpochGate};

/// Node label / hint font size (logical px).
const FONT_SIZE: f32 = 12.0;

/// The label's left inset inside its node chip.
const LABEL_LEFT_PAD: f32 = 4.0;
/// The label's right pad inside its node chip.
const LABEL_RIGHT_PAD: f32 = 12.0;

/// The narrowest chip that holds a label: the left inset, the ellipsis and the
/// right pad. A narrower chip shows NO label — its elided label would still be
/// the ellipsis and paint past the pad.
pub(crate) fn label_box_min_width() -> f32 {
    LABEL_LEFT_PAD + crate::inner::pane_kit::measured_width("…", FONT_SIZE, None) + LABEL_RIGHT_PAD
}

/// The narrowest node chip that holds a label (`label_box_min_width`) — the
/// floor of the witnesses that read chip labels back (test builds only).
#[cfg(any(test, feature = "__test-support"))]
#[must_use]
pub fn signal_graph_label_box_min_width_for_test() -> f32 {
    label_box_min_width()
}

/// Per-VALUE char budget for the `was`/`now` substrings of a node label.
///
/// A `Signal<T: Debug>`'s value is arbitrarily long; the node rect is clamped to
/// [`super::signal_graph_layout::MAX_NODE_W`] = 220px, so an un-elided long value
/// overflows the chip and runs off the pane (the BUG #3 overflow). Each value is
/// elided to this many chars (incl. the ellipsis) via
/// [`super::text_elide::elide_to_chars`] — a CHAR budget (NOT a px budget) so the
/// PNG golden is font-version stable. 40 comfortably fits a normal Debug value
/// (a small int, the viewport `Size { width: 800.0, height: 600.0 }` ≈ 33 chars)
/// UNCHANGED, eliding only a genuinely-pathological payload; the chip
/// `clip_rrect` is the belt-and-suspenders pixel guarantee on top.
const VALUE_CHAR_BUDGET: usize = 40;

/// Header strip height (pane label), reserved at the top of the pane.
const HEADER_HEIGHT: f32 = 22.0;

/// Inset of the `pane_kit::header` band from `bounds` (pane margin 4 +
/// rounded-corner clearance 4) so the square band sits cleanly inside the pane.
const HEADER_BAND_INSET: f32 = 8.0;

/// Inner padding.
const PADDING: f32 = 8.0;

/// Node-rect corner radius (logical px).
const NODE_RADIUS: f32 = 4.0;

/// Edge-connector thickness (logical px). The connector is a thin
/// `fill_path` quad `EDGE_THICKNESS` px wide, laid ALONG the start→end axis
/// (see the module rustdoc, "Composition"), so it never washes over the labels
/// between the two nodes.
const EDGE_THICKNESS: f32 = 2.0;

/// One painted graph node: the EXACT laid-out rect + label,
/// recorded during paint (what the pane drew, never re-derived; the
/// single source of truth a future click hit-test resolves against).
#[derive(Debug, Clone)]
pub struct PaintedSignalNode {
    /// The signal id this node represents.
    pub signal_id: u64,
    /// The EXACT painted rect (logical px), inside the pane bounds,
    /// non-degenerate.
    pub rect: Rect<Committed>,
    /// The full owning-widget identity lines and secondary value/count line.
    pub label: String,
}

/// One painted directed edge connector `from → to`.
#[derive(Debug, Clone)]
pub struct PaintedSignalEdge {
    /// The CAUSE signal id (the connector's `start` anchor node).
    pub from_signal_id: u64,
    /// The EFFECT signal id (the connector's `end` anchor node).
    pub to_signal_id: u64,
    /// Connector start endpoint (logical px) — lands inside the `from` node
    /// rect (the from-node rect center).
    pub start: Point<Committed>,
    /// Connector end endpoint (logical px) — lands inside the `to` node rect
    /// (the to-node rect center).
    pub end: Point<Committed>,
}

/// SignalGraph Widget pane — renders all signal writes in the ring as
/// a tabular `time | signal_id | parent_span | value_before |
/// value_after` view.
///
/// # Construction
///
/// Instantiate with [`Self::new`] and insert into the Tabs shell.
///
/// # Recorded graph model
///
/// The pane records the [`SignalGraph`] dependency-graph MODEL — its
/// node set + derived directed edge set — during each `paint`, then
/// exposes it through [`Self::nodes`] / [`Self::edges`] (recorded,
/// not re-derived; mirrors
/// [`crate::panes_widget::flame_graph::FrameFlameGraphPane`](crate::FrameFlameGraphPane)'s
/// `painted_bars_detailed` RefCell readback); the graph paint consumes these
/// accessors.
#[must_use = "retain this pane; dropping it releases inspected-signal subscriptions"]
pub struct SignalGraphPaneWidget {
    inspected: openapp_platform::WindowId,
    _owner_demand: openapp_signals::EffectHandle,
    /// The node set the pane built this paint, in render
    /// (first-appearance) order. Cleared + repopulated each `paint`.
    nodes: RefCell<Vec<SignalGraphNode>>,
    /// The directed edge set the pane derived this paint.
    /// Cleared + repopulated each `paint`.
    edges: RefCell<Vec<SignalGraphEdge>>,
    /// Node rectangles recorded during paint, including offscreen content.
    painted_nodes: RefCell<Vec<PaintedSignalNode>>,
    painted_viewport: std::cell::Cell<Rect<Committed>>,
    /// The edge connectors the pane PAINTED this frame.
    /// Cleared + repopulated each `paint`.
    painted_edges: RefCell<Vec<PaintedSignalEdge>>,
    /// phase4.7c PART 1 — single-sourced ring-epoch repaint gate (repaint only
    /// when the ring grew; idle ⇒ idle-skip). See [`RingEpochGate`].
    epoch_gate: RingEpochGate,
    /// The graph model the extent sizes from, held per ring revision
    /// and inspected-window signal owners (a resize re-lays the graph without
    /// re-querying the ring).
    content_model: RingDerived<(
        Vec<openapp_widget::devtools_bridge::WidgetSignalOwner>,
        SubjectModel,
    )>,
    scroll: openapp_widgets::ScrollController,
    bar_parts: crate::inner::chrome_fallback::GraphiteBar,
}

impl SignalGraphPaneWidget {
    /// Construct a new SignalGraphPaneWidget.
    pub fn new(
        inspected: openapp_platform::WindowId,
        enabled: impl Into<openapp_signals::MaybeSignal<bool>>,
    ) -> Self {
        let enabled = enabled.into();
        let owner_demand = openapp_signals::guarded_root_effect(move || {
            openapp_widget::devtools_bridge::request(
                openapp_widget::devtools_bridge::InspectRequest::SignalOwners {
                    window: inspected,
                    enabled: enabled.get(),
                },
            );
        });
        let scroll = openapp_widgets::ScrollController::new();
        Self {
            inspected,
            _owner_demand: owner_demand,
            nodes: RefCell::new(Vec::new()),
            edges: RefCell::new(Vec::new()),
            painted_nodes: RefCell::new(Vec::new()),
            painted_viewport: std::cell::Cell::new(Rect::default()),
            painted_edges: RefCell::new(Vec::new()),
            epoch_gate: RingEpochGate::new(),
            content_model: RingDerived::new(),
            scroll,
            bar_parts: crate::inner::chrome_fallback::GraphiteBar::new(),
        }
    }

    /// The node set the pane BUILT in the most-recent paint
    /// (recorded, not re-derived). One [`SignalGraphNode`] per distinct
    /// signal write in the ring window, in first-appearance order.
    #[must_use]
    pub fn nodes(&self) -> Vec<SignalGraphNode> {
        self.nodes.borrow().clone()
    }

    /// The directed edges the pane DERIVED in the most-recent
    /// paint. One [`SignalGraphEdge`] per directed `(from, to)` write-caused-by
    /// -write pair (see [`SignalGraph::edges`]).
    #[must_use]
    pub fn edges(&self) -> Vec<SignalGraphEdge> {
        self.edges.borrow().clone()
    }

    /// The clipping viewport recorded during the latest paint.
    #[must_use]
    pub fn painted_viewport(&self) -> Rect<Committed> {
        self.painted_viewport.get()
    }

    /// Recorded nodes include offscreen rows; pixels are clipped to `painted_viewport`.
    #[must_use]
    pub fn painted_nodes(&self) -> Vec<PaintedSignalNode> {
        self.painted_nodes.borrow().clone()
    }

    /// The edge connectors the pane PAINTED in the most-recent
    /// paint. One [`PaintedSignalEdge`] per painted `from → to` connector whose
    /// `start`/`end` land inside the two node rects.
    #[must_use]
    pub fn painted_edges(&self) -> Vec<PaintedSignalEdge> {
        self.painted_edges.borrow().clone()
    }
}

impl Drop for SignalGraphPaneWidget {
    fn drop(&mut self) {
        openapp_widget::devtools_bridge::request(
            openapp_widget::devtools_bridge::InspectRequest::SignalOwners {
                window: self.inspected,
                enabled: false,
            },
        );
    }
}

/// The label rendered inside a node rect —
/// `"<file:line>  <was> → <now>  (×<n>)"`.
///
/// # Lead with the signal SOURCE LOCATION, not a raw id
///
/// A node now leads with the signal's `#[track_caller]` source `file:line`
/// (e.g. `scroll.rs:1027`) — the SAME human-meaningful attribution the sibling
/// Signal Backtrace pane shows — instead of the former raw `sig#<id>` (which for
/// e.g. the scrollbar autohide timer read `sig#4294967354 — → Some(Instant{…})`,
/// a raw numeric id + raw `Instant` Debug that "looks like code", not a graph
/// label). The value (`was → now`) is now SECONDARY (after the source) and the
/// write count `(×n)` stays a small trailing annotation.
///
/// The source is threaded from the `signal::set` trace records' caller fields
/// (see [`crate::inner::panes::SignalGraphNode::source_file`] /
/// `source_line`, populated from the most-recent write in
/// [`crate::inner::panes::SignalGraph::nodes`]). When NO source was captured
/// for the node's writes (a non-`#[track_caller]` emit), the label falls back to
/// the cleanest available identity — `sig#<id>` — so the node still renders.
///
/// The `file` is shown by its **basename** (the final path component, e.g.
/// `scroll.rs` from `crates/openapp-widgets/src/scroll.rs`) so the leading
/// identity is compact + readable and the golden is path-prefix stable.
///
/// Reuses the `prev`/`new` Debug payload (the SAME `was → now` shape
/// the sibling Signal Backtrace pane renders) for the node's most-recent write
/// + the write count. `was`/`now` fall back to `—` ONLY when genuinely
/// value-less (non-`Debug` / `update()` writes emit no value). `was_now` is the
/// `(prev, new)` of the node's most-recent write (highest `wall_time_ns`), read
/// from [`SignalGraph::writes`] during paint; `None` if no value-bearing write
/// was captured for this node.
///
/// BUG #3 — each VALUE substring (`was`/`now`) is elided to [`VALUE_CHAR_BUDGET`]
/// chars via [`elide_to_chars`] so an arbitrarily-long `Signal<T: Debug>` value
/// can NOT overflow the node chip and run off the pane. The function stays PURE
/// (returns the elided string) so the layout/golden derived from it is stable;
/// the elide is a CHAR budget (font-version-stable golden) and the chip
/// `clip_rrect` is the belt-and-suspenders pixel bound on top.
fn node_label(
    node: &SignalGraphNode,
    was_now: Option<&(Option<String>, Option<String>)>,
    owners: &[openapp_widget::devtools_bridge::WidgetSignalOwner],
) -> String {
    let (was, now) = match was_now {
        Some((p, n)) => (
            p.as_deref().unwrap_or("—"),
            n.as_deref()
                .or(node.most_recent_value.as_deref())
                .unwrap_or("—"),
        ),
        None => ("—", node.most_recent_value.as_deref().unwrap_or("—")),
    };
    // Card B — lead with the source identity (file:line), value secondary.
    let identity = owner_label(node.signal_id, owners);
    format!(
        "{}\n{} → {}  (×{})",
        identity,
        elide_to_chars(was, VALUE_CHAR_BUDGET),
        elide_to_chars(now, VALUE_CHAR_BUDGET),
        node.write_count
    )
}

// Reader metadata is authoritative for the mounted model and its labels.
/// The graph model one ring revision yields for a set of signal owners.
type SubjectModel = std::rc::Rc<(Vec<SignalGraphNode>, Vec<SignalGraphEdge>)>;

fn subject_model(
    sub: &crate::DevToolsSubscriber,
    owners: &[openapp_widget::devtools_bridge::WidgetSignalOwner],
) -> (Vec<SignalGraphNode>, Vec<SignalGraphEdge>) {
    let admitted: std::collections::HashSet<u64> = owners
        .iter()
        .flat_map(|owner| {
            owner.signals.iter().map(|id| id.as_u64()).chain(
                owner
                    .dependencies
                    .iter()
                    .flat_map(|(input, output)| [input.as_u64(), output.as_u64()]),
            )
        })
        .collect();
    let mut nodes = SignalGraph.nodes_matching(sub, |id| admitted.contains(&id));
    let mut missing: Vec<_> = admitted
        .iter()
        .copied()
        .filter(|id| !nodes.iter().any(|node| node.signal_id == *id))
        .collect();
    missing.sort_unstable();
    for id in missing {
        if nodes.len() >= crate::inner::panes::MAX_NODES {
            break;
        }
        nodes.push(SignalGraphNode {
            signal_id: id,
            write_count: 0,
            most_recent_value: None,
            source_file: None,
            source_line: None,
        });
    }
    let visible: std::collections::HashSet<_> = nodes.iter().map(|node| node.signal_id).collect();
    let mut edges: Vec<_> = owners
        .iter()
        .flat_map(|owner| owner.dependencies.iter())
        .map(|(input, output)| SignalGraphEdge {
            from_signal_id: input.as_u64(),
            to_signal_id: output.as_u64(),
        })
        .filter(|edge| {
            visible.contains(&edge.from_signal_id) && visible.contains(&edge.to_signal_id)
        })
        .collect();
    edges.sort_by_key(|edge| (edge.from_signal_id, edge.to_signal_id));
    edges.dedup();
    edges.truncate(crate::inner::panes::MAX_EDGES);
    (nodes, edges)
}
const LABEL_LINE_HEIGHT: f32 = 16.0;
fn label_heights(
    nodes: &[SignalGraphNode],
    owners: &[openapp_widget::devtools_bridge::WidgetSignalOwner],
) -> std::collections::HashMap<u64, f32> {
    nodes
        .iter()
        .map(|node| {
            let rows = owner_label(node.signal_id, owners).lines().count() + 1;
            (node.signal_id, LABEL_LINE_HEIGHT * rows as f32 + 4.0)
        })
        .collect()
}
fn owner_label(
    signal: u64,
    owners: &[openapp_widget::devtools_bridge::WidgetSignalOwner],
) -> String {
    let rows: Vec<_> = owners
        .iter()
        .filter(|owner| {
            owner.signals.iter().any(|id| id.as_u64() == signal)
                || owner
                    .dependencies
                    .iter()
                    .any(|(input, output)| input.as_u64() == signal || output.as_u64() == signal)
        })
        .map(|owner| {
            format!(
                "{}#{}{}",
                owner.widget_type,
                owner.widget.raw(),
                owner
                    .name
                    .as_ref()
                    .map_or_else(String::new, |name| format!(" ‘{name}’"))
            )
        })
        .collect();
    assert!(
        !rows.is_empty(),
        "displayed signal {signal} has no published owner"
    );
    rows.join("\n")
}

impl Renderable for SignalGraphPaneWidget {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        // phase4.7c PART 1 — record the ring epoch we render at (epoch-gate).
        self.epoch_gate.mark_painted();
        // D9 BINDING — theme-driven background + text colors. AP#15
        // Part B: coherent fallback — transparent `root_default` bg pairs
        // the dark-grey fallback with LIGHT text (not the pre-fix BLACK
        // `ctx.theme.color`) so the degraded path clears WCAG AA. See
        // `crate::inner::chrome_fallback::resolve_chrome_paint`.
        let (bg, text_color) = crate::inner::chrome_fallback::resolve_chrome_paint(&ctx.theme);
        let _ = &bg;
        crate::inner::chrome_fallback::paint_pane_surface(ctx, bounds);

        // du-02 — the pane label now draws through the shared
        // `pane_kit::header` band (header only; the force-directed graph body
        // below is untouched). Behaviour-preserving: the band occupies the same
        // reserved header strip (its bottom rule lands at the graph body top,
        // `PADDING + HEADER_HEIGHT`), so the graph region is UNCHANGED.
        let header_rect = Rect {
            origin: Point::new(
                bounds.origin.x + HEADER_BAND_INSET,
                bounds.origin.y + HEADER_BAND_INSET,
            ),
            size: Size {
                width: (bounds.size.width - 2.0 * HEADER_BAND_INSET).max(0.0),
                height: HEADER_HEIGHT,
            },
        };
        crate::inner::pane_kit::header(
            ctx,
            header_rect,
            &format!("Signal Graph · window {}", self.inspected.raw()),
            None,
        );

        // P4.7.SG-2b — clear the painted-geometry records at the TOP of paint
        // (mirror the flame's per-paint `painted_bars_detailed_mut().clear()`),
        // so the accessors return ONLY what THIS paint drew.
        self.painted_nodes.borrow_mut().clear();
        self.painted_edges.borrow_mut().clear();

        // P4.7.SG-2a — record the dependency-graph MODEL this paint so the
        // nodes()/edges() accessors return what paint actually built (AP#15 —
        // recorded, not re-derived). Cleared + repopulated each paint. SG-2b
        // CONSUMES this same model to lay out + paint the graph below.
        self.nodes.borrow_mut().clear();
        self.edges.borrow_mut().clear();
        // The per-node most-recent-write `(prev, new)` pair for the node label's
        // `was → now` display (P4.7.SG-1 plumbing reused — see `node_label`).
        // Keyed by signal id; the highest-`wall_time_ns` write wins.
        let mut was_now: std::collections::HashMap<u64, (Option<String>, Option<String>)> =
            std::collections::HashMap::new();
        let owners = openapp_widget::devtools_bridge::window_signal_owners(self.inspected);
        crate::with_current_subscriber(|sub| {
            let (nodes, edges) = subject_model(sub, &owners);
            *self.nodes.borrow_mut() = nodes;
            *self.edges.borrow_mut() = edges;
            // Most-recent value-bearing write per signal (matches
            // `SignalGraph::nodes`' `most_recent_value` = highest-wall_time
            // `new`; here we also carry that same write's `prev` for `was`).
            let mut best_time: std::collections::HashMap<u64, u64> =
                std::collections::HashMap::new();
            for w in SignalGraph.writes(sub) {
                let keep = best_time
                    .get(&w.signal_id)
                    .is_none_or(|&t| w.wall_time_ns >= t);
                if keep {
                    best_time.insert(w.signal_id, w.wall_time_ns);
                    was_now.insert(w.signal_id, (w.prev, w.new));
                }
            }
        });
        let nodes = self.nodes.borrow().clone();
        let edges = self.edges.borrow().clone();

        // The graph viz box sits below the pane-label header.
        let viz = graph_viz(bounds);

        if nodes.is_empty() {
            // Empty-state hint (the zero-writes case): no nodes → no rects; the
            // hint paragraph still draws.
            let hint = LaidOutParagraph::from_simple_string(
                "(no signals are available for this window)",
                FONT_SIZE,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter
                .draw_paragraph(&hint, Point::new(viz.origin.x + PADDING, viz.origin.y));
            return;
        }

        // ── Deterministic layered layout over the SG-2a model ──────────────
        let node_ids: Vec<u64> = nodes.iter().map(|n| n.signal_id).collect();
        let edge_pairs: Vec<(u64, u64)> = edges
            .iter()
            .map(|e| (e.from_signal_id, e.to_signal_id))
            .collect();
        self.painted_viewport.set(viz);
        let mut layout =
            layout_graph_with_heights(&node_ids, &edge_pairs, viz, &label_heights(&nodes, &owners));
        // w5-14b — the extents are the declaration's (`graph_content`,
        // committed before this paint from the same graph); the ink reads the
        // clamped offset.
        let offset = super::environment::pane_offset(&self.scroll);
        for node in &mut layout.nodes {
            node.rect.origin.y -= offset.y;
        }
        // w5-104 — the scrolled content paints cut to the declared body through
        // the one door.
        ctx.scrolled(&self.scroll, bounds, |ctx| {
            // ── Paint EDGE connectors FIRST (behind the nodes) ─────────────────
            //
            // The direction is SG-2a's contract (consumed VERBATIM). `start` is the
            // FROM node rect center, `end` the TO node rect center — both centers
            // lie strictly inside their non-degenerate rects (so the connector
            // endpoints anchor in the two node rects). Each connector is a narrow
            // filled quad along the start→end axis, followed by an arrowhead nub
            // at the end; the surrounding bounding-box area stays unpainted.
            // du-10 (V5) — edges read the Graphite HAIRLINE_STRONG token.
            let edge_paint = Paint::Solid(dp::HAIRLINE_STRONG);
            for e in &edges {
                let (Some(start), Some(end)) = (
                    layout.center_of(e.from_signal_id),
                    layout.center_of(e.to_signal_id),
                ) else {
                    continue; // an endpoint outside the laid-out (bounded) node set
                };
                // A THIN line along the start→end axis, NOT a filled
                // bounding-box rect (a bounding box would wash a large pale
                // rectangle over every label between the two nodes). We build an
                // `EDGE_THICKNESS`-wide quad along the axis — its footprint is
                // only the line, never the area between the nodes.
                let dx = end.x - start.x;
                let dy = end.y - start.y;
                let len = (dx * dx + dy * dy).sqrt();
                if len > f32::EPSILON {
                    // Unit perpendicular to the axis, scaled to half the thickness.
                    let (px, py) = (
                        -dy / len * EDGE_THICKNESS * 0.5,
                        dx / len * EDGE_THICKNESS * 0.5,
                    );
                    let quad = PathBuilder::new()
                        .move_to(Point::new(start.x + px, start.y + py))
                        .line_to(Point::new(end.x + px, end.y + py))
                        .line_to(Point::new(end.x - px, end.y - py))
                        .line_to(Point::new(start.x - px, start.y - py))
                        .close()
                        .build();
                    ctx.painter.fill_path(&quad, &edge_paint);
                }
                // Directional arrowhead nub at the effect (`end`) anchor.
                ctx.painter
                    .fill_circle(end, EDGE_THICKNESS * 1.5, &edge_paint);

                self.painted_edges.borrow_mut().push(PaintedSignalEdge {
                    from_signal_id: e.from_signal_id,
                    to_signal_id: e.to_signal_id,
                    start,
                    end,
                });
            }

            // ── Paint each NODE: rounded rect + readable label ─────────────────
            // du-10 (V5) — the node chip reads the opaque SURFACE_ELEVATED token and
            // the label the TEXT_PRIMARY token (the pre-du-10 fill was a pale
            // low-alpha wash of the near-white text colour, so a near-white label
            // sat on a light-grey chip and failed WCAG contrast outright).
            let node_fill = Paint::Solid(dp::SURFACE_ELEVATED);
            let label_box_min = label_box_min_width();
            for laid in &layout.nodes {
                let rect = laid.rect;
                ctx.painter.fill_rrect(rect, NODE_RADIUS, &node_fill);

                let label = nodes
                    .iter()
                    .find(|n| n.signal_id == laid.signal_id)
                    .map(|n| node_label(n, was_now.get(&laid.signal_id), &owners))
                    .unwrap_or_else(|| format!("sig#{}", laid.signal_id));
                // du-10 (V5) — the label draws in the TEXT_PRIMARY token on the opaque
                // SURFACE_ELEVATED chip. The char-budget `node_label` bounds the
                // was→now value (the golden-stable, `→`-preserving elide the
                // `signal_graph_label_elide` / `was_now` witnesses pin); the
                // `clip_rrect` below is the pixel-exact bound so a label that fills
                // the chip is trimmed at the rounded edge (NOT a width ellipsis,
                // which would drop the trailing `→ now` the witnesses read back).
                // dr-00 (V5a) — width-elide the label to THIS chip's own width so it
                // ends in an ellipsis inside the chip, instead of being hard-clipped
                // mid-word at the chip edge (the golden showed `… Size { width: 0.0,
                // heig` cut with no ellipsis). The label draws at `rect.x + LABEL_LEFT_PAD`, so the
                // available width is the chip width less that inset and a right pad.
                // w7-06: each actual reader gets its own line. The value line
                // is separate; elision cannot discard an entire second reader.
                // `painted_nodes` still records the FULL `label` above (the
                // `signal_graph_label_elide` / `was_now` witnesses key on the
                // untruncated `→ now`); only the DRAWN glyphs elide.
                // w5-128 — a chip narrower than its label box shows no label.
                if rect.size.width >= label_box_min {
                    let label_avail = (rect.size.width - LABEL_LEFT_PAD - LABEL_RIGHT_PAD).max(0.0);
                    let label_shown = label
                        .lines()
                        .map(|line| {
                            crate::inner::pane_kit::elide_to_width(line, FONT_SIZE, label_avail)
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    let label_para = openapp_text::TextLayoutEngine::new()
                        .layout_with_paragraph_options(
                            &label_shown,
                            &openapp_text::TextStyle::plain(FONT_SIZE, dp::TEXT_PRIMARY),
                            label_avail,
                            openapp_text::ParagraphOptions::default()
                                .with_line_height(Some(LABEL_LINE_HEIGHT / FONT_SIZE)),
                            crate::inner::DEVTOOLS_TEXT_DIRECTION,
                        );
                    // BUG #3 belt-and-suspenders: clip the label draw to the node rrect so
                    // even a value the elide left at the budget edge can never paint past
                    // the chip. save/restore brackets the clip so it does not leak to
                    // sibling nodes / edges.
                    ctx.painter.save();
                    ctx.painter.clip_rrect(rect, NODE_RADIUS);
                    ctx.painter.draw_paragraph(
                        &label_para,
                        Point::new(
                            rect.origin.x + LABEL_LEFT_PAD,
                            rect.origin.y
                                + (rect.size.height
                                    - openapp_paint::Paragraph::intrinsic_size(&label_para).height)
                                    .max(0.0)
                                    / 2.0,
                        ),
                    );
                    ctx.painter.restore();
                }

                self.painted_nodes.borrow_mut().push(PaintedSignalNode {
                    signal_id: laid.signal_id,
                    rect,
                    label,
                });
            }
        });
    }
}

/// The graph viz box: the pane below its label header — the scroll viewport.
/// The graph's content extent over the viz box `viz`: the laid-out
/// nodes' bottom plus padding (at least the box), as wide as the box — the
/// same layout the paint draws, over the live ring's graph.
fn graph_content(viz: Rect<Committed>, pane: &SignalGraphPaneWidget) -> Size {
    let owners = openapp_widget::devtools_bridge::window_signal_owners(pane.inspected);
    let model = pane.content_model.get_keyed(owners.clone(), |owners| {
        std::rc::Rc::new(
            crate::with_current_subscriber(|sub| subject_model(sub, owners)).unwrap_or_default(),
        )
    });
    let (nodes, edges) = &*model;
    let node_ids: Vec<u64> = nodes.iter().map(|n| n.signal_id).collect();
    let edge_pairs: Vec<(u64, u64)> = edges
        .iter()
        .map(|e| (e.from_signal_id, e.to_signal_id))
        .collect();
    let height =
        layout_graph_with_heights(&node_ids, &edge_pairs, viz, &label_heights(nodes, &owners))
            .nodes
            .iter()
            .map(|n| n.rect.origin.y + n.rect.size.height - viz.origin.y + PADDING)
            .fold(viz.size.height, f32::max);
    Size {
        width: viz.size.width,
        height,
    }
}

fn graph_viz<S>(bounds: Rect<S>) -> Rect<S> {
    Rect {
        origin: Point::new(bounds.origin.x, bounds.origin.y + PADDING + HEADER_HEIGHT),
        size: Size {
            width: bounds.size.width,
            height: (bounds.size.height - PADDING - HEADER_HEIGHT).max(MIN_NODE_H),
        },
    }
}

impl Widget for SignalGraphPaneWidget {
    // U5-1 a3 — fills both axes, declared.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        super::size_door::fill()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        super::size_door::fill_both()
    }
    /// The graph box is a scroll viewport the runtime drives
    /// and commits; the pane paints from the live trace ring (immediate mode),
    /// so the runtime re-commits it every frame the pane asks to repaint.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.scroll_viewport(super::environment::pane_bar(
            super::environment::pane_viewport(&self.scroll, openapp_widget::ScrollAxes::Vertical)
                .viewport(|_: &Self, _ctx, bounds| graph_viz(bounds))
                .extent(|pane: &Self, _ctx, bounds| graph_content(graph_viz(bounds), pane)),
            openapp_widget::ScrollbarMode::Always,
            |pane: &Self| &pane.bar_parts,
        ));
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// phase4.7c PART 1 — EPOCH-GATED repaint (retires the `-> true` storm):
    /// repaint only when the trace ring grew since last paint, so an idle
    /// DevTools window idle-skips (ZERO frames). Single-sourced via
    /// `RingEpochGate`.
    fn wants_continuous_repaint(&self) -> bool {
        self.epoch_gate.wants_repaint()
    }

    fn type_name(&self) -> &'static str {
        "SignalGraphPaneWidget"
    }

    /// Focusable so the shell's Cmd+8 (switch to Signals + focus
    /// SignalGraph) lands keyboard focus here and it survives the tab-ring
    /// rebuild.
    fn is_focusable(&self) -> bool {
        true
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}
