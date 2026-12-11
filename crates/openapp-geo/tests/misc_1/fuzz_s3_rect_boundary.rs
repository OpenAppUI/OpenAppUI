//! §3.1 FUZZ — half-open boundary semantics + intersection precision across
//! the full f32 magnitude range (micro 1e-3 … macro 1e4).
//!
//! `Rect::contains` is the half-open contract `[x, x+w) × [y, y+h)`: the min
//! edges are INCLUSIVE, the max edges EXCLUSIVE. This is load-bearing — two
//! edge-adjacent rects must never both claim the shared boundary, or a pointer
//! on a seam hits two widgets. These properties stress that contract at scales
//! where f32 spacing (ULP) is large, where a `<=`/`<` mutation is most visible.
//!
//! Properties pinned:
//!
//!   W12  min edge inclusive — `contains(origin)` is true for any positive-area
//!        rect (the top-left corner belongs to the rect).
//!   W13  max edge exclusive — `contains(origin + size)` is false; and a point
//!        one ULP below the max edge IS contained (the boundary sits exactly on
//!        the exclusive edge, not one step inside).
//!   W14  seam non-overlap — for two rects sharing a vertical seam, no point on
//!        the seam line is claimed by BOTH (half-open prevents double-hit).
//!   W15  intersection soundness — every corner/midpoint sample of an
//!        intersection result lies inside BOTH operands (no point in the
//!        overlap is strictly outside either rect), across scales.
//!   W16  tiny-translate round-trip — a point safely interior stays interior
//!        after both rect and point are nudged by a tiny equal offset.
//!
//! FLOAT DISCIPLINE: boundary tests use `f32::next_up`-equivalent ULP steps
//! computed explicitly (no `next_up`, which needs Rust 1.86+ as a stable
//! method — we step by a magnitude-relative epsilon instead). Intersection
//! soundness (W15) uses a small ABS_TOL because intersection edges are f32
//! min/max recombinations that can drift a few ULPs at macro scale.

use openapp_geo::{Point, Rect};
use proptest::prelude::*;

/// Magnitude-relative slack for macro-scale min/max recombination drift.
fn rel_tol(magnitude: f32) -> f32 {
    // ~4 ULPs at f32 (24-bit mantissa => 2^-23 per ULP), floored for tiny mags.
    (magnitude.abs() * (4.0 * 2.0_f32.powi(-23))).max(1e-6)
}

/// One representable step "inward" from `edge` toward the interior of an axis
/// spanning `span`. Returns a value strictly less than `edge` but as close as
/// f32 lets us get, so we can probe "just inside the exclusive max edge".
fn step_inward(edge: f32, span: f32) -> f32 {
    // Step proportional to the larger of edge magnitude and span, scaled to a
    // few ULPs. Guarantees a representable value strictly below `edge` for the
    // magnitudes our generator produces.
    let mag = edge.abs().max(span.abs()).max(1.0);
    edge - mag * (8.0 * 2.0_f32.powi(-23))
}

prop_compose! {
    /// A rect whose scale spans micro → macro: origin in ±1e4, extents in
    /// [1e-3, 1e4]. Strictly positive extents (so the rect is non-empty).
    fn arb_scaled_rect()(
        x in -1.0e4_f32..1.0e4,
        y in -1.0e4_f32..1.0e4,
        w in 1.0e-3_f32..1.0e4,
        h in 1.0e-3_f32..1.0e4,
    ) -> Rect {
        Rect::new(x, y, w, h)
    }
}

// -----------------------------------------------------------------
// W12 — the origin (min corner) is always contained.
// -----------------------------------------------------------------
#[test]
fn origin_corner_is_inclusive() {
    proptest!(|(r in arb_scaled_rect())| {
        prop_assert!(r.contains(r.origin),
            "origin {:?} not contained in {:?}", r.origin, r);
    });
}

// -----------------------------------------------------------------
// W13 — the far (max) corner is excluded; a point one step inside it IS in.
// -----------------------------------------------------------------
#[test]
fn far_corner_is_exclusive_but_just_inside_is_in() {
    proptest!(|(r in arb_scaled_rect())| {
        let max = Point::new (
             r.origin.x + r.size.width,
             r.origin.y + r.size.height,
        );
        prop_assert!(!r.contains(max),
            "far corner {:?} wrongly contained in {:?}", max, r);
        // Each max edge is exclusive independently.
        let right_mid = Point::new (  max.x,  r.origin.y + r.size.height * 0.5 );
        let bottom_mid = Point::new (  r.origin.x + r.size.width * 0.5,  max.y );
        prop_assert!(!r.contains(right_mid), "right edge {:?} not excluded", right_mid);
        prop_assert!(!r.contains(bottom_mid), "bottom edge {:?} not excluded", bottom_mid);

        // A point one ULP-ish inside the far corner IS contained — proving the
        // exclusion sits exactly on the edge, not a step inside the interior.
        let inner = Point::new (
             step_inward(max.x, r.size.width),
             step_inward(max.y, r.size.height),
        );
        // Only assert when stepping inward actually landed inside the span (for
        // sub-ULP-thin extents at macro origin the step can underflow the span;
        // in that degenerate case skip rather than over-claim).
        if inner.x >= r.origin.x && inner.y >= r.origin.y && inner.x < max.x && inner.y < max.y {
            prop_assert!(r.contains(inner),
                "just-inside point {:?} not contained in {:?}", inner, r);
        }
    });
}

// -----------------------------------------------------------------
// W14 — two rects sharing a vertical seam never both claim a seam point.
//       Left = [x0, seam) ; Right = [seam, x1). Half-open => exactly one owns
//       the seam (the right one, since left's max edge is exclusive).
// -----------------------------------------------------------------
#[test]
fn shared_vertical_seam_is_owned_by_exactly_one() {
    proptest!(|(x0 in -1.0e4_f32..1.0e4, y in -1.0e4_f32..1.0e4,
                wl in 1.0e-2_f32..1.0e4, wr in 1.0e-2_f32..1.0e4,
                h in 1.0e-2_f32..1.0e4,
                fy in 0.05_f32..0.95)| {
        let seam = x0 + wl;
        let left = Rect::new(x0, y, wl, h);
        let right = Rect::new(seam, y, wr, h);
        // A point exactly on the seam, at an interior height.
        let p = Point::new (  seam,  y + fy * h );
        let in_left = left.contains(p);
        let in_right = right.contains(p);
        // Never both (no double-hit on the seam).
        prop_assert!(!(in_left && in_right),
            "seam point {:?} double-claimed by {:?} and {:?}", p, left, right);
        // The right rect owns the seam (its min edge is inclusive) — provided
        // the seam height is genuinely interior to right (it is, by fy band).
        prop_assert!(in_right, "right rect {:?} should own seam point {:?}", right, p);
        prop_assert!(!in_left, "left rect {:?} should NOT own seam point {:?}", left, p);
    });
}

// -----------------------------------------------------------------
// W15 — every sampled point of an intersection lies inside both operands.
// -----------------------------------------------------------------
#[test]
fn intersection_samples_are_inside_both_operands() {
    proptest!(|(a in arb_scaled_rect(), b in arb_scaled_rect())| {
        if let Some(i) = a.intersection(b) {
            let (ix0, iy0) = (i.origin.x, i.origin.y);
            let ix1 = ix0 + i.size.width;
            let iy1 = iy0 + i.size.height;
            let tol = rel_tol(ix0.abs().max(iy0.abs()).max(ix1.abs()).max(iy1.abs()));
            // Edge containment within both operands (subset, with macro drift tol).
            let (ax0, ay0, ax1, ay1) = (a.origin.x, a.origin.y,
                a.origin.x + a.size.width, a.origin.y + a.size.height);
            let (bx0, by0, bx1, by1) = (b.origin.x, b.origin.y,
                b.origin.x + b.size.width, b.origin.y + b.size.height);
            prop_assert!(ix0 >= ax0 - tol && ix0 >= bx0 - tol, "i.x0 below an operand");
            prop_assert!(iy0 >= ay0 - tol && iy0 >= by0 - tol, "i.y0 below an operand");
            prop_assert!(ix1 <= ax1 + tol && ix1 <= bx1 + tol, "i.x1 above an operand");
            prop_assert!(iy1 <= ay1 + tol && iy1 <= by1 + tol, "i.y1 above an operand");
            prop_assert!(i.size.width > 0.0 && i.size.height > 0.0,
                "intersection has non-positive area: {:?}", i);
        }
    });
}

// -----------------------------------------------------------------
// W16 — tiny equal translation of rect + interior point preserves membership.
// -----------------------------------------------------------------
#[test]
fn tiny_translate_preserves_interior_membership() {
    proptest!(|(r in arb_scaled_rect(), fx in 0.2_f32..0.8, fy in 0.2_f32..0.8,
                d in -1.0e3_f32..1.0e3)| {
        // Point well inside (away from boundary) so a tiny translate can't push
        // it across an edge after the SAME translate is applied to the rect.
        let p = Point::new (  r.origin.x + fx * r.size.width,  r.origin.y + fy * r.size.height );
        prop_assert!(r.contains(p));
        let r2 = r.offset(d, d);
        let p2 = Point::new (  p.x + d,  p.y + d );
        prop_assert!(r2.contains(p2),
            "after offset({d}) point {:?} left rect {:?}", p2, r2);
    });
}

// -----------------------------------------------------------------
// Spot fixtures — exact, multi-scale hand anchors.
// -----------------------------------------------------------------

#[test]
fn fixture_halfopen_unit_rect() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(r.contains(Point::new(0.0, 0.0))); // min incl
    assert!(r.contains(Point::new(9.999, 9.999))); // interior
    assert!(!r.contains(Point::new(10.0, 10.0))); // max excl
    assert!(!r.contains(Point::new(10.0, 5.0))); // right edge excl
    assert!(!r.contains(Point::new(5.0, 10.0))); // bottom edge excl
}

#[test]
fn fixture_micro_scale_rect() {
    let r = Rect::new(0.0, 0.0, 1.0e-3, 1.0e-3);
    assert!(r.contains(Point::new(0.0, 0.0)));
    assert!(r.contains(Point::new(5.0e-4, 5.0e-4)));
    assert!(!r.contains(Point::new(1.0e-3, 1.0e-3)));
}

#[test]
fn fixture_macro_scale_rect() {
    let r = Rect::new(1.0e4, 1.0e4, 1.0e4, 1.0e4);
    assert!(r.contains(Point::new(1.0e4, 1.0e4)));
    assert!(r.contains(Point::new(1.5e4, 1.5e4)));
    assert!(!r.contains(Point::new(2.0e4, 2.0e4)));
}

#[test]
fn fixture_seam_owned_by_right() {
    let left = Rect::new(0.0, 0.0, 50.0, 100.0); // [0,50)
    let right = Rect::new(50.0, 0.0, 50.0, 100.0); // [50,100)
    let seam = Point::new(50.0, 50.0);
    assert!(!left.contains(seam)); // left max edge exclusive
    assert!(right.contains(seam)); // right min edge inclusive
}

#[test]
fn fixture_intersection_corner_inside_both() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(5.0, 5.0, 10.0, 10.0);
    let i = a.intersection(b).unwrap();
    assert_eq!(i, Rect::new(5.0, 5.0, 5.0, 5.0));
    // The intersection's interior midpoint is inside both.
    let mid = Point::new(7.5, 7.5);
    assert!(a.contains(mid) && b.contains(mid));
}
