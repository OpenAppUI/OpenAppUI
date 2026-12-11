//! P4.7-REDx — AP#15 RED structure-witness: the inspector's nested
//! `SplitView` lays out its FOUR TRAILING (non-emphasized) §15.5 core panes
//! with COMPARABLE proportions, not as a degenerate geometric series.
//!
//! # Why this is RED at HEAD (the genuine broken behavior)
//!
//! `build_core_split_view` (crates/openapp-devtools/src/inner/window_widget.rs
//! :155-172) nests four `SplitView`s and never calls `.split(...)` on ANY of
//! them, so EVERY level uses the `SplitView::new` default fraction `0.5`
//! (crates/openapp-widgets/src/sidebar.rs:1424-1435; `min_leading` /
//! `min_trailing` both default `0.0`, so nothing floors the trailing regions).
//! The tree is:
//!
//! ```text
//! SplitView(FrameFlameGraph | <stack>)            .Horizontal  frac 0.5
//!   <stack> = SplitView(DirtyDiff | <rest1>)       .Vertical    frac 0.5
//!     <rest1> = SplitView(RepaintChain | <rest2>)  .Vertical    frac 0.5
//!       <rest2> = SplitView(HitTestReplay | SignalBacktrace) .Vertical frac 0.5
//! ```
//!
//! The four TRAILING panes — DirtyDiff, RepaintChain, HitTestReplay,
//! SignalBacktrace — are meant to be co-resident PEERS (§15.5 "see the cascade
//! root WHILE reading the flame graph"). But because each nested vertical split
//! halves the remaining column at 0.5, they form a geometric series of the
//! body-column height:
//!
//!   DirtyDiff     = 0.5    of the column   (~23.1% of the window)
//!   RepaintChain  = 0.25   of the column   (~11.5% of the window)
//!   HitTestReplay = 0.125  of the column   (~ 5.8% of the window)
//!   SignalBacktrace = 0.125 of the column  (~ 5.8% of the window)
//!
//! max/min trailing-pane AREA ratio = 4.0 (empirically 0.5/0.125), and the
//! bottom two panes are crammed to ~1/8 of the column. That is the reported
//! lopsided layout: four panes that should be comparable peers span a 4×
//! range, the smallest at ~5.8% of the window.
//!
//! The math lives in `SplitView::compute_split_rects` / `clamp_leading_extent`
//! (sidebar.rs:1494-1539): leading extent = `frac.clamp(0,1) * extent`, default
//! `frac = 0.5`.
//!
//! # What production fix flips it GREEN
//!
//! Set the three nested trailing `.split()` fractions in `build_core_split_view`
//! so the four trailing panes divide the column EVENLY:
//!   * outer trailing split `.split(0.25)`  → DirtyDiff gets 0.25
//!   * next `.split(1/3)`                    → RepaintChain gets 0.25 (1/3 of 0.75)
//!   * innermost `.split(0.5)`               → HitTestReplay/SignalBacktrace 0.25 each
//!     → 0.25 / 0.25 / 0.25 / 0.25, max/min area ratio = 1.0. Any fix making the
//!     four trailing peers comparable (ratio near 1.0) greens this; the geometric
//!     0.5/0.25/0.125/0.125 (ratio 4.0) is the defect.
//!
//! The FrameFlameGraph being the LARGEST / emphasized region is INTENDED
//! (p4-7-9a-1 card L160-165: the flame graph is "the *emphasized* pane — the
//! leading / largest split region"), so this witness deliberately EXCLUDES the
//! flame graph from the ratio and asserts only on the four trailing peers. That
//! makes the fix unambiguous: balance the trailing column, keep the flame graph
//! emphasized.
//!
//! # Why this is a BAND-AID-IMMUNE structure/pixel witness (AP#15)
//!
//! It drives a freshly-constructed `DevToolsRoot` through the PRODUCTION
//! runtime path (`WidgetApp::draw → Runtime::layout → Runtime::paint →
//! paint_subtree`) via `HeadlessHarness` at a roomy 1280×820, then reads the
//! REAL rendered geometry: each pane's actual painted `Rect` via
//! `runtime.bounds_for_test_support().get(id)`, resolving each painted
//! `widget_id` to its `type_name` through `runtime.arena()` (the exact readback
//! shape of `p4_7_9a_split_view_five_regions_pixel_witness.rs`). It asserts on
//! Rect AREAS — never a return value / state getter / span-fired proxy. A
//! const-rename or count trick cannot satisfy it: only correcting the SplitView
//! split fractions in `build_core_split_view` flips it. No
//! `open_secondary_window` (the documented single-runtime blind spot).

#![forbid(unsafe_code)]

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::WidgetApp;
use std::num::NonZeroU64;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// SEAM-TEST-TAXONOMY: kind=production-shape-structure-witness; mechanism=five_core_panes_have_comparable_proportions_not_geometric_series; surface=devtools-splitview; owner=p4_7_redx; asserts=trailing_four_pane_area_ratio_<=1.5_at_1280x820

/// Roomy window so all five §15.5 regions lay out with real extent (the
/// nested vertical splits need height to expose the geometric series).
const WINDOW_SIZE: Size = Size {
    width: 1280.0,
    height: 820.0,
};

// The emphasized (leading / largest) §15.5 pane is `FrameFlameGraphPane`
// (flame_graph.rs:1000). It is deliberately EXCLUDED from the trailing-peer
// ratio below because the 9a-1 card (L160-165) intends it to be the largest
// region — only the four trailing peers are asserted comparable.

/// The THREE TRAILING (non-emphasized) §15.5 core panes that must be
/// co-resident PEERS with comparable proportions (Phase 5.4 4-core reconcile,
/// decision #1 — HitTestReplay rehomed to the Cmd+N popup, so the trailing
/// column is now three even thirds, not four). Source of truth for each
/// `type_name`:
///   DirtyDiffPaneWidget     — dirty_diff.rs:544
///   RepaintChainPaneWidget  — repaint_chain.rs:513
///   SignalBacktracePane     — signal_backtrace.rs:238
const TRAILING_FOUR_PANES: [&str; 3] = [
    "DirtyDiffPaneWidget",
    "RepaintChainPaneWidget",
    "SignalBacktracePane",
];

/// All four §15.5 core panes (emphasized flame graph + the three trailing
/// peers), used by the non-vacuity guard: every core pane must have a bounds
/// entry AND have painted >= 1 pixel this frame.
const FIVE_CORE_PANES: [&str; 4] = [
    "FrameFlameGraphPane",
    "DirtyDiffPaneWidget",
    "RepaintChainPaneWidget",
    "SignalBacktracePane",
];

/// One painted-surface observation extracted from the trace ring for a single
/// frame: the resolved `type_name`, the runtime-attributed `fill_pixel_count`
/// (to prove the pane really drew, not just walked), and its rendered `Rect`
/// read back from `WidgetBounds` (the real laid-out geometry).
struct PaneRender {
    type_name: String,
    fill_pixel_count: u64,
    rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
}

/// Drive ONE production paint frame of a freshly-constructed inspector at
/// 1280×820 and return, for each §15.5 core pane that painted, its resolved
/// `type_name`, its `fill_pixel_count`, and its real rendered `Rect`.
///
/// Mirrors `paints_in_one_frame` in
/// `p4_7_9a_split_view_five_regions_pixel_witness.rs`, but additionally reads
/// each painted widget's rendered `Rect` via `bounds_for_test_support()`.
fn core_pane_renders() -> Vec<PaneRender> {
    // Freshly-constructed inspector — no set_active_tab cycling. The nested
    // SplitView lays out all five core panes co-resident in one frame.
    let root = || {
        WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        }))
    };
    let app = openapp_devtools::in_instrument_palette(WidgetApp::new(root));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };

    // Snapshot the shared subscriber's record count BEFORE the frame so we
    // compute only THIS tick's paint records (install_devtools' OnceLock makes
    // the subscriber accumulate across all tests in the process).
    let baseline =
        openapp_devtools::with_current_subscriber(|sub| sub.records().count()).unwrap_or(0);

    // Drive one production frame:
    //   WidgetApp::draw(MAIN, ...) → Runtime::layout → Runtime::paint →
    //   paint_subtree(root) → paint_subtree(each laid-out pane via children()).
    let _ = harness.tick();

    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    // The Layout→Bounds post-consumer sidecar: each laid-out widget's real
    // rendered Rect. This is the genuine geometry the SplitView produced.
    let bounds = runtime.bounds_for_test_support();

    openapp_devtools::with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            // COMPANION Event record (carries fill_pixel_count), NOT the
            // SpanEnter emitted unconditionally before the paint body — that
            // would prove only "walked", not "painted pixels".
            .filter(|r| r.kind == TraceKind::Event && r.name == "widget::paint")
            .filter_map(|r| {
                let widget_id_field = r.fields.iter().find_map(|(k, v)| {
                    if k == "widget_id" {
                        if let OwnedFieldValue::U64(n) = v {
                            return NonZeroU64::new(*n);
                        }
                    }
                    None
                })?;
                let fill_pixel_count = r
                    .fields
                    .iter()
                    .find_map(|(k, v)| {
                        if k == "fill_pixel_count" {
                            if let OwnedFieldValue::U64(n) = v {
                                return Some(*n);
                            }
                        }
                        None
                    })
                    .unwrap_or(0);
                let widget_id = WidgetId::from_raw(widget_id_field);
                let widget = arena.get(widget_id)?;
                let name = widget.type_name();
                if !FIVE_CORE_PANES.contains(&name) {
                    return None;
                }
                // Read the REAL rendered Rect from the Layout→Bounds sidecar.
                let rect = bounds.get(widget_id)?;
                Some(PaneRender {
                    type_name: name.to_string(),
                    fill_pixel_count,
                    rect,
                })
            })
            .collect::<Vec<PaneRender>>()
    })
    .unwrap_or_default()
}

/// The rendered area (logical px²) of a pane's Rect.
fn area(r: &openapp_geo::space::Rect<openapp_geo::space::Committed>) -> f32 {
    r.size.width * r.size.height
}

/// AP#15 RED structure-witness: the four TRAILING §15.5 core panes
/// (DirtyDiff / RepaintChain / HitTestReplay / SignalBacktrace) must be laid
/// out with COMPARABLE proportions — not the degenerate 0.5/0.25/0.125/0.125
/// geometric series the all-default-0.5 nested SplitView produces.
///
/// RED at HEAD: `build_core_split_view` (window_widget.rs:155-172) nests
/// SplitViews all at the default 0.5 fraction → trailing geometric series
/// (measured ~23.1/11.5/5.8/5.8% of the window, max/min area ratio = 4.0).
/// GREEN when the production fix sets the three nested trailing `.split()`
/// fractions (0.25, 1/3, 0.5) so the four panes divide evenly (ratio ~1.0).
#[test]
fn devtools_splitview_trailing_four_panes_have_comparable_proportions() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        let renders = core_pane_renders();

        // ── Non-vacuity guard ──────────────────────────────────────────────
        // Every one of the five §15.5 core panes must have a bounds entry AND
        // have painted >= 1 pixel this frame. If any is missing, the harness/
        // readback is broken (or the SplitView did not mount) and the ratio
        // assertion below would be meaningless — so fail LOUDLY here instead of
        // passing/failing vacuously. (With the 9a mount landed this guard is
        // satisfied; it does not mask the trailing-imbalance RED reason.)
        let mut missing: Vec<&str> = Vec::new();
        for pane in FIVE_CORE_PANES {
            let painted_with_bounds = renders
                .iter()
                .any(|p| p.type_name.as_str() == pane && p.fill_pixel_count >= 1);
            if !painted_with_bounds {
                missing.push(pane);
            }
        }
        let painted_names: Vec<&str> = renders.iter().map(|p| p.type_name.as_str()).collect();
        assert!(
            missing.is_empty(),
            "[non-vacuity] all FIVE §15.5 core panes must paint (>= 1 px) AND \
             have a WidgetBounds rect in one production frame at 1280×820 — \
             else the harness/readback is broken (or the SplitView did not \
             mount), not the trailing-pane balance. MISSING: {missing:?}. \
             Painted this frame: {painted_names:?}."
        );

        // Resolve each trailing pane's rendered Rect (the non-vacuity guard
        // above guarantees each is present and painted).
        let mut trailing_rects: Vec<(
            &str,
            openapp_geo::space::Rect<openapp_geo::space::Committed>,
        )> = Vec::new();
        for pane in TRAILING_FOUR_PANES {
            let rect = renders
                .iter()
                .find(|p| p.type_name.as_str() == pane && p.fill_pixel_count >= 1)
                .map(|p| p.rect)
                .expect("guard above proved every trailing pane painted with bounds");
            trailing_rects.push((pane, rect));
        }

        let areas: Vec<(&str, f32)> = trailing_rects
            .iter()
            .map(|(name, r)| (*name, area(r)))
            .collect();
        let max_area = areas.iter().map(|(_, a)| *a).fold(f32::MIN, f32::max);
        let min_area = areas.iter().map(|(_, a)| *a).fold(f32::MAX, f32::min);
        assert!(
            min_area > 0.0,
            "[non-vacuity] a trailing pane has zero rendered area: {areas:?}"
        );
        let ratio = max_area / min_area;

        let window_area = WINDOW_SIZE.width * WINDOW_SIZE.height;

        // ── PRIMARY (load-bearing) assertion ────────────────────────────────
        // The four trailing peers must have COMPARABLE areas. RED at HEAD:
        // the all-default-0.5 nested SplitView gives 0.5/0.25/0.125/0.125 of
        // the column → max/min area ratio = 4.0. GREEN only when the nested
        // vertical fractions are corrected so the four stack evenly (ratio
        // ~1.0). A const-rename / count trick cannot satisfy this — only
        // correcting the SplitView split fractions in build_core_split_view.
        assert!(
            ratio <= 1.5,
            "[P4.7-REDx SplitView proportions — ARCH §15.5; p4-7-9a-1 card \
             AC-1 'five distinct co-resident NON-DEGENERATE regions'] the four \
             TRAILING §15.5 core panes (DirtyDiff / RepaintChain / \
             HitTestReplay / SignalBacktrace) must be laid out with COMPARABLE \
             proportions (max/min rendered-area ratio <= 1.5), but they form a \
             degenerate geometric series. Measured trailing areas (px²): \
             {areas:?} → max/min ratio = {ratio:.3}. \
             RED at HEAD because build_core_split_view \
             (window_widget.rs:155-172) nests SplitViews ALL at the default \
             0.5 fraction (no .split() override anywhere) → the trailing column \
             is halved at every level (0.5/0.25/0.125/0.125 of the column). \
             GREEN when the production fix sets the three nested trailing \
             .split() fractions (0.25, 1/3, 0.5) so the four panes divide \
             evenly (ratio ~1.0). NOTE the FrameFlameGraph being largest is \
             INTENDED and is deliberately EXCLUDED from this ratio."
        );

        // ── SECONDARY guard: absolute floor ─────────────────────────────────
        // Pin the smallest trailing pane to a non-degenerate share of the
        // window. At HEAD the bottom two panes are ~5.8% of the window; the
        // even split puts each trailing pane at ~ (full body height /4) ×
        // (half body width) ≈ 17–18% of the window, so a 12% floor is RED at
        // HEAD and comfortably GREEN after the fix.
        let smallest_share = min_area / window_area;
        assert!(
            smallest_share >= 0.12,
            "[P4.7-REDx SplitView proportions — secondary floor] the SMALLEST \
             trailing §15.5 pane must occupy >= 12% of the window, but it is \
             only {pct:.1}% (area {min_area:.0} px² of {window_area:.0} px²). \
             RED at HEAD because the geometric series crams the bottom two \
             trailing panes to ~5.8% of the window (1/8 of the body column). \
             GREEN when the trailing four divide evenly (each ~1/4 of the \
             body column). Trailing areas (px²): {areas:?}.",
            pct = smallest_share * 100.0
        );
    });
}
