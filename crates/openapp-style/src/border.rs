//! [`Border`] + [`BorderStyle`] — the `Style::border` field and its
//! cascade-reset default `Border::NONE`.

use openapp_paint::Color;

use crate::{Theme, ThemeColor};

/// A border DECLARATION — the colour may name a theme role.
///
/// # Why the declaration keeps the name
///
/// `Border` is what an app author types, so it stays the user-facing type and
/// [`ResolvedBorder`] — produced only by [`Self::resolve`] — is what painters
/// take. That is the same split as [`Background`](crate::Background)
/// (declaration) → [`openapp_paint::Paint`] (resolved).
///
/// **The one exception in the family is `Shadow`, deliberately.** Its resolved
/// type lives in `openapp-paint`, which knows nothing about themes and must
/// not, so THERE the declaration is the one that takes the new name
/// (`ShadowStyle`). Border and Outline have no such boundary — both already
/// live here — so they keep the friendlier arrangement. Do not "fix" the
/// asymmetry: it follows the crate boundary, not a naming whim.
///
/// `Border::NONE` is the cascade-reset default (zero
/// width, transparent colour, solid stroke).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Border {
    /// Stroke colour, carried UNRESOLVED. Alpha governs visibility — but only
    /// once it has met a theme, which is why `Self::is_visible` lives on
    /// [`ResolvedBorder`] and not here.
    pub color: ThemeColor,
    /// Line width in logical pixels. Zero produces no visible stroke.
    pub width: f32,
    /// Stroke style (solid, dashed, dotted). See [`BorderStyle`].
    pub style: BorderStyle,
}

/// A border with its colour RESOLVED against the theme that paints it.
///
/// Produced only by [`Border::resolve`]. Everything that needs the concrete
/// colour — painting, and the damage arithmetic that asks whether a border
/// puts ink on the screen — takes this, so "can this be asked without a
/// theme?" is a question the types answer rather than a convention.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ResolvedBorder {
    /// Stroke colour. Alpha governs visibility.
    pub color: Color,
    /// Line width in logical pixels. Zero produces no visible stroke.
    pub width: f32,
    /// Stroke style (solid, dashed, dotted). See [`BorderStyle`].
    pub style: BorderStyle,
}

impl ResolvedBorder {
    /// A resolved border of `width` with stroke pattern `style`, in the
    /// concrete `color`. The framework produces these through
    /// [`Border::resolve`]; this is the spelling for a test or a painter
    /// that already holds a concrete colour. The argument order is the
    /// family's: geometry and pattern first, the colour last.
    pub fn new(width: f32, style: BorderStyle, color: Color) -> Self {
        Self {
            color,
            width,
            style,
        }
    }

    /// No border: zero width, fully-transparent colour, solid stroke.
    pub const NONE: ResolvedBorder = ResolvedBorder {
        color: Color::from_rgba_u32(0x00_00_00_00),
        width: 0.0,
        style: BorderStyle::Solid,
    };

    /// Layout reservation for a uniform box border, independent of colour
    /// alpha. Invalid or negative widths reserve no space.
    pub fn insets(&self) -> openapp_geo::Insets {
        openapp_geo::Insets::uniform(openapp_geo::finitize_length(self.width))
    }

    /// Convert the border's width and pattern into shared painter parameters.
    pub fn stroke(&self) -> openapp_paint::Stroke {
        stroke_of(self.width, self.style)
    }

    /// Whether this border puts ink on the screen: a positive finite width and
    /// a non-transparent colour. Only answerable once resolved.
    pub fn is_visible(&self) -> bool {
        self.insets().left > 0.0 && self.color.a() != 0
    }
}

/// The width + pattern half of a border, shared by the declaration and the
/// resolved form so the two can never disagree about geometry.
fn stroke_of(width: f32, style: BorderStyle) -> openapp_paint::Stroke {
    openapp_paint::Stroke::default()
        .with_width(width)
        .with_pattern(match style {
            BorderStyle::Solid => openapp_paint::StrokePattern::Solid,
            BorderStyle::Dashed => openapp_paint::StrokePattern::Dashed,
            BorderStyle::Dotted => openapp_paint::StrokePattern::Dotted,
        })
}

impl Border {
    /// A border of `width` with the stroke pattern `style`, in `color` (a
    /// literal or a theme role).
    ///
    /// The argument order is the one every constructor of the border /
    /// outline / shadow family follows: geometry and pattern first, the
    /// colour last (`Outline::new(width, offset, color)`).
    pub fn new(width: f32, style: BorderStyle, color: impl Into<ThemeColor>) -> Self {
        Self {
            color: color.into(),
            width,
            style,
        }
    }

    /// A SOLID border of `width` in `color` — the common spelling.
    pub fn solid(width: f32, color: impl Into<ThemeColor>) -> Self {
        Self::new(width, BorderStyle::Solid, color)
    }

    /// This border with line width `width`; colour and pattern unchanged.
    pub fn with_width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// This border with stroke pattern `style`; width and colour unchanged.
    pub fn with_style(mut self, style: BorderStyle) -> Self {
        self.style = style;
        self
    }

    /// This border with its colour resolved against `theme`.
    pub fn resolve(&self, theme: &Theme) -> ResolvedBorder {
        ResolvedBorder {
            color: self.color.resolve(theme),
            width: self.width,
            style: self.style,
        }
    }

    /// Layout reservation for a uniform box border, independent of color alpha.
    /// Invalid or negative widths reserve no space.
    pub fn insets(&self) -> openapp_geo::Insets {
        openapp_geo::Insets::uniform(openapp_geo::finitize_length(self.width))
    }

    /// Convert the border's width and pattern into shared painter parameters.
    /// Colour-free, so it is answerable before a theme is in hand.
    pub fn stroke(&self) -> openapp_paint::Stroke {
        stroke_of(self.width, self.style)
    }

    /// The cascade-reset default: zero width, fully-transparent color,
    /// solid stroke. Returned by [`crate::cascade()`] when a child has no
    /// `border` set.
    pub const NONE: Border = Border {
        color: ThemeColor::Literal(Color::from_rgba_u32(0x00_00_00_00)),
        width: 0.0,
        style: BorderStyle::Solid,
    };
}

/// Stroke pattern for a [`Border`].
///
/// `#[non_exhaustive]` — additional patterns (e.g. `Double`) may ship in
/// later phases without breaking exhaustive `match`es.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BorderStyle {
    /// Solid line.
    Solid,
    /// Dashed line — short strokes separated by gaps.
    Dashed,
    /// Dotted line — round dots separated by gaps.
    Dotted,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_constant_is_zero_width_transparent_solid() {
        assert_eq!(Border::NONE.width, 0.0);
        assert_eq!(
            Border::NONE.color,
            ThemeColor::Literal(Color::from_rgba_u32(0))
        );
        assert_eq!(Border::NONE.style, BorderStyle::Solid);
        // The const path must survive the role-capable colour: `NONE` is a
        // `const` at 144 sites, so `ThemeColor` staying const-constructible is
        // load-bearing, not incidental.
        const _: Border = Border::NONE;
    }

    #[test]
    fn a_role_valued_border_resolves_to_the_reading_theme() {
        let b = Border::solid(1.0, crate::ColorRole::Primary);
        assert_ne!(
            b.resolve(&Theme::light()).color,
            b.resolve(&Theme::dark()).color,
            "a role-valued border must resolve to the theme that paints it"
        );
        assert_eq!(b.resolve(&Theme::light()).width, 1.0);
        assert_eq!(b.stroke().width, b.resolve(&Theme::light()).stroke().width);
    }

    #[test]
    fn visibility_is_only_answerable_once_resolved() {
        // A declared border has no visibility: a role's alpha belongs to a
        // theme it has not met. The resolved one answers exactly.
        let clear = Border::solid(2.0, Color::from_rgba_u32(0x00_00_00_00));
        assert!(!clear.resolve(&Theme::light()).is_visible());
        assert!(Border::solid(2.0, Color::rgb(0, 0, 0xFF))
            .resolve(&Theme::light())
            .is_visible());
        assert!(!ResolvedBorder::NONE.is_visible());
    }
}
