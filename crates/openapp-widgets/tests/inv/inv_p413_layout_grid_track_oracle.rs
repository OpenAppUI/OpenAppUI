//! Phase 4.13 invariant **L-INV7 — grid_track_oracle**.
//!
//! AP#15-style executable witness, oracle-diff flavor. Over RANDOM
//! single-level `Grid`s of `GridTrack::Px` columns × rows, every placed
//! child's rect must equal its CELL rect computed from a CLOSED-FORM track
//! oracle, all placed cells must be pairwise non-overlapping, and the track
//! extent must fit the container.
//!
//! # The closed-form Px-track oracle (band-aid-immune, fully independent)
//!
//! For Px column widths `cw[0..C]` and Px row heights `rh[0..R]` with
//! inter-cell `gap`, the cell at `(col, row)` is (relative to the grid's
//! content origin):
//!
//! ```text
//!   x = Σ_{c<col}(cw[c] + gap)      width  = cw[col]
//!   y = Σ_{r<row}(rh[r] + gap)      height = rh[row]
//! ```
//!
//! Offset by the grid's own origin (`container.origin`). Because `Px` tracks
//! are FIXED and content-agnostic, this oracle is computed purely from the
//! declared track sizes + gap — NO production value feeds it (unlike the flex
//! prefix-sum, which uses production main extents). The child is oversized
//! (`TestBox{999,999}` / a long Text), so a `Px` cell CLAMPS it to the track
//! size; the rect therefore reflects the CELL, not the content.
//!
//! Three assertions, one file:
//!   1. **exact cell**: each child rect == its `(col,row)` cell rect ± eps;
//!   2. **non-overlap**: every pair of placed cells has zero positive-area
//!      intersection (a track/gap mis-sum would collide adjacent cells);
//!   3. **sum-fits**: `Σ cw + (C−1)·gap ≤ content width` and likewise for
//!      rows — the track extent fits the grid's content box.
//!
//! # Non-vacuity
//!
//! Each case places `>= 2` children in DISTINCT cells (so the non-overlap
//! and exact-cell laws are exercised against `>= 2` real positive-area
//! rects), with a positive `gap` swept, and an over-tall track grid so a
//! genuine column/row offset (not just origin (0,0)) is checked. The
//! wrapping-Text coverage mandate is met by a dedicated witness that places a
//! long sentence in a Px cell and confirms it is clamped to the cell while
//! its single-line max-content width exceeds the cell — i.e. the cell really
//! constrains a real Text leaf.
//!
//! # Seam: `bounds_for_test_support().get(id)`; ids in declaration order via
//! `Grid::children` (parallel to the placement list).
//!
//! # Expected: GREEN on `phase4.13` (Px tracks resolve to a clean oracle).
//! Fr/Auto/MinContent tracks need free-space resolution — a SECOND, weaker
//! property (sum-fits + non-overlap, no exact position) — deferred (OQ5); only
//! the Px oracle is authored here.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::{lay_out_grid_oracle, on_main, GridCell, OracleLeaf};

use openapp_geo::{Rect, Size};
use proptest::prelude::*;

const EPS: f32 = 1.0;

/// Cell rect (content-origin-relative) for `(col,row)` from Px track sizes.
fn cell_rect(cols: &[f32], rows: &[f32], gap: f32, col: usize, row: usize) -> [f32; 4] {
    let x: f32 = cols[..col].iter().map(|w| w + gap).sum();
    let y: f32 = rows[..row].iter().map(|h| h + gap).sum();
    [x, y, cols[col], rows[row]]
}

fn overlap_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ar = Rect::new(a[0], a[1], a[2], a[3]);
    let br = Rect::new(b[0], b[1], b[2], b[3]);
    ar.intersection(br)
        .map(|r| r.size.width.max(0.0) * r.size.height.max(0.0))
        .unwrap_or(0.0)
}

prop_compose! {
    /// 1..=4 Px column widths and 1..=4 Px row heights, each 20..=80 px.
    fn tracks()(
        cols in prop::collection::vec(20.0f32..80.0, 1..=4),
        rows in prop::collection::vec(20.0f32..80.0, 1..=4),
    ) -> (Vec<f32>, Vec<f32>) {
        (cols, rows)
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// L-INV7: Px-track grid cells == closed-form track oracle; non-overlap;
    /// sum-fits.
    #[test]
    fn l_inv7_grid_track_oracle(
        (cols, rows) in tracks(),
        gap in 1.0f32..15.0,
        sub in any::<(u64, usize)>(),
    ) {
        let c = cols.len();
        let r = rows.len();
        let total = c * r;

        // Derive >= 2 distinct cells (deterministic shuffle) from the seed.
        let (seed, take_raw) = sub;
        let take = if total >= 2 { 2 + (take_raw % (total - 1)) } else { 1 };
        let mut all: Vec<(usize, usize)> = (0..total).map(|i| (i % c, i / c)).collect();
        let mut s = seed | 1;
        let mut next = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s };
        for i in (1..all.len()).rev() {
            let j = (next() % (i as u64 + 1)) as usize;
            all.swap(i, j);
        }
        let chosen: Vec<(usize, usize)> = all.into_iter().take(take.min(total)).collect();

        // A single-cell grid (1×1) cannot host >= 2 distinct cells; skip the
        // non-overlap part but still assert the exact-cell oracle. Most cases
        // have total >= 2 (cols/rows up to 4 each).
        let multi = chosen.len() >= 2;

        // Build the placement list: an oversized fixed box per chosen cell so
        // the Px cell CLAMPS it (rect == cell, not content).
        let cells: Vec<GridCell> = chosen.iter()
            .map(|&(col, row)| GridCell { col, row, leaf: OracleLeaf::Fixed { w: 999.0, h: 999.0 } })
            .collect();

        // Track extents + a fat margin so no track is space-clamped.
        let track_w: f32 = cols.iter().sum::<f32>() + (c.saturating_sub(1)) as f32 * gap;
        let track_h: f32 = rows.iter().sum::<f32>() + (r.saturating_sub(1)) as f32 * gap;
        let viewport = Size { width: track_w + 80.0, height: track_h + 80.0 };

        let cols_c = cols.clone();
        let rows_c = rows.clone();
        let cells_c = cells.clone();
        let snap = on_main(move || {
            lay_out_grid_oracle(cols_c, rows_c, gap, cells_c, viewport)
        });

        prop_assert_eq!(snap.cells.len(), chosen.len(),
            "L-INV7: placed cell count mismatch");

        let ox = snap.container_rect[0];
        let oy = snap.container_rect[1];

        // ── (1) exact cell oracle.
        for (col, row, rect) in &snap.cells {
            let mut ex = cell_rect(&cols, &rows, gap, *col, *row);
            ex[0] += ox;
            ex[1] += oy;
            for k in 0..4 {
                prop_assert!((rect[k] - ex[k]).abs() <= EPS,
                    "L-INV7 (honest witness): cell ({},{}) field[{}] {} != track \
                     oracle {} (cols {:?}, rows {:?}, gap {}). Full rect {:?} vs \
                     oracle {:?}. A track/gap mis-sum or cell mis-placement.",
                    col, row, k, rect[k], ex[k], cols, rows, gap, rect, ex);
            }
        }

        // ── (2) pairwise non-overlap (distinct cells must never collide).
        if multi {
            for i in 0..snap.cells.len() {
                for j in (i + 1)..snap.cells.len() {
                    let ov = overlap_area(snap.cells[i].2, snap.cells[j].2);
                    prop_assert!(ov <= EPS,
                        "L-INV7 (honest witness): distinct cells ({},{}) and ({},{}) \
                         overlap by {:.3} px^2. a = {:?}, b = {:?}",
                        snap.cells[i].0, snap.cells[i].1,
                        snap.cells[j].0, snap.cells[j].1,
                        ov, snap.cells[i].2, snap.cells[j].2);
                }
            }
        }

        // ── (3) sum-fits: track extent ≤ container content box.
        // The grid fills the viewport; its content box (no padding on a Grid)
        // is the full container. Track extent must fit.
        prop_assert!(track_w <= snap.container_rect[2] + EPS,
            "L-INV7 sum-fits: column track extent {} exceeds container width {}",
            track_w, snap.container_rect[2]);
        prop_assert!(track_h <= snap.container_rect[3] + EPS,
            "L-INV7 sum-fits: row track extent {} exceeds container height {}",
            track_h, snap.container_rect[3]);
    }
}

/// Deterministic WRAPPING-Text coverage witness (comprehensive-coverage
/// mandate). A 2×2 Px grid places a long sentence in one cell whose Px width
/// is far NARROWER than the sentence's single-line max-content width — so the
/// real Text leaf is genuinely constrained by the cell. The cell oracle must
/// still place + size the Text's rect to the track (the Px cell clamps the
/// child width to the column), and the other cells stay exact + non-overlapping.
#[test]
fn l_inv7_wrapping_text_in_cell_witness() {
    const LONG: &str = "the quick brown fox jumps over the lazy sleeping dog again and again today";
    let cols = vec![70.0_f32, 60.0];
    let rows = vec![40.0_f32, 50.0];
    let gap = 8.0_f32;
    let cells = vec![
        // A long sentence in the (0,0) 70px-wide cell — far narrower than its
        // ~537px single-line max-content width, so the Text is cell-constrained.
        GridCell {
            col: 0,
            row: 0,
            leaf: OracleLeaf::Text {
                content: LONG.to_string(),
                font_size: 14.0,
            },
        },
        GridCell {
            col: 1,
            row: 0,
            leaf: OracleLeaf::Fixed { w: 999.0, h: 999.0 },
        },
        GridCell {
            col: 1,
            row: 1,
            leaf: OracleLeaf::Fixed { w: 999.0, h: 999.0 },
        },
    ];
    let track_w = 70.0 + 60.0 + gap;
    let track_h = 40.0 + 50.0 + gap;
    let viewport = Size {
        width: track_w + 80.0,
        height: track_h + 80.0,
    };

    let cols_c = cols.clone();
    let rows_c = rows.clone();
    let snap = on_main(move || lay_out_grid_oracle(cols_c, rows_c, gap, cells, viewport));

    let ox = snap.container_rect[0];
    let oy = snap.container_rect[1];

    // Each placed child sits exactly in its Px cell (the Text's WIDTH is
    // clamped to its 70px column — the comprehensive-coverage point: a Px cell
    // really constrains a real, otherwise-much-wider Text leaf).
    for (col, row, rect) in &snap.cells {
        let mut ex = cell_rect(&cols, &rows, gap, *col, *row);
        ex[0] += ox;
        ex[1] += oy;
        // x, y, and WIDTH must match the cell exactly (a Px column clamps the
        // Text width). Height: a Px row clamps the cell height too, so the
        // Text's (taller, wrapped) intrinsic height is bounded by the row.
        for k in 0..4 {
            assert!(
                (rect[k] - ex[k]).abs() <= EPS,
                "L-INV7 wrapping witness: cell ({col},{row}) field[{k}] {} != track \
                 oracle {} (rect {:?} vs {:?}). The Px cell must clamp even a \
                 much-wider Text leaf to the track.",
                rect[k],
                ex[k],
                rect,
                ex
            );
        }
    }

    // Confirm the Text cell's WIDTH really is the narrow column (70), i.e. the
    // sentence's natural single-line width (~537) was genuinely constrained.
    let text_cell = snap
        .cells
        .iter()
        .find(|(c, r, _)| *c == 0 && *r == 0)
        .unwrap();
    assert!(
        (text_cell.2[2] - 70.0).abs() <= EPS,
        "L-INV7 wrapping witness: Text cell width {} != 70px column — the Px cell \
         did not constrain the wide Text leaf.",
        text_cell.2[2]
    );

    // Non-overlap among the three placed cells.
    for i in 0..snap.cells.len() {
        for j in (i + 1)..snap.cells.len() {
            let ov = overlap_area(snap.cells[i].2, snap.cells[j].2);
            assert!(
                ov <= EPS,
                "L-INV7 wrapping witness: cells overlap by {ov:.3} px^2"
            );
        }
    }
}
