//! **P4.13 coverage probe [layout/pixel] — two opaque leaves in the
//! DIAGONAL cells of a 2×2 fixed-track grid rasterize to spatially
//! SEPARATED ink regions: the (0,0) leaf inks the TOP-LEFT quadrant and
//! the (1,1) leaf inks the BOTTOM-RIGHT quadrant, with the off-diagonal
//! quadrants left CLEAR — NOT both collapsed/stacked at the origin
//! (positive-path / correctness; GREEN if the feature works).**
//!
//! # Seam — the FULL Grid pipeline, all the way to pixels
//!
//! This is the FIRST probe to carry `Grid` placement through to RASTERIZED
//! pixels. Every prior grid probe stops at the resolved-`Rect` geometry
//! level (`Runtime::bounds_for_test_support()`); none reaches the
//! framebuffer. The chain exercised here, end-to-end through the
//! production in-process pixel harness:
//!
//! ```text
//! WidgetApp::new(Box::new(grid))                 (openapp-widget app.rs:414)
//!   → HeadlessHarness::new(app, 100×100)         (headless.rs:259)
//!     → HeadlessHarness::tick()                  (headless.rs:486 — pre-clears
//!         to App::clear_color, then runs App::draw against a Skia Surface)
//!       → Runtime::layout(tight 100×100 viewport)
//!         → Grid::__lay_out_children             (grid.rs:289)
//!           → grid_helper::lay_out_grid_with_rects_runtime
//!             → GridBuilder::__compute_with_child_rects
//!               → openapp_layout::compute_grid_inner  (col/row placement →
//!                                                      per-cell Taffy rects)
//!         → zip(Grid::children, child_rects)      → per-child absolute bounds
//!       → Runtime::paint → paint_subtree recursive children() walk
//!         → Grid::paint   (grid.rs:231 — NO own visuals; structural)
//!         → Container::paint → SkiaPainter::fill_rrect (container.rs:361 —
//!             each cell leaf's opaque solid fill over its FULL cell bounds)
//!           → solid-color pixels on the harness's owned skia_safe::Surface.
//! ```
//!
//! The pixel observable is read back with `HeadlessHarness::pixel_at`
//! (headless.rs:640 → `Surface::read_pixels`), the same path every other
//! P4.13 pixel probe uses.
//!
//! # Fixture & the TRUE observable (band-aid-immune, non-vacuous)
//!
//! A 2×2 grid of FIXED `Px(50)` tracks (columns = rows = [50, 50]) under a
//! tight 100×100 viewport resolves to four 50×50 cells:
//!
//! ```text
//!     col 0 (x 0..50)   col 1 (x 50..100)
//!   ┌─────────────────┬─────────────────┐
//!   │ cell (0,0)      │ cell (1,0)      │  row 0 (y 0..50)
//!   │ RED leaf        │   (empty)       │
//!   ├─────────────────┼─────────────────┤
//!   │ cell (0,1)      │ cell (1,1)      │  row 1 (y 50..100)
//!   │   (empty)       │ GREEN leaf      │
//!   └─────────────────┴─────────────────┘
//! ```
//!
//! Exactly TWO children are placed, on the DIAGONAL:
//!   * `child_at(0, 0, RED   opaque box)`  → must ink the TOP-LEFT quadrant
//!   * `child_at(1, 1, GREEN opaque box)`  → must ink the BOTTOM-RIGHT quadrant
//!
//! Each leaf is an opaque solid-fill `Container` (host-INDEPENDENT — NO
//! font shaping): `container().background(Solid(c)).child(spacer())`. The
//! spacer flex-grows the container to fill its whole 50×50 cell, and
//! `Container::paint` fills that full cell bounds with the solid color
//! (container.rs:206 background / :361 fill_rrect). `Grid::paint` itself
//! draws nothing (grid.rs:231), so the ONLY ink in the entire frame comes
//! from these two leaves — the off-diagonal cells (1,0) and (0,1) have no
//! child and stay the pre-cleared window background.
//!
//! Classifying every pixel as RED / GREEN / CLEAR by color, the probe
//! splits the framebuffer into the four 50×50 logical quadrants and
//! asserts:
//!
//!   1. the TOP-LEFT quadrant contains RED ink, and its RED-ink CENTROID
//!      lands near the cell-(0,0) center ≈ (25, 25) logical px;
//!   2. the BOTTOM-RIGHT quadrant contains GREEN ink, and its GREEN-ink
//!      CENTROID lands near the cell-(1,1) center ≈ (75, 75) logical px;
//!   3. the two off-diagonal quadrants (TOP-RIGHT around (75,25),
//!      BOTTOM-LEFT around (25,75)) contain NO child ink — neither RED nor
//!      GREEN — i.e. the diagonal separation is visible at the pixel level;
//!   4. RED appears ONLY in the top-left quadrant and GREEN ONLY in the
//!      bottom-right (no leakage of either color into any other quadrant).
//!
//! ## Why this cannot pass vacuously
//!
//! The two leaves carry DISTINCT colors (RED vs GREEN) placed on OPPOSITE
//! diagonal corners. The single most likely Grid defect — placement
//! discarded so both children stack/auto-flow at the parent origin (known
//! defect D's shape, and the auto-flow-to-origin failure the seam_p4_10
//! geometry witness guards) — would pile BOTH fills into the top-left
//! region and leave the bottom-right EMPTY. That trips assertions (2)
//! (no GREEN centroid in bottom-right) and (4) (GREEN found outside its
//! quadrant / bottom-right empty). A centroid check on a SINGLE color in a
//! SINGLE cell could in principle be satisfied by a full-frame flood of
//! that color, so the CROSS-quadrant emptiness asserts (3)+(4) are the
//! load-bearing guard: a flood, a stack-at-origin, or a collapsed grid all
//! fail. Only genuine diagonal placement reaching pixels greens every
//! assertion.
//!
//! # Why this is NOT a duplicate
//!
//! - `seam_p4_10_grid_widget_production_placement.rs` (this crate) asserts
//!   the SAME 2×2 Px(50) placement but at the resolved-`Rect` GEOMETRY
//!   level via `bounds_for_test_support()`; it never paints a pixel.
//! - `probe_p413_cov_layout_grid_*` (gap / fr / minmax / span / single-
//!   cell / auto-track) all assert resolved RECT geometry — none rasterize.
//! - `probe_p413_cov_layout_row_gap_pixel_band.rs` (workspace-tests) is the
//!   only other layout-PIXEL probe; it scans a Row main-axis gap as an
//!   unpainted band on ONE scan line — a different widget (Row/flex, not
//!   Grid), a different observable (a 1-D gap band, not 2-D diagonal cell
//!   separation), and a different code path (flex_helper, not grid_helper).
//!
//! This is the FIRST proof that Grid CELL placement is OBSERVABLE in
//! painted pixels — diagonal cells producing spatially-separated ink
//! quadrants — end-to-end through the production paint + raster path.
//!
//! # Status
//!
//! GREEN if diagonal grid placement reaches the framebuffer correctly. If
//! the two fills collapse to the origin, leak across quadrants, or the
//! bottom-right cell never inks, the probe is an HONEST RED witness of a
//! NEW pixel-level Grid-placement defect beyond the known set — kept
//! honest (no fix / no weaken / no `#[ignore]`).
//!
//! # PIXEL-CAUTION compliance
//!
//! Opaque solid-fill containers (NO font rasterization) — the observable
//! is host-INDEPENDENT spatial STRUCTURE: which quadrant holds ink, and an
//! ink centroid within a generous per-quadrant tolerance. Never exact
//! glyph bytes.
//!
//! # Anchors (re-derived on this worktree, phase4.13-tests)
//!
//! - `HeadlessHarness::new` / `tick` / `tick_n` / `pixel_at` /
//!   `physical_size`: `crates/openapp-platform/src/headless.rs`
//!   (:259 / :486 / :553 / :640 / :327); `tick` pre-clears to
//!   `App::clear_color(MAIN)`.
//! - Grid builder + placement + structural paint:
//!   `crates/openapp-widgets/src/grid.rs` (columns :119, rows :125,
//!   child_at :158, paint :231 no-own-visuals, __lay_out_children :289).
//! - Container background fill: `crates/openapp-widgets/src/container.rs`
//!   (background :206, fill_rrect :361).
//! - `GridTrack`: `crates/openapp-layout/src/layout_ctx.rs:983`.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×pixel; kind=correctness; mechanism=two-distinctly-colored-
//! opaque-leaves-in-the-diagonal-cells-(0,0)+(1,1)-of-a-2x2-Px(50)-grid-
//! must-rasterize-to-ink-in-the-top-left-and-bottom-right-quadrants-with-
//! their-centroids-near-the-cell-centers-(25,25)+(75,75)-and-the-off-
//! diagonal-quadrants-clear-of-both-colors-NOT-collapsed-at-the-origin;
//! P4.13 positive-path GREEN coverage probe`

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::Size;
use openapp_layout::GridTrack;
use openapp_paint::{Color, Paint};
use openapp_platform::app::App;
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::WidgetApp;
use openapp_widgets::Styled;
use openapp_widgets::{container, grid, spacer, Container};

/// Fixed track size (logical px). Both columns and both rows. A tight
/// 100×100 viewport over two 50px tracks per axis resolves to four exact
/// 50×50 cells.
const TRACK: f32 = 50.0;

/// Viewport (logical px) = 2 × TRACK on each axis: the grid exactly fills
/// it, so cell (0,0) = [0,50)×[0,50), cell (1,1) = [50,100)×[50,100).
const WIN: f32 = 2.0 * TRACK; // 100.0

/// cell (0,0) leaf fill — opaque RED (R dominant). Distinct from the
/// cell-(1,1) GREEN and from any plausible (light) window-clear.
const RED: (u8, u8, u8) = (0xE0, 0x10, 0x10);

/// cell (1,1) leaf fill — opaque GREEN (G dominant). Distinct from RED.
const GREEN: (u8, u8, u8) = (0x10, 0xE0, 0x10);

/// Per-channel tolerance for "is this pixel child color `c`?". Saturated
/// fills land within a couple LSBs of the requested color; RED and GREEN
/// differ by ~200 on two channels and from a light clear by ~200, so a
/// tolerance of 40 cleanly separates the three classes.
const COLOR_TOL: i32 = 40;

/// Centroid tolerance (logical px) around each diagonal cell center
/// (25,25) and (75,75). A correct full-cell fill has its ink centroid at
/// the geometric cell center; AA edges + sub-pixel rounding move it by at
/// most ~1px. 10px is far tighter than the 50px separation between the two
/// cell centers, so a stack-at-origin (both centroids ~25,25) or an
/// off-by-a-cell slip cannot hide inside it, yet it is generous enough to
/// never flake on legitimate fills.
const CENTROID_TOL: f32 = 10.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Red,
    Green,
    Clear,
}

fn classify(px: [u8; 4]) -> Class {
    let near = |p: [u8; 4], c: (u8, u8, u8)| {
        (p[0] as i32 - c.0 as i32).abs() <= COLOR_TOL
            && (p[1] as i32 - c.1 as i32).abs() <= COLOR_TOL
            && (p[2] as i32 - c.2 as i32).abs() <= COLOR_TOL
    };
    if near(px, RED) {
        Class::Red
    } else if near(px, GREEN) {
        Class::Green
    } else {
        Class::Clear
    }
}

fn rgb(c: (u8, u8, u8)) -> Color {
    Color::rgb(c.0, c.1, c.2)
}

/// An opaque, host-independent solid-color leaf that fills its whole cell.
/// `container()` returns `c.max` (fills the cell), the `spacer()` keeps it
/// a glyph-free flex leaf, and `Container::paint` fills the full bounds
/// with the solid background color.
fn opaque_box(color: Color) -> Container {
    container().background(Paint::Solid(color)).body(spacer())
}

/// Inclusive-exclusive PHYSICAL pixel rect of one logical quadrant
/// `[lx0,lx1)×[ly0,ly1)` (logical) → physical via `scale`.
struct Quad {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
}

/// Within physical quadrant `q`, count pixels of class `want` and return
/// `(count, centroid_x_physical, centroid_y_physical)`. Centroid is `None`
/// when the count is zero.
fn quad_centroid<A: App>(
    h: &mut HeadlessHarness<A>,
    q: &Quad,
    want: Class,
) -> (u32, Option<(f32, f32)>) {
    let mut n = 0u32;
    let mut sx = 0f64;
    let mut sy = 0f64;
    for y in q.y0..q.y1 {
        for x in q.x0..q.x1 {
            if classify(h.pixel_at(x, y)) == want {
                n += 1;
                sx += x as f64;
                sy += y as f64;
            }
        }
    }
    if n == 0 {
        (0, None)
    } else {
        (n, Some((sx as f32 / n as f32, sy as f32 / n as f32)))
    }
}

/// Count how many pixels of class `want` lie anywhere in physical quadrant
/// `q` (cheaper companion to `quad_centroid` for the emptiness checks).
fn quad_count<A: App>(h: &mut HeadlessHarness<A>, q: &Quad, want: Class) -> u32 {
    quad_centroid(h, q, want).0
}

// SEAM-TEST-TAXONOMY: cell=layout × pixel; kind=correctness; mechanism=two-distinctly-colored-opaque-leaves-in-the-diagonal-cells-(0,0)+(1,1)-of-a-2x2-Px(50)-grid-rasterize-to-top-left-and-bottom-right-ink-quadrants-with-centroids-near-the-cell-centers-while-the-off-diagonal-quadrants-stay-clear-of-both-colors
#[test]
fn grid_diagonal_cells_paint_to_separate_quadrants_not_stacked_at_origin() {
    on_main(|| {
        // 2×2 Px(50) grid; RED leaf at (0,0), GREEN leaf at (1,1).
        let g = || {
            WidgetApp::root(
                grid()
                    .columns(vec![GridTrack::Px(TRACK), GridTrack::Px(TRACK)])
                    .rows(vec![GridTrack::Px(TRACK), GridTrack::Px(TRACK)])
                    .child_at(0, 0, opaque_box(rgb(RED)))
                    .child_at(1, 1, opaque_box(rgb(GREEN))),
            )
        };

        let app = WidgetApp::new(g);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: WIN,
                height: WIN,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // First frame carries registration-time side effects; the second
        // is the steady-state paint.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (pw, ph) = harness.physical_size();
        // Derive scale (default harness scale = 1.0) rather than assume,
        // so the quadrant math holds if the default ever changes.
        let scale = pw as f32 / WIN;
        let mid_x = pw / 2;
        let mid_y = ph / 2;

        // Four physical quadrants from the logical cell grid.
        let tl = Quad {
            x0: 0,
            y0: 0,
            x1: mid_x,
            y1: mid_y,
        };
        let tr = Quad {
            x0: mid_x,
            y0: 0,
            x1: pw,
            y1: mid_y,
        };
        let bl = Quad {
            x0: 0,
            y0: mid_y,
            x1: mid_x,
            y1: ph,
        };
        let br = Quad {
            x0: mid_x,
            y0: mid_y,
            x1: pw,
            y1: ph,
        };

        // ── (1) TOP-LEFT holds RED ink; centroid ≈ cell-(0,0) center. ──
        let (tl_red_n, tl_red_c) = quad_centroid(&mut harness, &tl, Class::Red);
        assert!(
            tl_red_n > 0,
            "[probe grid-diag] cell (0,0)'s RED leaf must ink the TOP-LEFT quadrant; \
             found 0 RED pixels there. The grid placed no ink in cell (0,0) — placement \
             never reached pixels. physical={pw}x{ph}, scale={scale}."
        );
        let (rcx, rcy) = tl_red_c.expect("RED centroid present when count > 0");
        let exp_x = 25.0 * scale; // cell (0,0) center x = 25 logical
        let exp_y = 25.0 * scale; // cell (0,0) center y = 25 logical
        assert!(
            (rcx - exp_x).abs() <= CENTROID_TOL * scale
                && (rcy - exp_y).abs() <= CENTROID_TOL * scale,
            "[probe grid-diag] cell-(0,0) RED ink CENTROID must land near the cell center \
             ≈({exp_x}, {exp_y}) physical px; measured ({rcx}, {rcy}). A wrong centroid means \
             the (0,0) leaf is mis-placed (slid into the wrong cell or collapsed). \
             RED pixels in TL: {tl_red_n}."
        );

        // ── (2) BOTTOM-RIGHT holds GREEN ink; centroid ≈ cell-(1,1). ──
        let (br_grn_n, br_grn_c) = quad_centroid(&mut harness, &br, Class::Green);
        assert!(
            br_grn_n > 0,
            "[probe grid-diag] cell (1,1)'s GREEN leaf must ink the BOTTOM-RIGHT quadrant; \
             found 0 GREEN pixels there. If the (1,1) child collapsed to the origin (the \
             classic placement-discarded / auto-flow-to-origin defect), the bottom-right \
             cell never inks. physical={pw}x{ph}, scale={scale}."
        );
        let (gcx, gcy) = br_grn_c.expect("GREEN centroid present when count > 0");
        let exp_gx = 75.0 * scale; // cell (1,1) center x = 75 logical
        let exp_gy = 75.0 * scale; // cell (1,1) center y = 75 logical
        assert!(
            (gcx - exp_gx).abs() <= CENTROID_TOL * scale
                && (gcy - exp_gy).abs() <= CENTROID_TOL * scale,
            "[probe grid-diag] cell-(1,1) GREEN ink CENTROID must land near the cell center \
             ≈({exp_gx}, {exp_gy}) physical px; measured ({gcx}, {gcy}). A centroid near \
             (25,25) instead means the leaf collapsed to the origin rather than landing in \
             cell (1,1). GREEN pixels in BR: {br_grn_n}."
        );

        // ── (3) DIAGONAL SEPARATION: off-diagonal quadrants carry NO
        //    child ink (neither RED nor GREEN). This is what proves the
        //    two fills are SEPARATED, not flooded/stacked.
        let tr_ink =
            quad_count(&mut harness, &tr, Class::Red) + quad_count(&mut harness, &tr, Class::Green);
        assert_eq!(
            tr_ink, 0,
            "[probe grid-diag] the TOP-RIGHT quadrant (cell (1,0), unpopulated) must be CLEAR \
             of all child ink; found {tr_ink} RED|GREEN pixels. Ink here means a leaf leaked \
             out of its cell or the grid flooded — the diagonal cells are not separated."
        );
        let bl_ink =
            quad_count(&mut harness, &bl, Class::Red) + quad_count(&mut harness, &bl, Class::Green);
        assert_eq!(
            bl_ink, 0,
            "[probe grid-diag] the BOTTOM-LEFT quadrant (cell (0,1), unpopulated) must be CLEAR \
             of all child ink; found {bl_ink} RED|GREEN pixels. Ink here means a leaf leaked \
             out of its cell or the grid flooded — the diagonal cells are not separated."
        );

        // ── (4) NO COLOR BLEED: RED appears ONLY in the top-left, GREEN
        //    ONLY in the bottom-right. Catches a stack-at-origin (GREEN
        //    would appear in TL) or any spill. Combined with (1)-(3) the
        //    full quadrant map is pinned: TL=RED, BR=GREEN, TR=BL=clear.
        let red_outside_tl = quad_count(&mut harness, &tr, Class::Red)
            + quad_count(&mut harness, &bl, Class::Red)
            + quad_count(&mut harness, &br, Class::Red);
        assert_eq!(
            red_outside_tl, 0,
            "[probe grid-diag] RED (cell (0,0) leaf) must appear ONLY in the top-left quadrant; \
             found {red_outside_tl} RED pixels in other quadrants. RED outside TL means the \
             (0,0) leaf spilled across cell boundaries."
        );
        let green_outside_br = quad_count(&mut harness, &tl, Class::Green)
            + quad_count(&mut harness, &tr, Class::Green)
            + quad_count(&mut harness, &bl, Class::Green);
        assert_eq!(
            green_outside_br, 0,
            "[probe grid-diag] GREEN (cell (1,1) leaf) must appear ONLY in the bottom-right \
             quadrant; found {green_outside_br} GREEN pixels in other quadrants. GREEN in the \
             TOP-LEFT specifically is the signature of the placement-discarded defect — both \
             children stacked at the origin instead of landing on the diagonal."
        );
    });
}
