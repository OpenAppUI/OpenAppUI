//! Canonical text-shaping style for `TextLayoutEngine::layout`.
//!
//! [`TextStyle`] is the leaf style every layout call consumes: size, color,
//! glyph paint, family, weight, style, alignment, direction, decoration,
//! letter and word spacing, and content scale. `FontWeight`, `FontStyle`,
//! `TextAlign` and `TextDecoration` live in `openapp-style` (`openapp-text`
//! depends on `openapp-style`, never the reverse); this module re-exports them
//! because they are `TextStyle` fields.
//!
//! # Foreign-type discipline
//!
//! Every field is a primitive or an OpenApp paint, geometry or style type.
//! No `skia_safe::*` types appear in this
//! module's public surface — translation to Skia's `textlayout::TextStyle`
//! happens inside `TextLayoutEngine::layout` (`pub(crate)` conversion).
//!
//! Run-level styling (per-byte-range styles, embedded objects) belongs to
//! `StyledTextModel`; the leaf `TextStyle` stays the uniform base.

use std::borrow::Cow;

use openapp_geo::LayoutDirection;
use openapp_paint::Color;

// Style-owned enums, re-exported here BECAUSE they are `TextStyle` fields.
// The rule: `openapp-text` re-exports a style-owned enum if and only if it
// appears in a public text-crate type or signature, so a text-engine client can
// build a `TextStyle` from this crate alone. `TextDecoration` is the cascaded
// `Styled::text_decoration` value itself, so the shaper takes it unbridged.
pub use openapp_style::{FontStyle, FontWeight, TextAlign, TextDecoration};

// The display case fold is the style layer's cascaded property; this module
// only adds its `apply` (see `TextTransformExt`). Not re-exported from this
// crate: the enum is named from `openapp_style` (or the umbrella), so nothing
// suggests the text engine owns a second one. Per the re-export rule above it
// stays unexported: it is only the receiver of a trait impl, never a field or
// a parameter of a public text-crate type.
use openapp_style::TextTransform;

/// Canonical text-shaping style — the input to
/// `TextLayoutEngine::layout`.
///
/// The uniform base style of a paragraph; run-level styling (a
/// `StyledTextModel`) layers on top of it.
///
/// # Foreign-type discipline
///
/// Every field is a primitive or an OpenApp paint, geometry or style type.
/// No `skia_safe::*` leaks.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TextStyle {
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Foreground (text) color. Background is widget-painted, not text-styled.
    pub color: Color,
    /// Filled or outlined glyphs; color remains the foreground above.
    pub glyph_paint: openapp_paint::GlyphPaint,
    /// Font family name. Resolved via `FontCollection`'s multi-script
    /// fallback chain. Empty string defers to the installed
    /// collection's catch-all chain, or to the system default family when
    /// no collection is installed.
    pub font_family: String,
    /// Font weight (re-export from `openapp-style` per Q33).
    pub weight: FontWeight,
    /// Font style — `Normal` / `Italic` (re-export from `openapp-style`
    /// per Q33).
    pub style: FontStyle,
    /// Horizontal text alignment (re-export from `openapp-style` per
    /// Q33).
    pub align: TextAlign,
    /// Paragraph base direction (BiDi), the framework's one reading
    /// direction (audit A36). Default [`LayoutDirection::Auto`]: the engine infers
    /// the direction from the run text via UAX-9 first-strong
    /// (`crate::bidi::paragraph_direction`), and a text with no strong
    /// character takes the caller's `fallback`. For Latin content `Auto`
    /// resolves [`LayoutDirection::Ltr`] → Skia's default base direction →
    /// the built paragraph is byte-identical to a run with no direction, so
    /// existing (Latin) goldens are unchanged. Explicit
    /// [`LayoutDirection::Ltr`] / [`LayoutDirection::Rtl`] force the base
    /// direction regardless of content.
    ///
    /// Note the default differs from [`LayoutDirection::default`] (`Ltr`, the
    /// window's conservative fallback): a text style defers to its text.
    pub direction: LayoutDirection,
    /// Text decoration (underline / strikethrough) — the cascaded
    /// `Styled::text_decoration` value itself (re-export from `openapp-style`),
    /// mapped to Skia by the shaper.
    pub decoration: TextDecoration,
    /// Extra space (logical px) inserted **after every glyph** — the CSS
    /// `letter-spacing` analogue. Default `0.0` is the identity: the
    /// translation to Skia's `textlayout::TextStyle` makes **no**
    /// `set_letter_spacing` call at `0.0` (and never for a non-finite
    /// value), so a default `TextStyle` shapes byte-identically to one
    /// built before this field existed. A positive value widens the
    /// laid-out advance; a negative value tightens it.
    pub letter_spacing: f32,
    /// Extra space (logical px) inserted **at every word-separator
    /// (space)** — the CSS `word-spacing` analogue. Default `0.0` is the
    /// identity (no `set_word_spacing` call at `0.0`, and never for a
    /// non-finite value), so a default `TextStyle` is byte-identical to
    /// the pre-field shape.
    pub word_spacing: f32,
    /// **The reading scale a text's OWN sizes take.** A rich run's
    /// `size` override and a paragraph's `font_size` are content sizes, so the
    /// system reading scale (`AccessibilityPreferences::text_scale`) applies to
    /// them as it applies to the base: [`TextStyle::own_size`] — the ONE fold
    /// of an own size over the base — multiplies an own size by this factor.
    /// `font_size` itself arrives ALREADY scaled (the cascade / the caller
    /// scaled it), so the factor never touches it. Default `1.0` is the
    /// identity: a style built before this field existed shapes the same.
    pub content_scale: f32,
}

impl TextStyle {
    /// This value with [`Self::font_size`] set to `font_size`.
    #[must_use]
    pub fn with_font_size(mut self, font_size: f32) -> Self {
        self.font_size = font_size;
        self
    }

    /// This value with [`Self::color`] set to `color`.
    #[must_use]
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// This value with [`Self::glyph_paint`] set to `glyph_paint`.
    #[must_use]
    pub fn with_glyph_paint(mut self, glyph_paint: openapp_paint::GlyphPaint) -> Self {
        self.glyph_paint = glyph_paint;
        self
    }

    /// This value with [`Self::font_family`] set to `font_family`.
    #[must_use]
    pub fn with_font_family(mut self, font_family: String) -> Self {
        self.font_family = font_family;
        self
    }

    /// This value with [`Self::weight`] set to `weight`.
    #[must_use]
    pub fn with_weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }

    /// This value with [`Self::style`] set to `style`.
    #[must_use]
    pub fn with_style(mut self, style: FontStyle) -> Self {
        self.style = style;
        self
    }

    /// This value with [`Self::align`] set to `align`.
    #[must_use]
    pub fn with_align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// This value with [`Self::direction`] set to `direction`.
    #[must_use]
    pub fn with_direction(mut self, direction: LayoutDirection) -> Self {
        self.direction = direction;
        self
    }

    /// This value with [`Self::decoration`] set to `decoration`.
    #[must_use]
    pub fn with_decoration(mut self, decoration: TextDecoration) -> Self {
        self.decoration = decoration;
        self
    }

    /// This value with [`Self::letter_spacing`] set to `letter_spacing`.
    #[must_use]
    pub fn with_letter_spacing(mut self, letter_spacing: f32) -> Self {
        self.letter_spacing = letter_spacing;
        self
    }

    /// This value with [`Self::word_spacing`] set to `word_spacing`.
    #[must_use]
    pub fn with_word_spacing(mut self, word_spacing: f32) -> Self {
        self.word_spacing = word_spacing;
        self
    }

    /// This value with [`Self::content_scale`] set to `content_scale`.
    #[must_use]
    pub fn with_content_scale(mut self, content_scale: f32) -> Self {
        self.content_scale = content_scale;
        self
    }
}

impl TextStyle {
    /// Constructor used by
    /// `LaidOutParagraph::from_simple_string` for parity. Builds
    /// a `TextStyle` with sensible defaults for the other fields:
    ///
    /// - `font_family`: empty string (see [`Self::font_family`]: the
    ///   installed collection's catch-all chain, else the system default).
    /// - `weight`: [`FontWeight::Regular`] (default).
    /// - `style`: [`FontStyle::Normal`] (default).
    /// - `align`: [`TextAlign::Start`] (default).
    /// - `direction`: [`LayoutDirection::Auto`] (first-strong inference).
    /// - `decoration`: [`TextDecoration::None`].
    /// - `letter_spacing`: `0.0` (no inter-glyph spacing — identity).
    /// - `word_spacing`: `0.0` (no inter-word spacing — identity).
    pub fn plain(font_size: f32, color: Color) -> Self {
        Self {
            font_size,
            color,
            glyph_paint: Default::default(),
            font_family: String::new(),
            weight: FontWeight::default(),
            style: FontStyle::default(),
            align: TextAlign::default(),
            direction: LayoutDirection::Auto,
            decoration: TextDecoration::None,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            content_scale: 1.0,
        }
    }

    /// **THE fold of a text's own size over this base.** A run's
    /// `size` override or a paragraph's `font_size`, when finite and `> 0.0`,
    /// times [`Self::content_scale`] (a non-finite or non-positive scale is the
    /// identity); else the base `font_size` (already scaled). A garbage own
    /// size (`<= 0.0` / non-finite) degrades to the base — the input-hardening
    /// backstop for the public size fields.
    pub fn own_size(&self, own: Option<f32>) -> f32 {
        let scale = if self.content_scale.is_finite() && self.content_scale > 0.0 {
            self.content_scale
        } else {
            1.0
        };
        match own {
            Some(s) if s.is_finite() && s > 0.0 => {
                let scaled = s * scale;
                if scaled.is_finite() && scaled > 0.0 {
                    scaled
                } else {
                    self.font_size
                }
            }
            _ => self.font_size,
        }
    }
}

/// The text engine's half of [`TextTransform`]: turning a model string into
/// the display string a text surface shapes.
///
/// The enum lives in `openapp-style` because it is the cascaded
/// `Styled::text_transform` property, and the style layer cannot depend on the
/// text engine. The transformation itself needs UAX #29 word segmentation,
/// which is the text engine's job, so it is provided here as a method on that
/// one enum. Bring the trait into scope (`use openapp_text::TextTransformExt;`,
/// or the umbrella prelude) and call `transform.apply(s)`.
///
/// Sealed: implemented only for [`TextTransform`].
///
/// ```
/// use openapp_style::TextTransform;
/// use openapp_text::TextTransformExt;
///
/// assert_eq!(TextTransform::Uppercase.apply("straße"), "STRASSE");
/// assert_eq!(TextTransform::Capitalize.apply("don't stop"), "Don't Stop");
/// ```
pub trait TextTransformExt: sealed::Sealed {
    /// Apply the transform to `s`, returning the display string.
    ///
    /// Returns a [`Cow`]: [`TextTransform::None`] borrows `s` unchanged (zero
    /// allocation); the other variants return an owned, grapheme-aware
    /// transformation. This never mutates a model — callers layer it over the
    /// model string to produce display glyphs (the caret/selection/IME mapping
    /// is the caller's responsibility).
    fn apply<'a>(&self, s: &'a str) -> Cow<'a, str>;
}

impl TextTransformExt for TextTransform {
    fn apply<'a>(&self, s: &'a str) -> Cow<'a, str> {
        if *self == TextTransform::None {
            Cow::Borrowed(s)
        } else {
            Cow::Owned(fold_case(s, *self, None))
        }
    }
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::TextTransform {}
}

/// The ONE case fold behind [`TextTransformExt::apply`] and
/// [`crate::DisplayMap`]: returns the display string and, when `clusters` is
/// given, pushes each model grapheme cluster's `(model end, display end)` as the
/// fold emits it. Both come out of the same walk over the same output, so an
/// offset can never disagree with the text it indexes, including where the fold
/// depends on context (a mid-word letter under `Capitalize`, a word-final `Σ`
/// under `Lowercase`).
///
/// `Uppercase` / `Lowercase` are the standard library's string folds. Those are
/// defined char by char (`char::to_uppercase` / `char::to_lowercase`), with one
/// context rule, the final sigma, which swaps `σ` for `ς` and so keeps the char
/// count. Each model char therefore owns exactly as many display chars as its
/// own case mapping yields, which is how the clusters are cut out of the folded
/// string.
pub(crate) fn fold_case(
    s: &str,
    fold: TextTransform,
    clusters: Option<&mut Vec<(usize, usize)>>,
) -> String {
    fold_case_mapped(s, fold, clusters, false)
}

// Same emitter for presentation clusters and source scalar-origin cuts. Source
// style boundaries may sit within one grapheme; user caret rules stay unchanged.
pub(crate) fn fold_case_mapped(
    s: &str,
    fold: TextTransform,
    clusters: Option<&mut Vec<(usize, usize)>>,
    scalar: bool,
) -> String {
    fold_case_request(s, crate::DocCaseEdit::new(fold), clusters, scalar)
}

// ONE emitter owns text and monotone source-origin cuts, including zero-length
// locale emissions. Raw style cuts never reset its semantic text context.
pub(crate) fn fold_case_request(
    s: &str,
    request: crate::DocCaseEdit,
    mut cuts: Option<&mut Vec<(usize, usize)>>,
    scalar: bool,
) -> String {
    use crate::text_case::CaseOperation;
    use crate::DocCasePolicy;
    use unicode_segmentation::UnicodeSegmentation;
    // Classify through the display enum's EXISTING home-owned table. No foreign
    // match over a growable enum and no second public transform vocabulary.
    let (identity, upper_all, lower_all, capitalize) = match request.operation {
        CaseOperation::Transform(fold) => openapp_style::__private::TextTransformTable {
            none: (true, false, false, false),
            uppercase: (false, true, false, false),
            lowercase: (false, false, true, false),
            capitalize: (false, false, false, true),
        }
        .pick(fold),
        _ => (false, false, false, false),
    };
    if request.policy == DocCasePolicy::Root
        && matches!(request.operation, CaseOperation::Transform(_))
        && !capitalize
    {
        let out = if upper_all {
            s.to_uppercase()
        } else if lower_all {
            s.to_lowercase()
        } else {
            s.to_owned()
        };
        if let Some(cuts) = cuts.as_deref_mut() {
            let mut ends = out.char_indices().map(|(byte, c)| byte + c.len_utf8());
            let mut output = 0;
            for (start, g) in s.grapheme_indices(true) {
                for (byte, c) in g.char_indices() {
                    let count = if upper_all {
                        c.to_uppercase().len()
                    } else if lower_all {
                        c.to_lowercase().len()
                    } else {
                        1
                    };
                    for _ in 0..count {
                        output = ends.next().unwrap_or(output);
                    }
                    if scalar {
                        cuts.push((start + byte + c.len_utf8(), output));
                    }
                }
                if !scalar {
                    cuts.push((start + g.len(), output));
                }
            }
            debug_assert!(ends.next().is_none() && output == out.len());
        }
        return out;
    }
    let segments: Vec<_> = match request.operation {
        CaseOperation::Transform(_) if capitalize => s.split_word_bound_indices().collect(),
        CaseOperation::Sentence => s.split_sentence_bound_indices().collect(),
        _ => vec![(0, s)],
    };
    let mut out = String::with_capacity(s.len());
    let mut scalar_cuts = Vec::new();
    let cased = icu_properties::CodePointSetData::new::<icu_properties::props::Cased>();
    let mut piece = String::new();
    for (base, segment) in segments {
        // The root string mapping supplies contextual sigma; consuming each
        // original scalar's full root mapping keeps original byte ownership.
        let lowered = segment.to_lowercase();
        let mut lower = lowered.chars();
        // Keep the existing uppercase-first-GRAPHEME contract, including cased
        // combining marks. Full lowercase context still spans the whole segment.
        let first_cluster = segment
            .grapheme_indices(true)
            .find(|(_, cluster)| cluster.chars().next().is_some_and(|c| cased.contains(c)))
            .map(|(start, cluster)| start..start + cluster.len());
        for (byte, c) in segment.char_indices() {
            piece.clear();
            for _ in 0..c.to_lowercase().len() {
                if let Some(c) = lower.next() {
                    piece.push(c);
                }
            }
            let upper = upper_all
                || if capitalize || matches!(request.operation, CaseOperation::Sentence) {
                    first_cluster
                        .as_ref()
                        .is_some_and(|range| range.contains(&byte))
                } else {
                    matches!(request.operation, CaseOperation::Toggle) && c.is_lowercase()
                };
            if identity {
                out.push(c);
            } else {
                emit_case(&mut out, segment, byte, c, &piece, upper, request.policy);
            }
            scalar_cuts.push((base + byte + c.len_utf8(), out.len()));
        }
    }
    if let Some(cuts) = cuts {
        if scalar {
            cuts.extend(scalar_cuts);
        } else {
            let mut mapped = scalar_cuts.into_iter();
            let mut next = mapped.next();
            for (start, g) in s.grapheme_indices(true) {
                let end = start + g.len();
                while let Some((source, output)) = next {
                    next = mapped.next();
                    if source == end {
                        cuts.push((source, output));
                        break;
                    }
                }
            }
        }
    }
    out
}
fn emit_case(
    out: &mut String,
    s: &str,
    byte: usize,
    c: char,
    root_lower: &str,
    upper: bool,
    policy: crate::DocCasePolicy,
) {
    use crate::DocCasePolicy;
    use icu_properties::{
        props::{CanonicalCombiningClass as Ccc, SoftDotted},
        CodePointMapData, CodePointSetData,
    };
    let before = &s[..byte];
    let after = &s[byte + c.len_utf8()..];
    let class = CodePointMapData::<Ccc>::new();
    let after_base = |wanted: Option<char>| {
        before
            .chars()
            .rev()
            .find_map(|c| {
                if wanted.is_some_and(|wanted| c == wanted)
                    || wanted.is_none() && CodePointSetData::new::<SoftDotted>().contains(c)
                {
                    Some(true)
                } else if matches!(class.get(c), Ccc::NotReordered | Ccc::Above) {
                    Some(false)
                } else {
                    None
                }
            })
            .unwrap_or(false)
    };
    if policy == DocCasePolicy::Turkic {
        if upper && c == 'i' {
            out.push('İ');
            return;
        }
        if !upper {
            if c == 'İ' {
                out.push('i');
                return;
            }
            if c == 'I' {
                let dot = after
                    .chars()
                    .find_map(|c| {
                        if c == '\u{307}' {
                            Some(true)
                        } else if matches!(class.get(c), Ccc::NotReordered | Ccc::Above) {
                            Some(false)
                        } else {
                            None
                        }
                    })
                    .unwrap_or(false);
                out.push(if dot { 'i' } else { 'ı' });
                return;
            }
            if c == '\u{307}' && after_base(Some('I')) {
                return;
            }
        }
    }
    if policy == DocCasePolicy::Lithuanian {
        if upper && c == '\u{307}' && after_base(None) {
            return;
        }
        if !upper {
            match c {
                'Ì' => {
                    out.push_str("i\u{307}\u{300}");
                    return;
                }
                'Í' => {
                    out.push_str("i\u{307}\u{301}");
                    return;
                }
                'Ĩ' => {
                    out.push_str("i\u{307}\u{303}");
                    return;
                }
                _ => {}
            }
            if matches!(c, 'I' | 'J' | 'Į')
                && after
                    .chars()
                    .find_map(|c| match class.get(c) {
                        Ccc::Above => Some(true),
                        Ccc::NotReordered => Some(false),
                        _ => None,
                    })
                    .unwrap_or(false)
            {
                out.push_str(root_lower);
                out.push('\u{307}');
                return;
            }
        }
    }
    if upper {
        out.extend(c.to_uppercase());
    } else {
        out.push_str(root_lower);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_constructor_uses_documented_defaults() {
        let s = TextStyle::plain(14.0, Color::rgb(10, 20, 30));
        assert_eq!(s.font_size, 14.0);
        assert_eq!(s.color, Color::rgb(10, 20, 30));
        assert_eq!(s.font_family, "");
        assert_eq!(s.weight, FontWeight::Regular);
        assert_eq!(s.style, FontStyle::Normal);
        assert_eq!(s.align, TextAlign::Start);
        assert_eq!(s.direction, LayoutDirection::Auto);
        assert_eq!(s.decoration, TextDecoration::None);
        assert_eq!(s.letter_spacing, 0.0);
        assert_eq!(s.word_spacing, 0.0);
    }

    #[test]
    fn text_transform_none_is_borrowed_identity() {
        let out = TextTransform::None.apply("Hello");
        assert!(matches!(out, Cow::Borrowed("Hello")));
    }

    #[test]
    fn text_transform_default_is_none() {
        assert_eq!(TextTransform::default(), TextTransform::None);
    }

    #[test]
    fn text_transform_lowercase_and_uppercase() {
        assert_eq!(TextTransform::Uppercase.apply("Hello World"), "HELLO WORLD");
        assert_eq!(TextTransform::Lowercase.apply("Hello World"), "hello world");
    }

    #[test]
    fn text_transform_capitalize_first_cased_letter_per_word() {
        assert_eq!(
            TextTransform::Capitalize.apply("hello world"),
            "Hello World"
        );
        // "rest lower" — subsequent letters are lowered even mid-word.
        assert_eq!(TextTransform::Capitalize.apply("iPHONE xR"), "Iphone Xr");
        // Leading non-cased grapheme: the capital lands on the first CASED
        // letter (UAX #29 keeps a leading apostrophe as its own segment).
        assert_eq!(
            TextTransform::Capitalize.apply("'tis a test"),
            "'Tis A Test"
        );
        // Intra-word apostrophe does not split the word.
        assert_eq!(TextTransform::Capitalize.apply("don't stop"), "Don't Stop");
    }

    #[test]
    fn text_transform_eszett_uppercase_documents_behavior() {
        // DOCUMENTED behavior (Rust's full Unicode `str::to_uppercase`):
        // German lowercase ß has no single uppercase codepoint on this
        // Unicode version, so it EXPANDS to "SS". The display string is
        // therefore one grapheme longer than the model string — this is why
        // the widget maps caret/selection between model and display rather
        // than assuming a 1:1 length correspondence.
        assert_eq!(TextTransform::Uppercase.apply("straße"), "STRASSE");
        // Capitalize only touches the first cased letter, so ß stays lower.
        assert_eq!(TextTransform::Capitalize.apply("straße"), "Straße");
    }

    #[test]
    fn text_decoration_distinct_variants() {
        assert_ne!(TextDecoration::None, TextDecoration::Underline);
        assert_ne!(TextDecoration::Underline, TextDecoration::Strikethrough);
    }
}
