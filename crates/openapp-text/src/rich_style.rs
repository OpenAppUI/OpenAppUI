//! [`RichStyle`] — the framework-default run-style payload.
//!
//! [`RichStyle`] is the style the shipped rich-text widgets
//! (`openapp::RichTextField` / `openapp::RichTextArea`), the HTML-paste
//! normalizer ([`normalize_html`](fn@crate::normalize_html)), and the
//! bold/italic/underline/color keyboard shortcuts target out of the box, so an
//! app gets rich text without first authoring its own `Style` type. Apps may
//! still bring a custom `Style`/model and supply a `RichStyle -> M::Style` map
//! — nothing in [`StyledTextModel`](crate::styled_model::StyledTextModel) or
//! the widgets forces [`RichStyle`].
//!
//! # Attributes
//!
//! Character formatting: bold, italic, underline, strikethrough, text color,
//! link, highlight, shading, superscript, subscript, font family, font size,
//! authored language roles and kerning. `None`/`false` means INHERIT the
//! widget base style: `font_family: None` and `font_size: None` use the base
//! family/size, and a run-level `font_size` only OVERRIDES the base. An app
//! that never sets an attribute shapes exactly as the base style does.
//!
//! # Named defaults and explicit direct attributes
//!
//! `named_style` carries immutable named character defaults. A `direct` field
//! bit makes a value explicit even when it is neutral: `bold: false` with the
//! Bold bit suppresses inherited bold; an optional attribute set to `None`
//! with its bit returns to the editor base. Clearing direct formatting keeps
//! the binding; removing the binding keeps direct attributes. Default/plain
//! have no binding and no direct bits, so their inherited rendering is
//! unchanged.
//!
//! # `Clone + PartialEq`, not `Eq`
//!
//! A styled text model's `type Style` must be `Clone + PartialEq`: adjacent
//! runs whose styles compare equal are coalesced, so
//! [`StyledString`](crate::styled_string::StyledString) compares two
//! [`RichStyle`] values with `==` after every styled edit. `font_size:
//! Option<f32>` makes [`RichStyle`] float-bearing, so it does not implement
//! [`Eq`]; its [`openapp_geo::MemoEq`] declaration is the float-aware one,
//! like [`TextStyle`](crate::TextStyle)'s.

use crate::{CharacterStyleBinding, RunStyleField, RunStyleFields};
use openapp_paint::Color;

/// The framework-default run-style payload.
///
/// Carries the character formatting attributes listed in the module docs. A
/// neutral field with no explicit `direct` bit inherits the named defaults or
/// the widget base style: `font_family: None` uses the base family,
/// `font_size: None` uses the base size.
///
/// Apps may bring a custom `Style` type instead and map
/// `RichStyle -> M::Style`; this is the default the shipped widgets +
/// normalizer + bold/italic shortcuts target.
///
/// # Equality + merging
///
/// `PartialEq` over every field makes "same style" decidable exactly as the
/// run-merge contract requires — two adjacent runs merge iff their
/// [`RichStyle`] values are equal. Two runs that differ only in `link`,
/// `highlight`, `font_family`, or `font_size` do NOT merge (every field
/// participates in `PartialEq`). [`Default`] (all-`false`/`None`) is the
/// neutral style for plain typed text and the boundary-insertion fallback.
///
/// `Eq` is intentionally NOT derived: `font_size: Option<f32>` makes this a
/// float-bearing type (`f32: !Eq`). A styled model's `Style` bound only
/// requires `Clone + PartialEq + 'static`, all satisfied. `Copy` is likewise not
/// derived — `link`/`font_family` are owned `Option<String>`s, so
/// [`RichStyle`] is `Clone`, not `Copy`.
///
/// # Input hardening
///
/// The fields are plain public data. A caller CAN construct a
/// `font_size: Some(-3.0)` or `Some(NaN)`; the shaper treats any non-finite
/// or `<= 0.0` `font_size` as "inherit the base size" (see
/// `resolved_over_base_to_skia` in `layout.rs`), so a hand-built garbage size
/// degrades to the base rather than corrupting layout. The mutating public
/// APIs (`RichDocAreaHandle::set_run_font_size` and friends) reject
/// non-finite/`<= 0.0` sizes at the door so a garbage value is never STORED —
/// this struct-level guard is the defense-in-depth backstop.
///
/// `superscript` and `subscript` are mutually exclusive on APPLY (the model op
/// that sets one clears the other). If a hand-built value carries BOTH, the
/// shaper resolves `superscript` as the winner (documented on
/// [`RichStyle::resolve`](crate::ShapedRunStyle::resolve)).
#[derive(Clone, PartialEq, Debug, Default)]
#[non_exhaustive]
pub struct RichStyle {
    /// Immutable named defaults; direct attributes layer over this binding.
    pub named_style: Option<CharacterStyleBinding>,
    /// Immutable source character-default context on a portable fragment.
    /// None follows its paragraph/document context. This retains origin and
    /// omission policy without materializing direct run formatting; it is not
    /// another mutable style bank or authored character property.
    pub default_context: Option<crate::DocParagraphDefaultsBinding>,
    /// Explicit direct intent, including neutral values which suppress inheritance.
    pub direct: RunStyleFields,
    /// Bold weight (default `false` inherits; an explicit Bold bit forces regular).
    pub bold: bool,
    /// Italic slant (default `false`).
    pub italic: bool,
    /// Underline decoration (default `false`).
    pub underline: bool,
    /// Strikethrough decoration (default `false`).
    pub strikethrough: bool,
    /// Text (foreground) color. `None` = inherit the widget base color (the
    /// cascade root); `Some(c)` overrides it for this run.
    pub color: Option<Color>,
    /// Hyperlink target for this run. `None` = not a link; `Some(target)` =
    /// a link whose target is `target`. Two runs with different link targets
    /// do NOT merge.
    pub link: Option<String>,
    /// Highlight (background wash) color for this run. `None` = no highlight;
    /// `Some(c)` paints `c` behind the run's glyphs. Resolves to
    /// [`ResolvedRunStyle::background`](crate::ResolvedRunStyle).
    pub highlight: Option<Color>,
    /// Independently inherited native text shading. Highlight resolves above
    /// it only after both channels cascade; clearing highlight reveals this
    /// retained source, including pattern and both authored/automatic colors.
    pub shading: Option<openapp_paint::Shading>,
    /// Superscript: shape smaller and raise above the baseline (default
    /// `false`). Mutually exclusive with [`Self::subscript`] on apply; wins if
    /// both are set. Resolves to
    /// [`ScriptPosition::Superscript`](crate::ScriptPosition).
    pub superscript: bool,
    /// Subscript: shape smaller and drop below the baseline (default `false`).
    /// Mutually exclusive with [`Self::superscript`] on apply. Resolves to
    /// [`ScriptPosition::Subscript`](crate::ScriptPosition).
    pub subscript: bool,
    /// Font family OVERRIDE for this run. `None` = inherit the widget base
    /// family; `Some(name)` shapes this run in `name`. An empty string is
    /// treated as "inherit" by the shaper.
    pub font_family: Option<String>,
    /// Font size OVERRIDE for this run, in logical px. `None` = inherit the
    /// widget/paragraph base size (the base remains the size super/subscript
    /// scaling is measured against); `Some(px)` overrides it. Non-finite or
    /// `<= 0.0` values degrade to the base at shape time (see the type docs).
    pub font_size: Option<f32>,
    /// Authored language roles, independent of the app interface locale.
    pub languages: crate::AuthoredLanguages,
    /// Pair kerning request; None inherits native or named defaults.
    pub kerning: Option<crate::KerningPolicy>,
}

impl RichStyle {
    /// This value with [`Self::named_style`] set to `named_style`.
    #[must_use]
    pub fn with_named_style(mut self, named_style: Option<CharacterStyleBinding>) -> Self {
        self.named_style = named_style;
        self
    }

    /// This value with [`Self::default_context`] set to `default_context`.
    #[must_use]
    pub fn with_default_context(
        mut self,
        default_context: Option<crate::DocParagraphDefaultsBinding>,
    ) -> Self {
        self.default_context = default_context;
        self
    }

    /// This value with [`Self::direct`] set to `direct`.
    #[must_use]
    pub fn with_direct(mut self, direct: RunStyleFields) -> Self {
        self.direct = direct;
        self
    }

    /// This value with [`Self::bold`] set to `bold`.
    #[must_use]
    pub fn with_bold(mut self, bold: bool) -> Self {
        self.bold = bold;
        self
    }

    /// This value with [`Self::italic`] set to `italic`.
    #[must_use]
    pub fn with_italic(mut self, italic: bool) -> Self {
        self.italic = italic;
        self
    }

    /// This value with [`Self::underline`] set to `underline`.
    #[must_use]
    pub fn with_underline(mut self, underline: bool) -> Self {
        self.underline = underline;
        self
    }

    /// This value with [`Self::strikethrough`] set to `strikethrough`.
    #[must_use]
    pub fn with_strikethrough(mut self, strikethrough: bool) -> Self {
        self.strikethrough = strikethrough;
        self
    }

    /// This value with [`Self::color`] set to `color`.
    #[must_use]
    pub fn with_color(mut self, color: Option<Color>) -> Self {
        self.color = color;
        self
    }

    /// This value with [`Self::link`] set to `link`.
    #[must_use]
    pub fn with_link(mut self, link: Option<String>) -> Self {
        self.link = link;
        self
    }

    /// Retain independent native text shading without changing highlighting.
    #[must_use]
    pub fn with_shading(mut self, shading: Option<openapp_paint::Shading>) -> Self {
        self.shading = shading;
        self
    }
    /// This value with [`Self::highlight`] set to `highlight`.
    #[must_use]
    pub fn with_highlight(mut self, highlight: Option<Color>) -> Self {
        self.highlight = highlight;
        self
    }

    /// This value with [`Self::superscript`] set to `superscript`.
    #[must_use]
    pub fn with_superscript(mut self, superscript: bool) -> Self {
        self.superscript = superscript;
        self
    }

    /// This value with [`Self::subscript`] set to `subscript`.
    #[must_use]
    pub fn with_subscript(mut self, subscript: bool) -> Self {
        self.subscript = subscript;
        self
    }

    /// This value with [`Self::font_family`] set to `font_family`.
    #[must_use]
    pub fn with_font_family(mut self, font_family: Option<String>) -> Self {
        self.font_family = font_family;
        self
    }

    /// This value with [`Self::font_size`] set to `font_size`.
    #[must_use]
    pub fn with_font_size(mut self, font_size: Option<f32>) -> Self {
        self.font_size = font_size;
        self
    }

    /// This value with [`Self::languages`] set to `languages`.
    #[must_use]
    pub fn with_languages(mut self, languages: crate::AuthoredLanguages) -> Self {
        self.languages = languages;
        self
    }

    /// This value with [`Self::kerning`] set to `kerning`.
    #[must_use]
    pub fn with_kerning(mut self, kerning: Option<crate::KerningPolicy>) -> Self {
        self.kerning = kerning;
        self
    }
}

impl RichStyle {
    /// The neutral style for plain typed text — all attributes off, no color
    /// override, not a link. Equivalent to [`RichStyle::default`]; provided
    /// as a `const`-friendly named constructor for the boundary-insertion
    /// fallback and the model's default-run sentinel.
    pub fn plain() -> Self {
        Self {
            named_style: None,
            default_context: None,
            direct: RunStyleFields::EMPTY,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            color: None,
            link: None,
            highlight: None,
            shading: None,
            superscript: false,
            subscript: false,
            font_family: None,
            font_size: None,
            languages: crate::AuthoredLanguages::default(),
            kerning: None,
        }
    }
}

impl RichStyle {
    pub(crate) fn effective(&self) -> Self {
        let base = self
            .default_context
            .as_ref()
            .map_or_else(Self::plain, |context| context.resolved_character());
        let value = self
            .named_style
            .as_ref()
            .map_or(base.clone(), |binding| binding.combine_over(&base));
        self.overlay_on(value)
    }

    pub(crate) fn effective_over(&self, defaults: &Self) -> Self {
        let base = defaults.effective();
        let base = self
            .named_style
            .as_ref()
            .map_or(base.clone(), |binding| binding.combine_over(&base));
        self.overlay_on(base)
    }

    pub(crate) fn overlay_on(&self, mut value: Self) -> Self {
        value.named_style = None;
        value.default_context = None;
        if self.direct.contains(RunStyleField::Bold) || self.bold {
            value.bold = self.bold;
            value.direct.insert(RunStyleField::Bold);
        }
        if self.direct.contains(RunStyleField::Italic) || self.italic {
            value.italic = self.italic;
            value.direct.insert(RunStyleField::Italic);
        }
        if self.direct.contains(RunStyleField::Underline) || self.underline {
            value.underline = self.underline;
            value.direct.insert(RunStyleField::Underline);
        }
        if self.direct.contains(RunStyleField::Strikethrough) || self.strikethrough {
            value.strikethrough = self.strikethrough;
            value.direct.insert(RunStyleField::Strikethrough);
        }
        if self.direct.contains(RunStyleField::Color) || self.color.is_some() {
            value.color = self.color;
            value.direct.insert(RunStyleField::Color);
        }
        if self.direct.contains(RunStyleField::Link) || self.link.is_some() {
            value.link = self.link.clone();
            value.direct.insert(RunStyleField::Link);
        }
        if self.direct.contains(RunStyleField::Shading) || self.shading.is_some() {
            value.shading = self.shading;
            value.direct.insert(RunStyleField::Shading);
        }
        if self.direct.contains(RunStyleField::Highlight) || self.highlight.is_some() {
            value.highlight = self.highlight;
            value.direct.insert(RunStyleField::Highlight);
        }
        if self.direct.contains(RunStyleField::Superscript) || self.superscript {
            value.superscript = self.superscript;
            value.direct.insert(RunStyleField::Superscript);
        }
        if self.direct.contains(RunStyleField::Subscript) || self.subscript {
            value.subscript = self.subscript;
            value.direct.insert(RunStyleField::Subscript);
        }
        if self.direct.contains(RunStyleField::FontFamily) || self.font_family.is_some() {
            value.font_family = self.font_family.clone();
            value.direct.insert(RunStyleField::FontFamily);
        }
        if self.direct.contains(RunStyleField::FontSize) || self.font_size.is_some() {
            value.font_size = self.font_size;
            value.direct.insert(RunStyleField::FontSize);
        }
        for (role, field) in [
            (crate::RunLanguageRole::Primary, RunStyleField::Language),
            (
                crate::RunLanguageRole::EastAsian,
                RunStyleField::EastAsianLanguage,
            ),
            (
                crate::RunLanguageRole::Complex,
                RunStyleField::ComplexLanguage,
            ),
        ] {
            if self.direct.contains(field) || self.languages.get(role).is_some() {
                value.languages.set(role, self.languages.get(role).cloned());
                value.direct.insert(field);
            }
        }
        if self.direct.contains(RunStyleField::Kerning) || self.kerning.is_some() {
            value.kerning = self.kerning;
            value.direct.insert(RunStyleField::Kerning);
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_plain_and_neutral() {
        let d = RichStyle::default();
        assert_eq!(d, RichStyle::plain());
        assert!(!d.bold && !d.italic && !d.underline && !d.strikethrough);
        assert!(d.color.is_none());
        assert!(d.link.is_none());
    }

    #[test]
    fn partialeq_distinguishes_each_attribute() {
        let base = RichStyle::default();
        assert_ne!(
            base,
            RichStyle {
                bold: true,
                ..RichStyle::default()
            }
        );
        assert_ne!(
            base,
            RichStyle {
                italic: true,
                ..RichStyle::default()
            }
        );
        assert_ne!(
            base,
            RichStyle {
                underline: true,
                ..RichStyle::default()
            }
        );
        assert_ne!(
            base,
            RichStyle {
                strikethrough: true,
                ..RichStyle::default()
            }
        );
        assert_ne!(
            base,
            RichStyle {
                color: Some(Color::rgb(1, 2, 3)),
                ..RichStyle::default()
            }
        );
        assert_ne!(
            base,
            RichStyle {
                link: Some("https://example.com".into()),
                ..RichStyle::default()
            }
        );
        assert_ne!(
            base,
            RichStyle {
                highlight: Some(Color::rgb(9, 8, 7)),
                ..RichStyle::default()
            }
        );
        assert_ne!(
            base,
            RichStyle {
                superscript: true,
                ..RichStyle::default()
            }
        );
        assert_ne!(
            base,
            RichStyle {
                subscript: true,
                ..RichStyle::default()
            }
        );
        assert_ne!(
            base,
            RichStyle {
                font_family: Some("Menlo".into()),
                ..RichStyle::default()
            }
        );
        assert_ne!(
            base,
            RichStyle {
                font_size: Some(18.0),
                ..RichStyle::default()
            }
        );
    }

    #[test]
    fn plain_zeroes_every_field_including_the_wordproc_additions() {
        let p = RichStyle::plain();
        assert!(!p.bold && !p.italic && !p.underline && !p.strikethrough);
        assert!(p.color.is_none() && p.link.is_none());
        assert!(p.highlight.is_none(), "no highlight");
        assert!(!p.superscript && !p.subscript, "no script");
        assert!(p.font_family.is_none(), "no family override");
        assert!(p.font_size.is_none(), "no size override");
    }

    #[test]
    fn distinct_font_sizes_are_unequal_so_runs_do_not_merge() {
        // The `Eq`-drop must not weaken `PartialEq` discrimination: two runs
        // that differ only in font_size must compare unequal.
        let a = RichStyle {
            font_size: Some(12.0),
            ..RichStyle::default()
        };
        let b = RichStyle {
            font_size: Some(24.0),
            ..RichStyle::default()
        };
        assert_ne!(a, b, "different per-run sizes must not compare equal");
        // ... and equal sizes DO compare equal (so identical runs still merge).
        let c = RichStyle {
            font_size: Some(12.0),
            ..RichStyle::default()
        };
        assert_eq!(a, c, "identical per-run sizes must compare equal");
    }

    #[test]
    fn distinct_links_are_unequal() {
        let a = RichStyle {
            link: Some("a".into()),
            ..RichStyle::default()
        };
        let b = RichStyle {
            link: Some("b".into()),
            ..RichStyle::default()
        };
        assert_ne!(
            a, b,
            "runs with different link targets must NOT compare equal (must not merge)"
        );
    }
}
