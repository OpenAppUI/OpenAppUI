//! §3.1 CONFORMANCE — `Size` struct surface.
//!
//! Pins the doc contract for `Size` from `docs/ARCHITECTURE.md` §3.1
//! (lines 100-101):
//!
//! ```text
//! #[derive(Clone, Copy, Debug, Default, PartialEq)]
//! pub struct Size { pub width: f32, pub height: f32 }
//! ```
//!
//! Status: CONFORMANT (`crates/openapp-geo/src/size.rs:22-28`). GREEN tests
//! asserting the documented contract directly.

use openapp_geo::Size;

/// §3.1: `Size` has public `width: f32` and `height: f32` fields, constructible
/// by the documented struct literal `Size { width, height }`.
#[test]
fn conf_size_public_f32_fields() {
    let width: f32 = 100.0;
    let height: f32 = 50.0;
    let s = Size { width, height };
    assert_eq!(s.width, 100.0_f32);
    assert_eq!(s.height, 50.0_f32);
}

/// §3.1 derive: `Copy`. Copying leaves the source usable.
#[test]
fn conf_size_derives_copy() {
    let s = Size {
        width: 10.0,
        height: 20.0,
    };
    let t = s; // copy
    assert_eq!(s, t);
    assert_eq!(s.width, 10.0);
}

/// §3.1 derive: `Clone`.
#[test]
fn conf_size_derives_clone() {
    let s = Size {
        width: 3.0,
        height: 4.0,
    };
    assert_eq!(s, s.clone());
}

/// §3.1 derive: `Debug` — names type and both fields.
#[test]
fn conf_size_derives_debug() {
    let out = format!(
        "{:?}",
        Size {
            width: 11.0,
            height: 22.0
        }
    );
    assert!(out.contains("Size"), "Debug must name the type: {out}");
    assert!(out.contains("11"), "Debug must show width: {out}");
    assert!(out.contains("22"), "Debug must show height: {out}");
}

/// §3.1 derive: `Default` — `Size { 0.0, 0.0 }`.
#[test]
fn conf_size_derives_default_is_zero() {
    assert_eq!(
        Size::default(),
        Size {
            width: 0.0,
            height: 0.0
        }
    );
}

/// §3.1 derive: `PartialEq`.
#[test]
fn conf_size_derives_partialeq() {
    assert_eq!(
        Size {
            width: 1.0,
            height: 2.0
        },
        Size {
            width: 1.0,
            height: 2.0
        }
    );
    assert_ne!(
        Size {
            width: 1.0,
            height: 2.0
        },
        Size {
            width: 1.0,
            height: 3.0
        }
    );
    assert_ne!(
        Size {
            width: 9.0,
            height: 2.0
        },
        Size {
            width: 1.0,
            height: 2.0
        }
    );
}
