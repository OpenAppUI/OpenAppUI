//! W8 — property: for any non-NaN component, struct-literal field round-trip
//! is exact, equality is reflexive, and Copy preserves the value.
//!
//! NaN is filtered out (it intentionally breaks reflexivity — that edge is
//! pinned exhaustively in `spec_point_size_partialeq_ieee_nan.rs`). For every
//! other f32 (including +/-inf, +/-0.0, subnormals, MAX/MIN), the derived
//! field-wise/IEEE equality must be exact and reflexive.
//!
//! proptest is a workspace dev-dependency (already in geo's Cargo.toml).

use openapp_geo::{Point, Size};
use proptest::prelude::*;

fn non_nan() -> impl Strategy<Value = f32> {
    any::<f32>().prop_filter("non-NaN", |v| !v.is_nan())
}

proptest! {
    #[test]
    fn point_field_round_trip_is_exact(x in non_nan(), y in non_nan()) {
        let p = Point::new ( x, y );
        prop_assert_eq!(p.x, x);
        prop_assert_eq!(p.y, y);
    }

    #[test]
    fn point_equality_is_reflexive_without_nan(x in non_nan(), y in non_nan()) {
        let p = Point::new ( x, y );
        prop_assert_eq!(p, p);
        prop_assert_eq!(p, Point::new ( x, y ));
    }

    #[test]
    fn point_copy_preserves_value(x in non_nan(), y in non_nan()) {
        let a = Point::new ( x, y );
        let b = a; // Copy
        let _still_a = a;
        prop_assert_eq!(a, b);
    }

    #[test]
    fn size_field_round_trip_is_exact(w in non_nan(), h in non_nan()) {
        let s = Size { width: w, height: h };
        prop_assert_eq!(s.width, w);
        prop_assert_eq!(s.height, h);
    }

    #[test]
    fn size_equality_is_reflexive_without_nan(w in non_nan(), h in non_nan()) {
        let s = Size { width: w, height: h };
        prop_assert_eq!(s, s);
        prop_assert_eq!(s, Size { width: w, height: h });
    }

    #[test]
    fn size_copy_preserves_value(w in non_nan(), h in non_nan()) {
        let a = Size { width: w, height: h };
        let b = a; // Copy
        let _still_a = a;
        prop_assert_eq!(a, b);
    }
}
