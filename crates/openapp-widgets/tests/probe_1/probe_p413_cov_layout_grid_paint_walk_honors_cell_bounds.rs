//! P4.13 COVERAGE — POSITIVE-PATH correctness probe for the runtime PAINT
//! WALK over a `Grid`: `paint_subtree` paints each grid child at its CELL
//! bounds (origin + size), and the structural `Grid` itself paints nothing.
//!
//! # What this covers that the prior suite does not
//!
//! The existing grid coverage probes
//! (`probe_p413_cov_layout_grid_single_cell_child_size_tracks`,
//! `..._grid_gap_separates_columns`, `..._grid_minmax_track_bounds`,
//! `..._grid_row_span_height`, `seam_p4_10_grid_widget_production_placement`)
//! all read back grid-child geometry from the `WidgetBounds` sidecar after
//! `Runtime::layout` — they verify the LAYOUT pass computes the right cell
//! rects. NONE of them drives the PAINT pass: no grid test asserts that the
//! runtime's `paint_subtree` recursion actually invokes each grid child's
//! `paint()` body with the cell rect (vs the parent rect, vs (0,0), vs a
//! stacked origin). `seam_disclosure_group_runtime_walk_paints_body` covers
//! the paint-walk reach for `DisclosureGroup` (one child, no grid placement)
//! but not for `Grid`'s positional cell layout.
//!
//! This probe is the paint-side companion: it pins that the rect each grid
//! child receives FROM the runtime's paint walk equals its cell rect.
//!
//! # Seam
//!
//! ```text
//! Runtime::layout(viewport)              -> WidgetBounds sidecar (cell rects)
//! Runtime::paint(painter)                (runtime.rs:5570)
//!   -> paint_subtree(arena, bounds, ctx, root)            (runtime.rs:7990)
//!        let rect = bounds.get(id)                         (runtime.rs:7994)
//!        widget.paint(ctx, rect)                           (runtime.rs:8063)
//!        for child in widget.children(): paint_subtree(.., child)  (8078-8082)
//!   -> Grid::paint(ctx, bounds) is a NO-OP                 (grid.rs:231-236)
//!   -> each Container child's paint(ctx, cell_rect) fills cell_rect
//!      via ctx.painter.fill_rrect(bounds, 0.0, &bg)        (container.rs:361)
//! ```
//!
//! The recording [`MockPainter`] captures every `fill_rrect` call. Each grid
//! child is a `Container` with a DISTINCT opaque solid color, so the captured
//! fills can be mapped back to their declared cell by color WITHOUT relying on
//! paint-call ordering. The rect carried by each child's fill IS the rect
//! `paint_subtree` passed to `widget.paint(...)` — i.e. the cell rect.
//!
//! # Fixture (gap=0, viewport = total track extent = 120 × 90)
//!
//! ```text
//! columns = [Px(50), Px(70)]   rows = [Px(30), Px(60)]
//!
//!            col0 (50)      col1 (70)
//!          +-----------+----------------+
//! row0(30) | RED       | GREEN          |
//!          | (0,0)50x30| (50,0)70x30    |
//!          +-----------+----------------+
//! row1(60) | BLUE      | YELLOW         |
//!          | (0,30)    | (50,30)        |
//!          | 50x60     | 70x60          |
//!          +-----------+----------------+
//! ```
//!
//! Every cell has a DISTINCT origin AND a distinct size — asymmetric tracks
//! (50≠70, 30≠60) so a width-only or height-only stretch bug is caught, and
//! no two cells share a rect.
//!
//! # Band-aid immunity
//!
//!   - Color-keyed mapping: the assertion ties a SPECIFIC color to a SPECIFIC
//!     cell rect; painting all four at the parent rect (paint-walk ignores
//!     cell layout) FAILS because the parent rect (0,0,120,90) ≠ any cell.
//!   - Painting at the WRONG cell (transposed rows/cols, axis leak) FAILS the
//!     per-color origin+size match.
//!   - A no-op grid child paint (no fill emitted) FAILS the "4 distinct fills"
//!     count.
//!   - The structural `Grid` painting its own backdrop would emit a fifth fill
//!     at the parent rect with no known child color — asserted absent.
//!   - The expected cell rects are pinned to literal Taffy positions
//!     ((0,0),(50,0),(0,30),(50,30)), so the test cannot vacuously pass by
//!     echoing whatever the runtime produced — it must produce the RIGHT cells.
//!
//! GREEN if the runtime paint walk honors each child's cell bounds.
//!
//! Run (single named target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-widgets \
//!   --test probe_p413_cov_layout_grid_paint_walk_honors_cell_bounds
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use common::on_main;
use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::GridTrack;
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::{Container, Grid};

// ── Fixture geometry ───────────────────────────────────────────────────
const COL0_W: f32 = 50.0;
const COL1_W: f32 = 70.0;
const ROW0_H: f32 = 30.0;
const ROW1_H: f32 = 60.0;
const TOTAL_W: f32 = COL0_W + COL1_W; // 120
const TOTAL_H: f32 = ROW0_H + ROW1_H; // 90

// ── Distinct opaque cell colors (alpha 0xFF so the fill is emitted; the
//    is_fully_transparent short-circuit in Container::paint is NOT hit). ──
const RED: Color = Color::rgb(0xFF, 0x00, 0x00); // cell (0,0)
const GREEN: Color = Color::rgb(0x00, 0xFF, 0x00); // cell (1,0)
const BLUE: Color = Color::rgb(0x00, 0x00, 0xFF); // cell (0,1)
const YELLOW: Color = Color::rgb(0xFF, 0xFF, 0x00); // cell (1,1)

/// A list of `(color, rect)` pairs captured per cell — used twice (the
/// painter-side solid fills and the layout-bounds-side child rects), so it
/// factors out the otherwise-repeated `Vec<(Color, Rect)>` shape.
type CellCaptures = Vec<(Color, Rect)>;

/// The expected ABSOLUTE cell rect for each color, pinned to literal Taffy
/// positions (gap=0). `(color, expected_rect)`.
fn expected_cells() -> [(Color, Rect); 4] {
    [
        (RED, openapp_geo::space::Rect::new(0.0, 0.0, COL0_W, ROW0_H)),
        (
            GREEN,
            openapp_geo::space::Rect::new(COL0_W, 0.0, COL1_W, ROW0_H),
        ),
        (
            BLUE,
            openapp_geo::space::Rect::new(0.0, ROW0_H, COL0_W, ROW1_H),
        ),
        (
            YELLOW,
            openapp_geo::space::Rect::new(COL0_W, ROW0_H, COL1_W, ROW1_H),
        ),
    ]
}

/// A leaf `Container` with a solid opaque background and zero corner radius.
/// Its `paint()` body calls `ctx.painter.fill_rrect(bounds, 0.0, &bg)` — the
/// `bounds` being exactly the rect `paint_subtree` hands it (the cell rect).
fn cell(color: Color) -> Container {
    Container::new()
        .background(Paint::Solid(color))
        .corner_radius(0.0)
}

/// Extract the solid color of a fill call, or `None` for non-solid / non-fill.
fn fill_solid(call: &PaintCall) -> Option<(Color, Rect)> {
    match call {
        PaintCall::FillRrect {
            rect,
            paint: Paint::Solid(c),
            ..
        }
        | PaintCall::FillRect {
            rect,
            paint: Paint::Solid(c),
        } => Some((*c, *rect)),
        _ => None,
    }
}

/// Approximate-equal for two rects (sub-pixel Taffy rounding tolerance).
fn rect_close(a: Rect, b: Rect) -> bool {
    let eps = 0.5_f32;
    (a.origin.x - b.origin.x).abs() < eps
        && (a.origin.y - b.origin.y).abs() < eps
        && (a.size.width - b.size.width).abs() < eps
        && (a.size.height - b.size.height).abs() < eps
}

// SEAM-TEST-TAXONOMY: cell=L4×L6; kind=positive-path-correctness; mechanism=Runtime::paint -> paint_subtree recursion paints each Grid child's Container background at its CELL rect (color-keyed fill capture via MockPainter), and the structural Grid paints no backdrop — paint-side companion to the layout-only grid cell-size probes (P4.13 cov)
#[test]
fn grid_paint_walk_paints_each_child_at_its_cell_bounds() {
    let known_colors = [
        RED.to_rgba_u32(),
        GREEN.to_rgba_u32(),
        BLUE.to_rgba_u32(),
        YELLOW.to_rgba_u32(),
    ];

    let (solid_fills, child_rects_from_bounds): (CellCaptures, CellCaptures) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build a 2×2 grid of distinctly-colored Containers ──
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(413).unwrap()));
            let grid = runtime.scope_run(|| {
                Grid::new()
                    .columns(vec![GridTrack::Px(COL0_W), GridTrack::Px(COL1_W)])
                    .rows(vec![GridTrack::Px(ROW0_H), GridTrack::Px(ROW1_H)])
                    .gap(0.0)
                    .child_at(0, 0, cell(RED))
                    .child_at(1, 0, cell(GREEN))
                    .child_at(0, 1, cell(BLUE))
                    .child_at(1, 1, cell(YELLOW))
            });

            // ── Production layout pass ─────────────────────────────
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(grid));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: TOTAL_W,
                height: TOTAL_H,
            });

            // ── Cross-reference: per-child bounds entries (the rects
            //    paint_subtree will hand to each child's paint). Keyed by
            //    declaration order, which matches Grid::children(). ──
            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("grid root present in arena")
                .children(&mut child_ids);
            let bounds = runtime.bounds_for_test_support();
            let decl_colors = [RED, GREEN, BLUE, YELLOW];
            let child_rects_from_bounds: Vec<(Color, Rect)> = child_ids
                .iter()
                .zip(decl_colors.iter())
                .map(|(id, c)| {
                    (
                        *c,
                        bounds
                            .get(*id)
                            .expect("each grid child must have a bounds entry"),
                    )
                })
                .collect();

            // ── Production PAINT pass into the recording painter ───
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);

            // Keep only SOLID fills whose color is one of our cell
            // colors — Container border/shadow are disabled (default),
            // so the only solid fills are the four cell backgrounds.
            let solid_fills: Vec<(Color, Rect)> = spy.calls.iter().filter_map(fill_solid).collect();

            (solid_fills, child_rects_from_bounds)
        })
    });

    // ── 1. Exactly four KNOWN-COLOR fills landed (one per cell). ──────
    let cell_fills: Vec<(Color, Rect)> = solid_fills
        .iter()
        .copied()
        .filter(|(c, _)| known_colors.contains(&c.to_rgba_u32()))
        .collect();
    assert_eq!(
        cell_fills.len(),
        4,
        "[P4.13 cov] paint walk must invoke each of the 4 grid children's \
         paint() exactly once, emitting one cell-colored fill each. Got {} \
         cell-colored fills. All solid fills recorded: {:?}",
        cell_fills.len(),
        solid_fills
    );

    // ── 2. No EXTRA solid fill from the structural Grid itself. ───────
    //
    // Grid::paint is a no-op (grid.rs:231-236); if it ever painted a
    // backdrop it would emit a solid fill with a non-cell color (or a
    // cell color at the parent rect). The total solid-fill count must
    // equal the 4 child fills.
    assert_eq!(
        solid_fills.len(),
        4,
        "[P4.13 cov] the structural Grid must paint NO backdrop of its own — \
         the only solid fills should be the 4 child cells. Got {} solid \
         fill(s): {:?}",
        solid_fills.len(),
        solid_fills
    );

    // ── 3. Each color painted at EXACTLY its expected cell rect. ──────
    //
    // LOAD-BEARING: this ties a specific color to a specific cell rect,
    // pinned to literal Taffy positions. A paint walk that ignored cell
    // layout (every child at the parent rect) or transposed cells FAILS.
    for (color, expected) in expected_cells() {
        let got = cell_fills
            .iter()
            .find(|(c, _)| c.to_rgba_u32() == color.to_rgba_u32())
            .map(|(_, r)| *r)
            .unwrap_or_else(|| {
                panic!(
                    "[P4.13 cov] cell color {:#010X} was never painted; \
                     recorded cell fills: {:?}",
                    color.to_rgba_u32(),
                    cell_fills
                )
            });
        assert!(
            rect_close(got, expected),
            "[P4.13 cov] grid child color {:#010X} must be painted at its CELL \
             rect {:?} via the runtime paint_subtree walk, but its fill landed \
             at {:?}. A rect at the parent (0,0,{TOTAL_W},{TOTAL_H}) means the \
             paint walk ignored cell layout; a transposed rect means cols/rows \
             were swapped or an axis leaked.",
            color.to_rgba_u32(),
            expected,
            got
        );
    }

    // ── 4. Paint rect == the layout WidgetBounds entry (seam closure). ─
    //
    // The rect each child painted into must equal the rect the layout pass
    // stored for that child — proving paint_subtree threads the SAME
    // bounds.get(id) value into widget.paint(ctx, rect) (runtime.rs:7994
    // -> 8063), not a recomputed or parent rect.
    for (color, paint_rect) in &cell_fills {
        let bounds_rect = child_rects_from_bounds
            .iter()
            .find(|(c, _)| c.to_rgba_u32() == color.to_rgba_u32())
            .map(|(_, r)| *r)
            .expect("color present in bounds cross-reference");
        assert!(
            rect_close(*paint_rect, bounds_rect),
            "[P4.13 cov] the rect handed to child {:#010X}'s paint() ({:?}) \
             must equal its layout WidgetBounds entry ({:?}) — paint_subtree \
             must pass `bounds.get(id)` straight through to widget.paint.",
            color.to_rgba_u32(),
            paint_rect,
            bounds_rect
        );
    }
}
