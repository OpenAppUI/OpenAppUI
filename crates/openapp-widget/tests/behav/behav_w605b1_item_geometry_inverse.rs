//! **w6-05b1 — the item geometry is ONE recipe: a row's rect and the row at a
//! point are inverses, for uniform and variable rows, exact or clamped.**
//!
//! The runtime resolves the item under the pointer through
//! `ItemGeometry::position_at`; hosts damage and place rows through
//! `rect_of`; a drag that drops between rows picks through
//! `position_clamped` (ReorderableColumn's bucketing, card `w6-05b1`). The
//! invariant pinned here is that the three never disagree: every point inside
//! row `k`'s rect is row `k`, the rows tile without gaps or overlaps, and the
//! clamped door picks the first / last row outside the rows.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::space::{Committed, Point, Rect};
use openapp_widget::{
    GridAxis, GridGeometry, GridKeys, GridSpan, GridSpans, ItemGeometry, RowKeys,
};

const REGION: Rect<Committed> = Rect::new(10.0, 0.0, 200.0, 1000.0);

/// A point at `y` (the one-axis rows read only `y`).
fn at(y: f32) -> Point<Committed> {
    Point::new(REGION.origin.x + 5.0, y)
}

/// Geometries under test with their row count: a uniform pitch, and a menu's
/// rows (label, label, a short separator, label, label).
fn geometries() -> Vec<(&'static str, ItemGeometry, usize)> {
    let ends: Rc<[f32]> = Rc::from(vec![23.0, 46.0, 58.0, 81.0, 104.0]);
    vec![
        ("uniform", ItemGeometry::uniform(17.0, 23.0), 6),
        ("extents", ItemGeometry::extents(17.0, ends), 5),
    ]
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=ItemGeometry's rect_of and position_at are inverses for uniform and variable rows: rows tile (row k's bottom is row k+1's top), every sampled y inside row k's rect resolves to k, a y above the first row resolves to none
#[test]
fn a_rows_rect_and_the_row_at_a_point_are_inverses() {
    let mut failures = Vec::new();
    for (name, g, n) in geometries() {
        for k in 0..n {
            let r = g.rect_of(k, REGION);
            if r.size.height <= 0.0 {
                failures.push(format!("{name}: row {k} has no height ({r:?})"));
                continue;
            }
            if r.origin.x != REGION.origin.x || r.size.width != REGION.size.width {
                failures.push(format!(
                    "{name}: row {k} does not span the region's width ({r:?})"
                ));
            }
            if k + 1 < n {
                let next = g.rect_of(k + 1, REGION);
                if (r.origin.y + r.size.height - next.origin.y).abs() > 1e-4 {
                    failures.push(format!(
                        "{name}: row {k} ends at {} but row {} starts at {}",
                        r.origin.y + r.size.height,
                        k + 1,
                        next.origin.y
                    ));
                }
            }
            for t in [0.0, 0.25, 0.5, 0.75, 0.999] {
                let y = r.origin.y + t * r.size.height;
                if g.position_at(at(y)) != Some(k) {
                    failures.push(format!(
                        "{name}: y = {y} lies in row {k}'s rect {r:?} but resolves to {:?}",
                        g.position_at(at(y))
                    ));
                }
            }
        }
        let above = g.rect_of(0, REGION).origin.y - 0.5;
        if g.position_at(at(above)).is_some() {
            failures.push(format!(
                "{name}: y = {above} above the first row resolves to {:?}",
                g.position_at(at(above))
            ));
        }
        if g.position_at(at(f32::NAN)).is_some() {
            failures.push(format!("{name}: a NaN y resolves to a row"));
        }
    }
    assert!(
        failures.is_empty(),
        "[w6-05b1] rect_of / position_at disagree:\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=ItemGeometry::position_clamped picks the row under y inside the rows and the first / last row outside them (above, below, NaN, ±infinity); an empty model or a non-positive pitch has no row
#[test]
fn the_clamped_inverse_picks_the_end_rows_outside_the_rows() {
    let mut failures = Vec::new();
    for (name, g, n) in geometries() {
        let last = g.rect_of(n - 1, REGION);
        let cases = [
            ("inside row 1", g.rect_of(1, REGION).origin.y + 1.0, Some(1)),
            ("above the rows", -1000.0, Some(0)),
            (
                "below the rows",
                last.origin.y + last.size.height + 500.0,
                Some(n - 1),
            ),
            ("NaN", f32::NAN, Some(0)),
            ("+inf", f32::INFINITY, Some(n - 1)),
            ("-inf", f32::NEG_INFINITY, Some(0)),
        ];
        for (case, y, want) in cases {
            if g.position_clamped(at(y), n) != want {
                failures.push(format!(
                    "{name} {case} (y = {y}): {:?}, want {want:?}",
                    g.position_clamped(at(y), n)
                ));
            }
        }
        if g.position_clamped(at(20.0), 0).is_some() {
            failures.push(format!("{name}: an empty model has a row"));
        }
    }
    if (ItemGeometry::uniform(0.0, 0.0))
        .position_clamped(at(5.0), 3)
        .is_some()
    {
        failures.push("a zero pitch has a row".to_string());
    }
    assert!(
        failures.is_empty(),
        "[w6-05b1] the clamped inverse:\n{}",
        failures.join("\n")
    );
}

/// An axis of `count` tracks of `base` px, with some tracks overridden.
struct Axis {
    ends: Vec<f32>,
}

impl Axis {
    fn new(count: usize, base: f32, overrides: &[(usize, f32)]) -> Self {
        let mut end = 0.0;
        let ends = (0..count)
            .map(|i| {
                end += overrides
                    .iter()
                    .find(|(k, _)| *k == i)
                    .map_or(base, |(_, px)| *px);
                end
            })
            .collect();
        Self { ends }
    }
}

impl GridAxis for Axis {
    fn count(&self) -> usize {
        self.ends.len()
    }
    fn offset_of(&self, index: usize) -> f32 {
        if index == 0 {
            0.0
        } else {
            self.ends
                .get(index - 1)
                .or(self.ends.last())
                .copied()
                .unwrap_or(0.0)
        }
    }
    fn extent_of(&self, index: usize) -> f32 {
        self.ends.get(index).copied().unwrap_or(0.0) - self.offset_of(index)
    }
    fn index_at(&self, px: f32) -> usize {
        if self.ends.is_empty() || px <= 0.0 {
            return 0;
        }
        self.ends
            .partition_point(|end| *end <= px)
            .min(self.ends.len() - 1)
    }
}

/// Card `w6-05b3a` — the two-axis geometry is ONE recipe too: every point
/// of a visible cell's rect resolves to that cell (pinned and scrolled
/// tracks, Ltr and Rtl, a merged span at its anchor), points over the bands
/// resolve to none, the clamped inverse picks the nearest visible cell, and
/// positions are row-major over `GridKeys`.
#[test]
fn a_grid_cell_rect_and_the_cell_at_a_point_are_inverses() {
    let frame = Rect::<Committed>::new(30.0, 20.0, 400.0, 260.0);
    let mut failures = Vec::new();
    for rtl in [false, true] {
        let span = GridSpan::new(4, 3, 2, 2);
        let spans: GridSpans = Rc::new(move |r, c| {
            (r >= span.row && r < span.row + span.rows && c >= span.col && c < span.col + span.cols)
                .then_some(span)
        });
        let g = GridGeometry::new(
            frame,
            Rc::new(Axis::new(40, 20.0, &[(3, 34.0), (7, 9.0)])),
            Rc::new(Axis::new(25, 50.0, &[(1, 31.0), (5, 80.0)])),
        )
        .with_leading(40.0)
        .with_top(22.0)
        .with_offset(openapp_geo::space::Point::new(37.0, 53.0))
        .with_frozen_rows(1)
        .with_frozen_cols(2)
        .with_spans(Some(spans))
        .with_rtl(rtl);
        let grid = ItemGeometry::Grid(g.clone());
        let keys = GridKeys::new(40, 25);
        let dir = if rtl { "Rtl" } else { "Ltr" };
        // Every whole point of the frame: the cell under it holds it, and
        // its key round-trips through the linear position.
        let mut x = frame.origin.x + 0.5;
        while x < frame.origin.x + frame.size.width {
            let mut y = frame.origin.y + 0.5;
            while y < frame.origin.y + frame.size.height {
                let p = Point::new(x, y);
                let logical_x = if rtl {
                    frame.origin.x + frame.size.width - x
                } else {
                    x - frame.origin.x
                };
                let in_band = logical_x < g.leading || y - frame.origin.y < g.top;
                match grid.position_at(p) {
                    None if !in_band => {
                        failures.push(format!("{dir}: body point {p:?} resolves to no cell"))
                    }
                    Some(position) if in_band => {
                        failures.push(format!("{dir}: band point {p:?} resolves to {position}"))
                    }
                    Some(position) => {
                        let cell = keys.key_at(position).expect("a key");
                        if keys.position(&cell) != Some(position) {
                            failures.push(format!(
                                "{dir}: {cell:?} does not round-trip position {position}"
                            ));
                        }
                        let r = grid.rect_of(position, frame);
                        // A pinned cell covers its scrolled neighbour: only
                        // the topmost track under the point is checked.
                        let inside = p.x >= r.origin.x - 0.01
                            && p.x <= r.origin.x + r.size.width + 0.01
                            && p.y >= r.origin.y - 0.01
                            && p.y <= r.origin.y + r.size.height + 0.01;
                        if !inside {
                            failures.push(format!("{dir}: {p:?} resolves to {cell:?} whose rect {r:?} does not hold it"));
                        }
                        if (4..6).contains(&cell.0) && (3..5).contains(&cell.1) && cell != (4, 3) {
                            failures.push(format!("{dir}: {p:?} resolves to {cell:?} inside the merge, not its anchor"));
                        }
                    }
                    None => {}
                }
                y += 7.0;
            }
            x += 7.0;
        }
        // The clamped inverse: off every edge, the nearest visible cell.
        let leading_x = if rtl {
            frame.origin.x + frame.size.width + 50.0
        } else {
            frame.origin.x - 50.0
        };
        let trailing_x = if rtl {
            frame.origin.x - 50.0
        } else {
            frame.origin.x + frame.size.width + 50.0
        };
        let top_y = frame.origin.y - 50.0;
        let bottom_y = frame.origin.y + frame.size.height + 50.0;
        let last_visible = |gx: f32, gy: f32| g.cell_at(Point::new(gx, gy));
        let inner_trailing_x = if rtl {
            frame.origin.x + 1.0
        } else {
            frame.origin.x + frame.size.width - 1.0
        };
        let inner_bottom_y = frame.origin.y + frame.size.height - 1.0;
        for (case, p, want) in [
            (
                "past the leading band and the top",
                Point::new(leading_x, top_y),
                Some((0, 0)),
            ),
            (
                "past the trailing and bottom edges",
                Point::new(trailing_x, bottom_y),
                last_visible(inner_trailing_x, inner_bottom_y),
            ),
            ("NaN", Point::new(f32::NAN, f32::NAN), Some((0, 0))),
        ] {
            if g.cell_clamped(p) != want {
                failures.push(format!(
                    "{dir} clamped {case}: {:?}, want {want:?}",
                    g.cell_clamped(p)
                ));
            }
        }
    }
    let empty = GridGeometry::new(
        frame,
        Rc::new(Axis::new(0, 20.0, &[])),
        Rc::new(Axis::new(3, 20.0, &[])),
    )
    .with_leading(0.0)
    .with_top(0.0)
    .with_offset(openapp_geo::space::Point::new(0.0, 0.0))
    .with_frozen_rows(0)
    .with_frozen_cols(0)
    .with_spans(None)
    .with_rtl(false);
    if ItemGeometry::Grid(empty)
        .position_at(Point::new(40.0, 30.0))
        .is_some()
    {
        failures.push("an empty row axis has a cell".to_string());
    }
    assert!(
        failures.is_empty(),
        "[w6-05b3a] the grid inverse ({} failure(s)):\n{}",
        failures.len(),
        failures.join("\n")
    );
}
