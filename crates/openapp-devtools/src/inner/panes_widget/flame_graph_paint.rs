//! [`FrameFlameGraphPane`](super::flame_graph::FrameFlameGraphPane) paint
//! pass — the `ctx.painter`-driving half of the flame-graph pane, extracted
//! out of `flame_graph.rs`.
//!
//! [`paint_flame_graph`] is the body of the pane's `Renderable::paint`. The
//! DEFAULT (Recent) view selects the most-recent COMPLETED `frame`
//! span's subtree (skipping the in-flight `duration_ns == 0` sliver) and lays
//! it out via [`compute_classic_flame_layout`] as a classic Brendan-Gregg
//! single-frame flame: a near-full-width root at the base, children stacked
//! ABOVE with width ∝ duration ≤ parent, area-filling the viz, with each wide
//! bar's span NAME painted inside it via `draw_paragraph`, and the 16.6ms
//! budget marker bound to the painted bar-stack extent (NOT a full-pane
//! gridline over empty space). The per-phase WCAG hue fills
//! ([`color_for_phase`]) and the drill-focus / chip behavior are preserved.
//! The Worst / Aggregate / Timeline modes dispatch through the same pass.

use std::collections::HashMap;

use openapp_geo::space::{Point, Rect};
use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_text::LaidOutParagraph;
use openapp_trace::SpanId;
use openapp_widget::PaintCtx;

use crate::inner::panes::FrameFlameGraph;
use crate::inner::panes_widget::flame_graph::{
    FlameMode, FrameFlameGraphPane, PaintedBar, ALL_FLAME_MODES,
};
use crate::inner::panes_widget::flame_graph_layout::{
    aggregate_merge, axis_ticks, color_for_phase, compute_back_chip_rect, compute_bar_layout,
    compute_classic_flame_layout, compute_fps_toggle_chip_rect, compute_mode_chip_rect,
    format_duration_ns, AveragedFrames, FlameBarSnapshot, FlameLayout, LaidOutBar, PaintLayer,
    AXIS_FONT_SIZE, AXIS_HEIGHT, AXIS_LABEL_GAP, FRAME_BUDGET_NS, HEADER_FONT_SIZE, HEADER_HEIGHT,
    MAX_DEPTH_HOPS, MODE_BAR_HEIGHT, PADDING,
};

pub(super) struct FlameGeometry {
    pub(super) viewport: openapp_geo::space::Rect<openapp_geo::space::Local>,
    pub(super) offset_x: f32,
    pub(super) no_frames: bool,
    pub(super) layout: Option<FlameLayout>,
    pub(super) parents: HashMap<SpanId, Option<SpanId>>,
    /// The `frame`s the snapshot holds (the window's, or the whole ring's
    /// while a span is drilled) — what the header counts.
    pub(super) frames: usize,
}
pub(super) fn current_flame_geometry(
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    bars: &[FlameBarSnapshot],
    mode: FlameMode,
    focused: Option<SpanId>,
    selected_frame: Option<SpanId>,
    scroll_x: f32,
) -> FlameGeometry {
    let viewport = flame_viewport(bounds);
    let roots = bars
        .iter()
        .filter(|b| b.parent.is_none() && b.name == "frame")
        .count();
    let mut width = viewport.size.width;
    if mode == FlameMode::Timeline && selected_frame.is_none() {
        width = width.max(roots as f32 * 48.0);
    }
    let content = Size {
        width,
        height: viewport.size.height,
    };
    let offset_x = scroll_x.min((content.width - viewport.size.width).max(0.0));
    let layout = select_flame_layout(
        bars,
        focused,
        mode,
        selected_frame,
        Rect::new(
            viewport.origin.x - offset_x,
            viewport.origin.y,
            width,
            viewport.size.height,
        ),
    );
    let parents = layout.as_ref().map_or_else(HashMap::new, |layout| {
        layout.bars.iter().map(|bar| (bar.id, bar.parent)).collect()
    });
    FlameGeometry {
        viewport,
        offset_x,
        no_frames: bars.is_empty(),
        layout,
        parents,
        frames: roots,
    }
}
/// The flame bars per ring revision and `(frame_window, focused)`.
pub(super) type FlameBarsCache = crate::inner::subscriber::RingDerived<(
    (usize, Option<SpanId>),
    std::rc::Rc<Vec<FlameBarSnapshot>>,
)>;

/// The bars for `(frame_window, focused)` at the ring's current revision:
/// collected once per revision, shared by the extent and the geometry.
pub(super) fn flame_bars(
    cache: &FlameBarsCache,
    frame_window: usize,
    focused: Option<SpanId>,
) -> std::rc::Rc<Vec<FlameBarSnapshot>> {
    cache.get_keyed((frame_window, focused), |&(frame_window, focused)| {
        std::rc::Rc::new(collect_flame_bars(frame_window, focused))
    })
}

fn collect_flame_bars(frame_window: usize, focused: Option<SpanId>) -> Vec<FlameBarSnapshot> {
    let collect_window = if focused.is_some() {
        usize::MAX
    } else {
        frame_window
    };
    let bars: Vec<FlameBarSnapshot> = crate::with_current_subscriber(|sub| {
        let graph = FrameFlameGraph {
            frame_window: collect_window,
        };
        // Snapshot the bars we'll render. The query object returns borrowed
        // records; we collect into owned `FlameBarSnapshot` so the paint loop
        // doesn't hold the mutex.
        graph
            .collect(sub)
            .into_iter()
            .map(|b| FlameBarSnapshot {
                name: b.name,
                // P4.4.1 — retain ancestry. `id`/`parent` reach paint so
                // depth can be derived from the parent chain (icicle).
                id: b.id,
                parent: b.parent,
                duration_ns: b.duration_ns.unwrap_or(0),
                start_wall_time_ns: b.start_wall_time_ns,
            })
            .collect()
    })
    .unwrap_or_default();

    // P4.4.2 (ARCH §15.5 — "filter the ring to that span's children"). When a
    // span is drilled into, narrow the rendered set to the focused span ITSELF
    // plus its transitive descendants. We filter POST-collect reusing the same
    // transitive parent-chain walk `collect` implements, generalized to an
    // `in_subtree(focus)` predicate over the bars' retained `id`/`parent`.
    // When `None`, the full window renders as before.
    //
    // Fork-agnostic (seam contract #7): the predicate keys purely on the
    // structural `id`/`parent` fields, NOT on span NAMES nor §15.3 attribute
    // keys.
    let bars: Vec<FlameBarSnapshot> = match focused {
        None => bars,
        Some(focus_id) => {
            // id -> parent over THIS window's bars, so the ancestry walk can
            // follow `parent` hops. Bounded by the same visited-set + hop cap
            // the depth walk uses, so a malformed/cyclic ring cannot
            // infinite-loop.
            let parent_of: HashMap<SpanId, Option<SpanId>> =
                bars.iter().map(|b| (b.id, b.parent)).collect();
            let in_subtree = |start: SpanId| -> bool {
                let mut cur = Some(start);
                let mut hops = 0usize;
                let mut visited: Vec<SpanId> = Vec::new();
                while let Some(id) = cur {
                    if id == focus_id {
                        return true;
                    }
                    if hops >= MAX_DEPTH_HOPS || visited.contains(&id) {
                        break;
                    }
                    visited.push(id);
                    hops += 1;
                    cur = parent_of.get(&id).copied().flatten();
                }
                false
            };
            bars.into_iter().filter(|b| in_subtree(b.id)).collect()
        }
    };

    bars
}
/// Runtime-owned scroll extents, committed before drawing; no paint writes.
fn flame_content(pane: &FrameFlameGraphPane, bounds: Rect<openapp_geo::space::Committed>) -> Size {
    let viewport = flame_viewport(bounds);
    // Only the Timeline's overview is wider than its viewport, so only it asks
    // for the bars: collecting them reads the whole ring.
    let overview =
        pane.flame_mode_get() == FlameMode::Timeline && pane.selected_frame_get().is_none();
    let width = if overview {
        // D-02 — the per-revision bars the geometry also lays out, not a ring
        // query per layout pass.
        let bars = flame_bars(&pane.flame_bars, pane.frame_window, pane.focused_span_get());
        let roots = bars
            .iter()
            .filter(|b| b.parent.is_none() && b.name == "frame")
            .count();
        viewport.size.width.max(roots as f32 * 48.0)
    } else {
        viewport.size.width
    };
    Size {
        width,
        height: viewport.size.height,
    }
}
pub(super) fn declare_flame_viewport(
    mount: &openapp_widget::MountCtx<'_>,
    pane: &FrameFlameGraphPane,
) {
    mount.scroll_viewport(super::environment::pane_bar(
        super::environment::pane_viewport(&pane.scroll, openapp_widget::ScrollAxes::Both)
            .viewport(|_: &FrameFlameGraphPane, _ctx, bounds| flame_viewport(bounds))
            .extent(|pane: &FrameFlameGraphPane, _ctx, bounds| flame_content(pane, bounds)),
        openapp_widget::ScrollbarMode::Always,
        |pane: &FrameFlameGraphPane| &pane.bar_parts,
    ));
}
fn select_flame_layout(
    bars: &[FlameBarSnapshot],
    focused: Option<SpanId>,
    mode: FlameMode,
    selected_frame: Option<SpanId>,
    viewport: Rect<openapp_geo::space::Local>,
) -> Option<FlameLayout> {
    let (viz_origin_x, viz_origin_y) = (viewport.origin.x, viewport.origin.y);
    let (viz_width, viz_height) = (viewport.size.width, viewport.size.height);
    let buckets = group_by_frame(bars);

    // Resolve the SINGLE-FRAME bucket (Recent / Worst / Aggregate / a selected
    // Timeline frame) or, for the unselected Timeline overview, render the whole
    // window via `compute_bar_layout`. `layout` is the chosen `FlameLayout`; the
    // paint loop + marker below consume it identically for either layout.
    let layout: FlameLayout = if focused.is_some() {
        // P4.4.2 span-drill — the focused subtree's classic flame, mode-agnostic.
        // The focused span's depth-0 root (any name) is the LAST local-root in
        // the already-narrowed `bars`.
        let root_id = buckets.last().map(|(id, _)| *id)?;
        let subtree = subtree_for(bars, root_id);
        compute_classic_flame_layout(&subtree, viz_origin_x, viz_origin_y, viz_width, viz_height)
    } else {
        match mode {
            // Recent — the LAST bucket whose root `duration_ns > 0` (skip the
            // in-flight `duration_ns == 0` sliver). Identical to 14a's Recent
            // selection, now under the explicit arm.
            FlameMode::Recent => {
                let (root_id, subtree) = recent_bucket(&buckets)?;
                let _ = root_id;
                compute_classic_flame_layout(
                    &subtree,
                    viz_origin_x,
                    viz_origin_y,
                    viz_width,
                    viz_height,
                )
            }
            // Worst — the bucket whose root has MAX `duration_ns` (ties resolved
            // deterministically: the most-recent wins on a tie). Brendan-Gregg
            // "show me the slowest frame".
            FlameMode::Worst => {
                let (root_id, subtree) = worst_bucket(bars, &buckets)?;
                let _ = root_id;
                compute_classic_flame_layout(
                    &subtree,
                    viz_origin_x,
                    viz_origin_y,
                    viz_width,
                    viz_height,
                )
            }
            // Aggregate — MERGE every depth-0 `frame` slot's tree across the
            // window into ONE synthetic flame, keyed by root-to-node NAME path:
            // one synthetic bar per distinct path with SUMMED `duration_ns`, a
            // deterministic synthetic id, parent = the prefix path's synthetic
            // id, in parent-before-child order — then divided by the frame
            // count: the window's AVERAGE frame. The widest bars are still the
            // hottest call paths over the whole window (canonical Brendan-Gregg
            // "sum identical stacks"), and every bar, label and axis tick reads
            // per frame (the owner's live run read a 31.5 ms sum as one frame).
            // Empty window → empty merge → the empty hint.
            FlameMode::Aggregate => {
                let slots: Vec<Vec<FlameBarSnapshot>> = buckets
                    .iter()
                    .map(|(_, subtree)| subtree.iter().map(clone_bar).collect())
                    .collect();
                let mut merged = aggregate_merge(&slots);
                if merged.is_empty() {
                    return None;
                }
                // Completed frames only: the in-flight one (root duration 0)
                // adds nothing to the sums, so it must not dilute the average.
                let frames = buckets
                    .iter()
                    .filter(|(id, subtree)| {
                        subtree.iter().any(|b| b.id == *id && b.duration_ns > 0)
                    })
                    .count()
                    .max(1);
                let total_ns = merged
                    .iter()
                    .filter(|b| b.parent.is_none())
                    .map(|b| b.duration_ns)
                    .sum();
                for bar in &mut merged {
                    bar.duration_ns /= frames as u64;
                }
                let mut layout = compute_classic_flame_layout(
                    &merged,
                    viz_origin_x,
                    viz_origin_y,
                    viz_width,
                    viz_height,
                );
                layout.averaged = Some(AveragedFrames { frames, total_ns });
                layout
            }
            // Timeline — a frame drilled in (`selected_frame`) renders THAT
            // frame's classic flame; otherwise the 60-frame wall-time OVERVIEW
            // via the RETAINED `compute_bar_layout` (UNCHANGED geometry — the
            // X-tiled wall-time chart, the FLAME-GRAPH CONSTRAINT reuse).
            FlameMode::Timeline => {
                if let Some(sel) = selected_frame {
                    if buckets.iter().any(|(id, _)| *id == sel) {
                        let subtree = subtree_for(bars, sel);
                        compute_classic_flame_layout(
                            &subtree,
                            viz_origin_x,
                            viz_origin_y,
                            viz_width,
                            viz_height,
                        )
                    } else {
                        // The selected frame rolled out of the window — fall back
                        // to the overview rather than an empty render.
                        compute_bar_layout(bars, viz_origin_x, viz_origin_y, viz_width, viz_height)
                    }
                } else {
                    compute_bar_layout(bars, viz_origin_x, viz_origin_y, viz_width, viz_height)
                }
            }
        }
    };
    Some(layout)
}

/// Minimum painted bar width (logical px) for a per-bar span
/// NAME label to be drawn inside it. ~32px comfortably fits a short label; a
/// narrower bar is left unlabeled (the glyphs would not fit). The classic
/// flame labels every sufficiently-wide bar (read the frame's
/// time breakdown at a glance); the classic-flame witness recovers a wide bar's name from a recorded `draw_paragraph`.
const LABEL_MIN_WIDTH: f32 = 32.0;

/// The flame viz area: below the header row + the mode bar row (the
/// the flame-witness `VIZ_TOP_OFFSET_LOGICAL` const is kept in lockstep) and
/// above the time-axis band — the scroll viewport, shared by paint and the
/// pane's geometry declaration.
pub(super) fn flame_viewport<S>(
    bounds: openapp_geo::space::Rect<S>,
) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(
            bounds.origin.x + PADDING,
            bounds.origin.y + PADDING + HEADER_HEIGHT + MODE_BAR_HEIGHT,
        ),
        size: Size {
            width: (bounds.size.width - 2.0 * PADDING).max(0.0),
            height: (bounds.size.height
                - PADDING
                - HEADER_HEIGHT
                - MODE_BAR_HEIGHT
                - AXIS_HEIGHT
                - PADDING)
                .max(0.0),
        },
    }
}

/// Paint the Frame Flame Graph pane — the body of its `Renderable::paint`,
/// extracted here so `flame_graph.rs` stays a thin Widget shell.
///
/// Records the per-frame readbacks (`last_painted_bounds`, `painted_bars`,
/// `painted_bars_detailed`, `reference_line_x`) onto `pane` exactly as the
/// inline body did, so every accessor + click hit-test + flame-witness probe
/// observes the same structure as before the extraction.
pub(super) fn paint_flame_graph(
    pane: &FrameFlameGraphPane,
    ctx: &mut PaintCtx<'_>,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    // Geometry and hit testing consume the same live owner derivation.

    // P4.4.2 — clear the recorded bar rects so stale rects from a prior paint
    // never leak into this frame's hit-test. Repopulated bar-by-bar in the
    // depth-stacked loop below.
    pane.painted_bars_mut().clear();
    // P4.4.3 — clear the name/ancestry-bearing record in lockstep.
    pane.painted_bars_detailed_mut().clear();
    // P4.7.13b — clear the recorded budget-boundary x; recomputed below once
    // the horizontal layout's `frame_origin_x` + `scale_x` are known.
    pane.set_reference_line_x(None);

    // P4.4.2 — read the drill focus via `Signal::get` so the DevTools-window
    // paint re-registers a subscription edge: a `drill_into` / `drill_out`
    // write from outside this paint body triggers a reactive re-render.
    // `Some(id)` filters the rendered set to that span's subtree; `None`
    // renders the full window.
    let focused = pane.focused_span_get();

    // D9 BINDING — background + per-bar colors from theme. AP#15 Part B:
    // coherent fallback — transparent `root_default` bg pairs the dark-grey
    // fallback with LIGHT text (not the pre-fix BLACK `ctx.theme.color`). The
    // intentional `#FF3B30` FPS-budget reference line below is semantic (not
    // chrome) and stays as-is.
    let (bg, text_color) = crate::inner::chrome_fallback::resolve_chrome_paint(&ctx.theme);
    let _ = &bg;
    crate::inner::chrome_fallback::paint_pane_surface(ctx, bounds);
    // P4.7.13a — the resolved pane background as a `Color`, used by
    // `color_for_phase` to discriminate the light vs dark per-phase hue set.
    // PALETTE-EXEMPT: devtools chrome palette fallback (the chrome background
    // is always solid, so the black default is never read).
    let bg_color = bg.solid_color().unwrap_or(Color::rgb(0, 0, 0));

    // Materialize the snapshot inside the closure. After the closure returns
    // we paint with owned data; no lock held.
    //
    // P4.7.14ab-fix — DRILL-IN window robustness. The DEFAULT view reads the
    // last `pane.frame_window` frames (the Recent selection only needs the
    // newest completed frame). But when a span is FOCUSED (P4.4.2 drill-in)
    // the focused span may belong to a frame OLDER than that window: a click
    // drills into the most-recent completed frame, the next tick advances the
    // ring, and under a small `frame_window` (e.g. the witness harness's
    // `frame_window = 2`) that frame rolls OUT of the window — so a
    // `frame_window`-bounded collect would return a set the focus filter
    // empties, painting nothing (the empty-hint early-return). The drilled
    // view must render the focused span's subtree robustly, regardless of
    // which frame it came from. So when focused we collect across the FULL
    // ring (`usize::MAX` ⇒ `collect`'s `start_idx = 0`), guaranteeing the
    // focused frame is present; the `in_subtree(focus_id)` filter below then
    // narrows it to the focused span's subtree. The Recent default path is
    // unchanged (`pane.frame_window`).
    // du-10 — the pane label now draws through the shared `pane_kit::header`
    // band (SURFACE_ELEVATED band + AA title), and the V1 collision rule elides
    // the long title clear of the "Show FPS overlay" chip (the golden showed the
    // chip painting straight through the title). The FPS chip + mode bar below
    // paint on top of / under the band exactly as before.
    let header_band = Rect {
        origin: Point::new(bounds.origin.x + 4.0, bounds.origin.y + 4.0),
        size: Size {
            width: (bounds.size.width - 8.0).max(0.0),
            height: crate::inner::pane_kit::HEADER_HEIGHT,
        },
    };
    // D-14 — the frames the snapshot holds; the
    // budget reads on the axis and in the readout.
    let frames = pane
        .current_geometry()
        .map_or(0, |geometry| geometry.frames);
    let header_text = format!(
        "Frame Flame Graph — {frames} frame{}",
        if frames == 1 { "" } else { "s" }
    );
    let fps_chip_for_title = compute_fps_toggle_chip_rect(bounds);
    let band_right = header_band.origin.x + header_band.size.width;
    let actions_width = (band_right - fps_chip_for_title.origin.x).max(0.0) + 4.0;
    crate::inner::pane_kit::header_with_actions(
        ctx,
        header_band,
        &header_text,
        None,
        actions_width,
    );

    // ─── P4.27d Sub-D — "Show FPS overlay" toggle chip ────────────
    //
    // Render a small chip at the right edge of the header strip: active state
    // gets a 0x33-alpha highlight fill (matching the DirtyDiff pivot toggle's
    // pattern). Read the sole shared flag; its epoch invalidates pane paint.
    // P4.31 — geometry computed via
    // `compute_fps_toggle_chip_rect` so paint + click hit-test share a single
    // source of truth.
    let toggle_active = crate::overlays::fps_overlay_enabled();
    let toggle_label = if bounds.size.width < 320.0 {
        "FPS"
    } else {
        "Show FPS overlay"
    };
    let toggle_chip_rect = compute_fps_toggle_chip_rect(bounds);
    // Outer chip background — always painted (subtle 0x14-alpha text fill) so
    // the chip is visible even when off.
    crate::inner::chrome_fallback::paint_chip(ctx, toggle_chip_rect, toggle_active);
    let toggle_para = LaidOutParagraph::from_simple_string(
        toggle_label,
        HEADER_FONT_SIZE,
        text_color,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter.draw_paragraph(
        &toggle_para,
        Point::new(
            toggle_chip_rect.origin.x + 8.0,
            toggle_chip_rect.origin.y + 3.0,
        ),
    );

    // ─── P4.7.14b — header MODE BAR (Recent | Worst | Aggregate | Timeline) ─
    //
    // A SECOND header row of four clickable chips, directly below the 24px
    // header row. Each chip gets a subtle 0x14-alpha base fill; the ACTIVE
    // chip (`mode == flame_mode_get()`) stacks the 0x33-alpha highlight on
    // top (byte-identical to the FPS chip's active-highlight pattern), then
    // the mode label is drawn left-aligned at the chip's `(8.0, 3.0)` inset.
    // The mode is read via `flame_mode_get()` (`Signal::get`) so the
    // DevTools-window paint re-registers a subscription edge — a later
    // `set_flame_mode` then enqueues a one-state repaint that re-runs this
    // paint pass and MOVES the active highlight (the 14b re-render edge).
    let active_mode = pane.flame_mode_get();
    for mode in ALL_FLAME_MODES {
        let chip = compute_mode_chip_rect(bounds, mode);
        crate::inner::chrome_fallback::paint_chip(ctx, chip, mode == active_mode);
        let shown = crate::inner::pane_kit::elide_to_width(
            mode.label(),
            HEADER_FONT_SIZE,
            (chip.size.width - 16.0).max(0.0),
        );
        let label = LaidOutParagraph::from_simple_string(
            &shown,
            HEADER_FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter
            .draw_paragraph(&label, Point::new(chip.origin.x + 8.0, chip.origin.y + 3.0));
    }

    // Visualization area starts below the header row + the mode bar row.
    // P4.7.14b — the mode bar shifts the viz origin DOWN by MODE_BAR_HEIGHT;
    // the flame-witness `VIZ_TOP_OFFSET_LOGICAL` const is kept in lockstep.
    let geometry = pane
        .current_geometry()
        .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
    let hint_origin = pane.committed_point(openapp_geo::space::Point::new(
        geometry.viewport.origin.x - geometry.offset_x,
        geometry.viewport.origin.y,
    ));
    let Some(layout) = geometry
        .layout
        .as_ref()
        .filter(|layout| !layout.bars.is_empty())
    else {
        if geometry.no_frames {
            let hint = LaidOutParagraph::from_simple_string(
                "(no frames captured yet)",
                HEADER_FONT_SIZE,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter.draw_paragraph(&hint, hint_origin);
        } else {
            draw_empty_hint(ctx, text_color, hint_origin.x, hint_origin.y);
        }
        return;
    };
    let viz_right = layout.viz_right;
    let viz_origin_y = geometry.viewport.origin.y;
    let viz_height = geometry.viewport.size.height;
    // D-14 — the hovered bar (read while the pointer is over the pane, so a
    // pointer that left for a neighbouring pane leaves no stale readout).
    let pointer_here = {
        let read = openapp_widget::PseudoStateRead::read(ctx);
        read.hovered() || read.hover_within()
    };
    let hovered_id = pane.hovered_span_get().filter(|_| pointer_here);
    let hovered = hovered_id.and_then(|id| layout.bars.iter().find(|bar| bar.id == id));
    // D-14 — the budget belongs to one frame: not to a drilled span, not to the
    // Aggregate's average of the window's frames.
    let budget_applies = layout
        .bars
        .iter()
        .find(|b| b.depth == 0)
        .is_some_and(|root| root.name == "frame")
        && (focused.is_some() || pane.flame_mode_get() != FlameMode::Aggregate);
    let mut budget_marker_x: Option<f32> = None;
    let caption = paint_readout(
        ctx,
        bounds,
        layout,
        hovered,
        budget_applies,
        pane.flame_mode_get(),
        text_color,
    );

    ctx.scrolled(&pane.scroll, bounds, |ctx| {
        // Full bars and ticks first, then the remainders wider than a tick
        // (see `PaintLayer`). Every bar is recorded in the first round, so the
        // recorded order stays outer-to-inner.
        for round in [PaintLayer::Full, PaintLayer::Remainder] {
            for laid in &layout.bars {
                let bar_rect = pane.committed_rect(laid.rect);
                let late = laid.paint_layer() == PaintLayer::Remainder;
                if round == PaintLayer::Full {
                    // P4.4.2 — record the EXACT painted rect so the click hit-test
                    // resolves against what the user sees, never a recomputed geometry
                    // that could drift under rounding. Pushed in paint order
                    // (outer-to-inner within a block); the hit-test scans this list
                    // innermost-first so the deepest bar at the click point wins.
                    pane.painted_bars_mut().push((laid.id, bar_rect));
                    // P4.4.3 — record the name/ancestry/depth-bearing twin so the
                    // pixel-witness tests can assert "a `signal::set`/`effect::run`/
                    // `derived::recompute` bar was RENDERED at depth ≥ 1 under its
                    // `frame`" against the EXACT painted structure.
                    pane.painted_bars_detailed_mut().push(PaintedBar {
                        name: laid.name.clone(),
                        id: laid.id,
                        parent: laid.parent,
                        depth: laid.depth,
                        // P4.7.13b — carry the duration the layout scaled to width so a
                        // consumer can reconstruct `scale_x` and the per-frame budget
                        // boundary the conditional reference line is drawn at.
                        duration_ns: laid.duration_ns,
                        rect: bar_rect,
                        // P4.15.17 / ruling #18 — carry the [other] aggregate-remainder
                        // bar's discoverable breakdown (the bundled span names) through to
                        // the structural accessor so inspect/tooltip can enumerate them.
                        other_members: laid.other_members.clone(),
                    });
                }
                if late != (round == PaintLayer::Remainder) {
                    continue;
                }
                // P4.7.13a — fill by PHASE HUE, not depth/alpha. `bg_color` selects
                // the theme-correct, WCAG-legible hue set.
                let fill = Paint::Solid(color_for_phase(&laid.name, bg_color));
                ctx.painter.fill_rect(bar_rect, &fill);

                // ─── P4.7.14a — per-bar span NAME label ──────────────────────
                //
                // The classic flame labels every sufficiently-wide bar with its span
                // name painted INSIDE it (ARCH §15.5 — read the frame's time breakdown
                // at a glance). Wide bars keep the FULL name (W4 recovers a bar name
                // via the recorded `draw_paragraph`'s `PaintCacheKey`). A narrow bar is
                // left unlabeled (glyphs would not fit). The header text color is
                // legible over every WCAG-AA-cleared per-phase hue.
                if bar_rect.size.width >= LABEL_MIN_WIDTH {
                    // P4.15.17 / ruling #18 — the "[other ×N]" aggregate-remainder bar
                    // surfaces its DISCOVERABLE breakdown inline: `"[other ×N] a, b, …"`
                    // (the bundled sub-threshold span names, incl. `layout::commit`), so
                    // the collapsed phases are discoverable from the label itself (in
                    // addition to the structural `painted_bars_detailed().other_members`
                    // an inspect/tooltip reads). An ordinary bar draws just its name.
                    // D-14 — the label carries the bar's absolute duration after its
                    // name; a bar too narrow for both keeps the duration and elides
                    // the name (the hover readout always has both).
                    let name = match &laid.other_members {
                        Some(members) if !members.is_empty() => {
                            format!("{} {}", laid.name, members.join(", "))
                        }
                        _ => laid.name.clone(),
                    };
                    let duration = bar_duration(laid);
                    let shown = bar_label(
                        &name,
                        duration.as_deref(),
                        (bar_rect.size.width - 8.0).max(0.0),
                    );
                    let label = LaidOutParagraph::from_simple_string(
                        &shown,
                        HEADER_FONT_SIZE,
                        text_color,
                        crate::inner::DEVTOOLS_TEXT_DIRECTION,
                    );
                    ctx.painter.save();
                    ctx.painter.clip_rect(bar_rect);
                    ctx.painter.draw_paragraph(
                        &label,
                        Point::new(bar_rect.origin.x + 4.0, bar_rect.origin.y + 2.0),
                    );
                    ctx.painter.restore();
                }
            }
        }

        // Ticks again, above everything else (see `PaintLayer::Tick`): a
        // tick's floor can reach into the next bar on its row, which paints
        // after it.
        for laid in layout
            .bars
            .iter()
            .filter(|bar| bar.paint_layer() == PaintLayer::Tick)
        {
            let fill = Paint::Solid(color_for_phase(&laid.name, bg_color));
            ctx.painter.fill_rect(pane.committed_rect(laid.rect), &fill);
        }

        // D-14 — outline the bar the readout describes.
        if let Some(bar) = hovered {
            ctx.painter.stroke_rect(
                pane.committed_rect(bar.rect),
                &Paint::Solid(text_color),
                &openapp_paint::Stroke::default(),
            );
        }

        // ─── P4.7.14a — 16.6ms budget marker, bound to the bar stack ──────────
        //
        // ARCH §15.5: "The 16.6ms reference line draws in red when a frame exceeds
        // it." On the classic single-frame flame the budget boundary is a baseline
        // annotation ON the one frame's bar stack — drawn ONLY when the selected
        // `frame` root exceeds the 16.6ms budget. Its X is the point inside the
        // full-width root where 16.6ms of the root's own duration lands
        // (`root_x + (FRAME_BUDGET_NS / root_duration) · root_w`), so the
        // over-budget root visibly extends PAST its own marker. **The marker height
        // is bound to the painted bar-stack extent (capped at `viz_height`)** — NOT
        // a full-pane gridline plunging through empty space below the bars (the
        // P4.7-redx defect Step D fixes; `p4_7_redx_flame_graph_render`). The marker
        // is semantic (the ERROR red as a thin GRAPHIC on the pane surface,
        // `defaults::error_graphic`), NOT routed through `resolve_chrome_paint`.
        let line_paint = Paint::Solid(openapp_style::defaults::error_graphic(
            ctx.app_theme(),
            ctx.app_theme().surface,
        ));

        // The single depth-0 root of the classic flame (its painted geometry drives
        // the budget-boundary X).
        let root = layout.bars.iter().find(|b| b.depth == 0);

        // The painted bar-stack vertical extent (the marker height is bound to it).
        let stack_top = layout
            .bars
            .iter()
            .map(|b| b.rect.origin.y)
            .fold(f32::INFINITY, f32::min);
        let stack_bottom = layout
            .bars
            .iter()
            .map(|b| b.rect.origin.y + b.rect.size.height)
            .fold(0.0f32, f32::max);
        let marker_top = stack_top.max(viz_origin_y);
        let marker_height = (stack_bottom - marker_top).max(0.0).min(viz_height);

        if let Some(root) = root {
            let root_x = root.rect.origin.x;
            let root_w = root.rect.size.width;
            // The budget boundary inside the root: the fraction of the root's own
            // duration the 16.6ms budget represents, mapped onto its painted width.
            let root_dur = (root.duration_ns as f64).max(1.0);
            let budget_x = root_x + (FRAME_BUDGET_NS / root_dur * root_w as f64) as f32;
            let ref_x = budget_x.min(viz_right);

            // Record the budget-boundary x for the selected `frame` root — the
            // single source of truth the flame-witness harness's
            // `reference_line_x_logical()` reads (computed identically to the marker
            // placement so a consumer reads the EXACT column the line draws at).
            pane.set_reference_line_x(Some(
                pane.committed_point(openapp_geo::space::Point::new(ref_x, 0.0))
                    .x,
            ));

            // Draw the marker ONLY when the root frame is over budget. D-14 — and
            // only on a FRAME (a drilled span or a 60-frame average has no budget).
            if budget_applies && (root.duration_ns as f64) > FRAME_BUDGET_NS {
                let ref_line_rect = pane.committed_rect(openapp_geo::space::Rect {
                    origin: Point::new(ref_x - 0.5, marker_top),
                    size: Size {
                        width: 1.0,
                        height: marker_height,
                    },
                });
                ctx.painter.fill_rect(ref_line_rect, &line_paint);
                budget_marker_x = Some(ref_x);
            }
        }
    });

    // ─── D-14 — the time axis under the flame ─────────────────────────────
    paint_time_axis(pane, ctx, &geometry, layout, text_color, budget_marker_x);

    // ─── D-14 — a readout with no room beside the mode chips ──────────────
    if let Some(texts) = caption {
        let viz = pane.committed_rect(geometry.viewport);
        let anchor = hovered.map(|bar| pane.committed_rect(bar.rect));
        paint_caption(ctx, viz, anchor, &texts, bg.clone(), text_color);
    }

    // ─── P4.4.2 / P4.7.14c — "← Back" chip (span-drill OR Timeline frame-drill) ──
    //
    // Painted at the LEFT edge of the header strip (`compute_back_chip_rect`, the
    // single source of truth the hit-test in `Widget::handle` reuses; it
    // does not overlap the right-aligned FPS chip) whenever EITHER drill is
    // active: a focused SPAN (P4.4.2 span-subtree drill) OR a selected Timeline
    // FRAME (P4.7.14c — `selected_frame` is `Some` in Timeline mode). Otherwise
    // no back chip is painted.
    let timeline_frame_drilled =
        pane.flame_mode_get() == FlameMode::Timeline && pane.selected_frame_get().is_some();
    if focused.is_some() || timeline_frame_drilled {
        let back_rect = compute_back_chip_rect(bounds);
        ctx.painter
            .fill_rect(back_rect, &Paint::Solid(text_color.with_alpha(0x14)));
        ctx.painter
            .fill_rect(back_rect, &Paint::Solid(text_color.with_alpha(0x33)));
        let back_para = LaidOutParagraph::from_simple_string(
            "\u{2190} Back",
            HEADER_FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter.draw_paragraph(
            &back_para,
            Point::new(back_rect.origin.x + 6.0, back_rect.origin.y + 3.0),
        );
    }
}

/// A bar's absolute duration, or `None` for a point event (a
/// `signal::set` tick has no duration to read).
fn bar_duration(bar: &LaidOutBar) -> Option<String> {
    (bar.duration_ns > 0).then(|| format_duration_ns(bar.duration_ns as f64))
}

/// A bar's label within `avail` px: `name 12.0 ms` when both fit,
/// else the elided name before the duration (`layo…  12.0 ms`), else the
/// duration alone (the name goes first: the absolute time is what the axis
/// work is for), else the elided name (the hover readout always carries both).
fn bar_label(name: &str, duration: Option<&str>, avail: f32) -> String {
    let elide = |text: &str, room: f32| {
        crate::inner::pane_kit::elide_to_width(text, HEADER_FONT_SIZE, room)
    };
    let Some(duration) = duration else {
        return elide(name, avail);
    };
    let measure = |text: &str| crate::inner::pane_kit::measured_width(text, HEADER_FONT_SIZE, None);
    let full = format!("{name}  {duration}");
    if measure(&full) <= avail {
        return full;
    }
    let tail = format!("  {duration}");
    let name_room = avail - measure(&tail);
    if name_room >= measure("ab\u{2026}") {
        return format!("{}{tail}", elide(name, name_room));
    }
    if measure(duration) <= avail {
        return duration.to_string();
    }
    elide(name, avail)
}

/// The depth-0 bar `bar` stacks on (itself for a root), walking `parent`
/// through the laid-out bars (bounded like every other ancestry walk here).
fn root_of<'a>(layout: &'a FlameLayout, bar: &'a LaidOutBar) -> &'a LaidOutBar {
    let mut cur = bar;
    for _ in 0..MAX_DEPTH_HOPS {
        match cur
            .parent
            .and_then(|pid| layout.bars.iter().find(|b| b.id == pid))
        {
            Some(parent) => cur = parent,
            None => break,
        }
    }
    cur
}

/// The readout: the hovered bar's name, absolute duration and share
/// of its frame; with no hover, the shown frame's duration against the frame
/// budget (or the window's slowest frame in the Timeline overview). Painted
/// right of the mode bar when it fits there whole; otherwise returned for
/// [`paint_caption`] to draw inside the flame (by the hovered bar, or at the
/// top of the flame) — never elided to a stub (verifier V2: `Worst fra…` at
/// the default window size, nothing at 600x400).
fn paint_readout(
    ctx: &mut PaintCtx<'_>,
    bounds: Rect<openapp_geo::space::Committed>,
    layout: &FlameLayout,
    hovered: Option<&LaidOutBar>,
    budget_applies: bool,
    mode: FlameMode,
    text_color: Color,
) -> Option<Vec<String>> {
    let last_chip = compute_mode_chip_rect(bounds, FlameMode::Timeline);
    let left = last_chip.origin.x + last_chip.size.width + AXIS_LABEL_GAP;
    let right = bounds.origin.x + bounds.size.width - PADDING;
    let roots: Vec<&LaidOutBar> = layout.bars.iter().filter(|b| b.depth == 0).collect();
    // The readout, longest first: a narrow pane takes the first that fits.
    let texts: Vec<String> = if let Some(bar) = hovered {
        let members = bar
            .other_members
            .as_ref()
            .filter(|members| !members.is_empty());
        let full_name = match members {
            Some(members) => format!("{} {}", bar.name, members.join(", ")),
            None => bar.name.clone(),
        };
        let root = root_of(layout, bar);
        match bar_duration(bar) {
            Some(duration) if root.id != bar.id && root.duration_ns > 0 => {
                let share = format!(
                    "{duration} \u{b7} {:.1}% of {}",
                    bar.duration_ns as f64 / root.duration_ns as f64 * 100.0,
                    root.name
                );
                vec![
                    format!("{full_name}  {share}"),
                    format!("{}  {share}", bar.name),
                    format!("{}  {duration}", bar.name),
                ]
            }
            Some(duration) => vec![
                format!("{full_name}  {duration}"),
                format!("{}  {duration}", bar.name),
            ],
            None => vec![
                format!("{full_name}  (instant)"),
                format!("{}  (instant)", bar.name),
            ],
        }
    } else if let [root] = roots.as_slice() {
        let duration = format_duration_ns(root.duration_ns as f64);
        if budget_applies {
            let share = root.duration_ns as f64 / FRAME_BUDGET_NS * 100.0;
            let budget = format_duration_ns(FRAME_BUDGET_NS);
            vec![
                format!(
                    "{} frame  {duration} \u{b7} {share:.0}% of the {budget} budget",
                    mode.label()
                ),
                format!("{duration} \u{b7} {share:.0}% of the {budget} budget"),
                format!("{duration} \u{b7} {share:.0}% of budget"),
            ]
        } else if let Some(AveragedFrames { frames, total_ns }) = layout.averaged {
            let total = format_duration_ns(total_ns as f64);
            vec![
                format!("average of {frames} frames  {duration} \u{b7} {total} in total"),
                format!("avg of {frames} frames  {duration} \u{b7} {total}"),
                format!("avg of {frames} frames  {duration}"),
                format!("avg {duration}"),
            ]
        } else {
            vec![format!("{}  {duration}", root.name)]
        }
    } else if let Some(slowest) = roots.iter().max_by_key(|b| b.duration_ns) {
        let slowest = format_duration_ns(slowest.duration_ns as f64);
        vec![
            format!("{} frames \u{b7} slowest {slowest}", roots.len()),
            format!("slowest {slowest}"),
        ]
    } else {
        return None;
    };
    let width = crate::inner::pane_kit::measured_width(&texts[0], AXIS_FONT_SIZE, None);
    if width > right - left {
        return Some(texts);
    }
    let para = LaidOutParagraph::from_simple_string(
        &texts[0],
        AXIS_FONT_SIZE,
        text_color,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter
        .draw_paragraph(&para, Point::new(right - width, last_chip.origin.y + 3.0));
    None
}

/// A readout with no room beside the mode chips, drawn as a small
/// panel inside the flame `viz`: above the hovered bar (below it when the bar
/// is at the top), or at the flame's top-left with no hover. The first of
/// `texts` (longest first) that fits the flame's width; the last, elided,
/// when none does.
fn paint_caption(
    ctx: &mut PaintCtx<'_>,
    viz: Rect<openapp_geo::space::Committed>,
    anchor: Option<Rect<openapp_geo::space::Committed>>,
    texts: &[String],
    bg: Paint,
    text_color: Color,
) {
    const PAD_X: f32 = 6.0;
    const PAD_Y: f32 = 3.0;
    const GAP: f32 = 2.0;
    let room = viz.size.width - 2.0 * (GAP + PAD_X);
    if room < 24.0 {
        return;
    }
    let measure = |text: &str| crate::inner::pane_kit::measured_width(text, AXIS_FONT_SIZE, None);
    let shown = match texts.iter().find(|text| measure(text) <= room) {
        Some(text) => text.clone(),
        None => crate::inner::pane_kit::elide_to_width(
            texts.last().map_or("", String::as_str),
            AXIS_FONT_SIZE,
            room,
        ),
    };
    let para = LaidOutParagraph::from_simple_string(
        &shown,
        AXIS_FONT_SIZE,
        text_color,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    let text_w = measure(&shown);
    let text_h = openapp_paint::Paragraph::intrinsic_size(&para)
        .height
        .max(AXIS_FONT_SIZE);
    let (w, h) = (text_w + 2.0 * PAD_X, text_h + 2.0 * PAD_Y);
    let (viz_left, viz_top) = (viz.origin.x + GAP, viz.origin.y + GAP);
    let (viz_right, viz_bottom) = (
        viz.origin.x + viz.size.width - GAP,
        viz.origin.y + viz.size.height - GAP,
    );
    let (x, y) = match anchor {
        Some(bar) => {
            let x = (bar.origin.x + bar.size.width / 2.0 - w / 2.0)
                .min(viz_right - w)
                .max(viz_left);
            let above = bar.origin.y - GAP - h;
            let below = bar.origin.y + bar.size.height + GAP;
            let y = if above >= viz_top {
                above
            } else if below + h <= viz_bottom {
                below
            } else {
                viz_top
            };
            (x, y)
        }
        None => (viz_left, viz_top),
    };
    let card = Rect::new(x, y, w, h);
    ctx.painter.fill_rrect(card, 4.0, &bg);
    ctx.painter.stroke_rrect(
        card,
        4.0,
        &Paint::Solid(text_color.with_alpha(0x50)),
        &openapp_paint::Stroke::default(),
    );
    ctx.painter
        .draw_paragraph(&para, Point::new(x + PAD_X, y + PAD_Y));
}

/// The time axis in the band under the flame: a hairline, a tick
/// and an absolute label at every step [`axis_ticks`] picks for the visible
/// range (it follows the drill and the Timeline scroll), and — when the frame
/// ran over — the budget marker's own tick and `16.7 ms budget` label, which
/// wins over a tick label it would collide with.
fn paint_time_axis(
    pane: &FrameFlameGraphPane,
    ctx: &mut PaintCtx<'_>,
    geometry: &FlameGeometry,
    layout: &FlameLayout,
    text_color: Color,
    budget_x: Option<f32>,
) {
    let viewport = geometry.viewport;
    if viewport.size.width <= 0.0 {
        return;
    }
    let band = Rect::new(
        viewport.origin.x,
        viewport.origin.y + viewport.size.height,
        viewport.size.width,
        AXIS_HEIGHT,
    );
    let (left, right) = (band.origin.x, band.origin.x + band.size.width);
    let rule = Paint::Solid(text_color.with_alpha(0x50));
    let measure = |text: &str| crate::inner::pane_kit::measured_width(text, AXIS_FONT_SIZE, None);
    // A label centred on its column, kept inside the band (its column stays
    // inside the label).
    let place = |x: f32, width: f32| (x - width / 2.0).clamp(left, (right - width).max(left));
    let label_y = band.origin.y + 4.0;
    let draw = |ctx: &mut PaintCtx<'_>, text: &str, x: f32| {
        let para = LaidOutParagraph::from_simple_string(
            text,
            AXIS_FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter
            .draw_paragraph(&para, pane.committed_point(Point::new(x, label_y)));
    };
    ctx.painter.save();
    ctx.painter.clip_rect(pane.committed_rect(band));
    ctx.painter.fill_rect(
        pane.committed_rect(Rect::new(left, band.origin.y, band.size.width, 1.0)),
        &rule,
    );
    let mut taken: Vec<(f32, f32)> = Vec::new();
    if let Some(x) = budget_x {
        let text = format!("{} budget", format_duration_ns(FRAME_BUDGET_NS));
        let width = measure(&text);
        // The marker's own colour (the same semantic error graphic as its line).
        let budget_paint = Paint::Solid(openapp_style::defaults::error_graphic(
            ctx.app_theme(),
            ctx.app_theme().surface,
        ));
        ctx.painter.fill_rect(
            pane.committed_rect(Rect::new(x - 0.5, band.origin.y, 1.0, 4.0)),
            &budget_paint,
        );
        let at = place(x, width);
        draw(ctx, &text, at);
        taken.push((at, at + width));
    }
    for (x, label) in axis_ticks(layout.time_axis, left, right, measure) {
        ctx.painter.fill_rect(
            pane.committed_rect(Rect::new(x - 0.5, band.origin.y, 1.0, 4.0)),
            &rule,
        );
        let width = measure(&label);
        let at = place(x, width);
        let gap = AXIS_LABEL_GAP / 2.0;
        if taken
            .iter()
            .any(|&(l, r)| at < r + gap && l < at + width + gap)
        {
            continue;
        }
        draw(ctx, &label, at);
        taken.push((at, at + width));
    }
    ctx.painter.restore();
}

/// Draw the "(no frames captured yet)" hint at the viz origin. Factored out of
/// the per-mode dispatch so each arm's empty-set early-return is a one-liner.
/// Returns `()` so the call sites can `return draw_empty_hint(…)`.
fn draw_empty_hint(
    ctx: &mut PaintCtx<'_>,
    text_color: Color,
    viz_origin_x: f32,
    viz_origin_y: f32,
) {
    let hint = LaidOutParagraph::from_simple_string(
        "(no frames captured yet)",
        HEADER_FONT_SIZE,
        text_color,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter
        .draw_paragraph(&hint, Point::new(viz_origin_x, viz_origin_y));
}

/// **Group-by-frame helper.** Bucket the collected
/// `Vec<FlameBarSnapshot>` by its depth-0 `frame` slot.
///
/// For each bar, walk its `parent` chain to its local-root id (the SAME bounded
/// `parent`-hop walk [`compute_bar_layout`] / `collect` use — `MAX_DEPTH_HOPS`
/// cap + visited-set guard against a malformed / cyclic ring). A bar whose
/// `parent` is not in `bars` is itself a local root.
///
/// Returns, in WINDOW order (local roots ascend in observation order), the
/// per-frame buckets `Vec<(frame_root_id, subtree)>` where each subtree is one
/// depth-0 `frame` slot's root + its transitive descendants — exactly the
/// subtree shape [`compute_classic_flame_layout`] consumes.
///
/// SHARED by the Recent / Worst arms (here) and the Aggregate arm (which
/// keys its merge by root-to-node NAME path over these same buckets).
fn group_by_frame(bars: &[FlameBarSnapshot]) -> Vec<(SpanId, Vec<FlameBarSnapshot>)> {
    // id -> parent over this window's bars, so the local-root walk follows hops.
    let parent_of: HashMap<SpanId, Option<SpanId>> =
        bars.iter().map(|b| (b.id, b.parent)).collect();

    // Resolve a bar's local-root id: the deepest ancestor still in `bars` (or
    // the bar itself if its parent is outside the window). Bounded walk.
    let local_root_of = |start: SpanId| -> SpanId {
        let mut cur = start;
        let mut hops = 0usize;
        let mut visited: Vec<SpanId> = Vec::new();
        loop {
            match parent_of.get(&cur).copied().flatten() {
                // Parent present in the window — keep climbing.
                Some(pid) if parent_of.contains_key(&pid) => {
                    if hops >= MAX_DEPTH_HOPS || visited.contains(&cur) {
                        break;
                    }
                    visited.push(cur);
                    hops += 1;
                    cur = pid;
                }
                // No parent, or parent outside the window — `cur` is the root.
                _ => break,
            }
        }
        cur
    };

    // Build buckets in window order: the FIRST time we see a new local-root id
    // we append a new bucket; every bar appends to its root's bucket.
    let mut order: Vec<SpanId> = Vec::new();
    let mut buckets: HashMap<SpanId, Vec<FlameBarSnapshot>> = HashMap::new();
    for bar in bars {
        let root = local_root_of(bar.id);
        if !buckets.contains_key(&root) {
            order.push(root);
        }
        buckets.entry(root).or_default().push(clone_bar(bar));
    }
    order
        .into_iter()
        .map(|root| {
            let subtree = buckets.remove(&root).unwrap_or_default();
            (root, subtree)
        })
        .collect()
}

/// Clone a [`FlameBarSnapshot`] (the snapshot owns its `String`; a manual
/// field-copy keeps the helper independent of a `Clone` derive on the
/// `pub(super)` struct).
fn clone_bar(b: &FlameBarSnapshot) -> FlameBarSnapshot {
    FlameBarSnapshot {
        name: b.name.clone(),
        id: b.id,
        parent: b.parent,
        duration_ns: b.duration_ns,
        start_wall_time_ns: b.start_wall_time_ns,
    }
}

/// **Recent selection.** The LAST bucket whose depth-0 `frame` root
/// has `duration_ns > 0` (skip the in-flight `duration_ns == 0` sliver — the
/// pane paints inside its own frame span, so the most-recent `frame` SpanEnter
/// at paint time is the in-flight one) and whose root is named `"frame"`.
/// Returns `(root_id, subtree)` or `None` when no completed frame exists.
fn recent_bucket(
    buckets: &[(SpanId, Vec<FlameBarSnapshot>)],
) -> Option<(SpanId, Vec<FlameBarSnapshot>)> {
    buckets
        .iter()
        .rev()
        .find(|(root_id, subtree)| {
            subtree
                .iter()
                .any(|b| b.id == *root_id && b.name == "frame" && b.duration_ns > 0)
        })
        .map(|(root_id, subtree)| (*root_id, subtree.iter().map(clone_bar).collect()))
}

/// **Worst selection.** The bucket whose depth-0 `frame` root has the
/// MAX `duration_ns` in the window (ties resolved deterministically: the
/// most-recent wins on a tie). Considers only completed `frame` roots
/// (`duration_ns > 0`), so the in-flight sliver is never selected. Returns
/// `(root_id, subtree)` or `None` when no completed frame exists.
fn worst_bucket(
    bars: &[FlameBarSnapshot],
    buckets: &[(SpanId, Vec<FlameBarSnapshot>)],
) -> Option<(SpanId, Vec<FlameBarSnapshot>)> {
    // Each completed depth-0 `frame` root's own `duration_ns`, keyed by id.
    let root_duration = |root_id: SpanId| -> Option<u64> {
        bars.iter()
            .find(|b| b.id == root_id && b.name == "frame" && b.duration_ns > 0)
            .map(|b| b.duration_ns)
    };
    // `max_by_key` over the buckets in WINDOW order returns the LAST maximal
    // element on a tie (std's documented behavior), so the most-recent frame
    // wins a duration tie — the card's deterministic tie rule.
    buckets
        .iter()
        .filter_map(|(root_id, subtree)| root_duration(*root_id).map(|d| (*root_id, subtree, d)))
        .max_by_key(|(_, _, d)| *d)
        .map(|(root_id, subtree, _)| (root_id, subtree.iter().map(clone_bar).collect()))
}

/// **Build a frame's subtree.** The `root_id` bar + every bar whose
/// bounded `parent`-chain walk (the SAME `MAX_DEPTH_HOPS` + visited-set guard
/// the depth walk uses) reaches `root_id`. Used by the focused span-drill, the
/// Timeline-selected drill, and as the per-bucket subtree builder.
fn subtree_for(bars: &[FlameBarSnapshot], root_id: SpanId) -> Vec<FlameBarSnapshot> {
    let parent_of: HashMap<SpanId, Option<SpanId>> =
        bars.iter().map(|b| (b.id, b.parent)).collect();
    let in_subtree = |start: SpanId| -> bool {
        let mut cur = Some(start);
        let mut hops = 0usize;
        let mut visited: Vec<SpanId> = Vec::new();
        while let Some(id) = cur {
            if id == root_id {
                return true;
            }
            if hops >= MAX_DEPTH_HOPS || visited.contains(&id) {
                break;
            }
            visited.push(id);
            hops += 1;
            cur = parent_of.get(&id).copied().flatten();
        }
        false
    };
    bars.iter()
        .filter(|b| in_subtree(b.id))
        .map(clone_bar)
        .collect()
}
