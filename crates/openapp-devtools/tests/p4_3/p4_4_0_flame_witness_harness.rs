//! **P4.4.0 — Production-shape pixel/structure-witness harness self-tests.**
//!
//! These tests ARE the pixel-witness BINDING infrastructure (INDEX
//! §"Test doctrine — pixel-witness BINDING"). Each one (a) drives a
//! PRODUCTION-SHAPE frame (`install_devtools` → `WidgetApp::draw` →
//! `Runtime::tick`, never `open_secondary_window`) and (b) asserts on
//! RENDERED STRUCTURE / pixels or on live-ring contents — never on
//! "whether a span fired" as the terminal claim.
//!
//! They prove the harness in `tests/common/flame_witness.rs` works at
//! HEAD (broken renderer) and that its structure helpers DISCRIMINATE
//! (flat vs stacked). The depth-row witness's `== 1` assertion is the
//! exact value **P4.4.1 inverts to `>= 2`** once depth-stacking lands.
//!
//! Closes F10.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{
    self, new_pane_harness, new_producer_harness, FlameWitnessHarness, RingSnapshot,
};
use common::on_main;

use openapp_devtools::FrameFlameGraphPane;
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;

// ─── P4.7.20a — painted-rect depth-row accessor ──────────────────────────
//
// The P4.7.14a classic single-frame flame stacks its depth rows CONTIGUOUSLY
// (no inter-row gap), so the gap-separated pixel `count_distinct_bar_rows`
// helper collapses the wide depth-0/1/2 rows into ONE Y-band and now returns
// 1. The band-aid-immune depth observable is the pane's EXACT painted-rect
// `depth` field (`painted_bars_detailed`) — the same single source of truth
// the click hit-test resolves against and the `p4_4_1` / `p4_7_redx` flame
// witnesses read. These helpers count DISTINCT painted depth rows over the
// wide bars (skipping the degenerate in-flight / MIN_TICK slivers), the
// painted-rect equivalent of the old pixel band count.

/// Reach the `FrameFlameGraphPane` App root through the harness's runtime
/// arena and run `f` against it (the arena-downcast surface every flame
/// witness uses). The pane-render harness mounts the pane AS the App root
/// (`new_pane_harness`), so the `MAIN` runtime root downcasts to it.
fn with_pane<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&FrameFlameGraphPane) -> R) -> R {
    let runtime = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<FrameFlameGraphPane>()
        .expect("[P4.4.0] the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

/// Count of DISTINCT painted depth rows among the WIDE bars of the rendered
/// classic flame, read from the EXACT painted rects (`painted_bars_detailed`).
/// Skips degenerate sub-pixel slivers (`width < 8.0` — the in-flight `frame`
/// marker + the MIN_TICK-floored inner ticks) so the count is over real depth
/// rows — the painted-rect form of the old pixel `MIN_BAR_RUN_PX` width filter.
fn wide_depth_rows(h: &HeadlessHarness<WidgetApp>) -> usize {
    with_pane(h, |p| {
        let mut depths: Vec<usize> = p
            .painted_bars_detailed()
            .iter()
            .filter(|b| b.rect.size.width >= 8.0 && b.rect.size.height >= 2.0)
            .map(|b| b.depth)
            .collect();
        depths.sort_unstable();
        depths.dedup();
        depths.len()
    })
}

// ─── Test 1 — Producer half (ring witness, production-shape) ─────────────

// SEAM-TEST-TAXONOMY: cell=p4.4.0-harness; kind=structure-witness; mechanism=production-shape WidgetApp::draw → Runtime::tick drives real `frame` spans + `widget::paint` descendants into the live shared DevToolsSubscriber ring. Delta-shape counted (AC 6). This is the producer-side input the rendered witnesses consume — NOT a terminal mechanism-witness.
#[test]
fn harness_drives_real_frame_spans_into_live_ring() {
    on_main(|| {
        let mut harness = new_producer_harness();
        let _ = harness.tick(); // warmup — first-frame one-time spans

        let before = RingSnapshot::take().expect("subscriber installed");
        const TICKS: usize = 5;
        for _ in 0..TICKS {
            let _ = harness.tick();
        }
        let after = RingSnapshot::take().expect("subscriber installed");

        let delta = after.frame_enter_delta(&before);
        assert!(
            delta >= TICKS,
            "[P4.4.0 producer-half] expected ≥ {TICKS} `frame` SpanEnter records driven by \
             {TICKS} production-shape WidgetApp::draw cycles; got delta={delta}. \
             (delta-shape per ap15_…:451-454 — stable against the process-global ring)"
        );

        // Most-recent frame must have ≥1 `widget::paint` descendant — the
        // depth that the renderer must stack (F1/F2 already true at HEAD).
        assert!(
            after.most_recent_frame_has_descendant_named("widget::paint"),
            "[P4.4.0 producer-half] the most-recent `frame` span must have ≥1 `widget::paint` \
             descendant by parent-chain walk (the inner-bar input the renderer flattens). \
             This is the producing-root determinism guarantee (Risk 6)."
        );
    });
}

// ─── Test 2 — Rendered-data half (pixel/structure witness) ───────────────

// SEAM-TEST-TAXONOMY: cell=p4.4.0-harness; kind=pixel-witness; mechanism=drive frames then paint FrameFlameGraphPane through Runtime::tick (pane-as-root, NOT a hand-built PaintCtx); assert the viz region has data-bearing bar fill pixels, NOT only the "(no frames captured yet)" hint. This is the witness v23_p4_27b should have been. GREEN at HEAD iff the install_devtools shared-ring wiring is correct (catches the install_subscriber pitfall, Risk 2).
#[test]
fn harness_renders_data_bearing_bars_not_empty_hint() {
    on_main(|| {
        // Pane-as-root mount (4a). frame_window=2 so the pane reads the
        // most-recent COMPLETED frame (wide bars) on the painting tick, in
        // addition to its own in-flight frame (a 1px sliver). Drive ≥3
        // ticks so a completed prior frame exists when the last tick paints.
        let mut harness = new_pane_harness(2);
        for _ in 0..4 {
            let _ = harness.tick();
        }

        let non_bg = harness.non_background_pixels_in_viz();
        assert!(
            non_bg > 500,
            "[P4.4.0 rendered-data] the pane bar sub-region (viz minus the reference-line band) \
             must carry data-bearing bar fill — got only {non_bg} non-background pixels. A real \
             ~15ms frame bar spans ~600px × ROW_HEIGHT ≫ 500. A low count means the pane read an \
             empty ring (rendered the '(no frames captured yet)' hint, which draws NEITHER bars \
             NOR the reference line) → the install_subscriber-vs-install_devtools wrong-ring trap \
             (Risk 2)."
        );

        // The bar fill must occupy a real rect (left edge near the viz
        // origin, substantial width) — rect-geometry sanity.
        let bounds = harness
            .bar_fill_bounds()
            .expect("[P4.4.0 rendered-data] bar fill bounds must exist when bars render");
        let (bx0, _by0, bx1, _by1) = bounds;
        assert!(
            bx1 > bx0 + 100,
            "[P4.4.0 rendered-data] the completed frame's bar fill must have substantial width \
             (a ~15ms frame bar spans ~600px); got x0={bx0} x1={bx1}"
        );
    });
}

// ─── Test 3 — Structure-depth witness (the F10-closing primitive) ────────

// SEAM-TEST-TAXONOMY: cell=p4.4.0-harness; kind=structure-witness; mechanism=frame_window=2 produce-then-paint; wide_depth_rows measures the DEPTH axis of one completed frame from the EXACT painted rects (painted_bars_detailed). The classic single-frame flame stacks ≥2 depth rows (frame root + descendants). P4.7.20a migration: read the painted-rect `depth` field (the contiguous classic-flame rows defeat the gap-separated pixel band count). Because the rendered set is one selected frame's subtree, the count measures depth, not how many frames are in the ring.
#[test]
fn harness_count_distinct_bar_rows_is_at_least_two_after_depth_stack() {
    on_main(|| {
        // frame_window=2 + produce-then-paint: the pane reads the
        // most-recent COMPLETED frame (wide bars) which the harness itself
        // just produced (determinism per the card's Step-4 note), plus its
        // own in-flight frame (a sliver the width filter discards). So the
        // depth count measures the DEPTH axis of ONE real completed frame —
        // NOT the frame axis across frames.
        let harness = {
            let mut h = new_pane_harness(2);
            for _ in 0..4 {
                let _ = h.tick();
            }
            h
        };

        // P4.7.20a migration: read the EXACT painted-rect depth rows. The
        // classic flame lays the completed frame's `frame` root (depth 0) on
        // one row and its `*::pass` / `widget::*` descendants (depth ≥1) on
        // rows ABOVE it (the flame grows UP), CONTIGUOUSLY — so the painted
        // `depth` field yields ≥2 distinct depth rows. (The old pixel
        // `count_distinct_bar_rows` returns 1 because the contiguous rows merge
        // with no background gutter to separate them.)
        let rows = wide_depth_rows(&harness);
        assert!(
            rows >= 2,
            "[P4.4.1 structure-depth — F3 CLOSED] the classic single-frame flame puts the \
             completed frame's `frame` bar (depth 0) on one row and its `layout::solve` / \
             `widget::paint` / `*::pass` descendants (depth ≥1) on rows above it \
             (`compute_classic_flame_layout` bottom-anchored icicle), so the painted-rect depth \
             measurement yields ≥2 DEPTH-rows. Got {rows}. Read from the EXACT painted rects \
             (`painted_bars_detailed`) — the band-aid-immune source of truth, robust to the \
             contiguous classic-flame rows that defeat the gap-separated pixel band count."
        );
    });
}

// ─── Test 4 — Seam A: in-tick event drive lands under the live frame ─────

// SEAM-TEST-TAXONOMY: cell=p4.4.0-harness; kind=structure-witness; mechanism=tick_with_events drives a MouseDown through the step-1 drain (runtime.rs:6313) inside the open `frame` span; assert the resulting PRODUCTION `event::dispatch` SpanEnter (dispatch.rs:135 — NOT the harness widget::handle shim) nests UNDER the `frame` span the same tick opened (the panes.rs:117-126 in_frame walk returns true). Resolves P4.4.3/4.4.4/4.4.6b in-tick-write / production-dispatch forward-references.
#[test]
fn tick_with_events_lands_event_under_live_frame_span() {
    on_main(|| {
        let mut harness = new_producer_harness();
        // Warmup tick lays out the root so the MouseDown hit-tests to a
        // widget (non-empty target path → `event::dispatch` fires).
        let _ = harness.tick();

        let before = RingSnapshot::take().expect("subscriber installed");
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        harness.tick_with_events(std::slice::from_ref(&ev));
        let after = RingSnapshot::take().expect("subscriber installed");

        // (a) The tick opened a NEW `frame` span (the event drained inside
        // it via step 1).
        let frame_delta = after.frame_enter_delta(&before);
        assert!(
            frame_delta >= 1,
            "[P4.4.0 Seam A] tick_with_events must open a `frame` span (delta={frame_delta})"
        );

        // (b) A PRODUCTION `event::dispatch` SpanEnter exists AND nests
        // under the most-recent `frame` span — i.e. the event was drained
        // by Runtime::tick's step-1 loop INSIDE the frame, not by the
        // dispatch_event widget::handle shim (which runs outside any frame
        // and would leave event::dispatch parentless w.r.t. `frame`).
        assert!(
            after.most_recent_frame_has_descendant_named("event::dispatch"),
            "[P4.4.0 Seam A] the production `event::dispatch` SpanEnter (dispatch.rs:135) must \
             nest UNDER the `frame` span the same tick opened — proving tick_with_events routes \
             the event through the step-1 drain (runtime.rs:6313) inside the live `frame`, NOT \
             through the dispatch_event shim (headless.rs:412-417). If this fails, the event \
             went through the shim (parented to widget::handle, outside `frame`)."
        );

        // Negative-control discrimination: a plain `tick()` (empty events,
        // app.rs:1445) opens a `frame` but drives NO event, so it adds NO
        // new `event::dispatch` descendant under the newest frame.
        let pre_plain = RingSnapshot::take().expect("installed");
        let _ = harness.tick();
        let post_plain = RingSnapshot::take().expect("installed");
        assert!(
            post_plain.frame_enter_delta(&pre_plain) >= 1,
            "[P4.4.0 Seam A control] a plain tick still opens a `frame`"
        );
        assert!(
            !post_plain.most_recent_frame_has_descendant_named("event::dispatch"),
            "[P4.4.0 Seam A control] a plain tick() (empty events slice) must NOT drive an \
             `event::dispatch` under its frame — this proves tick_with_events' event is what \
             produced the dispatch span in the positive arm, not incidental frame machinery."
        );
    });
}

// ─── Test 5 — Seam B: injected frame duration reaches the reference-line gate ─

// SEAM-TEST-TAXONOMY: cell=p4.4.0-harness; kind=pixel-witness; mechanism=tick_with_injected_frame_duration overrides the real most-recent frame's SpanExit duration in the live ring; the pane reads it through the real FrameFlameGraph::collect + paint path; assert (via vertical_line_present_at) the rendered reference line behaves per the AC. P4.4.2 made the line CONDITIONAL (flame_graph.rs `if any_over_budget`): the over-budget arm shows the line, the under-budget arm does NOT (this arm was inverted from the P4.4.0 HEAD-pinned `is_some()` as the original author instructed).
#[test]
fn injected_frame_duration_drives_reference_line_arm() {
    on_main(|| {
        // P4.7.20a migration (classic single-frame flame). The DEFAULT view is
        // now 14a's classic flame: the depth-0 `frame` ROOT spans the FULL viz
        // width REGARDLESS of duration (it is the base every child stacks on),
        // and the 16.6ms budget MARKER is drawn INSIDE that full-width root at
        // `root_x + (FRAME_BUDGET_NS / root_dur) · root_w` (`flame_graph_paint.rs`).
        // So duration drives the MARKER POSITION, not the root width:
        //   - OVER budget → the marker lands strictly INSIDE the root, and the
        //     root's right edge extends PAST it (`edge > ref_x`); the line draws.
        //   - UNDER budget → the budget boundary would fall PAST the root's right
        //     edge, so it clamps to the viz-right edge (`ref_x == edge`): the root
        //     does NOT extend past its marker, and the line is ABSENT (the §15.5
        //     conditional gate — drawn only when the root is over budget).
        // `reference_line_x_logical()` reads the pane's single-source-of-truth
        // recorded boundary; read it per-arm AFTER the frame paints.

        // OVER-budget arm: inject 25ms (> 16.6ms FRAME_BUDGET_NS). The
        // injected duration must reach FrameFlameGraph::collect + the
        // classic-flame budget-marker placement through the REAL paint path,
        // landing the marker INSIDE the full-width root so the root's right edge
        // extends PAST it.
        {
            let mut harness = new_pane_harness(2);
            let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            let injected =
                harness.tick_with_budget_duration(std::time::Duration::from_nanos(25_000_000));
            assert!(
                injected.is_some(),
                "[P4.4.0 Seam B] over-budget arm: a real `frame` span must exist to override"
            );
            // Paint a frame where the pane reads {injected completed frame,
            // in-flight} (frame_window=2) so the injected frame renders.
            common::flame_witness::draw_inspector_frame(&mut harness);

            // The 16.6ms budget boundary for THIS over-budget frame + its OWN
            // painted full-width-root right edge (both read from the
            // most-recent injected `frame` slot's EXACT painted rect / recorded
            // boundary — band-aid-immune, the single source of truth the click
            // hit-test resolves against).
            let ref_x_logical = harness.reference_line_x_logical();
            let edge = harness
                .recent_frame_bar_right_edge_logical()
                .expect("[P4.4.0 Seam B] over-budget arm: a wide bar must render");
            assert!(
                edge > ref_x_logical,
                "[P4.4.0 Seam B over-budget] an injected 25ms (>16.6ms) frame must render its \
                 full-width root extending PAST its 16.6ms budget marker — the root's right edge \
                 ({edge:.1}) must exceed the marker x ({ref_x_logical:.1}). On the classic flame \
                 the marker lands at `16.6ms/duration` of the root, so an over-budget frame's root \
                 paints past it — proving the injected duration reached collect + the marker \
                 placement through the REAL paint path (NOT a collector-level synthesis)."
            );

            // The reference line is present (the frame IS over budget — the
            // §15.5 conditional gate draws it).
            let line = harness.vertical_line_present_at(ref_x_logical);
            assert!(
                line.is_some(),
                "[P4.4.0 Seam B over-budget] the 16.6ms reference line must render for an \
                 over-budget frame. Sampled: {line:?}"
            );
        }

        // UNDER-budget arm: inject 5ms (< 16.6ms). On the classic flame the
        // full-width root does NOT extend past its 16.6ms marker (the
        // over-budget extent is ZERO) — the budget boundary clamps to the
        // root's right edge — and the conditional line is ABSENT.
        {
            let mut harness = new_pane_harness(2);
            let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            let injected =
                harness.tick_with_budget_duration(std::time::Duration::from_nanos(5_000_000));
            assert!(
                injected.is_some(),
                "[P4.4.0 Seam B] under-budget arm: real frame must exist"
            );
            common::flame_witness::draw_inspector_frame(&mut harness);

            // The 16.6ms budget boundary for THIS under-budget frame + its OWN
            // painted full-width-root right edge (the most-recent injected
            // `frame` slot's EXACT painted rect / recorded boundary). For an
            // under-budget frame the boundary falls past the root and clamps to
            // the viz-right edge, so it coincides with the root's right edge.
            let ref_x_logical = harness.reference_line_x_logical();
            let edge = harness
                .recent_frame_bar_right_edge_logical()
                .expect("[P4.4.0 Seam B] under-budget arm: a wide bar must render");
            assert!(
                edge <= ref_x_logical + 1.0,
                "[P4.4.0 Seam B under-budget] an injected 5ms (<16.6ms) frame must NOT extend its \
                 root past its 16.6ms budget marker — the root's right edge ({edge:.1}) must stay \
                 at-or-before the marker x ({ref_x_logical:.1}) (the marker clamps to the root's \
                 right edge because `16.6ms/5ms` lands beyond the full-width root). Together with \
                 the over-budget arm (where the root DOES extend past), this proves the injected \
                 duration drives the rendered budget-marker placement through the real \
                 collect+paint path. P4.7.20a migration: on the classic flame the duration \
                 governs the MARKER position inside the full-width root, not the root's width."
            );

            // P4.4.2-INVERTED ARM. The
            // reference line is CONDITIONAL on the root being over budget
            // (`flame_graph_paint.rs` draws it only `if root.duration_ns >
            // FRAME_BUDGET_NS`): an injected <16.6ms frame is under budget, so
            // the reference-line column carries ZERO red pixels. Asserted at the
            // pixel layer through the real collect+paint path (the F5 gate-off
            // witness).
            let line = harness.vertical_line_present_at(ref_x_logical);
            assert!(
                line.is_none(),
                "[P4.4.0 Seam B under-budget — P4.4.2-INVERTED] the reference line is gated on the \
                 root being over budget (`flame_graph_paint.rs` `if root.duration_ns > \
                 FRAME_BUDGET_NS`), so an injected <16.6ms frame must show NO reference line. \
                 Sampled: {line:?}"
            );
        }
    });
}

// ─── Discrimination demonstrations (AC 4 / Risk 5) ───────────────────────
//
// Each structure helper MUST be shown to discriminate — a helper that
// returns the same value for flat and stacked is not a witness. These
// fixtures paint synthetic pixel bands and assert the helper flips. They
// use the harness's OWN readback over a controlled paint (a SolidApp-style
// fixture is overkill; we drive the real pane harness and assert the
// helper's behavior on the real flat render, plus a synthetic two-band
// perturbation through the framebuffer).

// SEAM-TEST-TAXONOMY: cell=p4.4.0-harness; kind=structure-witness; mechanism=depth-row discrimination — the live classic-flame render yields ≥2 painted depth rows (frame root + descendants) AND the pixel row detector still returns 2 on a synthetic two-band buffer / 1 on a one-band buffer. Proves BOTH the painted-rect depth read and the pixel band detector measure distinct rows and are not no-ops (AP#18-style mutation discipline applied to the harness primitive). P4.7.20a migrates the live-render arm to the painted-rect depth (the contiguous classic rows defeat the gap-separated pixel count).
#[test]
fn count_distinct_bar_rows_discriminates_one_vs_two_bands() {
    // Two complementary discrimination checks:
    //  (1) the LIVE classic-flame render produces ≥2 distinct painted depth
    //      rows (read from the EXACT painted rects), binding the depth read to
    //      the real production render; and
    //  (2) the synthetic pixel-band fixture still flips 1↔2, proving the
    //      pixel row detector (retained for the empty-path / two-band fixtures)
    //      measures distinct Y-bands and is not a constant.
    on_main(|| {
        let harness = {
            let mut h = new_pane_harness(2);
            for _ in 0..4 {
                let _ = h.tick();
            }
            h
        };
        // (1) P4.7.20a — the live classic flame's painted depth rows ≥2, read
        // from the EXACT painted rects (the contiguous classic rows defeat the
        // gap-separated pixel count, which now returns 1).
        let stacked_rows = wide_depth_rows(&harness);
        assert!(
            stacked_rows >= 2,
            "[P4.4.1 discrimination] the classic single-frame flame render → ≥2 painted depth \
             rows (the depth-0 `frame` root + ≥1 deeper descendant row). Got {stacked_rows}. \
             Read from the EXACT painted rects (`painted_bars_detailed`) — the band-aid-immune \
             source of truth, robust to the contiguous classic-flame rows."
        );
        // (2) The companion `detect_bar_rows_returns_two_on_two_band_fixture`
        // proves the pixel row detector returns 2 on a deliberately two-band
        // buffer (and 1 on a one-band buffer). This keeps the pixel detector
        // honest as a discriminator — it is RETAINED for the empty-path guard
        // (`p4_4_1` Test #5) where it correctly reports ZERO wide bands.
        assert!(
            flame_witness::detect_bar_rows_returns_two_on_two_band_fixture(),
            "[P4.4.0 discrimination] the pixel row detector MUST return 2 on a synthetic two-band \
             buffer and 1 on a one-band buffer — proving it measures distinct Y-bands and is not \
             a constant. A helper that cannot tell flat from stacked is not a witness (Risk 5)."
        );
    });
}
