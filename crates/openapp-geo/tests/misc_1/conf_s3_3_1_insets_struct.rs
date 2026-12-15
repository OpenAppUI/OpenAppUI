//! §3.1 CONFORMANCE — `Insets` struct surface.
//!
//! Pins the doc contract from `docs/ARCHITECTURE.md` §3.1 lines 119-120:
//!
//! ```text
//! #[derive(Clone, Copy, Debug, Default, PartialEq)]
//! pub struct Insets { pub top: f32, pub right: f32, pub bottom: f32, pub left: f32 }
//! ```
//!
//! Status: CONFORMANT (`crates/openapp-geo/src/insets.rs:21-31`). GREEN tests.

use openapp_geo::Insets;

/// §3.1: `Insets` has public `top`/`right`/`bottom`/`left` `f32` fields,
/// constructible by the documented struct literal (in CSS order).
#[test]
fn conf_insets_public_f32_fields() {
    let top: f32 = 1.0;
    let right: f32 = 2.0;
    let bottom: f32 = 3.0;
    let left: f32 = 4.0;
    let i = Insets {
        top,
        right,
        bottom,
        left,
    };
    assert_eq!(i.top, 1.0_f32);
    assert_eq!(i.right, 2.0_f32);
    assert_eq!(i.bottom, 3.0_f32);
    assert_eq!(i.left, 4.0_f32);
}

/// §3.1 derive: `Copy`.
#[test]
fn conf_insets_derives_copy() {
    let i = Insets {
        top: 1.0,
        right: 2.0,
        bottom: 3.0,
        left: 4.0,
    };
    let j = i; // copy
    assert_eq!(i, j);
    assert_eq!(i.top, 1.0);
}

/// §3.1 derive: `Clone`.
#[test]
fn conf_insets_derives_clone() {
    let i = Insets {
        top: 5.0,
        right: 6.0,
        bottom: 7.0,
        left: 8.0,
    };
    assert_eq!(i, i.clone());
}

/// §3.1 derive: `Debug` — names the type and every edge field.
#[test]
fn conf_insets_derives_debug() {
    let out = format!(
        "{:?}",
        Insets {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0
        }
    );
    assert!(out.contains("Insets"), "Debug must name the type: {out}");
    for field in ["top", "right", "bottom", "left"] {
        assert!(out.contains(field), "Debug must show `{field}`: {out}");
    }
}

/// §3.1 derive: `Default` — zero on all four edges.
#[test]
fn conf_insets_derives_default_is_zero() {
    assert_eq!(
        Insets::default(),
        Insets {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0
        }
    );
}

/// §3.1 derive: `PartialEq` — differing in any single edge compares unequal.
#[test]
fn conf_insets_derives_partialeq() {
    let base = Insets {
        top: 1.0,
        right: 2.0,
        bottom: 3.0,
        left: 4.0,
    };
    assert_eq!(
        base,
        Insets {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0
        }
    );
    assert_ne!(
        base,
        Insets {
            top: 9.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0
        }
    );
    assert_ne!(
        base,
        Insets {
            top: 1.0,
            right: 9.0,
            bottom: 3.0,
            left: 4.0
        }
    );
    assert_ne!(
        base,
        Insets {
            top: 1.0,
            right: 2.0,
            bottom: 9.0,
            left: 4.0
        }
    );
    assert_ne!(
        base,
        Insets {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 9.0
        }
    );
}
