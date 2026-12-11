//! **P4.7.13b — layout-witness: the Frame Flame Graph's TIMELINE overview lays
//! its frame bars out HORIZONTALLY (frames along the wall-time X axis), NOT as
//! N full-width VERTICAL ROWS.**
//!
//! # MIGRATED — P4.7.20a re-point to `FlameMode::Timeline` (lockstep with 14a)
//!
//! This witness originally drove the DEFAULT view and asserted the wall-time
//! horizontal tiling there. The P4.7.14a classic-flame redesign moved the
//! DEFAULT (Recent) view to a single-frame classic Brendan-Gregg flame (ONE
//! depth-0 `frame` root spanning the viz width — the new
//! `p4_7c_redx_flame_recent_default_single_frame` asserts EXACTLY one), so the
//! horizontal wall-time X-spread this witness needs no longer lives in the
//! default — it lives in **Timeline mode** (P4.7.14c's `FlameMode::Timeline`
//! arm REUSES the RETAINED `compute_bar_layout`, which still tiles the
//! `frame_window` frames side-by-side at distinct wall-time X origins). Per
//! P4.7.20a (R2) this witness is RE-POINTED to set `FlameMode::Timeline` on the
//! live pane BEFORE driving the ticks, so it pins the Timeline-mode overview
//! tiling. The invariant is unchanged — "horizontal stacked bars, frames along
//! X, NOT N full-width vertical rows"; only the MODE it is expressed on moved.
//!
//! # The invariant this proves (§15.5 conformance)
//!
//! ARCH §15.5 (live L6089) requires the Frame Flame Graph to render the 60
//! `frame` spans as "**horizontal stacked bars; outer bar = step, inner
//! bars = widgets/signals/effects**", identifying "**where did this frame's
//! time go**" at a glance, and `docs/CRATES.md` (L323) pins the acceptance
//! as "renders 60 **horizontal** `frame` bars with correct durations and
//! **parent-chain stacking**". That is a flame graph: bars run HORIZONTALLY
//! along a time/duration X axis, and NESTING (parent → child) is the
//! orthogonal stacking axis — outer bar = step, inner bars = the
//! widgets/signals/effects inside it. The Timeline OVERVIEW expresses the
//! frames-along-X half of that: ≥2 depth-0 `frame` bars at DISTINCT left
//! x-origins, NOT N full-width bars sharing one left edge while stepping in Y.
//!
//! A VERTICAL-ROWS render (the form this witness rejects) would advance
//! `block_origin_y` once per `frame` and RE-ZERO the X-origin to each frame's
//! own start, so every depth-0 `frame` bar paints at the SAME left x-origin
//! (`viz_origin_x`) and the frames step DOWNWARD in Y — N full-width bars
//! stacked vertically. That is a misread of "horizontal stacked bars" as
//! "horizontal bars stacked vertically"; it is NOT a flame graph and NOT what
//! §15.5 says. Timeline's `compute_bar_layout` tiling avoids it.
//!
//! # Why this is a STRUCTURE WITNESS (rendered layout, not mechanism)
//!
//! Per the Phase-4.4 Panes-as-Widgets BINDING (INDEX §"Test doctrine"),
//! the acceptance proof is a RENDERED-output assertion, never a "the layout
//! variable was X" mechanism check. This witness:
//!
//!   1. Drives a **production-shape** multi-frame run through the P4.4.0
//!      [`common::flame_witness`] harness (`install_devtools` →
//!      `WidgetApp::draw` → `Runtime::tick`; **NEVER**
//!      `open_secondary_window`) so the REAL producer emits ≥2 completed
//!      `frame` span trees into the live `DevToolsSubscriber` ring, and the
//!      pane paints THROUGH that ring.
//!   2. Reads back the rendered bars via the pane's published
//!      [`FrameFlameGraphPane::painted_bars_detailed`] accessor (the
//!      `(name, depth, rect)` record P4.4.3 ships) and isolates the
//!      depth-0 `frame` bars — the OUTER step bars §15.5 lays along the
//!      time axis.
//!   3. Asserts those outer `frame` bars are laid out **HORIZONTALLY** —
//!      separated along the X axis (distinct left-edges / a non-degenerate
//!      X spread) — and are **NOT** stacked as N full-width vertical rows
//!      (all sharing one left x-origin while stepping in Y).
//!
//! # Why GREEN after the re-point (Timeline-mode overview tiling)
//!
//! With `FlameMode::Timeline` set, the paint pass re-runs the Timeline arm
//! (`compute_bar_layout`), which tiles the window's `frame` spans side-by-side
//! at distinct wall-time X origins. So the painted outer `frame` bars have
//! DISTINCT `rect.origin.x` and a shared `rect.origin.y` — a real horizontal
//! flame chart, NOT the vertical-rows signature this witness rejects. (Without
//! the re-point the witness would drive the DEFAULT view, which 14a makes a
//! single-frame classic flame with ONE depth-0 root — too few bars to test the
//! inter-frame axis. The re-point is what reaches the horizontal tiling.)
//!
//! # Compiles against EXISTING APIs
//!
//! Every symbol this test references exists at HEAD:
//! `FrameFlameGraphPane::{new, set_flame_mode, painted_bars_detailed}`
//! (`flame_graph.rs`), `FlameMode` (re-exported from `openapp_devtools`),
//! `PaintedBar` (its `name`/`depth`/`rect` fields), and the P4.4.0 harness
//! (`common/flame_witness.rs`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::new_pane_harness;
use common::on_main;

use openapp_devtools::{FlameMode, FrameFlameGraphPane};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;

// Two depth-0 `frame` bars whose left x-origins differ by less than this
// many logical pixels are treated as "the same left edge" — the
// vertical-rows signature (X re-zeroed per frame). A real horizontal flame
// chart separates successive frames along X by far more than this.
const SAME_X_EPS_LOGICAL: f32 = 2.0;
// Two depth-0 `frame` bars whose top y-origins differ by at least this many
// logical pixels are treated as "stacked in distinct rows" — the per-frame
// `block_origin_y` advance.
const DISTINCT_Y_EPS_LOGICAL: f32 = 2.0;

/// **AC (the load-bearing layout-witness, MIGRATED to Timeline mode).** A
/// production-shape run in `FlameMode::Timeline` paints ≥2 completed `frame`
/// spans; the rendered outer `frame` bars (depth 0) must be laid out
/// HORIZONTALLY — separated along X — and NOT stacked as N full-width vertical
/// rows (all sharing one left x-origin while stepping in Y).
///
/// GREEN after the P4.7.20a re-point: with `FlameMode::Timeline` set first, the
/// Timeline arm (`compute_bar_layout`) tiles the window's `frame` spans
/// side-by-side at distinct wall-time X origins, so the depth-0 `frame` bars
/// share a row Y and spread along X — the §15.5 horizontal flame chart. (The
/// DEFAULT view is now 14a's single-frame classic flame with ONE depth-0 root,
/// so this assertion is reachable ONLY via the explicit Timeline re-point.)
///
/// SEAM-TEST-TAXONOMY: cell=devtools-flame-render × L5; kind=structure-witness;
/// mechanism=depth-0 frame-bar X-spread vs Y-row-stacking over painted rects,
/// read in Timeline mode (the §15.5 wall-time overview)
#[test]
fn flame_graph_frame_bars_are_laid_out_horizontally_not_as_vertical_rows() {
    on_main(|| {
        // A larger frame window + several ticks so ≥2 COMPLETED `frame`
        // bars are in the rendered set (each tick completes the prior
        // in-flight frame). The depth-0 `frame` bars are the outer step
        // bars §15.5 lays along the time axis.
        let mut h = new_pane_harness(8);

        // P4.7.20a re-point (R2): select Timeline mode BEFORE driving the
        // ticks the assertion reads. The horizontal wall-time X-spread this
        // witness needs lives in Timeline mode (14c's arm reuses the RETAINED
        // `compute_bar_layout`); the DEFAULT view is 14a's single-frame classic
        // flame (one depth-0 root). `set_flame_mode` writes the scope-local
        // `flame_mode` Signal; the next tick's paint reads `flame_mode_get()`
        // (the `Signal::get` subscription edge) and re-runs the Timeline arm,
        // re-populating `painted_bars_detailed` with the distinct-X tiled rects.
        with_pane(&h, |pane| pane.set_flame_mode(FlameMode::Timeline));
        for _ in 0..8 {
            let _ = h.tick();
        }

        // Read the rendered structure: each painted bar's name + depth +
        // rect, from the SAME paint the framebuffer shows.
        let detailed = with_pane(&h, |pane| pane.painted_bars_detailed());
        assert!(
            !detailed.is_empty(),
            "[P4.7.13b] expected the production drive to paint data-bearing \
             flame bars; got none (harness mis-wire — the pane rendered the \
             empty hint)."
        );

        // The OUTER step bars: depth-0 `frame` spans. Skip degenerate
        // sub-pixel slivers (the in-flight frame's ~MIN_TICK_PX marker) so
        // the layout assertion is over real, wide completed-frame bars.
        let frame_bars: Vec<&openapp_geo::space::Rect<openapp_geo::space::Committed>> = detailed
            .iter()
            .filter(|b| b.name == "frame" && b.depth == 0)
            .filter(|b| b.rect.size.width >= 3.0 && b.rect.size.height >= 2.0)
            .map(|b| &b.rect)
            .collect();

        // Precondition: we need ≥2 outer `frame` bars on screen for the
        // horizontal-vs-vertical layout question to be meaningful (one frame
        // alone has no inter-frame axis to test). Otherwise the assertion is
        // vacuous.
        assert!(
            frame_bars.len() >= 2,
            "[P4.7.13b] witness precondition: expected ≥2 completed `frame` \
             (depth-0) bars painted so the inter-frame layout axis is \
             testable; saw {}. Drive more ticks / widen the frame window.",
            frame_bars.len()
        );

        // The vertical-rows signature (the HEAD defect): every successive
        // depth-0 `frame` bar shares (near-)the SAME left x-origin (X
        // re-zeroed per frame) while its top y-origin STEPS DOWN
        // (`block_origin_y` advance). We reject that: a real horizontal
        // flame graph separates the frames along X.
        let x_min = frame_bars
            .iter()
            .map(|r| r.origin.x)
            .fold(f32::INFINITY, f32::min);
        let x_max = frame_bars
            .iter()
            .map(|r| r.origin.x)
            .fold(f32::NEG_INFINITY, f32::max);
        let x_spread = x_max - x_min;

        // Are the frames stepping in Y (distinct rows)?
        let y_values: Vec<f32> = frame_bars.iter().map(|r| r.origin.y).collect();
        let y_min = y_values.iter().copied().fold(f32::INFINITY, f32::min);
        let y_max = y_values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let y_spread = y_max - y_min;

        let stacked_as_vertical_rows =
            x_spread < SAME_X_EPS_LOGICAL && y_spread >= DISTINCT_Y_EPS_LOGICAL;

        assert!(
            !stacked_as_vertical_rows,
            "[P4.7.13b] the Frame Flame Graph stacks its {} outer `frame` \
             bars as full-width VERTICAL ROWS — they share one left \
             x-origin (X spread {:.2}px < {:.2}px) while stepping down in Y \
             (Y spread {:.2}px). §15.5 requires HORIZONTAL stacked bars \
             (frames along the time/duration X axis, nesting on the \
             orthogonal axis: outer bar = step, inner bars = \
             widgets/signals/effects), reading 'where did this frame's time \
             go' at a glance; CRATES.md L323 pins '60 horizontal `frame` \
             bars … parent-chain stacking'. The renderer re-zeroes the \
             X-origin per frame (flame_graph.rs:745-746) and advances \
             `block_origin_y` per frame (flame_graph.rs:716-722) — the \
             vertical-rows misread of 'horizontal stacked bars'. Lay the \
             frames out horizontally with depth/nesting as the stacking \
             axis.",
            frame_bars.len(),
            x_spread,
            SAME_X_EPS_LOGICAL,
            y_spread,
        );
    });
}

// ─── pane accessor ────────────────────────────────────────────────────────

/// Reach the `FrameFlameGraphPane` App root through the harness's runtime
/// arena and run `f` against it — the exact arena-downcast surface the
/// P4.4.2 / P4.7.1 / P4.7.13a witnesses use. The pane-render harness mounts
/// the pane AS the App root (`common/flame_witness.rs::new_pane_harness`),
/// so the `MAIN` runtime's root widget downcasts to `FrameFlameGraphPane`.
fn with_pane<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&FrameFlameGraphPane) -> R) -> R {
    let runtime = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<FrameFlameGraphPane>()
        .expect("[P4.7.13b] the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}
