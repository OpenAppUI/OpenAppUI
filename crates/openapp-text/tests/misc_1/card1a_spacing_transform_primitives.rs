//! CARD 1a — `openapp-text` spacing + transform primitives.
//!
//! Behavioral witnesses for the two new [`openapp_text::TextStyle`] fields
//! (`letter_spacing` / `word_spacing`) and the display-transform primitive
//! [`openapp_text::TextTransformExt::apply`] over the one
//! [`openapp_style::TextTransform`].
//!
//! The spacing tests drive the real `TextLayoutEngine` so they pin the
//! *Skia mapping* (`translate_text_style` → `set_letter_spacing` /
//! `set_word_spacing`), not just the struct field. The identity test pins
//! the byte-identity contract at the `0.0` default.

use openapp_paint::Color;
use openapp_style::TextTransform;
use openapp_text::{TextLayoutEngine, TextStyle, TextTransformExt};

/// A default 14pt black style — `letter_spacing` / `word_spacing` both 0.0.
fn plain() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

#[test]
fn zero_spacing_is_byte_identical_to_plain() {
    let engine = TextLayoutEngine::new();
    let text = "AAAAAAAAAA";

    let base = engine.measure_intrinsic_max_width(text, &plain());

    // An EXPLICIT 0.0 on both fields must measure identically to the plain
    // style (the translation makes no `set_letter_spacing` / `set_word_spacing`
    // call at 0.0, so the shaped paragraph is unchanged).
    let explicit_zero = plain().with_letter_spacing(0.0).with_word_spacing(0.0);
    let zero = engine.measure_intrinsic_max_width(text, &explicit_zero);

    assert_eq!(
        base, zero,
        "letter_spacing/word_spacing = 0.0 must be byte-identical to the plain style \
         (base={base}, zero={zero})"
    );
}

#[test]
fn positive_letter_spacing_widens_laid_out_advance() {
    let engine = TextLayoutEngine::new();
    // 10 identical glyphs — letter_spacing adds a fixed advance after each,
    // independent of whether the CI host has the requested font (the spacing
    // is applied post-shaping to every glyph cluster).
    let text = "AAAAAAAAAA";

    let base = engine.measure_intrinsic_max_width(text, &plain());
    let spaced = plain().with_letter_spacing(10.0);
    let wide = engine.measure_intrinsic_max_width(text, &spaced);

    assert!(
        wide > base + 50.0,
        "letter_spacing = 10.0 across 10 glyphs must widen the advance by ~90px; \
         base={base}, wide={wide}"
    );
}

#[test]
fn negative_letter_spacing_tightens_laid_out_advance() {
    let engine = TextLayoutEngine::new();
    let text = "AAAAAAAAAA";

    let base = engine.measure_intrinsic_max_width(text, &plain());
    let tight = plain().with_letter_spacing(-2.0);
    let narrow = engine.measure_intrinsic_max_width(text, &tight);

    assert!(
        narrow < base,
        "negative letter_spacing must tighten the advance; base={base}, narrow={narrow}"
    );
}

#[test]
fn positive_word_spacing_widens_multi_word_advance() {
    let engine = TextLayoutEngine::new();
    // Four INTERIOR spaces (max-content trims only TRAILING whitespace) —
    // word_spacing adds a fixed advance at each word separator.
    let text = "a a a a a";

    let base = engine.measure_intrinsic_max_width(text, &plain());
    let spaced = plain().with_word_spacing(20.0);
    let wide = engine.measure_intrinsic_max_width(text, &spaced);

    assert!(
        wide > base + 40.0,
        "word_spacing = 20.0 across 4 interior spaces must widen the advance by ~80px; \
         base={base}, wide={wide}"
    );
}

#[test]
fn non_finite_spacing_does_not_poison_the_paragraph() {
    let engine = TextLayoutEngine::new();
    let text = "AAAAAAAAAA";
    let base = engine.measure_intrinsic_max_width(text, &plain());

    // A NaN / Inf spacing must be REJECTED (treated as no-op), never fed to
    // Skia — a non-finite advance would otherwise poison the shaped width.
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let s = plain().with_letter_spacing(bad).with_word_spacing(bad);
        let w = engine.measure_intrinsic_max_width(text, &s);
        assert!(
            w.is_finite() && (w - base).abs() < 0.001,
            "non-finite spacing ({bad}) must be a no-op; base={base}, got={w}"
        );
    }
}

// ── TextTransform::apply reachability (public `TextTransformExt`) ─────────

#[test]
fn text_transform_apply_is_reachable_from_the_crate_root() {
    assert_eq!(TextTransform::Uppercase.apply("straße"), "STRASSE");
    assert_eq!(TextTransform::Lowercase.apply("HELLO"), "hello");
    assert_eq!(
        TextTransform::Capitalize.apply("hello world"),
        "Hello World"
    );
    assert_eq!(TextTransform::None.apply("verbatim"), "verbatim");
    assert_eq!(TextTransform::default(), TextTransform::None);
}
