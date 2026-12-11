use openapp_geo::space::{Committed, Point, Rect};
use openapp_widgets::{
    SheetCellBorder, SheetCellBorderPattern as Pattern, SheetCellDiagonal as Direction,
};
fn edge(pattern: Pattern, width: f32) -> SheetCellBorder {
    SheetCellBorder::new(width, None, pattern, None)
}
fn collect(
    e: &SheetCellBorder,
    r: Rect<Committed>,
    c: Rect<Committed>,
    d: Direction,
) -> Vec<Vec<Point<Committed>>> {
    let mut out = Vec::new();
    e.visit_diagonal_fragments(r, c, d, |p| out.push(p.to_vec()));
    out
}
fn contains(poly: &[Point<Committed>], x: f64, y: f64) -> bool {
    let mut sign = 0;
    for (a, b) in poly
        .iter()
        .zip(poly.iter().cycle().skip(1))
        .take(poly.len())
    {
        let cross = (f64::from(b.x) - f64::from(a.x)) * (y - f64::from(a.y))
            - (f64::from(b.y) - f64::from(a.y)) * (x - f64::from(a.x));
        if cross.abs() < 1e-7 {
            continue;
        }
        let next = if cross > 0.0 { 1 } else { -1 };
        if sign != 0 && sign != next {
            return false;
        }
        sign = next;
    }
    sign != 0
}
fn covers(polys: &[Vec<Point<Committed>>], x: f64, y: f64) -> bool {
    polys.iter().any(|p| contains(p, x, y))
}
// Independent point oracle: signed distance and arclength along the infinite
// diagonal, with a scalar duty-cycle test. No polygon clipping implementation.
fn oracle(
    e: &SheetCellBorder,
    r: Rect<Committed>,
    c: Rect<Committed>,
    d: Direction,
    x: f64,
    y: f64,
) -> bool {
    let [rx, ry, w, h, cx, cy, cw, ch] = [
        r.origin.x,
        r.origin.y,
        r.size.width,
        r.size.height,
        c.origin.x,
        c.origin.y,
        c.size.width,
        c.size.height,
    ]
    .map(f64::from);
    if x < rx
        || x > rx + w
        || y < ry
        || y > ry + h
        || x < cx
        || x > cx + cw
        || y < cy
        || y > cy + ch
    {
        return false;
    }
    let (sy, dy) = if d == Direction::Up {
        (ry + h, -h)
    } else {
        (ry, h)
    };
    let len = (w * w + h * h).sqrt();
    let t = ((x - rx) * w + (y - sy) * dy) / len;
    let n = (-(x - rx) * dy + (y - sy) * w) / len;
    let width = f64::from(e.width.clamp(0.01, 16.0));
    if t < 0.0 || t > len || n.abs() > width / 2.0 {
        return false;
    }
    if width < 0.25 || e.pattern == Pattern::Solid {
        return true;
    }
    if e.pattern == Pattern::Double {
        let p = e.double_parts.unwrap_or([1.0; 3]).map(f64::from);
        let sum = p.iter().sum::<f64>();
        return n <= -width / 2.0 + width * p[0] / sum || n >= width / 2.0 - width * p[2] / sum;
    }
    let parts: &[f64] = match e.pattern {
        Pattern::Dashed => &[4., 2.],
        Pattern::Dotted => &[1., 1.],
        Pattern::DashDot => &[4., 2., 1., 2.],
        Pattern::DashDotDot => &[4., 2., 1., 2., 1., 2.],
        _ => unreachable!(),
    };
    let pos = t / width;
    let mut phase = pos % parts.iter().sum::<f64>();
    for (i, p) in parts.iter().enumerate() {
        if phase < *p {
            return i % 2 == 0;
        }
        phase -= p;
    }
    unreachable!()
}
#[test]
fn every_pattern_direction_width_and_viewport_matches_independent_distance_oracle() {
    let r = Rect::new(17.25, 29.5, 131.0, 57.0);
    for d in [Direction::Up, Direction::Down] {
        for p in [
            Pattern::Solid,
            Pattern::Double,
            Pattern::Dashed,
            Pattern::Dotted,
            Pattern::DashDot,
            Pattern::DashDotDot,
        ] {
            for width in [0.1, 1.5, 8.0] {
                for c in [
                    r,
                    Rect::new(70., 40., 39., 18.),
                    Rect::new(-4., -8., 80., 80.),
                ] {
                    let mut e = edge(p, width);
                    e.double_parts = Some([1., 2., 3.]);
                    let polys = collect(&e, r, c, d);
                    for iy in 0..91 {
                        for ix in 0..151 {
                            let x = 11.193 + ix as f64 * 0.937;
                            let y = 24.317 + iy as f64 * 0.773;
                            assert_eq!(
                                covers(&polys, x, y),
                                oracle(&e, r, c, d, x, y),
                                "{d:?} {p:?} width{width} at {x},{y}"
                            );
                        }
                    }
                    for poly in polys {
                        assert!((3..=8).contains(&poly.len()));
                        for p in poly {
                            assert!(p.x.is_finite() && p.y.is_finite());
                            assert!(
                                p.x >= r.origin.x.max(c.origin.x)
                                    && p.x
                                        <= (r.origin.x + r.size.width)
                                            .min(c.origin.x + c.size.width)
                            );
                            assert!(
                                p.y >= r.origin.y.max(c.origin.y)
                                    && p.y
                                        <= (r.origin.y + r.size.height)
                                            .min(c.origin.y + c.size.height)
                            );
                        }
                    }
                }
            }
        }
    }
}
#[test]
fn scrolling_clips_existing_dash_phase_instead_of_restarting_it() {
    let r = Rect::new(-230.5, -74.25, 650., 220.);
    let c = Rect::new(11., 7., 120., 73.);
    for d in [Direction::Up, Direction::Down] {
        for p in [
            Pattern::Dashed,
            Pattern::Dotted,
            Pattern::DashDot,
            Pattern::DashDotDot,
        ] {
            let e = edge(p, 3.);
            let full = collect(&e, r, r, d);
            let cropped = collect(&e, r, c, d);
            for y in 8..79 {
                for x in 12..130 {
                    assert_eq!(
                        covers(&full, x as f64 + 0.137, y as f64 + 0.271),
                        covers(&cropped, x as f64 + 0.137, y as f64 + 0.271)
                    );
                }
            }
        }
    }
}
#[test]
fn invalid_nonintersecting_and_zero_area_inputs_emit_nothing() {
    let r = Rect::new(0., 0., 100., 30.);
    for width in [0., -1., f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(collect(&edge(Pattern::Solid, width), r, r, Direction::Up).is_empty());
    }
    for c in [
        Rect::new(200., 0., 10., 10.),
        Rect::new(0., 50., 10., 10.),
        Rect::new(0., 0., 0., 10.),
        Rect::new(f32::NAN, 0., 10., 10.),
        Rect::new(0., 0., 10., f32::INFINITY),
    ] {
        assert!(collect(&edge(Pattern::Solid, 1.), r, c, Direction::Down).is_empty());
    }
    for r in [
        Rect::new(0., 0., 0., 30.),
        Rect::new(0., 0., 100., -30.),
        Rect::new(f32::INFINITY, 0., 100., 30.),
    ] {
        assert!(collect(&edge(Pattern::Double, 3.), r, r, Direction::Up).is_empty());
    }
}
#[test]
fn huge_tracks_and_dense_patterns_are_bounded_and_finite() {
    for d in [Direction::Up, Direction::Down] {
        for p in [
            Pattern::Solid,
            Pattern::Dashed,
            Pattern::Dotted,
            Pattern::Double,
        ] {
            let r = Rect::new(-1.0e20, -1.0e20, 2.0e20, 2.0e20);
            let c = Rect::new(0., 0., 1920., 1080.);
            let polys = collect(&edge(p, 0.25), r, c, d);
            assert!(polys.len() <= 32768);
            if d == Direction::Down {
                assert!(
                    !polys.is_empty(),
                    "visible giant diagonal must not vanish through cancellation"
                );
            }
            for poly in polys {
                assert!(poly.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
            }
            let r = Rect::new(0., 0., 1.0e8, 1.0e8);
            assert!(collect(&edge(p, 0.25), r, r, d).len() <= 32768);
        }
    }
}
#[test]
fn invalid_double_parts_fall_back_to_equal_thirds_and_extreme_valid_parts_stay_finite() {
    let r = Rect::new(0., 0., 81., 29.);
    let baseline = collect(&edge(Pattern::Double, 6.), r, r, Direction::Down);
    for parts in [
        [0., 1., 1.],
        [1., -1., 1.],
        [1., 1., 0.],
        [f32::NAN, 1., 1.],
        [1., f32::INFINITY, 1.],
    ] {
        let mut e = edge(Pattern::Double, 6.);
        e.double_parts = Some(parts);
        assert_eq!(collect(&e, r, r, Direction::Down), baseline);
    }
    let mut e = edge(Pattern::Double, 6.);
    e.double_parts = Some([f32::MAX; 3]);
    assert_eq!(collect(&e, r, r, Direction::Down), baseline);
}
#[test]
fn proportional_units_preserve_geometry_for_print_reuse() {
    let r = Rect::new(13., 19., 103., 47.);
    let c = Rect::new(37., 27., 50., 25.);
    for d in [Direction::Up, Direction::Down] {
        for p in [Pattern::Solid, Pattern::Double, Pattern::DashDotDot] {
            let a = collect(&edge(p, 1.5), r, c, d);
            let scale = 2.0;
            let scaled = |r: Rect<Committed>| {
                Rect::new(
                    r.origin.x * scale,
                    r.origin.y * scale,
                    r.size.width * scale,
                    r.size.height * scale,
                )
            };
            let b = collect(&edge(p, 3.), scaled(r), scaled(c), d);
            assert_eq!(a.len(), b.len());
            for (a, b) in a.iter().flatten().zip(b.iter().flatten()) {
                assert!((a.x * scale - b.x).abs() < 1e-4 && (a.y * scale - b.y).abs() < 1e-4);
            }
        }
    }
}

#[test]
fn finite_rectangles_whose_far_edges_overflow_f32_never_emit_infinite_points() {
    let r = Rect::new(f32::MAX / 2.0, f32::MAX / 2.0, f32::MAX, f32::MAX);
    for d in [Direction::Up, Direction::Down] {
        for p in [Pattern::Solid, Pattern::Double, Pattern::Dotted] {
            for poly in collect(&edge(p, 3.0), r, r, d) {
                assert!(poly.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
            }
        }
    }
}
