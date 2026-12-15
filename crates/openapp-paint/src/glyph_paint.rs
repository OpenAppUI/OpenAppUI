//! Validated glyph fill/outline intent, sharing the painter's stroke recipe.
use crate::{Stroke, StrokePattern};
use core::hash::{Hash, Hasher};

/// Owned glyph painting recipe. Color remains the text style's one foreground.
/// Solid outlines reuse [`Stroke`] cap/join/width values. Hairlines, nonfinite
/// or unrepresentable widths and patterned text outlines refuse construction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphPaint(Recipe);
#[derive(Clone, Copy, Debug, PartialEq)]
enum Recipe {
    Fill,
    Stroke(Stroke),
    FillAndStroke(Stroke),
}
impl Default for GlyphPaint {
    fn default() -> Self {
        Self::FILL
    }
}
impl GlyphPaint {
    /// Ordinary filled text, preserving the existing rendering path.
    pub const FILL: Self = Self(Recipe::Fill);
    /// Outline glyphs without filling their interiors.
    pub fn stroke(stroke: Stroke) -> Option<Self> {
        valid(stroke).then_some(Self(Recipe::Stroke(stroke)))
    }
    /// Fill glyphs and draw their outline in the same foreground color.
    pub fn fill_and_stroke(stroke: Stroke) -> Option<Self> {
        valid(stroke).then_some(Self(Recipe::FillAndStroke(stroke)))
    }
    #[cfg(feature = "skia")]
    pub(crate) fn native(self, color: crate::Color) -> Option<skia_safe::Paint> {
        let (stroke, both) = match self.0 {
            Recipe::Fill => return None,
            Recipe::Stroke(stroke) => (stroke, false),
            Recipe::FillAndStroke(stroke) => (stroke, true),
        };
        let mut paint = crate::skia::paint_convert::build_stroke_paint(
            &crate::Paint::Solid(color),
            Some(&stroke),
        );
        if both {
            paint.set_style(skia_safe::paint::Style::StrokeAndFill);
        }
        Some(paint)
    }
}
fn valid(stroke: Stroke) -> bool {
    stroke.width.is_finite()
        && stroke.width > 0.0
        && (stroke.width * 8.0).is_finite()
        && stroke.pattern == StrokePattern::Solid
}
// Validated widths exclude NaN and signed zero, so float equality is reflexive
// and exact bits are a complete hash of the same owned recipe.
impl Eq for GlyphPaint {}
impl Hash for GlyphPaint {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let (kind, stroke) = match self.0 {
            Recipe::Fill => (0u8, None),
            Recipe::Stroke(s) => (1, Some(s)),
            Recipe::FillAndStroke(s) => (2, Some(s)),
        };
        kind.hash(state);
        if let Some(s) = stroke {
            s.width.to_bits().hash(state);
            s.cap.hash(state);
            s.join.hash(state);
            s.pattern.hash(state);
        }
    }
}

openapp_geo::reflexive_eq!(GlyphPaint);
