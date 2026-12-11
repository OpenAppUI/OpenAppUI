//! The axis-aligned route must reproduce `fill_reference` byte for byte.
use super::*;
use crate::StrokeCap;

fn stroke(width: f32, join: StrokeJoin) -> Stroke {
    Stroke {
        width,
        cap: StrokeCap::Butt,
        join,
        pattern: StrokePattern::Solid,
    }
}

/// Every tile window that touches the shape, plus odd-sized and
/// negative-origin windows, at a small tile so the sweep stays fast.
fn assert_matches_reference(kernel: &Kernel, extent: (f64, f64), label: &str) {
    let pad = 4;
    let right = extent.0.ceil() as i32 + pad;
    let bottom = extent.1.ceil() as i32 + pad;
    let mut windows = Vec::new();
    let tile = 48;
    let mut y = -pad - 7;
    while y < bottom {
        let mut x = -pad - 5;
        while x < right {
            windows.push(((x, y), (tile, tile)));
            x += tile as i32;
        }
        y += tile as i32;
    }
    windows.push(((-3, -2), (37, 23)));
    windows.push(((1, 0), (1, 1)));
    windows.push(((-right, -bottom), (3 * right as usize, 2)));
    for (origin, size) in windows {
        let mut fast = vec![0xA5; size.0 * size.1];
        let mut reference = vec![0x5A; size.0 * size.1];
        kernel.fill(&mut fast, origin, size);
        kernel.fill_reference(&mut reference, origin, size);
        if fast != reference {
            let at = fast
                .iter()
                .zip(&reference)
                .position(|(a, b)| a != b)
                .unwrap();
            panic!(
                "{label}: origin={origin:?} size={size:?} first difference at ({}, {}): fast={} reference={}",
                at % size.0,
                at / size.0,
                fast[at],
                reference[at]
            );
        }
    }
}

/// Device extent of the shape for the sweep windows.
fn extent(geometry: [f32; 3], linear: [f32; 4], pad: f32) -> (f64, f64) {
    let w = f64::from((geometry[0] * linear[0].abs()).abs() + 2.0 * pad);
    let h = f64::from((geometry[1] * linear[3].abs()).abs() + 2.0 * pad);
    (w.max(1.0), h.max(1.0))
}

#[test]
fn axis_aligned_fill_matches_reference_for_fills_and_strokes() {
    let sizes: [(f32, f32); 4] = [(40.0, 20.0), (1.5, 1.0), (96.0, 33.5), (7.0, 64.0)];
    let radii: [f32; 6] = [0.0, 0.5, 3.0, 6.0, 12.5, 40.0];
    let linears = [
        [1.0, 0.0, 0.0, 1.0],
        [2.0, 0.0, 0.0, 2.0],
        [1.25, 0.0, 0.0, 0.75],
        [0.5, 0.0, 0.0, 0.5],
        [-1.0, 0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, -1.5],
        [-2.0, 0.0, 0.0, -2.0],
    ];
    let phases = [[0.0, 0.0], [0.25, 0.5], [0.999, 0.001], [0.5, 0.5]];
    let strokes = [
        None,
        Some(stroke(1.0, StrokeJoin::Miter)),
        Some(stroke(0.5, StrokeJoin::Round)),
        Some(stroke(3.0, StrokeJoin::Bevel)),
        Some(stroke(7.25, StrokeJoin::Round)),
    ];
    let mut cases = 0;
    for (w, h) in sizes {
        for radius in radii {
            let radius = radius.min(w.min(h) * 0.5);
            for linear in linears {
                for phase in phases {
                    for declared in &strokes {
                        let geometry = [w, h, radius];
                        let kernel = match declared {
                            Some(s) => Kernel::new(geometry, s, linear, phase),
                            None => Kernel::filled(geometry, linear, phase),
                        };
                        let pad = declared.as_ref().map_or(1.0, |s| s.width + 1.0);
                        assert_matches_reference(
                            &kernel,
                            extent(geometry, linear, pad),
                            &format!(
                                "w={w} h={h} r={radius} linear={linear:?} phase={phase:?} stroke={:?}",
                                declared.as_ref().map(|s| (s.width, s.join))
                            ),
                        );
                        cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(cases, 4 * 6 * 7 * 4 * 5);
}

#[test]
fn axis_aligned_fill_matches_reference_for_hairlines_and_unnormalized_radii() {
    for scale in [1.0f32, 2.0, -1.0, 0.5] {
        for phase in [[0.0, 0.0], [0.375, 0.625]] {
            let linear = [scale, 0.0, 0.0, scale];
            for geometry in [[50.0, 30.0, 0.0], [50.0, 30.0, 8.0], [10.0, 4.0, 9.0]] {
                let kernel = Kernel::new(geometry, &stroke(0.0, StrokeJoin::Miter), linear, phase);
                assert_matches_reference(
                    &kernel,
                    extent(geometry, linear, 2.0),
                    &format!("hairline scale={scale} phase={phase:?} geometry={geometry:?}"),
                );
                let filled = Kernel::filled(geometry, linear, phase);
                assert_matches_reference(
                    &filled,
                    extent(geometry, linear, 1.0),
                    &format!("filled scale={scale} phase={phase:?} geometry={geometry:?}"),
                );
            }
        }
    }
}

/// Deterministic pseudo-random sweep over fractional geometry, widths,
/// scales and phases (xorshift; no host randomness).
#[test]
fn axis_aligned_fill_matches_reference_for_random_recipes() {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    for case in 0..400 {
        let w = (1.0 + next() * 90.0) as f32;
        let h = (1.0 + next() * 60.0) as f32;
        let radius = (next() * f64::from(w.min(h)) * 0.6) as f32;
        let sx = (0.25 + next() * 2.5) as f32 * if next() < 0.2 { -1.0 } else { 1.0 };
        let sy = (0.25 + next() * 2.5) as f32 * if next() < 0.2 { -1.0 } else { 1.0 };
        let linear = [sx, 0.0, 0.0, sy];
        let phase = [next() as f32, next() as f32];
        let geometry = [w, h, radius];
        let declared = (next() < 0.6).then(|| {
            let join = [StrokeJoin::Miter, StrokeJoin::Round, StrokeJoin::Bevel]
                [(next() * 3.0) as usize % 3];
            stroke((next() * 6.0) as f32 + 0.125, join)
        });
        let kernel = match &declared {
            Some(s) => Kernel::new(geometry, s, linear, phase),
            None => Kernel::filled(geometry, linear, phase),
        };
        let pad = declared.as_ref().map_or(1.0, |s| s.width + 1.0);
        assert_matches_reference(
            &kernel,
            extent(geometry, linear, pad),
            &format!("case={case} geometry={geometry:?} linear={linear:?} phase={phase:?}"),
        );
    }
}

/// Rotated, skewed and patterned recipes keep the reference route.
#[test]
fn non_axis_aligned_and_patterned_recipes_use_the_reference_route() {
    let skew = Kernel::filled([40.0, 20.0, 5.0], [1.0, 0.125, 0.0, 1.0], [0.25, 0.5]);
    let mut probe = vec![0; 16];
    assert!(!skew.fill_axis_aligned(&mut probe, (0, 0), (4, 4)));
    let mut dashed = stroke(2.0, StrokeJoin::Miter);
    dashed.pattern = StrokePattern::Dashed;
    let patterned = Kernel::new([40.0, 20.0, 0.0], &dashed, [1.0, 0.0, 0.0, 1.0], [0.0, 0.0]);
    assert!(!patterned.fill_axis_aligned(&mut probe, (0, 0), (4, 4)));
    let axis = Kernel::filled([40.0, 20.0, 5.0], [1.0, 0.0, 0.0, 1.0], [0.25, 0.5]);
    assert!(axis.fill_axis_aligned(&mut probe, (0, 0), (4, 4)));
    assert_matches_reference(&skew, (48.0, 32.0), "skew");
    assert_matches_reference(&patterned, (48.0, 32.0), "dashed");
}
