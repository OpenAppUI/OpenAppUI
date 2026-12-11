//! [`Style`] — the typed style overlay where every field is `Option<T>`.
//! Plus the inline typography enums [`FontWeight`], [`FontStyle`],
//! [`TextAlign`] (which live here to break dep cycles with `openapp-text`),
//! and [`CursorIcon`], which is re-exported from the zero-dependency
//! `openapp-geo` leaf so the style and platform layers share one canonical
//! cursor-shape type.
//!
//! # FIELD-TAG INVARIANT
//!
//! Every field declared on [`Style`] below must have:
//!
//! 1. A matching variant in [`crate::StyleField`] (`field_tag.rs`); AND
//! 2. A matching arm in [`crate::field_tag::classify`] tagging it
//!    [`crate::FieldTag::LayoutAffecting`] or [`crate::FieldTag::PaintOnly`].
//!
//! Adding a `Style` field without (1) and (2) fails the build via the
//! exhaustive `match` in `classify` and the pinning `match` in
//! `tests/field_tag_exhaustive.rs`. This is a compile-time exhaustiveness
//! gate; the live dirty-bit path does not consult `classify` (it derives
//! the tag from the lifecycle context that read the signal).

#[cfg(doc)]
use crate::{Background, Border, Outline, ShadowStyle};

macro_rules! declare_style {
    (context { $(#[$outer:meta])* }
     fields { $(($field:ident: $decl:ty => $computed:ty;
         tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
         read $read:ident; painted $painted:ident;
         style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
     computed_companions $companions:tt props_only $props_only:tt) => {
        $(#[$outer])*
        #[derive(Clone, Debug, Default)]
        #[non_exhaustive]
        pub struct Style {
            $($($style_docs)* pub $field: Option<$decl>,)*
        }
    };
}

crate::style_fields::with_style_fields!(declare_style;
/// A style overlay. Every field is `Option<T>`: `None` means "inherit
/// from the parent" for inherited fields, or "use the cascade-reset
/// default" for reset fields. See [`crate::cascade()`] for the resolver
/// and the module docs for the inherited-vs-reset split.
///
/// As a widget STATE SLOT ([`crate::StyleSlots`]) a `Style` overlays the stock
/// slot of that state PER FIELD: its `Some` fields win, its `None` fields keep
/// the stock values ([`crate::resolve_style_slots`]). A field's explicit none
/// (`Paint::TRANSPARENT`, [`Border::NONE`], [`ShadowStyle::NONE`], [`Outline::NONE`],
/// `Insets::ZERO`, `0.0` radius, opacity `1.0`, …) removes a stock value;
/// `Style::default()` sets nothing.
///
/// Construct from [`Style::default`] and one `with_*` setter per declared
/// field; the fields stay public for reading:
///
/// ```
/// use openapp_style::{ColorRole, Style};
/// let s = Style::default().with_color(ColorRole::Primary).with_opacity(0.5);
/// assert!(s.color.is_some() && s.font_size.is_none());
/// ```
///
/// `Style` is `#[non_exhaustive]` (API policy P1): a field added to the
/// vocabulary breaks no caller, because no caller writes a struct literal.
/// To gate the field-tag exhaustiveness invariant when adding fields, see
/// the FIELD-TAG INVARIANT in this module's docs; a new field also gets its
/// `with_*` setter below.
);

/// One chainable setter per declared field: each DECLARES the field
/// (`Some(value)`). A field left unset stays `None`.
impl Style {
    /// Declares [`Self::color`], the inherited foreground ink.
    pub fn with_color(mut self, color: impl Into<crate::ThemeColor>) -> Self {
        self.color = Some(color.into());
        self
    }
    /// Declares [`Self::background`].
    pub fn with_background(mut self, background: impl Into<crate::Background>) -> Self {
        self.background = Some(background.into());
        self
    }
    /// Declares [`Self::font_family`].
    pub fn with_font_family(mut self, font_family: impl Into<String>) -> Self {
        self.font_family = Some(font_family.into());
        self
    }
    /// Declares [`Self::font_size`] (logical pixels or a type step).
    pub fn with_font_size(mut self, font_size: impl Into<crate::FontSize>) -> Self {
        self.font_size = Some(font_size.into());
        self
    }
    /// Declares [`Self::font_weight`].
    pub fn with_font_weight(mut self, font_weight: impl Into<crate::FontWeight>) -> Self {
        self.font_weight = Some(font_weight.into());
        self
    }
    /// Declares [`Self::font_style`].
    pub fn with_font_style(mut self, font_style: impl Into<crate::FontStyle>) -> Self {
        self.font_style = Some(font_style.into());
        self
    }
    /// Declares [`Self::text_align`].
    pub fn with_text_align(mut self, text_align: impl Into<crate::TextAlign>) -> Self {
        self.text_align = Some(text_align.into());
        self
    }
    /// Declares [`Self::line_height`].
    pub fn with_line_height(mut self, line_height: f32) -> Self {
        self.line_height = Some(line_height);
        self
    }
    /// Declares [`Self::letter_spacing`].
    pub fn with_letter_spacing(mut self, letter_spacing: f32) -> Self {
        self.letter_spacing = Some(letter_spacing);
        self
    }
    /// Declares [`Self::word_spacing`].
    pub fn with_word_spacing(mut self, word_spacing: f32) -> Self {
        self.word_spacing = Some(word_spacing);
        self
    }
    /// Declares [`Self::text_decoration`].
    pub fn with_text_decoration(
        mut self,
        text_decoration: impl Into<crate::TextDecoration>,
    ) -> Self {
        self.text_decoration = Some(text_decoration.into());
        self
    }
    /// Declares [`Self::text_transform`].
    pub fn with_text_transform(mut self, text_transform: impl Into<crate::TextTransform>) -> Self {
        self.text_transform = Some(text_transform.into());
        self
    }
    /// Declares [`Self::text_kind`].
    pub fn with_text_kind(mut self, text_kind: impl Into<openapp_paint::TextKind>) -> Self {
        self.text_kind = Some(text_kind.into());
        self
    }
    /// Declares [`Self::padding`].
    pub fn with_padding(mut self, padding: impl Into<crate::SpacingInsets>) -> Self {
        self.padding = Some(padding.into());
        self
    }
    /// Declares [`Self::border`].
    pub fn with_border(mut self, border: impl Into<crate::Border>) -> Self {
        self.border = Some(border.into());
        self
    }
    /// Declares [`Self::corner_radius`].
    pub fn with_corner_radius(mut self, corner_radius: impl Into<crate::Radius>) -> Self {
        self.corner_radius = Some(corner_radius.into());
        self
    }
    /// Declares [`Self::shadow`].
    pub fn with_shadow(mut self, shadow: impl Into<crate::ShadowStyle>) -> Self {
        self.shadow = Some(shadow.into());
        self
    }
    /// Declares [`Self::outline`].
    pub fn with_outline(mut self, outline: impl Into<crate::Outline>) -> Self {
        self.outline = Some(outline.into());
        self
    }
    /// Declares [`Self::wash`], the state layer laid over the fill.
    pub fn with_wash(mut self, wash: impl Into<crate::ThemeColor>) -> Self {
        self.wash = Some(wash.into());
        self
    }
    /// Declares [`Self::opacity`].
    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = Some(opacity);
        self
    }

    /// Declare a compositor backdrop material; `NONE` removes a prior declaration.
    pub fn with_backdrop_material(mut self, value: crate::BackdropMaterial) -> Self {
        self.backdrop_material = Some(value);
        self
    }

    /// Declare whether this element starts a transparent composition scope.
    pub fn with_composition_isolation(mut self, value: crate::CompositionIsolation) -> Self {
        self.composition_isolation = Some(value);
        self
    }
}

macro_rules! style_partial_eq {
    (context { $left:expr, $right:expr }
     fields {
         ($first:ident: $first_decl:ty => $first_computed:ty;
          tag $first_tag:ident; cascade $first_cascade:tt; resolve $first_resolve:ident;
          read $first_read:ident; painted $first_painted:ident;
          style_docs [$($first_style_docs:tt)*]; props_docs [$($first_props_docs:tt)*])
         $(($field:ident: $decl:ty => $computed:ty;
            tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
            read $read:ident; painted $painted:ident;
            style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))*
     }
     computed_companions $companions:tt props_only $props_only:tt) => {{
        // No rest pattern: a storage field cannot silently escape equality.
        let Style { $first, $($field,)* } = $left;
        *$first == ($right).$first $(&& *$field == ($right).$field)*
    }};
}

/// Ordinary `PartialEq` for [`Style`] — the value-equality cut point.
///
/// Every field compares with `==`. The one field that cannot be compared
/// exhaustively — `background`, which may hold a [`Paint`](openapp_paint::Paint) whose `Image`
/// variant is not value-comparable — owns that problem inside
/// [`Background`]'s own conservative `PartialEq`, so this body no longer has
/// to know about it.
///
/// The shared schema generates an exhaustive comparison, distinct from
/// [`openapp_geo::MemoEq`]'s NaN-reflexive policy.
///
/// The body DESTRUCTURES `self` with NO `..` rest pattern on purpose: a future
/// `Style` field becomes a compile error in this `eq` body rather than silently
/// dropping out of the comparison — the same exhaustiveness discipline the
/// FIELD-TAG INVARIANT imposes via `field_tag::classify` and
/// `tests/field_tag_exhaustive.rs`.
impl PartialEq for Style {
    fn eq(&self, other: &Self) -> bool {
        crate::style_fields::with_style_fields!(style_partial_eq; self, other)
    }
}

/// The platform's default UI face — the stock value of [`Style::font_family`]
/// and the cascade root's family. As a state-slot or property value it is the
/// explicit "stock family" (there is no separate inherit value).
pub const SYSTEM_UI_FAMILY: &str = "system-ui";

/// **The platform's default monospace UI face** (Menlo on macOS,
/// Consolas on Windows; the font collection aliases it) — the stock value of
/// the theme's [`crate::Theme::code_font_family`], the family code is shaped in.
pub const SYSTEM_MONOSPACE_FAMILY: &str = "monospace-ui";

/// Logical font weight. Distinct from the OS-level numeric weight; the
/// text engine maps these to the closest installed weight.
///
/// Defined here (not in `openapp-text`) per Staff Adjudication 7 Q33 to
/// break the `openapp-text → openapp-style → openapp-text` dep cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[derive(Default)]
pub enum FontWeight {
    /// Thin / 100.
    Thin,
    /// Extra-light / 200.
    ExtraLight,
    /// Light / 300.
    Light,
    /// Regular / 400. The default.
    #[default]
    Regular,
    /// Medium / 500.
    Medium,
    /// Semi-bold / 600.
    SemiBold,
    /// Bold / 700.
    Bold,
    /// Extra-bold / 800.
    ExtraBold,
    /// Black / 900.
    Black,
}

impl FontWeight {
    /// The CSS numeric weight value (`100`–`900`; `Regular` = 400, `Bold` = 700).
    ///
    /// This is the canonical integer encoding paint-cache keys use
    /// (`openapp_paint::PaintCacheKey::with_typography`), which cannot name this
    /// enum directly without a `paint → style` dependency cycle (Q33). Defined
    /// here so every consumer shares one mapping instead of copying the table.
    pub const fn centiweight(self) -> u16 {
        match self {
            FontWeight::Thin => 100,
            FontWeight::ExtraLight => 200,
            FontWeight::Light => 300,
            FontWeight::Regular => 400,
            FontWeight::Medium => 500,
            FontWeight::SemiBold => 600,
            FontWeight::Bold => 700,
            FontWeight::ExtraBold => 800,
            FontWeight::Black => 900,
        }
    }
}

/// Italic vs upright. Oblique is treated the same as `Italic` (the text
/// engine's font fallback doesn't distinguish).
///
/// Defined here per Q33.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[derive(Default)]
pub enum FontStyle {
    /// Upright / non-italic.
    #[default]
    Normal,
    /// Italic (or oblique).
    Italic,
}

impl FontStyle {
    /// The style discriminant paint-cache keys use: `0` = `Normal`, `1` = `Italic`.
    /// Kept beside [`FontWeight::centiweight`] as the one canonical encoding.
    pub const fn discriminant(self) -> u8 {
        match self {
            FontStyle::Normal => 0,
            FontStyle::Italic => 1,
        }
    }
}

/// Horizontal text alignment within the widget's content rect.
///
/// Defined here per Q33.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[derive(Default)]
#[repr(u8)]
pub enum TextAlign {
    /// Align to the start edge (left in LTR, right in RTL).
    #[default]
    Start = 0,
    /// Center the text within the content rect.
    Center = 1,
    /// Align to the end edge (right in LTR, left in RTL).
    End = 2,
    /// Justify lines to span the content width (last line aligned to
    /// start).
    Justify = 3,
}

impl TextAlign {
    /// The one-byte projection a paragraph / measure cache key stores — the
    /// same single-source rule as [`TextDecoration::cache_discriminant`]:
    /// explicit variant values, `Start` = `0`.
    pub const fn cache_discriminant(self) -> u8 {
        self as u8
    }
}

/// Text decoration — `None` / `Underline` / `Strikethrough`.
///
/// This is the ONE `TextDecoration` in the workspace: the value the
/// [`cascade`](crate::cascade) inherits and `Styled::text_decoration` sets, and
/// also the shaping input `openapp_text::TextStyle::decoration` (which
/// re-exports it). It is defined here, beside [`FontWeight`] / [`FontStyle`] /
/// [`TextAlign`], because `openapp-text` depends on `openapp-style`, not the
/// other way round — so a widget hands the resolved value to the shaper as-is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[repr(u8)]
pub enum TextDecoration {
    /// No decoration (the cascade-reset default).
    None = 0,
    /// Underline below the baseline.
    Underline = 1,
    /// Strikethrough through the x-height.
    Strikethrough = 2,
}

impl TextDecoration {
    /// The one-byte projection every paragraph / measure cache key stores.
    ///
    /// The ONLY place the variant → byte map lives: the discriminants are
    /// explicit on the variants, so a new variant must pick a value and the
    /// compiler rejects a duplicate. `None` is `0`, the identity every key's
    /// fast path relies on. Keys hold a `u8` (not the enum) because
    /// `openapp-paint`'s `PaintCacheKey` sits below this crate.
    pub const fn cache_discriminant(self) -> u8 {
        self as u8
    }
}

/// Case transform applied to the **display** string of a text surface — the
/// CSS `text-transform` analogue.
///
/// This is a **display-only** primitive: an editable widget transforms the
/// glyphs the user sees while the underlying model value is untouched (the
/// same discipline as password masking). Caret / selection / hit-test / IME
/// all map between the model string and the transformed display string.
///
/// This is the ONE `TextTransform` in the workspace: the value the
/// [`cascade`](crate::cascade) inherits, `Styled::text_transform` sets, and the
/// text widgets read. It is defined here because `openapp-text` depends on
/// `openapp-style`, not the other way round. The grapheme-aware transformation
/// needs the text engine's word segmentation, so `apply` is provided by
/// `openapp_text::TextTransformExt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
#[repr(u8)]
pub enum TextTransform {
    /// No transform — the display string equals the model string verbatim
    /// (the default and the cascade-reset value; zero-allocation identity).
    #[default]
    None = 0,
    /// Every cased letter mapped to uppercase (full Unicode case mapping —
    /// e.g. German `ß` expands to `SS`).
    Uppercase = 1,
    /// Every cased letter mapped to lowercase (full Unicode case mapping).
    Lowercase = 2,
    /// The **first cased letter of each word** mapped to uppercase and the
    /// remainder of the word to lowercase. Word boundaries follow the Unicode
    /// text-segmentation algorithm (UAX #29 word boundaries), so an intra-word
    /// apostrophe (`don't`) does not split a word, while spaces and punctuation
    /// do.
    Capitalize = 3,
}

impl TextTransform {
    /// The one-byte projection a paragraph / measure cache key stores — the
    /// same single-source rule as [`TextDecoration::cache_discriminant`]:
    /// explicit variant values, `None` = `0` (the identity fast path).
    pub const fn cache_discriminant(self) -> u8 {
        self as u8
    }
}

/// Canonical cursor-icon vocabulary, re-exported from `openapp-geo`.
///
/// Explicit cursor declarations live in `openapp-widget::StyleProps`;
/// cursor resolution is independent of the visual style cascade.
pub use openapp_geo::CursorIcon;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_default_is_all_none() {
        let s = Style::default();
        assert!(s.color.is_none());
        assert!(s.background.is_none());
        assert!(s.font_family.is_none());
        assert!(s.font_size.is_none());
        assert!(s.font_weight.is_none());
        assert!(s.padding.is_none());
        assert!(s.opacity.is_none());
    }

    /// The four inherited typography overlays default INERT
    /// (`None`) on a fresh `Style`, so a default widget's `Style` is
    /// unaffected by them (the pixel goldens do
    /// not move).
    #[test]
    fn style_default_new_typography_fields_are_none() {
        let s = Style::default();
        assert!(s.letter_spacing.is_none());
        assert!(s.word_spacing.is_none());
        assert!(s.text_decoration.is_none());
        assert!(s.text_transform.is_none());
    }

    /// The cache-key projections: distinct per variant, `None` = `0` (every
    /// key's identity fast path), and the decoration bytes are the ones
    /// `PaintCacheKey::with_text_shaping` documents (1 = Underline,
    /// 2 = Strikethrough).
    #[test]
    fn cache_discriminants_are_distinct_and_none_is_zero() {
        use std::collections::BTreeSet;
        let deco = [
            TextDecoration::None,
            TextDecoration::Underline,
            TextDecoration::Strikethrough,
        ];
        let tf = [
            TextTransform::None,
            TextTransform::Uppercase,
            TextTransform::Lowercase,
            TextTransform::Capitalize,
        ];
        let d: BTreeSet<u8> = deco.iter().map(|v| v.cache_discriminant()).collect();
        let t: BTreeSet<u8> = tf.iter().map(|v| v.cache_discriminant()).collect();
        assert_eq!((d.len(), t.len()), (deco.len(), tf.len()));
        assert_eq!(TextDecoration::None.cache_discriminant(), 0);
        assert_eq!(TextTransform::None.cache_discriminant(), 0);
        assert_eq!(TextDecoration::Underline.cache_discriminant(), 1);
        assert_eq!(TextDecoration::Strikethrough.cache_discriminant(), 2);
    }

    #[test]
    fn text_decoration_default_variant_is_distinct() {
        assert_ne!(TextDecoration::None, TextDecoration::Underline);
        assert_ne!(TextDecoration::Underline, TextDecoration::Strikethrough);
    }

    #[test]
    fn text_transform_default_is_none() {
        assert_eq!(TextTransform::default(), TextTransform::None);
    }

    #[test]
    fn font_weight_default_is_regular() {
        assert_eq!(FontWeight::default(), FontWeight::Regular);
    }

    #[test]
    fn font_style_default_is_normal() {
        assert_eq!(FontStyle::default(), FontStyle::Normal);
    }

    #[test]
    fn text_align_default_is_start() {
        assert_eq!(TextAlign::default(), TextAlign::Start);
    }

    #[test]
    fn cursor_icon_default_is_default() {
        assert_eq!(CursorIcon::default(), CursorIcon::Default);
    }
}
