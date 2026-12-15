//! Range decorations — visual annotations over byte ranges of a text model.
//!
//! A typed vocabulary any text surface can consume (`CodeArea` paints them):
//! diagnostic squiggles of several severities, search-hit highlights,
//! bracket-match marks, semantic underlines, inline-diff backgrounds.
//!
//! A [`Decoration`] deliberately carries no widget-space geometry — only a
//! byte range plus a paint intent. Geometry is resolved at paint time by the
//! consuming surface (via `LaidOutParagraph::selection_rects` on the lines the
//! range intersects), so decorations survive edits upstream of them and cost
//! nothing while off-screen.

use core::ops::Range;

use openapp_style::ThemeColor;

/// A visual annotation over a byte range of the surface's text model.
///
/// Byte offsets index the SAME text the model reports via
/// [`crate::TextModel::text_slice`] — the surface is responsible for mapping
/// them to per-line local ranges at paint time.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Decoration {
    /// Byte range in the text model this decoration annotates.
    pub range: Range<usize>,
    /// What to paint over that range.
    pub kind: DecorationKind,
}

impl Decoration {
    /// A decoration painting `kind` over the byte `range`.
    pub fn new(range: Range<usize>, kind: DecorationKind) -> Self {
        Self { range, kind }
    }
}

/// The paint intent of a [`Decoration`].
///
/// **A decoration's colour follows the painting theme.** Every
/// colour slot is a [`ThemeColor`], resolved at PAINT against the theme of the
/// node that paints it — a `with_theme` scope, dark mode, a live swap and
/// increase contrast included. Use a ROLE for a meaning (a diagnostic squiggle
/// is `ThemeColor::Role(ColorRole::Error)`, a soft highlight band a
/// `ThemeColor::RoleAlpha(..)`); a literal (`Color` converts through
/// `From`) is the app opting out of theme-following. A STROKE (squiggle,
/// underline, strikethrough) is a thin non-text graphic: whatever its colour
/// came from, it is floored to 3:1 on the surface's ground
/// (`openapp_style::defaults::graphic_on`). A background band is a ground of
/// its own and paints as resolved.
///
/// `#[non_exhaustive]`: the vocabulary is expected to grow (gutter marks,
/// inline widgets/hints) without breaking exhaustive consumers.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum DecorationKind {
    /// Fill the glyph boxes of the range with this colour (search hits,
    /// inline-diff, selection-adjacent highlights). Painted UNDER the text, as
    /// resolved.
    Background(ThemeColor),
    /// Underline the range (diagnostics, links, spelling). Painted OVER the
    /// text baseline, floored to the graphic bar on the ground.
    #[non_exhaustive]
    Underline {
        /// Underline colour.
        color: ThemeColor,
        /// Solid rule or squiggle.
        style: UnderlineStyle,
    },
    /// Strike through the range (deprecated-symbol diagnostics), floored to
    /// the graphic bar on the ground.
    Strikethrough(ThemeColor),
}

impl DecorationKind {
    /// An underline of `color` drawn in `style` ([`Self::Underline`]).
    pub fn underline(color: impl Into<ThemeColor>, style: UnderlineStyle) -> Self {
        Self::Underline {
            color: color.into(),
            style,
        }
    }

    /// The colour this decoration paints with on a surface whose ground is
    /// `ground`, resolved against the PAINTING node's `theme`:
    /// a background band as resolved; a stroke (underline, strikethrough)
    /// floored to the graphic bar on the ground
    /// ([`openapp_style::defaults::graphic_on`]).
    pub fn paint_colour(
        &self,
        theme: &openapp_style::Theme,
        ground: openapp_paint::Color,
    ) -> openapp_paint::Color {
        match self {
            Self::Background(colour) => colour.resolve(theme),
            Self::Underline { color, .. } | Self::Strikethrough(color) => {
                openapp_style::defaults::graphic_on(theme, *color, ground)
            }
        }
    }

    /// Whether this decoration is a background band ([`Self::Background`]),
    /// painted UNDER the text rather than over it.
    pub fn is_background(&self) -> bool {
        match self {
            Self::Background(_) => true,
            Self::Underline { .. } | Self::Strikethrough(_) => false,
        }
    }

    /// Whether this decoration is the zig-zag diagnostic squiggle (an
    /// [`UnderlineStyle::Squiggle`] underline), which the surface draws with
    /// its spell-check painter rather than as a rule.
    pub fn is_squiggle(&self) -> bool {
        match self {
            Self::Underline { style, .. } => match style {
                UnderlineStyle::Squiggle => true,
                UnderlineStyle::Solid => false,
            },
            Self::Background(_) | Self::Strikethrough(_) => false,
        }
    }

    /// The top of the 1-logical-pixel rule this decoration draws across a
    /// glyph box whose top is `box_top` and whose height is `box_height`: a
    /// solid underline sits on the box's bottom edge, a strikethrough
    /// through its middle. `None` for a decoration that draws no rule (a
    /// background band, which paints under the text, or a squiggle).
    pub fn rule_top(&self, box_top: f32, box_height: f32) -> Option<f32> {
        match self {
            Self::Underline { style, .. } => match style {
                UnderlineStyle::Solid => Some(box_top + box_height - 1.0),
                UnderlineStyle::Squiggle => None,
            },
            Self::Strikethrough(_) => Some(box_top + box_height / 2.0),
            Self::Background(_) => None,
        }
    }
}

/// How an [`DecorationKind::Underline`] is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnderlineStyle {
    /// A straight rule under the glyph boxes.
    Solid,
    /// The zig-zag diagnostic squiggle (the spell-check visual, generalized).
    Squiggle,
}

impl Decoration {
    /// Transform this decoration across an edit that replaced byte range
    /// `edited` with `inserted_len` new bytes — `None` when the decoration
    /// is entirely consumed by the edit.
    ///
    /// The classic three-case position map (the same transform
    /// `EditHistory` applies to restored carets): positions before the edit
    /// hold still, positions after it shift by the length delta, positions
    /// inside the removed span collapse to the edit start. A decoration
    /// STRADDLING the edit absorbs the inserted text — typing inside a
    /// decorated word keeps the word decorated (the live-smoke report:
    /// "make sure words are bound to their styling properties").
    ///
    /// Model-resident styles (a document editor's run styles) get this for free by
    /// living IN the text; decorations live OUTSIDE the model, so the
    /// consuming surface must remap on every edit it makes.
    pub fn remapped(&self, edited: &Range<usize>, inserted_len: usize) -> Option<Decoration> {
        let map = |pos: usize| -> usize {
            if pos <= edited.start {
                pos
            } else if pos >= edited.end {
                pos - (edited.end - edited.start) + inserted_len
            } else {
                edited.start
            }
        };
        let start = map(self.range.start);
        let end = map(self.range.end);
        if start >= end {
            return None;
        }
        Some(Decoration {
            range: start..end,
            kind: self.kind.clone(),
        })
    }

    /// The sub-range of `self.range` that falls inside `line_range`,
    /// re-based to line-local byte offsets — `None` when they don't
    /// intersect. This is the paint-time mapping helper: surfaces shape
    /// per LINE, so a decoration spanning lines is painted piecewise.
    pub fn local_range(&self, line_range: &Range<usize>) -> Option<Range<usize>> {
        let start = self.range.start.max(line_range.start);
        let end = self.range.end.min(line_range.end);
        if start >= end {
            return None;
        }
        Some(start - line_range.start..end - line_range.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_paint::Color;

    fn deco(range: Range<usize>) -> Decoration {
        Decoration {
            range,
            kind: DecorationKind::Background(Color::from_rgba_u32(0xFFFF_00FF).into()),
        }
    }

    #[test]
    fn local_range_intersects_and_rebases() {
        // Decoration 5..15 against a line covering 10..20 → local 0..5.
        assert_eq!(deco(5..15).local_range(&(10..20)), Some(0..5));
        // Fully inside: 12..14 in 10..20 → 2..4.
        assert_eq!(deco(12..14).local_range(&(10..20)), Some(2..4));
        // Spanning past the end: 15..99 in 10..20 → 5..10.
        assert_eq!(deco(15..99).local_range(&(10..20)), Some(5..10));
    }

    #[test]
    fn remap_shifts_holds_grows_and_consumes() {
        // Deletion BEFORE the decoration shifts it left (the live-smoke
        // drift: deleting ~24 bytes above `unsafe` left the highlight on
        // ` targe`).
        assert_eq!(deco(30..36).remapped(&(0..24), 0).unwrap().range, 6..12);
        // Insertion before shifts right.
        assert_eq!(deco(10..14).remapped(&(5..5), 3).unwrap().range, 13..17);
        // Edit after: untouched.
        assert_eq!(deco(10..14).remapped(&(20..25), 1).unwrap().range, 10..14);
        // Typing INSIDE the decorated word grows it (word stays styled).
        assert_eq!(deco(10..14).remapped(&(12..12), 2).unwrap().range, 10..16);
        // Deleting a span containing the whole decoration consumes it.
        assert!(deco(10..14).remapped(&(8..20), 0).is_none());
        // Straddling deletion trims to the surviving side.
        assert_eq!(deco(10..14).remapped(&(12..20), 0).unwrap().range, 10..12);
    }

    #[test]
    fn local_range_disjoint_is_none() {
        assert_eq!(deco(0..5).local_range(&(10..20)), None);
        assert_eq!(deco(20..25).local_range(&(10..20)), None);
        // Empty decoration never paints.
        assert_eq!(deco(12..12).local_range(&(10..20)), None);
    }
}
