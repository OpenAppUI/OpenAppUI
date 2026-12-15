//! [`MemoEq`](openapp_geo::MemoEq) declarations for this crate's public value
//! types — what makes them usable as an `openapp_signals::derived` output.
//!
//! `derived` memoizes on a **total** equality (reflexive, `NaN` included)
//! rather than `PartialEq`, because `NaN != NaN` permanently defeated the memo
//! (adversarial finding P1). [`reflexive_eq!`](openapp_geo::reflexive_eq)
//! declares an [`Eq`] type (it will not accept a float-bearing one);
//! [`memo_eq_fields!`](openapp_geo::memo_eq_fields) compares a float-bearing
//! struct **field-wise**, pinning the field list against drift.
//!
//! Adding a public value type to this crate? Add it here in the same change.

use crate::{
    DocAddress, DocSectionBreak, DocSectionError, DocSectionId, DocSectionProperties,
    DocSectionSource, PageColumn, PageColumns, PageRegionBinding, PageRegionSettings, PageSetup,
};
use crate::{DocRootStoryBinding, DocRootStoryPlan, DocSectionStoryBinding, DocSectionStoryPlan};
use openapp_geo::{memo_eq_fields, reflexive_eq, MemoEq};

use crate::bidi::Direction;
use crate::caret::{BytePos, CaretPos, CursorPos, TextModelId};
use crate::decoration::{Decoration, DecorationKind, UnderlineStyle};
use crate::doc_history::SnapshotSource;
use crate::doc_layout::DocEmbedEvent;
use crate::error::TextError;
use crate::layout_types::{LineInfo, ParagraphOptions, PlaceholderVerticalAlign};
use crate::line_layout::{HighlightSpan, LineIndex};
use crate::resolved_style::{ResolvedRunStyle, ScriptPosition};
use crate::rich_doc::{
    BlockId, CharacterStyleId, DocCaret, DocCellBorder, DocCellBorders, DocCellInsets,
    DocCellProps, DocCellVerticalAlign, DocCharacterStyle, DocParagraphStyle, DocStoryOccurrence,
    DocStyleError, FormatState, HeadingLevel, ListMarkerAlignment, ListMarkerGeometry, ListStyle,
    NumberStyle, ParagraphIndents, ParagraphProps, ParagraphSpacing, ParagraphStyleId,
    RegionOccurrenceHint, RunFormat,
};
use crate::rich_style::RichStyle;
use crate::spellcheck_worker::MisspelledSpan;
use crate::styled_model::BoundaryInsertionStyle;
use crate::styled_string::ObjectId;
use crate::TextStyle;

reflexive_eq!(
    RegionOccurrenceHint,
    DocStoryOccurrence,
    BlockId,
    ParagraphStyleId,
    CharacterStyleId,
    DocStyleError,
    BoundaryInsertionStyle,
    BytePos,
    CaretPos,
    CursorPos,
    Direction,
    DocCaret,
    DocCellVerticalAlign,
    DocEmbedEvent,
    FormatState,
    HeadingLevel,
    LineIndex,
    ListStyle,
    ListMarkerAlignment,
    NumberStyle,
    ObjectId,
    PlaceholderVerticalAlign,
    RunFormat,
    ScriptPosition,
    SnapshotSource,
    TextError,
    UnderlineStyle,
);

// The editors' squiggle spans are their own state, not on the umbrella: the
// impl stays off the documented surface so no public API line names a type no
// app can name.
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for MisspelledSpan {}

// The text-model id is editor plumbing with no public constructor; its marker
// stays off the documented surface for the same reason.
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for TextModelId {}

memo_eq_fields!(DocCellBorders {
    top,
    right,
    bottom,
    left
});
memo_eq_fields!(DocCellInsets {
    top,
    right,
    bottom,
    left
});
memo_eq_fields!(DocCellProps {
    fill,
    shading,
    vertical_align,
    borders,
    direct,
    insets
});

// The outer match and Solid field patterns are exhaustive: adding a variant or
// field requires an explicit total comparison, never PartialEq's NaN behavior.
impl MemoEq for DocCellBorder {
    fn memo_eq(&self, other: &Self) -> bool {
        match self {
            Self::Inherit => matches!(other, Self::Inherit),
            Self::None => matches!(other, Self::None),
            Self::Solid { color, width } => match other {
                Self::Solid {
                    color: other_color,
                    width: other_width,
                } => color.memo_eq(other_color) && width.memo_eq(other_width),
                Self::Inherit | Self::None => false,
            },
        }
    }
}

memo_eq_fields!(Decoration { range, kind });
memo_eq_fields!(DocParagraphStyle {
    name,
    paragraph,
    character,
    tab_stops
});
memo_eq_fields!(DocCharacterStyle { name, character });
memo_eq_fields!(ParagraphIndents {
    left,
    right,
    first_line
});
memo_eq_fields!(ParagraphSpacing { before, after });
memo_eq_fields!(ListMarkerGeometry { offset, alignment });
memo_eq_fields!(ParagraphProps {
    overflow_wrap,
    align,
    font_size,
    list,
    list_level,
    line_spacing,
    number_style,
    list_instance,
    list_start,
    list_marker,
    indents,
    heading,
    spacing,
    pagination
});
memo_eq_fields!(TextStyle {
    font_size,
    color,
    glyph_paint,
    font_family,
    weight,
    style,
    align,
    direction,
    decoration,
    letter_spacing,
    word_spacing,
    content_scale
});
memo_eq_fields!(ResolvedRunStyle {
    explicit_off,
    family,
    size,
    bold,
    italic,
    underline,
    strikethrough,
    color,
    background,
    shading,
    baseline_shift,
    script,
    link,
    languages,
    kerning
});
// `RichStyle` carries an `f32` (`font_size`) since the word-processor parity
// revision, so it is no longer `Eq` and moves from `reflexive_eq!` to the
// float-aware field-wise family (same treatment as `TextStyle`). Pins the
// eleven-field set against drift.
memo_eq_fields!(RichStyle {
    named_style,
    default_context,
    direct,
    bold,
    italic,
    underline,
    strikethrough,
    color,
    link,
    highlight,
    shading,
    superscript,
    subscript,
    font_family,
    font_size,
    languages,
    kerning
});
memo_eq_fields!(ParagraphOptions {
    overflow_wrap,
    max_lines,
    ellipsis,
    line_height,
    tab_width,
    first_line
});
memo_eq_fields!(LineInfo { byte_range, bounds });
memo_eq_fields!(HighlightSpan { range, style });

/// Variant-wise; a variant change always compares unequal (safe direction).
impl MemoEq for DecorationKind {
    fn memo_eq(&self, other: &Self) -> bool {
        use DecorationKind::*;
        match (self, other) {
            (Background(a), Background(b)) | (Strikethrough(a), Strikethrough(b)) => a.memo_eq(b),
            (
                Underline {
                    color: c1,
                    style: s1,
                },
                Underline {
                    color: c2,
                    style: s2,
                },
            ) => c1.memo_eq(c2) && s1.memo_eq(s2),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_properties_memo_is_reflexive_on_nan_and_keeps_color_side_and_alignment_changes_visible()
    {
        use openapp_paint::Color;
        let red = Color::rgb(220, 0, 0);
        let green = Color::rgb(0, 180, 20);
        let border = DocCellBorder::Solid {
            color: red,
            width: f32::NAN,
        };
        assert!(border.memo_eq(&border));
        assert!(!border.memo_eq(&DocCellBorder::Solid {
            color: green,
            width: f32::NAN
        }));
        assert!(!border.memo_eq(&DocCellBorder::Solid {
            color: red,
            width: 3.0
        }));
        assert!(!border.memo_eq(&DocCellBorder::None));
        assert!(!DocCellBorder::None.memo_eq(&DocCellBorder::Inherit));
        let value = DocCellProps {
            fill: Some(red),
            shading: None,
            vertical_align: DocCellVerticalAlign::Center,
            borders: DocCellBorders {
                top: border,
                ..DocCellBorders::default()
            },
            direct: Default::default(),
            insets: Default::default(),
        };
        assert!(value.borders.memo_eq(&value.borders));
        assert!(value.memo_eq(&value));
        assert!(!value.memo_eq(&DocCellProps {
            direct: crate::DocCellStyleFields::ALL,
            ..value
        }));
        assert!(!value.memo_eq(&DocCellProps {
            fill: Some(green),
            ..value
        }));
        let shade = openapp_paint::Shading::new(
            openapp_paint::ShadingPattern::Clear,
            openapp_paint::ShadingColor::Automatic,
            openapp_paint::ShadingColor::Color(red),
        );
        assert!(!value.memo_eq(&DocCellProps {
            shading: Some(shade),
            ..value
        }));
        assert!(!value.memo_eq(&DocCellProps {
            vertical_align: DocCellVerticalAlign::Bottom,
            ..value
        }));
        for side in 0..4 {
            let mut changed = value;
            match side {
                0 => changed.borders.top = DocCellBorder::None,
                1 => changed.borders.right = DocCellBorder::None,
                2 => changed.borders.bottom = DocCellBorder::None,
                _ => changed.borders.left = DocCellBorder::None,
            }
            assert!(
                !value.memo_eq(&changed),
                "physical side {side} must remain observable beside NaN"
            );
        }
        assert!(DocCellVerticalAlign::Top.memo_eq(&DocCellVerticalAlign::Top));
        assert!(!DocCellVerticalAlign::Top.memo_eq(&DocCellVerticalAlign::Center));
    }

    #[test]
    fn text_style_is_reflexive_on_a_nan_metric() {
        let mut s = TextStyle::plain(14.0, openapp_paint::Color::from_rgba_u32(0xFF_FF_FF_FF));
        s.font_size = f32::NAN;
        assert!(s.memo_eq(&s));

        // The over-suppression guard: a changed sibling next to the NaN.
        let mut t = s.clone();
        t.letter_spacing = 3.0;
        assert!(!s.memo_eq(&t));
    }

    #[test]
    fn resolved_run_style_is_reflexive_on_nan() {
        let s = ResolvedRunStyle {
            size: Some(f32::NAN),
            ..ResolvedRunStyle::default()
        };
        assert!(s.memo_eq(&s));
        assert!(!s.memo_eq(&ResolvedRunStyle {
            bold: true,
            ..s.clone()
        }));
    }
}

// PreparedParagraphTransition, FirstLineSlot and ParagraphBoundary implement
// field-wise total MemoEq in doc_layout/paragraph_transition.rs, beside private fields.

reflexive_eq!(DocSectionId);
reflexive_eq!(DocSectionBreak);
reflexive_eq!(DocSectionError);

memo_eq_fields!(PageColumn { width, gap_after });
memo_eq_fields!(PageSetup {
    header_body_boundary,
    footer_body_boundary,
    column_rule,
    columns,
    page_width,
    page_height,
    margin_top,
    margin_right,
    margin_bottom,
    margin_left,
    column_count,
    column_gap
});
impl MemoEq for PageColumns {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Equal, Self::Equal) => true,
            (Self::Explicit(a), Self::Explicit(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}
memo_eq_fields!(DocSectionProperties {
    break_kind,
    page_numbering,
    blank_regions,
    first_region_page,
    region_activation,
    page_setup,
    regions,
    region_variants
});
reflexive_eq!(crate::DocRegionSource);
reflexive_eq!(crate::PageRegionRole);
memo_eq_fields!(DocSectionSource {
    id,
    start,
    properties
});

reflexive_eq!(DocAddress);

impl MemoEq for crate::DocSectionRegionChoice {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Previous { settings: a }, Self::Previous { settings: b }) => a.memo_eq(b),
            (Self::Default, Self::Default) | (Self::Blank, Self::Blank) => true,
            (Self::Bound(a), Self::Bound(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}

memo_eq_fields!(PageRegionSettings {
    edge_distance,
    body_gap,
    body_boundary
});
memo_eq_fields!(PageRegionBinding { region, settings });

impl openapp_geo::ReflexiveEq for crate::RegionId {}

use crate::PageColumnRule;
memo_eq_fields!(PageColumnRule { width, color });

memo_eq_fields!(DocSectionStoryBinding {
    section,
    role,
    variant,
    source,
    settings
});
memo_eq_fields!(DocSectionStoryPlan { sources, bindings });
impl MemoEq for crate::DocSectionStorySource {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Blank, Self::Blank) => true,
            (Self::Clone(a), Self::Clone(b)) | (Self::Existing(a), Self::Existing(b)) => {
                a.memo_eq(b)
            }
            _ => false,
        }
    }
}

reflexive_eq!(crate::DocStoryRetirement);
reflexive_eq!(crate::DocStoryPlanError);
impl MemoEq for crate::DocRootStoryChoice {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Inherit, Self::Inherit) | (Self::Blank, Self::Blank) => true,
            (Self::Source(a, x), Self::Source(b, y)) => a.memo_eq(b) && x.memo_eq(y),
            _ => false,
        }
    }
}
memo_eq_fields!(DocRootStoryBinding {
    role,
    variant,
    choice
});
memo_eq_fields!(DocRootStoryPlan {
    sources,
    bindings,
    activation,
    page_setup,
    removals,
    retirement
});

use crate::{DocNoteLayout, DocNoteNumbering, DocNotePolicy};
reflexive_eq!(crate::DocNoteId);
reflexive_eq!(crate::DocNoteSource);
reflexive_eq!(crate::DocNoteKind);
reflexive_eq!(crate::DocNoteRestart);
reflexive_eq!(crate::DocEndnotePlacement);
reflexive_eq!(crate::DocNoteError);
memo_eq_fields!(DocNoteNumbering {
    start,
    style,
    restart
});
memo_eq_fields!(DocNoteLayout {
    body_gap,
    separator_length,
    separator_width,
    separator_gap,
    note_gap,
    mark_gap
});
memo_eq_fields!(DocNotePolicy {
    footnotes,
    endnotes,
    endnote_placement,
    layout
});
