//! Phase 5.4 (p5-4-02) — DevTools flat 2D `Splitter` 2D PLACEMENT. AP#15
//! band-aid-immune execution witness.
//!
//! # What it pins
//!
//! `build_core_split_view` (`window_widget.rs`) mounts an OUTER horizontal
//! `Splitter` (sizes `[0.45, 0.55]`) wrapping an INNER vertical `Splitter`
//! (sizes `[1/3, 1/3, 1/3]`) over the four §15.5 core leaf panes
//! (Phase 5.4 4-core reconcile, decision #1 — HitTestReplay rehomed to the
//! Cmd+N popup). Driving a real `DevToolsRoot` frame through the production
//! runtime must lay the four leaves out as a correct, NON-OVERLAPPING 2D
//! shape:
//!
//!   * `FrameFlameGraphPane` is the emphasized LEFT column — ~0.45 of the body
//!     width, spanning the FULL body height (a full-height left column);
//!   * `DirtyDiffPaneWidget` / `RepaintChainPaneWidget` / `SignalBacktracePane`
//!     stack in the ~0.55 RIGHT column as comparable vertical THIRDS;
//!   * all four are non-overlapping and each paints real pixels
//!     (`fill_pixel_count >= 1`).
//!
//! # Why band-aid-immune (AP#15)
//!
//! The observable is the four leaves' REAL solved `WidgetBounds` rects read
//! back off the arena after a driven production frame (`bounds_for_test_support`
//! + the `widget::paint` companion-Event `fill_pixel_count`), NOT a return
//! value / trace / flag. The assertions check the actual 2D geometry: left
//! column x-span vs right column x-span (non-overlap on x), the three trailing
//! panes stacked head-to-tail on y (non-overlap on y, comparable heights), and
//! the ~0.45 emphasized-column width fraction. A const-rename or a count trick
//! cannot satisfy these — only the real 2-`Splitter` 2D solve does.
//!
//! # AP#18 revert-replay
//!
//! Revert `build_core_split_view` to the 3 nested `SplitView` (or revert the
//! structural-placement size fix that lets the grow-leaf panes honor their
//! carved rect) → the four leaves overlap at full width / wrong proportions →
//! the non-overlap + fraction assertions re-RED.
//!
//! INTENTIONAL RED until phase5.4-splitter p5-4-02 lands the 2-`Splitter`
//! migration; gap `architectural_debt.md:1919` Entry 29 R4 +
//! `window_widget.rs` `build_core_split_view`. DO NOT delete / DO NOT
//! `#[ignore]` / DO NOT invert. Registry:
//! `docs/build/phase5.4-splitter/INDEX.md`.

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

/// A roomy window so the four §15.5 regions lay out with real extent.
const WINDOW_SIZE: Size = Size {
    width: 1280.0,
    height: 820.0,
};

/// The emphasized LEFT-column pane.
const FLAME: &str = "FrameFlameGraphPane";

/// The three TRAILING (right-column) panes, in §15.5 top-to-bottom order.
const TRAILING: [&str; 3] = [
    "DirtyDiffPaneWidget",
    "RepaintChainPaneWidget",
    "SignalBacktracePane",
];

/// One painted-leaf observation: resolved `type_name`, `fill_pixel_count`
/// (to prove it really drew), and its solved `WidgetBounds` rect.
struct LeafRender {
    type_name: String,
    fill_pixel_count: u64,
    rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
}

/// Drive ONE production paint frame of a freshly-constructed inspector and
/// return, for each of the four §15.5 core leaf panes that painted, its
/// resolved `type_name`, `fill_pixel_count`, and its real solved `Rect`.
fn leaf_renders() -> Vec<LeafRender> {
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

    let baseline =
        openapp_devtools::with_current_subscriber(|sub| sub.records().count()).unwrap_or(0);
    let _ = harness.tick();

    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let bounds = runtime.bounds_for_test_support();

    let all: [&str; 4] = [FLAME, TRAILING[0], TRAILING[1], TRAILING[2]];

    openapp_devtools::with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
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
                if !all.contains(&name) {
                    return None;
                }
                let rect = bounds.get(widget_id)?;
                Some(LeafRender {
                    type_name: name.to_string(),
                    fill_pixel_count,
                    rect,
                })
            })
            .collect::<Vec<LeafRender>>()
    })
    .unwrap_or_default()
}

/// Resolve the solved rect of the named leaf, requiring it painted >= 1 px.
fn rect_of(
    renders: &[LeafRender],
    name: &str,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    renders
        .iter()
        .find(|p| p.type_name.as_str() == name && p.fill_pixel_count >= 1)
        .map(|p| p.rect)
        .unwrap_or_else(|| {
            let painted: Vec<&str> = renders.iter().map(|p| p.type_name.as_str()).collect();
            panic!(
                "[p5-4-02 2D placement] core leaf {name} must paint (>= 1 px) AND \
                 have a solved WidgetBounds rect in one production frame at \
                 1280×820. Painted leaves this frame: {painted:?}"
            )
        })
}

/// Right edge (x) of a rect.
fn right(r: &openapp_geo::space::Rect<openapp_geo::space::Committed>) -> f32 {
    r.origin.x + r.size.width
}
/// Bottom edge (y) of a rect.
fn bottom(r: &openapp_geo::space::Rect<openapp_geo::space::Committed>) -> f32 {
    r.origin.y + r.size.height
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=DevTools build_core_split_view
// mounts an OUTER horizontal Splitter [0.45,0.55] over an INNER vertical
// Splitter [1/3,1/3,1/3] across the 4 core leaves, laid out NON-OVERLAPPING in
// the correct 2D shape through the production runtime solve; observable = the 4
// leaves' real solved WidgetBounds rects + fill counts.
#[test]
fn devtools_splitter_lays_out_four_core_leaves_in_2d_shape() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        let renders = leaf_renders();

        // ── Resolve the four leaf rects (each must paint with bounds). ──
        let flame = rect_of(&renders, FLAME);
        let t0 = rect_of(&renders, TRAILING[0]);
        let t1 = rect_of(&renders, TRAILING[1]);
        let t2 = rect_of(&renders, TRAILING[2]);

        // ── (1) Flame is the LEFT column; the trailing three are the RIGHT
        //    column — non-overlapping on x. Flame's right edge must be <= each
        //    trailing pane's left edge (within EPS), i.e. a clean column split.
        const EPS: f32 = 1.5;
        for (name, tr) in TRAILING.iter().zip([&t0, &t1, &t2]) {
            assert!(
                right(&flame) <= tr.origin.x + EPS,
                "[p5-4-02 2D placement] the emphasized FrameFlameGraph LEFT column \
                 must NOT overlap the trailing RIGHT column on x: flame right edge \
                 = {} must be <= {name} left edge = {} (EPS {EPS}). flame={flame:?} \
                 {name}={tr:?}",
                right(&flame),
                tr.origin.x
            );
        }

        // ── (2) The trailing three share the RIGHT column (same x-origin) and
        //    stack head-to-tail on y (non-overlapping vertical thirds). ──
        for (name, tr) in TRAILING.iter().zip([&t0, &t1, &t2]) {
            assert!(
                (tr.origin.x - t0.origin.x).abs() < EPS,
                "[p5-4-02 2D placement] trailing pane {name} must share the RIGHT \
                 column x-origin {} (got {}). The three trailing panes are stacked \
                 in ONE column. {name}={tr:?}",
                t0.origin.x,
                tr.origin.x
            );
        }
        assert!(
            bottom(&t0) <= t1.origin.y + EPS,
            "[p5-4-02 2D placement] DirtyDiff must stack ABOVE RepaintChain (no \
             y-overlap): DirtyDiff bottom = {} must be <= RepaintChain top = {}. \
             t0={t0:?} t1={t1:?}",
            bottom(&t0),
            t1.origin.y
        );
        assert!(
            bottom(&t1) <= t2.origin.y + EPS,
            "[p5-4-02 2D placement] RepaintChain must stack ABOVE SignalBacktrace \
             (no y-overlap): RepaintChain bottom = {} must be <= SignalBacktrace \
             top = {}. t1={t1:?} t2={t2:?}",
            bottom(&t1),
            t2.origin.y
        );

        // ── (3) Flame spans the FULL body height (a full-height left column):
        //    its height >= each trailing third's height by a comfortable margin
        //    (the three thirds sum to ~the flame height). ──
        let trailing_heights = [t0.size.height, t1.size.height, t2.size.height];
        let max_third = trailing_heights.iter().cloned().fold(0.0_f32, f32::max);
        assert!(
            flame.size.height > max_third * 1.8,
            "[p5-4-02 2D placement] FrameFlameGraph is a FULL-HEIGHT left column, \
             so its height ({}) must exceed any single trailing third ({max_third}) \
             by a wide margin (the three thirds partition the same body height). \
             flame={flame:?} trailing heights={trailing_heights:?}",
            flame.size.height
        );

        // ── (4) The flame column occupies ~0.45 of the COMBINED body width
        //    (flame width / (flame width + trailing column width)). The OUTER
        //    Splitter sizes are [0.45, 0.55], so the emphasized column is the
        //    LARGER-than-default-even but still the minority-width column. ──
        let body_w = flame.size.width + t0.size.width;
        let flame_frac = flame.size.width / body_w;
        assert!(
            (flame_frac - 0.45).abs() < 0.06,
            "[p5-4-02 2D placement] the emphasized FrameFlameGraph column must \
             occupy ~0.45 of the body width (the OUTER Splitter's [0.45, 0.55] \
             weights). Measured flame width fraction = {flame_frac:.4} (flame \
             width {} of combined body width {body_w}).",
            flame.size.width
        );

        // ── (5) The three trailing thirds are COMPARABLE (max/min height ratio
        //    near 1.0 — the INNER Splitter's even [1/3, 1/3, 1/3]). ──
        let max_h = trailing_heights.iter().cloned().fold(f32::MIN, f32::max);
        let min_h = trailing_heights.iter().cloned().fold(f32::MAX, f32::min);
        assert!(
            min_h > 0.0 && max_h / min_h < 1.5,
            "[p5-4-02 2D placement] the three trailing panes must be comparable \
             vertical thirds (max/min height ratio < 1.5 — the INNER Splitter's \
             even [1/3, 1/3, 1/3]). Heights = {trailing_heights:?}, ratio = {:.3}.",
            max_h / min_h
        );
    });
}
