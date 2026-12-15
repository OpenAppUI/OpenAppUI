//! **P4.7-REDX — Flame graph: the over-budget 16.6ms reference line is drawn
//! at FULL viz height (the whole pane), not bounded to the painted bar stack.**
//!
//! AP#15 RED DIAGNOSTIC (authored RED-at-HEAD; the orchestrator reviews +
//! commits it as the production fix's RED baseline). DO NOT band-aid: the
//! assertion encodes the CORRECT target behavior so the fix flips it GREEN and
//! it cannot pass while the system is broken.
//!
//! # Why this is RED at HEAD
//!
//! On the horizontal flame chart (`flame_graph_paint.rs`) each over-budget
//! `frame` gets a red vertical 16.6ms budget marker. The marker rect is built
//! with `height: viz_height` — the FULL visualization height of the pane
//! (`flame_graph_paint.rs` ~:263-274; `viz_height` ~:185). But the painted bar
//! stack only descends `max_depth` rows: each bar is `ROW_HEIGHT` (5px) tall at
//! `row_y = viz_origin_y + depth * (ROW_HEIGHT + ROW_GAP)`
//! (`flame_graph_layout.rs` ~:458-514). For the shallow traces this pane
//! actually renders (a depth-0 `frame` bar + a depth-1 `widget::*` bar — two
//! rows), the bar stack is ~17px tall while the red marker is ~552px tall on
//! the 800x600 default surface. The result the user flagged: the viz is a thin
//! bar strip at the top with FULL-HEIGHT red gridlines plunging through ~535px
//! of empty space below the bars.
//!
//! A production-shape drive (the P4.4.0 `common::flame_witness` harness:
//! `install_devtools` -> `WidgetApp::draw` -> `Runtime::tick`, the pane mounted
//! as the App root) is ticked until a frame goes over budget (a 25ms injected
//! `SpanExit` via the harness's Seam-B duration override). We then read TWO
//! real observables:
//!   - the RED MARKER's vertical extent — measured from the RENDERED
//!     framebuffer (the vertical pixel extent of the near-red reference
//!     column). There is NO production accessor for the marker rect HEIGHT
//!     (only its x), which is exactly why a wrong-HEIGHT marker can ship
//!     without a state-getter catching it; we read the real pixels instead.
//!   - the BAR-STACK bottom — read from the pane's EXACT painted rects via
//!     `painted_bars_detailed()` (`rect.origin.y + rect.size.height`, the
//!     single source of truth the click hit-test also resolves against). This
//!     is the literal laid-out bars' bottom — precisely the quantity the
//!     production fix must bound the marker to — and it is deterministic
//!     regardless of where on the wall-time axis the per-frame marker lands
//!     (so it does not depend on the harness `bar_fill_bounds` ref-line-band
//!     exclusion, whose stale 0.95 column can let an over-budget marker's
//!     antialiased edge leak into the bar scan).
//!     At HEAD the red marker plunges from the viz top to the viz bottom while the
//!     bars occupy only the top ~17px, so the marker's bottom overshoots the
//!     bar-stack bottom by HUNDREDS of pixels and the assertion FAILS (RED).
//!
//! # What production fix greens it
//!
//! ARCH §15.5 (`docs/ARCHITECTURE.md`: *"Renders the most recent 60 `frame`
//! spans as horizontal **stacked bars** ... The 16.6ms reference line draws in
//! red when a frame exceeds it."*): the reference line is a per-frame budget
//! marker ON the stacked bars, not a full-pane gridline over empty space.
//! Bounding the marker's vertical extent to the painted bar-stack extent (build
//! the rect height from the laid-out bars' bottom, e.g. `(max_depth + 1) *
//! (ROW_HEIGHT + ROW_GAP)` capped at `viz_height`, instead of the literal
//! `viz_height`) flips this GREEN: the red column then ends at (≈) the bottom
//! of the bars it annotates.
//!
//! # Band-aid immunity
//!
//! The assertion does NOT hardcode the HEAD pixel numbers (552 / 17) nor a
//! magic target height. It compares the MEASURED red-line extent against the
//! MEASURED bar-stack extent + a generous absolute slack (`MAX_OVERSHOOT_PX`),
//! so:
//!   - it FAILS at HEAD (overshoot ~535px >> slack), and
//!   - it PASSES once the marker is bounded to the bars (overshoot <= slack for
//!     ANY trace depth / surface size), and
//!   - it CANNOT pass while the line still spans the full pane — shrinking the
//!     pane, deepening the trace, or theming the line cannot make a full-height
//!     line fit inside the bar stack.
//!     A complementary guard pins that the red line is genuinely PRESENT (so the
//!     fix cannot trivially "pass" by deleting the marker), and that the bars are
//!     shallow enough that full-height would be a real defect (so the test is only
//!     meaningful on the geometry it targets).

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=pixel-witness; mechanism=reference_line_vertical_extent_bounded_to_bar_stack via production-shape drive (install_devtools -> WidgetApp::draw -> Runtime::tick) + Seam-B over-budget duration injection — measures the rendered near-red reference-column y-extent from the REAL framebuffer and the painted bar-stack bottom from the pane's EXACT painted rects (painted_bars_detailed) and asserts the marker does not overshoot the bar stack by full-pane height, NOT a return-value / span-fired / state-getter proxy.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{new_pane_harness, FlameWitnessHarness};
use common::on_main;

use openapp_devtools::FrameFlameGraphPane;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;

/// Near-red detector for the 16.6ms reference line
/// (`Color::rgb(0xFF,0x3B,0x30)`, possibly alpha-blended over `#333336`).
/// Byte-identical to `common::flame_witness::is_near_red` (that helper is
/// private to the harness module).
fn is_near_red(px: [u8; 4]) -> bool {
    let r = px[0] as i32;
    let g = px[1] as i32;
    let b = px[2] as i32;
    r >= 0x80 && r.saturating_sub(g) >= 0x40 && r.saturating_sub(b) >= 0x40
}

/// Maximum the red reference-line marker may overshoot the BOTTOM of the
/// painted bar stack, in physical px. The intended marker ends at (≈) the
/// bottom of the bars it annotates; a small slack absorbs antialiasing and a
/// possible ROW_HEIGHT-of-padding the fix may add. At HEAD the line plunges the
/// FULL viz height (~552px) while the bars end at ~52px, an overshoot of
/// ~535px — an order of magnitude past this slack, so the test is RED. Once the
/// marker is bounded to the bar stack the overshoot collapses to ~0.
const MAX_OVERSHOOT_PX: u32 = 40;

/// **P4.7.14a R1 — recalibrated precondition.** The painted bar stack must not
/// be PATHOLOGICALLY DEEPER THAN THE VIZ for "full-height marker overshoot" to
/// be a meaningful gate. Originally `200` physical px — calibrated to the
/// HEAD wall-time TIMELINE, whose 5px rows stacked into a ~17px strip (so a
/// 200px ceiling cleanly separated "shallow strip" from "deep"). P4.7.14a
/// replaces the default view with a CLASSIC area-fill flame: a depth-3 trace
/// now stacks `(max_depth + 1) · row_h = 4 · 64 = 256px` — INTENTIONALLY deep
/// (it FILLS the viz, per the `p4_7_redx_flame_graph_classic_redesign` W3
/// area-fill window `[0.40·552, …]`), which trips the old 200px ceiling. The
/// two cannot both hold (the W3 fill window `[220.8, 200]` is EMPTY), so this
/// precondition is RE-DERIVED from the physical viz height (the marker can
/// never exceed it) — it stays a real "did the stack get taller than the whole
/// viz?" guard while no longer contradicting the area-fill geometry. **This is
/// CALIBRATION to the deliberately-deep classic flame, NOT a weakening:** the
/// precondition only gated WHERE the defect is observable; the LOAD-BEARING
/// observable — the marker must not overshoot the ACTUAL painted bar-stack
/// extent by more than [`MAX_OVERSHOOT_PX`] (preserved at `40`) — is untouched.
///
/// AP#18 revert-replay: reverting the 14a flame redesign re-shrinks the stack
/// to the 5px-row timeline (~17px), the bars no longer fill the viz, and the
/// full-viz `height: viz_height` marker re-overshoots by ~535px →
/// `overshoot > 40` re-REDs the marker assertion. The recalibrated precondition
/// does not mask that re-RED (it only widened the "deep enough to matter" gate;
/// overshoot is still measured against the real painted bars). Physical px.
fn shallow_stack_max_px(harness: &HeadlessHarness<WidgetApp>) -> u32 {
    let (_, ph) = harness.physical_size();
    let sf = {
        let (pw, _) = harness.physical_size();
        let lw = harness.size().width.max(1.0);
        (pw as f32) / lw
    };
    // The full physical viz height: surface height minus the header strip +
    // top/bottom padding (`PADDING + HEADER_HEIGHT` above, `PADDING` below) —
    // the largest a bar stack could ever be (the marker is capped here too).
    let viz_top_logical = 12.0 + 24.0; // PADDING + HEADER_HEIGHT
    let viz_bottom_logical = harness.size().height - 12.0; // - PADDING
    let viz_height_phys = ((viz_bottom_logical - viz_top_logical) * sf).round() as u32;
    viz_height_phys.min(ph)
}

/// Find the vertical extent `(y_min, y_max, hit_rows)` of the near-red
/// reference column across the FULL physical framebuffer height, sampling a
/// ±2px band around the recorded reference x so antialiasing of the ~1px line
/// is captured.
fn red_line_y_extent(
    harness: &mut HeadlessHarness<WidgetApp>,
    ref_x_logical: f32,
) -> Option<(u32, u32, u32)> {
    let (pw, ph) = harness.physical_size();
    let sf = {
        let lw = harness.size().width.max(1.0);
        (pw as f32) / lw
    };
    let cx = ((ref_x_logical * sf).round() as i64).clamp(0, pw as i64 - 1);
    let rgba = harness.framebuffer_rgba();
    let row_bytes = (pw as usize) * 4;
    let mut y_min = u32::MAX;
    let mut y_max = 0u32;
    let mut hit_rows = 0u32;
    for y in 0..ph {
        let mut hit = false;
        for dx in [-2i64, -1, 0, 1, 2] {
            let xx = cx + dx;
            if xx < 0 || xx >= pw as i64 {
                continue;
            }
            let off = (y as usize) * row_bytes + (xx as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            if is_near_red(px) {
                hit = true;
                break;
            }
        }
        if hit {
            y_min = y_min.min(y);
            y_max = y_max.max(y);
            hit_rows += 1;
        }
    }
    if hit_rows == 0 {
        None
    } else {
        Some((y_min, y_max, hit_rows))
    }
}

/// Borrow the root [`FrameFlameGraphPane`] (the App root in `new_pane_harness`)
/// and read `f` from it — the same arena-downcast surface the harness's own
/// `with_flame_pane` helper uses (that helper is private to the harness module).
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

/// The painted bar stack's `(top_y, bottom_y)` in PHYSICAL px, read from the
/// pane's EXACT painted rects (`painted_bars_detailed`) — the literal laid-out
/// bars the over-budget marker annotates, and the single source of truth the
/// production fix must bound the marker to. Deterministic regardless of where
/// the per-frame marker lands on the wall-time axis (so it has none of the
/// stale-ref-line-band / antialias-leak fragility a full-viz pixel scan of the
/// bar region would carry). `None` if no bar painted.
fn bar_stack_y_extent_physical(harness: &HeadlessHarness<WidgetApp>) -> Option<(u32, u32)> {
    let sf = {
        let (pw, _) = harness.physical_size();
        let lw = harness.size().width.max(1.0);
        (pw as f32) / lw
    };
    with_pane(harness, |pane| {
        let bars = pane.painted_bars_detailed();
        let mut top = f32::MAX;
        let mut bottom = 0.0f32;
        let mut any = false;
        for b in &bars {
            any = true;
            top = top.min(b.rect.origin.y);
            bottom = bottom.max(b.rect.origin.y + b.rect.size.height);
        }
        if any {
            Some(((top * sf).round() as u32, (bottom * sf).round() as u32))
        } else {
            None
        }
    })
}

/// **RED at HEAD.** Drive a production-shape over-budget frame, then assert the
/// painted red 16.6ms reference marker is bounded to the painted bar stack —
/// it must NOT plunge the full pane height over empty space below the bars.
///
/// RED at HEAD: the marker rect is built with `height: viz_height`
/// (`flame_graph_paint.rs` ~:271), so its bottom overshoots the shallow bar
/// stack by hundreds of pixels. GREEN when the marker height is bounded to the
/// laid-out bar-stack extent per ARCH §15.5.
#[test]
fn over_budget_reference_line_is_bounded_to_bar_stack_not_full_viz_height() {
    on_main(|| {
        // Production-shape drive (P4.4.0 harness): the pane is the App root,
        // so each `Runtime::tick` lays out + paints the pane and emits its own
        // `frame` / `widget::*` spans into the live shared ring. `2` =
        // frame_window so a wide COMPLETED frame is rendered (not just the
        // in-flight sliver). See the harness rustdoc.
        let mut harness = new_pane_harness(2);
        let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
        let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
        // Push the most-recent REAL frame OVER the 16.6ms budget (25ms) via the
        // Seam-B SpanExit-duration override (overrides the live ring's real
        // frame duration), so the conditional red marker draws.
        let injected =
            harness.tick_with_budget_duration(std::time::Duration::from_nanos(25_000_000));
        assert!(
            injected.is_some(),
            "a real `frame` span must exist to inject an over-budget duration"
        );
        // One more real tick renders the now-over-budget window.
        common::flame_witness::draw_inspector_frame(&mut harness);

        // The EXACT budget-boundary column the pane's paint loop recorded for
        // the most-recent over-budget `frame` slot — where the red marker draws.
        let ref_x = harness.reference_line_x_logical();

        // --- Read the REAL rendered output. ---
        // (a) The painted bar-stack geometry, read from the pane's EXACT
        //     painted rects (`painted_bars_detailed`) — the literal laid-out
        //     bars the marker annotates and the quantity the fix must bound to.
        let (bar_y0, bar_y1) = bar_stack_y_extent_physical(&harness)
            .expect("an over-budget completed frame must paint visible bars");
        let bar_stack_extent = bar_y1.saturating_sub(bar_y0);
        // (b) The painted red reference-marker vertical extent (from PIXELS —
        //     no accessor records the marker HEIGHT, which is the defect).
        let (red_y0, red_y1, red_rows) = red_line_y_extent(&mut harness, ref_x)
            .expect("the over-budget 16.6ms reference marker MUST be painted (red)");

        // Sanity guards (so the assertion is meaningful, NOT a tautology):
        //  - the line is genuinely present (the fix cannot "pass" by deleting it),
        assert!(
            red_rows >= 8,
            "expected a substantive red reference column, saw only {red_rows} red rows \
             (the marker must be PRESENT for an over-budget frame)"
        );
        //  - the bars do not exceed the viz, so a full-height marker is a real
        //    defect here. P4.7.14a R1: recalibrated from the timeline's 200px
        //    "shallow strip" ceiling to the physical viz height (the classic
        //    area-fill flame intentionally stacks ~256px, filling the viz).
        let shallow_max = shallow_stack_max_px(&harness);
        assert!(
            bar_stack_extent <= shallow_max,
            "this witness targets the over-budget-marker overshoot defect; bar stack is \
             {bar_stack_extent}px (y {bar_y0}..{bar_y1}) — taller than the whole viz \
             ({shallow_max}px), so the marker-overshoot gate would not be observable"
        );

        // --- The band-aid-immune assertion. ---
        // The red marker's BOTTOM must not overshoot the bar-stack BOTTOM by
        // more than a small slack. At HEAD the marker spans the full viz height
        // (red_y1 ~ 587) while the bars end at ~52, an overshoot of ~535px.
        let overshoot = red_y1.saturating_sub(bar_y1);
        assert!(
            overshoot <= MAX_OVERSHOOT_PX,
            "ARCH §15.5: the 16.6ms reference line marks the budget boundary ON the stacked \
             bars, not a full-pane gridline over empty space. The painted red marker bottom \
             (y={red_y1}) overshoots the painted bar-stack bottom (y={bar_y1}) by {overshoot}px \
             (slack {MAX_OVERSHOOT_PX}px). bar stack y {bar_y0}..{bar_y1} ({bar_stack_extent}px); \
             red marker y {red_y0}..{red_y1} ({} px). The marker is drawn at FULL viz_height \
             (`flame_graph_paint.rs` height: viz_height) — bound its height to the bar-stack \
             extent.",
            red_y1.saturating_sub(red_y0) + 1
        );
    });
}
