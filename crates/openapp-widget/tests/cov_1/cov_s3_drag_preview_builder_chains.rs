//! **§3.7 (Drag-and-drop) — DragPreview builder-chain coverage (GREEN).**
//!
//! `DragPreview` is the cursor-attached drag visual: `new(bounds, tint)` at full
//! opacity centered on the cursor, plus `.with_offset(..)` / `.with_opacity(..)`
//! builder methods. Per the rustdoc, `with_opacity` does NOT clamp eagerly
//! (out-of-range values are clamped by the runtime at PAINT time — the setter
//! preserves them so a future off-screen-blur path can interpret them).
//!
//! The inline `drag.rs` unit test pins ONE builder chain; this file broadens to:
//!   - `new` defaults (zero offset, full opacity)
//!   - independent + order-independent setters
//!   - the documented NO-eager-clamp contract (negative + >1.0 preserved)
//!   - `Copy`/`Clone` value semantics + builder non-mutation of the source
//!   - a property over arbitrary bounds/tint/offset/opacity inputs
//!
//! Pure-value tests — no runtime, no signals, no worker thread needed.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_widget::drag::DragPreview;
use proptest::prelude::*;

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=DragPreview::new sets zero offset + full opacity + carries bounds/tint — pins the constructor defaults
#[test]
fn new_sets_zero_offset_and_full_opacity() {
    let p = DragPreview::new(
        Size {
            width: 64.0,
            height: 48.0,
        },
        Color::rgb(0x10, 0x20, 0x30),
    );
    assert_eq!(p.position_offset.x, 0.0, "default offset x is 0");
    assert_eq!(p.position_offset.y, 0.0, "default offset y is 0");
    assert_eq!(p.bounds.width, 64.0);
    assert_eq!(p.bounds.height, 48.0);
    assert!(
        (p.opacity - 1.0).abs() < f32::EPSILON,
        "default opacity is full (1.0)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=with_offset + with_opacity set their fields independently and leave bounds/tint untouched — pins setter independence
#[test]
fn setters_are_independent() {
    let base = DragPreview::new(
        Size {
            width: 10.0,
            height: 20.0,
        },
        Color::rgb(0xFF, 0x00, 0x00),
    );

    let only_offset = base.with_offset(Point::new(-3.0, 7.0));
    assert_eq!(only_offset.position_offset.x, -3.0);
    assert_eq!(only_offset.position_offset.y, 7.0);
    assert!(
        (only_offset.opacity - 1.0).abs() < f32::EPSILON,
        "with_offset must not touch opacity"
    );
    assert_eq!(
        only_offset.bounds.width, 10.0,
        "with_offset must not touch bounds"
    );

    let only_opacity = base.with_opacity(0.25);
    assert!((only_opacity.opacity - 0.25).abs() < f32::EPSILON);
    assert_eq!(
        only_opacity.position_offset.x, 0.0,
        "with_opacity must not touch offset"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=builder method order does not affect the final field state — pins commutativity of with_offset/with_opacity
#[test]
fn setter_order_is_irrelevant() {
    let bounds = Size {
        width: 5.0,
        height: 6.0,
    };
    let tint = Color::rgb(0x12, 0x34, 0x56);
    let off = Point::new(9.0, -4.0);
    let op = 0.7;

    let a = DragPreview::new(bounds, tint)
        .with_offset(off)
        .with_opacity(op);
    let b = DragPreview::new(bounds, tint)
        .with_opacity(op)
        .with_offset(off);

    assert_eq!(a.position_offset.x, b.position_offset.x);
    assert_eq!(a.position_offset.y, b.position_offset.y);
    assert!((a.opacity - b.opacity).abs() < f32::EPSILON);
    assert_eq!(a.bounds.width, b.bounds.width);
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=with_opacity does NOT clamp eagerly — negative + >1.0 values are preserved on the struct (runtime clamps at paint time) — pins the documented no-eager-clamp contract
#[test]
fn with_opacity_does_not_clamp_eagerly() {
    let bounds = Size {
        width: 1.0,
        height: 1.0,
    };
    let tint = Color::rgb(0, 0, 0);

    let negative = DragPreview::new(bounds, tint).with_opacity(-0.5);
    assert!(
        (negative.opacity - (-0.5)).abs() < f32::EPSILON,
        "with_opacity(-0.5) must store -0.5 verbatim (the setter does NOT clamp; \
         the runtime clamps at paint time per the rustdoc contract)"
    );

    let over = DragPreview::new(bounds, tint).with_opacity(2.5);
    assert!(
        (over.opacity - 2.5).abs() < f32::EPSILON,
        "with_opacity(2.5) must store 2.5 verbatim (no eager clamp)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=DragPreview is Copy and a builder call leaves the source value unmodified (consumes a copy) — pins value semantics
#[test]
fn builder_is_value_semantics_source_unmodified() {
    let base = DragPreview::new(
        Size {
            width: 2.0,
            height: 3.0,
        },
        Color::rgb(1, 2, 3),
    );
    // `base` is Copy: the builder consumes a copy, leaving `base` intact.
    let _derived = base.with_opacity(0.1).with_offset(Point::new(100.0, 100.0));
    assert!(
        (base.opacity - 1.0).abs() < f32::EPSILON,
        "the original base value must be unchanged after building a derived copy"
    );
    assert_eq!(base.position_offset.x, 0.0, "base offset unchanged");

    // Explicit Copy witness.
    let copy = base;
    assert_eq!(copy.bounds.width, base.bounds.width);
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=property; mechanism=for arbitrary inputs, the constructed+built DragPreview round-trips every field exactly (offset/bounds/opacity carried verbatim) — pins field-carry against any setter dropping/swapping a field
proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    #[test]
    fn builder_round_trips_all_fields(
        w in 0.0f32..2000.0,
        h in 0.0f32..2000.0,
        ox in -1000.0f32..1000.0,
        oy in -1000.0f32..1000.0,
        op in -2.0f32..2.0,
        r in 0u8..=255,
        g in 0u8..=255,
        b in 0u8..=255,
    ) {
        let p = DragPreview::new(Size { width: w, height: h }, Color::rgb(r, g, b))
            .with_offset(Point::new (  ox,  oy ))
            .with_opacity(op);

        prop_assert_eq!(p.bounds.width, w, "bounds.width carried verbatim");
        prop_assert_eq!(p.bounds.height, h, "bounds.height carried verbatim");
        prop_assert_eq!(p.position_offset.x, ox, "offset.x carried verbatim");
        prop_assert_eq!(p.position_offset.y, oy, "offset.y carried verbatim");
        prop_assert_eq!(p.opacity, op, "opacity carried verbatim (no eager clamp)");
    }
}
