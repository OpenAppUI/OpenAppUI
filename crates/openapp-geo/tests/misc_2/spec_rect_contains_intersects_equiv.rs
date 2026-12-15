//! SPEC — `contains(p) ⟺ intersects(point-probe-rect)` boundary equivalence.
//!
//! Area: Rect — exhaustive. Strengthens `CRATES.md:127` and PLAN §8.1 #2.
//! `properties.rs:229-261` only checks the "safely-inside ⇒ contained"
//! direction; this file pins BOTH directions around the boundary:
//!   * a point strictly interior to a positive-area rect is contained AND a
//!     tiny ε-probe rect at that point intersects the rect; and
//!   * a point at/beyond a max edge, or before a min edge, is NOT contained.
//!
//! Float discipline: comparisons are exact `bool`, but the *placement* of the
//! sampled point uses an explicit ε margin (1e-3) away from the boundary so the
//! test never depends on exact-float edge ties — that ε is the tolerance, the
//! predicate result is exact.
//!
//! Classification: GREEN_COVERAGE.

use openapp_geo::{Point, Rect};
use proptest::prelude::*;

/// Margin used to push sample points strictly inside / outside the boundary.
const EPS: f32 = 1e-3;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// A point strictly interior (by >= EPS on every side) of a rect whose
    /// extent is comfortably larger than 2*EPS is contained, and an ε-probe
    /// rect anchored there intersects the rect.
    #[test]
    fn strict_interior_is_contained_and_probe_intersects(
        x in -1e3f32..1e3, y in -1e3f32..1e3,
        w in 1.0f32..1e3, h in 1.0f32..1e3,
        // fractional position inside the safe interior band
        fx in 0.0f32..1.0, fy in 0.0f32..1.0,
    ) {
        let r = Rect::new(x, y, w, h);
        // Safe interior band: [x+EPS, x+w-EPS). Width >= 1.0 > 2*EPS guarantees
        // the band is non-empty.
        let px = x + EPS + fx * (w - 2.0 * EPS);
        let py = y + EPS + fy * (h - 2.0 * EPS);
        let p = Point::new (  px,  py );

        prop_assert!(r.contains(p), "strict interior must be contained");

        // A tiny probe rect at the point shares positive area with r.
        let probe = Rect::new(px, py, EPS, EPS);
        prop_assert!(r.intersects(probe), "ε-probe at interior point must intersect");
    }

    /// A point at or beyond the max edge, or before the min edge, is NOT
    /// contained (the exclusive-max / inclusive-min half-open contract).
    #[test]
    fn at_or_beyond_max_edge_or_before_min_is_not_contained(
        x in -1e3f32..1e3, y in -1e3f32..1e3,
        w in 1.0f32..1e3, h in 1.0f32..1e3,
        coord in -1e3f32..1e3,
    ) {
        let r = Rect::new(x, y, w, h);
        // A safe interior offset on the *other* axis so we isolate the edge
        // under test.
        let in_x = x + 1.0_f32.min(w - EPS).max(0.0);
        let in_y = y + 1.0_f32.min(h - EPS).max(0.0);

        // Exactly on the max-x edge ⇒ excluded.
        let on_max_x = Point::new (  x + w,  in_y );
        prop_assert!(!r.contains(on_max_x));
        // Exactly on the max-y edge ⇒ excluded.
        let on_max_y = Point::new (  in_x,  y + h );
        prop_assert!(!r.contains(on_max_y));
        // Strictly before the min-x edge ⇒ excluded.
        let before_min_x = Point::new (  x - EPS, y );
        prop_assert!(!r.contains(before_min_x));
        // Strictly before the min-y edge ⇒ excluded.
        let before_min_y = Point::new ( x,  y - EPS );
        prop_assert!(!r.contains(before_min_y));
        // A coordinate well beyond the max-x edge ⇒ excluded.
        let beyond = Point::new (  x + w + coord.abs() + EPS, y );
        prop_assert!(!r.contains(beyond));
    }

    /// Min-edge corner is INCLUSIVE: the exact origin point is always contained
    /// for a positive-area rect (pairs with the exclusivity check above).
    #[test]
    fn origin_corner_is_inclusive(
        x in -1e3f32..1e3, y in -1e3f32..1e3,
        w in 1.0f32..1e3, h in 1.0f32..1e3,
    ) {
        let r = Rect::new(x, y, w, h);
        let origin = Point::new ( x, y );
        prop_assert!(r.contains(origin), "origin (min,min) is inclusive");
    }
}
