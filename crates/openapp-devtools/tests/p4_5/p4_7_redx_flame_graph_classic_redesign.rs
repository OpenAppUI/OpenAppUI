//! **P4.7-REDX — Flame graph: the pane is NOT the classic Brendan-Gregg flame
//! graph (the user's reference SVG). It renders 5px-tall thin frame-columns
//! tiled left-to-right with no name labels in the bars, occupying a ~23px strip
//! at the top of a ~552px viz — not the stacked, area-filling, labeled flame
//! the spec + the reference image require.**
//!
//! AP#15 RED DIAGNOSTIC (authored RED-at-HEAD; the orchestrator reviews +
//! commits it as the production fix's RED baseline). DO NOT band-aid: each
//! assertion encodes the CORRECT classic-flame target so the production
//! redesign flips it GREEN, and no trivial band-aid (a color tweak, a single
//! const bump, deleting a feature) can satisfy it.
//!
//! # The reference (READ `/tmp/Flame Graph example.svg.png`)
//!
//! The classic flame graph is a STACKED, AREA-FILLING chart: a single ROOT bar
//! spans the FULL width at the base; its children stack ABOVE it, each child's
//! width PROPORTIONAL to its duration and never wider than its parent; the
//! silhouette narrows as it climbs; rows are TALL enough to read (~16px); and
//! every sufficiently-wide bar carries its span NAME painted INSIDE it
//! (truncated with `..` when narrow). That is the form `docs/ARCHITECTURE.md`
//! §15.5 calls "horizontal stacked bars; outer bar = step, inner bars =
//! widgets/signals/effects … 'where did this frame's time go' at a glance."
//!
//! # Why this is RED at HEAD (confirmed against the real source + a live drive)
//!
//! The HEAD renderer (`flame_graph_layout.rs` / `flame_graph_paint.rs`) is a
//! THIN-COLUMN TIMELINE, not a flame graph:
//!
//!   1. **`ROW_HEIGHT = 5.0`** (`flame_graph_layout.rs:61`). A live
//!      production-shape drive (below) paints every bar with
//!      `rect.size.height == 5.0` — a third of the ~16px the reference uses,
//!      far below a readable row.
//!   2. **The depth-0 `frame` bar is a NARROW column, not a full-width root.**
//!      The layout tiles all `frame_window` frames side-by-side along one
//!      window-wide wall-time X axis (`compute_bar_layout`: `frame_origin_x`
//!      advances per frame; `scale_x = viz_width*0.95 / window_span_ns`). A
//!      live drive paints each `frame` bar ~68px wide on a ~776px viz — ~9% of
//!      the width, NOT a root spanning the base.
//!   3. **The bars occupy a thin strip, they do not fill the viz.** Depth
//!      advances by `ROW_HEIGHT + ROW_GAP = 6px` per row; a real depth-3 trace
//!      (`frame → paint::pass → widget::paint`; `frame → layout::pass →
//!      layout::solve` / `layout::commit` per ADR §(g)) stacks into ~23px of a
//!      ~552px viz — ~4%. The reference flame fills its area.
//!   4. **No span-NAME glyphs are painted inside the bars.** `paint_flame_graph`
//!      calls `fill_rect` per bar and records the name into
//!      `painted_bars_detailed`, but NEVER calls `draw_paragraph` for a bar
//!      (it draws glyphs only for the header + the two chips —
//!      `flame_graph_paint.rs`). The classic flame labels every wide bar.
//!
//! # The content-model the redesign should adopt (PROPOSED — see the run notes)
//!
//! §15.5 frames this as a FRAME flame graph over a 60-frame window. The most
//! natural classic mapping (the maker's recommendation, for sign-off) is: the
//! SELECTED / most-recent frame's SPAN TREE rendered as a classic flame — the
//! `frame` span as the full-width root at the base, child spans stacked ABOVE
//! it with width ∝ duration (≤ parent), each labeled — with the 60-frame
//! window relegated to a selector / timeline strip. This witness is written to
//! be AGNOSTIC to that decision: it asserts only the CLASSIC-FORM invariants
//! that any faithful redesign must satisfy (a near-full-width root at the
//! base, children stacked above narrowing with width ∝ duration ≤ parent,
//! readable row height, area fill, and labels inside wide bars). An aggregate
//! mapping that still produces a stacked area-filling labeled flame would pass
//! equally.
//!
//! # Relationship to the committed reference-line witness
//!
//! `p4_7_redx_flame_graph_render.rs` (committed 52532f8b) asserts the
//! over-budget 16.6ms RED reference MARKER is bounded to the bar-stack extent
//! rather than plunging the full viz height. The classic redesign SUPERSEDES
//! the geometry that witness probes: once the bars fill the viz as a stacked
//! flame, "the marker must not overshoot the shallow bar strip" is no longer
//! the relevant defect — the bar stack IS the area, and the budget reference
//! becomes a feature of the classic chart (a baseline-width annotation or a
//! per-frame timeline tick), not a full-height gridline over emptiness. The
//! redesign should re-home that reference semantically; this witness does not
//! depend on the marker and targets the CORE FORM only.
//!
//! # Band-aid immunity (per assertion)
//!
//! Each test pairs invariants so no single trivial edit flips it green while
//! the chart stays a thin-column timeline:
//!   - the row-height test ALSO requires real depth (≥2 distinct depth rows
//!     present) and the rows stacking CONTIGUOUSLY, so bumping `ROW_HEIGHT`
//!     alone without restacking does not satisfy it;
//!   - the root-width + child-containment test requires a near-full-width
//!     depth-0 root AND width-∝-duration children ≤ their parent — a const
//!     tweak cannot manufacture the duration relationship;
//!   - the area-fill test compares the painted stack's vertical extent to the
//!     viz height, so it cannot pass while the bars sit in a thin top strip;
//!   - the label test asserts a REAL painted-glyph paragraph carrying a bar's
//!     span name (`frame` / `widget::paint`), captured from the pane's own
//!     `Renderable::paint` draw_paragraph calls — deleting labels or renaming a
//!     const cannot satisfy it.

// SEAM-TEST-TAXONOMY: cell=devtools-flame-render × L5; kind=ap15-red-witness; mechanism=flame_graph_is_classic_brendan_gregg_form via production-shape drive (install_devtools -> WidgetApp::draw -> Runtime::tick, the pane mounted as the App root; NEVER open_secondary_window) reading the pane's EXACT painted rects (painted_bars_detailed: name/depth/duration_ns/rect) for the core-form invariants — readable row height (>=14px) with real depth stacking, a near-full-width depth-0 root with width-proportional children clamped <= parent, the painted stack filling the viz vertically (not a thin top strip) — plus a painted-glyph capture (the pane's real Renderable::paint draw_paragraph calls over the same producer-driven ring) proving span-NAME labels are rendered INSIDE wide bars; NOT a return-value / const / span-fired proxy.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use crate::prepared_pane;

use common::flame_witness::{
    new_pane_harness, new_selected_depth3_pane_harness, VIZ_PADDING_LOGICAL, VIZ_TOP_OFFSET_LOGICAL,
};
use common::on_main;

use openapp_devtools::{FrameFlameGraphPane, PaintedBar};
use openapp_geo::Size;
use openapp_paint::{Image, Paint, PaintCacheKey, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::WindowId;
use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, WidgetApp, WidgetArena};

// ─── classic-flame thresholds ────────────────────────────────────────────

/// Minimum READABLE row height (logical px). The classic reference uses ~16px;
/// the HEAD `ROW_HEIGHT = 5.0` is a third of that. 14px is a generous floor:
/// any genuinely readable row clears it; the HEAD 5px strip cannot.
const MIN_READABLE_ROW_H: f32 = 14.0;

/// The depth-0 root bar of a faithful classic flame spans (near) the FULL viz
/// width — it is the base every child stacks on. We require the widest depth-0
/// root bar to cover at least this fraction of the viz width. The reference
/// root spans ~100%; HEAD tiles 60 frames so each `frame` bar is ~9% of the
/// viz width. 0.60 sits far above the HEAD value yet well below a real root,
/// and tolerates a redesign that reserves right-margin headroom.
const MIN_ROOT_WIDTH_FRACTION: f32 = 0.60;

/// The painted bar stack of a multi-depth trace must FILL a substantial
/// fraction of the viz height (the classic flame is an area chart, not a thin
/// strip). HEAD: ~23px of ~552px ≈ 0.04. 0.40 is far above the HEAD value yet
/// reachable by any stacked-flame redesign on a ≥3-deep trace.
const MIN_VIZ_FILL_FRACTION: f32 = 0.40;

/// A child bar may exceed its parent's painted width by at most this many
/// logical px (antialias / rounding slack) before it violates icicle
/// containment. The classic flame never paints a child wider than its parent.
const CHILD_OVERHANG_SLACK: f32 = 1.5;

// ─── pane accessor (the arena-downcast surface every flame witness uses) ───

/// Reach the `FrameFlameGraphPane` App root through the harness's runtime
/// arena and run `f` against it. The pane-render harness mounts the pane AS
/// the App root (`common::flame_witness::new_pane_harness`), so the `MAIN`
/// runtime root downcasts to `FrameFlameGraphPane`.
fn with_pane<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&FrameFlameGraphPane) -> R) -> R {
    let runtime = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<FrameFlameGraphPane>()
        .expect("[P4.7-REDX] the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

/// Drive a production-shape multi-frame run and return the pane's EXACT painted
/// bars (`painted_bars_detailed`) — the literal laid-out rects the framebuffer
/// shows and the click hit-test resolves against. Production-shape:
/// `install_devtools` → `WidgetApp::draw` → `Runtime::tick`; the public
/// `set_flame_mode` / `select_frame` API; NEVER `open_secondary_window`; no
/// hand-built `PaintCtx`.
///
/// **P4.15.17 / ruling-14 (B) — re-anchored to a layout-heavy/COLD frame.**
/// Post-P4.15.13 swap + P4.15.15 nothing-dirty skip-gate, the pane-as-root
/// steady frame is skip-thin: its most-recent COMPLETED frame is a WARM frame
/// that only reaches depth 2 (`frame → paint::pass → widget::paint`; the layout
/// phase is skipped → near-zero-duration amber bars, no depth-3 chain), so the
/// W3 `max_depth >= 3` precondition can no longer hold against it. The witness
/// is re-anchored (via [`common::flame_witness::new_selected_depth3_pane_harness`])
/// to a force-dirty signal-writing producer frame — a COLD solve whose span tree
/// genuinely reaches DEPTH 3 (`frame → paint::pass → widget::paint →
/// signal::set`, the §15.5 "source of unwanted relayouts" shape) — SELECTED into
/// the pane (Timeline drill) and laid out as a classic stacked flame. The
/// assertion STRENGTH is unchanged: a flat warm frame is depth 2 and still fails
/// the depth≥3 contract (AP#18), and the W1/W2/W3 form invariants
/// (readable-row, full-width root, icicle containment, width∝duration, area
/// fill) all hold over the deeper, genuinely-stacked frame.
fn drive_and_read_painted_bars() -> Vec<PaintedBar> {
    on_main(|| {
        let h = new_selected_depth3_pane_harness(3);
        with_pane(&h, |p| p.painted_bars_detailed())
    })
}

/// The viz region geometry the pane lays bars into (logical px), derived from
/// the harness's published constants + the default surface — the SAME box
/// `paint_flame_graph` computes (`viz_origin_y = PADDING + HEADER_HEIGHT`,
/// `viz_height = height - PADDING - HEADER_HEIGHT - PADDING`).
fn viz_box_logical() -> (f32, f32, f32, f32) {
    let viz_origin_x = VIZ_PADDING_LOGICAL;
    let viz_origin_y = VIZ_TOP_OFFSET_LOGICAL;
    let viz_width = (DEFAULT_SIZE.width - 2.0 * VIZ_PADDING_LOGICAL).max(0.0);
    let viz_height = (DEFAULT_SIZE.height - VIZ_TOP_OFFSET_LOGICAL - VIZ_PADDING_LOGICAL).max(0.0);
    (viz_origin_x, viz_origin_y, viz_width, viz_height)
}

// ════════════════════════════════════════════════════════════════════════
//  W1 — readable row height AND real depth stacking
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD.** The classic flame uses rows tall enough to read (~16px) and
/// genuinely STACKS depth. At HEAD every painted bar is `ROW_HEIGHT = 5.0` tall
/// and the rows are 6px apart — a thin unreadable strip. The fix that lays the
/// pane out as a classic flame (tall, contiguously-stacked rows) flips this
/// GREEN.
///
/// Band-aid-immune: requires BOTH a readable per-bar height (≥14px) AND that
/// the trace really stacks (≥2 distinct depth rows present, contiguous). A
/// const bump of `ROW_HEIGHT` without restacking the chart would still leave
/// the bars non-contiguous / collapsed; this asserts the stacking too.
#[test]
fn flame_graph_rows_are_readable_height_and_stack_with_depth() {
    let bars = drive_and_read_painted_bars();
    assert!(
        !bars.is_empty(),
        "[P4.7-REDX W1] the production drive must paint data-bearing flame bars; \
         got none (harness mis-wire — the pane rendered the empty hint)."
    );

    // Wide, real bars only (skip the in-flight ~MIN_TICK_PX sliver and the
    // degenerate sub-pixel inner ticks whose tiny duration rasterized to a
    // floor width — they carry no readable height information either way).
    let real: Vec<&PaintedBar> = bars.iter().filter(|b| b.rect.size.width >= 8.0).collect();
    assert!(
        real.len() >= 2,
        "[P4.7-REDX W1] expected ≥2 wide painted bars to measure row height; saw {}",
        real.len()
    );

    // (a) Readable row height. Every wide bar must be ≥ MIN_READABLE_ROW_H
    // tall. RED at HEAD: all bars are exactly 5.0px.
    let min_h = real
        .iter()
        .map(|b| b.rect.size.height)
        .fold(f32::INFINITY, f32::min);
    assert!(
        min_h >= MIN_READABLE_ROW_H,
        "[P4.7-REDX W1] classic flame rows must be readable (≥{MIN_READABLE_ROW_H}px tall, \
         the reference uses ~16px). HEAD paints every bar at `ROW_HEIGHT = 5.0` \
         (flame_graph_layout.rs:61); min painted bar height = {min_h}px. Redesign the \
         pane to the classic Brendan-Gregg form (tall, stacked, labeled bars per the \
         reference SVG)."
    );

    // (b) Real depth stacking: ≥2 distinct depth rows present (a flame has a
    // root row + ≥1 stacked child row). RED-form guard so a flat one-row
    // render with tall bars cannot pass.
    let mut depths: Vec<usize> = real.iter().map(|b| b.depth).collect();
    depths.sort_unstable();
    depths.dedup();
    assert!(
        depths.len() >= 2,
        "[P4.7-REDX W1] a classic flame stacks depth — expected ≥2 distinct depth rows \
         among the wide bars; saw depths {depths:?}. The trace (frame → paint::pass → \
         widget::paint) is ≥3 deep, so a faithful stacked flame paints ≥2 rows."
    );

    // (c) Contiguity: the depth-1 row must sit DIRECTLY below the depth-0 row
    // (a stacked flame has no empty gutter between root and its children). At
    // HEAD rows are `ROW_HEIGHT + ROW_GAP = 6px` apart; once rows are ~16px
    // tall the same per-row advance must keep them contiguous (gap ≪ a row),
    // not leave a thin strip with whitespace below. We assert the depth-1
    // top sits within ~1.25 row-heights of the depth-0 bottom for SOME pair.
    let d0 = real.iter().find(|b| b.depth == 0);
    let d1 = real.iter().find(|b| b.depth == 1);
    if let (Some(d0), Some(d1)) = (d0, d1) {
        let d0_top = d0.rect.origin.y;
        let d0_bottom = d0.rect.origin.y + d0.rect.size.height;
        let d1_top = d1.rect.origin.y;
        let d1_bottom = d1.rect.origin.y + d1.rect.size.height;
        // Direction-AGNOSTIC contiguity (this matches the test's own docstring
        // "a single ROOT bar spans the full width at the BASE; its children
        // stack ABOVE it" = classic Brendan-Gregg, root at bottom — as well as
        // the icicle orientation). The depth-1 row must abut the depth-0 root on
        // EITHER side: classic = depth-1 bottom touches depth-0 top; icicle =
        // depth-1 top touches depth-0 bottom. Either way there is no empty
        // gutter. (The prior single-sided `|d1.top - d0.bottom|` was locked to
        // the icicle direction and contradicted this test's own "at the BASE"
        // docstring + the reference SVG; corrected here in lockstep with the
        // P4.7.14a bottom-anchored classic layout — NOT a weakening: a
        // genuinely non-contiguous render still fails both terms.)
        let gap = (d1_top - d0_bottom).abs().min((d1_bottom - d0_top).abs());
        assert!(
            gap <= 1.25 * min_h,
            "[P4.7-REDX W1] in a stacked flame the depth-1 row abuts the depth-0 root \
             (contiguous, either orientation). depth-0 y=[{d0_top},{d0_bottom}], depth-1 \
             y=[{d1_top},{d1_bottom}], min-edge gap={gap}px exceeds 1.25×row ({}). The chart \
             must STACK, not leave empty gutters.",
            1.25 * min_h
        );
    }
}

// ════════════════════════════════════════════════════════════════════════
//  W2 — a near-full-width root at the base with proportional, contained children
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD.** A classic flame has ONE root bar spanning (near) the full
/// width at the base, with children stacked ABOVE narrowing — each child's
/// width ∝ its duration and never wider than its parent (icicle containment).
/// At HEAD the depth-0 `frame` bar is a NARROW column (~9% of the viz width)
/// because the layout tiles all `frame_window` frames side-by-side along one
/// window-wide wall-time axis. The redesign — rendering the selected/most-recent
/// frame's span tree (or an aggregate) as a classic flame with the root at the
/// base — flips this GREEN.
///
/// Band-aid-immune: requires a near-full-width depth-0 root AND that deeper
/// bars are contained within (≤) their parent's painted width AND that width
/// tracks duration (the widest depth-≥1 bar's width fraction-of-root is within
/// tolerance of its duration fraction-of-root-duration). A const tweak cannot
/// fabricate the duration↔width relationship.
#[test]
fn flame_graph_has_full_width_root_with_proportional_contained_children() {
    let bars = drive_and_read_painted_bars();
    assert!(
        !bars.is_empty(),
        "[P4.7-REDX W2] the production drive must paint data-bearing flame bars; got none."
    );
    let (_vx, _vy, viz_width, _vh) = viz_box_logical();

    // (a) A near-full-width ROOT at the base. The widest depth-0 bar must cover
    // ≥ MIN_ROOT_WIDTH_FRACTION of the viz width. RED at HEAD: each `frame` bar
    // is ~68px of ~776px ≈ 0.09.
    let widest_root = bars
        .iter()
        .filter(|b| b.depth == 0)
        .map(|b| b.rect.size.width)
        .fold(0.0f32, f32::max);
    let root_fraction = if viz_width > 0.0 {
        widest_root / viz_width
    } else {
        0.0
    };
    assert!(
        root_fraction >= MIN_ROOT_WIDTH_FRACTION,
        "[P4.7-REDX W2] a classic flame has a ROOT bar spanning (near) the full width at \
         the base; the reference root spans ~100%. The widest depth-0 root bar covers only \
         {:.1}% of the {viz_width:.0}px viz (need ≥{:.0}%). HEAD tiles all `frame_window` \
         frames side-by-side along one window-wide wall-time axis (compute_bar_layout: \
         `scale_x = viz_width*0.95 / window_span_ns`), so each `frame` bar is a narrow \
         column, not a base-spanning root. Render the selected/most-recent frame's span \
         tree (or an aggregate) as a classic flame with `frame` as the full-width root.",
        root_fraction * 100.0,
        MIN_ROOT_WIDTH_FRACTION * 100.0,
    );

    // The root bar we measured proportions against (the widest depth-0 bar).
    let root = bars
        .iter()
        .filter(|b| b.depth == 0)
        .max_by(|a, b| a.rect.size.width.total_cmp(&b.rect.size.width))
        .expect("a depth-0 root bar exists (asserted non-empty)");

    // (b) Icicle containment: every deeper bar that belongs to this root's
    // sub-tree (shares its left-origin region) must be ≤ the root's painted
    // width. We assert no painted bar at depth ≥1 is wider than its parent.
    // Build id→width so a child can compare to its actual parent.
    let mut width_by_id = std::collections::HashMap::new();
    for b in &bars {
        width_by_id.insert(b.id, b.rect.size.width);
    }
    for b in bars.iter().filter(|b| b.depth >= 1) {
        if let Some(parent) = b.parent {
            if let Some(&pw) = width_by_id.get(&parent) {
                assert!(
                    b.rect.size.width <= pw + CHILD_OVERHANG_SLACK,
                    "[P4.7-REDX W2] icicle containment: a child bar ({:?}, depth {}, \
                     w={:.1}) must never paint wider than its parent (w={:.1}). The \
                     classic flame narrows as it climbs.",
                    b.name,
                    b.depth,
                    b.rect.size.width,
                    pw,
                );
            }
        }
    }

    // (c) Width ∝ duration: within the root's sub-tree, the widest depth-≥1
    // descendant's width-fraction-of-root must track its
    // duration-fraction-of-root-duration. This binds the geometry to the data
    // (a const tweak cannot satisfy it). We pick the widest descendant under
    // `root` and compare fractions with a generous tolerance (rounding, the
    // MIN_TICK floor on tiny bars, and any baseline offset the redesign adds).
    let root_dur = root.duration_ns.max(1) as f64;
    let root_w = root.rect.size.width.max(1.0);
    // Descendants in the same sub-tree as `root` (reachable by parent chain).
    let parent_of: std::collections::HashMap<_, _> =
        bars.iter().map(|b| (b.id, b.parent)).collect();
    let in_root_subtree = |mut id: openapp_trace::SpanId| -> bool {
        let mut hops = 0;
        loop {
            if id == root.id {
                return true;
            }
            match parent_of.get(&id).copied().flatten() {
                Some(p) if hops < 64 => {
                    id = p;
                    hops += 1;
                }
                _ => return false,
            }
        }
    };
    if let Some(widest_desc) = bars
        .iter()
        .filter(|b| b.depth >= 1 && b.duration_ns > 0 && in_root_subtree(b.id))
        .filter(|b| b.rect.size.width >= 8.0) // a bar wide enough that width is data-driven, not the MIN_TICK floor
        .max_by(|a, b| a.rect.size.width.total_cmp(&b.rect.size.width))
    {
        let w_frac = widest_desc.rect.size.width as f64 / root_w as f64;
        let dur_frac = widest_desc.duration_ns as f64 / root_dur;
        // Generous tolerance: the relationship must HOLD (width tracks
        // duration), not match to the pixel. At HEAD this passes trivially for
        // the deepest path (paint::pass ≈ frame duration), so it is NOT the
        // load-bearing RED assertion — it is the band-aid GUARD that pins the
        // redesign's widths to the data so a faithful flame can't be faked with
        // fixed-width bars.
        assert!(
            (w_frac - dur_frac).abs() <= 0.25,
            "[P4.7-REDX W2] bar width must be PROPORTIONAL to duration (width∝duration). \
             Widest descendant {:?} (depth {}) has width-fraction-of-root {:.3} but \
             duration-fraction-of-root {:.3} — they must track (±0.25). The redesign must \
             keep bar width ∝ duration.",
            widest_desc.name,
            widest_desc.depth,
            w_frac,
            dur_frac,
        );
    }
}

// ════════════════════════════════════════════════════════════════════════
//  W3 — the painted stack FILLS the viz vertically (not a thin top strip)
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD.** The classic flame is an AREA chart — for a deep trace the
/// stacked bars fill a substantial fraction of the visualization area. At HEAD
/// a depth-3 trace stacks into ~23px of a ~552px viz (~4%) — a thin strip
/// pinned to the top with vast empty space below. The redesign (tall,
/// area-filling stacked rows) flips this GREEN.
///
/// Band-aid-immune: compares the painted stack's vertical extent to the viz
/// height. A full-pane flame fills it; the HEAD thin strip cannot reach
/// MIN_VIZ_FILL_FRACTION no matter how the columns are tinted or named.
#[test]
fn flame_graph_stack_fills_the_viz_vertically_for_a_deep_trace() {
    let bars = drive_and_read_painted_bars();
    assert!(
        !bars.is_empty(),
        "[P4.7-REDX W3] the production drive must paint data-bearing flame bars; got none."
    );
    let (_vx, _vy, _vw, viz_height) = viz_box_logical();
    assert!(viz_height > 0.0, "viz height must be positive");

    // The painted stack's vertical extent = max(rect.bottom) − min(rect.top)
    // across ALL painted bars.
    let top = bars
        .iter()
        .map(|b| b.rect.origin.y)
        .fold(f32::INFINITY, f32::min);
    let bottom = bars
        .iter()
        .map(|b| b.rect.origin.y + b.rect.size.height)
        .fold(f32::NEG_INFINITY, f32::max);
    let stack_extent = (bottom - top).max(0.0);
    let fill_fraction = stack_extent / viz_height;

    // Precondition: the trace really is deep (≥3 depth rows), so "fill the
    // viz" is a fair ask. The pane-as-root drive produces depth up to 3.
    let max_depth = bars.iter().map(|b| b.depth).max().unwrap_or(0);
    assert!(
        max_depth >= 3,
        "[P4.7-REDX W3] witness precondition: expected a ≥3-deep trace so vertical \
         fill is testable; saw max depth {max_depth}."
    );

    assert!(
        fill_fraction >= MIN_VIZ_FILL_FRACTION,
        "[P4.7-REDX W3] the classic flame is an AREA chart — a deep ({max_depth}-row) trace \
         must fill a substantial fraction of the viz. The painted stack spans only \
         {stack_extent:.0}px of the {viz_height:.0}px viz ({:.1}% < required {:.0}%) — a thin \
         strip pinned to the top with empty space below. HEAD advances depth by \
         `ROW_HEIGHT + ROW_GAP = 6px` per row (flame_graph_layout.rs:458); the redesign must \
         lay the stacked flame across the viz area per the reference SVG.",
        fill_fraction * 100.0,
        MIN_VIZ_FILL_FRACTION * 100.0,
    );
}

// ════════════════════════════════════════════════════════════════════════
//  W4 — span-NAME labels painted INSIDE wide bars (real glyphs)
// ════════════════════════════════════════════════════════════════════════
//
// Recording painter — captures each `draw_paragraph`'s laid-out text via the
// `PaintCacheKey` Debug (the p4_7_3 precedent). `LaidOutParagraph::
// from_simple_string` (the pane's only paragraph constructor) stamps a
// `PaintCacheKey` carrying the literal text, so the Debug of that key yields
// the rendered string. We assert a BAR-NAME paragraph is among them — at HEAD
// the only paragraphs are the header + the two chip labels (no bar names),
// because `paint_flame_graph` never calls `draw_paragraph` per bar.

#[derive(Default)]
struct TextRecordingPainter {
    paragraph_texts: Vec<String>,
}

impl TextRecordingPainter {
    fn any_contains(&self, needle: &str) -> bool {
        self.paragraph_texts.iter().any(|t| t.contains(needle))
    }
    fn dump(&self) -> String {
        self.paragraph_texts.join(" | ")
    }
}

impl openapp_paint::PainterSealForTest for TextRecordingPainter {}
impl Painter for TextRecordingPainter {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        _origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        let text = paragraph
            .cache_key()
            .map(|k: PaintCacheKey| format!("{k:?}"))
            .unwrap_or_else(|| "<no-cache-key>".to_string());
        self.paragraph_texts.push(text);
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

/// **RED at HEAD.** Every sufficiently-wide bar in the classic flame carries
/// its span NAME painted INSIDE it (the reference labels `unix\`sys_syscall`,
/// `genunix\`open`, …). At HEAD `paint_flame_graph` draws glyphs only for the
/// header strip + the two chips; it calls `fill_rect` per bar and records the
/// name into `painted_bars_detailed` but NEVER `draw_paragraph` for a bar — so
/// NO bar carries a painted label. The redesign (labels inside bars) flips this
/// GREEN.
///
/// The producer drive is production-shape (the live shared ring is populated by
/// real `Runtime::tick` frames); the pane is then painted through its OWN real
/// `Renderable::paint` body over that same ring with a recording painter — the
/// p4_7_3 documented deviation, used only because a raster framebuffer carries
/// no recoverable text. Band-aid-immune: asserts a REAL painted paragraph
/// carrying a BAR span name (`frame` / `widget::paint`), distinct from the
/// header text + chip labels — deleting labels or renaming a const cannot
/// satisfy it.
#[test]
fn flame_graph_paints_span_name_labels_inside_bars() {
    on_main(|| {
        // (1) Production-shape producer drive: populate the live shared ring
        // with real `frame` / `widget::*` span trees via `Runtime::tick`.
        let mut h = new_pane_harness(8);
        for _ in 0..8 {
            let _ = h.tick();
        }
        // Sanity: the ring carries the bar tree the pane will read (so the
        // recording paint below is over real data, not an empty hint).
        let detailed = with_pane(&h, |p| p.painted_bars_detailed());
        assert!(
            detailed.iter().any(|b| b.name == "frame")
                && detailed.iter().any(|b| b.name == "widget::paint"),
            "[P4.7-REDX W4] producer drive must populate the ring with `frame` + \
             `widget::paint` bars; saw {} bars.",
            detailed.len()
        );

        // (2) Paint the SAME pane (a fresh pane reading the SAME shared ring)
        // through its real `Renderable::paint`, capturing draw_paragraph text.
        // A roomy bounds so wide bars are unambiguously label-worthy.
        let mut painter = TextRecordingPainter::default();
        let mut arena = WidgetArena::new();
        let mut pane = FrameFlameGraphPane::new();
        pane.frame_window = 8;
        let (widget_id, _handle) = arena.insert(Box::new(pane));
        let theme = ComputedStyle::root_default();
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 1280.0,
                height: 820.0,
            },
        };
        {
            let ctx = PaintCtx::new(
                &mut painter as &mut dyn Painter,
                theme.clone(),
                1.0,
                widget_id,
                &arena,
            );
            let mut ctx = openapp_devtools::in_instrument_palette(ctx);
            let w = arena.get(widget_id).expect("pane in arena");
            prepared_pane::PreparedPane::default().paint(
                w,
                &mut ctx,
                bounds,
                openapp_geo::space::Rect::<openapp_geo::space::Window>::new(
                    0.0, 0.0, 1280.0, 820.0,
                ),
            );
        }

        // The pane painted SOMETHING (header + chips at minimum) — rules out a
        // vacuous pass from an empty paint.
        assert!(
            !painter.paragraph_texts.is_empty(),
            "[P4.7-REDX W4] the pane must paint ≥1 paragraph (header + chips). Recorded: {}",
            painter.dump()
        );

        // RENDERED FACT: a painted paragraph carries a BAR span name. The
        // header text is "Frame Flame Graph — N frames in window; 16.6ms budget
        // reference" and the chips are "Show FPS overlay" / "← Back" — none of
        // which contain a bare span name like "widget::paint" or a `frame` bar
        // label. A classic flame labels its bars; HEAD does not.
        // P4.15.17 — the layout-phase bar names are the ADR §(g)
        // `layout::solve` / `layout::commit` (+ the `layout::pass` step
        // wrapper); the retired `widget::layout` is gone.
        let labels_a_bar = painter.any_contains("widget::paint")
            || painter.any_contains("paint::pass")
            || painter.any_contains("layout::solve")
            || painter.any_contains("layout::commit")
            || painter.any_contains("layout::pass")
            || painter.any_contains("effect::run")
            || painter.any_contains("signal::set");
        assert!(
            labels_a_bar,
            "[P4.7-REDX W4] the classic flame paints each wide bar's span NAME INSIDE the bar \
             (the reference labels every bar). RED at HEAD: `paint_flame_graph` calls \
             `fill_rect` per bar + records the name into `painted_bars_detailed`, but NEVER \
             `draw_paragraph` for a bar — it draws glyphs only for the header strip + the \
             FPS/Back chips. No painted paragraph carries a bar span name. Painted \
             paragraphs: {}",
            painter.dump()
        );
    });
}
