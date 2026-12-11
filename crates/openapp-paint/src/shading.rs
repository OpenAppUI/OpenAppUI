//! Retained generic two-color shading; file-format mappings belong to adapters.
use crate::{Color, Paint};
use openapp_geo::space::{Committed, Point};

/// A retained ink choice. Automatic resolves from the native foreground for
/// pattern ink and the supplied native background for paper; it stays distinct
/// from an authored color in source and equality.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShadingColor {
    /// Keep the native foreground/background role until preparation.
    Automatic,
    /// An explicitly authored color, including transparent.
    Color(Color),
}
impl ShadingColor {
    fn resolve(self, automatic: Color) -> Color {
        match self {
            Self::Automatic => automatic,
            Self::Color(color) => color,
        }
    }
}
/// Validated exact foreground coverage in half-percent units from zero to one hundred percent.
/// The original percentage is retained; no average solid color replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShadingDensity(u16);
impl ShadingDensity {
    /// Refuse percentages above one hundred without storing a clamped value.
    pub const fn new(percent: u8) -> Option<Self> {
        if percent <= 100 {
            Some(Self(percent as u16 * 2))
        } else {
            None
        }
    }
    /// Exact authored percentage, including half-percent fractions. This
    /// getter returns f64; integer-only adapters should use whole_percent.
    pub fn percent(self) -> f64 {
        f64::from(self.0) / 2.0
    }
    /// Exact half-percent units in 0..=200; no rounding or clamping.
    pub const fn half_percent_units(self) -> u16 {
        self.0
    }
    /// Construct exact half-percent coverage; values above 200 refuse.
    pub const fn from_half_percent_units(units: u16) -> Option<Self> {
        if units <= 200 {
            Some(Self(units))
        } else {
            None
        }
    }
    /// Original whole percentage when exactly representable as an integer.
    pub const fn whole_percent(self) -> Option<u8> {
        if self.0 % 2 == 0 {
            Some((self.0 / 2) as u8)
        } else {
            None
        }
    }
}
/// Bounded native mask vocabulary in logical units. Unsupported file-format
/// patterns must be refused by their adapter, never approximated as flat fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShadingPattern {
    /// Two-unit horizontal stripes in each eight-unit tile; independent source
    /// from the legacy one-unit Horizontal pattern.
    HorizontalThick,
    /// Two-unit vertical stripes in each eight-unit tile.
    VerticalThick,
    /// Two-unit descending diagonal stripes in each eight-unit tile.
    DiagonalDownThick,
    /// Two-unit ascending diagonal stripes in each eight-unit tile.
    DiagonalUpThick,
    /// Horizontal and vertical two-unit stripes in each eight-unit tile.
    CrossThick,
    /// Both two-unit diagonal stripe directions in each eight-unit tile.
    DiagonalCrossThick,
    /// Background only; distinct retained source from absence of shading.
    Clear,
    /// Foreground only, retaining the hidden authored background.
    Solid,
    /// Exact half-percent coverage on a bounded deterministic logical tile.
    /// Whole percentages retain the original ten-by-ten tile; fractions use twenty.
    Percent(ShadingDensity),
    /// One logical-unit horizontal stripe in each eight-unit tile.
    Horizontal,
    /// One logical-unit vertical stripe in each eight-unit tile.
    Vertical,
    /// Diagonal stripes descending from left to right.
    DiagonalDown,
    /// Diagonal stripes ascending from left to right.
    DiagonalUp,
    /// Horizontal and vertical stripes.
    Cross,
    /// Both diagonal directions.
    DiagonalCross,
}
/// Immutable authored shading shared by cell fills and text backgrounds. It
/// retains both colors and its mask through style cascade, source and history.
/// None in a containing property is absence/neutral according to that owner's
/// existing direct-field mask; Clear is an actual background-only instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Shading {
    /// Retained native mask.
    pub pattern: ShadingPattern,
    /// Pattern ink, resolved independently from the background.
    pub foreground: ShadingColor,
    /// Retained background, including under Solid or a text highlight.
    pub background: ShadingColor,
}
impl Shading {
    /// An explicit two-color shading source.
    pub const fn new(
        pattern: ShadingPattern,
        foreground: ShadingColor,
        background: ShadingColor,
    ) -> Self {
        Self {
            pattern,
            foreground,
            background,
        }
    }
    /// Resolve automatic roles into one native paint program at the original
    /// source origin. Clip/fragment geometry never resets the pattern phase.
    pub fn paint<S>(self, origin: Point<S>, foreground: Color, background: Color) -> Paint<S> {
        let foreground = self.foreground.resolve(foreground);
        let background = self.background.resolve(background);
        match self.pattern {
            ShadingPattern::Clear => Paint::Solid(background),
            ShadingPattern::Solid => Paint::Solid(foreground),
            pattern => Paint::Pattern(PatternPaint {
                pattern,
                foreground,
                background,
                origin,
            }),
        }
    }
}
/// Resolved repeating native paint. Source shading remains in its original
/// property owner; this is an accepted drawing value, shared by recording/PDF.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct PatternPaint<S = Committed> {
    /// Accepted finite native mask.
    pub pattern: ShadingPattern,
    /// Resolved pattern ink.
    pub foreground: Color,
    /// Resolved paper ink.
    pub background: Color,
    /// Original source phase in the same coordinate system as the fill.
    pub origin: Point<S>,
}
impl<S> PatternPaint<S> {
    /// Retag already-transformed coordinates without changing the paint values.
    pub fn in_space<T>(&self) -> PatternPaint<T> {
        PatternPaint {
            pattern: self.pattern,
            foreground: self.foreground,
            background: self.background,
            origin: Point::new(self.origin.x, self.origin.y),
        }
    }
    pub(crate) fn value_eq(&self, other: &Self) -> bool {
        self.pattern == other.pattern
            && self.foreground == other.foreground
            && self.background == other.background
            && self.origin.x == other.origin.x
            && self.origin.y == other.origin.y
    }
}
openapp_geo::reflexive_eq!(ShadingColor);
openapp_geo::reflexive_eq!(ShadingDensity);
openapp_geo::reflexive_eq!(ShadingPattern);
openapp_geo::reflexive_eq!(Shading);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_shading_source_keeps_automatic_clear_and_hidden_colors() {
        assert_eq!(ShadingDensity::new(101), None);
        let source = Shading::new(
            ShadingPattern::Solid,
            ShadingColor::Automatic,
            ShadingColor::Color(Color::rgb(1, 2, 3)),
        );
        let fg = Color::rgb(3, 4, 5);
        let bg = Color::rgb(6, 7, 8);
        let paint = source.paint(Point::<Committed>::new(19., 23.), fg, bg);
        assert_eq!(paint.solid_color(), Some(fg));
        assert_ne!(source.background, ShadingColor::Automatic);
        assert_ne!(
            source,
            Shading::new(ShadingPattern::Clear, source.foreground, source.background)
        );
    }
}
