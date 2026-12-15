//! The historical absence-pin is now a behavioral contract for ContentInsets.
//!
//! The approved content-region unification puts per-edge content calculations
//! in openapp-geo's ContentInsets value. Rect::inset(f32) retains its existing
//! signed, unclamped scalar semantics. Both APIs are exercised here; source
//! spelling is not evidence that an API is absent.

use openapp_geo::{ContentInsets, Insets, Point, Rect};

/// Existing scalar inset: origin += (by, by); size -= 2*by per axis (exact).
#[test]
fn rect_scalar_inset_shrinks_uniformly() {
    let r = Rect::new(10.0, 10.0, 100.0, 80.0).inset(5.0);
    assert_eq!(r, Rect::new(15.0, 15.0, 90.0, 70.0));
}

/// Scalar inset with a NEGATIVE `by` grows the rect (documented: "negative to
/// grow"), exact.
#[test]
fn rect_scalar_inset_negative_grows() {
    let r = Rect::new(10.0, 10.0, 100.0, 80.0).inset(-5.0);
    assert_eq!(r, Rect::new(5.0, 5.0, 110.0, 90.0));
}

/// Scalar inset applies NO clamp: an over-large inset yields negative-area
/// (treated as empty by the rest of the API) — pins documented behavior (exact).
#[test]
fn rect_scalar_inset_overlarge_yields_negative_area() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0).inset(20.0);
    assert_eq!(r.size.width, 10.0 - 40.0); // -30.0
    assert_eq!(r.size.height, 10.0 - 40.0); // -30.0
                                            // Negative-area rect contains no points (cross-check the empty semantic).
    assert!(!r.contains(Point::new(0.0, 0.0)));
}

/// Per-edge content insets have their own bounded contract; they do not
/// overload or change the legacy scalar Rect::inset operation.
#[test]
fn content_insets_apply_per_edge_without_changing_scalar_inset() {
    let pad = ContentInsets::new(Insets {
        top: 1.0,
        right: 2.0,
        bottom: 3.0,
        left: 4.0,
    });
    assert_eq!(
        pad.content_rect(Rect::new(10.0, 20.0, 100.0, 80.0)),
        Rect::new(14.0, 21.0, 94.0, 76.0)
    );
    // On a tiny allocation the leading inset and empty remainder remain in bounds.
    assert_eq!(
        pad.content_rect(Rect::new(10.0, 20.0, 2.0, 2.0)),
        Rect::new(12.0, 21.0, 0.0, 0.0)
    );
    let bad = ContentInsets::new(Insets {
        top: f32::NAN,
        right: f32::INFINITY,
        bottom: -3.0,
        left: 4.0,
    });
    assert_eq!(
        bad.content_rect(Rect::new(10.0, 20.0, 100.0, 80.0)),
        Rect::new(14.0, 20.0, 96.0, 80.0)
    );
}
