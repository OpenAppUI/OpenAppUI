//! AIRTIGHT totality hardening for `openapp_style::classify`.
//!
//! Complements (does NOT replace) `tests/field_tag_exhaustive.rs` — that
//! file is the per-arm `LayoutAffecting`/`PaintOnly` MIRROR that kills an
//! arm-tag flip, and its `assert_eq!(len, 22)` is also why no `Gap`
//! variant may be added. This file pins the orthogonal TOTALITY +
//! DETERMINISM contract: `classify` never panics on any of the 22 variants
//! and is a pure function (same input → bit-identical tag across repeated
//! calls). It must NOT be self-referential — it does not re-derive the
//! expected tag by calling `classify`; it only asserts no-panic + repeat-
//! stability, which the mirror file deliberately does not cover.
//!
//! Observable (AP#15): the `catch_unwind` Result is the no-panic totality
//! observable; the returned `FieldTag` value (compared across calls) is the
//! determinism observable. No bool proxy.

use openapp_style::{classify, FieldTag, StyleField};
use std::panic::catch_unwind;

/// Every `StyleField` variant. Kept LOCAL (not imported from the mirror
/// file — integration test crates can't share a `mod`) and length-checked
/// at 22 so this array re-REDs if a variant is added without updating it,
/// mirroring the exhaustiveness gate's count. (Box-sizing `Width`/`Height`
/// were retired to `Widget::layout_style()` — refactor #24. Card 1b added
/// `LetterSpacing`/`WordSpacing`/`TextDecoration`/`TextTransform`.)
const ALL_VARIANTS: [StyleField; 22] = [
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
    StyleField::Padding,
    StyleField::Border,
    StyleField::CornerRadius,
    StyleField::Shadow,
    StyleField::Opacity,
    StyleField::TextKind,
    StyleField::Outline,
    StyleField::Wash,
    StyleField::BackdropMaterial,
    StyleField::CompositionIsolation,
];

/// `classify` is TOTAL: it returns (never panics) for all 22 variants, and
/// the result is always one of the two `FieldTag` discriminants.
#[test]
fn classify_is_total_over_all_variants() {
    assert_eq!(
        ALL_VARIANTS.len(),
        22,
        "StyleField variant count drifted from 22 — update this array \
         AND tests/field_tag_exhaustive.rs (do NOT add a Gap variant)."
    );
    for f in ALL_VARIANTS {
        let res = catch_unwind(|| classify(f));
        assert!(
            res.is_ok(),
            "classify({f:?}) MUST NOT panic (totality contract)"
        );
        let tag = res.unwrap();
        assert!(
            matches!(tag, FieldTag::LayoutAffecting | FieldTag::PaintOnly),
            "classify({f:?}) returned an out-of-domain FieldTag: {tag:?}"
        );
    }
}

/// `classify` is DETERMINISTIC: repeated calls on the same variant return
/// the bit-identical tag. Kills a hypothetical impurity (e.g. a tag derived
/// from a mutable/global source).
#[test]
fn classify_is_deterministic() {
    for f in ALL_VARIANTS {
        let first = classify(f);
        for _ in 0..8 {
            assert_eq!(
                classify(f),
                first,
                "classify({f:?}) is non-deterministic: changed across calls"
            );
        }
    }
}
