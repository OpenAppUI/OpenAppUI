//! W6 — DEGENERATE / EXTREME resolve inputs: zero sizes, NaN, +/-infinity,
//! f32::MAX. This is the load-bearing exhaustive bar for a geometry crate.
//!
//! Pins the ACTUAL IEEE-754 behavior of the canonical resolve formula
//! `dx = (parent_extent - child_extent) * ax` (image.rs:304-306) under
//! degenerate inputs. The spec is SILENT on these; the witness PINS what the
//! formula yields and the investigation FLAGS the sharp corners:
//!
//!   * `inf * 0.0 == NaN`. For an INFINITE parent extent the slack is `+inf`;
//!     anchors with `ax == 0.0` (TopLeft / CenterLeft / BottomLeft on the
//!     x-axis, and the Top* row on the y-axis) compute `inf * 0.0 == NaN`.
//!     This is a genuine NaN trap. The Wire author MUST choose:
//!     (i)  accept + PIN the NaN (cheapest; matches the latent behavior of
//!     the downstream `image.rs` formula), OR
//!     (ii) special-case `anchor == 0.0 => dx = 0.0`.
//!     This witness pins outcome (i) — the canonical-formula result. If the
//!     Wire phase chooses (ii), the relevant asserts below must flip from
//!     `is_nan()` to `== 0.0` (a DELIBERATE contract change, documented).
//!
//! Asserts against the SHIPPED `Alignment::resolve` (src/alignment.rs); the
//! source-presence guard is in `spec_alignment_resolve_nine_way_handcomputed.rs`.
//!
//! Classification: wired (geo resolver present).
//! Float discipline: finite cases use ABS_TOL; the `0 * anchor == 0.0` cases
//! are EXACT; non-finite cases use `.is_nan()` / `.is_infinite()` predicates.

use openapp_geo::{Alignment, Size};

const ABS_TOL: f32 = 1e-4;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= ABS_TOL
}

const ALL: [Alignment; 9] = [
    Alignment::TopLeft,
    Alignment::TopCenter,
    Alignment::TopRight,
    Alignment::CenterLeft,
    Alignment::Center,
    Alignment::CenterRight,
    Alignment::BottomLeft,
    Alignment::BottomCenter,
    Alignment::BottomRight,
];

#[test]
fn zero_parent_zero_child_is_origin_for_every_variant() {
    // slack == 0 in both axes => 0 * anchor == 0.0 EXACTLY for all anchors.
    let z = Size {
        width: 0.0,
        height: 0.0,
    };
    for variant in ALL {
        let p = variant.resolve(z, z);
        assert_eq!(p.x, 0.0_f32, "{variant:?}: x must be exactly 0");
        assert_eq!(p.y, 0.0_f32, "{variant:?}: y must be exactly 0");
    }
}

#[test]
fn zero_child_in_nonzero_parent_places_at_anchor() {
    // slack == parent. So BottomRight lands at (parent.w, parent.h); TopLeft
    // at origin; Center at the parent's midpoint.
    let parent = Size {
        width: 120.0,
        height: 80.0,
    };
    let child = Size {
        width: 0.0,
        height: 0.0,
    };
    assert!(
        close(Alignment::TopLeft.resolve(parent, child).x, 0.0)
            && close(Alignment::TopLeft.resolve(parent, child).y, 0.0),
        "TopLeft at origin"
    );
    let br = Alignment::BottomRight.resolve(parent, child);
    assert!(
        close(br.x, 120.0) && close(br.y, 80.0),
        "BottomRight at far corner"
    );
    let c = Alignment::Center.resolve(parent, child);
    assert!(close(c.x, 60.0) && close(c.y, 40.0), "Center at midpoint");
}

#[test]
fn zero_parent_nonzero_child_is_negative_slack() {
    // slack == -child. Center => -child/2.
    let parent = Size {
        width: 0.0,
        height: 0.0,
    };
    let child = Size {
        width: 40.0,
        height: 20.0,
    };
    let c = Alignment::Center.resolve(parent, child);
    assert!(close(c.x, -20.0) && close(c.y, -10.0), "Center => -child/2");
    let br = Alignment::BottomRight.resolve(parent, child);
    assert!(
        close(br.x, -40.0) && close(br.y, -20.0),
        "BottomRight => -child"
    );
}

#[test]
fn nan_extent_propagates_no_panic() {
    // A NaN parent or child extent must propagate to NaN (never panic).
    let nan_parent = Size {
        width: f32::NAN,
        height: 50.0,
    };
    let child = Size {
        width: 10.0,
        height: 10.0,
    };
    // Center has ax > 0 so NaN slack on x propagates to NaN x.
    let p = Alignment::Center.resolve(nan_parent, child);
    assert!(p.x.is_nan(), "NaN parent.width => NaN x");
    assert!(!p.y.is_nan(), "finite y axis stays finite");

    let nan_child = Size {
        width: 10.0,
        height: f32::NAN,
    };
    let parent = Size {
        width: 100.0,
        height: 100.0,
    };
    let q = Alignment::Center.resolve(parent, nan_child);
    assert!(q.y.is_nan(), "NaN child.height => NaN y");
}

#[test]
fn infinite_parent_with_positive_anchor_is_infinite() {
    // slack = +inf. For anchors with ax > 0, dx = inf * ax = +inf.
    let parent = Size {
        width: f32::INFINITY,
        height: f32::INFINITY,
    };
    let child = Size {
        width: 10.0,
        height: 10.0,
    };
    let c = Alignment::Center.resolve(parent, child); // (0.5, 0.5)
    assert!(c.x.is_infinite() && c.x > 0.0, "Center x = +inf");
    assert!(c.y.is_infinite() && c.y > 0.0, "Center y = +inf");

    let br = Alignment::BottomRight.resolve(parent, child); // (1.0, 1.0)
    assert!(br.x.is_infinite() && br.x > 0.0, "BottomRight x = +inf");
    assert!(br.y.is_infinite() && br.y > 0.0, "BottomRight y = +inf");
}

#[test]
fn infinite_parent_with_zero_anchor_is_nan_trap() {
    // FLAGGED CORNER: slack = +inf, anchor component == 0.0 => inf * 0.0 = NaN.
    // This pins the CANONICAL-FORMULA outcome (Wire choice (i)). TopLeft has
    // both anchors == 0.0, so BOTH axes are NaN.
    let parent = Size {
        width: f32::INFINITY,
        height: f32::INFINITY,
    };
    let child = Size {
        width: 10.0,
        height: 10.0,
    };
    let tl = Alignment::TopLeft.resolve(parent, child); // (0.0, 0.0)
    assert!(
        tl.x.is_nan(),
        "inf parent * ax=0 => NaN x (canonical formula). If Wire special-cases \
         anchor==0 => dx=0, flip this to `== 0.0`."
    );
    assert!(
        tl.y.is_nan(),
        "inf parent * ay=0 => NaN y (canonical formula)."
    );

    // CenterRight: ax = 1.0 (=> +inf x), ay = 0.5 (=> +inf y). No NaN here.
    let cr = Alignment::CenterRight.resolve(parent, child);
    assert!(cr.x.is_infinite() && cr.x > 0.0, "CenterRight x = +inf");
    assert!(cr.y.is_infinite() && cr.y > 0.0, "CenterRight y = +inf");

    // TopCenter: ax = 0.5 (=> +inf x), ay = 0.0 (=> NaN y). Mixed corner.
    let tc = Alignment::TopCenter.resolve(parent, child);
    assert!(tc.x.is_infinite() && tc.x > 0.0, "TopCenter x = +inf");
    assert!(tc.y.is_nan(), "TopCenter ay=0 * inf => NaN y");
}

#[test]
fn f32_max_child_in_f32_max_parent_is_near_zero_slack() {
    // Equal extreme extents => slack == 0 exactly (MAX - MAX == 0).
    let parent = Size {
        width: f32::MAX,
        height: f32::MAX,
    };
    let child = Size {
        width: f32::MAX,
        height: f32::MAX,
    };
    for variant in ALL {
        let p = variant.resolve(parent, child);
        assert!(close(p.x, 0.0), "{variant:?}: MAX-MAX slack => x ~ 0");
        assert!(close(p.y, 0.0), "{variant:?}: MAX-MAX slack => y ~ 0");
    }
}

#[test]
fn f32_max_parent_finite_child_stays_finite() {
    // MAX - finite stays finite (no overflow to inf for the subtraction).
    // dx = finite_slack * anchor stays finite for anchor in [0, 1].
    let parent = Size {
        width: f32::MAX,
        height: f32::MAX,
    };
    let child = Size {
        width: 100.0,
        height: 100.0,
    };
    let c = Alignment::Center.resolve(parent, child);
    assert!(c.x.is_finite(), "Center x finite for MAX parent");
    assert!(c.y.is_finite(), "Center y finite for MAX parent");
    // BottomRight takes the full slack (~MAX), still finite (anchor 1.0).
    let br = Alignment::BottomRight.resolve(parent, child);
    assert!(br.x.is_finite(), "BottomRight x finite for MAX parent");
    assert!(br.y.is_finite(), "BottomRight y finite for MAX parent");
}

#[test]
fn negative_infinity_parent_extent_propagates() {
    // A -inf extent (degenerate but representable). slack = -inf; ax > 0 =>
    // -inf; ax == 0 => -inf * 0 = NaN (same trap, negative side).
    let parent = Size {
        width: f32::NEG_INFINITY,
        height: 50.0,
    };
    let child = Size {
        width: 10.0,
        height: 10.0,
    };
    let cr = Alignment::CenterRight.resolve(parent, child); // ax=1.0
    assert!(cr.x.is_infinite() && cr.x < 0.0, "CenterRight x = -inf");
    let cl = Alignment::CenterLeft.resolve(parent, child); // ax=0.0
    assert!(cl.x.is_nan(), "CenterLeft ax=0 * -inf => NaN x");
}
