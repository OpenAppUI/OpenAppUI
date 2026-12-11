//! W5 — child LARGER than parent: negative free space, NO clamp.
//!
//! The resolve formula (`image.rs:304-306`) does NOT clamp: when the child is
//! larger than the parent the slack goes negative and the child overhangs the
//! parent on the anchored side. The spec is SILENT on clamping; this witness
//! PINS the actual no-clamp behavior (matching the downstream consumer, which
//! also does not clamp). FLAG: if a future maker adds a clamp-to-zero
//! band-aid, the non-`TopLeft` anchors would be zeroed and this fails.
//!
//! Asserts against the SHIPPED `Alignment::resolve` (src/alignment.rs); the
//! source-presence guard lives in
//! `spec_alignment_resolve_nine_way_handcomputed.rs` (not duplicated here).
//! The local `anchor_of` table is retained only to derive the EXPECTED sign of
//! each axis for the no-clamp assertions — never to compute the resolver output.
//!
//! Classification: wired (geo resolver present).
//! Float discipline: positions are integer-valued; ABS_TOL guards rounding.

use openapp_geo::{Alignment, Point, Size};

const ABS_TOL: f32 = 1e-4;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= ABS_TOL
}

fn assert_point_close(got: Point, want: Point, ctx: &str) {
    assert!(
        close(got.x, want.x) && close(got.y, want.y),
        "{ctx}: got ({}, {}), want ({}, {})",
        got.x,
        got.y,
        want.x,
        want.y
    );
}

fn anchor_of(a: Alignment) -> (f32, f32) {
    match a {
        Alignment::TopLeft => (0.0, 0.0),
        Alignment::TopCenter => (0.5, 0.0),
        Alignment::TopRight => (1.0, 0.0),
        Alignment::CenterLeft => (0.0, 0.5),
        Alignment::Center => (0.5, 0.5),
        Alignment::CenterRight => (1.0, 0.5),
        Alignment::BottomLeft => (0.0, 1.0),
        Alignment::BottomCenter => (0.5, 1.0),
        Alignment::BottomRight => (1.0, 1.0),
        _ => (0.5, 0.5),
    }
}

#[test]
fn child_larger_than_parent_overhangs_unclamped() {
    // Parent 50x50, child 100x80 => slack (-50, -30).
    let parent = Size {
        width: 50.0,
        height: 50.0,
    };
    let child = Size {
        width: 100.0,
        height: 80.0,
    };
    // TopLeft pins at parent origin regardless of overhang.
    assert_point_close(
        Alignment::TopLeft.resolve(parent, child),
        Point::new(0.0, 0.0),
        "TopLeft",
    );
    // Center splits the negative slack: (-25, -15).
    assert_point_close(
        Alignment::Center.resolve(parent, child),
        Point::new(-25.0, -15.0),
        "Center",
    );
    // BottomRight takes the full negative slack: (-50, -30).
    assert_point_close(
        Alignment::BottomRight.resolve(parent, child),
        Point::new(-50.0, -30.0),
        "BottomRight",
    );
}

#[test]
fn non_topleft_anchors_are_negative_not_clamped() {
    // Band-aid-immune: a clamp-to-zero band-aid would zero these. We assert
    // they are STRICTLY negative for every anchor whose normalized component
    // is > 0 when the slack is negative.
    let parent = Size {
        width: 50.0,
        height: 50.0,
    };
    let child = Size {
        width: 100.0,
        height: 80.0,
    };
    for variant in [
        Alignment::TopCenter,
        Alignment::TopRight,
        Alignment::CenterLeft,
        Alignment::Center,
        Alignment::CenterRight,
        Alignment::BottomLeft,
        Alignment::BottomCenter,
        Alignment::BottomRight,
    ] {
        let (ax, ay) = anchor_of(variant);
        let p = variant.resolve(parent, child);
        if ax > 0.0 {
            assert!(p.x < 0.0, "{variant:?}: x must be negative (no clamp)");
        } else {
            assert!(close(p.x, 0.0), "{variant:?}: x at start edge is 0");
        }
        if ay > 0.0 {
            assert!(p.y < 0.0, "{variant:?}: y must be negative (no clamp)");
        } else {
            assert!(close(p.y, 0.0), "{variant:?}: y at start edge is 0");
        }
    }
}
