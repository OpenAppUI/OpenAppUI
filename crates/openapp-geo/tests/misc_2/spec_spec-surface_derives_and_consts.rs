//! Spec-surface conformance: exact constants + derive presence across the
//! public type surface.
//!
//! Contract (CRATES.md Crate 0, ARCH §3.1): `Point::ZERO == Point::default()`,
//! `Insets::ZERO == Insets::default()`, `Affine::IDENTITY == [1,0,0,1,0,0]`
//! exactly; `Point`/`Size`/`Rect`/`Insets` derive `Default` + `PartialEq` +
//! `Copy` + `Debug`; `BoxConstraints` deliberately does NOT derive `Default`
//! (constraints.rs:14-16) but provides `loose` as the zero-min factory.
//!
//! Every assertion here is EXACT — these are integer / zero / one constants
//! with no float arithmetic.

use openapp_geo::{Affine, BoxConstraints, Insets, Point, Rect, Size};

// ---- exact consts. ---------------------------------------------------------

#[test]
fn point_zero_equals_default_exact() {
    assert_eq!(Point::ZERO, Point::default());
    assert_eq!(Point::ZERO, Point::new(0.0, 0.0));
}

#[test]
fn insets_zero_equals_default_exact() {
    assert_eq!(Insets::ZERO, Insets::default());
    assert_eq!(
        Insets::ZERO,
        Insets {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0
        }
    );
}

#[test]
fn affine_identity_exact_array() {
    assert_eq!(Affine::IDENTITY.as_array(), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    assert!(Affine::IDENTITY.is_identity());
}

// ---- Default for the four Default-deriving types (exact). ------------------

#[test]
fn defaults_are_zero() {
    assert_eq!(
        Size::default(),
        Size {
            width: 0.0,
            height: 0.0
        }
    );
    assert_eq!(
        Rect::default(),
        Rect {
            origin: Point::ZERO,
            size: Size::default()
        }
    );
    assert_eq!(Point::default(), Point::ZERO);
    assert_eq!(Insets::default(), Insets::ZERO);
}

// ---- Copy semantics: a value is usable after being passed by value. --------

#[test]
fn types_are_copy() {
    let p = Point::new(1.0, 2.0);
    let _moved = p; // Copy, not move.
    assert_eq!(p, Point::new(1.0, 2.0)); // p still usable.

    let s = Size {
        width: 3.0,
        height: 4.0,
    };
    let _m2 = s;
    assert_eq!(s.width, 3.0);

    let r = Rect::new(1.0, 2.0, 3.0, 4.0);
    let _m3 = r;
    assert_eq!(r.size.height, 4.0);

    let i = Insets {
        top: 1.0,
        right: 2.0,
        bottom: 3.0,
        left: 4.0,
    };
    let _m4 = i;
    assert_eq!(i.left, 4.0);
}

// ---- PartialEq distinguishes distinct values. ------------------------------

#[test]
fn partial_eq_distinguishes() {
    assert_ne!(Point::new(1.0, 0.0), Point::new(0.0, 1.0));
    assert_ne!(
        Size {
            width: 1.0,
            height: 0.0
        },
        Size {
            width: 0.0,
            height: 1.0
        }
    );
    assert_ne!(Rect::new(0.0, 0.0, 1.0, 1.0), Rect::new(0.0, 0.0, 1.0, 2.0));
    assert_ne!(
        Insets {
            top: 1.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0
        },
        Insets {
            top: 0.0,
            right: 1.0,
            bottom: 0.0,
            left: 0.0
        }
    );
}

// ---- BoxConstraints: NO Default, but `loose` is the zero-min factory. ------

/// `BoxConstraints` deliberately does not derive `Default`. We witness the
/// design intent positively via `loose`, whose `min` is `Size::default()` and
/// whose `max` is the argument — the canonical "no Default, use a named
/// factory" shape. (A compile-fail negative on `BoxConstraints::default()`
/// would require a separate trybuild harness; this positive witness pins the
/// intended construction path without one.)
#[test]
fn box_constraints_loose_is_zero_min_factory() {
    let max = Size {
        width: 100.0,
        height: 50.0,
    };
    let c = BoxConstraints::loose(max);
    assert_eq!(c.min, Size::default());
    assert_eq!(c.max, max);
    // And it round-trips through its own PartialEq + Copy.
    let c2 = c;
    assert_eq!(c, c2);
}

/// `BoxConstraints` is `Copy + PartialEq + Debug` (used as a value type in the
/// layout pass). Exercise each.
#[test]
fn box_constraints_copy_eq_debug() {
    let c = BoxConstraints {
        min: Size {
            width: 1.0,
            height: 2.0,
        },
        max: Size {
            width: 3.0,
            height: 4.0,
        },
    };
    let copied = c; // Copy.
    assert_eq!(c, copied); // PartialEq.
    let dbg = format!("{c:?}"); // Debug.
    assert!(dbg.contains("BoxConstraints"));
}
