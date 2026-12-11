//! One pure native/generic run-format request; selection and history stay with callers.
use super::*;
use openapp_geo::MemoEq as _;

/// One run-level command, independent of its existing text storage carrier.
/// Native range toggles first choose one absolute target from their range vote;
/// generic styled editors apply a toggle to their documented start-style sample.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum RunEdit {
    /// Flip one flag in a single style's effective named defaults.
    Toggle(RunFormat),
    /// Author one absolute flag, including explicit Off above named defaults.
    /// Built with [`Self::absolute_flag`].
    #[non_exhaustive]
    Flag {
        /// The run-format flag to author.
        format: RunFormat,
        /// The absolute requested state, including explicit Off.
        on: bool,
    },
    /// Set or explicitly clear the run foreground.
    Color(Option<Color>),
    /// Set or explicitly clear the run background wash.
    Highlight(Option<Color>),
    /// Set or explicitly clear independent native text shading. Highlighting
    /// and every other original run property retain their own source/ownership.
    Shading(Option<openapp_paint::Shading>),
    /// Set or clear a link; an empty link is normalized to None.
    Link(Option<String>),
    /// Set or clear a family; an empty family is normalized to None.
    FontFamily(Option<String>),
    /// Set or clear run size; nonfinite or nonpositive values are refused.
    FontSize(Option<f32>),
    /// Assign one authored language role, or explicitly reset it to automatic.
    /// Built with [`Self::language`].
    #[non_exhaustive]
    Language {
        /// Independent source role to author.
        role: crate::RunLanguageRole,
        /// Validated canonical authored tag, or explicit automatic fallback.
        language: Option<openapp_geo::Locale>,
    },
    /// Set/explicitly clear pair-kerning policy without changing font size.
    Kerning(Option<crate::KerningPolicy>),
    /// Remove only one raw attribute and its ownership, restoring inheritance.
    Inherit(crate::RunStyleField),
    /// Return all raw run attributes and its character binding to inheritance.
    Clear,
}
impl RunEdit {
    /// A [`Self::Flag`] request: author `format` as exactly `on`.
    pub fn absolute_flag(format: RunFormat, on: bool) -> Self {
        Self::Flag { format, on }
    }
    /// A [`Self::Language`] request: author `role` as `language`, or reset it
    /// to automatic with `None`.
    pub fn language(role: crate::RunLanguageRole, language: Option<openapp_geo::Locale>) -> Self {
        Self::Language { role, language }
    }
    /// The boolean axis of a flag request: `Some((format, None))` for a
    /// [`Self::Toggle`], `Some((format, Some(on)))` for an absolute
    /// [`Self::Flag`]; `None` for every valued or inheritance request.
    pub fn flag(&self) -> Option<(RunFormat, Option<bool>)> {
        match self {
            Self::Toggle(format) => Some((*format, None)),
            Self::Flag { format, on } => Some((*format, Some(*on))),
            Self::Color(_)
            | Self::Highlight(_)
            | Self::Shading(_)
            | Self::Link(_)
            | Self::FontFamily(_)
            | Self::FontSize(_)
            | Self::Language { .. }
            | Self::Kerning(_)
            | Self::Inherit(_)
            | Self::Clear => None,
        }
    }
    /// The attribute an [`Self::Inherit`] request returns to inheritance;
    /// `None` for every other request.
    pub fn inherited_field(&self) -> Option<crate::RunStyleField> {
        match self {
            Self::Inherit(field) => Some(*field),
            Self::Toggle(_)
            | Self::Flag { .. }
            | Self::Color(_)
            | Self::Highlight(_)
            | Self::Shading(_)
            | Self::Link(_)
            | Self::FontFamily(_)
            | Self::FontSize(_)
            | Self::Language { .. }
            | Self::Kerning(_)
            | Self::Clear => None,
        }
    }
    /// Author one raw style without a model, selection, publication or history.
    /// Explicit neutral assignments retain ownership even before style binding.
    /// None refuses an invalid value; Some reports whether the style changed.
    /// This is not a range no-op
    /// test: a generic start-style sample may still need writing over other runs.
    pub fn apply(&self, raw: &mut RichStyle) -> Option<bool> {
        self.apply_with_intent(raw, true)
    }
    /// Compatibility value assignment for the existing generic styled editors.
    /// Unbound neutral values retain their normalized/coalescing meaning; new
    /// authored requests use apply. Both entries share normalization and writes.
    pub fn apply_normalized(&self, raw: &mut RichStyle) -> Option<bool> {
        self.apply_with_intent(raw, false)
    }
    fn apply_with_intent(&self, raw: &mut RichStyle, authored: bool) -> Option<bool> {
        let edit = self.normalized()?;
        let edit = match edit {
            Self::Toggle(format) => Self::Flag {
                format,
                on: !format.get(raw),
            },
            other => other,
        };
        let before = raw.clone();
        edit.apply_raw(raw, authored);
        Some(!before.memo_eq(raw))
    }
    pub(in crate::rich_doc) fn normalized(&self) -> Option<Self> {
        Some(match self {
            Self::FontSize(Some(size)) if !size.is_finite() || *size <= 0.0 => return None,
            Self::Kerning(Some(policy)) if !policy.valid() => return None,
            Self::Link(value) => Self::Link(value.clone().filter(|value| !value.is_empty())),
            Self::FontFamily(value) => {
                Self::FontFamily(value.clone().filter(|value| !value.is_empty()))
            }
            other => other.clone(),
        })
    }
    /// Independent native attribute addressed by this request. Clear addresses
    /// all attributes and returns None; toggles and inheritance use the same key.
    pub fn field(&self) -> Option<crate::RunStyleField> {
        use crate::RunStyleField as Field;
        Some(match self {
            Self::Toggle(format) | Self::Flag { format, .. } => format.field(),
            Self::Color(_) => Field::Color,
            Self::Highlight(_) => Field::Highlight,
            Self::Shading(_) => Field::Shading,
            Self::Link(_) => Field::Link,
            Self::FontFamily(_) => Field::FontFamily,
            Self::FontSize(_) => Field::FontSize,
            Self::Kerning(_) => Field::Kerning,
            Self::Language { role, .. } => match role {
                crate::RunLanguageRole::Primary => Field::Language,
                crate::RunLanguageRole::EastAsian => Field::EastAsianLanguage,
                crate::RunLanguageRole::Complex => Field::ComplexLanguage,
            },
            Self::Inherit(field) => *field,
            Self::Clear => return None,
        })
    }
    pub(in crate::rich_doc) fn differs(&self, style: &RichStyle) -> bool {
        match self {
            Self::Flag { format, on } => format.get(style) != *on,
            Self::Color(value) => style.color != *value,
            Self::Highlight(value) => style.highlight != *value,
            Self::Shading(value) => style.shading != *value,
            Self::Link(value) => style.link != *value,
            Self::FontFamily(value) => style.font_family != *value,
            Self::FontSize(value) => style.font_size != *value,
            Self::Language { role, language } => style.languages.get(*role) != language.as_ref(),
            Self::Kerning(value) => !style.kerning.memo_eq(value),
            Self::Inherit(_) => {
                let mut next = style.clone();
                self.apply_raw(&mut next, false);
                !style.memo_eq(&next)
            }
            Self::Clear => !style.memo_eq(&RichStyle::plain()),
            Self::Toggle(_) => {
                unreachable!("native range toggle resolves its absolute vote before rewriting")
            }
        }
    }
    pub(in crate::rich_doc) fn apply_raw(&self, raw: &mut RichStyle, paragraph_bound: bool) {
        let bound = raw.named_style.is_some() || paragraph_bound;
        match self {
            Self::Flag { format, on } => format.put(raw, *on),
            Self::Color(value) => raw.color = *value,
            Self::Highlight(value) => raw.highlight = *value,
            Self::Shading(value) => raw.shading = *value,
            Self::Link(value) => raw.link = value.clone(),
            Self::FontFamily(value) => raw.font_family = value.clone(),
            Self::FontSize(value) => raw.font_size = *value,
            Self::Language { role, language } => raw.languages.set(*role, language.clone()),
            Self::Kerning(value) => raw.kerning = *value,
            Self::Inherit(field) => {
                use crate::RunStyleField::*;
                match field {
                    Bold => raw.bold = false,
                    Italic => raw.italic = false,
                    Underline => raw.underline = false,
                    Strikethrough => raw.strikethrough = false,
                    Color => raw.color = None,
                    Highlight => raw.highlight = None,
                    Shading => raw.shading = None,
                    Link => raw.link = None,
                    FontFamily => raw.font_family = None,
                    FontSize => raw.font_size = None,
                    Superscript => raw.superscript = false,
                    Subscript => raw.subscript = false,
                    Kerning => raw.kerning = None,
                    Language => raw.languages.set(crate::RunLanguageRole::Primary, None),
                    EastAsianLanguage => raw.languages.set(crate::RunLanguageRole::EastAsian, None),
                    ComplexLanguage => raw.languages.set(crate::RunLanguageRole::Complex, None),
                }
                raw.direct.remove(*field);
                return;
            }
            Self::Clear => *raw = RichStyle::plain(),
            Self::Toggle(_) => unreachable!("single-style toggle is resolved before authoring"),
        }
        if bound
            || (raw.link.is_some()
                && matches!(
                    self,
                    Self::Flag {
                        format: RunFormat::Underline,
                        on: false
                    }
                ))
        {
            if let Some(field) = self.field() {
                raw.direct.insert(field);
                if field == crate::RunStyleField::Superscript && raw.superscript {
                    raw.direct.insert(crate::RunStyleField::Subscript);
                }
                if field == crate::RunStyleField::Subscript && raw.subscript {
                    raw.direct.insert(crate::RunStyleField::Superscript);
                }
            }
        }
    }
}
impl openapp_geo::MemoEq for RunEdit {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Toggle(a), Self::Toggle(b)) => a == b,
            (Self::Flag { format: a, on: x }, Self::Flag { format: b, on: y }) => a == b && x == y,
            (Self::Color(a), Self::Color(b)) | (Self::Highlight(a), Self::Highlight(b)) => a == b,
            (Self::Link(a), Self::Link(b)) | (Self::FontFamily(a), Self::FontFamily(b)) => a == b,
            (Self::FontSize(a), Self::FontSize(b)) => a.memo_eq(b),
            (
                Self::Language {
                    role: a,
                    language: x,
                },
                Self::Language {
                    role: b,
                    language: y,
                },
            ) => a == b && x == y,
            (Self::Kerning(a), Self::Kerning(b)) => a.memo_eq(b),
            (Self::Inherit(a), Self::Inherit(b)) => a == b,
            (Self::Shading(a), Self::Shading(b)) => a == b,
            (Self::Clear, Self::Clear) => true,
            _ => false,
        }
    }
}
