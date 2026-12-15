//! **hairline-parts — the HAIRLINE kind's contract: one geometry, sane values.**
//!
//! `HairlineStyle` is the shared PART kind for a rule (menu separator, Divider,
//! SplitView / Splitter gutter, RichDocArea block-outline edges). This file pins
//! the two things every consumer inherits from the kind rather than re-deriving:
//!
//! 1. **Sanitized resolution.** `resolve_thickness` / `resolve_inset` never hand
//!    a consumer a non-finite or negative length: NaN / ±inf / negative map to
//!    `0` (the `openapp_geo::finitize_length` SSOT), whether the value came from the override or from the default.
//! 2. **ONE rule geometry** — [`HairlineStyle::rule_rect`]. `inset` trims the
//!    rule symmetrically from BOTH ends along its own run and never touches the
//!    cross axis; the rule is centred on the cross axis of the box it is given;
//!    the result is finite, non-negative and inside the box for ANY input
//!    (property arm), so no consumer can paint an inverted or escaping rule.

#![forbid(unsafe_code)]

use openapp_geo::{Orientation, Point, Rect, Size};
use openapp_signals::Signal;
use openapp_widget::HairlineStyle;
use proptest::prelude::*;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const EPS: f32 = 1e-3;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        origin: Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

const HOSTILE: [f32; 6] = [
    f32::NAN,
    f32::INFINITY,
    f32::NEG_INFINITY,
    -1.0,
    -0.0,
    -1e30,
];

#[test]
fn resolve_thickness_and_inset_sanitize_hostile_overrides_to_zero() {
    on_main(|| {
        for bad in HOSTILE {
            let s = HairlineStyle::new().thickness(bad).inset(bad);
            let t = s.resolve_thickness(1.0);
            let i = s.resolve_inset(8.0);
            assert!(
                t == 0.0,
                "thickness override {bad:?} must resolve to 0, got {t:?}"
            );
            assert!(
                i == 0.0,
                "inset override {bad:?} must resolve to 0, got {i:?}"
            );
        }
    });
}

#[test]
fn resolve_sanitizes_the_default_too_not_only_the_override() {
    on_main(|| {
        let unset = HairlineStyle::new();
        for bad in HOSTILE {
            assert!(unset.resolve_thickness(bad) == 0.0, "default {bad:?}");
            assert!(unset.resolve_inset(bad) == 0.0, "default {bad:?}");
        }
        // A sane default passes through unchanged (the all-unset identity).
        assert_eq!(unset.resolve_thickness(1.5), 1.5);
        assert_eq!(unset.resolve_inset(8.0), 8.0);
    });
}

#[test]
fn a_reactive_override_is_sanitized_on_every_read() {
    on_main(|| {
        let t = Signal::new(2.0f32);
        let s = HairlineStyle::new().thickness(t.clone());
        assert_eq!(s.resolve_thickness(1.0), 2.0);
        t.set(f32::NAN);
        assert!(s.resolve_thickness(1.0) == 0.0);
        t.set(3.0);
        assert_eq!(s.resolve_thickness(1.0), 3.0);
    });
}

/// The menu-separator geometry, now expressed through the kind: a 1 px rule
/// inset 8 px from both ends of a 200×12 row, centred vertically.
#[test]
fn horizontal_rule_is_trimmed_along_its_run_and_centred_across_it() {
    let r = HairlineStyle::rule_rect(
        rect(10.0, 20.0, 200.0, 12.0),
        Orientation::Horizontal,
        1.0,
        8.0,
    );
    assert_eq!(r, rect(18.0, 25.5, 184.0, 1.0));
}

/// A vertical rule runs along y: the inset trims top and bottom, never the
/// sides (SplitButton's inner divider shape).
#[test]
fn vertical_rule_is_trimmed_along_its_run_and_centred_across_it() {
    let r = HairlineStyle::rule_rect(rect(0.0, 0.0, 9.0, 30.0), Orientation::Vertical, 1.0, 5.0);
    assert_eq!(r, rect(4.0, 5.0, 1.0, 20.0));
}

/// An inset larger than half the run collapses the rule to zero length at the
/// run's centre — it never inverts into a negative width.
#[test]
fn an_oversized_inset_collapses_to_the_centre_never_inverts() {
    let r = HairlineStyle::rule_rect(
        rect(0.0, 0.0, 100.0, 4.0),
        Orientation::Horizontal,
        2.0,
        80.0,
    );
    assert_eq!(r, rect(50.0, 1.0, 0.0, 2.0));
}

/// A thickness larger than the box's cross extent is clamped to it: the rule
/// never escapes the box it was given.
#[test]
fn an_oversized_thickness_is_clamped_to_the_cross_extent() {
    let r = HairlineStyle::rule_rect(
        rect(0.0, 0.0, 100.0, 4.0),
        Orientation::Horizontal,
        50.0,
        0.0,
    );
    assert_eq!(r, rect(0.0, 0.0, 100.0, 4.0));
}

/// Non-finite bounds cannot contain anything: the rule is an empty, finite
/// rect (no NaN reaches the painter).
#[test]
fn non_finite_bounds_yield_an_empty_finite_rect() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for b in [
            rect(bad, 0.0, 10.0, 10.0),
            rect(0.0, bad, 10.0, 10.0),
            rect(0.0, 0.0, bad, 10.0),
            rect(0.0, 0.0, 10.0, bad),
        ] {
            for run in [Orientation::Horizontal, Orientation::Vertical] {
                let r = HairlineStyle::rule_rect(b, run, 1.0, 0.0);
                assert!(finite(r), "bounds {b:?} run {run:?} → {r:?}");
                assert_eq!(r.size.width * r.size.height, 0.0, "bounds {b:?} → {r:?}");
            }
        }
    }
}

fn finite(r: Rect) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
}

fn any_len() -> impl Strategy<Value = f32> {
    prop_oneof![
        Just(f32::NAN),
        Just(f32::INFINITY),
        Just(f32::NEG_INFINITY),
        Just(f32::MAX),
        Just(-f32::MAX),
        Just(0.0f32),
        -1e6f32..1e6f32,
        0.0f32..64.0f32,
    ]
}

proptest! {
    /// For ANY finite box and ANY thickness / inset (NaN, ±inf, negative,
    /// huge): the rule is finite, has a non-negative size, lies inside the box,
    /// is centred on the box's cross axis, and is trimmed symmetrically along
    /// its run.
    #[test]
    fn rule_rect_is_finite_non_negative_inside_and_symmetric(
        x in -1e5f32..1e5f32,
        y in -1e5f32..1e5f32,
        w in 0.0f32..1e5f32,
        h in 0.0f32..1e5f32,
        thickness in any_len(),
        inset in any_len(),
        vertical in any::<bool>(),
    ) {
        let b = rect(x, y, w, h);
        let run = if vertical { Orientation::Vertical } else { Orientation::Horizontal };
        let r = HairlineStyle::rule_rect(b, run, thickness, inset);
        prop_assert!(finite(r), "{r:?}");
        prop_assert!(r.size.width >= 0.0 && r.size.height >= 0.0, "{r:?}");
        let tol = EPS * (1.0 + x.abs().max(y.abs()) + w.max(h));
        prop_assert!(r.origin.x >= b.origin.x - tol, "{r:?} escapes {b:?}");
        prop_assert!(r.origin.y >= b.origin.y - tol, "{r:?} escapes {b:?}");
        prop_assert!(r.origin.x + r.size.width <= b.origin.x + b.size.width + tol, "{r:?} escapes {b:?}");
        prop_assert!(r.origin.y + r.size.height <= b.origin.y + b.size.height + tol, "{r:?} escapes {b:?}");
        // Centred across the run, trimmed symmetrically along it.
        let (lead, trail, cross_lo, cross_hi) = match run {
            Orientation::Horizontal => (
                r.origin.x - b.origin.x,
                (b.origin.x + b.size.width) - (r.origin.x + r.size.width),
                r.origin.y - b.origin.y,
                (b.origin.y + b.size.height) - (r.origin.y + r.size.height),
            ),
            Orientation::Vertical => (
                r.origin.y - b.origin.y,
                (b.origin.y + b.size.height) - (r.origin.y + r.size.height),
                r.origin.x - b.origin.x,
                (b.origin.x + b.size.width) - (r.origin.x + r.size.width),
            ),
        };
        prop_assert!((lead - trail).abs() <= tol, "asymmetric trim {lead} vs {trail}: {r:?} in {b:?}");
        prop_assert!((cross_lo - cross_hi).abs() <= tol, "not centred {cross_lo} vs {cross_hi}: {r:?} in {b:?}");
    }
}
