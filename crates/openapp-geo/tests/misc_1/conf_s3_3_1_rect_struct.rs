//! §3.1 CONFORMANCE — `Rect` struct surface (fields + derives).
//!
//! Pins the doc contract for `Rect` from `docs/ARCHITECTURE.md` §3.1
//! (lines 103-104):
//!
//! ```text
//! #[derive(Clone, Copy, Debug, Default, PartialEq)]
//! pub struct Rect { pub origin: Point, pub size: Size }
//! ```
//!
//! The `Rect` *methods* (`new`/`contains`/`intersects`/`intersection`/`inset`/
//! `offset`) are pinned in their own `conf_s3_3_1_rect_*` files. This file
//! covers only the struct shape and derives.
//!
//! Status: CONFORMANT (`crates/openapp-geo/src/rect.rs:22-28`). GREEN tests.

use openapp_geo::{Point, Rect, Size};

/// §3.1: `Rect` has public `origin: Point` and `size: Size` fields,
/// constructible by the documented struct literal.
#[test]
fn conf_rect_public_origin_size_fields() {
    let origin = Point::new(10.0, 20.0);
    let size = Size {
        width: 30.0,
        height: 40.0,
    };
    let r = Rect { origin, size };
    assert_eq!(r.origin, Point::new(10.0, 20.0));
    assert_eq!(
        r.size,
        Size {
            width: 30.0,
            height: 40.0
        }
    );
}

/// §3.1 derive: `Copy`.
#[test]
fn conf_rect_derives_copy() {
    let r = Rect {
        origin: Point::new(1.0, 2.0),
        size: Size {
            width: 3.0,
            height: 4.0,
        },
    };
    let s = r; // copy
    assert_eq!(r, s);
    assert_eq!(r.origin.x, 1.0);
}

/// §3.1 derive: `Clone`.
#[test]
fn conf_rect_derives_clone() {
    let r = Rect {
        origin: Point::new(5.0, 6.0),
        size: Size {
            width: 7.0,
            height: 8.0,
        },
    };
    assert_eq!(r, r.clone());
}

/// §3.1 derive: `Debug` — names the type.
#[test]
fn conf_rect_derives_debug() {
    let out = format!(
        "{:?}",
        Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: 1.0,
                height: 1.0
            }
        }
    );
    assert!(out.contains("Rect"), "Debug must name the type: {out}");
    assert!(
        out.contains("origin"),
        "Debug must show origin field: {out}"
    );
    assert!(out.contains("size"), "Debug must show size field: {out}");
}

/// §3.1 derive: `Default` — zero rect at the origin (origin + size both zero).
#[test]
fn conf_rect_derives_default_is_zero_at_origin() {
    let d = Rect::default();
    assert_eq!(d.origin, Point::default());
    assert_eq!(d.size, Size::default());
    assert_eq!(
        d,
        Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: 0.0,
                height: 0.0
            }
        }
    );
}

/// §3.1 derive: `PartialEq`.
#[test]
fn conf_rect_derives_partialeq() {
    let a = Rect {
        origin: Point::new(1.0, 2.0),
        size: Size {
            width: 3.0,
            height: 4.0,
        },
    };
    let b = Rect {
        origin: Point::new(1.0, 2.0),
        size: Size {
            width: 3.0,
            height: 4.0,
        },
    };
    let c = Rect {
        origin: Point::new(1.0, 2.0),
        size: Size {
            width: 3.0,
            height: 9.0,
        },
    };
    assert_eq!(a, b);
    assert_ne!(a, c);
}
