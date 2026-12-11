//! `SizeClass::classify` maps a non-finite or negative width to a stated class:
//! NaN and negative widths classify `Compact` (the conservative class), an
//! infinite width `Expanded`.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_widget::SizeClass;

fn class_of(width: f32) -> SizeClass {
    SizeClass::classify(Size {
        width,
        height: 400.0,
    })
}

#[test]
fn degenerate_widths_classify_as_documented() {
    assert_eq!(class_of(f32::NAN), SizeClass::Compact, "NaN width");
    assert_eq!(class_of(-1.0), SizeClass::Compact, "negative width");
    assert_eq!(
        class_of(f32::NEG_INFINITY),
        SizeClass::Compact,
        "-inf width"
    );
    assert_eq!(class_of(f32::INFINITY), SizeClass::Expanded, "+inf width");
    let src = include_str!("../../src/window_size.rs");
    assert!(
        src.contains("NaN or negative width"),
        "the classify rustdoc states the class of a NaN or negative width"
    );
}
