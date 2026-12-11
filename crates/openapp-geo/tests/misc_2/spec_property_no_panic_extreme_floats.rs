//! Property witnesses — NO-PANIC under the full extreme-float domain, plus
//! the headline contract-violation RED.
//!
//! This is the load-bearing exhaustive bar for a geometry crate: feed the
//! degenerate / extreme float domain `{any::<f32>(), NaN, ±inf, MAX, MIN,
//! MIN_POSITIVE (subnormal floor), 0, -0}` into EVERY public op and pin the
//! documented behavior.
//!
//!   W9   no public Rect/Affine op panics on any extreme-float input.
//!   W10  (RED) `BoxConstraints::constrain` must not panic on extreme bounds —
//!        its doc promises "The function never panics" — but it PANICS TODAY
//!        when `min.width`/`min.height` is NaN (`f32::clamp` panics on a NaN
//!        lower bound). See the CONSOLIDATED WIRING-NEEDS in the phase report.
//!   W11  pin ACTUAL behavior where the spec is silent: `invert` on a
//!        NaN-entry matrix returns `Some` (NOT `None`); `intersection` of
//!        inf-coordinate rects may yield a NaN-size `Rect`. Guards against a
//!        silent regression in either direction.
//!
//! FLOAT DISCIPLINE: these are no-panic / structural contracts. There is no
//! float-equality comparison to tolerance here; the observable is "the call
//! returns" (W9/W10) or a specific Some/None / is_nan classification (W11).
//!
//! THREADING: geo is pure single-threaded math with no global state, so the
//! extreme values are iterated inline with ordinary loops — no worker harness.

use openapp_geo::{Affine, BoxConstraints, Point, Rect, Size};

/// The extreme-float domain. Every degenerate value a geometry op might be
/// handed in production plus the IEEE-754 corners.
fn extreme_floats() -> Vec<f32> {
    vec![
        0.0,
        -0.0,
        1.0,
        -1.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        f32::MIN,
        f32::MIN_POSITIVE, // smallest positive normal
        f32::EPSILON,
        1e-7, // just under the crate's 1e-6 singular gate
        1e-3, // just over it
        -1e-7,
        123_456.0,
        -123_456.0,
    ]
}

// -----------------------------------------------------------------
// W9 — Rect ops never panic on extreme floats.
//
// Every call below must simply RETURN. Reaching the end of the test (no
// unwinding panic) IS the assertion. We `core::hint::black_box` the results so
// the optimizer cannot elide the calls.
// -----------------------------------------------------------------
#[test]
fn rect_ops_never_panic_on_extreme_floats() {
    let xs = extreme_floats();
    // Construct a manageable sample of extreme rects (cartesian over a
    // representative subset to keep the O(n^4) blowup bounded).
    let coords = [0.0_f32, f32::NAN, f32::INFINITY, f32::MAX, -1.0];
    let extents = [0.0_f32, 1.0, f32::NAN, f32::INFINITY, f32::MAX, -1.0];

    let mut rects = Vec::new();
    for &x in &coords {
        for &w in &extents {
            // hold y=0,h=w-ish to bound the product size
            rects.push(Rect::new(x, 0.0, w, 1.0));
            rects.push(Rect::new(0.0, x, 1.0, w));
        }
    }

    for &a in &rects {
        // contains over every extreme point.
        for &px in &xs {
            for &py in &xs {
                let p = Point::new(px, py);
                core::hint::black_box(a.contains(p));
            }
        }
        // inset / offset over every extreme scalar.
        for &v in &xs {
            core::hint::black_box(a.inset(v));
            core::hint::black_box(a.offset(v, v));
        }
        // intersects / intersection against every other extreme rect.
        for &b in &rects {
            core::hint::black_box(a.intersects(b));
            core::hint::black_box(a.intersection(b));
        }
    }

    // Rect::new itself over the raw extreme cartesian — must not panic.
    for &x in &xs {
        for &w in &xs {
            core::hint::black_box(Rect::new(x, x, w, w));
        }
    }
}

// -----------------------------------------------------------------
// W9 (cont.) — Affine ops never panic on extreme floats.
// -----------------------------------------------------------------
#[test]
fn affine_ops_never_panic_on_extreme_floats() {
    let xs = extreme_floats();

    // A representative spread of extreme matrices.
    let mut mats = vec![Affine::IDENTITY];
    for &v in &xs {
        mats.push(Affine::from_array([v, 0.0, 0.0, v, 0.0, 0.0])); // scale-ish
        mats.push(Affine::from_array([1.0, v, v, 1.0, v, v])); // shear+trans
        mats.push(Affine::from_array([v, v, v, v, v, v])); // uniform extreme
        mats.push(Affine::translate(v, v));
        mats.push(Affine::scale(v, v));
        mats.push(Affine::rotate(v));
    }

    for &m in &mats {
        core::hint::black_box(m.invert());
        core::hint::black_box(m.is_identity());
        core::hint::black_box(m.as_array());
        // round-trip through array constructor.
        core::hint::black_box(Affine::from_array(m.as_array()));
        for &px in &xs {
            for &py in &xs {
                core::hint::black_box(m.transform_point(Point::new(px, py)));
            }
        }
        for &n in &mats {
            core::hint::black_box(m.compose(n));
        }
    }
}

// -----------------------------------------------------------------
// W10 — RED: BoxConstraints::constrain must never panic (doc contract).
//
// PANICS TODAY when `min.width` or `min.height` is NaN: the clamp lower bound
// `self.min.width` is passed raw to `f32::clamp`, which panics on a NaN lower
// bound. The fix (sanitize the BOUNDS, not only the input) is in the phase's
// CONSOLIDATED WIRING-NEEDS list (wire-now). This test stays RED until that
// `src/constraints.rs` change lands; it then turns GREEN with no edit here.
// -----------------------------------------------------------------
#[test]
fn constrain_never_panics_on_extreme_bounds() {
    let xs = extreme_floats();
    for &min_w in &xs {
        for &min_h in &xs {
            for &max_w in &xs {
                for &max_h in &xs {
                    let bc = BoxConstraints {
                        min: Size {
                            width: min_w,
                            height: min_h,
                        },
                        max: Size {
                            width: max_w,
                            height: max_h,
                        },
                    };
                    // Adversarial input sizes too.
                    for &in_w in &xs {
                        for &in_h in &xs {
                            // Reaching here without unwinding is the assertion.
                            core::hint::black_box(bc.constrain(Size {
                                width: in_w,
                                height: in_h,
                            }));
                        }
                    }
                }
            }
        }
    }
}

// -----------------------------------------------------------------
// W10 (focused reproducer) — the exact NaN-min trigger, isolated so the
// failure message points straight at the defect.
// -----------------------------------------------------------------
#[test]
fn constrain_does_not_panic_when_min_is_nan() {
    let bc = BoxConstraints {
        min: Size {
            width: f32::NAN,
            height: 10.0,
        },
        max: Size {
            width: 100.0,
            height: 100.0,
        },
    };
    // Doc: "The function never panics." Today this unwinds.
    let out = bc.constrain(Size {
        width: 50.0,
        height: 50.0,
    });
    assert!(
        !out.width.is_nan(),
        "constrain leaked NaN into width: {:?}",
        out
    );
}

// -----------------------------------------------------------------
// W11 — pin ACTUAL behavior the spec leaves silent (regression guards).
//
// These are NOT contract claims; they freeze the OBSERVED behavior so any
// future change to it is surfaced rather than silent. The investigation flags
// both as "spec silent — behavior pinned, not blessed".
// -----------------------------------------------------------------
#[test]
fn invert_with_nan_entry_returns_some_not_none() {
    // det = a*d - b*c with a NaN entry is NaN; `NaN.abs() <= EPSILON` is
    // false, so the singular gate does NOT fire and invert returns Some with a
    // NaN-poisoned matrix. (Arguably should be None — flagged as an
    // observation, not wired.)
    let m = Affine::from_array([f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let inv = m.invert();
    assert!(
        inv.is_some(),
        "PINNED: invert of a NaN-entry matrix currently returns Some; \
         got None — behavior changed (see W11 in the phase report)"
    );
    // And the recovered matrix is NaN-poisoned (documents the consequence).
    let arr = inv.unwrap().as_array();
    assert!(
        arr.iter().any(|c| c.is_nan()),
        "PINNED: NaN-entry invert is expected to carry NaN through; got {:?}",
        arr
    );
}

#[test]
fn invert_below_epsilon_gate_returns_none() {
    // Contract-exact boundary (mirrors the affine.rs doctest): a determinant
    // just under the 1e-6 gate is treated as singular.
    let singular = Affine::from_array([1.0, 0.0, 0.0, 5e-7, 0.0, 0.0]);
    assert_eq!(singular.invert(), None);
    let nonsingular = Affine::from_array([1.0, 0.0, 0.0, 1e-3, 0.0, 0.0]);
    assert!(nonsingular.invert().is_some());
}

#[test]
fn intersection_with_infinite_coords_may_yield_nan_size() {
    // Two rects whose spans run to +inf. The overlap edges are inf, and
    // `inf - inf = NaN` flows into the result size. PIN: this must NOT panic,
    // and the current behavior is a Some(Rect) (intersects() saw positive
    // extents) — we assert no-panic and freeze the Some-ness.
    let a = Rect::new(0.0, 0.0, f32::INFINITY, f32::INFINITY);
    let b = Rect::new(0.0, 0.0, f32::INFINITY, f32::INFINITY);
    let i = a.intersection(b);
    // No panic reaching here is the primary assertion; freeze Some-ness.
    assert!(
        i.is_some(),
        "PINNED: infinite-span self-intersection currently returns Some; \
         got None — behavior changed (see W11 in the phase report)"
    );
}
