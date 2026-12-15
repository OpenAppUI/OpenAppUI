//! **P4.4.1 — Depth-stacked icicle layout: pixel/structure witnesses.**
//!
//! These tests close INDEX finding **F3** (the renderer flattened an
//! already-instrumented span tree) and discharge `CRATES.md`'s
//! "parent-chain stacking" acceptance criterion. Each one is subject to
//! the phase-wide **pixel-witness BINDING** (INDEX §"Test doctrine"):
//!
//!   (a) it drives a **production-shape** frame
//!       (`install_devtools` → `WidgetApp::draw` → `Runtime::tick`, via the
//!       P4.4.0 [`common::flame_witness`] harness; **never**
//!       `HeadlessHarness::open_secondary_window`) so the REAL producer
//!       emits the `frame` / `layout::solve` / `widget::paint` span tree
//!       into the live `DevToolsSubscriber` ring, and
//!   (b) it asserts on **rendered structure or pixels** (bar depth ≥ N,
//!       per-row rect geometry, parent-containment, proportional width,
//!       a data-bearing pixel golden) — **NOT** on whether a span fired.
//!
//! These directly invert the F10 gap: the old data tests fed *synthesized*
//! `sub.on_trace(...)` records at the collector level
//! (`p4_26d_flame_graph_data_correctness.rs`) and the lone golden painted
//! the **empty** pane (`v23_p4_27b_flame_graph_pane_pseudo_states.rs` —
//! `FrameFlameGraphPane::new()` with NO ring populated, so it only ever
//! rendered "(no frames captured yet)"). Test #6 here is the data-bearing
//! pixel golden that would have caught the original flat-bar ship.
//!
//! # Geometry readback — MIGRATED to the classic single-frame flame (P4.7.20a)
//!
//! The P4.7.14a redesign replaced the old wall-time-tiled / 5px-row / icicle
//! model with a CLASSIC Brendan-Gregg single-frame flame: ONE depth-0 `frame`
//! root spanning the viz width at the BASE, children stacked ABOVE it (depth
//! grows UPWARD — deeper rows have SMALLER `y`), width ∝ duration ≤ parent, and
//! rows area-filling the viz at `(viz_height / (max_depth+1)).clamp(16, 64)` px
//! — **contiguous, no inter-row gap**. The old `ROW_HEIGHT = 5` + `ROW_GAP = 1`
//! 6px-step is gone.
//!
//! That contiguity defeats the old gap-separated pixel-band detector
//! (`detect_wide_bands`): with no background gutter between rows the wide
//! depth-0/1/2 bands merge into one Y-band, so a pixel band-count can no longer
//! distinguish depth rows. P4.7.20a therefore migrates the per-row geometry
//! assertions (Tests #1/#2/#3/#6) to read the pane's **EXACT painted rects**
//! via [`FrameFlameGraphPane::painted_bars_detailed`] (`name`/`depth`/`rect`) —
//! the SAME single source of truth the click hit-test resolves against and the
//! `p4_7_redx_flame_graph_classic_redesign` W1/W2 witnesses use. This is the
//! MORE band-aid-immune observable (the literal laid-out rect, not a pixel
//! heuristic), and it preserves each invariant's INTENT (≥2 depth rows / depth
//! ordering / parent containment / proportional width) on the new geometry.
//! Test #4 (proportional width) reads the painted rects through the harness's
//! `recent_frame_bar_{left,right}_edge_logical` accessors already; Test #5
//! (empty-hint path) is unchanged.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{
    self, new_pane_harness, FlameWitnessHarness, BG_TOLERANCE, VIZ_PADDING_LOGICAL,
    VIZ_TOP_OFFSET_LOGICAL,
};
use common::on_main;

use openapp_devtools::{FrameFlameGraphPane, PaintedBar};
use openapp_paint::test_support::golden::GoldenMode;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;

// ─── Migrated geometry floor (P4.7.20a — classic single-frame flame) ─────
//
// The pre-P4.7.14a model used `ROW_HEIGHT = 5` + `ROW_GAP = 1` (a fixed 6px
// per-depth step). The P4.7.14a classic flame instead area-fills the viz:
// each depth row is `(viz_height / (max_depth+1)).clamp(16, 64)` px tall and
// rows are CONTIGUOUS (no gap). So the exact-6px-step assertion is retired in
// lockstep; Test #2 now asserts depth-1 sits a full readable row away from
// depth-0 (≥ this floor), not an exact constant step. This floor mirrors the
// renderer's `CLASSIC_MIN_ROW_H` clamp lower bound (`flame_graph_layout.rs`).
const CLASSIC_MIN_ROW_H_LOGICAL: f32 = 16.0;

// A wide bar-bearing scanline must carry a contiguous non-bg horizontal run
// of at least this many PHYSICAL pixels — the same load-bearing filter the
// harness uses to discard the in-flight ~1px sliver and keep the depth
// measurement scoped to the wide completed frame. Used by Test #5's
// empty-path band check (where no wide bar paints, so the count is 0).
const MIN_BAR_RUN_PX: u32 = 24;

// ─── pane accessor (the arena-downcast surface every flame witness uses) ──

/// Reach the `FrameFlameGraphPane` App root through the harness's runtime
/// arena and run `f` against it — the arena-downcast surface the P4.4.2 /
/// P4.7.1 / P4.7.13b / redx witnesses use. The pane-render harness mounts the
/// pane AS the App root (`new_pane_harness`), so the `MAIN` runtime root
/// downcasts to `FrameFlameGraphPane`.
fn with_pane<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&FrameFlameGraphPane) -> R) -> R {
    let runtime = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<FrameFlameGraphPane>()
        .expect("[P4.4.1] the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

/// The WIDE painted bars of the rendered classic flame, read from the EXACT
/// painted rects (`painted_bars_detailed`) — the single source of truth the
/// click hit-test resolves against (band-aid-immune). Skips degenerate
/// sub-pixel slivers (the in-flight `frame` ~MIN_TICK_PX marker + the tiny
/// `MIN_TICK_PX`-floored inner ticks whose duration rasterized to nothing) so
/// the depth-row geometry is over real, wide bars — the painted-rect form of
/// the old pixel `MIN_BAR_RUN_PX` width filter.
fn wide_painted_bars(h: &HeadlessHarness<WidgetApp>) -> Vec<PaintedBar> {
    with_pane(h, |p| {
        p.painted_bars_detailed()
            .into_iter()
            .filter(|b| b.rect.size.width >= 8.0 && b.rect.size.height >= 2.0)
            .collect()
    })
}

/// The single painted bar at each DISTINCT depth (the widest at that depth, so
/// a degenerate inner tick never masks the wide row), ordered shallow→deep
/// (depth 0 first). Returns the `(depth, rect)` of the wide bar per depth — the
/// classic flame's depth rows, read from the painted rects.
fn wide_rows_by_depth(
    h: &HeadlessHarness<WidgetApp>,
) -> Vec<(
    usize,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
)> {
    let bars = wide_painted_bars(h);
    let max_depth = bars.iter().map(|b| b.depth).max().unwrap_or(0);
    let mut rows = Vec::new();
    for depth in 0..=max_depth {
        if let Some(b) = bars
            .iter()
            .filter(|b| b.depth == depth)
            .max_by(|a, b| a.rect.size.width.total_cmp(&b.rect.size.width))
        {
            rows.push((depth, b.rect));
        }
    }
    rows
}

// ─── test-local pixel-scan helpers (per-row geometry) ────────────────────

/// Per-channel tolerance-band distinctness (the platform/harness
/// `pixel_distinct` is private). True iff `actual` differs from `expected`
/// by more than `tol` on any channel.
fn pixel_distinct(actual: [u8; 4], expected: [u8; 4], tol: u8) -> bool {
    actual[0].abs_diff(expected[0]) > tol
        || actual[1].abs_diff(expected[1]) > tol
        || actual[2].abs_diff(expected[2]) > tol
        || actual[3].abs_diff(expected[3]) > tol
}

/// Near-red detector for the 16.6ms reference line
/// (`Color::rgb(0xFF,0x3B,0x30)` possibly alpha-blended over `#333336`).
/// Excluded from bar-fill detection so the unconditional ref line is never
/// counted as a bar. Mirrors the harness's `is_near_red`.
fn is_near_red(px: [u8; 4]) -> bool {
    let r = px[0] as i32;
    let g = px[1] as i32;
    let b = px[2] as i32;
    r >= 0x80 && r.saturating_sub(g) >= 0x40 && r.saturating_sub(b) >= 0x40
}

/// True iff `px` is data-bearing bar fill: non-background AND not the
/// near-red reference line.
fn is_bar_fill(px: [u8; 4]) -> bool {
    let bg = openapp_devtools::devtools_palette::SURFACE;
    pixel_distinct(px, [bg.r(), bg.g(), bg.b(), bg.a()], BG_TOLERANCE) && !is_near_red(px)
}

/// The pane's bar-scan sub-region in PHYSICAL pixels: the viz region
/// (below the header strip, inside the padding) with the reference-line
/// column band excised so the unconditional ref line never registers as a
/// bar. Re-derived from the harness's published constants + the surface
/// size, matching `flame_witness::bar_scan_region_physical`.
fn bar_scan_region(h: &HeadlessHarness<WidgetApp>) -> (u32, u32, u32, u32) {
    let (pw, ph) = h.physical_size();
    let size = h.size();
    let sf = (pw as f32) / size.width.max(1.0);
    let viz_origin_x = VIZ_PADDING_LOGICAL;
    let viz_width = (size.width - 2.0 * VIZ_PADDING_LOGICAL).max(0.0);
    // Reference line is at viz_origin_x + viz_width * 0.95 (flame_graph.rs);
    // exclude a 6px logical margin around it (matches the harness).
    let ref_x_logical = viz_origin_x + viz_width * 0.95;
    let cap_logical = (ref_x_logical - 6.0).max(viz_origin_x);

    let x0 = ((VIZ_PADDING_LOGICAL * sf).round() as u32).min(pw);
    let y0 = ((VIZ_TOP_OFFSET_LOGICAL * sf).round() as u32).min(ph);
    let cap_x = ((cap_logical * sf).round() as u32).clamp(x0, pw);
    let y1 = (((size.height - VIZ_PADDING_LOGICAL) * sf).round() as u32).min(ph);
    (x0, y0, cap_x.max(x0), y1.max(y0))
}

/// Detect distinct Y-bands (depth rows) of WIDE bar fill inside the
/// bar-scan region. A band is a maximal run of consecutive scanlines that
/// each carry a non-bg (non-red) horizontal run ≥ [`MIN_BAR_RUN_PX`]; a gap
/// of ≥1 background scanline separates bands. Returns the physical
/// `(y_start, y_end)` of each band, top-first. Mirrors
/// `flame_witness::detect_bar_rows` but is local so this card does not
/// touch the P4.4.0 harness.
fn detect_wide_bands(h: &mut HeadlessHarness<WidgetApp>) -> Vec<(u32, u32)> {
    let (x0, y0, x1, y1) = bar_scan_region(h);
    let (width, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let row_bytes = (width as usize) * 4;
    let mut bands = Vec::new();
    let mut in_band = false;
    let mut band_start = 0u32;
    for y in y0..y1 {
        let mut run = 0u32;
        let mut bar_line = false;
        for x in x0..x1 {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            if is_bar_fill(px) {
                run += 1;
                if run >= MIN_BAR_RUN_PX {
                    bar_line = true;
                    break;
                }
            } else {
                run = 0;
            }
        }
        if bar_line && !in_band {
            in_band = true;
            band_start = y;
        } else if !bar_line && in_band {
            in_band = false;
            bands.push((band_start, y));
        }
    }
    if in_band {
        bands.push((band_start, y1));
    }
    bands
}

// P4.7.20a — `band_x_extent` (the per-band pixel x-extent helper) is retired:
// Tests #2/#3 migrated to the EXACT painted rects (`painted_bars_detailed`),
// which give per-depth x-extents directly and are robust to the classic
// flame's contiguous rows (the per-band pixel approach merged them).
// `detect_wide_bands` is RETAINED solely for Test #5's empty-path guard (it
// asserts ZERO wide bands when only the degenerate in-flight sliver renders).

/// Drive a deterministic pane harness that renders one WIDE completed
/// frame (depth-stacked) plus its own in-flight sliver, exactly as the
/// P4.4.0 harness self-tests do (`new_pane_harness(2)` + 4 ticks). The
/// width filter scopes the depth measurement to the completed frame.
fn driven_pane_harness() -> HeadlessHarness<WidgetApp> {
    let mut harness = new_pane_harness(2);
    for _ in 0..4 {
        let _ = harness.tick();
    }
    harness
}

// ─── Test 1 — two distinct depth levels render ───────────────────────────

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=structure-witness:flame_graph_depth_stacked_icicle_two_levels via production-shape drive (HeadlessHarness::tick → WidgetApp::draw → Runtime::tick) — asserts ≥2 distinct DEPTH rows in the EXACT painted rects (painted_bars_detailed), NOT a span firing
#[test]
fn production_drive_renders_two_distinct_depth_levels() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let harness = driven_pane_harness();

        // STRUCTURE-WITNESS (not "a widget::paint span fired"): the rendered
        // classic flame must carry ≥2 distinct DEPTH rows within the one
        // completed frame — the `frame` bar (depth 0) on its row + at least
        // one `widget::*` / `*::pass` bar (depth ≥1) on the row above (the
        // classic flame grows UP). This is the F3 close + acceptance criterion
        // 3. P4.7.20a migration: read the EXACT painted rects
        // (`painted_bars_detailed`) instead of pixel Y-bands — the classic
        // flame's CONTIGUOUS rows (no inter-row gap) merge under the old
        // gap-separated pixel band detector, so distinct DEPTH is read from the
        // painted-rect `depth` field, the band-aid-immune single source of
        // truth the click hit-test also resolves against.
        let rows = wide_rows_by_depth(&harness);
        assert!(
            rows.len() >= 2,
            "[P4.4.1 #1] the depth-stacked classic flame must paint ≥2 distinct DEPTH rows for a \
             frame with ≥1 child (the depth-0 `frame` row + ≥1 deeper child row). Got {} wide \
             depth row(s): {:?}. A flat one-row-per-frame renderer (the pre-P4.4.1 shape, F3) puts \
             every bar of the frame on a SINGLE depth → 1, so this can only pass once depth \
             survives `FlameBarSnapshot` into paint and drives `row_y`.",
            rows.len(),
            rows.iter().map(|(d, _)| *d).collect::<Vec<_>>(),
        );
    });
}

// ─── Test 2 — frame bar is the outer (top) row; widget bars nested below ──

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=structure-witness:flame_graph_depth_stacked_icicle_outer_frame_inner_widgets via production-shape drive (HeadlessHarness::tick → WidgetApp::draw → Runtime::tick) — asserts the depth-1 row abuts the depth-0 root by ~one readable classic-flame row (contiguous, depth grows UP), read from the EXACT painted rects, NOT a span firing
#[test]
fn frame_bar_is_outer_widget_bars_nested_within() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let harness = driven_pane_harness();

        // P4.7.20a migration: read the EXACT painted rects per depth (the
        // contiguous classic-flame rows defeat the old gap-separated pixel-band
        // detector). The depth-0 `frame` row is the BASE; depth-1 stacks
        // CONTIGUOUSLY against it (the classic Brendan-Gregg flame grows UP, so
        // depth-1 sits ABOVE depth-0 — its `y` is SMALLER). The old fixed
        // `(ROW_HEIGHT + ROW_GAP) = 6px` exact step is retired in lockstep with
        // 14a's area-fill rows; we now assert the rows are a full readable row
        // apart (≥ CLASSIC_MIN_ROW_H) and CONTIGUOUS (abut, no empty gutter) —
        // the same invariant the `p4_7_redx` W1 contiguity witness pins.
        let rows = wide_rows_by_depth(&harness);
        assert!(
            rows.len() >= 2,
            "[P4.4.1 #2] expected ≥2 depth rows (depth-0 `frame` row + ≥1 deeper child row); got \
             {} row(s): {:?}. Depth-stacking must place the `frame` root on its own row with its \
             descendants on rows above it.",
            rows.len(),
            rows.iter().map(|(d, _)| *d).collect::<Vec<_>>(),
        );

        // rows[0] is depth 0 (`frame`, the base); rows[1] is depth 1 (the
        // nearest child row). The classic flame is bottom-anchored: deeper rows
        // have SMALLER `y` (they climb from the base upward).
        let (_d0, frame_rect) = rows[0];
        let (_d1, child_rect) = rows[1];
        let frame_top = frame_rect.origin.y;
        let frame_bottom = frame_rect.origin.y + frame_rect.size.height;
        let child_top = child_rect.origin.y;
        let child_bottom = child_rect.origin.y + child_rect.size.height;

        // Depth ordering: the depth-1 row sits strictly ABOVE the depth-0
        // `frame` root (smaller `y`) — the classic flame grows UP from the base.
        assert!(
            child_top < frame_top,
            "[P4.4.1 #2] the depth-1 child row (top={child_top}) must paint strictly ABOVE the \
             depth-0 `frame` root row (top={frame_top}) — the classic Brendan-Gregg flame is \
             bottom-anchored (the root at the base, children stacked above). A child below the \
             root would mean the stacking direction is wrong."
        );

        // Readable row separation: the two rows are a full readable classic-
        // flame row apart (NOT the old 5px strip). The depth-0 row's own height
        // already clears the floor; assert it directly + that the per-row step
        // (child_top → frame_top) is ≥ one readable row.
        let row_step = frame_top - child_top;
        assert!(
            frame_rect.size.height >= CLASSIC_MIN_ROW_H_LOGICAL && row_step >= CLASSIC_MIN_ROW_H_LOGICAL,
            "[P4.4.1 #2] the classic-flame depth rows must be readable (≥{CLASSIC_MIN_ROW_H_LOGICAL}px): \
             depth-0 row height={:.1}px, depth-0↔depth-1 step={row_step:.1}px. HEAD's old 5px \
             rows (6px step) cannot clear this floor; the area-fill classic flame does.",
            frame_rect.size.height,
        );

        // Contiguity (the W1 invariant): the depth-1 row ABUTS the depth-0 root
        // with no empty gutter — depth-1's bottom touches depth-0's top (the
        // bottom-anchored direction). Allow ≤ 1.25 row of slack.
        let gap = (child_bottom - frame_top).abs();
        assert!(
            gap <= 1.25 * frame_rect.size.height,
            "[P4.4.1 #2] the depth-1 row must abut the depth-0 root contiguously (no empty \
             gutter): depth-0 y=[{frame_top},{frame_bottom}], depth-1 y=[{child_top},{child_bottom}], \
             abut gap={gap:.1}px exceeds 1.25×row ({:.1}px). The classic flame stacks contiguously.",
            1.25 * frame_rect.size.height,
        );
    });
}

// ─── Test 3 — child bar horizontally contained within its parent ─────────

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=structure-witness:flame_graph_depth_stacked_icicle_child_contained via production-shape drive (HeadlessHarness::tick → WidgetApp::draw → Runtime::tick) — asserts every depth-≥1 child's painted x-extent is contained within its ACTUAL parent's painted x-extent (icicle containment), read from the EXACT painted rects, NOT a span firing
#[test]
fn child_bar_horizontally_contained_in_parent() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let harness = driven_pane_harness();

        // P4.7.20a migration: read the EXACT painted rects. The classic flame
        // clamps each child's painted x-extent to its parent's painted extent
        // (icicle containment, acceptance criterion 4 — `flame_graph_layout.rs`
        // `compute_classic_flame_layout` clamps `child_x`/`child_right` to the
        // parent's `painted_x`/`painted_right`). We assert containment against
        // each child's ACTUAL parent (matched by `parent` id), not a merged
        // pixel band — more precise than the old band approach AND robust to the
        // contiguous rows that defeat the gap-separated band detector. The same
        // invariant the `p4_7_redx` W2 containment witness pins.
        let bars = with_pane(&harness, |p| p.painted_bars_detailed());
        assert!(
            bars.iter().any(|b| b.depth == 0) && bars.iter().any(|b| b.depth >= 1),
            "[P4.4.1 #3] expected ≥2 depth levels (a depth-0 `frame` root + ≥1 deeper child) for \
             the containment check; saw depths {:?}.",
            {
                let mut ds: Vec<usize> = bars.iter().map(|b| b.depth).collect();
                ds.sort_unstable();
                ds.dedup();
                ds
            }
        );

        // id → painted x-extent, so a child compares to its REAL parent.
        let extent_by_id: std::collections::HashMap<_, (f32, f32)> = bars
            .iter()
            .map(|b| (b.id, (b.rect.origin.x, b.rect.origin.x + b.rect.size.width)))
            .collect();

        // The visibility floor `compute_classic_flame_layout` applies to every
        // bar (`bar_w = (bar_right - bar_x).max(MIN_TICK_PX)`, `MIN_TICK_PX =
        // 3.0`). The icicle clamp pins `child_right ≤ parent_right` BEFORE the
        // floor, so a DEGENERATE point child (e.g. a tiny `layout::commit` whose
        // sub-pixel duration rasterizes to the floor) can paint up to MIN_TICK
        // past an equally-degenerate parent — that is the point-marker
        // visibility floor (ARCH §15.5 — signals/effects must stay visible), NOT
        // a containment violation. Real, data-driven bars (wider than the floor)
        // are clamped exactly. So allow the production floor as slack; a genuine
        // >MIN_TICK overhang by a real bar still FAILS (band-aid-immune).
        const MIN_TICK_PX: f32 = 3.0;
        let mut checked = 0usize;
        let mut wide_checked = 0usize;
        for child in bars.iter().filter(|b| b.depth >= 1) {
            let Some(parent_id) = child.parent else {
                continue;
            };
            let Some(&(parent_x0, parent_x1)) = extent_by_id.get(&parent_id) else {
                continue;
            };
            let child_x0 = child.rect.origin.x;
            let child_x1 = child.rect.origin.x + child.rect.size.width;
            checked += 1;
            // A real (non-degenerate) child whose width is data-driven, not the
            // MIN_TICK floor — these must contain EXACTLY (±1px) within parent.
            let child_is_wide = child.rect.size.width > MIN_TICK_PX + 0.5;
            if child_is_wide {
                wide_checked += 1;
            }
            // Left containment: a child never starts left of its parent. The
            // MIN_TICK floor only widens to the RIGHT, so the left edge is exact
            // (±1px).
            assert!(
                child_x0 + 1.0 >= parent_x0,
                "[P4.4.1 #3] a child bar ({:?}, depth {}, left={child_x0:.1}) must NOT start left \
                 of its parent (left={parent_x0:.1}) — icicle containment.",
                child.name,
                child.depth,
            );
            // Right containment: a real child is clamped exactly (±1px); a
            // degenerate point child may overhang by ≤ MIN_TICK (the visibility
            // floor). Use the tight ±1px bound for wide children, the floor
            // allowance only for degenerate ticks.
            let right_slack = if child_is_wide {
                1.0
            } else {
                MIN_TICK_PX + 1.0
            };
            assert!(
                child_x1 <= parent_x1 + right_slack,
                "[P4.4.1 #3] a child bar ({:?}, depth {}, w={:.1}, right={child_x1:.1}) must NOT \
                 paint PAST its parent's right edge (right={parent_x1:.1}, slack={right_slack:.1}) \
                 — icicle containment, acceptance criterion 4. The classic flame clamps a child's \
                 x-extent to the parent's (a degenerate point child may overhang only by the \
                 MIN_TICK visibility floor).",
                child.name,
                child.depth,
                child.rect.size.width,
            );
        }
        assert!(
            checked >= 1,
            "[P4.4.1 #3] expected ≥1 depth-≥1 child with a painted parent to check containment \
             against; checked {checked}."
        );
        // Bind the witness to a REAL, data-driven containment (not just the
        // degenerate ticks): at least one wide child must be exactly contained
        // — the `widget::paint` (depth 2) bar is ~775px and clamped to its
        // `paint::pass` parent on the classic flame, so this is reachable.
        assert!(
            wide_checked >= 1,
            "[P4.4.1 #3] expected ≥1 WIDE (data-driven, > MIN_TICK) depth-≥1 child to check exact \
             containment against — the classic flame's wide `*::pass` / `widget::paint` bars are \
             clamped to their parents. Checked {wide_checked} wide children (of {checked} total)."
        );
    });
}

// ─── Test 4 — proportional width preserved under depth stacking ──────────

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=structure-witness:flame_graph_classic_flame_duration_drives_budget_marker via production-shape drive (HeadlessHarness::tick → WidgetApp::draw → Runtime::tick) + Seam-B duration injection — asserts a longer over-budget frame places its 16.6ms budget marker further LEFT within its full-width root (the over-budget extent past the marker is wider), read from the EXACT painted root rect + production budget-boundary x, NOT a span firing
#[test]
fn proportional_width_preserved_under_depth_stacking() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // Drive a frame whose most-recent completed frame has a KNOWN, distinct
                                                      // duration via the P4.4.0 Seam-B injection (it overrides the real
                                                      // frame's SpanExit duration in the live ring, so the value flows through
                                                      // FrameFlameGraph::collect + the REAL classic-flame paint path — NOT a
                                                      // collector-level synthesis). A longer duration must render its time
                                                      // breakdown PROPORTIONALLY wider — measured on the new geometry.
                                                      //
                                                      // **P4.7.20a migration (classic single-frame flame).** On the classic
                                                      // Brendan-Gregg flame the depth-0 `frame` ROOT spans the FULL viz width
                                                      // REGARDLESS of duration (it is the base every child stacks on — see
                                                      // `compute_classic_flame_layout`: `depth == 0 ⇒ (viz_origin_x,
                                                      // viz_right)`). So the root's ABSOLUTE width no longer encodes its
                                                      // duration; what DOES is the position of the 16.6ms BUDGET MARKER inside
                                                      // that full-width root: production draws it at
                                                      // `root_x + (FRAME_BUDGET_NS / root_dur) · root_w` (`flame_graph_paint.rs`),
                                                      // so the marker's fraction-of-root `(budget_x - left)/(right - left) =
                                                      // 16.6ms / duration`. A LONGER (more over-budget) frame places its marker
                                                      // further LEFT (smaller fraction) — the over-budget extent painted PAST
                                                      // the marker is correspondingly WIDER, which is exactly §15.5's "where
                                                      // did this frame's time go": the longer the frame, the more of the root
                                                      // sits past its budget line. Both durations are OVER 16.6ms so the marker
                                                      // lands strictly INSIDE the root (an under-budget marker would clamp to
                                                      // the viz-right edge — fraction 1.0 either way — and could not
                                                      // discriminate). Reads the EXACT painted root rect + the production
                                                      // budget-boundary x (band-aid-immune; never a recomputed geometry).
        let budget_marker_fraction = |dur_ns: u64| -> f32 {
            let mut harness = new_pane_harness(2);
            // w5-207: every judged frame advances only the harness clock, so a
            // slow host cannot stretch the frame the marker is measured on.
            let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            let _ = harness.tick_with_budget_duration(std::time::Duration::from_millis(5));
            let injected =
                harness.tick_with_budget_duration(std::time::Duration::from_nanos(dur_ns));
            assert!(
                injected.is_some(),
                "[P4.4.1 #4] injection needs a real frame"
            );
            common::flame_witness::draw_inspector_frame(&mut harness);
            // Sanity: the injected frame still renders a WIDE depth-0 `frame`
            // root (the classic-flame + data-bearing render is intact).
            let rows = wide_rows_by_depth(&harness);
            assert!(
                rows.first().map(|(d, _)| *d) == Some(0),
                "[P4.4.1 #4] the injected frame must render a wide depth-0 `frame` root row"
            );
            // The injected (most-recent non-degenerate) `frame` root's painted
            // extent + its OWN 16.6ms budget boundary — all on ONE frame.
            let left = harness
                .recent_frame_bar_left_edge_logical()
                .expect("[P4.4.1 #4] the injected frame must paint a depth-0 bar");
            let right = harness
                .recent_frame_bar_right_edge_logical()
                .expect("[P4.4.1 #4] the injected frame must paint a depth-0 bar");
            let budget_x = harness.reference_line_x_logical();
            let root_w = right - left;
            assert!(
                root_w > 1.0,
                "[P4.4.1 #4] the full-width root ({root_w:.1}px) must be positive so the \
                 marker fraction is well-defined"
            );
            // The marker lands strictly INSIDE the over-budget root (between its
            // left edge and right edge) — so the fraction genuinely discriminates.
            assert!(
                budget_x > left && budget_x < right + 1.0,
                "[P4.4.1 #4] an OVER-budget frame's 16.6ms marker (x={budget_x:.1}) must land \
                 INSIDE its full-width root [{left:.1},{right:.1}] — a longer frame extends past \
                 the marker. If it clamped to the viz-right edge the frame was not over budget."
            );
            (budget_x - left) / root_w
        };

        // 60ms → marker at ~0.28 of the root; 25ms → ~0.67. The LONGER frame
        // places its budget marker further LEFT (smaller fraction).
        let long_frac = budget_marker_fraction(60_000_000); // 60ms → ~0.28
        let short_frac = budget_marker_fraction(25_000_000); // 25ms → ~0.67

        // The classic flame encodes duration → geometry via the budget marker
        // position inside the full-width root: a longer over-budget frame's
        // marker sits at a SMALLER fraction of the root (more of the root paints
        // PAST the 16.6ms line), proving the duration→geometry mapping survived
        // the classic-flame redesign (acceptance criterion 5). A flat or broken
        // mapping would render the two fractions equal.
        assert!(
            long_frac + 0.2 < short_frac,
            "[P4.4.1 #4] a longer over-budget frame (60ms → 16.6ms marker at {long_frac:.3} of its \
             full-width root) must place its budget marker further LEFT than a shorter one (25ms → \
             {short_frac:.3}) — i.e. MORE of the longer frame's root paints past its 16.6ms line, \
             the §15.5 'where did this frame's time go' on the classic flame. The marker position \
             (`16.6ms / duration` of the painted root) must track duration. A flat or broken \
             duration→geometry mapping would render the two fractions equal."
        );
    });
}

// ─── Test 5 — empty ring still renders the "(no frames captured yet)" hint ─

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=structure-witness:flame_graph_depth_stacked_icicle_empty_path via production-shape mount (HeadlessHarness::tick → WidgetApp::draw → Runtime::tick) with no completed frame in window — asserts the empty-hint path still paints (no wide bars), NOT a span firing
#[test]
fn empty_ring_still_renders_no_frames_hint() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // frame_window = 1 + a single tick: the pane's only `frame` span at
                                                      // paint time is its OWN in-flight one (duration 0 → degenerate ~1px
                                                      // sliver). With no WIDE completed frame in the 1-frame window, the
                                                      // viz region carries NO wide bar bands — the regression guard on the
                                                      // empty / no-wide-data path (flame_graph.rs `bars.is_empty()` hint,
                                                      // and the width filter discards the sliver). This card must not
                                                      // break that path.
        let mut harness = new_pane_harness(1);
        let _ = harness.tick();

        assert!(
            wide_painted_bars(&harness).is_empty(),
            "empty ring must paint no wide bar rects"
        );
        let bands = detect_wide_bands(&mut harness);
        assert!(
            bands.is_empty(),
            "[P4.4.1 #5] with only the degenerate in-flight frame in a 1-frame window, the pane \
             must render NO wide bar bands (the empty / hint path is preserved). Got {} wide \
             band(s): {bands:?}. The depth-stacking refactor must not paint spurious bars when \
             there is no completed-frame data.",
            bands.len()
        );
    });
}

// ─── Test 6 — data-bearing depth-stacked pixel golden ────────────────────

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=ship-gate; mechanism=pixel-witness:data-bearing depth-stacked flame-graph raster from a production-shape driven frame; D9 BINDING witnessed by depth-stacked bar fill being PRESENT in the raster (the rows>=2 pre-pin guard). Light-vs-dark theme DIVERGENCE is NOT witnessed here — it is pinned by the P4.4.2 themed reference-line test + the `computed.rs` from_theme light-vs-dark unit tests.
#[test]
fn pixel_golden_data_bearing_depth_stack() {
    // The pixels MUST come from the P4.4.0 production-shape drive (the pane
    // painted INSIDE its own Runtime::tick frame span, reading the live
    // DevToolsSubscriber ring it just populated) — NOT the bare
    // `v23_p4_27b` `paint_to_surface` helper (which constructs a fresh
    // FrameFlameGraphPane::new() with NO ring → only ever the empty hint).
    // We reuse ONLY the V-23 golden-comparison plumbing (`check_golden`
    // / `GoldenMode`).
    //
    // What this golden witnesses: data-bearing DEPTH-STACKED bars are present
    // in the production-driven raster (the pixel-witness the F10 flat-bar
    // ship lacked). It does NOT witness light-vs-dark theme divergence: the
    // live runtime's PaintCtx cannot be re-themed from this test path (the
    // harness installs the default headless theme — transparent background →
    // the `#333336` chrome fallback with LIGHT text), so a re-themed PAIR
    // would have been two copies of the SAME raster. The genuine light/dark
    // divergence is already pinned by the P4.4.2 themed reference-line test
    // and the `computed.rs` `from_theme` light-vs-dark unit tests; capturing
    // a redundant second golden here under a misleading 'dark' name added no
    // coverage, so this is a SINGLE golden named for what it actually
    // witnesses. The `rows>=2` pre-pin guard below keeps it data-bearing and
    // closes the F10 empty-raster trap.
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let mut harness = driven_pane_harness();

        // Confirm the raster is data-bearing + depth-stacked BEFORE
        // pinning it, so a regenerated golden can never silently capture
        // an empty pane (the F10 trap). P4.7.20a migration: read the EXACT
        // painted-rect depth rows (the classic flame's CONTIGUOUS rows defeat
        // the gap-separated pixel-band count, which now collapses them to 1);
        // the painted `depth` field is the band-aid-immune source of truth.
        let depth_rows = wide_rows_by_depth(&harness).len();
        assert!(
            depth_rows >= 2,
            "[P4.4.1 #6] the golden source raster must be depth-stacked (≥2 depth-rows) \
             before it is pinned — got {depth_rows}. Pinning a flat/empty raster would \
             re-introduce the F10 green-but-broken golden."
        );

        // w5-68 — the LIVE drive above proves the depth stack; its bar widths
        // are wall-clock durations and its spans the runtime's own set, so the
        // golden renders the checked-in scene instead (common::ring_fixture).
        let scene = common::ring_fixture::capture_or_load("p4_4_1_scene");
        common::ring_fixture::replay(&scene);
        harness
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("pane runtime")
            .arm_fault_force_full_clear();
        let _ = harness.tick();
        let depth_rows = wide_rows_by_depth(&harness).len();
        assert!(
            depth_rows >= 2,
            "[P4.4.1 #6] the fixture scene must render depth-stacked too (≥2 depth-rows) — got \
             {depth_rows}."
        );

        // Compare the production-driven frame (and, on macOS, its GPU
        // compositor render) through the V-23 golden plumbing.
        let name = "p4_4_1/flame_graph/data_bearing_depth_stack";
        let r = harness.check_golden(name, GoldenMode::LocalChange);
        if let Err(e) = r {
            panic!(
                "[P4.4.1 #6] data-bearing depth-stacked flame-graph PNG golden mismatch \
                 ({name}) — regenerate with `UPDATE_GOLDENS=1 cargo test -p openapp-devtools \
                 --features devtools,widget-body --test p4_4_1_depth_stacked_icicle`. \
                 This golden is the pixel-witness the original flat-bar ship lacked (F10). \
                 Error: {e}"
            );
        }
    });
}

// Keep the harness's discrimination fixture referenced so a future
// refactor that drops it trips this binary too (the row detector MUST be
// able to tell flat (1) from stacked (2), or none of the above witnesses
// mean anything).
#[test]
fn row_detector_still_discriminates() {
    assert!(
        flame_witness::detect_bar_rows_returns_two_on_two_band_fixture(),
        "[P4.4.1] the P4.4.0 row detector must still return 2 on a synthetic two-band fixture and \
         1 on a one-band fixture — the discrimination guarantee the depth witnesses above rely on."
    );
}
