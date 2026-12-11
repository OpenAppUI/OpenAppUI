//! CARD B fix[2] companion — IDENTITY property:
//! `cascade_with_accessibility(parent, local, prefs{text_scale: 1.0})`
//! equals `cascade(parent, local)` FIELD-FOR-FIELD over an arbitrary
//! `Style`.
//!
//! This pins the contract "the accessibility wrapper mutates ONLY
//! `font_size`, and at scale 1.0 it is a perfect no-op." It lifts the
//! existing 3-literal seam check (`seam_text_scale_font_cascade.rs`) to a
//! proptest over arbitrary overlays. It is mutation-resistant against:
//! - the finitize guard accidentally clobbering a sibling field;
//! - a future refactor that touches a field other than `font_size`.
//!
//! `ComputedStyle` / `Paint` have no `PartialEq`, so we compare every
//! field via its concrete value (Color channel tuple for the `Paint`
//! arms, exact equality for `f32`/enums/`Dimension`/`Insets`).

use openapp_paint::{Color, Paint};
use openapp_style::{
    cascade, cascade_with_accessibility, AccessibilityPreferences, Border, ComputedStyle, Style,
    Theme,
};
use proptest::prelude::*;

/// Compare two `Paint` values via the `Solid` arm channel tuple (Paint
/// has no PartialEq; non-Solid arms are compared by discriminant only —
/// the cascade only ever produces `Solid`/`TRANSPARENT` here).
fn paint_channels(p: &Paint) -> (u8, u8, u8, u8) {
    match p {
        Paint::Solid(c) => (c.r(), c.g(), c.b(), c.a()),
        // Non-Solid arms never appear from cascade of these overlays; map
        // to a sentinel so a discrepancy still surfaces as a tuple diff.
        _ => (1, 2, 3, 4),
    }
}

fn assert_field_for_field_equal(a: &ComputedStyle, b: &ComputedStyle) {
    assert_eq!(a.ink(&Theme::light()), b.ink(&Theme::light()), "color");
    assert_eq!(
        paint_channels(&a.fill(&Theme::light())),
        paint_channels(&b.fill(&Theme::light())),
        "background"
    );
    assert_eq!(a.font_family, b.font_family, "font_family");
    assert_eq!(a.font_size, b.font_size, "font_size");
    assert_eq!(a.font_weight, b.font_weight, "font_weight");
    assert_eq!(a.font_style, b.font_style, "font_style");
    assert_eq!(a.text_align, b.text_align, "text_align");
    assert_eq!(a.line_height, b.line_height, "line_height");
    assert_eq!(a.padding, b.padding, "padding");
    assert_eq!(a.declared_border(), b.declared_border(), "border");
    assert_eq!(a.corner_radius, b.corner_radius, "corner_radius");
    assert_eq!(a.opacity, b.opacity, "opacity");
}

proptest! {
    /// At `text_scale = 1.0`, the accessibility wrapper is field-for-field
    /// identical to plain `cascade`. An arbitrary `Style` overlay drives
    /// every arm.
    #[test]
    fn cascade_with_accessibility_at_scale_one_equals_cascade(
        font_size in proptest::option::of(any::<f32>()),
        color_some in any::<bool>(),
        r in any::<u8>(), g in any::<u8>(), b in any::<u8>(), a in any::<u8>(),
        bg_some in any::<bool>(),
        corner in proptest::option::of(any::<f32>()),
        opacity in proptest::option::of(any::<f32>()),
        line_height in proptest::option::of(any::<f32>()),
        border_some in any::<bool>(),
    ) {
        let mut local = Style::default();
        local.font_size = font_size.map(openapp_style::FontSize::Px);
        local.color = if color_some { Some(Color::rgba(r, g, b, a).into()) } else { None };
        local.background = if bg_some {
            Some(Color::rgba(a, b, g, r).into())
        } else {
            None
        };
        local.corner_radius = corner.map(Into::into);
        local.opacity = opacity;
        local.line_height = line_height;
        local.border = if border_some { Some(Border::NONE) } else { None };
        let parent = ComputedStyle::root_default();

        let plain = cascade(&parent, &local);

        let mut prefs = AccessibilityPreferences::default();
        prefs.text_scale = 1.0;
        let scaled = cascade_with_accessibility(&parent, &local, prefs);

        // text_scale = 1.0 is a perfect no-op: every field equals the
        // plain cascade. (NaN font_size compares equal here only if both
        // sides agree — at scale 1.0 the finitize-or-multiply path must
        // not perturb it relative to plain cascade, which itself is now
        // finitized at its tail; this proptest pins they AGREE.)
        assert_field_for_field_equal(&plain, &scaled);
    }
}
