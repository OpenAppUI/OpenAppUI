//! SPEC — `Rect::new` shape / no-normalization + `Default`.
//!
//! Area: Rect — exhaustive. Pins that `Rect::new` is a *raw* constructor that
//! preserves its `(x, y, w, h)` arguments verbatim — it does **not** normalize
//! negative or zero width/height. (`src/rect.rs:7-9` prose: negative w/h are
//! "syntactically representable but treated as empty by contains/intersects".)
//! Also pins `Default` == the zero rect at the origin.
//!
//! Classification: GREEN_COVERAGE — the implementation already conforms; this
//! file documents the contract. Integer-valued inputs ⇒ exact f32 results, so
//! these assert with exact equality (HARD RULE 4 exact-contract carve-out).

use openapp_geo::{Point, Rect, Size};

#[test]
fn new_preserves_arguments_verbatim() {
    let r = Rect::new(10.0, 20.0, 30.0, 40.0);
    // Exact: every field round-trips its argument with no transformation.
    assert_eq!(r.origin, Point::new(10.0, 20.0));
    assert_eq!(
        r.size,
        Size {
            width: 30.0,
            height: 40.0
        }
    );
}

#[test]
fn new_does_not_normalize_negative_extents() {
    // A flipped rect (negative w/h) is preserved as-is — NOT flipped to a
    // canonical positive form. A band-aid that "fixed up" negatives here would
    // regress this.
    let r = Rect::new(10.0, 20.0, -5.0, -7.0);
    assert_eq!(r.origin, Point::new(10.0, 20.0));
    assert_eq!(
        r.size,
        Size {
            width: -5.0,
            height: -7.0
        }
    );
    assert!(r.size.width < 0.0);
    assert!(r.size.height < 0.0);
}

#[test]
fn new_preserves_zero_extents() {
    let r = Rect::new(3.0, 4.0, 0.0, 0.0);
    assert_eq!(r.origin, Point::new(3.0, 4.0));
    assert_eq!(
        r.size,
        Size {
            width: 0.0,
            height: 0.0
        }
    );
}

#[test]
fn default_is_zero_rect_at_origin() {
    // `Default` is the exact zero rect. (src/rect.rs:11)
    assert_eq!(Rect::default(), Rect::new(0.0, 0.0, 0.0, 0.0));
    assert_eq!(Rect::default().origin, Point::ZERO);
    assert_eq!(Rect::default().size, Size::default());
}
