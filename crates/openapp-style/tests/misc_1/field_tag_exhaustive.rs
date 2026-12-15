//! Phase-1 Test #4 (PLAN §8.2 line 956) — Style field-tag classification
//! is exhaustive at compile time.
//!
//! The pin-classification match below covers every `StyleField` variant.
//! When a future card adds a `Style` field and a corresponding
//! `StyleField` variant, this match becomes non-exhaustive and the
//! build fails. The literal-array iteration is the runtime cross-check.
//!
//! Combined with the exhaustive match in `field_tag::classify`, adding a
//! field requires (a) a new `StyleField` variant, (b) a new `classify`
//! arm, AND (c) a new `pin_classification` arm + array entry — three of
//! the four are compiler-checked, the array is the runtime fallback.

use openapp_style::{classify, FieldTag, StyleField};

#[test]
fn every_style_field_is_tagged() {
    // Pinning match — exhaustive over `StyleField`. If a variant is
    // added without a matching arm here, the build fails with
    // "non-exhaustive patterns".
    fn pin_classification(f: StyleField) -> FieldTag {
        match f {
            StyleField::Color => FieldTag::PaintOnly,
            StyleField::Background => FieldTag::PaintOnly,
            StyleField::FontFamily => FieldTag::LayoutAffecting,
            StyleField::FontSize => FieldTag::LayoutAffecting,
            StyleField::FontWeight => FieldTag::LayoutAffecting,
            StyleField::FontStyle => FieldTag::LayoutAffecting,
            StyleField::TextAlign => FieldTag::LayoutAffecting,
            StyleField::LineHeight => FieldTag::LayoutAffecting,
            StyleField::LetterSpacing => FieldTag::LayoutAffecting,
            StyleField::WordSpacing => FieldTag::LayoutAffecting,
            StyleField::TextDecoration => FieldTag::PaintOnly,
            StyleField::TextTransform => FieldTag::LayoutAffecting,
            // card `w6-05b2-i` — the text classification picks whether the
            // ancestors' chrome transform applies: a different display string.
            StyleField::TextKind => FieldTag::LayoutAffecting,
            StyleField::Padding => FieldTag::LayoutAffecting,
            StyleField::Border => FieldTag::LayoutAffecting,
            StyleField::CornerRadius => FieldTag::PaintOnly,
            StyleField::Shadow => FieldTag::PaintOnly,
            StyleField::Outline => FieldTag::PaintOnly,
            // card `w3-13` — the state layer recolours the surface it is laid
            // on; it reserves no space and shifts no glyph.
            StyleField::Wash => FieldTag::PaintOnly,
            StyleField::Opacity
            | StyleField::BackdropMaterial
            | StyleField::CompositionIsolation => FieldTag::PaintOnly,
        }
    }

    // Iterate every variant. The card requires verifier-confirmable
    // counts: 22 arms in `classify`, 22 variants in this array. (Box-sizing
    // `Width`/`Height` were retired to `Widget::layout_style()` — refactor
    // #24 — so `StyleField` no longer mirrors them. Card 1b added
    // `LetterSpacing`/`WordSpacing`/`TextDecoration`/`TextTransform`.)
    let all_variants = [
        StyleField::Color,
        StyleField::Background,
        StyleField::FontFamily,
        StyleField::FontSize,
        StyleField::FontWeight,
        StyleField::FontStyle,
        StyleField::TextAlign,
        StyleField::LineHeight,
        StyleField::LetterSpacing,
        StyleField::WordSpacing,
        StyleField::TextDecoration,
        StyleField::TextTransform,
        StyleField::TextKind,
        StyleField::Padding,
        StyleField::Border,
        StyleField::CornerRadius,
        StyleField::Shadow,
        StyleField::Outline,
        StyleField::Wash,
        StyleField::Opacity,
        StyleField::BackdropMaterial,
        StyleField::CompositionIsolation,
    ];

    // Length cross-check — if the count drifts from 22 the test makes
    // the drift loud and obvious instead of silently passing.
    assert_eq!(
        all_variants.len(),
        22,
        "field_tag exhaustiveness array drifted; expected 22 StyleField variants"
    );

    for f in all_variants {
        assert_eq!(
            classify(f),
            pin_classification(f),
            "tag mismatch for {f:?}: classify() and pin_classification() disagree"
        );
    }
}
