use super::*;

fn coverage() -> Coverage {
    super::super::rounded_coverage::rrect_coverage
}

/// Re-insert `extra` copies of the stretch column / row (the blit) into a
/// template raster.
fn stretch(
    raster: &Raster,
    column: Option<usize>,
    row: Option<usize>,
    extra: (usize, usize),
) -> Vec<u8> {
    let (w, h) = raster.size;
    let map = |len: usize, at: Option<usize>, extra: usize| -> Vec<usize> {
        match at {
            Some(c) => (0..=c)
                .chain(std::iter::repeat_n(c, extra))
                .chain(c + 1..len)
                .collect(),
            None => (0..len).collect(),
        }
    };
    let xs = map(w, column, extra.0);
    let ys = map(h, row, extra.1);
    let mut out = Vec::with_capacity(xs.len() * ys.len() * 4);
    for &y in &ys {
        for &x in &xs {
            out.extend_from_slice(&raster.pixels[(y * w + x) * 4..(y * w + x) * 4 + 4]);
        }
    }
    out
}

fn reach(spec: &Spec, offset: f32) -> i32 {
    (spec.radius + spec.spread.abs() + offset.abs()).ceil() as i32 + blur_reach(spec.sigma) + 2
}

/// A template shortened by whole device pixels and stretched back is the
/// full-size build, byte for byte, across radii, blurs, spreads, offsets,
/// sub-pixel phases and fractional box sizes.
#[test]
fn stretched_template_equals_the_full_build() {
    let mut cases = 0;
    for radius in [0.0f32, 1.5, 12.0, 24.0] {
        for sigma in [0.0f32, 0.8, 2.0, 4.0, 8.5, 24.0] {
            for spread in [0.0f32, 3.0, -2.0] {
                for offset in [(0.0f32, 0.0f32), (0.0, 2.0), (-3.5, 5.25)] {
                    for phase in [(0.0f32, 0.0f32), (0.25, 0.625)] {
                        for frac in [0.0f32, 0.375] {
                            let mut spec = Spec {
                                size: (0.0, 0.0),
                                radius,
                                phase,
                                spread,
                                offset,
                                sigma,
                                color: Color::rgba(10, 20, 30, 70),
                            };
                            let k = (reach(&spec, offset.0), reach(&spec, offset.1));
                            let template =
                                (2.0 * k.0 as f32 + 1.0 + frac, 2.0 * k.1 as f32 + 1.0 + frac);
                            let extra = (37usize, 11usize);
                            spec.size = (template.0 + extra.0 as f32, template.1 + extra.1 as f32);
                            let full = build(&spec, coverage()).expect("full");
                            spec.size = template;
                            let short = build(&spec, coverage()).expect("template");
                            assert_eq!(full.origin, short.origin);
                            let column = (k.0 - short.origin.0) as usize;
                            let row = (k.1 - short.origin.1) as usize;
                            let rebuilt = stretch(&short, Some(column), Some(row), extra);
                            assert_eq!(
                                (full.size.0 * full.size.1 * 4, short.size.0 + extra.0),
                                (rebuilt.len(), full.size.0),
                                "radius={radius} sigma={sigma} spread={spread} offset={offset:?}"
                            );
                            assert!(
                                rebuilt == full.pixels,
                                "radius={radius} sigma={sigma} spread={spread} offset={offset:?} phase={phase:?} frac={frac}"
                            );
                            cases += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 4 * 6 * 3 * 3 * 2 * 2);
}

/// The box passes keep the coverage's total (no light is lost or added) and
/// spread it: an impulse ends up as a symmetric, peaked bump.
#[test]
fn box_blur_preserves_total_and_is_symmetric() {
    for sigma in [1.0f32, 3.0, 4.0, 7.3, 16.0] {
        let passes = box_passes(sigma);
        let n = 2 * blur_reach(sigma) as usize + 3;
        let mut impulse = vec![0u8; n * n];
        impulse[(n / 2) * n + n / 2] = 255;
        let (values, denominator) = blur(&impulse, n, passes);
        let (wide, wide_denominator) = blur_lanes::<u64>(&impulse, n, passes);
        assert_eq!(
            (&values, denominator),
            (&wide, wide_denominator),
            "u32 and u64 lanes agree"
        );
        assert_eq!(
            values.iter().sum::<u64>(),
            255 * denominator,
            "sigma={sigma}"
        );
        let at = |x: usize, y: usize| values[y * n + x];
        let c = n / 2;
        assert!(at(c, c) >= at(c + 1, c) && at(c + 1, c) >= at(c + 2, c));
        let widths: Vec<usize> = passes.iter().map(|p| p.lo + p.hi + 1).collect();
        assert!(
            widths.iter().all(|&w| w >= 2),
            "sigma={sigma} passes={passes:?}"
        );
    }
    assert_eq!(box_passes(0.0), [BoxPass { lo: 0, hi: 0 }; 3]);
}

/// A whole-pixel offset reuses the body coverage, shifted; that equals
/// computing the halo's own coverage directly.
#[test]
fn whole_pixel_shift_equals_direct_coverage() {
    let (w, h) = (140usize, 110usize);
    let origin = (-20, -20);
    for (left_top, offset) in [
        ((0.25f32, 0.75f32), (0i32, 2i32)),
        ((0.0, 0.5), (-3, 5)),
        ((0.625, 0.125), (7, -4)),
    ] {
        let size = (90.0, 60.0);
        let mut body = vec![0u8; w * h];
        coverage()(left_top, size, 10.5, origin, (w, h), &mut body);
        let mut halo = vec![0u8; w * h];
        let shifted_left_top = (left_top.0 + offset.0 as f32, left_top.1 + offset.1 as f32);
        coverage()(shifted_left_top, size, 10.5, origin, (w, h), &mut halo);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let (sx, sy) = (x - offset.0, y - offset.1);
                let expected = if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                    body[sy as usize * w + sx as usize]
                } else {
                    0
                };
                assert_eq!(
                    halo[y as usize * w + x as usize],
                    expected,
                    "({x},{y}) offset={offset:?}"
                );
            }
        }
    }
}

/// The look: the body interior is the colour at `a + a²(1 - a)` (body over a
/// fully covered halo), the halo fades out past the body, and nothing is
/// drawn beyond the blur's reach.
#[test]
fn body_over_halo_composite() {
    let spec = Spec {
        size: (120.0, 80.0),
        radius: 12.0,
        phase: (0.0, 0.0),
        spread: 0.0,
        offset: (0.0, 4.0),
        sigma: 6.0,
        color: Color::rgba(0, 0, 0, 102),
    };
    let raster = build(&spec, coverage()).expect("raster");
    let (w, _) = raster.size;
    let alpha = |x: i32, y: i32| {
        let (x, y) = (
            (x - raster.origin.0) as usize,
            (y - raster.origin.1) as usize,
        );
        raster.pixels[(y * w + x) * 4 + 3]
    };
    let a = 102.0f32 / 255.0;
    let body = a * 255.0 / 255.0;
    let interior = (255.0 * (body + (a * a) * (1.0 - body)) + 0.5) as u8;
    assert_eq!(alpha(60, 40), interior);
    // Below the box the offset halo is visible and fading.
    assert!(alpha(60, 82) > alpha(60, 90) && alpha(60, 90) > 0);
    // The raster's border rows are empty: the blur never reaches them.
    assert!(raster.pixels[..w * 4].iter().all(|&v| v == 0));
}

/// Stage costs of one shadow template (diagnostic).
#[test]
fn template_stage_cost() {
    let spec = Spec {
        size: (107.0, 107.0),
        radius: 24.0,
        phase: (0.0, 0.0),
        spread: 0.0,
        offset: (0.0, 2.0),
        sigma: 8.0,
        color: Color::rgba(0, 0, 0, 40),
    };
    let (w, h) = (153usize, 155usize);
    let mut cov = vec![0u8; w * h];
    let time = |f: &mut dyn FnMut()| {
        let mut s: Vec<u128> = (0..crate::test_samples(31))
            .map(|_| {
                let t = std::time::Instant::now();
                f();
                t.elapsed().as_nanos()
            })
            .collect();
        s.sort_unstable();
        s[s.len() / 2] as f64 / 1e3
    };
    let c = time(&mut || {
        coverage()(
            (0.0, 0.0),
            spec.size,
            spec.radius,
            (-23, -23),
            (w, h),
            &mut cov,
        );
        std::hint::black_box(&cov);
    });
    let passes = box_passes(spec.sigma);
    let b = time(&mut || {
        std::hint::black_box(blur(&cov, w, passes));
    });
    let all = time(&mut || {
        std::hint::black_box(build(&spec, coverage()));
    });
    eprintln!(
        "STAGES {w}x{h}: coverage_us={c:.1} blur_us={b:.1} build_us={all:.1} passes={passes:?}"
    );
}
