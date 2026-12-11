//! Selection traversal by visible axis bands, without enumerating selected cells.
use super::{AxisMetrics, CellDirection, CellRect, Selection2D};
use openapp_model::CellAddr;
#[derive(Clone, Copy)]
struct Area {
    major0: usize,
    major1: usize,
    minor0: usize,
    minor1: usize,
}
fn area(r: CellRect, horizontal: bool, major: &AxisMetrics, minor: &AxisMetrics) -> Option<Area> {
    if major.count() == 0 || minor.count() == 0 {
        return None;
    }
    let (a, b, c, d) = if horizontal {
        (r.r0, r.r1, r.c0, r.c1)
    } else {
        (r.c0, r.c1, r.r0, r.r1)
    };
    let out = Area {
        major0: a as usize,
        major1: b.map_or(major.count() - 1, |x| (x as usize).min(major.count() - 1)),
        minor0: c as usize,
        minor1: d.map_or(minor.count() - 1, |x| (x as usize).min(minor.count() - 1)),
    };
    (out.major0 <= out.major1 && out.minor0 <= out.minor1).then_some(out)
}
fn visible(axis: &AxisMetrics, lo: usize, hi: usize, forward: bool) -> Option<usize> {
    if lo > hi {
        return None;
    }
    if forward {
        axis.next_visible(lo).filter(|x| *x <= hi)
    } else {
        axis.previous_visible(hi).filter(|x| *x >= lo)
    }
}
fn gap(
    axis: &AxisMetrics,
    lo: usize,
    hi: usize,
    blocked: &[(usize, usize)],
    forward: bool,
) -> Option<usize> {
    let mut candidate = visible(axis, lo, hi, forward)?;
    if forward {
        for &(a, b) in blocked {
            if candidate < a {
                return Some(candidate);
            }
            if candidate <= b {
                candidate = visible(axis, b.checked_add(1)?, hi, true)?;
            }
        }
    } else {
        for &(a, b) in blocked.iter().rev() {
            if candidate > b {
                return Some(candidate);
            }
            if candidate >= a {
                candidate = visible(axis, lo, a.checked_sub(1)?, false)?;
            }
        }
    }
    Some(candidate)
}
fn owned_target(
    a: Area,
    earlier: &[Area],
    from: Option<(usize, usize)>,
    major: &AxisMetrics,
    minor: &AxisMetrics,
    forward: bool,
) -> Option<(usize, usize)> {
    let mut edges = vec![a.major0, a.major1 + 1];
    for b in earlier {
        if b.minor0 > a.minor1 || b.minor1 < a.minor0 || b.major0 > a.major1 || b.major1 < a.major0
        {
            continue;
        }
        edges.push(b.major0.max(a.major0));
        edges.push((b.major1 + 1).min(a.major1 + 1));
    }
    edges.sort_unstable();
    edges.dedup();
    let bands: Vec<_> = edges.windows(2).map(|p| (p[0], p[1] - 1)).collect();
    let visit = |lo: usize, hi: usize| -> Option<(usize, usize)> {
        let (lo, hi) = if let Some((m, _)) = from {
            if forward {
                (lo.max(m), hi)
            } else {
                (lo, hi.min(m))
            }
        } else {
            (lo, hi)
        };
        let m = visible(major, lo, hi, forward)?;
        let mut blocked: Vec<_> = earlier
            .iter()
            .filter(|b| {
                b.major0 <= m && m <= b.major1 && b.minor0 <= a.minor1 && b.minor1 >= a.minor0
            })
            .map(|b| (b.minor0.max(a.minor0), b.minor1.min(a.minor1)))
            .collect();
        blocked.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (start, end) in blocked {
            if let Some(last) = merged.last_mut()
                && start <= last.1.saturating_add(1)
            {
                last.1 = last.1.max(end);
            } else {
                merged.push((start, end));
            }
        }
        if let Some((fm, fc)) = from
            && m == fm
        {
            let next = if forward {
                fc.checked_add(1)
                    .and_then(|c| gap(minor, a.minor0.max(c), a.minor1, &merged, true))
            } else {
                fc.checked_sub(1)
                    .and_then(|c| gap(minor, a.minor0, a.minor1.min(c), &merged, false))
            };
            if let Some(c) = next {
                return Some((m, c));
            }
            let c = gap(minor, a.minor0, a.minor1, &merged, forward)?;
            let next = if forward {
                m.checked_add(1).and_then(|m| visible(major, m, hi, true))
            } else {
                m.checked_sub(1).and_then(|m| visible(major, lo, m, false))
            }?;
            return Some((next, c));
        }
        gap(minor, a.minor0, a.minor1, &merged, forward).map(|c| (m, c))
    };
    if forward {
        bands.into_iter().find_map(|(a, b)| visit(a, b))
    } else {
        bands.into_iter().rev().find_map(|(a, b)| visit(a, b))
    }
}
/// Whether selection geometry describes multiple cells or areas.
/// Whole-axis bands remain ranges even when most tracks are currently hidden.
pub fn is_range(selection: &Selection2D) -> bool {
    selection.rects().len() > 1
        || selection
            .rects()
            .iter()
            .any(|r| Some(r.r0) != r.r1 || Some(r.c0) != r.c1)
}
/// Next visible cell inside the retained selection, wrapping at its boundaries.
/// Right/Left traverse rows; Down/Up traverse columns. Areas follow selection
/// order, with overlapping cells owned by the earliest area so they are visited
/// once. Whole-axis sentinels are clipped to actual counts. Work/storage depend
/// on area boundaries, not the number of selected cells. None means no visible
/// selected cell; the caller keeps the selection intact.
pub fn selection_target(
    selection: &Selection2D,
    rows: &AxisMetrics,
    cols: &AxisMetrics,
    direction: CellDirection,
) -> Option<CellAddr> {
    selection_target_excluding(selection, rows, cols, direction, &[])
}

/// Selection traversal with metadata rectangles that must not be visited.
/// Useful for skipping covered portions of merged cells without scanning them.
/// Exclusions do not change the selection or ownership order of its areas.
pub fn selection_target_excluding(
    selection: &Selection2D,
    rows: &AxisMetrics,
    cols: &AxisMetrics,
    direction: CellDirection,
    exclusions: &[CellRect],
) -> Option<CellAddr> {
    let horizontal = matches!(direction, CellDirection::Left | CellDirection::Right);
    let forward = matches!(direction, CellDirection::Right | CellDirection::Down);
    let (major, minor) = if horizontal {
        (rows, cols)
    } else {
        (cols, rows)
    };
    let areas: Vec<_> = selection
        .rects()
        .iter()
        .filter_map(|r| area(*r, horizontal, major, minor))
        .collect();
    if areas.is_empty() {
        return None;
    }
    let excluded: Vec<_> = exclusions
        .iter()
        .filter_map(|r| area(*r, horizontal, major, minor))
        .collect();
    let earlier = |i: usize| {
        let mut blocked = excluded.clone();
        blocked.extend_from_slice(&areas[..i]);
        blocked
    };
    let active = selection.active();
    let (m, c) = if horizontal {
        (active.row as usize, active.col as usize)
    } else {
        (active.col as usize, active.row as usize)
    };
    let current = areas
        .iter()
        .position(|a| a.major0 <= m && m <= a.major1 && a.minor0 <= c && c <= a.minor1)
        .unwrap_or(if forward { areas.len() - 1 } else { 0 });
    let convert = |(m, c)| {
        if horizontal {
            CellAddr::new(m as u32, c as u32)
        } else {
            CellAddr::new(c as u32, m as u32)
        }
    };
    if let Some(v) = owned_target(
        areas[current],
        &earlier(current),
        Some((m, c)),
        major,
        minor,
        forward,
    ) {
        return Some(convert(v));
    }
    for offset in 1..=areas.len() {
        let i = if forward {
            (current + offset) % areas.len()
        } else {
            (current + areas.len() - offset) % areas.len()
        };
        if let Some(v) = owned_target(areas[i], &earlier(i), None, major, minor, forward) {
            return Some(convert(v));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn select(rects: &[CellRect]) -> Selection2D {
        let mut s = Selection2D::default();
        for (i, r) in rects.iter().enumerate() {
            let a = CellAddr {
                row: r.r0,
                col: r.c0,
            };
            if i == 0 {
                s.click(a);
            } else {
                s.add_disjoint(a);
            }
            s.extend_to(CellAddr {
                row: r.r1.expect("finite test area"),
                col: r.c1.expect("finite test area"),
            });
        }
        s
    }
    #[test]
    fn traversal_matches_an_independent_enumerated_union_in_all_directions() {
        let shapes = [
            CellRect::new(0, 0, 2, 2),
            CellRect::new(1, 1, 4, 3),
            CellRect::new(3, 0, 5, 4),
            CellRect::new(0, 3, 5, 4),
        ];
        for a in shapes {
            for b in shapes {
                for c in shapes {
                    let rects = [a, b, c];
                    let mut s = select(&rects);
                    for hidden in [false, true] {
                        let mut rows = AxisMetrics::new(6, 20.);
                        let mut cols = AxisMetrics::new(5, 80.);
                        if hidden {
                            rows.set_hidden_ranges([1..3, 4..5]);
                            cols.set_hidden_ranges([1..2, 3..4]);
                        }
                        for direction in [
                            CellDirection::Right,
                            CellDirection::Left,
                            CellDirection::Down,
                            CellDirection::Up,
                        ] {
                            let horizontal =
                                matches!(direction, CellDirection::Right | CellDirection::Left);
                            let forward =
                                matches!(direction, CellDirection::Right | CellDirection::Down);
                            let mut order = Vec::new();
                            for r in rects {
                                let mut piece = Vec::new();
                                for row in r.r0 as usize..=r.r1.expect("finite test area") as usize
                                {
                                    for col in
                                        r.c0 as usize..=r.c1.expect("finite test area") as usize
                                    {
                                        let cell = CellAddr::new(
                                            u32::try_from(row).unwrap_or(u32::MAX),
                                            u32::try_from(col).unwrap_or(u32::MAX),
                                        );
                                        if rows.next_visible(row) == Some(row)
                                            && cols.next_visible(col) == Some(col)
                                            && !order.contains(&cell)
                                        {
                                            piece.push(cell);
                                        }
                                    }
                                }
                                piece.sort_by_key(|x| {
                                    if horizontal {
                                        (x.row, x.col)
                                    } else {
                                        (x.col, x.row)
                                    }
                                });
                                order.extend(piece);
                            }
                            for (i, cell) in order.iter().enumerate() {
                                assert!(s.set_active_cell(*cell));
                                let before = s.clone();
                                let next = if forward {
                                    (i + 1) % order.len()
                                } else {
                                    (i + order.len() - 1) % order.len()
                                };
                                assert_eq!(
                                    selection_target(&s, &rows, &cols, direction),
                                    Some(order[next]),
                                    "{rects:?}/{direction:?}/{cell:?}"
                                );
                                assert_eq!(s, before);
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn huge_whole_axes_and_covered_areas_jump_by_boundaries() {
        let mut rows = AxisMetrics::new(1_048_576, 30.);
        let cols = AxisMetrics::new(16_384, 80.);
        rows.set_hidden_ranges(std::iter::once(1..1_048_575));
        let mut s = Selection2D::default();
        s.select_col(2);
        s.set_active_cell(CellAddr { row: 0, col: 2 });
        assert_eq!(
            selection_target(&s, &rows, &cols, CellDirection::Down),
            Some(CellAddr {
                row: 1_048_575,
                col: 2
            })
        );
        s.set_active_cell(CellAddr {
            row: 1_048_575,
            col: 2,
        });
        assert_eq!(
            selection_target(&s, &rows, &cols, CellDirection::Down),
            Some(CellAddr { row: 0, col: 2 })
        );
        let rects = [
            CellRect::new(0, 0, 1_048_574, 0),
            CellRect::new(0, 1, 1_048_574, 1),
            CellRect::new(0, 0, 1_048_575, 1),
        ];
        let mut s = select(&rects);
        s.set_active_cell(CellAddr { row: 0, col: 1 });
        assert_eq!(
            selection_target(&s, &rows, &cols, CellDirection::Right),
            Some(CellAddr {
                row: 1_048_575,
                col: 0
            })
        );
    }
    #[test]
    fn exclusions_skip_large_blocks_in_both_axes_and_never_visit_covered_cells() {
        let rect = CellRect::new(0, 0, 999_999, 3);
        let mut selection = select(&[rect]);
        selection.set_active_cell(CellAddr { row: 0, col: 0 });
        let rows = AxisMetrics::new(1_000_000, 30.);
        let cols = AxisMetrics::new(4, 80.);
        let excluded = [
            CellRect::new(0, 1, 999_998, 3),
            CellRect::new(1, 0, 999_998, 0),
        ];
        assert_eq!(
            selection_target_excluding(&selection, &rows, &cols, CellDirection::Right, &excluded),
            Some(CellAddr {
                row: 999_999,
                col: 0
            })
        );
        assert_eq!(
            selection_target_excluding(&selection, &rows, &cols, CellDirection::Down, &excluded),
            Some(CellAddr {
                row: 999_999,
                col: 0
            })
        );
        assert_eq!(
            selection_target_excluding(&selection, &rows, &cols, CellDirection::Left, &excluded),
            Some(CellAddr {
                row: 999_999,
                col: 3
            })
        );
        assert_eq!(
            selection_target_excluding(&selection, &rows, &cols, CellDirection::Up, &excluded),
            Some(CellAddr {
                row: 999_999,
                col: 3
            })
        );
        assert_eq!(
            selection_target_excluding(&selection, &rows, &cols, CellDirection::Right, &[rect]),
            None
        );
    }

    #[test]
    fn no_visible_or_in_bounds_cells_returns_none_without_mutating_selection() {
        let s = select(&[CellRect::new(2, 2, 3, 3)]);
        let before = s.clone();
        assert_eq!(
            selection_target(
                &s,
                &AxisMetrics::new(0, 20.),
                &AxisMetrics::new(5, 80.),
                CellDirection::Right
            ),
            None
        );
        let mut rows = AxisMetrics::new(5, 20.);
        rows.set_hidden_ranges(std::iter::once(0..5));
        assert_eq!(
            selection_target(&s, &rows, &AxisMetrics::new(5, 80.), CellDirection::Down),
            None
        );
        assert_eq!(s, before);
    }
}
