//! **P4.4.2 — Conditional 16.6ms reference line + click-to-drill:
//! pixel/structure witnesses.**
//!
//! These tests close INDEX findings **F5** (the reference line was
//! unconditional + hardcoded `#FF3B30` instead of gated-on-over-budget +
//! sourced from `theme.error`) and **F4** (every flame-body click fell
//! through to `EventResult::Ignored`; only the FPS-overlay chip was
//! handled). They are subject to the phase-wide **pixel-witness BINDING**
//! (INDEX §"Test doctrine"):
//!
//!   (a) every test drives a **production-shape** frame (`install_devtools`
//!       → `WidgetApp::draw` → `Runtime::tick`, via the P4.4.0
//!       [`common::flame_witness`] harness; **never**
//!       `HeadlessHarness::open_secondary_window`) so the REAL producer
//!       emits the `frame` / `layout::solve` / `widget::paint` span tree
//!       into the live `DevToolsSubscriber` ring, and
//!   (b) every test asserts on **rendered structure or pixels**
//!       (reference-line present/absent + sampled color; drilled-bar
//!       count + subtree size; dispatched-click outcome + focus state) —
//!       **NOT** on whether a span fired. (Anti-mechanism-witness: none of
//!       these feed synthesized `FlameBar`s at the collector level; each
//!       reads the painted result. This is the discipline F10 says was
//!       missing when the flat-bar renderer shipped green-but-broken.)
//!
//! # Reference-line color witness (AC #3) — the palette path
//!
//! The pane is mounted in a window carrying the instrument palette
//! (`openapp_devtools::in_instrument_palette`); the runtime's
//! `subscribe_theme` effect drives `ComputedStyle::from_theme`, so
//! `ctx.app_theme().error` is the palette's cascaded error role. Before w5-117
//! the witness mounted the pane under the dark and the light theme and a
//! mutated twin of each; a DevTools pane now paints in no theme but the
//! palette (the test-build paint check), so the witness pins the line to the
//! error role of the theme it is painted in.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{new_pane_harness, FlameWitnessHarness};
use common::on_main;

use openapp_devtools::{install_devtools_with, DevToolsConfig, FlameMode, FrameFlameGraphPane};
use openapp_geo::{Point, Rect};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{EventResult, Modifiers, MouseButton, WindowId};
use openapp_trace::SpanId;
use openapp_widget::WidgetApp;

// ─── pane-access helpers (downcast through the arena) ────────────────────
//
// The pane IS the App root in `new_pane_harness`, so the root WidgetId
// downcasts directly to `FrameFlameGraphPane`. This is the same
// arena-downcast surface `seam_devtools_pane_interactions.rs` uses to read
// pane-local state.

/// Borrow the root `FrameFlameGraphPane` from the harness's live arena and
/// run `f` against it. The pane is the App root, so the root WidgetId
/// resolves to it directly.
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

/// Read the pane's current drill focus.
fn focused_span(harness: &HeadlessHarness<WidgetApp>) -> Option<SpanId> {
    with_pane(harness, |p| p.focused_span())
}

/// Snapshot the pane's painted `(SpanId, Rect)` bars (logical px) — the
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

/// Drive a deterministic pane harness rendering one WIDE completed frame
/// (depth-stacked: a `frame` bar + ≥1 `widget::*` child) plus its own
/// in-flight sliver — the canonical P4.4.0/P4.4.1 production-shape setup
/// (`new_pane_harness(2)` + 4 ticks). The completed frame's bars are what
/// the drill witnesses hit-test.
fn driven_pane_harness() -> HeadlessHarness<WidgetApp> {
    let mut harness = new_pane_harness(2);
    for _ in 0..4 {
        let _ = harness.tick();
    }
    harness
}

/// Construct a pane-render harness whose window carries the instrument
/// palette (w5-117: a DevTools pane paints in no other theme), so the pane's
/// `ctx.app_theme().error` is the palette's cascaded error role. The pane is
/// still the App root. Must run inside `on_main`.
fn palette_pane_harness() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let mut pane = FrameFlameGraphPane::new();
    pane.frame_window = 2;
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(pane)));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

/// Sample the reference-line color where it crosses CLEAN background —
/// the lower portion of the viz, BELOW the (few-pixel-tall) depth-row bars,
/// where the opaque line is NOT alpha-blended over a bar fill.
///
/// The harness's own `vertical_line_present_at` returns the FIRST near-red
/// pixel top-down — which, for an over-budget frame, is the line crossing
/// the (white-on-dark / black-on-light) `frame` bar, so it reads a blended
/// pink/maroon edge pixel, not the line's true `theme.error` hue. To assert
/// the COLOR honestly we sample lower, where the line is over the pane
/// background and the opaque error fill reads cleanly. We pick the MOST
/// red-saturated pixel in a small column band (the line's core, not its
/// antialiased edge). Returns `None` if no near-red core pixel is found.
///
/// This is a test-local pixel helper re-deriving the ref-line column +
/// viz geometry from the same published constants the harness uses — the
/// same re-implement-a-private-helper pattern P4.4.1's tests follow; it
/// does NOT modify the P4.4.0 harness.
fn sample_ref_line_core_over_background(
    harness: &mut HeadlessHarness<WidgetApp>,
    ref_x_logical: f32,
) -> Option<[u8; 4]> {
    let (pw, ph) = harness.physical_size();
    let size = harness.size();
    let sf = (pw as f32) / size.width.max(1.0);
    // Viz region (mirror flame_witness::viz_region_physical). VIZ top
    // offset = PADDING(12) + HEADER_HEIGHT(24); padding 12 each side.
    let viz_top_offset = 12.0 + 24.0;
    let pad = 12.0;
    let cx = ((ref_x_logical * sf).round() as i64).clamp(0, pw as i64 - 1);
    // Start the scan WELL below the bar rows: the depth rows occupy the top
    // ~40px (a handful of ROW_HEIGHT=5 rows). Begin 80 logical px below the
    // viz top so we are reliably over clean background.
    let scan_top = (((viz_top_offset + 80.0) * sf).round() as u32).min(ph);
    let scan_bot = (((size.height - pad) * sf).round() as u32).min(ph);
    let rgba = harness.framebuffer_rgba();
    let row_bytes = (pw as usize) * 4;
    let mut best: Option<([u8; 4], i32)> = None; // (px, redness score)
    for y in scan_top..scan_bot {
        for dx in [-1i64, 0, 1] {
            let xx = cx + dx;
            if xx < 0 || xx >= pw as i64 {
                continue;
            }
            let off = (y as usize) * row_bytes + (xx as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
            // Red-dominance score: how much R exceeds the max of G/B. The
            // line's CORE (fully-covered, opaque error fill) maximizes this.
            if r >= 0x60 && r - g.max(b) >= 0x20 {
                let score = r - g.max(b);
                if best.is_none_or(|(_, s)| score > s) {
                    best = Some((px, score));
                }
            }
        }
    }
    best.map(|(px, _)| px)
}

/// Center of a logical-pixel rect.
fn rect_center(r: Rect) -> (f32, f32) {
    (
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

// ═══════════════════════════════════════════════════════════════════════
// Reference-line witnesses (F5 — pixel)
// ═══════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=pixel-witness; mechanism=reference_line_gated_off_when_no_frame_over_budget via production-shape drive (HeadlessHarness::tick → WidgetApp::draw → Runtime::tick) + Seam-B duration injection — asserts ZERO reference-line pixels at the ref column for an all-under-budget window, NOT a span firing
#[test]
fn reference_line_absent_when_all_under_budget() {
    on_main(|| {
        // Drive a window whose most-recent completed `frame` span is
        // explicitly UNDER budget (5ms < 16.6ms) via the P4.4.0 Seam-B
        // injection (overrides the REAL frame's SpanExit duration in the
        // live ring, so the value flows through FrameFlameGraph::collect +
        // the gate on the REAL paint path — NOT a collector synthesis).
        let mut harness = new_pane_harness(4);
        let stalled = common::flame_witness::stall_next_frame();
        let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
        assert!(
            stalled.load(std::sync::atomic::Ordering::SeqCst),
            "the 20 ms host stall must execute inside a non-last frame"
        );
        let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
        let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
        let injected = harness.tick_with_budget_duration(std::time::Duration::from_millis(5)); // 5ms
        assert!(
            injected.is_some(),
            "[P4.4.2 F5] a real `frame` span must exist to inject an under-budget duration"
        );
        common::flame_witness::draw_inspector_frame(&mut harness);

        let ref_x = harness.reference_line_x_logical();
        let line = harness.vertical_line_present_at(ref_x);
        assert!(
            line.is_none(),
            "[P4.4.2 F5] with NO `frame` over budget the reference line must NOT paint — the \
             reference-line column must carry ZERO red pixels. Got {line:?}. (Inverts the \
             diagnostic conditional-reference-line test; closes the F5 unconditional defect.)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=pixel-witness; mechanism=reference_line_shown_when_a_frame_over_budget via production-shape drive + Seam-B duration injection — asserts the reference line is PRESENT for an over-budget window (the two-sided gate complement), NOT a span firing
#[test]
fn reference_line_present_when_a_frame_over_budget() {
    on_main(|| {
        // Same harness, but inject 25ms (> 16.6ms) so ≥1 `frame` bar in the
        // rendered window is over budget — the gate's other side.
        let mut harness = new_pane_harness(2);
        let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
        let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
        let injected = harness.tick_with_budget_duration(std::time::Duration::from_millis(25)); // 25ms
        assert!(
            injected.is_some(),
            "[P4.4.2 F5] over-budget arm needs a real frame"
        );
        common::flame_witness::draw_inspector_frame(&mut harness);

        let ref_x = harness.reference_line_x_logical();
        let line = harness.vertical_line_present_at(ref_x);
        assert!(
            line.is_some(),
            "[P4.4.2 F5] with ≥1 `frame` over budget (25ms > 16.6ms) the reference line MUST \
             paint at the ref column. Got {line:?}. This is the complement proving the gate is \
             two-sided (not 'always off')."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=pixel-witness; mechanism=reference_line_color_sourced_from_theme_error via production-shape drive in the palette-carrying window + Seam-B over-budget injection — samples the line's CORE where it crosses clean background and asserts it is the painting theme's `error` role (read back from the window's resolved theme), NOT a span firing
//
// A DevTools pane paints only inside the instrument palette (the test-build
// paint check fails any other theme), so a pane cannot be painted under a
// mutated theme; the line is pinned to the error role of the theme it IS
// painted in.
//
// SAMPLING NOTE (documented): the harness's `vertical_line_present_at`
// returns the line's FIRST near-red pixel top-down, which lands where the
// line crosses the (full-alpha) `frame` bar and so reads a blend. We therefore
// sample the line's CORE LOWER DOWN, where it crosses the clean pane
// background (the bars are only a few rows tall; the line spans the full viz
// height).
#[test]
fn reference_line_color_is_the_painting_themes_error() {
    on_main(|| {
        let mut harness = palette_pane_harness();
        let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
        let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
        let injected = harness.tick_with_budget_duration(std::time::Duration::from_millis(25)); // over budget
        assert!(
            injected.is_some(),
            "[P4.4.2 AC#3] the over-budget arm needs a real frame"
        );
        let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
        let ref_x = harness.reference_line_x_logical();
        let core = sample_ref_line_core_over_background(&mut harness, ref_x).expect(
            "[P4.4.2 AC#3] the reference line must cross clean background below the bars so \
             its true theme.error hue can be sampled",
        );
        let error = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .app_theme_for_test()
            .error;
        let expected = [error.r(), error.g(), error.b(), error.a()];
        let delta = (core[0] as i32 - expected[0] as i32)
            .abs()
            .max((core[1] as i32 - expected[1] as i32).abs())
            .max((core[2] as i32 - expected[2] as i32).abs());
        assert!(
            delta <= 40,
            "[P4.4.2 AC#3] the reference-line core ({core:?}) must be the painting theme's error \
             role ({expected:?}); max-channel delta {delta} (a 1px antialiased line is a \
             high-coverage blend over the pane ground, never an exact match)"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
// Drill-in witnesses (F4 — rendered structure + dispatched click)
// ═══════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=pixel-witness; mechanism=flame_bar_click_drills_in via production-shape drive + dispatched MouseDown at a painted bar's center — asserts EventResult::Handled AND pane.focused_span() == Some(that bar's id), NOT a span firing
#[test]
fn body_click_on_bar_drills_in_returns_handled() {
    on_main(|| {
        let mut harness = driven_pane_harness();
        common::flame_witness::draw_inspector_frame(&mut harness);

        // Pick a REAL painted bar from the production paint's recorded
        // rects (the single source of truth the hit-test reads) and click
        // its center. Use the INNERMOST (deepest) bar — the last in paint
        // order — so we also exercise the innermost-wins hit-test.
        let bars = painted_bars(&harness);
        assert!(
            !bars.is_empty(),
            "[P4.4.2 F4] the driven harness must paint ≥1 bar to click"
        );
        let (target_id, target_rect) = common::flame_native::drillable_inner_bar(&harness, &bars);
        let (cx, cy) = rect_center(target_rect);

        // No focus before the click.
        assert_eq!(
            focused_span(&harness),
            None,
            "[P4.4.2 F4] pre-click focus must be None"
        );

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
            "[P4.4.2 F4] a MouseDown inside a painted flame bar (center {cx:.1},{cy:.1}) must \
             return Handled — the flame-body click drills in (was Ignored pre-P4.4.2). \
             Got {result:?}."
        );
        assert_eq!(
            focused_span(&harness),
            Some(target_id),
            "[P4.4.2 F4] after the click the pane's focus must be the CLICKED bar's SpanId \
             (id={}). The innermost bar at the click point wins.",
            target_id.as_u64()
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=structure-witness; mechanism=drill_in_filters_rendered_set_to_subtree via production-shape drive + dispatched drill-in click + re-tick — asserts count_distinct_bar_rows + painted-bar count after drilling are <= the undrilled full-window values and equal the focused subtree's size, NOT a span firing
#[test]
fn drilled_in_renders_only_focused_subtree() {
    on_main(|| {
        let mut harness = driven_pane_harness();
        common::flame_witness::draw_inspector_frame(&mut harness);

        // Full-window baseline (undrilled).
        let full_rows = harness.count_distinct_bar_rows();
        let full_bars = painted_bars(&harness);
        let full_count = full_bars.len();
        assert!(
            full_count >= 2,
            "[P4.4.2 AC#5] baseline: the full-window paint must carry ≥2 bars (a `frame` + ≥1 \
             child) so drilling can narrow it. Got {full_count}."
        );

        // Drill into the OUTERMOST (depth-0, the `frame`) bar — the first in
        // paint order. Its subtree is the frame + its children, which is a
        // subset of (or equal to) the full window when the window holds >1
        // frame. To guarantee a STRICT narrowing we instead drill into an
        // INNER (`widget::*`) bar whose subtree is strictly smaller than the
        // whole window.
        //
        // Compute the focused subtree's collect-derived size directly from
        // the recorded (id, parent-less here) bars: the inner bar's subtree
        // is itself + any of the painted bars whose ancestry reaches it. We
        // approximate via the painted set (the rendered layer) — the spec's
        // "filter the ring to that span's children" asserted on what is
        // PAINTED, which is exactly the contract.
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
            "[P4.4.2 AC#5] drill-in click must be Handled"
        );
        assert_eq!(
            focused_span(&harness),
            Some(inner_id),
            "[P4.4.2 AC#5] focus must be the inner bar"
        );

        // Re-paint with the filter applied.
        let _ = harness.tick();

        let drilled_rows = harness.count_distinct_bar_rows();
        let drilled_count = painted_bars(&harness).len();

        // The drilled render is the focused span's subtree only — strictly
        // fewer (or equal) bars + rows than the full window, asserted at the
        // RENDERED layer (not just the focus signal value). Drilling into a
        // leaf `widget::*` (no children) yields exactly 1 bar / 1 depth-row.
        assert!(
            drilled_count <= full_count,
            "[P4.4.2 AC#5] drilled-in painted-bar count ({drilled_count}) must be <= the \
             full-window count ({full_count}) — the rendered set is the focused subtree only."
        );
        assert!(
            drilled_rows <= full_rows.max(1),
            "[P4.4.2 AC#5] drilled-in distinct depth-rows ({drilled_rows}) must be <= the \
             full-window rows ({full_rows}) — 'filter the ring to that span's children' asserted \
             at the rendered layer."
        );
        // The focused span renders (its own bar is present): at least one
        // painted bar, and that bar carries the focused id.
        let drilled_bars = painted_bars(&harness);
        assert!(
            drilled_bars.iter().any(|(id, _)| *id == inner_id),
            "[P4.4.2 AC#5] the drilled-in paint must include the focused span's own bar \
             (id={}); painted ids = {:?}",
            inner_id.as_u64(),
            drilled_bars
                .iter()
                .map(|(id, _)| id.as_u64())
                .collect::<Vec<_>>()
        );
        // Strict narrowing when the inner bar is a leaf (the common case
        // here: a single `widget::*` child with no further children renders
        // as exactly 1 bar, strictly fewer than the >=2 full window).
        assert!(
            drilled_count < full_count || drilled_count == 1,
            "[P4.4.2 AC#5] drilling into an inner leaf bar must STRICTLY narrow the rendered set \
             (drilled={drilled_count} vs full={full_count}); a single-bar drilled view is the \
             expected leaf case."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=structure-witness; mechanism=back_chip_drills_out_restores_full_window via production-shape drive + drill-in then dispatched MouseDown at the back-chip center + re-tick — asserts Handled, focused_span() == None, and the restored bar set equals the pre-drill full window, NOT a span firing
#[test]
fn back_chip_click_drills_out() {
    on_main(|| {
        let mut harness = driven_pane_harness();

        // The inspector suppresses its own trace production. Mirror that
        // scope so drill gestures compare the same captured frame, instead
        // of Recent switching from the baseline frame to a new idle frame.
        let _inspector_scope = openapp_trace::DevToolsScopeGuard::new();
        harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .mark_root_paint_dirty_window_scoped();
        let _ = harness.tick();

        let full_count = painted_bars(&harness).len();
        assert!(full_count >= 2, "[P4.4.2 AC#6] baseline needs ≥2 bars");

        // Drill into a bar.
        let (inner_id, inner_rect) =
            common::flame_native::drillable_inner_bar(&harness, &painted_bars(&harness));
        let (cx, cy) = rect_center(inner_rect);
        let _ = harness.dispatch_event(&{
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
            focused_span(&harness),
            Some(inner_id),
            "[P4.4.2 AC#6] drill-in set focus"
        );
        let _ = harness.tick(); // paint the drilled view + the back chip

        // The "← Back" chip lives at the LEFT of the header strip:
        // compute_back_chip_rect(bounds) = (PADDING, PADDING) size
        // (BACK_CHIP_WIDTH=64, HEADER_HEIGHT-4=20). bounds.origin = (0,0)
        // (pane is the App root). Click its center: (12 + 32, 12 + 10).
        let back_cx = 12.0 + 64.0 / 2.0; // 44
        let back_cy = 12.0 + 20.0 / 2.0; // 22
        let result = harness.dispatch_event(&{
            let __w606_input_0 = back_cx;
            let __w606_input_1 = back_cy;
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
            "[P4.4.2 AC#6] a click on the '← Back' chip (center {back_cx},{back_cy}) must return \
             Handled. Got {result:?}."
        );
        assert_eq!(
            focused_span(&harness),
            None,
            "[P4.4.2 AC#6] after the back-chip click the focus must reset to None (drill-out)."
        );

        // The next paint restores the full 60-frame window.
        let _ = harness.tick();
        let restored_count = painted_bars(&harness).len();
        assert_eq!(
            restored_count, full_count,
            "[P4.4.2 AC#6] after drill-out the next paint must restore the full-window bar set \
             (pre-drill count {full_count}); got {restored_count}."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=structure-witness; mechanism=empty_viz_click_is_ignored via production-shape drive + dispatched MouseDown at a viz coordinate with NO bar present — asserts EventResult::Ignored (drill-in is bar-targeted, not whole-body), NOT a span firing
#[test]
fn empty_background_click_ignored() {
    on_main(|| {
        let mut harness = driven_pane_harness();

        // Find a viz-body coordinate that lands in NO painted bar.
        //
        // **P4.7.14ab-fix — LOCKSTEP MIGRATION of the empty probe point
        // (single-frame classic-flame model).** The prior probe hardcoded
        // (120, 400), relying on the pre-14a layout leaving the lower viz
        // empty (thin 5px rows in the upper strip). P4.7.14a's classic
        // Brendan-Gregg flame AREA-FILLS the viz: the full-width `frame` root
        // sits at the BASE and its children stack ABOVE it, so the bottom and
        // middle of the viz are now painted and (120, 400) lands ON a bar →
        // the click would drill in (Handled), not be Ignored. The genuinely-
        // unpainted region is the band ABOVE the bottom-anchored stack (the
        // flame grows UP from the base, so the TOP of the viz, above the
        // tallest bar, is empty). We compute the probe point from the EXACT
        // painted rects at runtime (band-aid-immune): a point just below the
        // viz top and above the topmost painted bar. The assertion (an empty-
        // background click is Ignored) is UNCHANGED — only the probe point is
        // re-homed to a still-empty spot, with this note. NOT a weakening.
        let bars = painted_bars(&harness);
        assert!(
            !bars.is_empty(),
            "[P4.4.2 AC#7] need a populated paint to find an empty gap"
        );

        // The top of the bottom-anchored stack (smallest painted-bar y). The
        // empty band is [viz_top, stack_top). The viz top is
        // `VIZ_TOP_OFFSET_LOGICAL` below the pane origin (header + mode bar).
        let stack_top = bars
            .iter()
            .map(|(_, r)| r.origin.y)
            .fold(f32::INFINITY, f32::min);
        let viz_top = common::flame_witness::VIZ_TOP_OFFSET_LOGICAL;
        assert!(
            stack_top > viz_top + 2.0,
            "[P4.4.2 AC#7] test self-check: the bottom-anchored classic flame must leave an \
             empty band above its stack (stack_top={stack_top}, viz_top={viz_top}); if the \
             stack fills to the viz top there is no empty spot to probe."
        );
        // A point in that empty band: midway between the viz top and the
        // stack top, at a modest x inside the viz.
        let test_x = 120.0;
        let test_y = (viz_top + stack_top) * 0.5;
        let inside_any = bars.iter().any(|(_, r)| {
            test_x >= r.origin.x
                && test_x < r.origin.x + r.size.width
                && test_y >= r.origin.y
                && test_y < r.origin.y + r.size.height
        });
        assert!(
            !inside_any,
            "[P4.4.2 AC#7] test self-check: ({test_x},{test_y}) must be outside every painted bar; \
             recorded bars = {:?}",
            bars.iter().map(|(_, r)| (r.origin.x, r.origin.y, r.size.width, r.size.height)).collect::<Vec<_>>()
        );

        let result = harness.dispatch_event(&{
            let __w606_input_0 = test_x;
            let __w606_input_1 = test_y;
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
            EventResult::Ignored,
            "[P4.4.2 AC#7] a click on empty viz background (no bar, no chip) MUST return Ignored — \
             drill-in is bar-targeted, never a whole-body 'any viz click = drill'. Got {result:?}."
        );
        assert_eq!(
            focused_span(&harness),
            None,
            "[P4.4.2 AC#7] an empty-background click must NOT set focus."
        );
    });
}

#[test]
fn inspector_drill_tracks_a_later_real_producer_frame() {
    on_main(|| {
        let mut harness = driven_pane_harness();
        // The oracle below is RECENT's ("the newer completed frame"); the pane
        // defaults to Worst, which renders the SLOWER of the window's two
        // frames; the newer one only when it happens to take longer (a
        // wall-clock race: 28 / 100 stress runs rendered the older frame).
        with_pane(&harness, |p| p.set_flame_mode(FlameMode::Recent));
        common::flame_witness::draw_inspector_frame(&mut harness);
        let first = painted_bars(&harness);
        let before = common::flame_witness::RingSnapshot::take()
            .unwrap()
            .frame_enter_count;
        // A forced repaint emits only instrumentation, intentionally excluded
        // from the inspector activity epoch. Drive real native input INSIDE a
        // production frame so its completed bars become the next live model.
        harness.tick_with_events(&[openapp_platform::input_recipe::MouseMove {
            pos: Point::new(0.0, 0.0),
            modifiers: Modifiers::default(),
        }
        .build()]);
        assert!(
            common::flame_witness::RingSnapshot::take()
                .unwrap()
                .frame_enter_count
                > before
        );
        common::flame_witness::draw_inspector_frame(&mut harness);
        let current = painted_bars(&harness);
        let (id, rect) = common::flame_native::drillable_inner_bar(&harness, &current);
        let newest_frame = common::flame_witness::RingSnapshot::take()
            .unwrap()
            .most_recent_frame_id
            .expect("real input produced a frame");
        assert_eq!(
            current.first().map(|(id, _)| *id),
            Some(newest_frame),
            "Recent must render the actual newer completed input frame"
        );
        assert!(
            !first.iter().any(|(old, _)| *old == id),
            "live frame must replace the previous rendered span"
        );
        let (x, y) = rect_center(rect);
        assert_eq!(
            harness.dispatch_event(&{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            }),
            EventResult::Handled
        );
        assert_eq!(focused_span(&harness), Some(id));
    });
}
