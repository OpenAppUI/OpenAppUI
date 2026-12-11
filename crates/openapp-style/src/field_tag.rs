//! [`StyleField`] + [`classify`] — the Style field-tag classification
//! table. The [`FieldTag`] enum itself is re-exported from
//! [`openapp_signals`] (see "Layering" below).
//!
//! Every [`crate::Style`] field is
//! tagged either [`FieldTag::LayoutAffecting`] or [`FieldTag::PaintOnly`].
//!
//! This table is a **compile-time exhaustiveness / documentation aid** —
//! it is NOT consulted by the live dirty-bit path. The runtime dirty-bit
//! decision in `openapp-widget` derives the
//! [`FieldTag`] for a signal edge from the *lifecycle context that read
//! the signal*: a read inside `paint()` registers the edge as
//! [`FieldTag::PaintOnly`], a read inside `layout()` registers it as
//! [`FieldTag::LayoutAffecting`]. Those `(WidgetId, SignalKey, FieldTag)`
//! edges (subscribed in `openapp-signals`) are what decide whether a
//! later write sets `paint_dirty` only or `paint_dirty + layout_dirty +
//! accessibility_dirty`. [`classify`] / [`StyleField`] encode the
//! intended classification per style field for the exhaustiveness gate.
//! The dirty-bit path never calls [`classify`]; the one style resolver does:
//! its LAYOUT read mode subscribes a widget's
//! declared [`FieldTag::LayoutAffecting`] fields and only peeks its
//! [`FieldTag::PaintOnly`] ones, so a colour write never re-measures.
//!
//! # Layering
//!
//! The [`FieldTag`] enum **lives in `openapp-signals`** — the
//! widget-side subscription index in `openapp-signals` keys on
//! `(WidgetId, SignalKey, FieldTag)`, and the natural
//! crate-graph direction is `openapp-widget → openapp-signals`. Putting
//! `FieldTag` in `openapp-signals` keeps the dirty-bit vocabulary at the
//! reactive-runtime layer (where it semantically belongs — `FieldTag`
//! answers "which dirty bits does this edge flip?", not "what style
//! property does this represent?"). The runtime assigns that tag from the
//! lifecycle context that read the signal, not from this table.
//!
//! `openapp-style` continues to re-export [`FieldTag`] so existing call
//! sites of the form `openapp_style::FieldTag::PaintOnly` keep
//! compiling unchanged. The [`StyleField`] enum + [`classify`] mapping
//! table stay here because they are genuinely style-domain — they map
//! every `Style::*` field to its `FieldTag`.
//!
//! # Compile-time exhaustiveness
//!
//! [`StyleField`] is **not** `#[non_exhaustive]`. The [`classify`]
//! function uses an exhaustive `match` over [`StyleField`], so adding a
//! field to [`crate::Style`] forces:
//!
//! 1. Adding a [`StyleField`] variant (or [`crate::Style`] no longer maps
//!    to a discriminant);
//! 2. Adding a [`classify`] match arm (or the build fails with
//!    "non-exhaustive patterns");
//! 3. Updating `tests/field_tag_exhaustive.rs` to cover the new variant.
//!
//! Items 1+2 are compiler-checked. Item 3 is a runtime test that
//! iterates a literal array of every variant. Together they keep the
//! style field tag classification table exhaustive (compile-time).

// Re-export FieldTag from openapp-signals (its canonical home post-P3.6
// / SA78). External callers may continue to write
// `openapp_style::FieldTag` — the path resolves through this re-export
// to the same type defined in `openapp_signals::field_tag`.
pub use openapp_signals::FieldTag;

/// Discriminant enum mirroring every [`crate::Style`] field.
///
/// **Not `#[non_exhaustive]`** — the whole point is that adding a new
/// field to [`crate::Style`] requires adding a [`StyleField`] variant
/// AND a [`classify`] arm; absent any one, the build fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StyleField {
    /// Mirrors `Style::color`.
    Color,
    /// Mirrors `Style::background`.
    Background,
    /// Mirrors `Style::font_family`.
    FontFamily,
    /// Mirrors `Style::font_size`.
    FontSize,
    /// Mirrors `Style::font_weight`.
    FontWeight,
    /// Mirrors `Style::font_style`.
    FontStyle,
    /// Mirrors `Style::text_align`.
    TextAlign,
    /// Mirrors `Style::line_height`.
    LineHeight,
    /// Mirrors `Style::letter_spacing`.
    LetterSpacing,
    /// Mirrors `Style::word_spacing`.
    WordSpacing,
    /// Mirrors `Style::text_decoration`.
    TextDecoration,
    /// Mirrors `Style::text_transform`.
    TextTransform,
    /// Mirrors `Style::text_kind` — chrome vs model text.
    TextKind,
    /// Mirrors `Style::padding`.
    Padding,
    /// Mirrors `Style::border`.
    Border,
    /// Mirrors `Style::corner_radius`.
    CornerRadius,
    /// Mirrors `Style::shadow`.
    Shadow,
    /// Mirrors `Style::outline`.
    Outline,
    /// Mirrors `Style::wash` — the state layer laid over the fill.
    Wash,
    /// Mirrors `Style::opacity`.
    Opacity,
    /// Mirrors `Style::backdrop_material`.
    BackdropMaterial,
    /// Mirrors `Style::composition_isolation`.
    CompositionIsolation,
}

/// Classify a [`StyleField`] as [`FieldTag::LayoutAffecting`] or
/// [`FieldTag::PaintOnly`].
///
/// The match is exhaustive — adding a [`StyleField`] variant without a
/// matching arm fails the build.
///
/// The live dirty-bit path does NOT call this function — at runtime the
/// [`FieldTag`] for a signal edge is derived from the lifecycle method that
/// read the signal (see the module docs). Its one production caller is the
/// style resolver's layout read mode, which decides per declared field
/// whether a measure subscribes to it.
pub fn classify(field: StyleField) -> FieldTag {
    use FieldTag::{LayoutAffecting, PaintOnly};
    use StyleField as F;
    match field {
        F::BackdropMaterial | F::CompositionIsolation => PaintOnly,
        // ---- Inherited (text) ----
        F::Color => PaintOnly,
        F::Background => PaintOnly,
        F::FontFamily => LayoutAffecting,
        F::FontSize => LayoutAffecting,
        // ARCH §12.3 doesn't enumerate font_weight/font_style; classified
        // as LayoutAffecting because Skia Paragraph re-shapes glyph
        // advance on weight change, which can change line-break
        // positions. See impl-doc Decisions.
        F::FontWeight => LayoutAffecting,
        F::FontStyle => LayoutAffecting,
        F::TextAlign => LayoutAffecting,
        F::LineHeight => LayoutAffecting,
        // Card 1b typography spacing + display transform. letter/word
        // spacing change glyph advances → line-break positions
        // (LayoutAffecting). text_transform changes the DISPLAY string's
        // glyphs (upper/lowercase widths differ) → also LayoutAffecting.
        F::LetterSpacing => LayoutAffecting,
        F::WordSpacing => LayoutAffecting,
        // Underline / strikethrough are drawn decorations — they do not
        // alter glyph advances or line breaks. Paint only.
        F::TextDecoration => PaintOnly,
        F::TextTransform => LayoutAffecting,
        // The text classification decides whether a text takes its
        // ancestors' chrome transform — a different display string, so
        // different glyphs (w6-05b2-i).
        F::TextKind => LayoutAffecting,
        // ---- Box model ----
        F::Padding => LayoutAffecting,
        F::Border => LayoutAffecting,
        // corner_radius is visual only; size unchanged.
        F::CornerRadius => PaintOnly,
        // ---- Effects ----
        F::Shadow => PaintOnly,
        // The ring sits OUTSIDE the box and never enters measure / layout.
        F::Outline => PaintOnly,
        // The state layer recolours the surface it is laid on; it reserves no
        // space and shifts no glyph, so writing it repaints and never
        // re-measures (card `w3-13`).
        F::Wash => PaintOnly,
        F::Opacity => PaintOnly,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_returns_layout_affecting_for_padding() {
        assert_eq!(classify(StyleField::Padding), FieldTag::LayoutAffecting);
    }

    #[test]
    fn classify_returns_paint_only_for_color() {
        assert_eq!(classify(StyleField::Color), FieldTag::PaintOnly);
    }

    #[test]
    fn classify_returns_paint_only_for_corner_radius() {
        assert_eq!(classify(StyleField::CornerRadius), FieldTag::PaintOnly);
    }
}
