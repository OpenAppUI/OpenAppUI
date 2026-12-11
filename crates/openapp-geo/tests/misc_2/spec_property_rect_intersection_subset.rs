//! Property witnesses — `Rect::intersection` / `intersects` / `contains`
//! mutual consistency.
//!
//! `properties.rs` covers intersection commutativity + associativity. These
//! pin the *containment* relationship the existing tests do not:
//!
//!   W4  intersection(a,b) ⊆ a  AND  ⊆ b   (the overlap lies inside both).
//!   W5  the midpoint of a non-empty intersection is `contains`-true in BOTH.
//!   W6  a.intersects(b) == a.intersection(b).is_some()   (Some ⇔ true).
//!
//! FLOAT DISCIPLINE: edge containment is checked with an explicit ABS_TOL
//! slack — the intersection edges are computed via f32 min/max of the operand
//! edges, so they can sit a few ULPs outside the operand span; the property
//! is "inside up to tolerance", not bit-exact. W5/W6 are boolean contracts,
//! no tolerance.
//!
//! GENERATOR DISCIPLINE: rects drawn from a bounded finite band with strictly
//! positive extents so "non-empty" is meaningful. Degenerate/extreme rects
//! (NaN/inf/zero extent) are pinned in
//! `spec_property_no_panic_extreme_floats.rs`.

use openapp_geo::{Point, Rect};
use proptest::prelude::*;

/// Absolute slack for edge-containment comparisons (f32 min/max ULP drift).
const ABS_TOL: f32 = 1e-3;

/// Min/max edges of a rect as `(x0, y0, x1, y1)`.
fn edges(r: Rect) -> (f32, f32, f32, f32) {
    (
        r.origin.x,
        r.origin.y,
        r.origin.x + r.size.width,
        r.origin.y + r.size.height,
    )
}

prop_compose! {
    /// A rect with bounded origin and strictly-positive bounded extent.
    fn arb_rect()(
        x in -50.0_f32..50.0,
        y in -50.0_f32..50.0,
        w in 0.5_f32..100.0,
        h in 0.5_f32..100.0,
    ) -> Rect {
        Rect::new(x, y, w, h)
    }
}

// -----------------------------------------------------------------
// W4 — intersection(a,b) is a subset of both a and b (edge containment).
// -----------------------------------------------------------------
#[test]
fn intersection_is_subset_of_both_operands() {
    proptest!(|(a in arb_rect(), b in arb_rect())| {
        if let Some(i) = a.intersection(b) {
            let (ix0, iy0, ix1, iy1) = edges(i);
            let (ax0, ay0, ax1, ay1) = edges(a);
            let (bx0, by0, bx1, by1) = edges(b);
            // i ⊆ a
            prop_assert!(ix0 >= ax0 - ABS_TOL, "i.x0 {} < a.x0 {}", ix0, ax0);
            prop_assert!(iy0 >= ay0 - ABS_TOL, "i.y0 {} < a.y0 {}", iy0, ay0);
            prop_assert!(ix1 <= ax1 + ABS_TOL, "i.x1 {} > a.x1 {}", ix1, ax1);
            prop_assert!(iy1 <= ay1 + ABS_TOL, "i.y1 {} > a.y1 {}", iy1, ay1);
            // i ⊆ b
            prop_assert!(ix0 >= bx0 - ABS_TOL, "i.x0 {} < b.x0 {}", ix0, bx0);
            prop_assert!(iy0 >= by0 - ABS_TOL, "i.y0 {} < b.y0 {}", iy0, by0);
            prop_assert!(ix1 <= bx1 + ABS_TOL, "i.x1 {} > b.x1 {}", ix1, bx1);
            prop_assert!(iy1 <= by1 + ABS_TOL, "i.y1 {} > b.y1 {}", iy1, by1);
            // A genuine intersection has strictly-positive area.
            prop_assert!(i.size.width > 0.0 && i.size.height > 0.0);
        }
    });
}

// -----------------------------------------------------------------
// W5 — the midpoint of a non-empty intersection is contained in BOTH
//      operands (half-open contains is true strictly inside the overlap).
// -----------------------------------------------------------------
#[test]
fn intersection_midpoint_is_contained_in_both() {
    proptest!(|(a in arb_rect(), b in arb_rect())| {
        if let Some(i) = a.intersection(b) {
            let mid = Point::new (
                 i.origin.x + i.size.width * 0.5,
                 i.origin.y + i.size.height * 0.5,
            );
            prop_assert!(a.contains(mid), "mid {:?} not in a {:?}", mid, a);
            prop_assert!(b.contains(mid), "mid {:?} not in b {:?}", mid, b);
        }
    });
}

// -----------------------------------------------------------------
// W6 — intersects and intersection agree: Some ⇔ true, exactly.
// -----------------------------------------------------------------
#[test]
fn intersects_iff_intersection_is_some() {
    proptest!(|(a in arb_rect(), b in arb_rect())| {
        prop_assert_eq!(a.intersects(b), a.intersection(b).is_some());
    });
}
