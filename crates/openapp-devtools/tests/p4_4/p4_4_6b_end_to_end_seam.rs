//! **P4.4.6b — End-to-end flame-graph + cross-pane SEAM tests.**
//!
//! This card owns the **integration ground truth** that per-card tests
//! structurally cannot give: it drives ONE real frame end-to-end through
//! the FULL chain — production producer spans/events (P4.4.3/4/5) →
//! `DevToolsSubscriber` ring → `FrameFlameGraph::collect` tree (F2) →
//! renderer depth-stacking (P4.4.1) → conditional reference line + drill-in
//! (P4.4.2) → painted output — and asserts **depth-stacked bars with real
//! durations**, plus the §15.1 cross-pane invariant ("every view is a
//! different rendering of that one stream") that all five panes light up
//! coherently from the SAME ring.
//!
//! It closes the **deeper form** of `architectural_debt.md` Entry 3 (F10):
//! the seams *between* cards, where green-but-broken hides. Every prior
//! flame-graph data test fed *synthesized* `sub.on_trace(...)` records at
//! the collector level (`p4_16_*` / `p4_26d_*`) or painted the pane with
//! EMPTY data (`v23_p4_27b_*`'s "(no frames captured yet)" path), so none
//! drove the real producer AND asserted rendered structure.
//!
//! # Pixel-witness BINDING (governs every SC here)
//!
//! Every assertion (a) drives a **production-shape** frame
//! (`install_devtools` → `WidgetApp::draw` → `Runtime::tick`, via the
//! P4.4.0 [`common::flame_witness`] harness; **NEVER**
//! `HeadlessHarness::open_secondary_window`) and (b) asserts on **rendered
//! structure or pixels** (bar depth ≥ N, rect geometry, reference-line
//! present/absent + color, drill-in subtree) OR on **cross-query
//! consistency** of the five renderings of the one ring — **NOT** on
//! whether a span fired. None feeds synthesized records: a grep of this
//! file for `on_trace` / `__alloc_span_id` / a local `alloc_id()` /
//! `Trace::SpanEnter` returns zero hits.
//!
//! # The in-frame drive BINDING (Step 1, load-bearing for SC-3 + SC-7)
//!
//! The `signal::set` Event and the `event::dispatch` chain must land UNDER
//! the rendered frame's span tree, or the Dirty Diff / Repaint Chain /
//! Signal Backtrace / SC-3 arms cannot relate to the frame.
//! `HeadlessHarness::dispatch_event` dispatches synchronously OUTSIDE
//! `Runtime::tick`, so a handler-written `signal::set` fires `parent=None`
//! and `DirtyDiff::attributions` skips it. So this card drives the click via
//! the production in-tick step-1 event-queue drain — P4.4.0 **Seam A**
//! ([`FlameWitnessHarness::tick_with_events`]) — and writes the dirty-source
//! signal DURING layout/paint (whose spans are inside the live `frame`), so
//! the within-frame writes land under the frame. The Hit-Test arm is keyed
//! INDEPENDENTLY (the dispatch chain is a separate span tree).
//!
//! # SC-5 deterministic over-budget drive (R2)
//!
//! A real headless frame is ~15.1ms — UNDER the 16.6ms budget — so a
//! "heavy-enough tree" is machine-dependent / flaky. SC-5 uses P4.4.0
//! **Seam B** ([`FlameWitnessHarness::tick_with_injected_frame_duration`]),
//! the deterministic frame-DURATION injection that overrides the REAL
//! frame's `SpanExit` duration in the live ring and flows through the real
//! `FrameFlameGraph::collect` + `FrameFlameGraphPane::paint` path — NOT a
//! collector-level record synthesis (which would re-introduce F10).
//!
//! # Genuine seam note
//!
//! This is the ONLY Phase 4.4 card that is itself the integration witness —
//! it has no downstream card asserting *its* correctness (P4.4.7 consumes it
//! as a ship gate). So its assertions are airtight + production-shape.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{
    new_pane_harness, FlameWitnessHarness, RingSnapshot, BG_TOLERANCE, PANE_FALLBACK_BG,
};
use common::on_main;

use openapp_devtools::panes::{
    ChainAncestor, DirtyDiff, FlameBar, FrameFlameGraph, HitTestReplay, PointerDispatch,
    SignalBacktrace, SignalGraph,
};
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, FrameFlameGraphPane, PaintedBar,
};
use openapp_geo::{Point, Rect};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{guarded_effect, EffectHandle, Signal};
use openapp_trace::{OwnedFieldValue, SpanId, TraceKind};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

use std::collections::HashMap;

// ════════════════════════════════════════════════════════════════════════
//  A production-shape inspected root that lights up ALL FIVE panes from one
//  frame — the SC-7 fixture.
// ════════════════════════════════════════════════════════════════════════
//
// This root combines the three production-shape behaviors the five panes
// need, all observable from ONE in-frame drive (warmup tick → Seam A
// `tick_with_events(MouseDown)`):
//
//  1. **Writes `dirty_src` DURING its layout + paint bodies** (peek+set, no
//     subscription → no feedback loop). So each frame lands
//     `frame → layout::pass → layout::solve → signal::set` and
//     `frame → paint::pass → widget::paint → signal::set` — the §15.5
//     "unwanted relayout source" shape. (P4.15.17 / ADR §(g): the layout-phase
//     span is the per-root `layout::solve` / per-node `layout::commit`, the
//     successors to the retired `layout::pass`-child `widget::layout`.) This
//     feeds:
//       - **Dirty Diff** (`signal::set` parent is the paint/layout span →
//         attribution), and
//       - **Signal Backtrace** (per-signal write history with real parent),
//       - **Repaint Chain** (the most-recent paint span's chain reaches a
//         cascade root: the paint span itself is flagged
//         `signal_id.is_some()` because the `signal::set`'s parent IS it).
//
//  2. **Returns `Handled` on `MouseDown`** AND writes a second signal
//     (`click_src`) in the handler. When the click is driven via Seam A's
//     in-tick drain, `dispatch::dispatch` opens the production
//     `event::dispatch` SPAN + a `widget::handle` SPAN under the live frame,
//     and the handler's `signal::set` fires inside it (parent on the frame
//     chain). This feeds:
//       - **Hit-Test Replay** (the production pointer dispatch + the
//         `widget::handle` propagation path), and
//       - **SC-3 / Frame Flame Graph** (the in-tick `signal::set` becomes a
//         synthetic-parented inner bar; the handler also marks the effect
//         dirty so `effect::run` re-runs in-tick under the frame).
//
//  3. **Owns an `effect()` reading `click_src`.** When `click_src` is
//     written in the handler, the effect is marked dirty; step-4
//     `flush_signals` (inside the frame) re-runs it, so the `effect::run`
//     SPAN nests under `frame` → an inner signal/effect bar (SC-3).
//
// All writes use `peek()`+`set()` (never the reactive `get()` in the
// widget bodies) so the widget never subscribes — no cascade, deterministic
// one-write-per-body. The effect DOES read `click_src` (it subscribes), but
// its body is a pure read, so its re-run writes nothing → no loop.

struct CrossPaneRoot {
    /// Written during layout + paint — the §15.5 "unwanted relayout source"
    /// (Dirty Diff / Repaint Chain / Signal Backtrace).
    dirty_src: Signal<u32>,
    /// Written in the `MouseDown` handler — the in-tick signal write under
    /// the live frame (SC-3 inner bar + the effect dirty trigger).
    click_src: Signal<u32>,
    /// Keeps the effect alive for the harness lifetime.
    _effect: EffectHandle,
}

impl CrossPaneRoot {
    fn new() -> Self {
        let dirty_src = Signal::new(0u32);
        let click_src = Signal::new(0u32);
        // The effect SUBSCRIBES to `click_src` (so writing it marks the
        // effect dirty). Its body is a pure read — it writes nothing, so its
        // in-tick re-run does NOT cascade.
        let read_handle = click_src.clone();
        let eff = guarded_effect(move || {
            let _ = read_handle.get();
        });
        Self {
            dirty_src,
            click_src,
            _effect: eff,
        }
    }

    /// Write the dirty-source signal once (peek+set, no subscription).
    fn bump_dirty(&self) {
        let next = self.dirty_src.peek().wrapping_add(1);
        self.dirty_src.set(next);
    }
}

impl Renderable for CrossPaneRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Write the dirty-source signal DURING paint — its `signal::set`
        // parent is the live `widget::paint` span. Also fill so the frame's
        // paint pass has real work (a `widget::paint` span under `frame`).
        self.bump_dirty();
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}

impl Widget for CrossPaneRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            // In-tick write (this handler runs inside the step-1 drain under
            // the live `frame` span when driven via Seam A). Emits a
            // `signal::set` whose parent is the `event::dispatch` span (on
            // the frame chain) AND marks the effect dirty → it re-runs at
            // step-4 `flush_signals`, so `effect::run` nests under `frame`.
            let next = self.click_src.peek().wrapping_add(1);
            self.click_src.set(next);
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn type_name(&self) -> &'static str {
        "CrossPaneRoot"
    }
}

// ════════════════════════════════════════════════════════════════════════
//  harness builders + helpers
// ════════════════════════════════════════════════════════════════════════

/// A production-shape producer harness whose root is [`CrossPaneRoot`]. The
/// subscriber is installed via [`install_devtools`] (the shared-ring path).
fn cross_pane_producer() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let app = WidgetApp::new_once(|| WidgetApp::root(CrossPaneRoot::new()));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

/// Drive the canonical depth-stacked pane harness (P4.4.0/4.4.1 shape):
/// `new_pane_harness(2)` + 4 ticks so one WIDE completed frame (a `frame`
/// bar + ≥1 `widget::*` child) plus the in-flight sliver render.
fn driven_pane_harness() -> HeadlessHarness<WidgetApp> {
    let mut harness = new_pane_harness(2);
    for _ in 0..4 {
        let _ = harness.tick();
    }
    harness
}

/// Borrow the root `FrameFlameGraphPane` from a pane-root harness's live
/// arena (mirrors `p4_4_2_*`'s `with_pane`).
fn with_pane<R>(
    harness: &HeadlessHarness<WidgetApp>,
    f: impl FnOnce(&FrameFlameGraphPane) -> R,
) -> R {
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<FrameFlameGraphPane>()
        .expect("the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

/// Snapshot of the pane's painted `(SpanId, Rect)` bars (logical px) — the
/// EXACT geometry the production paint produced + the click hit-test reads.
fn painted_bars(harness: &HeadlessHarness<WidgetApp>) -> Vec<(SpanId, Rect)> {
    with_pane(harness, |p| p.painted_bars_snapshot())
        .into_iter()
        .map(|(id, rect)| {
            (
                id,
                crate::common::flame_native::committed_rect(harness, rect),
            )
        })
        .collect()
}

/// Read the pane's drill focus.
fn focused_span(harness: &HeadlessHarness<WidgetApp>) -> Option<SpanId> {
    with_pane(harness, |p| p.focused_span())
}

/// Center of a logical-pixel rect.
fn rect_center(r: Rect) -> (f32, f32) {
    (
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// Run `FrameFlameGraph::collect` over the live ring with `frame_window`
/// frames, returning the collected bars. This is the producer-fed collector
/// output (NOT synthesized records — the F10 anti-pattern).
fn collect_bars(frame_window: usize) -> Vec<FlameBar> {
    with_current_subscriber(|sub| FrameFlameGraph { frame_window }.collect(sub)).unwrap_or_default()
}

/// True iff `start`'s parent chain (over the bar set's own id→parent map)
/// terminates at a `"frame"`-named bar. Bounded against cycles.
fn bar_chain_reaches_frame(bars: &[FlameBar], start: SpanId) -> bool {
    let parent_of: HashMap<SpanId, Option<SpanId>> =
        bars.iter().map(|b| (b.id, b.parent)).collect();
    let frame_ids: Vec<SpanId> = bars
        .iter()
        .filter(|b| b.name == "frame")
        .map(|b| b.id)
        .collect();
    let mut cur = Some(start);
    let mut hops = 0;
    while let Some(id) = cur {
        if frame_ids.contains(&id) {
            return true;
        }
        if hops > 128 {
            break;
        }
        hops += 1;
        cur = parent_of.get(&id).copied().flatten();
    }
    false
}

/// The maximum parent-chain depth (hops to a local root within the bar set)
/// of any bar named `name`. `None` if no such bar exists.
fn max_depth_of_named(bars: &[FlameBar], name: &str) -> Option<usize> {
    let parent_of: HashMap<SpanId, Option<SpanId>> =
        bars.iter().map(|b| (b.id, b.parent)).collect();
    let ids: HashMap<SpanId, ()> = bars.iter().map(|b| (b.id, ())).collect();
    let depth_of = |start: SpanId| -> usize {
        let mut depth = 0usize;
        let mut cur = parent_of.get(&start).copied().flatten();
        let mut hops = 0;
        while let Some(id) = cur {
            if !ids.contains_key(&id) || hops > 128 {
                break;
            }
            depth += 1;
            hops += 1;
            cur = parent_of.get(&id).copied().flatten();
        }
        depth
    };
    bars.iter()
        .filter(|b| b.name == name)
        .map(|b| depth_of(b.id))
        .max()
}

// ════════════════════════════════════════════════════════════════════════
//  SC-1 — producer → collector, depth survives
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=ship-gate; mechanism=real_frame_drive_collect_returns_depth_ge_1_bar_with_parent_chain_to_frame via production-shape drive (HeadlessHarness::tick → WidgetApp::draw → Runtime::tick), FrameFlameGraph::collect returns a widget::paint/layout::solve bar whose parent chain reaches the frame id (depth >= 1), NOT a span firing
#[test]
fn sc1_real_frame_collect_returns_depth_stacked_bar() {
    on_main(|| {
        let mut producer = cross_pane_producer();
        // Warmup + measured ticks (first frame carries registration-time
        // side-effects per the tick_n doc comment).
        let _ = producer.tick();
        let _ = producer.tick();
        let _ = producer.tick();

        let bars = collect_bars(4);
        assert!(
            !bars.is_empty(),
            "[P4.4.6b SC-1] a real frame drive must produce ≥1 collected bar"
        );

        // A `widget::paint` (or `layout::solve`) bar whose parent chain
        // reaches the `frame` id — depth ≥ 1. This is the producer→collector
        // depth survival the renderer must stack (SC-2). Read through the
        // REAL producer-fed collector, NOT a synthesized tree.
        // P4.15.17 — the layout-phase flame bar is the ADR §(g) per-root
        // `layout::solve` span (always emitted under the frame, even on a
        // nothing-dirty skip); the retired `widget::layout` no longer appears.
        let nested = bars.iter().any(|b| {
            (b.name == "widget::paint" || b.name == "layout::solve")
                && b.parent.is_some()
                && bar_chain_reaches_frame(&bars, b.id)
        });
        assert!(
            nested,
            "[P4.4.6b SC-1] FrameFlameGraph::collect over a REAL frame must return ≥1 \
             `widget::paint`/`layout::solve` bar with a non-None parent that resolves to the \
             `frame` bar's id (depth ≥ 1 to the frame root). bars = {:?}",
            bars.iter()
                .map(|b| (b.name.clone(), b.parent.is_some()))
                .collect::<Vec<_>>()
        );

        // Stronger: the deepest widget::paint depth is ≥ 1 (a leaf widget
        // nested under frame, possibly under paint::pass — depth ≥ 1 either
        // way). This is the "parent chain length ≥ 1 to the frame root".
        let paint_depth = max_depth_of_named(&bars, "widget::paint").unwrap_or(0);
        assert!(
            paint_depth >= 1,
            "[P4.4.6b SC-1] the deepest `widget::paint` bar must nest at depth ≥ 1 under the \
             frame (it cannot be a local root). Got depth {paint_depth}."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  SC-2 — collector → renderer, depth survives into paint (PLAN §8.5 #39)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=ship-gate; mechanism=real_frame_drive_renders_depth_stacked_bars_ge_2_rows_with_proportional_widths via production-shape drive (HeadlessHarness::tick → WidgetApp::draw → Runtime::tick) painting FrameFlameGraphPane, asserts >=2 distinct painted depth ROWS on the EXACT painted_bars_detailed tree (the inner widget::* bar offset onto a DIFFERENT, CONTIGUOUS row from the frame root) AND non-zero real durations, the PLAN §8.5 #39 acceptance driven through the REAL producer, NOT a span firing. P4.7.14ab-fix LOCKSTEP: re-pointed from the gap-based `count_distinct_bar_rows` pixel detector (which collapses the classic flame's CONTIGUOUS no-gutter rows) + the icicle-locked `inner_y > frame_y` direction to the painted-tree depth-distinctness + direction-AGNOSTIC contiguity the redx W1 uses (a STRONGER rendered observable, not a weakening)
#[test]
fn sc2_painted_flame_graph_shows_two_depth_rows_real_durations() {
    on_main(|| {
        let harness = driven_pane_harness();

        // (a) RENDERED STRUCTURE: the painted bar tree carries ≥2 distinct
        // DEPTH rows for the one completed frame — the `frame` bar (depth 0)
        // on its row + at least one `widget::*` bar (depth ≥ 1) on a separate
        // row. This is the PLAN §8.5 #39 acceptance ("parent-chain
        // stacking"), driven through the REAL producer, asserted on the EXACT
        // painted-bar tree the pane recorded (`PaintedBar.depth`). NOT all
        // inner bars on the frame's row (the F10 flat-bar defect).
        //
        // **P4.7.14ab-fix — LOCKSTEP MIGRATION (single-frame classic-flame
        // model).** The prior probe used the harness `count_distinct_bar_rows`
        // pixel detector, which separates depth rows by a BACKGROUND scanline
        // gap between them. P4.7.14a's classic Brendan-Gregg flame stacks rows
        // CONTIGUOUSLY (no inter-row gutter — the card's explicit "no
        // inter-row gap" rule maximizes vertical fill), so the gap-based pixel
        // detector collapses the contiguous depth bands into ONE band and
        // under-counts (the harness pixel detector + its `>= 2` arm are
        // 20a/20b's lockstep to re-point). The genuine downstream observable
        // for "depth survives into paint" is the painted-bar tree's distinct
        // `depth` rows on the EXACT recorded rects — the SAME observable the
        // `p4_7_redx_flame_graph_classic_redesign` W1 witness asserts. This is
        // a re-point to a STRONGER rendered observable, NOT a weakening: a flat
        // one-row render still yields a single depth and fails RED.
        let painted: Vec<PaintedBar> = with_pane(&harness, |p| p.painted_bars_detailed());
        let mut painted_depths: Vec<usize> = painted
            .iter()
            .filter(|b| b.rect.size.width >= 8.0)
            .map(|b| b.depth)
            .collect();
        painted_depths.sort_unstable();
        painted_depths.dedup();
        assert!(
            painted_depths.len() >= 2,
            "[P4.4.6b SC-2 / PLAN §8.5 #39] the painted flame graph must carry ≥2 distinct \
             DEPTH rows for one frame's spans (the `frame` row + the `widget::*` row). \
             Got distinct depths {painted_depths:?}. A flat one-row-per-frame renderer (F10) \
             puts every bar on a SINGLE depth → 1; this passes only once depth survives \
             FlameBarSnapshot into paint + drives row_y. painted = {:?}",
            painted
                .iter()
                .map(|b| (b.name.clone(), b.depth))
                .collect::<Vec<_>>()
        );

        // (b) The depth ≥ 1 widget band sits on a DIFFERENT, CONTIGUOUS row
        // from the depth-0 frame band — the vertical depth offset (the stacked
        // icicle/flame, not a flat single-row render) — asserted on the EXACT
        // painted-bar tree the pane recorded (PaintedBar.depth + rect).
        //
        // **P4.7.14ab-fix — DIRECTION-AGNOSTIC (single-frame classic-flame
        // model).** The prior probe asserted `inner_y > frame_y` (inner
        // strictly BELOW frame), locked to the pre-14a icicle/timeline
        // direction (depth grows DOWNWARD). P4.7.14a's classic Brendan-Gregg
        // flame is BOTTOM-anchored — the `frame` root sits at the viz BASE and
        // its children stack ABOVE it (the flame grows UP), so a depth ≥ 1
        // inner bar's y is ABOVE (smaller than) the frame's y. We assert the
        // direction-AGNOSTIC fact (the two rows are vertically OFFSET and
        // ABUT contiguously on EITHER side), in lockstep with the already-landed
        // `p4_7_redx_flame_graph_classic_redesign` W1(c) direction-agnostic
        // contiguity fix. NOT a weakening: a flat renderer paints them on the
        // SAME y (gap 0 but no offset) and fails the offset term; a
        // non-contiguous render fails the abut term.
        let frame_bar = painted
            .iter()
            .filter(|b| b.name == "frame")
            .min_by(|a, b| a.rect.origin.y.total_cmp(&b.rect.origin.y));
        let inner_bar = painted
            .iter()
            .filter(|b| b.depth >= 1 && (b.name == "widget::paint" || b.name == "layout::solve"))
            .max_by(|a, b| a.rect.origin.y.total_cmp(&b.rect.origin.y));
        let frame_bar = frame_bar.unwrap_or_else(|| {
            panic!(
                "[P4.4.6b SC-2] the painted tree must contain a `frame` bar; painted = {:?}",
                painted
                    .iter()
                    .map(|b| (b.name.clone(), b.depth))
                    .collect::<Vec<_>>()
            )
        });
        let inner_bar = inner_bar.unwrap_or_else(|| {
            panic!(
                "[P4.4.6b SC-2] the painted tree must contain a depth ≥ 1 `widget::*` inner \
                 bar; painted = {:?}",
                painted
                    .iter()
                    .map(|b| (b.name.clone(), b.depth))
                    .collect::<Vec<_>>()
            )
        });
        let frame_top = frame_bar.rect.origin.y;
        let frame_bottom = frame_bar.rect.origin.y + frame_bar.rect.size.height;
        let inner_top = inner_bar.rect.origin.y;
        let inner_bottom = inner_bar.rect.origin.y + inner_bar.rect.size.height;
        // Vertically OFFSET (different rows — not flat).
        assert!(
            (inner_top - frame_top).abs() > 1.0,
            "[P4.4.6b SC-2] the inner `widget::*` bar (y={inner_top}) must paint on a DIFFERENT \
             row from the `frame` bar (y={frame_top}) — the vertical depth offset. A flat \
             renderer paints them on the same y."
        );
        // CONTIGUOUS — abuts the frame row on EITHER side (classic = inner
        // bottom touches frame top; icicle = inner top touches frame bottom).
        let row_h = frame_bar.rect.size.height.max(1.0);
        let abut_gap = (inner_bottom - frame_top)
            .abs()
            .min((inner_top - frame_bottom).abs());
        assert!(
            abut_gap <= 1.25 * row_h,
            "[P4.4.6b SC-2] the inner `widget::*` row must abut the `frame` row contiguously \
             (no empty gutter, either orientation). frame y=[{frame_top},{frame_bottom}], \
             inner y=[{inner_top},{inner_bottom}], min-edge gap={abut_gap}px exceeds \
             1.25×row ({}).",
            1.25 * row_h
        );

        // (c) REAL DURATIONS: the painted bar widths come from real,
        // non-zero `duration_ns` read from a real `SpanExit` — NOT a
        // synthesized constant. The completed `frame` bar must have a
        // non-zero collected duration AND paint a substantial-width rect.
        let collected = collect_bars(2);
        let frame_dur = collected
            .iter()
            .filter(|b| b.name == "frame")
            .filter_map(|b| b.duration_ns)
            .max();
        assert!(
            matches!(frame_dur, Some(d) if d > 0),
            "[P4.4.6b SC-2] the completed `frame` bar must carry a real non-zero duration_ns from \
             a real SpanExit (not a synthesized constant). Got {frame_dur:?}."
        );
        let frame_bar_width = painted
            .iter()
            .filter(|b| b.name == "frame")
            .map(|b| b.rect.size.width)
            .fold(0.0f32, f32::max);
        assert!(
            frame_bar_width > 1.0,
            "[P4.4.6b SC-2] the completed `frame` bar must paint a real (duration-proportional) \
             width, not a degenerate ~1px tick. Got width {frame_bar_width}."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  SC-3 — signals/effects as inner bars (design-invariant over P4.4.3 fork)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=ship-gate; mechanism=in_tick_signal_effect_write_renders_inner_bar_at_depth_ge_1_under_frame via production-shape drive + Seam-A in-tick MouseDown, asserts a signal::set/effect::run/derived::recompute bar reachable under the frame AND painted at depth >= 1 (rendered structure), design-invariant over P4.4.3's child-span-vs-synthetic-parenting fork, NOT a span firing
#[test]
fn sc3_signal_effect_inner_bar_reachable_and_painted_at_depth() {
    on_main(|| {
        // (a) PRODUCER + COLLECTOR: a real frame with an in-tick signal
        // write (the handler writes click_src, marking the effect dirty so
        // effect::run re-runs in-tick) surfaces signal::set AND effect::run
        // as inner bars whose parent chain reaches the frame. Read through
        // the REAL producer-fed collector — design-invariant (we assert the
        // collected/rendered RESULT, never "a span fired").
        let mut producer = cross_pane_producer();
        let _ = producer.tick(); // warmup layout so the center MouseDown hit-tests a widget
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        producer.tick_with_events(std::slice::from_ref(&ev));

        let bars = collect_bars(4);
        let inner_signal_or_effect = bars.iter().any(|b| {
            matches!(
                b.name.as_str(),
                "signal::set" | "effect::run" | "derived::recompute"
            ) && bar_chain_reaches_frame(&bars, b.id)
        });
        assert!(
            inner_signal_or_effect,
            "[P4.4.6b SC-3] an in-tick signal/effect write must surface a \
             `signal::set`/`effect::run`/`derived::recompute` bar whose parent chain reaches the \
             frame (an inner bar — ARCH §15.5 'inner bars = widgets/signals/effects'). Read \
             through the real producer-fed collector. bars = {:?}",
            bars.iter().map(|b| b.name.clone()).collect::<Vec<_>>()
        );
        // Depth ≥ 1 (it is nested, not a local root).
        let depth = ["signal::set", "effect::run", "derived::recompute"]
            .iter()
            .filter_map(|n| max_depth_of_named(&bars, n))
            .max()
            .unwrap_or(0);
        assert!(
            depth >= 1,
            "[P4.4.6b SC-3] the signal/effect inner bar must be nested at depth ≥ 1 under the \
             frame. Got depth {depth}."
        );

        // (b) RENDERED PIXELS: paint the FrameFlameGraphPane over the SAME
        // shared ring (the producer's in-tick signal/effect frame is in it),
        // and assert the pane RENDERED an inner signal/effect bar at depth ≥
        // 1 (PaintedBar tree) AND that a non-background bar fill is actually
        // drawn at its rect center. This is the rendered inner bar PIXEL,
        // invariant to which fork P4.4.3 chose.
        //
        // **P4.7.14ab-fix — LOCKSTEP MIGRATION (single-frame classic-flame
        // model).** P4.4's renderer tiled EVERY window frame, so the
        // producer's signal/effect frame painted alongside the pane's own
        // (signal-free) frames and its inner bar always rendered in the
        // DEFAULT view. P4.7.14a's classic Brendan-Gregg flame renders ONE
        // frame — the DEFAULT (Recent) selection picks the most-recent
        // COMPLETED frame, which is one of the pane harness's OWN ticks (no
        // signal/effect), so the signal/effect inner bar lives in a DIFFERENT
        // frame than the default selection. The bar genuinely exists in the
        // ring (asserted at (a)); to RENDER it we DRILL INTO (focus) the frame
        // that owns it — the production drill-in path (`drill_into` →
        // `focused_span`), which P4.7.14ab-fix made render any focused frame's
        // subtree robustly. This is a re-point of the SELECTION (the §15.5
        // "drill into that span" behavior), NOT a weakening: the assertion is
        // still that the pane RENDERS the inner signal/effect bar through the
        // real paint path, and a renderer that dropped it fails RED.
        let _ = install_devtools_with(DevToolsConfig::default());
        let mut pane = FrameFlameGraphPane::new();
        pane.frame_window = 8;
        let app =
            openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(pane)));
        let mut pane_harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = pane_harness.tick();
        let _ = pane_harness.tick();

        // Find the `frame` span that owns the signal/effect inner bar (walk
        // the collected tree's parent chain from the signal/effect bar up to
        // its frame), then drill into it so the classic flame renders THAT
        // frame's subtree.
        let owning_frame: SpanId = {
            let parent_of: HashMap<SpanId, Option<SpanId>> =
                bars.iter().map(|b| (b.id, b.parent)).collect();
            let frame_ids: Vec<SpanId> = bars
                .iter()
                .filter(|b| b.name == "frame")
                .map(|b| b.id)
                .collect();
            let chain_to_frame = |start: SpanId| -> Option<SpanId> {
                let mut cur = Some(start);
                let mut hops = 0;
                while let Some(id) = cur {
                    if frame_ids.contains(&id) {
                        return Some(id);
                    }
                    if hops > 128 {
                        break;
                    }
                    hops += 1;
                    cur = parent_of.get(&id).copied().flatten();
                }
                None
            };
            bars.iter()
                .filter(|b| {
                    matches!(
                        b.name.as_str(),
                        "signal::set" | "effect::run" | "derived::recompute"
                    )
                })
                .find_map(|b| b.parent.and_then(chain_to_frame))
                .expect(
                    "[P4.4.6b SC-3] the signal/effect bar's parent chain must reach a `frame` \
                     (asserted at (a))",
                )
        };
        with_pane(&pane_harness, |p| p.drill_into(owning_frame));
        let _ = pane_harness.tick();

        let painted: Vec<PaintedBar> = with_pane(&pane_harness, |p| p.painted_bars_detailed());
        let is_signal_effect = |b: &PaintedBar| {
            matches!(
                b.name.as_str(),
                "signal::set" | "effect::run" | "derived::recompute"
            ) && b.depth >= 1
        };
        assert!(
            painted.iter().any(is_signal_effect),
            "[P4.4.6b SC-3] the pane must RENDER an inner signal/effect bar at depth ≥ 1 \
             (drilled into the owning frame {}). painted = {:?}",
            owning_frame.as_u64(),
            painted
                .iter()
                .map(|b| (b.name.clone(), b.depth))
                .collect::<Vec<_>>()
        );
        // Sample the framebuffer at the WIDEST signal/effect inner bar's rect
        // center — must be a real bar fill, not the pane background.
        let inner = painted
            .iter()
            .filter(|b| is_signal_effect(b))
            .max_by(|a, b| {
                a.rect
                    .size
                    .width
                    .partial_cmp(&b.rect.size.width)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("≥1 inner signal/effect bar (asserted above)");
        let (cx, cy) = rect_center(crate::common::flame_native::committed_rect(
            &pane_harness,
            inner.rect,
        ));
        let sampled = sample_logical(&mut pane_harness, cx, cy);
        let distinct = sampled
            .iter()
            .zip(PANE_FALLBACK_BG.iter())
            .any(|(a, b)| a.abs_diff(*b) > BG_TOLERANCE);
        assert!(
            distinct,
            "[P4.4.6b SC-3 pixel] the inner `{}` bar's center pixel ({cx:.1},{cy:.1}) must be a \
             real bar fill, distinct from the pane background {PANE_FALLBACK_BG:?}; sampled \
             {sampled:?}. A background sample means no inner bar was drawn (the F10 empty-pane \
             regression).",
            inner.name
        );
    });
}

/// Sample the framebuffer at a LOGICAL coordinate (scale-aware).
fn sample_logical(h: &mut HeadlessHarness<WidgetApp>, x_logical: f32, y_logical: f32) -> [u8; 4] {
    let (pw, ph) = h.physical_size();
    let sf = (pw as f32) / h.size().width.max(1.0);
    let px = ((x_logical * sf).round() as u32).min(pw.saturating_sub(1));
    let py = ((y_logical * sf).round() as u32).min(ph.saturating_sub(1));
    let rgba = h.framebuffer_rgba();
    let row_bytes = (pw as usize) * 4;
    let off = (py as usize) * row_bytes + (px as usize) * 4;
    [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]
}

// ════════════════════════════════════════════════════════════════════════
//  SC-4 — §15.3 field-keys survive into the rendered bar tree
// ════════════════════════════════════════════════════════════════════════
//
// DOCUMENTED DEVIATION (see impl doc § SC-4): the card's SC-4 asserts the
// `type_name` field "appears in rendered per-bar labels (P4.4.1/4.4.6 add
// per-bar text; today only a header is drawn)". P4.4.1/4.4.6 did NOT add
// per-bar text labels — the renderer paints bar RECTS + the header + back
// chip only (verified `flame_graph.rs` paint body: no per-bar
// `draw_paragraph`). The card itself flags SC-4 as conditional on that
// per-bar-label delivery ("This requires P4.4.1/4.4.6 to draw per-bar
// labels") and Out-of-scope says an under-delivered prior card is a bug
// report, not a fix here. The STRONGEST AVAILABLE witness that the §15.3
// `type_name` key survives the producer → ring → collect → paint chain (and
// is NOT the stale `widget_id` key) is: the `widget::paint` bar the pane
// actually RENDERED (PaintedBar, the depth-resolved painted tree) is
// re-looked-up by its SpanId in the live ring and carries the §15.3
// `type_name` (str) + `widget` (u64) fields — NOT the stale `widget_id`.
// This keys the field-survival to the SAME painted bar id SC-2's pixel
// witness drove, so it is a rendered-structure witness (not a ring-only
// read): if the rename regressed or the painted bar were a phantom, this
// fails RED.

// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=ship-gate; mechanism=type_name_field_key_survives_into_rendered_widget_paint_bar via production-shape real-frame drive, the RENDERED widget::paint bar (PaintedBar tree) re-looked-up by SpanId in the live ring carries the §15.3 type_name str + widget u64 (NOT the stale widget_id key), NOT a span firing. DEVIATION: per-bar text labels were not delivered by P4.4.1/4.4.6 so the field-survival is asserted on the rendered bar STRUCTURE keyed off the painted SpanId, the strongest available rendered witness (see impl doc § SC-4)
#[test]
fn sc4_type_name_field_key_survives_into_rendered_bar() {
    on_main(|| {
        // Drive a real frame whose widget::paint spans carry the §15.3
        // reconciled keys, then paint the pane over that ring and read the
        // RENDERED widget::paint bars (the depth-resolved painted tree).
        let _ = install_devtools_with(DevToolsConfig::default());
        let mut producer = cross_pane_producer();
        let _ = producer.tick();
        let _ = producer.tick();
        let _ = producer.tick();

        let mut pane = FrameFlameGraphPane::new();
        pane.frame_window = 8;
        let app =
            openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(pane)));
        let mut pane_harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = pane_harness.tick();
        let _ = pane_harness.tick();

        // The RENDERED widget::paint bars — the EXACT bars the paint pass
        // laid out (PaintedBar carries the real span id).
        let painted: Vec<PaintedBar> = with_pane(&pane_harness, |p| p.painted_bars_detailed());
        let painted_paint_ids: Vec<SpanId> = painted
            .iter()
            .filter(|b| b.name == "widget::paint")
            .map(|b| b.id)
            .collect();
        assert!(
            !painted_paint_ids.is_empty(),
            "[P4.4.6b SC-4] the pane must RENDER ≥1 `widget::paint` bar to assert the field-key \
             survived into the rendered tree. painted = {:?}",
            painted
                .iter()
                .map(|b| (b.name.clone(), b.depth))
                .collect::<Vec<_>>()
        );

        // Re-look-up each rendered widget::paint bar by its SpanId in the
        // live ring and confirm the §15.3 `type_name` (str) + `widget` (u64)
        // survived — and the stale `widget_id` key is GONE from the SPAN.
        let (type_name_present, widget_present, stale_widget_id_present) =
            with_current_subscriber(|sub| {
                let mut has_type_name = false;
                let mut has_widget = false;
                let mut has_widget_id = false;
                for sid in &painted_paint_ids {
                    for r in sub.records().filter(|r| {
                        r.kind == TraceKind::SpanEnter
                            && r.name == "widget::paint"
                            && r.id == Some(*sid)
                    }) {
                        for (k, v) in &r.fields {
                            match k.as_str() {
                                "type_name" => {
                                    if let OwnedFieldValue::Str(s) = v {
                                        if !s.is_empty() {
                                            has_type_name = true;
                                        }
                                    }
                                }
                                "widget" => {
                                    if matches!(v, OwnedFieldValue::U64(_)) {
                                        has_widget = true;
                                    }
                                }
                                "widget_id" => has_widget_id = true,
                                _ => {}
                            }
                        }
                    }
                }
                (has_type_name, has_widget, has_widget_id)
            })
            .unwrap_or((false, false, false));

        assert!(
            type_name_present,
            "[P4.4.6b SC-4] a RENDERED `widget::paint` bar (keyed off its painted SpanId) must \
             carry the §15.3 `type_name` (str) field surviving the producer → ring → collect → \
             paint chain. If absent: the P4.4.5 rename regressed or the painted bar's id does not \
             resolve to a real `widget::paint` span."
        );
        assert!(
            widget_present,
            "[P4.4.6b SC-4] a RENDERED `widget::paint` bar must carry the §15.3 `widget` (u64) \
             field (the reconciled key, ARCHITECTURE.md:5920)."
        );
        assert!(
            !stale_widget_id_present,
            "[P4.4.6b SC-4] the RENDERED `widget::paint` SPAN must NOT carry the STALE `widget_id` \
             key — P4.4.5 moved the SPAN to `widget`+`type_name` (only the widget::paint EVENT \
             keeps `widget_id`). A `widget_id` on the SPAN means the rename regressed."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  SC-5 — conditional reference line (over-budget + under-budget arms)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=ship-gate; mechanism=conditional_reference_line_present_over_budget_absent_under_budget via production-shape drive + Seam-B deterministic frame-duration injection, asserts a vertical line at the budget x in theme-error color is PRESENT for an injected >16.6ms frame AND ABSENT for an injected <16.6ms set (both arms, the two-sided gate), NOT a span firing
#[test]
fn sc5_conditional_reference_line_both_arms() {
    on_main(|| {
        // P4.7.13b — on the horizontal flame-chart geometry the 16.6ms
        // reference line is drawn at EACH frame's OWN budget boundary
        // (`frame_origin_x + 16.6ms·scale_x`), no longer a window-wide constant
        // column. So `reference_line_x_logical()` is read from the SAME
        // (painted) harness whose budget column we sample — per-arm, AFTER the
        // over/under-budget frame paints — not from a separate empty harness
        // (the pre-P4.7.13b shape, when the column was geometry-only).

        // OVER-budget arm: inject 25ms (> 16.6ms FRAME_BUDGET_NS) via Seam B
        // (overrides the REAL frame's SpanExit duration in the live ring, so
        // the value flows through FrameFlameGraph::collect + the gate on the
        // REAL paint path — NOT a collector synthesis). The reference line
        // must be PRESENT at the budget x.
        {
            let mut harness = new_pane_harness(2);
            let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            let injected = harness.tick_with_budget_duration(std::time::Duration::from_millis(25));
            assert!(
                injected.is_some(),
                "[P4.4.6b SC-5] over-budget arm: a real `frame` span must exist to inject into"
            );
            common::flame_witness::draw_inspector_frame(&mut harness);

            // The budget boundary for THIS over-budget frame (P4.7.13b per-frame
            // geometry, read from its painted bar).
            let ref_x = harness.reference_line_x_logical();
            let line = harness.vertical_line_present_at(ref_x);
            assert!(
                line.is_some(),
                "[P4.4.6b SC-5 over-budget] with a `frame` over budget (25ms > 16.6ms) the \
                 reference line MUST paint at the budget x. Sampled {line:?}."
            );
            // It is red (theme.error is the over-budget red — light/dark both
            // red-dominant). The harness's near-red detector already gated
            // present/absent; assert the sampled core is red-dominant.
            let px = line.expect("present");
            let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
            assert!(
                r >= 0x80 && r - g.max(b) >= 0x40,
                "[P4.4.6b SC-5 over-budget] the reference line color ({px:?}) must be the \
                 red-dominant theme.error over-budget red (not a stray bar fill)."
            );
        }

        // UNDER-budget arm: inject 5ms (< 16.6ms). The reference line must be
        // ABSENT (zero red pixels at the budget column). This is the
        // discriminating arm — the F5 defect was "always drawn"; a single
        // present-arm assertion would not catch a regression to unconditional.
        {
            let mut harness = new_pane_harness(4);
            let stalled = common::flame_witness::stall_next_frame();
            let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            assert!(
                stalled.load(std::sync::atomic::Ordering::SeqCst),
                "the 20 ms host stall must execute inside a non-last frame"
            );
            let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            let injected = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            assert!(
                injected.is_some(),
                "[P4.4.6b SC-5] under-budget arm: a real `frame` span must exist"
            );
            common::flame_witness::draw_inspector_frame(&mut harness);

            // The budget boundary for THIS under-budget frame (the line is
            // ABSENT — under budget — but the boundary column is well-defined
            // and is where the absence is asserted; P4.7.13b per-frame geometry).
            let ref_x = harness.reference_line_x_logical();
            let line = harness.vertical_line_present_at(ref_x);
            assert!(
                line.is_none(),
                "[P4.4.6b SC-5 under-budget] with NO `frame` over budget (5ms < 16.6ms) the \
                 reference line must be ABSENT — the budget column must carry ZERO red pixels. \
                 Sampled {line:?}. (The discriminating arm: a regression to the unconditional \
                 line fires RED here.)"
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
//  SC-6 — drill-in filters to a real span subtree
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=ship-gate; mechanism=drill_in_on_real_inner_bar_filters_rendered_set_to_focused_subtree via production-shape drive + dispatched MouseDown at a computed inner-bar rect center + re-paint, asserts the post-click painted set is the clicked span's subtree (clicked span is the new root, strictly fewer-or-equal bars), NOT a span firing
#[test]
fn sc6_drill_in_filters_to_focused_subtree() {
    on_main(|| {
        let mut harness = driven_pane_harness();
        common::flame_witness::draw_inspector_frame(&mut harness);

        // Full-window baseline.
        let full_bars = painted_bars(&harness);
        let full_count = full_bars.len();
        assert!(
            full_count >= 2,
            "[P4.4.6b SC-6] baseline: the full-window paint must carry ≥2 bars (a `frame` + ≥1 \
             child) so drilling can narrow it. Got {full_count}."
        );
        assert_eq!(
            focused_span(&harness),
            None,
            "[P4.4.6b SC-6] pre-click focus must be None"
        );

        // Click the INNERMOST (deepest) painted bar — the last in paint
        // order — at its computed rect center (read from the harness's
        // structure surface, NOT a re-derived coordinate, per Risk R3).
        let (inner_id, inner_rect) =
            common::flame_native::drillable_inner_bar(&harness, &full_bars);
        let (cx, cy) = rect_center(inner_rect);
        let result = harness.dispatch_event(&{
            let __w606_input_0 = cx;
            let __w606_input_1 = cy;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            result,
            EventResult::Handled,
            "[P4.4.6b SC-6] a MouseDown inside a painted inner bar (center {cx:.1},{cy:.1}) must \
             be Handled — the flame-body click drills in (was Ignored pre-P4.4.2). Got {result:?}."
        );
        assert_eq!(
            focused_span(&harness),
            Some(inner_id),
            "[P4.4.6b SC-6] after the click the focus must be the CLICKED bar's SpanId (the \
             clicked span becomes the new root)."
        );

        // Re-paint with the filter applied.
        let _ = harness.tick();

        let drilled = painted_bars(&harness);
        let drilled_count = drilled.len();
        // The post-click painted set is the focused span's subtree only —
        // strictly fewer (or equal) bars than the full window, asserted at
        // the RENDERED layer. Drilling into a leaf widget::* (no children)
        // yields exactly 1 bar.
        assert!(
            drilled_count <= full_count,
            "[P4.4.6b SC-6] drilled-in painted-bar count ({drilled_count}) must be ≤ the \
             full-window count ({full_count}) — the rendered set is the focused subtree only."
        );
        assert!(
            drilled.iter().any(|(id, _)| *id == inner_id),
            "[P4.4.6b SC-6] the drilled-in paint must include the focused span's own bar \
             (it is the new root row). painted ids = {:?}",
            drilled
                .iter()
                .map(|(id, _)| id.as_u64())
                .collect::<Vec<_>>()
        );
        assert!(
            drilled_count < full_count || drilled_count == 1,
            "[P4.4.6b SC-6] drilling into an inner leaf bar must STRICTLY narrow the rendered set \
             (drilled={drilled_count} vs full={full_count}); a single-bar drilled view is the \
             expected leaf case (the clicked span is the new root with no children)."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  SC-7 — cross-pane coherence (one drive, five panes, one ring)
// ════════════════════════════════════════════════════════════════════════
//
// The §15.1 invariant: "every view is a different rendering of that one
// stream." ONE real-frame drive (with the MouseDown queued in-tick via Seam
// A so the click signal::set lands under the frame, AND the root writing
// dirty_src during paint so that signal::set lands under the frame's
// widget::paint span (ADR §(g): the layout-body write no longer fires — the
// connected solve does not invoke `Renderable::layout`)) populates all five
// panes' queries from
// the SAME ring. The four WITHIN-frame queries are mutually consistent keyed
// off the SAME frame span ids; the Hit-Test arm is asserted INDEPENDENTLY
// (its dispatch chain is a separate span tree, parentless w.r.t. the frame
// in true production).

// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=ship-gate; mechanism=one_real_frame_drive_populates_all_five_panes_coherently_from_one_ring via production-shape drive + Seam-A in-tick MouseDown, the four within-frame queries (FrameFlameGraph::collect, DirtyDiff::attributions, walk_ancestors repaint chain, SignalGraph::writes) are non-empty AND span-id-consistent keyed off the SAME frame ids, and HitTestPane/HitTestReplay::dispatches is non-empty + internally consistent (separate span tree), the §15.1 one-stream invariant, NOT a span firing
#[test]
fn sc7_one_drive_populates_all_five_panes_coherently() {
    on_main(|| {
        let mut producer = cross_pane_producer();
        // Warmup so the root lays out (the center MouseDown hit-tests to a
        // widget → non-empty target path → event::dispatch fires in-tick).
        let _ = producer.tick();

        // Dispatch DELTA scope (Risk R4 / process-global ring): capture the
        // hit-test dispatch count BEFORE the drive so we attribute the new
        // dispatch to THIS test's MouseDown, not a prior test's residue.
        let dispatches_before =
            with_current_subscriber(|sub| HitTestReplay::default().dispatches(sub).len())
                .unwrap_or(0);

        // THE ONE DRIVE: a MouseDown queued into the event vec passed to
        // Runtime::tick (Seam A's in-tick step-1 drain), so the click
        // signal::set + the event::dispatch chain land UNDER this frame, and
        // the root's paint dirty_src write lands under its `widget::paint`
        // span (also under this frame; ADR §(g): the layout-body write no
        // longer fires under the connected solve).
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        producer.tick_with_events(std::slice::from_ref(&ev));

        // Identify THIS drive's most-recent frame id (the within-frame key).
        let frame_snapshot = RingSnapshot::take().expect("subscriber installed");
        let frame_id = frame_snapshot
            .most_recent_frame_id
            .expect("[P4.4.6b SC-7] the drive must have opened a `frame` span");

        // ── Within-frame subgraph (keyed off the SAME frame id) ──

        // (1) Frame Flame Graph — collect returns the frame + nested bars.
        let bars = collect_bars(4);
        let frame_bar_present = bars.iter().any(|b| b.name == "frame" && b.id == frame_id);
        assert!(
            frame_bar_present,
            "[P4.4.6b SC-7 / FrameFlameGraph] collect must return the SAME frame span this drive \
             opened (id={}). bars = {:?}",
            frame_id.as_u64(),
            bars.iter()
                .map(|b| (b.name.clone(), b.id.as_u64()))
                .collect::<Vec<_>>()
        );
        // P4.15.17 — the layout-phase flame bars are the ADR §(g) per-root
        // `layout::solve` (always present) + per-node `layout::commit` (cold
        // frame) spans; the retired `widget::layout` no longer appears.
        let nested_under_this_frame = bars.iter().any(|b| {
            (b.name == "widget::paint" || b.name == "layout::solve" || b.name == "layout::commit")
                && bar_chain_reaches_frame_id(&bars, b.id, frame_id)
        });
        assert!(
            nested_under_this_frame,
            "[P4.4.6b SC-7 / FrameFlameGraph] ≥1 widget bar must nest under THIS frame's id."
        );

        // (2) Dirty Diff — ≥1 paint/commit attributed to the in-frame
        // signal::set. The root writes dirty_src DURING paint, so the
        // signal::set parent IS the `widget::paint` span under the
        // frame → an attribution surfaces (ADR §(g): the layout attribution
        // span is the per-node `layout::commit`).
        let attrs = with_current_subscriber(|sub| DirtyDiff.attributions(sub)).unwrap_or_default();
        // P4.15.17 — the layout-phase attribution span is the ADR §(g) per-node
        // `layout::commit` (the attribution collector's layout successor to the
        // retired `widget::layout`).
        assert!(
            attrs
                .iter()
                .any(|a| a.name == "widget::paint" || a.name == "layout::commit"),
            "[P4.4.6b SC-7 / DirtyDiff] attributions over the one drive must return ≥1 \
             widget::paint/layout::commit attributed to an in-frame signal::set (the root writes \
             the dirty-source signal during its layout/paint bodies, so the set's parent is the \
             paint/commit span under the frame). Got {} attributions.",
            attrs.len()
        );
        // CROSS-CONSISTENCY: the attributed paint/layout span ids are the
        // SAME ids the flame graph collected under THIS frame.
        let collected_widget_ids: Vec<SpanId> = bars
            .iter()
            .filter(|b| b.name == "widget::paint" || b.name == "layout::commit")
            .map(|b| b.id)
            .collect();
        let attr_under_frame = attrs.iter().any(|a| {
            (a.name == "widget::paint" || a.name == "layout::commit")
                && collected_widget_ids.contains(&a.id)
                && bar_chain_reaches_frame_id(&bars, a.id, frame_id)
        });
        assert!(
            attr_under_frame,
            "[P4.4.6b SC-7 / cross-consistency] a DirtyDiff-attributed paint/layout span id must \
             be the SAME id the flame graph collected under THIS frame (the two panes are renders \
             of the one ring keyed off the same span ids)."
        );

        // (3) Repaint Chain — the most-recent paint span's chain reaches a
        // cascade root (a signal::set-bearing ancestor / effect::run /
        // event::dispatch) per §15.5 / CRATES.md:323 #3 causality.
        let (target, chain): (Option<SpanId>, Vec<ChainAncestor>) =
            with_current_subscriber(|sub| {
                let t = DirtyDiff.most_recent_paint_span(sub);
                let c = t
                    .map(|t| DirtyDiff.walk_ancestors(sub, t))
                    .unwrap_or_default();
                (t, c)
            })
            .unwrap_or((None, Vec::new()));
        assert!(
            target.is_some(),
            "[P4.4.6b SC-7 / RepaintChain] most_recent_paint_span must be Some over the drive."
        );
        assert!(
            chain.len() >= 2,
            "[P4.4.6b SC-7 / RepaintChain] walk_ancestors must return ≥2 rows (the paint span + \
             its paint::pass/frame ancestry). Got {} rows: {:?}",
            chain.len(),
            chain.iter().map(|a| a.name.clone()).collect::<Vec<_>>()
        );
        assert!(
            chain.iter().any(|a| a.signal_id.is_some()
                || a.name == "effect::run"
                || a.name == "event::dispatch"),
            "[P4.4.6b SC-7 / RepaintChain] the chain must reach a non-`frame` cascade root per \
             §15.5: a row with signal_id.is_some() OR named effect::run/event::dispatch. \
             chain = {:?}",
            chain
                .iter()
                .map(|a| (a.name.clone(), a.signal_id))
                .collect::<Vec<_>>()
        );
        // CROSS-CONSISTENCY: the chain terminates at THIS frame (the
        // repaint-chain walk and the flame graph share the frame id).
        assert!(
            chain.iter().any(|a| a.id == frame_id),
            "[P4.4.6b SC-7 / cross-consistency] the repaint chain from the most-recent paint span \
             must reach THIS frame's id ({}) — the chain the flame graph stacked. chain ids = {:?}",
            frame_id.as_u64(),
            chain.iter().map(|a| a.id.as_u64()).collect::<Vec<_>>()
        );

        // (4) Signal Backtrace — the in-frame signal::set write with its
        // wall_time_ns + real parent. Use SignalGraph::writes (panes.rs:245)
        // for the §15.5 "recent writes" view; assert a write whose parent is
        // on THIS frame's chain.
        let writes = with_current_subscriber(|sub| SignalGraph.writes(sub)).unwrap_or_default();
        assert!(
            !writes.is_empty(),
            "[P4.4.6b SC-7 / SignalGraph] writes must return ≥1 signal::set write from the drive."
        );
        let write_under_frame = writes.iter().any(|w| {
            w.wall_time_ns > 0
                && w.parent
                    .map(|p| bar_chain_reaches_frame_id_via_ring(p, frame_id))
                    .unwrap_or(false)
        });
        assert!(
            write_under_frame,
            "[P4.4.6b SC-7 / SignalGraph] ≥1 signal::set write must carry a non-zero wall_time_ns \
             AND a real parent span whose chain reaches THIS frame's id — the same frame the four \
             other within-frame panes key off."
        );
        // Cross-check the per-signal SignalBacktrace view agrees (same write
        // surfaces in the per-signal backtrace).
        let any_signal_id = writes.first().map(|w| w.signal_id).expect("≥1 write");
        let bt_entries = with_current_subscriber(|sub| {
            SignalBacktrace {
                signal_id: any_signal_id,
            }
            .entries(sub)
        })
        .unwrap_or_default();
        assert!(
            !bt_entries.is_empty(),
            "[P4.4.6b SC-7 / SignalBacktrace] the per-signal backtrace for a written signal \
             (id={any_signal_id}) must be non-empty — the same write SignalGraph reported."
        );

        // ── Dispatch subgraph (INDEPENDENT — separate span tree) ──

        // (5) Hit-Test Replay — the dispatched pointer event with a
        // widget::handle propagation path. Asserted as its own non-empty,
        // internally-consistent result, NOT keyed off the frame's span ids.
        let dispatches: Vec<PointerDispatch> =
            with_current_subscriber(|sub| HitTestReplay::default().dispatches(sub))
                .unwrap_or_default();
        assert!(
            dispatches.len() > dispatches_before,
            "[P4.4.6b SC-7 / HitTestReplay] dispatches must return MORE after the drive than \
             before ({dispatches_before} -> {}). The production event::dispatch SpanEnter must \
             light up the query (the §2.D Blocker-2 kind-agnostic filter, P4.4.6).",
            dispatches.len()
        );
        let d = dispatches.last().expect("≥1 dispatch (asserted above)");
        let kind = d.kind.as_deref().unwrap_or("");
        assert!(
            kind.contains("mouse") || kind.contains("pointer"),
            "[P4.4.6b SC-7 / HitTestReplay] the dispatch kind must be a pointer-family kind; got \
             {kind:?}."
        );
        assert!(
            !d.propagation_path.is_empty(),
            "[P4.4.6b SC-7 / HitTestReplay] the propagation_path must contain ≥1 widget::handle \
             span (the production span is a DESCENDANT of the event::dispatch SPAN). Empty path."
        );
        // INTERNALLY-CONSISTENT (Risk R4): ≥1 span on the propagation path,
        // re-looked-up by SpanId in the ring, carries the §15.3 `widget`
        // (u64) field — proving the PRODUCTION widget::handle span (not the
        // harness window_id shim) populated the path. Seam A avoids the shim
        // entirely; this discrimination is the seam contract regardless.
        let path = d.propagation_path.clone();
        let path_has_widget_field = with_current_subscriber(|sub| {
            path.iter().any(|sid| {
                sub.records()
                    .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::handle")
                    .filter(|r| r.id == Some(*sid))
                    .any(|r| r.fields.iter().any(|(k, _)| k == "widget"))
            })
        })
        .unwrap_or(false);
        assert!(
            path_has_widget_field,
            "[P4.4.6b SC-7 / HitTestReplay] ≥1 span on the propagation path, re-looked-up by its \
             SpanId, must carry the §15.3 `widget` (u64) field — proving the PRODUCTION \
             widget::handle span populated the path, not the harness window_id shim (Risk R4)."
        );
    });
}

/// True iff `start`'s parent chain (over `bars`' own id→parent map)
/// terminates at the specific `frame_id`. Bounded against cycles.
fn bar_chain_reaches_frame_id(bars: &[FlameBar], start: SpanId, frame_id: SpanId) -> bool {
    let parent_of: HashMap<SpanId, Option<SpanId>> =
        bars.iter().map(|b| (b.id, b.parent)).collect();
    let mut cur = Some(start);
    let mut hops = 0;
    while let Some(id) = cur {
        if id == frame_id {
            return true;
        }
        if hops > 128 {
            break;
        }
        hops += 1;
        cur = parent_of.get(&id).copied().flatten();
    }
    false
}

/// True iff `start`'s parent chain — reconstructed from the LIVE ring's
/// SpanEnter records — terminates at `frame_id`. Used for the SignalGraph
/// write parent (a `signal::set` event's parent is a SPAN id in the ring,
/// not necessarily a collected flame bar id).
fn bar_chain_reaches_frame_id_via_ring(start: SpanId, frame_id: SpanId) -> bool {
    let parents: HashMap<SpanId, Option<SpanId>> = with_current_subscriber(|sub| {
        sub.records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .filter_map(|r| r.id.map(|id| (id, r.parent)))
            .collect()
    })
    .unwrap_or_default();
    let mut cur = Some(start);
    let mut hops = 0;
    while let Some(id) = cur {
        if id == frame_id {
            return true;
        }
        if hops > 128 {
            break;
        }
        hops += 1;
        cur = parents.get(&id).copied().flatten();
    }
    false
}
