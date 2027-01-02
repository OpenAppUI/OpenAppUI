//! # Rich-document model — the block tier above [`StyledTextModel`]
//!
//! [`RichDocModel`] is the document-editor counterpart of a code buffer: an
//! ordered list of **blocks** — styled paragraphs and structural blocks —
//! each with a stable [`BlockId`] and a per-block mutation counter. It is the
//! model half of the `RichDocArea` tier (word-processor-class document
//! editors), sibling to the line tier ([`crate::LineIndex`], code editors):
//!
//! | tier      | unit of structure | unit of damage |
//! |-----------|-------------------|----------------|
//! | CodeArea  | line              | line           |
//! | RichDocArea | block             | block        |
//!
//! ## Block vocabulary
//!
//! [`DocBlock`] is a closed enum: [`DocBlock::Paragraph`] (styled text,
//! the caret-addressable kind), [`DocBlock::Rule`] (a horizontal
//! rule — an ATOMIC block: carets never rest in it, it has no
//! text, deletion removes it whole), [`DocBlock::Embed`] (an app-defined
//! atomic payload), and [`DocBlock::Table`] (a [`DocTable`] — a 2D grid
//! of styled-paragraph cells over a `SparseGridModel`). A table is ATOMIC
//! at the DOCUMENT level: the doc caret steps OVER it at block boundaries
//! and cell text does NOT stream through the doc caret (in-cell editing and
//! cell-vs-text selection modes are the widget tier's concern).
//! [`DocBlock::PageBreak`] and [`DocBlock::ColumnBreak`] are content-free
//! atomic MARKER blocks — a [`DocBreak`] each — recording where the paginated
//! view starts the next page / column; the continuous view shows a subtle
//! placeholder row, and pagination consumes them as hard break points.
//! App-defined embeds and paragraph *properties* (alignment, spacing, lists)
//! round out the shape.
//!
//! ## Invariants
//!
//! - A document always contains at least one **paragraph** (the empty
//!   document is one empty paragraph; structural blocks can never be
//!   the only content).
//! - A [`DocCaret`] always addresses a paragraph: [`RichDocModel::clamp`]
//!   resolves rule-addressed carets to the nearest paragraph (forward
//!   first, then backward), and every op clamps on entry.
//! - Every mutation bumps BOTH the touched block's `version` and the
//!   document `version`, through ONE monotonic counter — see
//!   [`RichDocModel::restore`] for why. A table structure op
//!   ([`RichDocModel::insert_row`] / [`RichDocModel::delete_col`] /
//!   [`RichDocModel::resize_col`]) is damage-scoped to the table block
//!   through the SAME `touch` SSOT, so it reflows only the table's
//!   block/row/col — never the whole document.
//! - [`BlockId`]s are unique for the life of the model and never reused.

use std::any::Any;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{CellAddr, SparseGridModel};
use openapp_paint::Color;

use crate::caret::{Affinity, BytePos};
use crate::layout_types::finite_positive_line_height;
use crate::rich_style::RichStyle;
use crate::style::TextAlign;
use crate::styled_model::{BoundaryInsertionStyle, StyledTextModel};
use crate::styled_string::{ObjectId, StyledString, OBJECT_REPLACEMENT};
use crate::TextModel;

mod cell_props;
mod table_axes;
pub use story_edit::run_query::DocLinkTarget;
mod table_geometry;
mod table_spacing;
pub use table_geometry::DocTableGeometry;
pub use table_spacing::DocTableSpacing;
mod table_borders;
pub use cell_props::{
    DocCellBorder, DocCellBorders, DocCellInsets, DocCellProps, DocCellStyleField,
    DocCellStyleFields, DocCellVerticalAlign,
};
pub use table_borders::{
    DocCellSide, DocTableBorderDefaults, DocTableBorderSegment, DocTableBoundary,
    DocTableEdgeBorders,
};
mod paragraph_batch;
mod paragraph_text;
pub(crate) mod proofing;
mod review_format;
mod story_edit;
pub use paragraph_batch::{DocParagraphBatch, DocParagraphTabChange};

pub use story_edit::formatting::{DocFormat, DocFormatError, DocFormatScope, DocPaste};
pub use story_edit::run_query::{DocCharacterScope, DocFormatValue, DocRunFormat};
mod block_commands;
mod block_movement;
pub use block_commands::{DocBlockInsert, DocBlockInsertError, DocBlockPlacement};
pub use block_movement::DocBoundarySide;
mod fields;
pub use fields::{
    DocFieldInteraction, DocFieldKind, DocFieldNumberFormat, DocPageReferenceDisplay,
    DocPageReferenceOptions, FieldInsertError, PreparedDocClip,
};
pub(crate) use fields::{NativeFieldReferenceError, NativeFieldSource, NativeFieldSourceEntry};
mod anchors;
mod follow;
pub use follow::DocMoves;
mod regions;
mod sections;
use anchors::{
    AnchorChange, AnchorStore, AnchorTextOwner, CellAnchorSplice, CellAnchorWrite,
    ParagraphAnchorStory,
};
pub use anchors::{
    AnchorError, AnchorGravity, AnchorId, AnchorState, BookmarkError, DocReferenceProvenance,
    DocStoredAnchor, DocStoredReference, DocStoredReferenceTarget, DocStoredSection,
    DocTargetGraph, DocTargetGraphError, DocTargetMapping, ReferenceError,
};
use regions::RegionStore;
pub use regions::{
    DocRegion, DocRegionSource, DocRootStoryBinding, DocRootStoryChoice, DocRootStoryPlan,
    DocStoryOccurrence, DocStoryPlanError, DocStoryRetirement, PageBodyBoundary,
    PageRegionActivation, PageRegionBinding, PageRegionOverride, PageRegionRole,
    PageRegionSettings, PageRegionVariant, RegionError, RegionId, RegionOccurrenceHint,
    RegionParagraphContent,
};
pub use sections::{
    DocSectionBlankRegions, DocSectionBreak, DocSectionCounterStart, DocSectionError,
    DocSectionFirstRegionPage, DocSectionId, DocSectionNumbering, DocSectionProperties,
    DocSectionRegionChoice, DocSectionSource, DocSectionStoryBinding, DocSectionStoryPlan,
    DocSectionStorySource,
};
mod notes;
use notes::NoteStore;
pub use notes::{
    DocEndnotePlacement, DocNoteError, DocNoteId, DocNoteKind, DocNoteLayout, DocNoteNumbering,
    DocNotePolicy, DocNoteRestart, DocNoteSource,
};
pub(crate) use notes::{NativeNoteReference, NoteReferenceOwner};
mod story_objects;
pub use story_objects::DocObjectError;
mod outline;
pub use outline::{DocOutline, DocOutlineEntry, HeadingLevel};
mod paragraph_pagination;
pub use paragraph_pagination::ParagraphPagination;
mod paragraph_formatting;
pub use paragraph_formatting::{ParagraphFormatting, ParagraphStyleField, ParagraphStyleFields};
mod run_edit;
pub use run_edit::RunEdit;
mod named_styles;
mod stored_paragraph;
pub use stored_paragraph::DocStoredParagraphBreaks;
mod lists;
use lists::ListStore;
pub use lists::{
    DocListCounterPolicy, DocListDefinition, DocListLevel, ListInstanceId, ListMarkerAlignment,
    ListMarkerGeometry,
};
mod page_counters;
use named_styles::StyleStore;
pub use named_styles::{
    CharacterStyleBinding, CharacterStyleId, DocAmbientDefaults, DocCharacterFamilyRelations,
    DocCharacterStyle, DocCharacterStyleRef, DocCharacterStyleRelations, DocDefaultsOrigin,
    DocParagraphDefaults, DocParagraphDefaultsBinding, DocParagraphFamilyRelations,
    DocParagraphStyle, DocParagraphStyleRef, DocParagraphStyleRelations, DocStyleCombination,
    DocStyleError, DocStyleFamilyPlan, DocStyleFamilyResult, DocTableStyle, DocTableStyleLook,
    DocTableStyleRegion, DocTableStyleRule, DocTableStyleText, ParagraphStyleBinding,
    ParagraphStyleId, TableStyleBinding, TableStyleId,
};
pub use page_counters::{DocPageCounter, DocPageNumberRestart, DocPageNumbering};

/// Stable identity of one block for the life of its [`RichDocModel`].
///
/// Layout caches and (future) block-selection state key on this, so it
/// survives reordering and is never reused after a merge retires it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(u64);

impl BlockId {
    /// Wraps a raw block id. The model issues real ids; this rebuilds one from its raw
    /// value, or names an id the model never issued.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// The raw value ([`Self::new`]'s inverse).
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// Stable row identity allocated by the containing document. Resolve its current
/// position before layout access; insertion and native history preserve identity,
/// and the allocator never reuses an identifier after deletion or Undo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RowId(u64);
impl RowId {
    /// The opaque identity value, suitable for stable accessibility keys.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// Stable column identity allocated by the containing document. Column positions
/// may change while addresses keep this identity; resolving an address obtains the
/// current position. Deleted or undone identifiers are never allocated again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColId(u64);
impl ColId {
    /// The opaque identity value, suitable for stable accessibility keys.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// List membership of a paragraph (slice 9). Flat v1 — nesting levels
/// ride a follow-on `level` field like the document lineage's
/// `list_level`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListStyle {
    /// Not a list item.
    #[default]
    None,
    /// Bulleted item (`•`).
    Bullet,
    /// Numbered item (`1.`, `2.`, … — numbering assigned at LAYOUT by
    /// walking consecutive numbered items; a non-numbered block resets
    /// the counter).
    Numbered,
}

/// Fixed numbering convention for a numbered-list paragraph.
///
/// [`Auto`](Self::Auto) is the legacy depth-cycled marker convention —
/// `level % 3` selects decimal → lower-alpha → lower-roman — so existing
/// documents shape byte-identically. The four fixed styles are honored at
/// EVERY depth: a [`Decimal`](Self::Decimal) item reads `1.` whether it
/// nests at level 0 or level 5 (Word/Docs "restart-style-per-paragraph"
/// parity), overriding the depth cycle entirely.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberStyle {
    /// The legacy depth-cycled convention: `level % 3` picks decimal →
    /// lower-alpha → lower-roman. The default, so untouched documents keep
    /// today's markers.
    #[default]
    Auto,
    /// Arabic numerals at every depth (`1.`, `2.`, …).
    Decimal,
    /// Lowercase letters at every depth (`a.`, `b.`, …).
    LowerAlpha,
    /// Uppercase letters at every depth (`A.`, `B.`, …).
    UpperAlpha,
    /// Lowercase Roman numerals at every depth (`i.`, `ii.`, …).
    LowerRoman,
    /// Uppercase Roman numerals (`I.`, `II.`, …).
    UpperRoman,
}

/// Paragraph before/after spacing in logical pixels, independent of line height.
/// Finite positive values are preserved; invalid or nonpositive values normalize to zero.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct ParagraphSpacing {
    /// Authored space before the paragraph, in logical pixels.
    pub before: f32,
    /// Authored space after the paragraph, in logical pixels.
    pub after: f32,
}

impl ParagraphSpacing {
    /// This value with [`Self::before`] set to `before`.
    #[must_use]
    pub fn with_before(mut self, before: f32) -> Self {
        self.before = before;
        self
    }

    /// This value with [`Self::after`] set to `after`.
    #[must_use]
    pub fn with_after(mut self, after: f32) -> Self {
        self.after = after;
        self
    }
}
impl ParagraphSpacing {
    /// Normalize public/imported components without limiting finite positive values.
    pub fn normalized(self) -> Self {
        fn nonnegative(value: f32) -> f32 {
            if value.is_finite() && value > 0.0 {
                value
            } else {
                0.0
            }
        }
        Self {
            before: nonnegative(self.before),
            after: nonnegative(self.after),
        }
    }
}

/// True-size paragraph insets in logical pixels, independent of view scale.
/// Finite signed distances are preserved; nonfinite components normalize to zero.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct ParagraphIndents {
    /// Physical left inset from the containing body column or padded cell.
    pub left: f32,
    /// Physical right inset from the containing body column or padded cell.
    pub right: f32,
    /// First-line delta from logical inline-start; negative means hanging.
    pub first_line: f32,
}

impl ParagraphIndents {
    /// This value with [`Self::left`] set to `left`.
    #[must_use]
    pub fn with_left(mut self, left: f32) -> Self {
        self.left = left;
        self
    }

    /// This value with [`Self::right`] set to `right`.
    #[must_use]
    pub fn with_right(mut self, right: f32) -> Self {
        self.right = right;
        self
    }

    /// This value with [`Self::first_line`] set to `first_line`.
    #[must_use]
    pub fn with_first_line(mut self, first_line: f32) -> Self {
        self.first_line = first_line;
        self
    }
}
impl ParagraphIndents {
    /// Normalize nonfinite public or imported components without changing finite values.
    pub fn normalized(self) -> Self {
        fn finite(value: f32) -> f32 {
            if value.is_finite() {
                value
            } else {
                0.0
            }
        }
        Self {
            left: finite(self.left),
            right: finite(self.right),
            first_line: finite(self.first_line),
        }
    }
}

/// Paragraph-level properties (alignment, font size, list state, line
/// spacing, numbering convention). A split copies the head's props to the
/// tail (the document convention — list items CONTINUE through Enter).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ParagraphProps {
    /// Native overflow policy, inherited through named/document/direct source.
    pub overflow_wrap: crate::OverflowWrap,
    /// Horizontal alignment of the paragraph's lines.
    pub align: TextAlign,
    /// Paragraph-level font-size override in logical px (`None` =
    /// inherit the widget base size). This visual paragraph base is independent
    /// of semantic [`Self::heading`]; per-run overrides layer on top.
    pub font_size: Option<f32>,
    /// List membership (bullet / numbered / none).
    pub list: ListStyle,
    /// Nesting depth of a list item (0 = top level; meaningless when
    /// `list == None`). Clamped to [`MAX_LIST_LEVEL`] by the indent
    /// ops; layout indents `(level+1) × 28` logical pixels.
    pub list_level: u8,
    /// Line-spacing multiplier on the NATURAL line advance (Word parity:
    /// `2.0` = truly double). `1.0` (the default) maps to "no override",
    /// so default shaping stays byte-identical.
    ///
    /// This field is `pub`, so callers can plant a non-finite / `<= 0`
    /// value; [`RichDocModel::set_line_spacing`] normalizes on entry via
    /// the [`finite_positive_line_height`]
    /// SSOT, and the layout side re-routes defensively.
    pub line_spacing: f32,
    /// Fixed numbering convention for a numbered-list paragraph
    /// ([`NumberStyle::Auto`] = today's depth-cycled markers).
    pub number_style: NumberStyle,
    /// Explicit native sequence identity. None keeps legacy contiguous-story lists.
    pub list_instance: Option<ListInstanceId>,
    /// Restart this level at a positive value on this original paragraph.
    /// None continues its native instance (or the legacy story sequence).
    pub list_start: Option<std::num::NonZeroU32>,
    /// Independent label placement. None preserves the native 28-unit gutter.
    /// Text insets, first-line and tab/separator behavior remain independent.
    pub list_marker: Option<ListMarkerGeometry>,
    /// Paragraph insets; native commands and body-property imports normalize them.
    /// Raw public cell imports are hardened by the shared layout boundary.
    pub indents: ParagraphIndents,
    /// Semantic heading level, independent of visual font size or named styling.
    pub heading: Option<HeadingLevel>,
    /// Authored before/after spacing, normalized by the native import contract.
    pub spacing: ParagraphSpacing,
    /// Constraints applied to original native lines during pagination.
    pub pagination: ParagraphPagination,
}

impl ParagraphProps {
    /// Set the retained native overflow wrap policy.
    #[must_use]
    pub fn with_overflow_wrap(mut self, value: crate::OverflowWrap) -> Self {
        self.overflow_wrap = value;
        self
    }

    /// This value with [`Self::align`] set to `align`.
    #[must_use]
    pub fn with_align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// This value with [`Self::font_size`] set to `font_size`.
    #[must_use]
    pub fn with_font_size(mut self, font_size: Option<f32>) -> Self {
        self.font_size = font_size;
        self
    }

    /// This value with [`Self::list`] set to `list`.
    #[must_use]
    pub fn with_list(mut self, list: ListStyle) -> Self {
        self.list = list;
        self
    }

    /// This value with [`Self::list_level`] set to `list_level`.
    #[must_use]
    pub fn with_list_level(mut self, list_level: u8) -> Self {
        self.list_level = list_level;
        self
    }

    /// This value with [`Self::line_spacing`] set to `line_spacing`.
    #[must_use]
    pub fn with_line_spacing(mut self, line_spacing: f32) -> Self {
        self.line_spacing = line_spacing;
        self
    }

    /// This value with [`Self::number_style`] set to `number_style`.
    #[must_use]
    pub fn with_number_style(mut self, number_style: NumberStyle) -> Self {
        self.number_style = number_style;
        self
    }

    /// This value with [`Self::list_instance`] set to `list_instance`.
    #[must_use]
    pub fn with_list_instance(mut self, list_instance: Option<ListInstanceId>) -> Self {
        self.list_instance = list_instance;
        self
    }

    /// This value with [`Self::list_start`] set to `list_start`.
    #[must_use]
    pub fn with_list_start(mut self, list_start: Option<std::num::NonZeroU32>) -> Self {
        self.list_start = list_start;
        self
    }

    /// Set independent list marker geometry; None restores the stock gutter.
    #[must_use]
    pub fn with_list_marker(mut self, geometry: Option<ListMarkerGeometry>) -> Self {
        self.list_marker = geometry;
        self
    }

    /// This value with [`Self::indents`] set to `indents`.
    #[must_use]
    pub fn with_indents(mut self, indents: ParagraphIndents) -> Self {
        self.indents = indents;
        self
    }

    /// This value with [`Self::heading`] set to `heading`.
    #[must_use]
    pub fn with_heading(mut self, heading: Option<HeadingLevel>) -> Self {
        self.heading = heading;
        self
    }

    /// This value with [`Self::spacing`] set to `spacing`.
    #[must_use]
    pub fn with_spacing(mut self, spacing: ParagraphSpacing) -> Self {
        self.spacing = spacing;
        self
    }

    /// This value with [`Self::pagination`] set to `pagination`.
    #[must_use]
    pub fn with_pagination(mut self, pagination: ParagraphPagination) -> Self {
        self.pagination = pagination;
        self
    }
}

/// Single-paragraph admission excludes all engine hard separators. Original-source
/// restore explicitly opts out with DocStoredParagraphBreaks::Preserve.
fn valid_paragraph_text(text: &str, breaks: DocStoredParagraphBreaks) -> bool {
    admit_paragraph_text(text, breaks).is_ok()
}

/// A plain paragraph door refused the text it was handed.
///
/// `CellParagraph::with_text` holds exactly one paragraph, so text that
/// contains a hard paragraph break (a line feed, a carriage return or a
/// paragraph separator) is refused with the byte position of the first break.
/// Split the text there, or hand it to `CellParagraph::with_text_and_breaks`
/// with `DocStoredParagraphBreaks::Preserve` to keep the breaks inside the
/// one paragraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocParagraphTextError {
    /// The text holds an engine hard separator (LF, CR, U+2028, U+2029) at this
    /// byte; one stored paragraph holds none. Split the text, or restore it as
    /// original source with [`DocStoredParagraphBreaks::Preserve`].
    HardBreak {
        /// Byte offset of the first separator.
        at: BytePos,
    },
}
impl std::fmt::Display for DocParagraphTextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HardBreak { at } => {
                write!(f, "paragraph text holds a hard separator at byte {}", at.0)
            }
        }
    }
}
impl std::error::Error for DocParagraphTextError {}

/// Admit text for ONE stored paragraph: `Preserve` keeps native breaks verbatim,
/// `Reject` names the first separator. Never a panic.
pub(crate) fn admit_paragraph_text(
    text: &str,
    breaks: DocStoredParagraphBreaks,
) -> Result<(), DocParagraphTextError> {
    if breaks == DocStoredParagraphBreaks::Preserve {
        return Ok(());
    }
    match text.find(crate::is_hard_break) {
        Some(at) => Err(DocParagraphTextError::HardBreak { at: BytePos(at) }),
        None => Ok(()),
    }
}

/// The pieces of `text` between engine hard separators, CR LF counting once.
/// Always at least one piece; no piece holds a separator.
pub(crate) fn split_hard_breaks(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        if !crate::is_hard_break(ch) {
            continue;
        }
        pieces.push(&text[start..at]);
        let mut end = at + ch.len_utf8();
        if ch == '\r'
            && let Some(&(next_at, '\n')) = chars.peek()
        {
            end = next_at + 1;
            chars.next();
        }
        start = end;
    }
    pieces.push(&text[start..]);
    pieces
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParagraphAdmission {
    EffectiveWrite,
    NamedDefinition,
    OriginalSource,
}

impl ParagraphProps {
    /// Admit and normalize an effective paragraph write. Font sizes have no
    /// repair value; the established component owners normalize other groups.
    fn validated(self) -> Result<Self, DocStyleError> {
        self.admitted(ParagraphAdmission::EffectiveWrite)
    }
    /// A complete saved paragraph retains raw inheritance intent. Reject values
    /// that would require numeric repair before allocating or adopting banks.
    fn admitted(self, intent: ParagraphAdmission) -> Result<Self, DocStyleError> {
        if !self.font_size.is_none_or(|v| v.is_finite() && v > 0.0) {
            return Err(DocStyleError::InvalidDefinition);
        }
        if intent != ParagraphAdmission::EffectiveWrite {
            if (intent == ParagraphAdmission::OriginalSource && self.list_level > MAX_LIST_LEVEL)
                || !self.line_spacing.is_finite()
                || self.line_spacing <= 0.0
                || !self.spacing.before.is_finite()
                || self.spacing.before < 0.0
                || !self.spacing.after.is_finite()
                || self.spacing.after < 0.0
                || self
                    .list_marker
                    .is_some_and(|value| !value.offset.is_finite())
                || !self.indents.left.is_finite()
                || !self.indents.right.is_finite()
                || !self.indents.first_line.is_finite()
                || self.pagination.orphan_lines == 0
                || self.pagination.widow_lines == 0
            {
                return Err(DocStyleError::InvalidDefinition);
            }
        }
        if intent == ParagraphAdmission::OriginalSource {
            Ok(self)
        } else {
            Ok(self.normalized())
        }
    }
}

impl ParagraphProps {
    // One paragraph import normalization for body and cell formatting.
    fn normalized(mut self) -> Self {
        self.list_level = self.list_level.min(MAX_LIST_LEVEL);
        if self.list == ListStyle::None {
            self.list_level = 0;
        }
        self.line_spacing = finite_positive_line_height(Some(self.line_spacing)).unwrap_or(1.0);
        self.list_marker = self.list_marker.map(ListMarkerGeometry::normalized);
        self.indents = self.indents.normalized();
        self.spacing = self.spacing.normalized();
        self.pagination = self.pagination.normalized();
        self
    }
}

impl Default for ParagraphProps {
    /// Manual (not derived): the derived `f32::default()` is `0.0`, which
    /// would corrupt `line_spacing`. `1.0` is the no-override multiplier
    /// (byte-identical default shaping); every other field matches the
    /// former derive.
    fn default() -> Self {
        Self {
            overflow_wrap: crate::OverflowWrap::Normal,
            align: TextAlign::default(),
            font_size: None,
            list: ListStyle::None,
            list_level: 0,
            line_spacing: 1.0,
            number_style: NumberStyle::Auto,
            list_instance: None,
            list_start: None,
            list_marker: None,
            indents: ParagraphIndents::default(),
            heading: None,
            spacing: ParagraphSpacing::default(),
            pagination: ParagraphPagination::default(),
        }
    }
}

/// Deepest list nesting the indent ops allow (the document lineage's
/// practical bound; Tab past it is a no-op).
pub const MAX_LIST_LEVEL: u8 = 7;

/// The upper ceiling on [`PageSetup::column_count`] enforced by
/// [`RichDocModel::set_page_setup`] (the FLOOR is `1`).
///
/// A word processor's realistic column count is a handful (Word/LibreOffice
/// cap user entry in the low dozens; a broadsheet newspaper is ~12), so `64`
/// sits comfortably above any genuine multi-column layout while keeping every
/// per-column walk trivially bounded. Without a ceiling a pathological write
/// (`column_count = 1_000_000`) is stored verbatim and then paid for on EVERY
/// frame + hit-test: the paged widget iterates `0..column_count` per page in its
/// paint / resolve / caret-banding walks, and the P2 carve's `advance_column`
/// chain steps a column at a time — all O(column_count). At `64` a column is
/// already sub-point-wide on any real page (each column floors at `>= 1.0` in
/// [`PageSetup::column_width`]), so the ceiling costs no legitimate layout.
///
/// [`RichDocModel::set_page_setup`] REPAIRS an over-count write (clamps to this
/// value and returns `true`) rather than rejecting it — mirroring the
/// `column_count == 0 -> 1` floor repair and the [`MAX_LIST_LEVEL`] clamp idiom;
/// only genuinely-unusable geometry (non-finite / non-positive extents) rejects.
pub const MAX_COLUMN_COUNT: u32 = 64;

/// One boolean run-format axis for [`RichDocModel::toggle_run_format`]
/// (the ⌘B/I/U/⌘⇧X + super/subscript vocabulary — the SIX bool flags
/// [`RichStyle`] carries; the VALUED attributes color/link/highlight/
/// family/size have no toggle semantics and ride the `set_run_*` ops).
///
/// [`Superscript`](Self::Superscript) and [`Subscript`](Self::Subscript)
/// are MUTUALLY EXCLUSIVE on apply: `Self::put``(_, true)` for one clears
/// the other (the exclusion lives in the model op so every consumer inherits
/// it), matching the shaper's "superscript wins if both are set" backstop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RunFormat {
    /// `RichStyle::bold`.
    Bold,
    /// `RichStyle::italic`.
    Italic,
    /// `RichStyle::underline`.
    Underline,
    /// `RichStyle::strikethrough`.
    Strikethrough,
    /// `RichStyle::superscript`. Setting it clears `subscript`.
    Superscript,
    /// `RichStyle::subscript`. Setting it clears `superscript`.
    Subscript,
}

impl RunFormat {
    fn get(self, s: &RichStyle) -> bool {
        let effective = s.effective();
        let s = &effective;
        match self {
            RunFormat::Bold => s.bold,
            RunFormat::Italic => s.italic,
            RunFormat::Underline => s.underline,
            RunFormat::Strikethrough => s.strikethrough,
            RunFormat::Superscript => s.superscript,
            RunFormat::Subscript => s.subscript,
        }
    }

    /// Set this axis to `v`. Setting `Superscript`/`Subscript` to `true`
    /// clears the sibling script flag (mutual exclusion — decision 3); clearing
    /// either script flag leaves the sibling untouched.
    fn field(self) -> crate::RunStyleField {
        match self {
            Self::Bold => crate::RunStyleField::Bold,
            Self::Italic => crate::RunStyleField::Italic,
            Self::Underline => crate::RunStyleField::Underline,
            Self::Strikethrough => crate::RunStyleField::Strikethrough,
            Self::Superscript => crate::RunStyleField::Superscript,
            Self::Subscript => crate::RunStyleField::Subscript,
        }
    }
    fn put(self, s: &mut RichStyle, v: bool) {
        match self {
            RunFormat::Bold => s.bold = v,
            RunFormat::Italic => s.italic = v,
            RunFormat::Underline => s.underline = v,
            RunFormat::Strikethrough => s.strikethrough = v,
            RunFormat::Superscript => {
                s.superscript = v;
                if v {
                    s.subscript = false;
                }
            }
            RunFormat::Subscript => {
                s.subscript = v;
                if v {
                    s.superscript = false;
                }
            }
        }
    }

    /// Toggle this axis on `s` — the atomic operation
    /// [`RichDocModel::toggle_run_format`] chooses from its effective range vote.
    /// This single-style form uses the same [`RunEdit`] policy, including named
    /// defaults, explicit Off intent, and script mutual exclusion. It is used
    /// for collapsed-caret pending read-back without editing the document.
    pub fn apply_toggle(self, s: &mut RichStyle) {
        let _ = RunEdit::Toggle(self).apply(s);
    }

    /// This axis's RAW flag on `s` — the stored field, with no named-style
    /// resolution (compare [`RichDocModel::span_run_format`]'s effective
    /// read-back).
    pub fn is_set_in(self, s: &RichStyle) -> bool {
        match self {
            RunFormat::Bold => s.bold,
            RunFormat::Italic => s.italic,
            RunFormat::Underline => s.underline,
            RunFormat::Strikethrough => s.strikethrough,
            RunFormat::Superscript => s.superscript,
            RunFormat::Subscript => s.subscript,
        }
    }

    /// Whether this axis is one of the two mutually exclusive script flags
    /// ([`Self::Superscript`], [`Self::Subscript`]).
    pub fn is_script(self) -> bool {
        match self {
            RunFormat::Superscript | RunFormat::Subscript => true,
            RunFormat::Bold
            | RunFormat::Italic
            | RunFormat::Underline
            | RunFormat::Strikethrough => false,
        }
    }
}

/// Tri-state read-back of one [`RunFormat`] axis over a span — the
/// toolbar-reflection domain ([`RichDocModel::span_run_format`]).
/// `Mixed` is the honest answer for a selection whose characters
/// disagree on the axis; a toggle over such a span SETS (the engine's
/// all-set→clear convention), which [`Self::is_on`] mirrors by reading
/// `Mixed` as un-pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatState {
    /// No character in the span carries the flag.
    Off,
    /// Every character in the span carries the flag.
    On,
    /// The span mixes flagged and unflagged characters.
    Mixed,
}

impl FormatState {
    /// The toolbar-button pressed state: `On` only. A `Mixed` span
    /// reads un-pressed because toggling it SETS the flag.
    pub fn is_on(self) -> bool {
        matches!(self, FormatState::On)
    }

    /// True only for the mixed state (toolbars render indeterminate).
    pub fn is_mixed(self) -> bool {
        matches!(self, FormatState::Mixed)
    }

    /// Lift a single character's flag into the tri-state domain
    /// (collapsed carets are never mixed).
    pub fn from_flag(set: bool) -> Self {
        if set {
            FormatState::On
        } else {
            FormatState::Off
        }
    }
}

/// Tri-state read-back of one VALUED run attribute over a span — the
/// toolbar-reflection domain for color / highlight / link / font-family /
/// font-size (the `span_run_*` reads: [`RichDocModel::span_run_color`] and
/// friends). The `FormatState` analog for attributes that carry a VALUE rather
/// than a bool: the toolbar needs to know both *whether* the span agrees and,
/// when it does, *what* the agreed value is (to render the current swatch /
/// size).
///
/// `T` is the attribute's own value type — e.g. `Option<Color>` for color
/// (where `Uniform(None)` = the whole span is uniformly un-colored, and
/// `Uniform(Some(c))` = uniformly color `c`), `Option<f32>` for font size,
/// `Option<String>` for link/family. Only the TEXT characters vote; a run that
/// is entirely inline-object bytes contributes nothing (mirroring
/// [`RichDocModel::span_run_format`]).
#[derive(Debug, Clone, PartialEq)]
pub enum SpanValue<T> {
    /// The span holds no styled text characters at all (collapsed, or
    /// atomic/empty-slice/object-only) — the caller falls back to its caret
    /// convention. Mirrors `span_run_format`'s `None`.
    Empty,
    /// Every voting character carries the SAME value `T`.
    Uniform(T),
    /// The span's characters disagree on this attribute.
    Mixed,
}

impl<T> SpanValue<T> {
    /// The agreed value, or `None` when the span is `Empty` or `Mixed`.
    pub fn uniform(self) -> Option<T> {
        match self {
            SpanValue::Uniform(v) => Some(v),
            _ => None,
        }
    }

    /// True only for the mixed state (toolbars render indeterminate).
    pub fn is_mixed(&self) -> bool {
        matches!(self, SpanValue::Mixed)
    }

    /// True only for the empty state (no styled characters voted).
    pub fn is_empty(&self) -> bool {
        matches!(self, SpanValue::Empty)
    }
}

/// One block-level paragraph: a [`StyledString`] plus identity and a
/// mutation counter. (`Clone` serves the undo snapshot — identity
/// clones with it; [`RichDocModel::restore`] re-stamps versions.)
#[derive(Debug, Clone)]
pub struct DocParagraph {
    id: BlockId,
    formatting: ParagraphFormatting,
    /// Paragraph-level properties (alignment …).
    props: ParagraphProps,
    /// Per-paragraph mutation counter — bumped by every edit that
    /// touches this paragraph's text or styles. Cache-key half of the
    /// block-granular damage story.
    version: u64,
    /// The paragraph's styled text. Read access is public via
    /// [`Self::text`]; mutations go through [`RichDocModel`] ops so the
    /// version counters stay honest.
    text: paragraph_text::ParagraphText,
    /// **Lane-A closer — the text's length in Unicode scalar values, cached**
    /// and keyed on [`Self::version`] (the counter every text / style edit
    /// bumps through `RichDocModel::touch` — the key the block layout cache
    /// reads). Read through [`Self::usv_len`]; a stale key recounts this one
    /// block. Lets a document caret's global USV offset be a prefix sum over
    /// blocks (O(blocks)), never a count over the document's characters.
    usv_len: core::cell::Cell<Option<(u64, usize)>>,
}

impl DocParagraph {
    /// The block's stable identity.
    pub fn id(&self) -> BlockId {
        self.id
    }

    /// The per-paragraph mutation counter.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Read access to the styled text.
    pub fn text(&self) -> &StyledString {
        &self.text
    }

    /// Byte length of the paragraph text.
    pub fn len(&self) -> BytePos {
        self.text.len()
    }

    /// **Length of the paragraph text in Unicode scalar values** (lane-A
    /// closer). O(1) while [`Self::version`] is the one it was counted at;
    /// after an edit to THIS paragraph it recounts this paragraph's text once.
    pub fn usv_len(&self) -> usize {
        if let Some((version, len)) = self.usv_len.get() {
            if version == self.version {
                return len;
            }
        }
        note_usv_recount();
        let len = self.text.as_str().chars().count();
        self.usv_len.set(Some((self.version, len)));
        len
    }

    /// **Test-support only.** Read and reset how many paragraph USV lengths
    /// were (re)counted since the last call — the cost pin of the document
    /// caret's global USV offset (count work, not time).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn take_usv_recounts_for_test() -> usize {
        USV_RECOUNTS.with(|c| c.replace(0))
    }

    /// True when the paragraph holds no text.
    pub fn is_empty(&self) -> bool {
        self.text.len().0 == 0
    }

    /// Named defaults and direct intent stored on this native paragraph.
    pub fn formatting(&self) -> &ParagraphFormatting {
        &self.formatting
    }

    /// Current named defaults below direct and legacy authored properties.
    pub fn effective_props(&self) -> ParagraphProps {
        self.formatting.effective(self.props)
    }

    /// Authored paragraph-level properties; use effective_props for rendering.
    pub fn props(&self) -> ParagraphProps {
        self.props
    }
}

/// A horizontal rule — the first structural (non-text, atomic) block.
/// No caret positions exist inside it; it is selected/deleted whole.
#[derive(Debug, Clone)]
pub struct DocRule {
    id: BlockId,
    version: u64,
}

impl DocRule {
    /// The block's stable identity.
    pub fn id(&self) -> BlockId {
        self.id
    }

    /// The block's mutation counter (rules never mutate content, but
    /// [`RichDocModel::restore`] re-stamps them like every block).
    pub fn version(&self) -> u64 {
        self.version
    }
}

/// A forced break marker — the pagination vocabulary's (P1) content-free
/// atomic block, carried by both [`DocBlock::PageBreak`] and
/// [`DocBlock::ColumnBreak`]. Like a rule it holds no text and no caret
/// position — selected/deleted whole, skipped by arrows and find /
/// spellcheck (it contributes an empty line to
/// [`RichDocModel::full_text`]). The continuous view renders a subtle
/// placeholder row (14 logical pixels tall); pagination consumes the block
/// as a hard break point.
#[derive(Debug, Clone)]
pub struct DocBreak {
    id: BlockId,
    version: u64,
}

impl DocBreak {
    /// The block's stable identity.
    pub fn id(&self) -> BlockId {
        self.id
    }

    /// The block's mutation counter (breaks never mutate content, but
    /// [`RichDocModel::restore`] re-stamps them like every block).
    pub fn version(&self) -> u64 {
        self.version
    }
}

/// Which break a [`DocBreak`]-carrying block is — the payload-free tag a
/// consumer (the clipboard carrier, the P2 pagination engine) passes
/// around when the block itself is out of reach. Read off a block via
/// [`DocBlock::break_kind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocBreakKind {
    /// A forced page break ([`DocBlock::PageBreak`]).
    Page,
    /// A forced column break ([`DocBlock::ColumnBreak`]).
    Column,
}

/// Active original embed sizing source. Explicit boxes retain stretch behavior;
/// ScaleDown is resolved against the actual destination before atomic placement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DocEmbedSizing {
    /// Legacy renderer-measured height at available width.
    Measured,
    /// Authored dimensions, independent of the payload's natural aspect ratio.
    Explicit(Size),
    /// Natural dimensions, uniformly reduced to available width, never enlarged.
    /// The full destination width is used, not the leftover vertical band.
    ScaleDown(Size),
}
/// Single authored horizontal placement source. Relative alignment consumes only
/// the canonical Alignment horizontal axis; its vertical component is inert.
/// Logical Start/End resolve against the destination direction. Measured/full
/// width boxes have no spare band; oversized boxes use the existing clamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DocEmbedPlacement {
    /// Legacy physical offset from the destination's left edge.
    Offset(f32),
    /// Alignment relative to the actual destination column after sizing.
    Relative(openapp_geo::Alignment),
}
impl DocEmbedPlacement {
    /// Resolve using the shared alignment/BiDi owner and legacy band clamp.
    pub fn resolved_offset(
        self,
        wrap: f32,
        width: f32,
        direction: openapp_geo::LayoutDirection,
    ) -> f32 {
        let spare = (wrap - width).max(0.0);
        match self {
            Self::Offset(x) => x.clamp(0.0, spare),
            Self::Relative(alignment) => alignment
                .resolve_directed(
                    Size {
                        width: wrap,
                        height: 0.0,
                    },
                    Size { width, height: 0.0 },
                    direction,
                )
                .x
                .clamp(0.0, spare),
        }
    }
}
/// An app-defined embedded block (image / table / chart / callout —
/// slice 7's open seam): a type-erased payload the app's
/// [`crate::DocEmbedRenderer`] measures and paints. Atomic like a
/// rule: caret-free, selected/deleted whole.
///
/// # Payload is immutable by contract; geometry lives here
///
/// The payload is SHARED (`Rc`) and **immutable by contract**: the ONLY
/// undo-correct way to change it is [`RichDocModel::replace_embed_payload`],
/// which swaps the whole `Rc` under a version bump so a
/// [`crate::DocHistory`] snapshot (a `model.clone()`) keeps the old `Rc` and
/// undo genuinely restores it. In-place interior mutation of the payload sits
/// OUTSIDE history by construction — snapshots share the same `Rc`, so a
/// mutation is visible through every snapshot at once and can never be undone.
///
/// The user-draggable **display geometry** — the display box size
/// ([`display`](Self::display)) and its horizontal offset from the content
/// left edge ([`x_offset`](Self::x_offset)) — is framework-owned here rather
/// than buried in the opaque payload, precisely so it round-trips through the
/// derived [`Clone`] and therefore through every history snapshot
/// automatically. The set ops ([`RichDocModel::set_embed_display`] /
/// [`RichDocModel::set_embed_x_offset`]) are the undoable route to change it.
/// Original atomic payload and its single active retained sizing source.
#[derive(Clone)]
pub struct DocEmbed {
    id: BlockId,
    version: u64,
    payload: Rc<dyn Any>,
    /// User-set display box size in logical px, or `None` for
    /// renderer-measured (today's behavior). Sanitized at the model boundary:
    /// [`RichDocModel::set_embed_display`] rejects a non-finite / `<= 0`
    /// width or height, so a stored `Some` is always a finite, positive box.
    sizing: DocEmbedSizing,
    /// Horizontal offset of the display box from the content left edge, in
    /// logical px (`0.0` = flush left; negatives shift left of it). Sanitized:
    /// [`RichDocModel::set_embed_x_offset`] rejects a non-finite value.
    placement: DocEmbedPlacement,
}

impl DocEmbed {
    /// The block's stable identity.
    pub fn id(&self) -> BlockId {
        self.id
    }

    /// The block's mutation counter.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The app-defined payload (downcast with `Any`).
    pub fn payload(&self) -> &Rc<dyn Any> {
        &self.payload
    }

    /// The user-set display box size, or `None` when the embed is
    /// renderer-measured (the default). Set through
    /// [`RichDocModel::set_embed_display`]; a stored `Some` is always a
    /// finite, positive box (garbage is rejected at the model boundary).
    pub fn display(&self) -> Option<Size> {
        match self.sizing {
            DocEmbedSizing::Explicit(size) => Some(size),
            _ => None,
        }
    }

    /// The display box's horizontal offset from the content left edge, in
    /// logical px (`0.0` by default). Set through
    /// [`RichDocModel::set_embed_x_offset`]; always finite (garbage is
    /// rejected at the model boundary).
    pub fn x_offset(&self) -> f32 {
        match self.placement {
            DocEmbedPlacement::Offset(x) => x,
            DocEmbedPlacement::Relative(_) => 0.0,
        }
    }
    /// Exact authored horizontal placement, orthogonal to sizing and payload.
    pub fn placement(&self) -> DocEmbedPlacement {
        self.placement
    }
}

impl std::fmt::Debug for DocEmbed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocEmbed")
            .field("id", &self.id)
            .field("version", &self.version)
            .field("sizing", &self.sizing)
            .field("placement", &self.placement)
            .finish_non_exhaustive()
    }
}

/// One cell of a [`DocTable`] — the **styled-paragraph fast path** (the
/// doc-table cell kind). A cell is a mini-document: a
/// `Vec` of [`CellParagraph`]s, each carrying the same content a
/// [`DocParagraph`] block does (a [`StyledString`] plus its
/// [`ParagraphProps`]), so a cell hosts multi-paragraph rich text with the
/// identical run-styling + alignment surface per paragraph.
///
/// `Value` / `Widget` cell kinds ([`openapp_model::CellContent`]) are the
/// `SheetView` (GR6) concern, NOT `DocTable`'s (a doc-tier table is always a
/// grid of styled paragraphs). Because `DocTable` names this concrete cell
/// type as its grid's `Cell`, the model tier stays content-agnostic (GR1's
/// `type Cell`) while the doc-tier consumer owns the payload shape.
///
/// # Multi-paragraph cells
///
/// A cell is a **mini-document**: its content is a `Vec` of [`CellParagraph`]s
/// (the consumer's DOCX importer produces multi-paragraph table cells, which a
/// single-paragraph cell would flatten lossily). The default is exactly one
/// empty paragraph; an EMPTY `paras` vec is tolerated everywhere as if it were
/// one empty paragraph (the field is public — every reader hardens against it).
/// A cell's flat text is its paragraphs' texts `\n`-joined — see
/// [`Self::flat_text`], the SSOT every doc-tier cell-text read routes through.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct StyledParagraphCell {
    /// Authored cell-container properties, independent of paragraph text.
    pub props: DocCellProps,
    /// The cell's paragraphs (a mini-document). Default = exactly one empty
    /// paragraph; an empty vec reads as one empty paragraph everywhere.
    pub paras: Vec<CellParagraph>,
}

impl StyledParagraphCell {
    /// This value with [`Self::props`] set to `props`.
    #[must_use]
    pub fn with_props(mut self, props: DocCellProps) -> Self {
        self.props = props;
        self
    }

    /// This value with [`Self::paras`] set to `paras`.
    #[must_use]
    pub fn with_paras(mut self, paras: Vec<CellParagraph>) -> Self {
        self.paras = paras;
        self
    }
}

impl Default for StyledParagraphCell {
    /// A cell with exactly one empty paragraph (NOT an empty `paras` vec).
    fn default() -> Self {
        Self {
            props: DocCellProps::default(),
            paras: vec![CellParagraph::default()],
        }
    }
}

/// One paragraph of a multi-paragraph [`StyledParagraphCell`] — the per-cell
/// analog of a [`DocParagraph`]: a [`StyledString`] plus its
/// [`ParagraphProps`]. A cell is a mini-document (the consumer's DOCX importer
/// produces multi-paragraph table cells), so its content is a *vector* of
/// these; a single-paragraph cell is the `paras.len() == 1` case.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct CellParagraph {
    /// Named paragraph defaults and explicit direct property intent.
    pub formatting: ParagraphFormatting,
    /// Paragraph-level properties (alignment, font-size override, list
    /// state) — the per-paragraph analog of [`DocParagraph::props`].
    pub props: ParagraphProps,
    /// The paragraph's styled text — the per-paragraph analog of
    /// [`DocParagraph::text`].
    pub text: StyledString,
}

impl CellParagraph {
    /// This value with [`Self::formatting`] set to `formatting`.
    #[must_use]
    pub fn with_formatting(mut self, formatting: ParagraphFormatting) -> Self {
        self.formatting = formatting;
        self
    }

    /// This value with [`Self::props`] set to `props`.
    #[must_use]
    pub fn with_props(mut self, props: ParagraphProps) -> Self {
        self.props = props;
        self
    }

    /// This value with [`Self::text`] set to `text`. One paragraph holds no engine
    /// hard separator: text that carries one is refused, never split or stripped
    /// (split it first, or restore it with [`Self::with_text_and_breaks`]).
    ///
    /// # Errors
    /// [`DocParagraphTextError::HardBreak`] when `text` holds a separator.
    pub fn with_text(self, text: StyledString) -> Result<Self, DocParagraphTextError> {
        self.with_text_and_breaks(text, DocStoredParagraphBreaks::Reject)
    }
    /// Set original paragraph text with explicit hard-break preservation intent.
    ///
    /// # Errors
    /// [`DocParagraphTextError::HardBreak`] when `breaks` is `Reject` and `text`
    /// holds a separator.
    pub fn with_text_and_breaks(
        mut self,
        text: StyledString,
        breaks: DocStoredParagraphBreaks,
    ) -> Result<Self, DocParagraphTextError> {
        admit_paragraph_text(text.as_str(), breaks)?;
        self.text = text;
        Ok(self)
    }
}

impl CellParagraph {
    /// Current named defaults below direct and legacy authored properties.
    pub fn effective_props(&self) -> ParagraphProps {
        self.formatting.effective(self.props)
    }
}

impl StyledParagraphCell {
    /// A cell seeded with `text`, all of it carrying `style`, default props. Text
    /// that holds engine hard separators becomes consecutive paragraphs, one per
    /// piece (CR LF counts once), the way typed input splits; nothing is dropped.
    pub fn with_text(text: impl Into<String>, style: RichStyle) -> Self {
        Self::with_text_and_breaks(text, style, DocStoredParagraphBreaks::Reject)
    }
    /// Seed original-source paragraphs with explicit separator intent: `Preserve`
    /// keeps every native hard break inside ONE paragraph without changing bytes;
    /// `Reject` splits at them into consecutive paragraphs.
    pub fn with_text_and_breaks(
        text: impl Into<String>,
        style: RichStyle,
        breaks: DocStoredParagraphBreaks,
    ) -> Self {
        let text = text.into();
        let pieces: Vec<&str> = if breaks == DocStoredParagraphBreaks::Preserve {
            vec![text.as_str()]
        } else {
            split_hard_breaks(&text)
        };
        Self {
            props: DocCellProps::default(),
            paras: pieces
                .into_iter()
                .map(|piece| CellParagraph {
                    formatting: Default::default(),
                    props: ParagraphProps::default(),
                    text: StyledString::with_text(piece, style.clone()),
                })
                .collect(),
        }
    }

    /// The cell's **flat text** — its paragraphs' texts `\n`-joined. The SSOT
    /// every doc-tier cell-text read routes through
    /// ([`RichDocModel::block_flat_text`] / [`RichDocModel::cell_caret_at_flat`]
    /// / a11y cell-name emission), so a cell contributes a contiguous
    /// flat-offset span whose intra-cell paragraph boundaries are single-byte
    /// `\n` joins (mirroring the inter-cell join in
    /// [`RichDocModel::block_flat_text`]).
    ///
    /// An EMPTY `paras` (tolerated — `paras` is a public field) reads as one
    /// empty paragraph, i.e. the empty string.
    pub fn flat_text(&self) -> String {
        if self.paras.is_empty() {
            return String::new();
        }
        let mut out = String::new();
        for (i, p) in self.paras.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(p.text.as_str());
        }
        out
    }

    /// The byte length of [`Self::flat_text`], computed WITHOUT materializing
    /// the string (`Σ` per-paragraph byte lengths `+ (n − 1)` single-byte `\n`
    /// joins). An empty `paras` reads as `0`.
    pub fn flat_len(&self) -> usize {
        if self.paras.is_empty() {
            return 0;
        }
        let joins = self.paras.len() - 1;
        self.paras
            .iter()
            .map(|p| p.text.as_str().len())
            .sum::<usize>()
            + joins
    }

    /// Resolve a joined-flat byte `offset` (into [`Self::flat_text`]) to the
    /// `(paragraph index, byte offset within that paragraph)` it lands in — the
    /// editing-tier inverse of the `\n`-join layout. An offset landing on an
    /// intra-cell `\n` join resolves to the END of the paragraph before it;
    /// an offset past the flat end clamps to the last paragraph's end. A
    /// non-char-boundary offset snaps back to the nearest boundary. An empty
    /// `paras` resolves any offset to `(0, BytePos(0))`.
    pub fn resolve_flat(&self, offset: usize) -> (usize, BytePos) {
        if self.paras.is_empty() {
            return (0, BytePos(0));
        }
        let n = self.paras.len();
        let mut local = offset;
        for (i, p) in self.paras.iter().enumerate() {
            let s = p.text.as_str();
            let plen = s.len();
            if local <= plen {
                local = crate::grapheme::floor_char_boundary(s, local);
                return (i, BytePos(local));
            }
            local -= plen;
            if i + 1 < n {
                // Step over the single-byte inter-paragraph `\n` join.
                local = local.saturating_sub(1);
            }
        }
        let last = n - 1;
        (last, BytePos(self.paras[last].text.as_str().len()))
    }
}

/// The uniform per-column width a fresh [`DocTable`] seeds every column with
/// (logical px). Widths are **weights**, not absolute extents: the doc-tier
/// layout scales a table's `col_widths` proportionally into the
/// document wrap width, so an all-equal seed reproduces today's even split
/// exactly. The value is a doc-tier default independent of the model tier's
/// `openapp_model::grid` `DEFAULT_COL_WIDTH` (a `DocTable` owns its own dense
/// width vector now — the grid's sparse width map is no longer the SSOT).
pub(crate) const TABLE_COL_DEFAULT_WIDTH: f32 = 96.0;

/// How a document table sizes its columns. Read via
/// [`DocTable::sizing`]; written by [`RichDocModel::set_table_sizing`]; a new
/// table takes the document's [`DocTableDefaults::sizing`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TableSizing {
    /// The table fills the document wrap; its column widths are WEIGHTS the
    /// wrap is shared in proportion to (the historic behavior, the default).
    #[default]
    Fill,
    /// Column widths are logical px: the table is `Σ col_width` wide at its
    /// [`DocTable::x_offset`]. A table wider than the wrap is CLAMPED to it:
    /// its columns scale down proportionally.
    Fixed,
    /// Each column is as wide as its widest cell's natural (unwrapped) text
    /// plus the cell padding, floored at 8 logical pixels; the table
    /// is clamped to the wrap like [`Self::Fixed`]. The stored column widths
    /// are kept (they return if the mode switches back) but not read.
    FitContent,
}

/// The document-wide settings a NEW table seeds from:
/// [`RichDocModel::insert_table_block`] / [`RichDocModel::insert_table_after_block`]
/// mint every column at `col_width` in `sizing` mode. Read via
/// [`RichDocModel::table_defaults`]; written by
/// [`RichDocModel::set_table_defaults`]. Document state: it travels with the
/// document's snapshots and undo restores it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DocTableDefaults {
    /// The sizing mode a new table takes. Default [`TableSizing::Fill`].
    pub sizing: TableSizing,
    /// A new column's width — a weight under [`TableSizing::Fill`], logical
    /// px under [`TableSizing::Fixed`]. Default `96.0`.
    pub col_width: f32,
}

impl DocTableDefaults {
    /// This value with [`Self::sizing`] set to `sizing`.
    #[must_use]
    pub fn with_sizing(mut self, sizing: TableSizing) -> Self {
        self.sizing = sizing;
        self
    }

    /// This value with [`Self::col_width`] set to `col_width`.
    #[must_use]
    pub fn with_col_width(mut self, col_width: f32) -> Self {
        self.col_width = col_width;
        self
    }
}

impl Default for DocTableDefaults {
    fn default() -> Self {
        Self {
            sizing: TableSizing::Fill,
            col_width: TABLE_COL_DEFAULT_WIDTH,
        }
    }
}

/// The floor a [`DocTable`] column weight is clamped to by
/// [`RichDocModel::resize_col`] (logical px) — reused from the model tier's
/// `COLUMN_MIN_WIDTH = 8.0` discipline so a degenerate divider drag can never
/// collapse or non-finitize a column, and the neighbor-scaling cap keeps the
/// scaled-from neighbor at or above the 8-pixel column minimum too.
pub const TABLE_COL_MIN_WIDTH: f32 = 8.0;

/// A **table block** — a 2D grid of styled-paragraph cells.
///
/// Wraps a GR1 [`SparseGridModel`] specialized to the styled-paragraph fast
/// path ([`StyledParagraphCell`]) and carries the block-tier damage
/// discipline extended to 2D:
///
/// - a per-block [`version`](Self::version) counter — the mirror of
///   [`DocParagraph`]/[`DocRule`]/[`DocEmbed`]'s `version`, stamped through
///   the shared `RichDocModel::touch` SSOT so a table structure op reflows
///   ONLY this block (its sibling blocks' versions are provably unchanged);
/// - sparse per-row / per-col damage counters so the doc-tier layout cache
///   can reflow ONLY the changed row/col, not the whole table.
///
/// The structure ops live on [`RichDocModel`]
/// ([`insert_row`](RichDocModel::insert_row) /
/// [`delete_row`](RichDocModel::delete_row) /
/// [`insert_col`](RichDocModel::insert_col) /
/// [`delete_col`](RichDocModel::delete_col) /
/// [`resize_col`](RichDocModel::resize_col) /
/// [`resize_row`](RichDocModel::resize_row), inserted via
/// [`insert_table_block`](RichDocModel::insert_table_block)) because each must
/// route the block-version bump through the model's `touch` — the same SSOT
/// every other block edit uses. The per-column WEIGHTS and per-row minimum
/// heights are the doc-tier SSOT ([`col_width`](Self::col_width) /
/// [`row_min_height`](Self::row_min_height)); the grid's sparse width/height
/// maps are no longer written (structure ops do not remap those keys).
///
/// # Shared reactive grid — and why `Clone` is a DEEP capture
///
/// On the LIVE document the grid is held behind an [`Rc`] because it is a
/// **reactive model** the widget tier (GR2/GR3/GR4) binds and reads through
/// `&self` interior mutability — the same shared-payload stance [`DocEmbed`]
/// takes for its `Rc<dyn Any>` payload. That `Rc` is what keeps the widget's
/// live handle and the model in lock-step: a cell write is seen by every reader
/// of the SAME `DocTable`.
///
/// The grid accessor is `pub(crate)` (K4): a raw `&self` cell write does NOT
/// bump the block [`version`](Self::version), so the `(BlockId, version)` layout
/// cache would paint stale. Out-of-crate cell writes go through the SINGLE
/// sanctioned door [`RichDocModel::set_table_cell`], which bumps the version and
/// stamps the per-row/col damage; reads go through [`cell`](Self::cell) /
/// [`cell_or_default`](Self::cell_or_default). See the crate-internal `grid`
/// accessor for the full contract.
///
/// [`Clone`], by contrast, is a **deep content capture**: it allocates a FRESH
/// grid via [`SparseGridModel::deep_clone`] (a new `Rc` over an independent cell
/// store with a subscriber-free `Notifier`) and clones the remaining fields.
/// This is what undo needs — [`DocHistory`](crate::DocHistory) snapshots clone
/// the whole [`RichDocModel`], so a cloned `DocTable` must NOT alias the live
/// cell store, or a later live edit would reach back and corrupt the recorded
/// state (this closes the previously-recorded undo follow-on). Cloning a
/// `DocTable` is therefore `O(occupied cells)`, paid only when a snapshot is
/// taken; the live model keeps sharing its one grid behind its `Rc`, so the hot
/// edit path allocates nothing. [`RichDocModel::restore`] swaps in the
/// snapshot's grid `Rc`; the widget re-fetches the table through the model on
/// every operation (it holds no grid subscription), so replacing the `Rc` on
/// restore is safe.
///
/// # Model surface only
///
/// This type is the MODEL surface only. Layout (`BlockLayoutKind::Table`,
/// content-sized rows within the doc wrap width) lives in the doc-tier layout;
/// in-cell editing, the cell-vs-text selection-mode switch, and find /
/// spellcheck / a11y threading through cells live in the widget tier.
pub struct DocTable {
    spacing: DocTableSpacing,
    paragraph_defaults: Option<DocParagraphDefaultsBinding>,
    border_defaults: Option<DocTableBorderDefaults>,
    inset_defaults: Option<DocCellInsets>,
    direct_insets: Option<DocCellInsets>,
    border_segments: HashMap<DocTableBorderSegment, DocCellBorder>,
    style_binding: Option<TableStyleBinding>,
    style_look: DocTableStyleLook,
    id: BlockId,
    /// Per-block mutation counter — bumped through `RichDocModel::touch` by
    /// every table structure op. Behavioral targets (B)/(C) read
    /// `m.block(idx).version()` and require it to bump on a table structure op
    /// and ONLY then.
    version: u64,
    /// Logical row count (the sparse grid stores no empty cells, so the model
    /// tracks the table's extent here).
    rows: u32,
    /// Logical column count.
    cols: u32,
    /// Number of original leading rows repeated by paged continuation views.
    /// Always at most `rows`; no model row or cell is copied for a repeat.
    header_rows: u32,
    /// Stable axes in logical order; snapshots preserve them, copies remint them.
    row_ids: Vec<RowId>,
    col_ids: Vec<ColId>,
    /// The styled-paragraph cell store (GR1). Shared/interior-mutable — see
    /// the type docs. Written ONLY through
    /// [`RichDocModel::set_table_cell`] / the in-crate structure ops (K4): a
    /// raw `&self` write would skip the block-version bump the layout cache
    /// keys on.
    grid: Rc<SparseGridModel<StyledParagraphCell>>,
    /// Sparse per-row damage counter: `row_versions[r]` is the block
    /// version at which row `r` was last touched; an absent row reads `0`.
    row_versions: HashMap<u32, u64>,
    /// Sparse per-col damage counter: `col_versions[c]` is the block
    /// version at which col `c` was last touched; an absent col reads `0`.
    col_versions: HashMap<u32, u64>,
    /// Dense per-column width **weights** (`len == cols`, kept in lock-step by
    /// every structure op). This is the column-width SSOT (K3): the doc-tier
    /// layout (K4) scales these proportionally into the document wrap width, so
    /// equal weights reproduce the even split. Seeded uniform
    /// `TABLE_COL_DEFAULT_WIDTH`; read via [`col_width`](Self::col_width). The
    /// grid's sparse `col_width` map is NO LONGER written by `resize_col` (its
    /// keys are not remapped by structure ops — the recorded trap).
    col_widths: Vec<f32>,
    /// Dense per-row minimum heights (`len == rows`, kept in lock-step by every
    /// structure op). `0.0` means "no minimum" (the row is content-sized). The
    /// consumer's row-header divider drag writes these via
    /// [`resize_row`](RichDocModel::resize_row); read via
    /// [`row_min_height`](Self::row_min_height).
    row_min_heights: Vec<f32>,
    /// Per-original-row pagination policy, kept in logical row order with row_ids.
    row_can_split: Vec<bool>,
    /// The table's column sizing mode — see [`TableSizing`].
    /// [`TableSizing::Fixed`] is G86's explicit width: the table is
    /// `Σ col_widths` px wide (the outer-border resize writes it through
    /// [`RichDocModel::set_table_columns_px`]). Read via [`sizing`](Self::sizing).
    sizing: TableSizing,
    /// The table's left-edge inset within the document wrap, in doc-px (G86).
    /// `0.0` (the default) LEFT-aligns the grid at the content-left, the
    /// historic behavior. A left-outer-border drag writes this so the table's
    /// RIGHT edge stays pinned while its left edge follows the pointer (the
    /// original's `x_offset`). Clamped `>= 0` by
    /// [`RichDocModel::set_table_columns_px`]; the layout additionally clamps
    /// `x_offset + table width <= wrap` so the grid never overflows the measure. Read
    /// via [`x_offset`](Self::x_offset).
    x_offset: f32,
}

impl Clone for DocTable {
    /// A DEEP content capture — see the type's `# Shared reactive grid` docs.
    /// The cloned table gets its OWN grid ([`SparseGridModel::deep_clone`], a
    /// fresh `Rc` over an independent cell store), so a snapshot never aliases
    /// the live document; every other field is a plain value clone.
    fn clone(&self) -> Self {
        DocTable {
            spacing: self.spacing.clone(),
            id: self.id,
            version: self.version,
            rows: self.rows,
            cols: self.cols,
            header_rows: self.header_rows,
            style_binding: self.style_binding.clone(),
            style_look: self.style_look,
            border_segments: self.border_segments.clone(),
            border_defaults: self.border_defaults,
            inset_defaults: self.inset_defaults,
            direct_insets: self.direct_insets,
            paragraph_defaults: self.paragraph_defaults.clone(),
            row_ids: self.row_ids.clone(),
            col_ids: self.col_ids.clone(),
            grid: Rc::new(self.grid.deep_clone()),
            row_versions: self.row_versions.clone(),
            col_versions: self.col_versions.clone(),
            col_widths: self.col_widths.clone(),
            row_min_heights: self.row_min_heights.clone(),
            row_can_split: self.row_can_split.clone(),
            sizing: self.sizing,
            x_offset: self.x_offset,
        }
    }
}

impl DocTable {
    /// The block's stable identity.
    pub fn id(&self) -> BlockId {
        self.id
    }

    /// The per-block mutation counter (bumped by every table structure op via
    /// `RichDocModel::touch`).
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The table's logical row count.
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// Count of original leading header rows; continuation repeats are view-only.
    pub fn header_rows(&self) -> u32 {
        self.header_rows
    }

    /// The table's logical column count.
    pub fn cols(&self) -> u32 {
        self.cols
    }

    /// Stable identity of the row at a current logical index.
    pub fn row_id(&self, row: u32) -> Option<RowId> {
        self.row_ids.get(row as usize).copied()
    }

    /// Stable identity of the column at a current logical index.
    pub fn col_id(&self, col: u32) -> Option<ColId> {
        self.col_ids.get(col as usize).copied()
    }

    /// Resolve a surviving row identity to its current logical index.
    pub fn row_index(&self, row: RowId) -> Option<u32> {
        self.row_ids
            .iter()
            .position(|id| *id == row)
            .map(|index| index as u32)
    }

    /// Resolve a surviving column identity to its current logical index.
    pub fn col_index(&self, col: ColId) -> Option<u32> {
        self.col_ids
            .iter()
            .position(|id| *id == col)
            .map(|index| index as u32)
    }

    /// The styled-paragraph cell store (GR1) — **crate-internal only** (K4).
    ///
    /// # Why there is NO public raw-grid write path (the K4 version-stamp contract)
    ///
    /// The grid is interior-mutable (`&self` [`SparseGridModel::set_cell`]), so a
    /// raw `grid().set_cell` writes a cell WITHOUT bumping the owning block's
    /// [`version`](Self::version). The doc-tier layout cache
    /// (`doc_layout.rs`, keyed on `(BlockId, version)`) then reuses the STALE
    /// laid-out cell shapes — the externally-written cell never repaints, so a
    /// model-backed cell edit produces no visible change.
    ///
    /// So `grid()` is `pub(crate)` — the layout fold ([`crate::doc_layout`]) and
    /// in-crate unit tests read it, but the ONE sanctioned out-of-crate cell
    /// WRITE is [`RichDocModel::set_table_cell`], which bumps the block version
    /// (invalidating exactly that table in the cache) and stamps the per-row/col
    /// damage counters. The public READ surface is
    /// [`cell`](Self::cell) / [`cell_or_default`](Self::cell_or_default).
    pub(crate) fn grid(&self) -> &SparseGridModel<StyledParagraphCell> {
        &self.grid
    }

    /// The cell at `addr`, or `None` for an unset (sparse) slot — the public
    /// READ surface with the `Option` distinction preserved (an unwritten cell
    /// is genuinely absent, not an empty default). Callers that want the
    /// empty-default collapse use [`cell_or_default`](Self::cell_or_default);
    /// callers that must tell "unset" from "empty" (e.g. a round-trip pin) use
    /// this. Reads route through the crate-internal grid; the ONLY out-of-crate
    /// cell WRITE is [`RichDocModel::set_table_cell`] (see `grid`'s rustdoc).
    pub fn cell(&self, addr: CellAddr) -> Option<StyledParagraphCell> {
        self.grid.cell(addr)
    }

    /// The cell at `(row, col)`, an unset sparse slot defaulting to an empty
    /// [`StyledParagraphCell`] — the SINGLE row-major cell accessor the doc-tier
    /// services (⌘F find / spellcheck flat-text enumeration, a11y grid/row/cell
    /// emission) ride, so the traversal they share is provably the SAME one
    /// the doc-tier `layout_table` reads (`row in 0..rows { col in 0..cols }`,
    /// `grid.cell(..).unwrap_or_default()`).
    pub fn cell_or_default(&self, row: u32, col: u32) -> StyledParagraphCell {
        let mut cell = self.grid.cell(CellAddr::new(row, col)).unwrap_or_default();
        let context = self.text_context(CellAddr::new(row, col));
        if cell.paras.is_empty() && context.is_some() {
            cell.paras.push(CellParagraph::default());
        }
        for paragraph in &mut cell.paras {
            if paragraph.formatting.document_defaults.is_none() {
                paragraph.formatting.document_defaults = self.paragraph_defaults.clone();
            }
            paragraph.formatting.table_context = context.clone();
        }
        cell
    }

    /// Resolve an original covered address to its canonical merged anchor.
    /// This is read-only metadata; writes use the managed document commands.
    pub fn span_at(&self, addr: CellAddr) -> Option<openapp_model::Span> {
        if addr.row >= self.rows || addr.col >= self.cols {
            return None;
        }
        self.grid.span_at(addr)
    }
    /// Original disjoint merged spans, retaining their source axis identities.
    pub fn merged_spans(&self) -> Vec<openapp_model::Span> {
        self.grid.spans()
    }
    /// Whether an original inclusive range is a legal new merge.
    pub fn can_merge_cells(&self, rect: openapp_model::CellRect) -> bool {
        let (Some(last_row), Some(last_col)) = (rect.r1, rect.c1) else {
            return false;
        };
        if last_row >= self.rows
            || last_col >= self.cols
            || last_row < rect.r0
            || last_col < rect.c0
            || (last_row == rect.r0 && last_col == rect.c0)
            || (rect.r0 < self.header_rows && last_row >= self.header_rows)
        {
            return false;
        }
        self.grid.can_merge(rect).is_ok()
    }
    fn header_rows_valid(&self, count: u32) -> bool {
        self.merged_spans()
            .iter()
            .all(|span| span.anchor.row >= count || span.anchor.row + (span.rows - 1) < count)
    }

    /// The per-row damage counter for `row` (`0` if the row was never touched
    /// by a structure op).
    ///
    /// # Non-remap contract
    ///
    /// The structure ops stamp ONLY the literal index they touch:
    /// [`insert_row(at)`](RichDocModel::insert_row) stamps key `at` and
    /// [`delete_row(row)`](RichDocModel::delete_row) stamps key `row`, but the
    /// rows that SHIFT (down on insert, up on delete) KEEP their old keys —
    /// which now name a DIFFERENT logical row. So after a structure op this
    /// counter reads a STALE value for any shifted row.
    ///
    /// This is currently HARMLESS: the doc-tier layout cache reuses a table
    /// block's shape off the BLOCK [`version()`](Self::version) alone
    /// (`doc_layout.rs` `layout_table` never consults these per-row/col
    /// counters), and a structure op bumps that block version, so a full-table
    /// reflow already re-measures every shifted row. A consumer that begins
    /// keying reflow off `row_version` PER ROW must FIRST make the structure
    /// ops remap the shifted keys — a recorded follow-on. The pinning test
    /// `doctable_damage_counter_non_remap_contract` locks this v1 semantics so
    /// such a consumer change is caught.
    pub fn row_version(&self, row: u32) -> u64 {
        self.row_versions.get(&row).copied().unwrap_or(0)
    }

    /// The per-col damage counter for `col` (`0` if the col was never touched
    /// by a structure op).
    ///
    /// Carries the same v1 NON-REMAP contract as
    /// [`row_version`](Self::row_version): [`delete_col(col)`](RichDocModel::delete_col)
    /// and [`insert_col(at)`](RichDocModel::insert_col) stamp their literal key,
    /// and [`resize_col`](RichDocModel::resize_col) stamps BOTH the resized
    /// column and its scaled neighbor — but the columns that SHIFT (left on
    /// delete, right on insert) keep their old keys (now naming a different
    /// logical column), so a shifted column's counter reads STALE. Harmless
    /// while the layout cache reuses off the BLOCK `version()` only; a per-col
    /// reflow consumer must add key remapping to the ops first (recorded
    /// follow-on; pinned by `doctable_damage_counter_non_remap_contract`).
    pub fn col_version(&self, col: u32) -> u64 {
        self.col_versions.get(&col).copied().unwrap_or(0)
    }

    /// Column `col`'s width **weight** (logical px) — the K3 column-width SSOT.
    ///
    /// Widths are weights: the doc-tier layout (K4) scales a table's whole
    /// `col_widths` vector proportionally into the document wrap width, so equal
    /// weights reproduce the even split. Set (with neighbor scaling) via
    /// [`RichDocModel::resize_col`]; seeded uniform [`DocTableDefaults::col_width`]
    /// by [`RichDocModel::insert_table_block`] and kept `len == cols` by every
    /// structure op.
    ///
    /// An out-of-range `col` is HARDENED (no panic): it reads the table's
    /// **mean** column weight (the same value a freshly inserted column adopts),
    /// or the stock default (`96.0`) when the table has no columns.
    pub fn col_width(&self, col: u32) -> f32 {
        self.col_widths
            .get(col as usize)
            .copied()
            .unwrap_or_else(|| self.mean_col_width())
    }

    /// Row `row`'s minimum height (logical px); `0.0` means "no minimum" (the
    /// row is content-sized). Set via [`RichDocModel::resize_row`]; seeded `0.0`
    /// by [`RichDocModel::insert_table_block`] and kept `len == rows` by every
    /// structure op. An out-of-range `row` is HARDENED (no panic): it reads
    /// `0.0`.
    pub fn row_min_height(&self, row: u32) -> f32 {
        self.row_min_heights
            .get(row as usize)
            .copied()
            .unwrap_or(0.0)
    }

    /// Whether the original row may continue across pages or columns. New
    /// rows default to true; an invalid row returns false. No model row or
    /// cell is copied by pagination.
    pub fn row_can_split(&self, row: u32) -> bool {
        self.row_can_split
            .get(row as usize)
            .copied()
            .unwrap_or(false)
    }

    /// The table's column sizing mode — see [`TableSizing`]. Written by
    /// [`RichDocModel::set_table_sizing`] (and to [`TableSizing::Fixed`] by
    /// [`RichDocModel::set_table_columns_px`]).
    pub fn sizing(&self) -> TableSizing {
        self.sizing
    }

    /// The table's left-edge inset within the document wrap, in doc-px (`0.0`
    /// = left-aligned at the content-left, the default). See the
    /// [`x_offset`](Self::x_offset) field docs (G86). Written by
    /// [`RichDocModel::set_table_columns_px`] on a left-outer-border drag.
    pub fn x_offset(&self) -> f32 {
        self.x_offset
    }

    /// The mean of the table's current column weights — the width a newly
    /// inserted column adopts ("new columns get width by scaling existing ones
    /// into the available span" falls out of the proportional K4 layout) and the
    /// out-of-range [`col_width`](Self::col_width) fallback. An empty table
    /// (`cols == 0`) has no weights to average, so this is
    /// the stock default (`96.0`).
    fn mean_col_width(&self) -> f32 {
        if self.col_widths.is_empty() {
            TABLE_COL_DEFAULT_WIDTH
        } else {
            self.col_widths.iter().sum::<f32>() / self.col_widths.len() as f32
        }
    }
}

impl std::fmt::Debug for DocTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `SparseGridModel` is not `Debug` (interior-mutable reactive model),
        // so print the block-tier identity/extent — the same finite-summary
        // stance `DocEmbed`'s manual `Debug` takes for its opaque payload.
        f.debug_struct("DocTable")
            .field("id", &self.id)
            .field("version", &self.version)
            .field("rows", &self.rows)
            .field("cols", &self.cols)
            .field("col_widths", &self.col_widths)
            .field("row_min_heights", &self.row_min_heights)
            .field("row_can_split", &self.row_can_split)
            .field("header_rows", &self.header_rows)
            .field("sizing", &self.sizing)
            .field("x_offset", &self.x_offset)
            .finish_non_exhaustive()
    }
}

/// A block-level element of the document. See the module docs for the
/// vocabulary and the open widening seam.
// The large variant IS the dominant one: a document's block vec is nearly
// all `Paragraph`s, so boxing it would buy back little slack while putting
// a heap indirection on every text op's paragraph access.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum DocBlock {
    /// A styled text paragraph — the caret-addressable block kind.
    Paragraph(DocParagraph),
    /// A horizontal rule — atomic, caret-free.
    Rule(DocRule),
    /// An app-defined embed — atomic, caret-free.
    Embed(DocEmbed),
    /// A table — a 2D grid of styled-paragraph cells ([`DocTable`]); atomic
    /// at the DOCUMENT level (the doc caret steps over it; cell text does not
    /// stream through the doc caret).
    Table(DocTable),
    /// A forced page break — atomic, content-free (pagination P1). The
    /// paginated view (P2) starts the next PAGE here.
    PageBreak(DocBreak),
    /// A forced column break — atomic, content-free (pagination P1). The
    /// paginated view (P2) starts the next COLUMN here (the next page
    /// when the layout is single-column or the last column breaks).
    ColumnBreak(DocBreak),
}

/// The payload-free discriminant of a [`DocBlock`] — the "what kind of block
/// is this" vocabulary an app-facing seam (the widget tier's context-menu /
/// hover payloads) speaks without handing out the block's content. One
/// variant per [`DocBlock`] variant; read via [`DocBlock::kind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocBlockKind {
    /// A styled text paragraph ([`DocBlock::Paragraph`]).
    Paragraph,
    /// A horizontal rule ([`DocBlock::Rule`]).
    Rule,
    /// An app-defined embed ([`DocBlock::Embed`]).
    Embed,
    /// A table ([`DocBlock::Table`]).
    Table,
    /// A forced page break ([`DocBlock::PageBreak`]).
    PageBreak,
    /// A forced column break ([`DocBlock::ColumnBreak`]).
    ColumnBreak,
}

impl DocBlock {
    /// The block's stable identity.
    pub fn id(&self) -> BlockId {
        match self {
            DocBlock::Paragraph(p) => p.id,
            DocBlock::Rule(r) => r.id,
            DocBlock::Embed(e) => e.id,
            DocBlock::Table(t) => t.id,
            DocBlock::PageBreak(b) | DocBlock::ColumnBreak(b) => b.id,
        }
    }

    /// The block's payload-free kind discriminant — see [`DocBlockKind`].
    pub fn kind(&self) -> DocBlockKind {
        match self {
            DocBlock::Paragraph(_) => DocBlockKind::Paragraph,
            DocBlock::Rule(_) => DocBlockKind::Rule,
            DocBlock::Embed(_) => DocBlockKind::Embed,
            DocBlock::Table(_) => DocBlockKind::Table,
            DocBlock::PageBreak(_) => DocBlockKind::PageBreak,
            DocBlock::ColumnBreak(_) => DocBlockKind::ColumnBreak,
        }
    }

    /// The block's mutation counter.
    pub fn version(&self) -> u64 {
        match self {
            DocBlock::Paragraph(p) => p.version,
            DocBlock::Rule(r) => r.version,
            DocBlock::Embed(e) => e.version,
            DocBlock::Table(t) => t.version,
            DocBlock::PageBreak(b) | DocBlock::ColumnBreak(b) => b.version,
        }
    }

    fn set_version(&mut self, v: u64) {
        match self {
            DocBlock::Paragraph(p) => p.version = v,
            DocBlock::Rule(r) => r.version = v,
            DocBlock::Embed(e) => e.version = v,
            DocBlock::Table(t) => t.version = v,
            DocBlock::PageBreak(b) | DocBlock::ColumnBreak(b) => b.version = v,
        }
    }

    /// The contained paragraph, if this is a paragraph block.
    pub fn as_paragraph(&self) -> Option<&DocParagraph> {
        match self {
            DocBlock::Paragraph(p) => Some(p),
            _ => None,
        }
    }

    /// The contained embed, if this is an embed block.
    pub fn as_embed(&self) -> Option<&DocEmbed> {
        match self {
            DocBlock::Embed(e) => Some(e),
            _ => None,
        }
    }

    /// The contained table, if this is a table block. The
    /// `DocBlock::Table(t) => Some(t)` arm cannot compile unless the closed
    /// enum was actually widened with the `Table` variant — the
    /// band-aid-immune proof of the closed-enum widening (mirrors
    /// [`Self::as_paragraph`] / [`Self::as_embed`]).
    pub fn as_table(&self) -> Option<&DocTable> {
        match self {
            DocBlock::Table(t) => Some(t),
            _ => None,
        }
    }

    /// True for structural rule blocks.
    pub fn is_rule(&self) -> bool {
        matches!(self, DocBlock::Rule(_))
    }

    /// True for forced PAGE break markers (pagination P1). The
    /// `DocBlock::PageBreak(_)` pattern cannot compile unless the closed
    /// enum was actually widened with the variant — the band-aid-immune
    /// proof of the widening (mirrors [`Self::as_table`]).
    pub fn is_page_break(&self) -> bool {
        matches!(self, DocBlock::PageBreak(_))
    }

    /// True for forced COLUMN break markers (pagination P1).
    pub fn is_column_break(&self) -> bool {
        matches!(self, DocBlock::ColumnBreak(_))
    }

    /// The break kind, if this is a forced break marker (pagination P1) —
    /// `None` for every non-break block.
    pub fn break_kind(&self) -> Option<DocBreakKind> {
        match self {
            DocBlock::PageBreak(_) => Some(DocBreakKind::Page),
            DocBlock::ColumnBreak(_) => Some(DocBreakKind::Column),
            _ => None,
        }
    }

    /// True for ATOMIC (caret-free) blocks — rules and embeds. The
    /// caret/deletion conventions treat these uniformly: clamp resolves
    /// past them, arrows skip them, boundary deletion removes them
    /// whole.
    pub fn is_atomic(&self) -> bool {
        !matches!(self, DocBlock::Paragraph(_))
    }
}

/// A document-level caret position: which block, and the byte offset
/// within that block's paragraph text. Always addresses a PARAGRAPH
/// after [`RichDocModel::clamp`] (see the module invariants).
///
/// Ordered document-wise (block first, then byte offset) so a
/// selection's endpoints normalize with `min`/`max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DocCaret {
    /// Index into the model's block list.
    pub block: usize,
    /// Byte offset within the block's paragraph.
    pub pos: BytePos,
}

impl DocCaret {
    /// Caret at the very start of the document.
    pub fn start() -> Self {
        Self {
            block: 0,
            pos: BytePos(0),
        }
    }
}

/// A position resolved INSIDE a [`DocBlock::Table`] cell — the
/// `(BlockId-index, row, col, BytePos)` key the ⌘F find /
/// spellcheck flat-offset convention resolves a match landing in a table to.
///
/// The doc caret ([`DocCaret`]) addresses only PARAGRAPH blocks (a table is
/// document-atomic — the doc caret steps over it). A cell caret is the SIBLING
/// address the row-major find enumeration inverts to: [`RichDocModel::full_text`]
/// lays a table's cells down `(row, col)` lexicographic, so a flat offset
/// landing in that span resolves — via [`RichDocModel::cell_caret_at_flat`] —
/// to the exact cell + byte offset within it. It introduces NO new flat-offset
/// space (the cell text is contiguous with the surrounding blocks' bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub struct CellCaret {
    /// Index of the containing [`DocBlock::Table`] block in the model's block
    /// list (the same index a [`DocCaret::block`] uses).
    pub block: usize,
    /// 0-based row of the resolved cell.
    pub row: u32,
    /// 0-based column of the resolved cell.
    pub col: u32,
    /// Byte offset WITHIN the resolved cell's JOINED flat text
    /// ([`StyledParagraphCell::flat_text`] — the cell's paragraphs `\n`-joined).
    /// The editing tier maps it to a `(paragraph, BytePos)` via
    /// [`StyledParagraphCell::resolve_flat`]; find / spellcheck keep it as the
    /// single flat offset (no per-paragraph churn).
    pub pos: BytePos,
}

impl CellCaret {
    /// A caret at flat byte `pos` of the cell at `row`, `col` in table block `block`.
    pub fn new(block: usize, row: u32, col: u32, pos: BytePos) -> Self {
        Self {
            block,
            row,
            col,
            pos,
        }
    }

    /// This value with [`Self::pos`] set to `pos`.
    #[must_use]
    pub fn with_pos(mut self, pos: BytePos) -> Self {
        self.pos = pos;
        self
    }
}

/// Persistent location in a body block, original cell or shared-region story.
/// Cell bytes use the existing newline-joined paragraph convention. Identities
/// survive positional edits; resolve them before accessing layout positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocAddress {
    /// Text in one shared header/footer source; no physical page identity.
    Region {
        /// Stable native shared source in this document.
        region: RegionId,
        /// Stable paragraph identity from the document's global allocator.
        block: BlockId,
        /// Exact UTF-8 byte within this paragraph.
        pos: BytePos,
        /// Visual side of an ambiguous insertion point.
        affinity: Affinity,
    },
    /// Body paragraph text, or an atomic body block addressed as a unit at zero.
    Document {
        /// Stable body block identity.
        block: BlockId,
        /// Byte within paragraph text; atomic units normalize to zero.
        pos: BytePos,
        /// Visual side of an ambiguous insertion point.
        affinity: Affinity,
    },
    /// Text inside a stable table row and column.
    Cell {
        /// Stable identity of the containing table block.
        table: BlockId,
        /// Stable row identity.
        row: RowId,
        /// Stable column identity.
        col: ColId,
        /// Byte within the cell's newline-joined paragraph text.
        pos: BytePos,
        /// Visual side of an ambiguous insertion point.
        affinity: Affinity,
    },
}

/// One addressed text selection in the document body or a single stable cell
/// story. The caret is its moving endpoint and the optional anchor stays fixed;
/// commands reject endpoints from different stories before changing content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocSelection {
    /// Moving insertion point, including visual affinity.
    pub caret: DocAddress,
    /// Fixed endpoint; None is a collapsed selection.
    pub anchor: Option<DocAddress>,
}

impl DocSelection {
    /// A collapsed selection at `caret`.
    pub fn new(caret: DocAddress) -> Self {
        Self {
            caret,
            anchor: None,
        }
    }

    /// This value with [`Self::anchor`] set to `anchor`.
    #[must_use]
    pub fn with_anchor(mut self, anchor: Option<DocAddress>) -> Self {
        self.anchor = anchor;
        self
    }

    /// This value with [`Self::caret`] set to `caret`.
    #[must_use]
    pub fn with_caret(mut self, caret: DocAddress) -> Self {
        self.caret = caret;
        self
    }
}

/// Text replacement, deletion and paragraph split or join operations for the
/// active [`DocSelection`]. Body and cell paragraph carriers share these rules
/// while preserving styled runs and inline object identities and payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocTextEdit<'a> {
    /// Insert text at the caret, replacing a nonempty selection. Newlines split paragraphs.
    Insert(&'a str),
    /// Delete the selection or the previous grapheme/paragraph boundary.
    DeleteBackward,
    /// Delete the selection or the next grapheme/paragraph boundary.
    DeleteForward,
    /// Replace the selection and split its paragraph at the insertion point.
    Split,
}

impl<'a> DocTextEdit<'a> {
    /// The text an [`Self::Insert`] writes; `None` for every other edit.
    pub fn inserted_text(&self) -> Option<&'a str> {
        match self {
            Self::Insert(text) => Some(text),
            Self::DeleteBackward | Self::DeleteForward | Self::Split => None,
        }
    }

    /// Whether this edit changes content at a COLLAPSED caret at byte `pos`
    /// of a paragraph `len` bytes long. `has_previous` / `has_next` say
    /// whether a paragraph exists before / after it to join: an empty insert
    /// changes nothing, a split always does, a delete at a story edge only
    /// when it can join.
    pub fn changes_collapsed(
        &self,
        pos: usize,
        len: usize,
        has_previous: bool,
        has_next: bool,
    ) -> bool {
        match self {
            Self::Insert(text) => !text.is_empty(),
            Self::Split => true,
            Self::DeleteBackward => pos > 0 || has_previous,
            Self::DeleteForward => pos < len || has_next,
        }
    }

    /// Whether this edit changes PARAGRAPH structure at a collapsed caret at
    /// byte `pos` of a paragraph `len` bytes long (the inputs of
    /// [`Self::changes_collapsed`]): a newline insert or a split adds a
    /// paragraph, a delete at the paragraph's edge joins it with its
    /// neighbour.
    pub fn is_structural_at(
        &self,
        pos: usize,
        len: usize,
        has_previous: bool,
        has_next: bool,
    ) -> bool {
        match self {
            Self::Insert(text) => text.contains('\n'),
            Self::Split => true,
            Self::DeleteBackward => pos == 0 && has_previous,
            Self::DeleteForward => pos == len && has_next,
        }
    }
}

/// Paragraph formatting commands applied to the paragraphs addressed by one
/// [`DocSelection`]. Body and cell carriers share property normalization and list
/// rules; body atomic blocks do not become editable paragraph content.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum DocParagraphEdit {
    /// Own native overflow wrapping without changing text or Unicode policy.
    OverflowWrap(crate::OverflowWrap),
    /// Set independent marker placement; None explicitly restores the stock gutter.
    /// A nonfinite offset normalizes to the stock gutter.
    ListMarkerGeometry(Option<ListMarkerGeometry>),
    /// Set paragraph alignment.
    Alignment(TextAlign),
    /// Set or clear the semantic heading level without changing visual styling.
    Heading(Option<HeadingLevel>),
    /// Set paragraph insets; nonfinite components normalize to zero.
    Indents(ParagraphIndents),
    /// Set before/after paragraph spacing; invalid components normalize to zero.
    Spacing(ParagraphSpacing),
    /// Set only `indents.left`; other components retain their inheritance.
    IndentLeft(f32),
    /// Set only `indents.right`; other components retain their inheritance.
    IndentRight(f32),
    /// Set only `indents.first_line`; other components retain their inheritance.
    IndentFirstLine(f32),
    /// Set only `spacing.before`; other components retain their inheritance.
    SpaceBefore(f32),
    /// Set only `spacing.after`; other components retain their inheritance.
    SpaceAfter(f32),
    /// Replace all pagination controls together.
    Pagination(ParagraphPagination),
    /// Set the paragraph end-to-next-beginning keep.
    KeepWithNext(bool),
    /// Keep the paragraph intact when it fits a fresh destination.
    KeepTogether(bool),
    /// Set minimum lines before a split; zero normalizes to one.
    OrphanLines(u16),
    /// Set minimum lines after a split; zero normalizes to one.
    WidowLines(u16),
    /// Begin on a fresh physical page.
    PageBreakBefore(bool),
    /// Set natural line spacing; invalid values normalize to one.
    LineSpacing(f32),
    /// Set or clear the paragraph font size.
    FontSize(Option<f32>),
    /// Step effective paragraph size, clamped to six through ninety-six.
    /// Built with [`DocParagraphEdit::step_font_size`].
    #[non_exhaustive]
    StepFontSize {
        /// Change in logical pixels.
        delta: f32,
        /// Effective size when the paragraph has no override.
        inherited: f32,
    },
    /// Set the fixed numbering convention.
    NumberStyle(NumberStyle),
    /// Toggle all addressed paragraphs to or from this list style.
    ToggleList(ListStyle),
    /// Clear list membership without changing text.
    ClearList,
    /// Indent addressed list paragraphs one level.
    IndentList,
    /// Outdent list paragraphs, leaving the list at level zero.
    OutdentList,
}

impl DocParagraphEdit {
    /// A [`DocParagraphEdit::StepFontSize`] by `delta` logical pixels, from
    /// `inherited` where a paragraph has no size override.
    pub const fn step_font_size(delta: f32, inherited: f32) -> Self {
        Self::StepFontSize { delta, inherited }
    }
}

/// Logical caret motions within the current body or cell paragraph story. The
/// caller may collapse or extend its [`DocSelection`]; navigation changes editing
/// state without writing text or creating a document history step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocTextMove {
    /// Previous grapheme, crossing a paragraph boundary within this story.
    Backward,
    /// Next grapheme, crossing a paragraph boundary within this story.
    Forward,
    /// Previous Unicode word boundary within this story.
    WordBackward,
    /// Next Unicode word boundary within this story.
    WordForward,
    /// Start of the current paragraph.
    ParagraphStart,
    /// End of the current paragraph.
    ParagraphEnd,
    /// First text position in the current story.
    StoryStart,
    /// Last text position in the current story.
    StoryEnd,
}

/// Current positional projection of a [`DocAddress`]; never persistent identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedDocAddress {
    /// Positional projection inside one original shared regional source.
    Region {
        /// Stable native source; never a generated page or body block index.
        region: RegionId,
        /// Current paragraph index within that source.
        paragraph: usize,
        /// Exact UTF-8 byte within the paragraph.
        pos: BytePos,
        /// Preserved insertion-point affinity.
        affinity: Affinity,
    },
    /// Paragraph-only body caret.
    Document {
        /// Current paragraph index and byte.
        caret: DocCaret,
        /// Preserved insertion-point affinity.
        affinity: Affinity,
    },
    /// Position within the cell's joined paragraph text.
    Cell {
        /// Current table/row/column indices and byte.
        caret: CellCaret,
        /// Preserved insertion-point affinity.
        affinity: Affinity,
    },
    /// Whole body atomic block, without inventing a paragraph caret inside it.
    Atomic {
        /// Current atomic block index.
        block: usize,
        /// Downstream addresses the leading body boundary; Upstream the trailing boundary.
        affinity: Affinity,
    },
}

impl ResolvedDocAddress {
    /// Project a body selection endpoint into the existing positional range
    /// vocabulary. On an atomic unit Downstream is its leading boundary and
    /// Upstream its trailing boundary. Text caret operations still clamp through
    /// RichDocModel; a cell belongs to a different story and has no body boundary.
    pub fn body_boundary(self) -> Option<DocCaret> {
        match self {
            Self::Document { caret, .. } => Some(caret),
            Self::Atomic { block, affinity } => Some(DocCaret {
                block: block.checked_add(usize::from(affinity == Affinity::Upstream))?,
                pos: BytePos(0),
            }),
            Self::Cell { .. } | Self::Region { .. } => None,
        }
    }
}

/// **Clipboard.** A portable, rich extract of a document
/// range — the in-process carrier that lets a cut/copy of a selection
/// containing inline objects be **round-tripped** by a paste back into the
/// SAME document with the object payloads' `Rc` identity preserved.
///
/// The system clipboard is pure text transport (inline objects, each a
/// `U+FFFC` character, have no portable byte form there — an
/// external app sees only the alt-text substitution, see
/// [`Self::to_plain_text`]). A `DocClipSlice` is what the widget stashes
/// ALONGSIDE the plain-text write so a subsequent in-document paste can
/// re-materialize the real objects rather than the alt text.
///
/// # The cross-document seam is DECLARED, not implemented (v1)
///
/// A `DocClipSlice` is a purely in-process value: its object payloads are
/// live `Rc<dyn Any>` app allocations, not bytes, so it cannot cross a
/// process boundary. Cross-document / cross-app paste therefore yields the
/// alt-text plain text ([`Self::to_plain_text`]) — the objects degrade to
/// their accessible descriptions, exactly as a screen reader reads them.
/// A full cross-document round-trip needs an APP-DEFINED serialization of
/// each payload to a custom pasteboard type (write on copy, parse on
/// paste); that hook is a recorded FOLLOW-ON (its rationale: the framework
/// cannot serialize an opaque `Rc<dyn Any>` — only the app that minted the
/// payload knows its bytes, so the seam belongs to the app, mirroring the
/// [`crate::DocObjectRenderer`] measure/paint app-supplies-the-payload
/// contract). No framework code is owed for it beyond this documentation.
///
/// Built by [`RichDocModel::slice_in_range`]; re-inserted by
/// [`RichDocModel::insert_slice`].
#[derive(Clone)]
pub struct DocClipSlice {
    // Fully copied range targets travel with the same rich carrier; ordinary
    // point references retain the existing same-document/foreign scope policy.
    anchors: Vec<anchors::DocClipAnchor>,
    sections: Vec<sections::DocClipSection>,
    section_regions: Vec<sections::DocClipSectionRegion>,
    notes: Vec<notes::DocClipNote>,
    list_definitions: Vec<(ListInstanceId, std::sync::Arc<DocListDefinition>)>,
    // Native structural payloads are private, deep snapshots at flat text spans.
    atomics: Vec<(Range<usize>, DocBlock)>,
    paragraphs: Vec<(usize, ParagraphProps, ParagraphFormatting)>,
    page_counters: Vec<(usize, DocPageCounter)>,
    restore_paragraphs: bool,
    /// The extracted text, blocks joined by `\n` — object chars are the raw
    /// `U+FFFC` (OBJECT REPLACEMENT CHARACTER), one per entry in `objects`.
    text: String,
    /// One `(byte_offset_into_text, payload)` per inline object in the
    /// slice, byte-position ascending. The `Rc` is a shared clone of the
    /// source payload (identity preserved through a round-trip).
    objects: Vec<(usize, Rc<dyn Any>)>,
    /// **T4 word-processor parity.** Per-run styling captured over the slice
    /// `text` (same offset space as `objects`): `(lo, hi, style)` byte ranges,
    /// document-order, one run per contiguous style within each source block
    /// region (the `\n` join bytes between blocks carry no run). Restored by
    /// [`RichDocModel::insert_slice`] so an in-document copy/paste round-trips
    /// color / highlight / super-subscript / family / run-size / link verbatim.
    /// Object chars ride whatever run covered them but are re-materialized by
    /// [`RichDocModel::insert_object`] (identity, not run style), so their run
    /// entry is inert on paste.
    runs: Vec<(usize, usize, RichStyle)>,
    /// **Pagination P1.** Forced page/column breaks captured in the slice —
    /// one `(byte_offset_into_text, kind)` per break block strictly inside
    /// the range, offset-ascending. The offset names the `\n` join that
    /// FOLLOWS the break's (empty) plain-text contribution, so the plain
    /// text stays exactly the blank-line convention (`"a\n\nb"`) while
    /// [`RichDocModel::insert_slice`] re-materializes a real break block at
    /// that join instead of a second paragraph split. Rules / embeds /
    /// tables retain native payloads in `atomics` — breaks are payload-free, so they are the
    /// first atomic blocks cheap enough to round-trip.
    breaks: Vec<(usize, DocBreakKind)>,
}

impl std::fmt::Debug for DocClipSlice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocClipSlice")
            .field("text", &self.text)
            .field(
                "objects",
                &self.objects.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
            )
            .field("runs", &self.runs)
            .field("breaks", &self.breaks)
            .finish_non_exhaustive()
    }
}

impl DocClipSlice {
    /// The raw extracted text — object positions hold `U+FFFC`
    /// (`U+FFFC`).
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether the slice retains rule, embed or table blocks for native paste.
    pub fn has_atomic_blocks(&self) -> bool {
        !self.atomics.is_empty()
    }

    /// Whether complete copied source paragraphs carry native section
    /// instructions. Partial edges do not synthesize inherited paper context.
    pub fn has_sections(&self) -> bool {
        !self.sections.is_empty()
    }

    /// Whether native rich copy retained original note source graphs. Plain
    /// clipboard text is a separate explicit projection, never hidden note data.
    pub fn has_notes(&self) -> bool {
        !self.notes.is_empty()
    }

    /// Whether the slice carries at least one inline object.
    pub fn has_objects(&self) -> bool {
        !self.objects.is_empty()
    }

    /// **Pagination P1.** Whether the slice carries at least one forced
    /// page/column break. The widget's paste resolution takes the internal
    /// rich path — [`RichDocModel::insert_slice`] — when the slice
    /// `has_objects()` OR `has_styling()` OR `has_breaks()`, so a break-only
    /// unstyled selection still round-trips its break blocks instead of
    /// degrading to the plain-text blank line.
    pub fn has_breaks(&self) -> bool {
        !self.breaks.is_empty()
    }

    /// **Pagination P1.** The captured forced breaks — one
    /// `(byte_offset_into_text, kind)` per break block in the slice,
    /// offset-ascending in the SAME slice-text byte space as the object
    /// positions (each offset names the `\n` join following the break's
    /// empty contribution). A `Document` exporter reads a copied
    /// selection's breaks here, exactly as [`Self::runs`] serves styling.
    pub fn breaks(&self) -> impl Iterator<Item = (usize, DocBreakKind)> + '_ {
        self.breaks.iter().copied()
    }

    /// **T4 word-processor parity.** Whether the slice carries any non-default
    /// run styling (color / highlight / super-subscript / family / run-size /
    /// link / bold / italic / …). The widget takes the internal rich-paste
    /// path — [`RichDocModel::insert_slice`] — when the slice `has_objects()`
    /// OR `has_styling()`, so a styled but object-free selection round-trips
    /// its runs verbatim instead of degrading to plain text.
    pub fn has_styling(&self) -> bool {
        let plain = RichStyle::plain();
        self.runs.iter().any(|(_, _, s)| {
            let mut authored = s.clone();
            // An absent source context is transport provenance, not styling.
            if authored
                .default_context
                .as_ref()
                .is_some_and(|source| source.is_absent())
            {
                authored.default_context = None;
            }
            authored != plain
        })
    }

    /// **T4 word-processor parity.** The per-run styling captured over the slice
    /// [`Self::text`] — one `(byte_range, style)` per contiguous run, in
    /// document order, offsets in the SAME slice-text byte space as the object
    /// positions (the `\n` bytes joining blocks carry no run). This is the
    /// direct read of the runs [`RichDocModel::insert_slice`] restores: a
    /// `Document` exporter reads a copied selection's authored color / highlight
    /// / super-subscript / family / run-size / link off the slice here, rather
    /// than re-deriving them. An object char rides whatever run covered it — its
    /// run entry is inert on paste (the object is re-materialized by
    /// [`RichDocModel::insert_object`], identity not run style) but its style is
    /// STILL reported here, the copy-side counterpart of the
    /// [`RichDocModel::span_run_color`] vote engine deliberately skipping an
    /// object-only run.
    pub fn runs(&self) -> impl Iterator<Item = (std::ops::Range<usize>, &RichStyle)> + '_ {
        self.runs.iter().map(|(lo, hi, s)| (*lo..*hi, s))
    }

    /// Number of inline objects captured.
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// Whether the slice extracted nothing (empty text and no objects).
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.objects.is_empty()
    }

    /// The slice's payloads in document order (the `Rc`s are shared clones).
    pub fn payloads(&self) -> impl Iterator<Item = &Rc<dyn Any>> + '_ {
        self.objects.iter().map(|(_, p)| p)
    }

    /// Object byte positions for the shared clipboard HTML codec.
    pub(crate) fn objects_with_positions(
        &self,
    ) -> impl Iterator<Item = (usize, &Rc<dyn Any>)> + '_ {
        self.objects
            .iter()
            .map(|(offset, payload)| (*offset, payload))
    }

    // Native table paste owns the original atomic table carrier; its plain
    // text contains cell placeholders without adding them to `objects`.
    // Generic no-context export must still show '?' for those semantic fields.
    pub(crate) fn unavailable_table_field_labels(&self) -> Vec<(usize, String)> {
        let mut labels = Vec::new();
        for (range, block) in &self.atomics {
            if let Some(table) = block.as_table() {
                story_edit::visit_table_clip_objects(table, range.start, |byte, _, _, payload| {
                    if payload.is::<NativeFieldSource>() {
                        labels.push((byte, crate::DocFieldValue::ContextUnavailable.label()));
                    }
                });
            }
        }
        labels.sort_by_key(|(byte, _)| *byte);
        labels
    }

    /// The plain-text form written to the SYSTEM clipboard: every inline
    /// object's `U+FFFC` char is replaced by `describe(payload)` — the SAME
    /// accessible description a screen reader announces (one
    /// hook, [`crate::DocObjectRenderer::describe`], serves BOTH a11y and
    /// plain-text copy). Pure-text slices return their text unchanged.
    ///
    /// Reverting the substitution branch leaves the raw `U+FFFC` on the
    /// clipboard — the observable an external paste would read as an opaque
    /// object-replacement char instead of the human-readable alt text.
    pub fn to_plain_text(&self, describe: impl FnMut(&Rc<dyn Any>) -> String) -> String {
        let labels = crate::transfer::doc_slice_object_labels(self, &[], describe);
        self.to_plain_text_labels(&labels)
    }
    // Shared source-byte encoder. The same frozen labels also drive HTML;
    // native field labels inside copied whole tables need no opaque payload
    // in this text stream, while native table paste stays in `atomics`.
    pub(crate) fn to_plain_text_labels(&self, labels: &[(usize, String)]) -> String {
        if labels.is_empty() {
            return self.text.clone();
        }
        let mut out = String::with_capacity(self.text.len());
        let mut labels = labels.iter().peekable();
        for (byte, ch) in self.text.char_indices() {
            if ch == OBJECT_REPLACEMENT && labels.peek().is_some_and(|(at, _)| *at == byte) {
                if let Some((_, label)) = labels.next() {
                    out.push_str(label);
                }
            } else {
                out.push(ch);
            }
        }
        out
    }
}

/// The [`RichStyle`] covering slice-text byte `offset` in a captured `runs`
/// table, or [`RichStyle::plain`] if no run covers it (e.g. a `\n` join byte).
/// Runs are non-overlapping, document-order half-open ranges, so a linear scan
/// resolves the covering run.
fn slice_style_at(runs: &[(usize, usize, RichStyle)], offset: usize) -> RichStyle {
    runs.iter()
        .find(|(lo, hi, _)| offset >= *lo && offset < *hi)
        .map(|(_, _, s)| s.clone())
        .unwrap_or_else(RichStyle::plain)
}

/// Page geometry for the document — the pagination vocabulary's (P1)
/// GEOMETRY home, consumed by the P2 pagination engine (page carving)
/// and any page-preview consumer. **Model-carried document state**, not
/// a layout input: a word processor's page setup is part of the document
/// (serialized with it, mutated as an undoable edit — e.g. an app's AI
/// `set_margins` tool), so it lives on [`RichDocModel`] where the
/// [`crate::DocHistory`] snapshot (`model.clone()`) and
/// [`RichDocModel::restore`] round-trip it automatically.
///
/// All lengths are **typographic points** (72 pt = 1 inch — the doc
/// tier's native unit; a consumer holding inches converts at its own
/// boundary). Page-NUMBER display settings are presentation, not model,
/// and deliberately absent here. That absence is a DECIDED seam, not an
/// oversight: their home is the paged
/// view's `PresentationSettings` on the RichDocArea widget tier (e.g.
/// its `show_page_numbers` flag) — VIEW state, deliberately outside the
/// model and its [`crate::DocHistory`] undo. An app dialog that edits
/// geometry AND presentation in one Apply therefore stays only half
/// model-undoable by design; the presentation half is view
/// configuration, not a document edit.
///
/// Mutate via [`RichDocModel::set_page_setup`] (sanitizing, undoable);
/// read via [`RichDocModel::page_setup`].
/// One retained physical column in native document units. The terminal gap
/// remains authored source but is not charged for a nonexistent following frame.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct PageColumn {
    /// Positive finite width of this column's content frame.
    pub width: f32,
    /// Finite nonnegative space after this column.
    pub gap_after: f32,
}

impl PageColumn {
    /// A column `width` wide followed by `gap_after` of space.
    pub fn new(width: f32, gap_after: f32) -> Self {
        Self { width, gap_after }
    }
}
/// Select the sole active column geometry. Equal mode uses PageSetup's legacy
/// count/gap fields; explicit mode retains ordered immutable authored columns.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum PageColumns {
    /// Equal widths, preserving the existing count and gap behavior.
    #[default]
    Equal,
    /// Independent widths and gaps, never silently rescaled or equalized.
    Explicit(std::sync::Arc<[PageColumn]>),
}

/// Cosmetic rule between actual native body columns. File-format defaults
/// and appearance choices belong to the caller; this value owns explicit ink.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct PageColumnRule {
    /// Finite positive logical stroke width, clipped to the actual gutter.
    pub width: f32,
    /// Explicit solid paint, independent of a host application's appearance.
    pub color: Color,
}
/// Retained native paper, margins and active column source. Equal mode keeps
/// the historical count/gap contract; explicit mode owns immutable ordered
/// column widths and gaps. Clone this value when changing one property so an
/// unrelated edit retains authored unequal columns. Mutate document state via
/// `RichDocModel::set_page_setup` or the editor's input-safe property command.
/// Retained native paper, margins, columns and optional cosmetic gutter rule.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PageSetup {
    /// Active equal or explicit native column geometry.
    pub columns: PageColumns,
    /// Optional cosmetic inter-column rule; None preserves historical output.
    pub column_rule: Option<PageColumnRule>,
    /// Top body-edge policy, retained even with no bound header source.
    pub header_body_boundary: PageBodyBoundary,
    /// Bottom body-edge policy, retained even with no bound footer source.
    pub footer_body_boundary: PageBodyBoundary,
    /// Page width in points (default 612 — US Letter 8.5in).
    pub page_width: f32,
    /// Page height in points (default 792 — US Letter 11in).
    pub page_height: f32,
    /// Top margin in points (default 72 — 1in).
    pub margin_top: f32,
    /// Right margin in points (default 72).
    pub margin_right: f32,
    /// Bottom margin in points (default 72).
    pub margin_bottom: f32,
    /// Left margin in points (default 72).
    pub margin_left: f32,
    /// Number of text columns on a page, `>= 1` (default 1). The P2
    /// engine divides the content width into this many columns;
    /// [`DocBlock::ColumnBreak`] advances to the next one.
    pub column_count: u32,
    /// Horizontal gap BETWEEN adjacent columns in points (default 24 —
    /// a third of an inch, the word-processor-usual gutter). Unused
    /// (but preserved) while `column_count == 1`.
    pub column_gap: f32,
}

impl PageSetup {
    /// Set independent top and bottom body-edge intent. Physical margins keep
    /// their absolute nonnegative distances; only running-story reservation changes.
    #[must_use]
    pub fn with_body_boundaries(
        mut self,
        header: PageBodyBoundary,
        footer: PageBodyBoundary,
    ) -> Self {
        self.header_body_boundary = header;
        self.footer_body_boundary = footer;
        self
    }
    /// Set the retained native column rule policy.
    #[must_use]
    pub fn with_column_rule(mut self, value: Option<PageColumnRule>) -> Self {
        self.column_rule = value;
        self
    }

    /// This value with [`Self::columns`] set to `columns`.
    #[must_use]
    pub fn with_columns(mut self, columns: PageColumns) -> Self {
        self.columns = columns;
        self
    }

    /// This value with [`Self::page_width`] set to `page_width`.
    #[must_use]
    pub fn with_page_width(mut self, page_width: f32) -> Self {
        self.page_width = page_width;
        self
    }

    /// This value with [`Self::page_height`] set to `page_height`.
    #[must_use]
    pub fn with_page_height(mut self, page_height: f32) -> Self {
        self.page_height = page_height;
        self
    }

    /// This value with [`Self::margin_top`] set to `margin_top`.
    #[must_use]
    pub fn with_margin_top(mut self, margin_top: f32) -> Self {
        self.margin_top = margin_top;
        self
    }

    /// This value with [`Self::margin_right`] set to `margin_right`.
    #[must_use]
    pub fn with_margin_right(mut self, margin_right: f32) -> Self {
        self.margin_right = margin_right;
        self
    }

    /// This value with [`Self::margin_bottom`] set to `margin_bottom`.
    #[must_use]
    pub fn with_margin_bottom(mut self, margin_bottom: f32) -> Self {
        self.margin_bottom = margin_bottom;
        self
    }

    /// This value with [`Self::margin_left`] set to `margin_left`.
    #[must_use]
    pub fn with_margin_left(mut self, margin_left: f32) -> Self {
        self.margin_left = margin_left;
        self
    }

    /// This value with [`Self::column_count`] set to `column_count`.
    #[must_use]
    pub fn with_column_count(mut self, column_count: u32) -> Self {
        self.column_count = column_count;
        self
    }

    /// This value with [`Self::column_gap`] set to `column_gap`.
    #[must_use]
    pub fn with_column_gap(mut self, column_gap: f32) -> Self {
        self.column_gap = column_gap;
        self
    }
}

impl Default for PageSetup {
    /// US Letter, 1-inch margins, single column.
    fn default() -> Self {
        Self {
            columns: PageColumns::Equal,
            column_rule: None,
            header_body_boundary: PageBodyBoundary::Expand,
            footer_body_boundary: PageBodyBoundary::Expand,
            page_width: 612.0,
            page_height: 792.0,
            margin_top: 72.0,
            margin_right: 72.0,
            margin_bottom: 72.0,
            margin_left: 72.0,
            column_count: 1,
            column_gap: 24.0,
        }
    }
}

impl PageSetup {
    /// Canonical native geometry sanitizer shared by global and section source.
    /// Explicit columns refuse malformed source; equal-mode recoverable slop
    /// keeps the historical count/margin/gap normalization contract.
    pub fn normalized(self) -> Option<Self> {
        let finite = self.page_width.is_finite()
            && self.page_height.is_finite()
            && self.margin_top.is_finite()
            && self.margin_right.is_finite()
            && self.margin_bottom.is_finite()
            && self.margin_left.is_finite()
            && self.column_gap.is_finite();
        if !finite
            || self
                .column_rule
                .is_some_and(|r| !r.width.is_finite() || r.width <= 0.0)
            || self.page_width <= 0.0
            || self.page_height <= 0.0
        {
            return None;
        }
        let mut s = self;
        s.margin_top = s.margin_top.max(0.0);
        s.margin_right = s.margin_right.max(0.0);
        s.margin_bottom = s.margin_bottom.max(0.0);
        s.margin_left = s.margin_left.max(0.0);
        s.column_gap = s.column_gap.max(0.0);
        // Floor at 1 (a page has at least one column) and ceiling at
        // MAX_COLUMN_COUNT — a pathological count is REPAIRED (clamped), not
        // rejected, so it can never make the per-column frame / hit-test / carve
        // walks run O(column_count). See MAX_COLUMN_COUNT.
        s.column_count = s.column_count.clamp(1, MAX_COLUMN_COUNT);
        if s.content_width() <= 0.0 || s.content_height() <= 0.0 || !s.valid_columns() {
            return None;
        }
        Some(s)
    }
    /// Number of actual native frames. In explicit mode the legacy count/gap
    /// fields are retained inactive intent and do not describe equalized frames.
    pub fn effective_column_count(&self) -> u32 {
        match &self.columns {
            PageColumns::Equal => self.column_count.max(1),
            PageColumns::Explicit(v) => v.len() as u32,
        }
    }
    /// Effective width of an actual column, refusing an absent ordinal.
    pub fn column_width_at(&self, column: u32) -> Option<f32> {
        match &self.columns {
            PageColumns::Equal => (column < self.column_count.max(1)).then(|| self.column_width()),
            PageColumns::Explicit(v) => v.get(column as usize).map(|v| v.width),
        }
    }
    /// Validate retained explicit source against the accepted physical band.
    fn valid_columns(&self) -> bool {
        match &self.columns {
            PageColumns::Equal => true,
            PageColumns::Explicit(v) => {
                !v.is_empty()
                    && v.len() <= MAX_COLUMN_COUNT as usize
                    && v.iter().all(|c| {
                        c.width.is_finite()
                            && c.width > 0.0
                            && c.gap_after.is_finite()
                            && c.gap_after >= 0.0
                    })
                    && {
                        let sum = v
                            .iter()
                            .enumerate()
                            .map(|(at, c)| {
                                f64::from(c.width)
                                    + if at + 1 < v.len() {
                                        f64::from(c.gap_after)
                                    } else {
                                        0.0
                                    }
                            })
                            .sum::<f64>();
                        // Each retained f32 operand can carry half an ULP of rounding.
                        // Include the two physical-band subtractions. This bounded
                        // numerical budget is independent of application units.
                        let half_ulp = |x: f32| {
                            (if x.abs() == f32::MAX {
                                f64::from(x.abs())
                                    - f64::from(f32::from_bits(x.abs().to_bits() - 1))
                            } else {
                                f64::from(f32::from_bits(x.abs().to_bits() + 1))
                                    - f64::from(x.abs())
                            }) * 0.5
                        };
                        let budget = v
                            .iter()
                            .enumerate()
                            .map(|(at, c)| {
                                half_ulp(c.width)
                                    + if at + 1 < v.len() {
                                        half_ulp(c.gap_after)
                                    } else {
                                        0.0
                                    }
                            })
                            .sum::<f64>()
                            + half_ulp(self.page_width)
                            + half_ulp(self.margin_left)
                            + half_ulp(self.margin_right)
                            + half_ulp(self.content_width());
                        sum <= f64::from(self.content_width()) + budget
                    }
            }
        }
    }

    /// The horizontal content extent — `page_width` minus the side
    /// margins. Positive by [`RichDocModel::set_page_setup`]'s
    /// acceptance contract.
    pub fn content_width(&self) -> f32 {
        self.page_width - self.margin_left - self.margin_right
    }

    /// The vertical content extent — `page_height` minus top/bottom
    /// margins. Positive by the same contract.
    pub fn content_height(&self) -> f32 {
        self.page_height - self.margin_top - self.margin_bottom
    }

    /// The first column width; use `column_width_at` for a destination ordinal.
    /// In equal mode this is the width of every column — the [`Self::content_width`] split into
    /// [`Self::column_count`] equal columns with a [`Self::column_gap`] gutter
    /// between each adjacent pair: `(content_width - column_gap × (count − 1)) /
    /// count`, floored to `1.0`. `column_count` is treated as `max(1)`.
    ///
    /// This is the **wrap-width seam** the P2 pagination engine assumes and the
    /// paged RichDocArea (P3) feeds back into relayout: paragraphs must be
    /// shaped at column width for their line boxes to carve correctly across
    /// columns, so P3 wraps at `column_width()` rather than the full content
    /// width. Single-column setups return `content_width` (floored).
    pub fn column_width(&self) -> f32 {
        if let PageColumns::Explicit(columns) = &self.columns {
            return columns.first().map_or(1.0, |c| c.width);
        }
        let count = self.column_count.max(1) as f32;
        let raw = (self.content_width() - self.column_gap * (count - 1.0)) / count;
        raw.max(1.0)
    }

    /// The **page-local content rectangle**: origin at `(margin_left,
    /// margin_top)`, size `(content_width, content_height)` — the band all
    /// columns tile. Page-local means the origin is the page's own top-left
    /// `(0, 0)`; a consumer laying pages out on a canvas offsets by each page's
    /// position.
    ///
    /// Degenerate inputs are saturated exactly as [`Self::column_width`]
    /// floors: the width and height never go below `1.0`, so margins that
    /// exceed the page yield a `1×1` band at the margin origin rather than a
    /// negative-size Rect. (In a well-formed setup — the acceptance contract of
    /// [`RichDocModel::set_page_setup`] — both extents are already positive and
    /// the floor is inert.)
    pub fn content_rect(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            self.margin_left,
            self.margin_top,
            self.content_width().max(1.0),
            self.content_height().max(1.0),
        )
    }

    /// The **page-local rectangle of column `col`** (0-based), the INVERSE-query
    /// geometry the paged consumer places each column's slices into: `x =
    /// margin_left + col × (column_width + column_gap)`, `y = margin_top`, size
    /// `(column_width, content_height)`. For a single-column setup this equals
    /// [`Self::content_rect`].
    ///
    /// `col` is bounds-checked against [`Self::column_count`] (treated as
    /// `max(1)`, mirroring [`Self::column_width`]): an out-of-range column
    /// returns `None` rather than a clamped or garbage Rect — the caller
    /// decides how to treat an over-count query, and never silently paints into
    /// a nonexistent column. Width/height are saturated to `≥ 1.0` like
    /// [`Self::content_rect`].
    pub fn column_rect(
        &self,
        col: u32,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        let count = self.effective_column_count();
        if col >= count {
            return None;
        }
        let cw = self.column_width_at(col)?;
        let x = self.margin_left
            + match &self.columns {
                PageColumns::Equal => col as f32 * (cw + self.column_gap),
                PageColumns::Explicit(columns) => columns[..col as usize]
                    .iter()
                    .map(|c| f64::from(c.width) + f64::from(c.gap_after))
                    .sum::<f64>() as f32,
            };
        Some(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            x,
            self.margin_top,
            cw,
            self.content_height().max(1.0),
        ))
    }
}

/// The rich-document model: an ordered list of blocks.
///
/// See the module docs for the tier positioning and invariants. All
/// mutations route through the op methods so both version counters and
/// the ≥1-paragraph invariant hold. `Clone` serves the undo snapshot
/// ([`crate::DocHistory`]); restoring a historical snapshot goes through
/// [`Self::restore`] — see its version-stamping contract. The shared atomic
/// transaction may adopt its own current-revision draft after checking that
/// the live revision has not advanced; that preserves native edit stamps.
#[derive(Debug, Clone)]
pub struct RichDocModel {
    blocks: Vec<DocBlock>,
    version: u64,
    next_id: u64,
    /// Row/column identity high-water mark, retained across restore.
    next_axis_id: u64,
    /// Page geometry (pagination P1) — see [`PageSetup`]. Snapshot via
    /// the derived `Clone`; restored by [`Self::restore`].
    page_setup: PageSetup,
    /// What a new table seeds from — see [`DocTableDefaults`].
    /// Snapshot via the derived `Clone`; restored by [`Self::restore`].
    table_defaults: DocTableDefaults,
    anchors: AnchorStore,
    /// What the running managed write moved, while another view is bound.
    moves: Option<follow::DocMoves>,
    regions: RegionStore,
    notes: NoteStore,
    sections: sections::SectionStore,
    styles: StyleStore,
    page_numbering: DocPageNumbering,
    lists: ListStore,
    /// [`Self::field_facts`] as last answered, with the document version it
    /// was answered for.
    field_facts: core::cell::Cell<Option<(u64, notes::FieldFacts)>>,
    /// [`Self::kept_proofing_text`] as last answered, with the document
    /// version it was answered for.
    proofing: proofing::KeptProofingText,
}

impl Default for RichDocModel {
    fn default() -> Self {
        Self::new()
    }
}

impl RichDocModel {
    /// Whether the paragraph at `idx` holds the very same text allocation
    /// in `self` and in `other` (tests only).
    #[cfg(test)]
    pub(crate) fn shares_paragraph_text_with(&self, other: &Self, idx: usize) -> bool {
        match (&self.blocks[idx], &other.blocks[idx]) {
            (DocBlock::Paragraph(a), DocBlock::Paragraph(b)) => a.text.shares_with(&b.text),
            _ => false,
        }
    }

    /// An empty document: exactly one empty paragraph.
    pub fn new() -> Self {
        let mut model = Self {
            blocks: Vec::new(),
            version: 0,
            next_id: 0,
            next_axis_id: 0,
            page_setup: PageSetup::default(),
            table_defaults: DocTableDefaults::default(),
            anchors: AnchorStore::default(),
            moves: None,
            regions: RegionStore::default(),
            notes: NoteStore::default(),
            sections: sections::SectionStore::default(),
            styles: StyleStore::default(),
            page_numbering: DocPageNumbering::default(),
            lists: ListStore::default(),
            field_facts: core::cell::Cell::new(None),
            proofing: proofing::KeptProofingText::default(),
        };
        let para = model.mint_paragraph(StyledString::new());
        model.blocks.push(DocBlock::Paragraph(para));
        model
    }

    fn mint_id(&mut self) -> BlockId {
        let id = BlockId(self.next_id);
        self.next_id += 1;
        id
    }

    fn mint_axis_id(&mut self) -> u64 {
        let id = self.next_axis_id;
        self.next_axis_id = id
            .checked_add(1)
            .expect("document axis identities exhausted");
        id
    }

    fn mint_paragraph(&mut self, text: StyledString) -> DocParagraph {
        self.mint_paragraph_with(text, ParagraphProps::default())
    }

    fn mint_paragraph_with(&mut self, text: StyledString, props: ParagraphProps) -> DocParagraph {
        DocParagraph {
            formatting: ParagraphFormatting {
                document_defaults: self.styles.defaults_binding(),
                ..ParagraphFormatting::default()
            },
            id: self.mint_id(),
            version: 0,
            props,
            text: text.into(),
            usv_len: core::cell::Cell::new(None),
        }
    }

    /// Bump the document counter and stamp `block` with it. ALL version
    /// bumps route through here so every `(BlockId, version)` pair a
    /// layout cache ever sees is globally unique — including across an
    /// undo [`Self::restore`], where naive per-block `+= 1` counters
    /// would re-mint an already-cached pair for different content.
    fn touch(&mut self, block: usize) {
        let binding = self.styles.defaults_binding();
        if let Some(DocBlock::Paragraph(paragraph)) = self.blocks.get_mut(block) {
            if paragraph.formatting.document_defaults.is_none() {
                paragraph.formatting.document_defaults = binding;
            }
        }
        self.version += 1;
        let v = self.version;
        self.blocks[block].set_version(v);
    }

    /// The paragraph at `idx` — panics on a structural block (carets
    /// only ever address paragraphs; use [`Self::block`] for the
    /// general accessor). When `idx` may name a table, rule, break or embed,
    /// or lie past the end — walking `0..block_count()` — use
    /// [`Self::get_paragraph`].
    ///
    /// # Panics
    ///
    /// If `idx` is out of range or names a structural block rather than a paragraph.
    #[track_caller]
    pub fn paragraph(&self, idx: usize) -> &DocParagraph {
        self.blocks[idx]
            .as_paragraph()
            .expect("caret-addressed block must be a paragraph")
    }

    fn para_mut(&mut self, idx: usize) -> &mut DocParagraph {
        match &mut self.blocks[idx] {
            DocBlock::Paragraph(p) => p,
            _ => panic!("caret-addressed block must be a paragraph"),
        }
    }

    /// The paragraph at `idx`, or `None` when `idx` names a structural block
    /// (a table, rule, page or column break, embed) or lies past the end — the
    /// fallible twin of [`Self::paragraph`].
    pub fn get_paragraph(&self, idx: usize) -> Option<&DocParagraph> {
        self.blocks.get(idx)?.as_paragraph()
    }

    /// The block at `idx`.
    ///
    /// # Panics
    ///
    /// If `idx >= block_count()`; [`Self::get_block`] answers `None` instead.
    #[track_caller]
    pub fn block(&self, idx: usize) -> &DocBlock {
        &self.blocks[idx]
    }

    /// The block at `idx`, or `None` past the end — the fallible twin of
    /// [`Self::block`].
    pub fn get_block(&self, idx: usize) -> Option<&DocBlock> {
        self.blocks.get(idx)
    }

    /// Capture persistent identity from a current position. Invalid indices or
    /// mismatched paragraph/atomic kinds return None; text bytes normalize at
    /// the same resolver used when restoring an address.
    pub fn address_of(&self, target: ResolvedDocAddress) -> Option<DocAddress> {
        let mut address = match target {
            ResolvedDocAddress::Region {
                region,
                paragraph,
                pos,
                affinity,
            } => {
                let paragraph = self.region(region)?.paragraphs().get(paragraph)?;
                DocAddress::Region {
                    region,
                    block: paragraph.id(),
                    pos,
                    affinity,
                }
            }
            ResolvedDocAddress::Document { caret, affinity } => {
                let paragraph = self.blocks.get(caret.block)?.as_paragraph()?;
                DocAddress::Document {
                    block: paragraph.id(),
                    pos: caret.pos,
                    affinity,
                }
            }
            ResolvedDocAddress::Cell { caret, affinity } => {
                let table = self.blocks.get(caret.block)?.as_table()?;
                DocAddress::Cell {
                    table: table.id(),
                    row: table.row_id(caret.row)?,
                    col: table.col_id(caret.col)?,
                    pos: caret.pos,
                    affinity,
                }
            }
            ResolvedDocAddress::Atomic { block, affinity } => {
                let block = self.blocks.get(block)?;
                if !block.is_atomic() {
                    return None;
                }
                DocAddress::Document {
                    block: block.id(),
                    pos: BytePos(0),
                    affinity,
                }
            }
        };
        let pos = match self.resolve_address(address)? {
            ResolvedDocAddress::Region { pos, .. } => pos,
            ResolvedDocAddress::Document { caret, .. } => caret.pos,
            ResolvedDocAddress::Cell { caret, .. } => caret.pos,
            ResolvedDocAddress::Atomic { .. } => BytePos(0),
        };
        match &mut address {
            DocAddress::Document { pos: at, .. }
            | DocAddress::Cell { pos: at, .. }
            | DocAddress::Region { pos: at, .. } => *at = pos,
        }
        Some(address)
    }

    /// Resolve surviving identities without retargeting deleted cells by index.
    /// Text offsets clamp down to valid UTF-8 boundaries and affinity is kept.
    /// Atomic body blocks resolve as whole units, never paragraph carets.
    pub fn resolve_address(&self, address: DocAddress) -> Option<ResolvedDocAddress> {
        match address {
            DocAddress::Region {
                region,
                block,
                pos,
                affinity,
            } => {
                let source = self.region(region)?;
                let paragraph = source
                    .paragraphs()
                    .iter()
                    .position(|item| item.id() == block)?;
                let text = source.paragraphs()[paragraph].text().as_str();
                let mut byte = pos.0.min(text.len());
                byte = crate::grapheme::floor_char_boundary(text, byte);
                Some(ResolvedDocAddress::Region {
                    region,
                    paragraph,
                    pos: BytePos(byte),
                    affinity,
                })
            }
            DocAddress::Document {
                block,
                pos,
                affinity,
            } => {
                let index = self.blocks.iter().position(|item| item.id() == block)?;
                if let Some(paragraph) = self.blocks[index].as_paragraph() {
                    let text = paragraph.text().as_str();
                    let mut byte = pos.0.min(text.len());
                    byte = crate::grapheme::floor_char_boundary(text, byte);
                    Some(ResolvedDocAddress::Document {
                        caret: DocCaret {
                            block: index,
                            pos: BytePos(byte),
                        },
                        affinity,
                    })
                } else {
                    Some(ResolvedDocAddress::Atomic {
                        block: index,
                        affinity,
                    })
                }
            }
            DocAddress::Cell {
                table,
                row,
                col,
                pos,
                affinity,
            } => {
                let block = self.blocks.iter().position(|item| item.id() == table)?;
                let table = self.blocks[block].as_table()?;
                let row = table.row_index(row)?;
                let col = table.col_index(col)?;
                let cell = table.cell_or_default(row, col);
                let (paragraph, local) = cell.resolve_flat(pos.0);
                let prefix: usize = cell
                    .paras
                    .iter()
                    .take(paragraph)
                    .map(|p| p.text.as_str().len() + 1)
                    .sum();
                Some(ResolvedDocAddress::Cell {
                    caret: CellCaret {
                        block,
                        row,
                        col,
                        pos: BytePos(prefix + local.0),
                    },
                    affinity,
                })
            }
        }
    }

    /// Snapshot headings in native document order, including cell paragraphs
    /// addressed by their stable table/row/column identity and flat byte.
    pub fn outline(&self) -> DocOutline {
        outline::build(self)
    }

    /// Edit one paragraph story through the common body/cell editing contract.
    /// Invalid identities, atomic insertion targets and cross-story selections
    /// are refused before any mutation. Returned selections are collapsed.
    pub fn edit_text(
        &mut self,
        selection: DocSelection,
        edit: DocTextEdit<'_>,
    ) -> Option<DocSelection> {
        story_edit::edit(self, selection, edit)
    }

    /// Resolve one logical movement without changing storage or its revision.
    /// Shift extension keeps the original fixed endpoint inside the same story.
    pub fn move_selection(
        &self,
        selection: DocSelection,
        motion: DocTextMove,
        extend: bool,
    ) -> Option<DocSelection> {
        story_edit::move_selection(self, selection, motion, extend)
    }

    /// Apply one paragraph command within the addressed story. Returns true
    /// Owned immutable toolbar input from the one original carrier traversal.
    /// Empty-span voting and Active-boundary insertion readback remain distinct.
    /// This resolves named defaults for display; DocFormat retains stored samples.
    pub fn run_format(&self, selection: DocSelection) -> Option<DocRunFormat> {
        story_edit::run_query::query(self, selection)
    }

    /// Query the same native source walk with explicit ordinary-object eligibility.
    /// No object payloads, source, input or native selection are changed.
    pub fn run_format_in(
        &self,
        selection: DocSelection,
        scope: DocCharacterScope,
    ) -> Option<DocRunFormat> {
        story_edit::run_query::query_in(self, selection, scope)
    }
    /// Author character source with the same eligibility used by run_format_in.
    /// Existing edit_runs remains TextOnly. Object IDs/payloads remain exact.
    pub fn edit_runs_in(
        &mut self,
        selection: DocSelection,
        edit: RunEdit,
        scope: DocCharacterScope,
    ) -> Option<bool> {
        story_edit::run_formatting::selection_in(self, selection, edit, true, scope)
    }

    /// Author durable insertion defaults on one exact empty original paragraph.
    /// Body, original-cell and shared-region paragraphs use the same run edits.
    /// Nonempty/atomic/deleted/clamped targets refuse with InvalidSelection;
    /// invalid numeric edits refuse the whole batch with InvalidDefinition.
    /// Explicit neutral values retain direct intent; Clear restores inheritance.
    /// This changes no text or selection and creates no child StyledString Undo.
    pub fn edit_empty_paragraph_defaults(
        &mut self,
        address: DocAddress,
        edits: &[RunEdit],
    ) -> Result<bool, DocStyleError> {
        story_edit::empty_defaults::apply(self, address, edits)
    }

    /// Apply the canonical run request to exact endpoints in one native story.
    /// Invalid/cross-story endpoints and invalid values return None before writes.
    /// A valid collapsed selection is a version-silent Some(false); pending
    /// typing belongs to the existing editor slot, never this native model.
    pub fn edit_runs(&mut self, selection: DocSelection, edit: RunEdit) -> Option<bool> {
        story_edit::run_formatting::selection(self, selection, edit, true)
    }

    /// Compatibility entry for legacy normalized value setters over exact
    /// native story addresses. Same-value unbound requests remain quiet;
    /// new authored commands use edit_runs to retain explicit neutral ownership.
    /// Validation, rewriting and history ownership are shared with edit_runs.
    pub fn edit_runs_normalized(&mut self, selection: DocSelection, edit: RunEdit) -> Option<bool> {
        story_edit::run_formatting::selection(self, selection, edit, false)
    }

    /// Edit native paragraph properties only for a real change; invalid or
    /// cross-story selections never write.
    pub fn edit_paragraphs(&mut self, selection: DocSelection, edit: DocParagraphEdit) -> bool {
        story_edit::edit_paragraphs(self, selection, edit)
    }

    /// Set the owned tab ruler on touched body, original-cell or region
    /// paragraphs. None restores inheritance; Some(default) explicitly clears
    /// named tab stops. Native formatting/paste/history retain the same carrier.
    pub fn set_paragraph_tabs(
        &mut self,
        selection: DocSelection,
        tabs: Option<crate::ParagraphTabs>,
    ) -> Result<bool, DocFormatError> {
        story_edit::formatting::map_paragraph(self, selection, &|props, formatting| {
            let mut formatting = formatting.clone();
            formatting.tab_stops = tabs.clone();
            (props, formatting)
        })
        .ok_or(DocFormatError::InvalidSelection)
    }

    /// Convert an existing whole-paragraph list trigger in the same story.
    /// A noncollapsed selection is refused; unmatched text stays unchanged.
    pub fn convert_auto_list(&mut self, selection: DocSelection) -> Option<DocSelection> {
        story_edit::auto_list(self, selection)
    }

    /// Copy one addressed text selection, preserving native runs and object payloads.
    /// Cross-story and collapsed selections have no clipboard fragment.
    pub fn slice_selection(&self, selection: DocSelection) -> Option<DocClipSlice> {
        story_edit::copy(self, selection)
    }

    /// Replace one addressed selection with a native rich paragraph fragment.
    /// Body structural units stay whole; cells refuse those payloads before writing.
    pub fn paste_selection(
        &mut self,
        selection: DocSelection,
        slice: &DocClipSlice,
    ) -> Option<DocSelection> {
        story_edit::paste(self, selection, slice)
    }

    /// Capture stored run/paragraph formatting at one exact stable text address.
    /// Affinity chooses the neighboring run; deleted/clamped/atomic sources
    /// refuse. Inherited values stay inherited rather than resolving app styles.
    pub fn format_at(&self, address: DocAddress) -> Option<DocFormat> {
        story_edit::formatting::capture(self, address)
    }

    /// Stored Active-boundary context used by native pending typing commands.
    /// This uses the same boundary rule as run_format's collapsed insertion
    /// query, rather than format_at's affinity-selected formatting sample.
    /// Invalid, clamped or atomic addresses refuse without any source write.
    pub fn insertion_format(&self, address: DocAddress) -> Option<DocFormat> {
        story_edit::formatting::read(self, address, BoundaryInsertionStyle::Active)
    }

    /// Apply stored formatting through the common body/cell story algorithm.
    /// None refuses an invalid/cross-story selection; Some(false) is an exact
    /// no-op. Inline objects and body atomics retain their content and identity.
    /// Paragraph endpoint inclusion follows existing paragraph commands.
    pub fn apply_format(
        &mut self,
        selection: DocSelection,
        sample: &DocFormat,
        scope: DocFormatScope,
    ) -> Option<bool> {
        story_edit::formatting::apply(self, selection, sample, scope)
    }

    /// Replace one exact native story selection with an explicit paste policy.
    /// Source/Destination retain payloads and the receiving paragraph properties;
    /// Destination uses the model's insertion style (no editor pending policy).
    /// Plain uses caller-supplied text. Cells refuse structural rich fragments
    /// before deleting the selection, following ordinary rich paste.
    pub fn paste_special(
        &mut self,
        selection: DocSelection,
        paste: DocPaste<'_>,
    ) -> Option<DocSelection> {
        story_edit::formatting::paste(self, selection, paste)
    }

    /// Iterate the blocks in document order.
    pub fn blocks(&self) -> impl Iterator<Item = &DocBlock> {
        self.blocks.iter()
    }

    /// Document-level mutation counter (bumps on every edit).
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Number of blocks (always ≥ 1, at least one a paragraph).
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// The first paragraph index strictly AFTER `from` (arrow/caret
    /// navigation skips structural blocks).
    pub fn next_paragraph(&self, from: usize) -> Option<usize> {
        (from + 1..self.blocks.len()).find(|&i| !self.blocks[i].is_atomic())
    }

    /// The last paragraph index strictly BEFORE `from`.
    pub fn prev_paragraph(&self, from: usize) -> Option<usize> {
        (0..from.min(self.blocks.len()))
            .rev()
            .find(|&i| !self.blocks[i].is_atomic())
    }

    /// The full plain text of the document, blocks joined by `\n`
    /// (a structural block contributes an empty line — the plain-text
    /// convention for copy / accessibility; richer export is an
    /// exporter concern).
    ///
    /// A [`DocBlock::Table`] contributes its cells'
    /// text in **ROW-MAJOR** order (`row in 0..rows { col in 0..cols }`), the
    /// cell texts `\n`-joined — so a table's cell text occupies a CONTIGUOUS
    /// flat-offset span between its surrounding blocks and the ⌘F find engine
    /// (which reads this snapshot verbatim) enumerates cell matches row-major.
    /// [`Self::cell_caret_at_flat`] is the exact inverse of this layout. All
    /// contribution accounting flows through the SSOT [`Self::block_flat_text`].
    pub fn full_text(&self) -> String {
        let mut out = String::new();
        for i in 0..self.blocks.len() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&self.block_flat_text(i));
        }
        out
    }

    /// The flat text a single block contributes to [`Self::full_text`] — the
    /// SSOT the `\n`-join, the `caret ↔ flat offset` mapping
    /// ([`Self::flat_block_at`]), and the cell resolver ([`Self::cell_caret_at_flat`])
    /// all agree through. A paragraph contributes its text; a
    /// [`DocBlock::Table`] its cells' flat text ([`StyledParagraphCell::flat_text`]
    /// — a cell's own paragraphs `\n`-joined) row-major, `\n`-joined between
    /// cells; a caret-free atomic block (rule / embed / break) contributes
    /// nothing (just the inter-block join).
    pub fn block_flat_text(&self, block: usize) -> String {
        match self.blocks.get(block) {
            Some(DocBlock::Paragraph(p)) => p.text.as_str().to_string(),
            Some(DocBlock::Table(t)) => {
                let (rows, cols) = (t.rows(), t.cols());
                if rows == 0 || cols == 0 {
                    return String::new();
                }
                let mut cells = Vec::with_capacity((rows as usize) * (cols as usize));
                for r in 0..rows {
                    for c in 0..cols {
                        cells.push(t.cell_or_default(r, c).flat_text());
                    }
                }
                cells.join("\n")
            }
            _ => String::new(),
        }
    }

    /// The byte length [`Self::block_flat_text`] contributes for `block`,
    /// computed WITHOUT materializing the string (the offset-walk fast path,
    /// so a paragraph-only document's find pays no per-block allocation).
    pub fn block_flat_text_len(&self, block: usize) -> usize {
        match self.blocks.get(block) {
            Some(DocBlock::Paragraph(p)) => p.len().0,
            Some(DocBlock::Table(t)) => {
                let (rows, cols) = (t.rows() as usize, t.cols() as usize);
                let n = rows * cols;
                if n == 0 {
                    return 0;
                }
                // Σ cell flat-text lengths + (n − 1) single-byte `\n` cell
                // joins (each cell's flat length already accounts its own
                // intra-cell paragraph `\n` joins — see
                // `StyledParagraphCell::flat_len`).
                let mut total = n - 1;
                for r in 0..rows {
                    for c in 0..cols {
                        total += t.cell_or_default(r as u32, c as u32).flat_len();
                    }
                }
                total
            }
            _ => 0,
        }
    }

    /// Locate the block whose [`Self::full_text`] span contains flat `offset`,
    /// returning `(block, local)` where `local` is the offset WITHIN that
    /// block's flat text (`offset` clamps to the last block's end past EOF).
    /// The SSOT both the doc-caret mapping and the cell resolver walk. It
    /// accounts a [`DocBlock::Table`]'s full contributed length, so a
    /// paragraph AFTER a table maps to the correct flat offset.
    pub fn flat_block_at(&self, offset: usize) -> (usize, usize) {
        let mut start = 0usize;
        for block in 0..self.blocks.len() {
            if block > 0 {
                start += 1; // the inter-block `\n` join
            }
            let len = self.block_flat_text_len(block);
            if offset <= start + len {
                return (block, offset - start);
            }
            start += len;
        }
        let last = self.blocks.len().saturating_sub(1);
        (last, self.block_flat_text_len(last))
    }

    /// Resolve flat `offset` (into [`Self::full_text`]) to a [`CellCaret`] iff
    /// it lands inside a [`DocBlock::Table`]'s row-major cell span; `None` for
    /// a paragraph / caret-free-atomic offset (those resolve to a [`DocCaret`]
    /// through the widget-tier `flat_to_caret`). The exact inverse of the
    /// [`Self::full_text`] row-major cell layout: prefix-sum over per-cell text
    /// lengths (+1 for each inter-cell `\n`) within the block — the
    /// `(row, col)`-keyed find address.
    pub fn cell_caret_at_flat(&self, offset: usize) -> Option<CellCaret> {
        let (block, mut local) = self.flat_block_at(offset);
        let t = self.blocks.get(block)?.as_table()?;
        let (rows, cols) = (t.rows(), t.cols());
        if rows == 0 || cols == 0 {
            return None;
        }
        let total = (rows as usize) * (cols as usize);
        let mut seen = 0usize;
        for r in 0..rows {
            for c in 0..cols {
                let cell = t.cell_or_default(r, c);
                let text = cell.flat_text();
                let clen = text.len();
                if local <= clen {
                    // Clamp to a char boundary (a match start is always on one,
                    // but a join-byte offset defensively snaps back). `pos` is
                    // the byte offset within the cell's JOINED flat text
                    // (`StyledParagraphCell::flat_text`); the editing tier maps
                    // it to a `(para, BytePos)` via `resolve_flat`.
                    local = crate::grapheme::floor_char_boundary(&text, local);
                    return Some(CellCaret {
                        block,
                        row: r,
                        col: c,
                        pos: BytePos(local),
                    });
                }
                local -= clen;
                seen += 1;
                if seen < total {
                    // Step over the single-byte inter-cell `\n` join.
                    local = local.saturating_sub(1);
                }
            }
        }
        // Past the last cell's end — land at the final cell's end.
        let (r, c) = (rows - 1, cols - 1);
        let end = t.cell_or_default(r, c).flat_len();
        Some(CellCaret {
            block,
            row: r,
            col: c,
            pos: BytePos(end),
        })
    }

    /// Append a paragraph with uniform `style` to the end of the
    /// document (seeding/convenience; replaces the trailing empty
    /// paragraph of a fresh document only when it is the untouched
    /// original seed — see `Self::is_pristine_original_seed`).
    ///
    /// Replacing over the seed IN PLACE (rather than appending after it)
    /// keeps a fresh document from carrying a leading blank line, and —
    /// now that atomics can lead a document via [`Self::push_table`] /
    /// [`Self::push_embed`] / [`Self::push_rule`] — from carrying a
    /// TRAILING husk: `new()` → `push_table` → `push_paragraph("x")`
    /// yields `[Table, Para("x")]`, the seed swallowed at either end.
    ///
    /// Text that holds engine hard separators becomes consecutive paragraphs, one
    /// per piece (CR LF counts once), the way [`Self::insert_text`] splits typed
    /// input; the returned id is the LAST one. Use
    /// [`Self::push_paragraph_with_breaks`] with `Preserve` for original-source
    /// restore that keeps native breaks inside one paragraph. Never a panic.
    pub fn push_paragraph(&mut self, text: &str, style: RichStyle) -> BlockId {
        self.push_paragraph_with_breaks(text, style, DocStoredParagraphBreaks::Reject)
    }
    /// Append original-source paragraphs with explicit separator intent. `Preserve`
    /// retains native hard breaks inside ONE paragraph without splitting or changing
    /// bytes; `Reject` splits at them into consecutive paragraphs and returns the
    /// last one's id.
    pub fn push_paragraph_with_breaks(
        &mut self,
        text: &str,
        style: RichStyle,
        breaks: DocStoredParagraphBreaks,
    ) -> BlockId {
        if breaks == DocStoredParagraphBreaks::Preserve {
            return self.push_one_paragraph(text, style);
        }
        let mut pieces = split_hard_breaks(text);
        let last = pieces.pop().unwrap_or_default();
        for piece in pieces {
            self.push_one_paragraph(piece, style.clone());
        }
        self.push_one_paragraph(last, style)
    }
    /// Append exactly one paragraph holding `text` verbatim (the seeding engine).
    fn push_one_paragraph(&mut self, text: &str, style: RichStyle) -> BlockId {
        let mut adoption = named_styles::StyleAdoption::new(&self.styles, &self.lists);
        let style = adoption.run(&style);
        let para = self.mint_paragraph(StyledString::with_text(text, style));
        let id = para.id;
        // When the LAST block is the pristine original seed, replace it
        // in place — otherwise a document seeded with a leading atomic
        // would keep the seed as a trailing empty husk.
        if self.last_is_pristine_original_seed() {
            let last = self.blocks.len() - 1;
            self.transform_anchors(AnchorChange::RemoveBlock(self.blocks[last].id()));
            self.blocks[last] = DocBlock::Paragraph(para);
        } else {
            self.blocks.push(DocBlock::Paragraph(para));
        }
        self.version += 1;
        adoption.commit(self);
        id
    }

    /// True when the block at `idx` is the PRISTINE ORIGINAL SEED — the
    /// single empty paragraph [`Self::new`] mints as `BlockId(0)` at
    /// `version == 0`.
    ///
    /// **Identity rule (load-bearing for the seeding ops).** A block
    /// qualifies ONLY when it is a [`DocBlock::Paragraph`] whose
    /// `id() == BlockId(0)`, whose `version() == 0`, and that
    /// `is_empty()`. `BlockId(0)` is minted exactly once — `new()` mints
    /// the seed first, with `next_id` starting at 0 — and every edit
    /// bumps `version` through [`Self::touch`] (an undo [`Self::restore`]
    /// re-stamps versions too). So an IMPORTED empty paragraph (a freshly
    /// minted `id != 0`) is never mistaken for the seed, and an
    /// edited-then-emptied paragraph (`version > 0`) is likewise never
    /// mistaken for it — neither is ever swallowed by a seeding op.
    fn is_pristine_original_seed(&self, idx: usize) -> bool {
        matches!(
            &self.blocks[idx],
            DocBlock::Paragraph(p) if p.id == BlockId(0) && p.version == 0 && p.is_empty()
        )
    }

    /// True when the LAST block is the pristine original seed — the
    /// convenience the seeding ops branch on (see
    /// [`Self::is_pristine_original_seed`] for the identity rule).
    fn last_is_pristine_original_seed(&self) -> bool {
        !self.blocks.is_empty() && self.is_pristine_original_seed(self.blocks.len() - 1)
    }

    /// Append an atomic (rule/embed/table/break) `block` to the document —
    /// the shared engine behind [`Self::push_rule`], [`Self::push_embed`],
    /// [`Self::push_table`], [`Self::push_page_break`], and
    /// [`Self::push_column_break`].
    ///
    /// The atomic lands at the END of the document EXCEPT when the last
    /// block is the pristine original seed
    /// ([`Self::is_pristine_original_seed`]): then it is inserted
    /// immediately BEFORE that seed, so the seed slides to the end and
    /// stays the ≥1-paragraph-invariant trailing paragraph. Either way
    /// the inserted index is stamped via [`Self::touch`] (a fresh,
    /// globally unique `(id, version)` pair). Returns the inserted
    /// block's [`BlockId`].
    ///
    /// **Residual convention.** A document built as ONLY atomics keeps
    /// one trailing empty paragraph — the ≥1-paragraph invariant, the
    /// word-processor-usual trailing line.
    fn push_atomic(&mut self, block: DocBlock) -> BlockId {
        let id = block.id();
        let at = if self.last_is_pristine_original_seed() {
            self.blocks.len() - 1
        } else {
            self.blocks.len()
        };
        self.blocks.insert(at, block);
        self.touch(at);
        id
    }

    /// Append a horizontal rule to the end of the document (seeding
    /// convenience; [`Self::insert_rule_after`] is the editing op). On a
    /// pristine document the rule leads and the seed slides to the end —
    /// see `Self::push_atomic`.
    pub fn push_rule(&mut self) -> BlockId {
        let id = self.mint_id();
        self.push_atomic(DocBlock::Rule(DocRule { id, version: 0 }))
    }

    /// Append a forced PAGE break to the end of the document (seeding
    /// convenience; [`Self::insert_page_break_after`] is the editing op).
    /// On a pristine document the break leads and the seed slides to the
    /// end — see `Self::push_atomic`.
    pub fn push_page_break(&mut self) -> BlockId {
        let id = self.mint_id();
        self.push_atomic(DocBlock::PageBreak(DocBreak { id, version: 0 }))
    }

    /// Append a forced COLUMN break to the end of the document (seeding
    /// convenience; [`Self::insert_column_break_after`] is the editing
    /// op). On a pristine document the break leads and the seed slides to
    /// the end — see `Self::push_atomic`.
    pub fn push_column_break(&mut self) -> BlockId {
        let id = self.mint_id();
        self.push_atomic(DocBlock::ColumnBreak(DocBreak { id, version: 0 }))
    }

    /// Append an app-defined embed to the end of the document (seeding
    /// convenience; [`Self::insert_embed_after`] is the editing op). The
    /// payload is type-erased exactly as for the editing op. On a
    /// pristine document the embed leads and the seed slides to the end
    /// (so a document can START with an image) — see
    /// `Self::push_atomic`.
    pub fn push_embed(&mut self, payload: Rc<dyn Any>) -> BlockId {
        let id = self.mint_id();
        self.push_atomic(DocBlock::Embed(DocEmbed {
            id,
            version: 0,
            payload,
            sizing: DocEmbedSizing::Measured,
            placement: DocEmbedPlacement::Offset(0.0),
        }))
    }

    /// Append a `rows × cols` table to the end of the document (seeding
    /// convenience; [`Self::insert_table_block`] is the editing op — this
    /// constructs the same fresh empty [`DocTable`]). On a pristine
    /// document the table leads and the seed slides to the end (so a
    /// document can START with a table) — see `Self::push_atomic`.
    pub fn push_table(&mut self, rows: u32, cols: u32) -> BlockId {
        let table = self.mint_table(rows, cols);
        self.push_atomic(DocBlock::Table(table))
    }

    /// Insert a horizontal rule AFTER the caret's paragraph (the
    /// document convention: no paragraph split). Guarantees a paragraph
    /// follows the rule (inserting an empty one when the rule would be
    /// last or precede another atomic block) and returns the caret at
    /// that paragraph's start.
    pub fn insert_rule_after(&mut self, caret: DocCaret) -> DocCaret {
        let id = self.mint_id();
        self.insert_atomic_after(caret, DocBlock::Rule(DocRule { id, version: 0 }))
    }

    /// Insert a horizontal rule DIRECTLY after the block at `idx` — the
    /// index-addressed twin of [`Self::insert_rule_after`], reaching the
    /// splice points a [`DocCaret`] cannot (a rule between two adjacent
    /// atomics). `idx` clamps to the last block; a paragraph is guaranteed
    /// to follow; returns the caret at that paragraph's start.
    pub fn insert_rule_after_block(&mut self, idx: usize) -> DocCaret {
        let id = self.mint_id();
        self.insert_atomic_after_index(idx, DocBlock::Rule(DocRule { id, version: 0 }))
    }

    /// Insert a forced PAGE break AFTER the caret's paragraph (pagination
    /// P1; same conventions as [`Self::insert_rule_after`] — no paragraph
    /// split, a paragraph is guaranteed to follow, returns the caret at
    /// its start).
    pub fn insert_page_break_after(&mut self, caret: DocCaret) -> DocCaret {
        let id = self.mint_id();
        self.insert_atomic_after(caret, DocBlock::PageBreak(DocBreak { id, version: 0 }))
    }

    /// Insert a forced PAGE break DIRECTLY after the block at `idx` — the
    /// index-addressed twin of [`Self::insert_page_break_after`] (same
    /// conventions: `idx` clamps to the last block, a paragraph is
    /// guaranteed to follow, returns the caret at its start).
    pub fn insert_page_break_after_block(&mut self, idx: usize) -> DocCaret {
        let id = self.mint_id();
        self.insert_atomic_after_index(idx, DocBlock::PageBreak(DocBreak { id, version: 0 }))
    }

    /// Insert a forced COLUMN break AFTER the caret's paragraph
    /// (pagination P1; same conventions as [`Self::insert_rule_after`]).
    pub fn insert_column_break_after(&mut self, caret: DocCaret) -> DocCaret {
        let id = self.mint_id();
        self.insert_atomic_after(caret, DocBlock::ColumnBreak(DocBreak { id, version: 0 }))
    }

    /// Insert a forced COLUMN break DIRECTLY after the block at `idx` — the
    /// index-addressed twin of [`Self::insert_column_break_after`] (same
    /// conventions: `idx` clamps to the last block, a paragraph is
    /// guaranteed to follow, returns the caret at its start).
    pub fn insert_column_break_after_block(&mut self, idx: usize) -> DocCaret {
        let id = self.mint_id();
        self.insert_atomic_after_index(idx, DocBlock::ColumnBreak(DocBreak { id, version: 0 }))
    }

    /// Insert an app-defined embed block AFTER the caret's paragraph
    /// (same conventions as [`Self::insert_rule_after`]). The payload is
    /// type-erased; the widget's installed [`crate::DocEmbedRenderer`]
    /// measures and paints it.
    pub fn insert_embed_after(&mut self, caret: DocCaret, payload: Rc<dyn Any>) -> DocCaret {
        let id = self.mint_id();
        self.insert_atomic_after(
            caret,
            DocBlock::Embed(DocEmbed {
                id,
                version: 0,
                payload,
                sizing: DocEmbedSizing::Measured,
                placement: DocEmbedPlacement::Offset(0.0),
            }),
        )
    }

    /// Insert an app-defined embed block DIRECTLY after the block at `idx`
    /// — the index-addressed twin of [`Self::insert_embed_after`] (same
    /// conventions: `idx` clamps to the last block, a paragraph is
    /// guaranteed to follow, returns the caret at its start). The payload
    /// is type-erased exactly as for the caret twin.
    pub fn insert_embed_after_block(&mut self, idx: usize, payload: Rc<dyn Any>) -> DocCaret {
        let id = self.mint_id();
        self.insert_atomic_after_index(
            idx,
            DocBlock::Embed(DocEmbed {
                id,
                version: 0,
                payload,
                sizing: DocEmbedSizing::Measured,
                placement: DocEmbedPlacement::Offset(0.0),
            }),
        )
    }

    /// Insert a fresh EMPTY paragraph (default [`ParagraphProps`]) DIRECTLY
    /// after the block at `idx` — the PARAGRAPH member of the
    /// [`Self::insert_rule_after_block`] index-addressed family (G35).
    /// Reaches the slot a caret cannot: a paragraph between two ADJACENT
    /// atomics (a caret parked on the first clamp-resolves FORWARD past the
    /// second, so a [`Self::split_paragraph`] emulation cannot express it —
    /// and splitting would re-mint an existing paragraph's identity besides).
    /// Every pre-existing `(BlockId, version)` pair survives bit-for-bit;
    /// only the new paragraph is stamped (through `touch`, so the document
    /// counter bumps exactly once). `idx` clamps to the last block; unlike
    /// the atomic variants no follow-on paragraph needs minting (the insert
    /// IS a paragraph). Returns the caret at the new paragraph's start.
    ///
    /// The minted paragraph carries FRAMEWORK-default [`ParagraphProps`] —
    /// same as the trailing paragraphs the atomic `*_after_block` variants
    /// mint. A consumer whose app defaults differ (say `line_spacing: 1.1`)
    /// follows up with [`Self::set_paragraph_props`], or its documents will
    /// mix defaults.
    pub fn insert_paragraph_after_block(&mut self, idx: usize) -> DocCaret {
        // The ≥1-paragraph invariant guarantees `blocks` is never empty.
        let idx = idx.min(self.blocks.len() - 1);
        let at = idx + 1;
        let para = self.mint_paragraph(StyledString::new());
        self.blocks.insert(at, DocBlock::Paragraph(para));
        self.touch(at);
        DocCaret {
            block: at,
            pos: BytePos(0),
        }
    }

    /// Splice a freshly-minted break block BEFORE the caret's paragraph,
    /// returning the caret unmoved relative to its paragraph (the block
    /// index shifts by one). The [`Self::insert_slice`] re-materialization
    /// arm — the paste scan has ALREADY split at the break's preceding
    /// join, so the break slots exactly between the split halves;
    /// [`Self::insert_atomic_after`] (which splices AFTER a paragraph and
    /// may mint a trailing one) would land it a block too late.
    fn insert_break_before(&mut self, caret: DocCaret, kind: DocBreakKind) -> DocCaret {
        let caret = self.clamp(caret);
        let id = self.mint_id();
        let block = match kind {
            DocBreakKind::Page => DocBlock::PageBreak(DocBreak { id, version: 0 }),
            DocBreakKind::Column => DocBlock::ColumnBreak(DocBreak { id, version: 0 }),
        };
        self.blocks.insert(caret.block, block);
        self.touch(caret.block);
        DocCaret {
            block: caret.block + 1,
            pos: caret.pos,
        }
    }

    /// Caret-addressed atomic splice: resolve `caret` to a paragraph
    /// (forward past any atomic, per [`Self::clamp`]) and splice `block`
    /// AFTER it via [`Self::insert_atomic_after_index`]. The
    /// index-addressed core is the SSOT; this arm only supplies the
    /// clamp-resolved block index.
    fn insert_atomic_after(&mut self, caret: DocCaret, block: DocBlock) -> DocCaret {
        let caret = self.clamp(caret);
        self.insert_atomic_after_index(caret.block, block)
    }

    /// Splice an atomic `block` DIRECTLY after the block at `idx` (no
    /// clamp / no paragraph resolution — `idx` addresses the splice point
    /// verbatim). `idx` is clamped to the last valid block index (an
    /// out-of-range `idx` splices after the final block). Keeps the
    /// document convention that a PARAGRAPH is guaranteed to follow the
    /// inserted atomic: when the next block is not already a paragraph an
    /// empty one is minted, so two atomics never sit caret-adjacent.
    /// Returns the caret at the start of that following paragraph.
    ///
    /// The SSOT behind both the caret-addressed splices
    /// ([`Self::insert_atomic_after`]) and the index-addressed public
    /// variants ([`Self::insert_rule_after_block`] &c.). Index-addressing
    /// is strictly MORE expressive: "insert directly after block N" is
    /// inexpressible through a [`DocCaret`] when N and N+1 are both atomic
    /// (clamp resolves a caret on an atomic FORWARD, past N+1).
    fn insert_atomic_after_index(&mut self, idx: usize, block: DocBlock) -> DocCaret {
        // The ≥1-paragraph invariant guarantees `blocks` is never empty.
        let idx = idx.min(self.blocks.len() - 1);
        self.insert_atomic_at_index(idx + 1, block)
    }

    // One boundary splice for legacy after-block and explicit before-block commands.
    fn insert_atomic_at_index(&mut self, at: usize, block: DocBlock) -> DocCaret {
        self.blocks.insert(at, block);
        self.touch(at);
        let after = at + 1;
        let needs_para = !matches!(self.blocks.get(after), Some(DocBlock::Paragraph(_)));
        if needs_para {
            let para = self.mint_paragraph(StyledString::new());
            self.blocks.insert(after, DocBlock::Paragraph(para));
            self.touch(after);
        }
        DocCaret {
            block: after,
            pos: BytePos(0),
        }
    }

    /// Remove the ATOMIC block at index `block` whole — the
    /// block-selection deletion path (a selected rule/embed +
    /// Backspace/Delete). Paragraphs are NOT removable here (their
    /// deletion story is the text ops); an out-of-range or paragraph
    /// index is a no-op. Returns the caret resolved to the nearest
    /// surviving paragraph at the removal point (forward first — the
    /// ≥1-paragraph invariant guarantees one).
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a document without a paragraph (the model always holds at least one).
    pub fn remove_atomic(&mut self, block: usize) -> DocCaret {
        if block >= self.blocks.len() || !self.blocks[block].is_atomic() {
            return self.clamp(DocCaret {
                block,
                pos: BytePos(0),
            });
        }
        self.transform_anchors(AnchorChange::RemoveBlock(self.blocks[block].id()));
        self.blocks.remove(block);
        self.version += 1;
        // Re-stamp the block that slid into the slot (the same
        // convention as the boundary-deletion paths): the y-stack below
        // shifts, and a fresh (id, version) pair keeps every cache
        // honest about it.
        let touch_at = block.min(self.blocks.len() - 1);
        self.touch(touch_at);
        if block < self.blocks.len() {
            self.clamp(DocCaret {
                block,
                pos: BytePos(0),
            })
        } else {
            // The removed block was LAST: land at the end of the final
            // paragraph (clamp's forward-first resolution has nothing
            // forward to find).
            let p = self
                .prev_paragraph(self.blocks.len())
                .expect("document always contains a paragraph");
            DocCaret {
                block: p,
                pos: self.paragraph(p).len(),
            }
        }
    }

    /// Move the block at `from` to index `to`, returning `true` iff the
    /// document actually changed.
    ///
    /// **Identity is the point of this op.** No block is re-minted: every
    /// [`BlockId`] survives, every NON-moved block's `(id, version)` pair is
    /// bit-identical before and after, and the moved block keeps its id and its
    /// content. Callers can therefore reorder a document (drag-reorder, "move
    /// paragraph up/down") without invalidating any sibling's shape cache.
    ///
    /// **Version / damage convention.** `to` is clamped to
    /// `0..block_count-1` (a block can never move past the ends). On a real
    /// move exactly ONE `(BlockId, version)` pair is freshly stamped — the
    /// moved block's, via `Self::touch` at its landing slot — so damage /
    /// repaint stays honest about the block that relocated while every sibling's
    /// cache entry stays valid: this is the [`Self::remove_atomic`] convention
    /// (one fresh pair, NO full reflow), not a whole-document version sweep.
    /// The document counter therefore bumps exactly once.
    ///
    /// **No-ops are version-silent.** A `from` out of range, or a `from` that
    /// equals the clamped `to`, changes nothing: the document is not touched,
    /// the doc counter and every block version are unchanged, and the return is
    /// `false` (no phantom damage — the [`Self::set_paragraph_props`] guard).
    ///
    /// Any block kind is movable — paragraphs and atomics alike (rule / break /
    /// embed / table), including across each other; the model already tolerates
    /// adjacent atomics and a trailing atomic ([`Self::clamp`] resolves any
    /// caret off an atomic). The ≥1-paragraph invariant holds trivially:
    /// nothing is created or destroyed.
    ///
    /// **Undo.** The standard snapshot protocol carries a reorder with no
    /// op-specific wiring: a caller records a [`crate::SnapshotSource::Structural`]
    /// [`crate::DocHistory`] snapshot BEFORE calling, and [`Self::restore`]
    /// rewinds the block order, ids, and text on undo.
    ///
    /// # Panics
    ///
    /// Only if the internal reorder kernel rejects the already validated,
    /// non-adjacent source and destination. Caller indices outside the source
    /// range remain silent no-ops as described above.
    #[must_use = "false = nothing moved; the document is untouched"]
    pub fn move_block(&mut self, from: usize, to: usize) -> bool {
        if from >= self.blocks.len() {
            return false;
        }
        let to = to.min(self.blocks.len() - 1);
        if from == to {
            return false;
        }
        let boundary = if to > from { to + 1 } else { to };
        block_movement::reorder(&mut self.blocks, from..from + 1, boundary)
            .expect("validated non-adjacent legacy movement");
        // Stamp ONLY the moved block (remove_atomic convention): one fresh
        // (id, version) pair keeps damage honest while every sibling's
        // shape-cache entry stays valid — NO full reflow.
        self.touch(to);
        true
    }

    /// Toggle one run-format flag over `[a, b]` with the TOOLBAR
    /// convention: if every character in the span already carries the
    /// flag, CLEAR it, else SET it (the same all-set→clear shape as
    /// [`Self::toggle_list`]). Cross-block; atomic blocks are skipped;
    /// a block's zero-length end-slice contributes nothing; every
    /// OTHER per-run attribute is preserved run-by-run. Version-bumps
    /// only blocks whose runs actually changed (idempotent re-applies
    /// are version-silent). A collapsed range is a no-op — the
    /// pending-style-at-caret story is the recorded follow-on (the
    /// document lineage's `pending_style`).
    pub fn toggle_run_format(&mut self, a: DocCaret, b: DocCaret, fmt: RunFormat) {
        let a = self.clamp(a);
        let b = self.clamp(b);
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        if a == b {
            return;
        }
        // Pass 1: the tri-state read — On means every styled character
        // already carries the flag, so the toolbar convention CLEARS.
        let Some(state) = self.span_run_format(a, b, fmt) else {
            return;
        };
        let target = !state.is_on();
        // Pass 2: rewrite only the runs whose flag differs, preserving the rest
        // of each run's attributes. `fmt.put` carries the super/subscript mutual
        // exclusion, so toggling one script flag ON clears the other.
        self.rewrite_runs(
            a,
            b,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::Flag {
                    format: fmt,
                    on: target,
                },
            },
        );
    }

    /// Set one run-format flag over `[a, b]` to an ABSOLUTE state `on` — the
    /// twin of [`Self::toggle_run_format`] MINUS the tri-state read. Where the
    /// toggle probes the span and flips (the toolbar all-set→clear convention),
    /// this drives the span unconditionally to `on`: `on == true` sets the flag
    /// on every character, `on == false` clears it. It shares the identical
    /// rewrite pass, so every `rewrite_runs` guarantee carries over
    /// automatically — cross-block; atomic blocks skipped; inline-object bytes
    /// skipped; every OTHER per-run attribute preserved run-by-run; version-bumps
    /// only blocks whose runs actually changed (an idempotent re-apply is
    /// version-silent); a collapsed range is a version-silent no-op.
    ///
    /// **Script-exclusion precision.** Because `differs` selects ONLY runs that
    /// disagree with `on`, `RunFormat::put`'s super/subscript mutual exclusion
    /// (setting one script clears the other) fires solely on runs that are
    /// actually being changed. A run that already agrees with `on` is never
    /// rewritten, so its sibling script flag — and every other attribute — can
    /// never be clobbered. Consumers previously had to hand-roll exactly this
    /// care (skip the runs already in the target state) to avoid stomping the
    /// opposite script on an already-correct run; the op now guarantees it.
    pub fn set_run_format(&mut self, a: DocCaret, b: DocCaret, fmt: RunFormat, on: bool) {
        let (a, b) = match self.ordered_span(a, b) {
            Some(ab) => ab,
            None => return,
        };
        self.rewrite_runs(
            a,
            b,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::Flag { format: fmt, on },
            },
        );
    }

    /// The SINGLE range-rewrite engine behind [`Self::toggle_run_format`] and
    /// every `set_run_*` valued op. Over the already-clamped, already-ordered,
    /// non-collapsed span `[a, b]` it walks each paragraph slice, collects the
    /// runs for which `differs` is true, applies `apply` to a CLONE of each such
    /// run's style, and restyles only that run's TEXT sub-ranges (inline objects
    /// are skipped via [`text_subranges_excluding_objects`], so an object char
    /// keeps its own style). A block is `touch`ed (version-bumped) ONLY when a
    /// text sub-range was actually restyled — so an idempotent re-apply, an
    /// atomic block, a zero-length end-slice, or an object-only run is
    /// version-silent. `apply` must be consistent with `differs` (apply a change
    /// iff `differs` reported one) for the idempotence guarantee to hold.
    fn rewrite_runs(
        &mut self,
        a: DocCaret,
        b: DocCaret,
        op: story_edit::run_formatting::RunRewrite,
    ) {
        story_edit::run_formatting::body(self, a, b, op);
    }

    /// Set the text (foreground) COLOR over `[a, b]` to `color` (`None` clears
    /// the override). Cross-block; atomic blocks and inline-object bytes are
    /// skipped; every OTHER per-run attribute is preserved run-by-run; only
    /// blocks whose runs actually change are version-bumped (idempotent
    /// re-applies are version-silent); a collapsed range is a no-op. Mirrors
    /// [`Self::toggle_run_format`]'s rewrite pass for a valued attribute.
    pub fn set_run_color(&mut self, a: DocCaret, b: DocCaret, color: Option<Color>) {
        let (a, b) = match self.ordered_span(a, b) {
            Some(ab) => ab,
            None => return,
        };
        self.rewrite_runs(
            a,
            b,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::Color(color),
            },
        );
    }

    /// Set the HIGHLIGHT (background wash) color over `[a, b]` to `color`
    /// (`None` clears it). Same span/preservation/version semantics as
    /// [`Self::set_run_color`].
    pub fn set_run_highlight(&mut self, a: DocCaret, b: DocCaret, color: Option<Color>) {
        let (a, b) = match self.ordered_span(a, b) {
            Some(ab) => ab,
            None => return,
        };
        self.rewrite_runs(
            a,
            b,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::Highlight(color),
            },
        );
    }

    /// Set the LINK target over `[a, b]` to `link` (`None` clears the link).
    /// A `Some("")` is normalized to `None` — an empty href is never stored, so
    /// applying `Some("")` over a linked range CLEARS the link exactly as an
    /// explicit `None` would (an empty href carries no destination, and storing
    /// it would only defeat run coalescing). Same span/preservation/version
    /// semantics as [`Self::set_run_color`].
    pub fn set_run_link(&mut self, a: DocCaret, b: DocCaret, link: Option<String>) {
        let (a, b) = match self.ordered_span(a, b) {
            Some(ab) => ab,
            None => return,
        };
        self.rewrite_runs(
            a,
            b,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::Link(link),
            },
        );
    }

    /// Set the FONT-FAMILY override over `[a, b]` to `family` (`None` inherits
    /// the base family). A `Some("")` is normalized to `None` — an empty family
    /// name is never stored (it would shape as "inherit" anyway, so storing it
    /// would only defeat run coalescing). Same span/preservation/version
    /// semantics as [`Self::set_run_color`].
    pub fn set_run_font_family(&mut self, a: DocCaret, b: DocCaret, family: Option<String>) {
        let (a, b) = match self.ordered_span(a, b) {
            Some(ab) => ab,
            None => return,
        };
        self.rewrite_runs(
            a,
            b,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::FontFamily(family),
            },
        );
    }

    /// Set the FONT-SIZE override (logical px) over `[a, b]` to `size` (`None`
    /// inherits the paragraph/widget base size). A `Some(px)` that is
    /// non-finite or `<= 0.0` is REJECTED — the whole op is a version-silent
    /// no-op, so a garbage size is never stored (the struct-level shaper guard
    /// is only the defense-in-depth backstop; decision 4). Same
    /// span/preservation/version semantics as [`Self::set_run_color`].
    pub fn set_run_font_size(&mut self, a: DocCaret, b: DocCaret, size: Option<f32>) {
        let (a, b) = match self.ordered_span(a, b) {
            Some(ab) => ab,
            None => return,
        };
        self.rewrite_runs(
            a,
            b,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::FontSize(size),
            },
        );
    }

    /// Strip ALL run-level styling over `[a, b]` in ONE pass — the six
    /// [`RunFormat`] flags (bold/italic/underline/strikethrough/superscript/
    /// subscript) AND every valued attribute (color, highlight, link,
    /// font_family, font_size) all return to their inherit/off defaults, so the
    /// span inherits its paragraph defaults (the widget base when unbound). This is the single
    /// op behind a "clear formatting" command: one rewrite pass instead of the
    /// up-to-ten separate `set_run_*` / `toggle_run_format` calls a consumer
    /// would otherwise chain (each of which would be its own undo step app-side).
    ///
    /// Same span/preservation/version semantics as [`Self::set_run_color`]:
    /// cross-block; atomic blocks and inline-object bytes are skipped (an object
    /// char keeps its own style); a run is rewritten to neutral ONLY when it is
    /// not already neutral, so only blocks whose runs actually change are
    /// version-bumped (a re-apply over already-plain text is version-silent); a
    /// collapsed range is a no-op.
    ///
    /// This is the RUN tier ONLY. Paragraph-level properties — alignment, list
    /// membership / style, line spacing, number style, and the PARAGRAPH
    /// font-size ([`Self::set_font_size`]) — are NOT touched; only the per-run
    /// [`RichStyle`] is neutralized.
    pub fn clear_run_style(&mut self, a: DocCaret, b: DocCaret) {
        let (a, b) = match self.ordered_span(a, b) {
            Some(ab) => ab,
            None => return,
        };
        // Neutral == `RichStyle::default()` (all flags off, every valued
        // attribute `None`). `differs` is consistent with `apply` (both keyed on
        // "not already neutral"), so the shared engine's idempotence/version-
        // silence guarantee holds for the whole-style clear exactly as for a
        // single attribute.
        self.rewrite_runs(
            a,
            b,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::Clear,
            },
        );
    }

    // ── Card G112 — cell-tier run-format ops ────────────────────────────────
    //
    // While a `RichDocArea` cell edit is live the widget's run-format mutators
    // address the LIVE CELL, not the parked document span (the same redirect
    // `accessibility_text` performs — see the widget's `cell_format_span`). These
    // are the cell-tier twins of the document `set_run_*` / `toggle_run_format` /
    // `clear_run_style` ops above: each operates over a cell's JOINED flat byte
    // range `[lo, hi)`, reusing the ONE cell-rewrite engine ([`Self::rewrite_cell_runs`])
    // and writing back through the single sanctioned cell-write door
    // ([`Self::set_table_cell`], whose version bump invalidates exactly this
    // table block in the layout cache). Every op returns `true` iff a run was
    // actually restyled, so the widget records ONE undo step / repaints only on
    // a real change (the doc-tier version-silence convention). The parked
    // document caret/selection is never read or moved — cell containment holds.

    /// **The SINGLE cell-run rewrite engine** (the cell-tier twin of
    /// [`Self::rewrite_runs`]). Over the cell `(table_idx, addr)`'s JOINED flat
    /// byte range `[lo, hi)`, walk each cell paragraph slice the range covers,
    /// restyle the runs for which `differs` is true (inline-object bytes skipped
    /// exactly as the document rewrite, so an object char keeps its own style),
    /// and — only if a run actually changed — write the edited cell back through
    /// [`Self::set_table_cell`]. `lo`/`hi` are clamped to the cell's flat length;
    /// a collapsed / empty / out-of-range span is a version-silent no-op.
    /// Returns `true` iff a run was restyled.
    fn rewrite_cell_runs(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        op: story_edit::run_formatting::RunRewrite,
    ) -> bool {
        story_edit::run_formatting::cell(self, table_idx, addr, lo, hi, op)
    }

    /// The tri-state read of one run-format axis over a cell's
    /// flat range `[lo, hi)` — the cell-tier twin of [`Self::span_run_format`]'s
    /// vote, driving [`Self::toggle_cell_run_format`]'s all-set→clear decision
    /// and the widget's in-cell toolbar read-back. `None` when the span holds no
    /// TEXT character (empty / object-only).
    fn cell_span_run_format(
        &self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        fmt: RunFormat,
    ) -> Option<FormatState> {
        let mut any_set = false;
        let mut any_clear = false;
        for s in self.cell_run_styles(table_idx, addr, lo, hi) {
            if fmt.get(&s) {
                any_set = true;
            } else {
                any_clear = true;
            }
        }
        match (any_set, any_clear) {
            (false, false) => None,
            (true, false) => Some(FormatState::On),
            (false, true) => Some(FormatState::Off),
            (true, true) => Some(FormatState::Mixed),
        }
    }

    /// The cloned [`RichStyle`] of every TEXT run a cell's flat
    /// range `[lo, hi)` covers (inline-object-only runs skipped), in order —
    /// the vote inputs the widget's in-cell [`caret_format`](crate) read-back
    /// folds into the run-tier `CaretFormat` fields exactly as the document
    /// `span_run_*` reads do. Named run/paragraph defaults are resolved for
    /// this vote; fully unbound legacy run carriers retain their exact raw
    /// clone. Empty for a collapsed / empty / out-of-range span.
    pub fn cell_run_styles(
        &self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
    ) -> Vec<RichStyle> {
        let mut out = Vec::new();
        if story_edit::run_query::legacy_cell(self, table_idx, addr, lo, hi, |sample| {
            if let Some(style) = sample.projected() {
                out.push(style);
            }
            std::ops::ControlFlow::<()>::Continue(())
        })
        .is_none()
        {
            return Vec::new();
        }
        out
    }

    /// The [`ParagraphProps`] of every cell paragraph a cell's
    /// flat range `[lo, hi)` touches (>= 1 entry, tolerating an empty `paras`).
    /// The widget's in-cell toolbar read-back votes these into the
    /// paragraph-tier `CaretFormat` fields exactly as its document
    /// paragraph-props walk does.
    pub fn cell_span_paragraph_props(
        &self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
    ) -> Vec<ParagraphProps> {
        let cell = match self.blocks.get(table_idx).and_then(|b| b.as_table()) {
            Some(t) if addr.row < t.rows && addr.col < t.cols => {
                t.cell_or_default(addr.row, addr.col)
            }
            _ => return vec![ParagraphProps::default()],
        };
        if cell.paras.is_empty() {
            return vec![ParagraphProps::default()];
        }
        let flat_len = cell.flat_len();
        let lo = lo.min(flat_len);
        let hi = hi.min(flat_len);
        let (pi_lo, _) = cell.resolve_flat(lo);
        let (pi_hi, _) = cell.resolve_flat(hi.max(lo));
        (pi_lo..=pi_hi)
            .map(|pi| cell.paras[pi].effective_props())
            .collect()
    }

    /// **Set one run-format flag over a cell's flat range to an
    /// ABSOLUTE state.** The cell-tier twin of [`Self::set_run_format`].
    pub fn set_cell_run_format(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        fmt: RunFormat,
        on: bool,
    ) -> bool {
        self.rewrite_cell_runs(
            table_idx,
            addr,
            lo,
            hi,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::Flag { format: fmt, on },
            },
        )
    }

    /// **Toggle one run-format flag over a cell's flat range** with
    /// the toolbar all-set→clear convention. The cell-tier twin of
    /// [`Self::toggle_run_format`]: an empty span SETS (nothing to toggle-off).
    pub fn toggle_cell_run_format(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        fmt: RunFormat,
    ) -> bool {
        let target = match self.cell_span_run_format(table_idx, addr, lo, hi, fmt) {
            Some(state) => !state.is_on(),
            None => true,
        };
        self.rewrite_cell_runs(
            table_idx,
            addr,
            lo,
            hi,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::Flag {
                    format: fmt,
                    on: target,
                },
            },
        )
    }

    /// **Set (or clear) the run foreground color over a cell's flat
    /// range.** The cell-tier twin of [`Self::set_run_color`].
    pub fn set_cell_run_color(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        color: Option<Color>,
    ) -> bool {
        self.rewrite_cell_runs(
            table_idx,
            addr,
            lo,
            hi,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::Color(color),
            },
        )
    }

    /// **Set (or clear) the run highlight wash over a cell's flat
    /// range.** The cell-tier twin of [`Self::set_run_highlight`].
    pub fn set_cell_run_highlight(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        color: Option<Color>,
    ) -> bool {
        self.rewrite_cell_runs(
            table_idx,
            addr,
            lo,
            hi,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::Highlight(color),
            },
        )
    }

    /// **Set (or clear) the run font-family override over a cell's
    /// flat range** (`Some("")` normalized to `None`). The cell-tier twin of
    /// [`Self::set_run_font_family`].
    pub fn set_cell_run_font_family(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        family: Option<String>,
    ) -> bool {
        self.rewrite_cell_runs(
            table_idx,
            addr,
            lo,
            hi,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::FontFamily(family),
            },
        )
    }

    /// **Set (or clear) the run font-size override over a cell's
    /// flat range** (a non-finite / `<= 0` size is REJECTED — a version-silent
    /// no-op). The cell-tier twin of [`Self::set_run_font_size`].
    pub fn set_cell_run_font_size(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        size: Option<f32>,
    ) -> bool {
        self.rewrite_cell_runs(
            table_idx,
            addr,
            lo,
            hi,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::FontSize(size),
            },
        )
    }

    /// **Strip ALL run-level styling over a cell's flat range in ONE
    /// pass.** The cell-tier twin of [`Self::clear_run_style`].
    pub fn clear_cell_run_style(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
    ) -> bool {
        self.rewrite_cell_runs(
            table_idx,
            addr,
            lo,
            hi,
            story_edit::run_formatting::RunRewrite {
                scope: DocCharacterScope::TextOnly,
                authored: false,
                edit: RunEdit::Clear,
            },
        )
    }

    /// Clamp + order the endpoints; `None` for a collapsed span (the shared
    /// entry-guard of the `set_run_*` ops — the same clamp/order/collapsed-no-op
    /// prologue as [`Self::toggle_run_format`]).
    fn ordered_span(&self, a: DocCaret, b: DocCaret) -> Option<(DocCaret, DocCaret)> {
        let a = self.clamp(a);
        let b = self.clamp(b);
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        if a == b {
            None
        } else {
            Some((a, b))
        }
    }

    /// Tri-state read of one run-format axis over `[a, b]` — the
    /// toolbar read-back, and [`Self::toggle_run_format`]'s pass 1.
    /// Cross-block; atomic blocks and a block's zero-length end-slice
    /// contribute nothing. `None` when the span holds no styled
    /// characters at all (collapsed, or atomic/empty-slice-only) — the
    /// caller falls back to its caret convention.
    pub fn span_run_format(&self, a: DocCaret, b: DocCaret, fmt: RunFormat) -> Option<FormatState> {
        let (mut any_set, mut any_clear) = (false, false);
        let _ = story_edit::run_query::legacy_body(self, a, b, |sample| {
            if let Some(style) = sample.projected() {
                if fmt.get(&style) {
                    any_set = true;
                } else {
                    any_clear = true;
                }
            }
            if any_set && any_clear {
                std::ops::ControlFlow::Break(())
            } else {
                std::ops::ControlFlow::Continue(())
            }
        });
        match (any_set, any_clear) {
            (false, false) => None,
            (true, false) => Some(FormatState::On),
            (false, true) => Some(FormatState::Off),
            (true, true) => Some(FormatState::Mixed),
        }
    }

    /// The SINGLE vote engine behind every `span_run_*` valued read — the
    /// valued analog of [`Self::span_run_format`]'s pass. `read` extracts one
    /// attribute value from a run's style; each voting TEXT character (runs that
    /// are entirely inline-object bytes cast no vote) contributes its value, and
    /// the result is [`SpanValue::Empty`] (nobody voted), [`SpanValue::Uniform`]
    /// (all voters agree), or [`SpanValue::Mixed`] (voters disagree).
    fn span_run_value<T: PartialEq>(
        &self,
        a: DocCaret,
        b: DocCaret,
        read: impl Fn(&RichStyle) -> T,
    ) -> SpanValue<T> {
        let mut acc = None;
        let result = story_edit::run_query::legacy_body(self, a, b, |sample| {
            if let Some(style) = sample.projected() {
                let value = read(&style);
                match &acc {
                    None => acc = Some(value),
                    Some(before) if *before != value => return std::ops::ControlFlow::Break(()),
                    _ => {}
                }
            }
            std::ops::ControlFlow::Continue(())
        });
        if result.is_break() {
            SpanValue::Mixed
        } else {
            match acc {
                None => SpanValue::Empty,
                Some(value) => SpanValue::Uniform(value),
            }
        }
    }

    /// Read-back of the run COLOR over `[a, b]` for the toolbar swatch — the
    /// valued analog of [`Self::span_run_format`]. `Uniform(None)` = the span is
    /// uniformly un-colored; `Uniform(Some(c))` = uniformly color `c`; `Mixed` =
    /// voters disagree; `Empty` = no styled characters (see [`SpanValue`]).
    pub fn span_run_color(&self, a: DocCaret, b: DocCaret) -> SpanValue<Option<Color>> {
        self.span_run_value(a, b, |s| s.color)
    }

    /// Read-back of the run HIGHLIGHT (background) over `[a, b]`. See
    /// [`Self::span_run_color`] for the `SpanValue` reading.
    pub fn span_run_highlight(&self, a: DocCaret, b: DocCaret) -> SpanValue<Option<Color>> {
        self.span_run_value(a, b, |s| s.highlight)
    }

    /// Read-back of the run LINK target over `[a, b]`. See
    /// [`Self::span_run_color`] for the `SpanValue` reading.
    pub fn span_run_link(&self, a: DocCaret, b: DocCaret) -> SpanValue<Option<String>> {
        self.span_run_value(a, b, |s| s.link.clone())
    }

    /// Read-back of the run FONT-FAMILY override over `[a, b]`. See
    /// [`Self::span_run_color`] for the `SpanValue` reading.
    pub fn span_run_font_family(&self, a: DocCaret, b: DocCaret) -> SpanValue<Option<String>> {
        self.span_run_value(a, b, |s| s.font_family.clone())
    }

    /// Read-back of the run FONT-SIZE override over `[a, b]`. See
    /// [`Self::span_run_color`] for the `SpanValue` reading.
    pub fn span_run_font_size(&self, a: DocCaret, b: DocCaret) -> SpanValue<Option<f32>> {
        self.span_run_value(a, b, |s| s.font_size)
    }

    /// Test-only mutable paragraph access (fixture styling).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn para_mut_for_test(&mut self, idx: usize) -> &mut DocParagraph {
        self.para_mut(idx)
    }

    /// Version-bump the INLINE OBJECT `id` inside the paragraph at `block`
    /// — the inline mirror of [`Self::touch_embed`]: the app
    /// mutated the object's (shared, interior-mutable) payload, so its
    /// measure-cache version bumps (the engine re-measures it) AND the block
    /// version bumps (the version-keyed paragraph reshape runs). Returns `false`
    /// (and no bump) when `block` is out of range, is not a paragraph, or does
    /// not hold the object `id`.
    #[must_use = "false = target not found; no damage was recorded"]
    pub fn touch_object(&mut self, block: usize, id: ObjectId) -> bool {
        if block >= self.blocks.len() {
            return false;
        }
        let bumped = matches!(self.blocks[block], DocBlock::Paragraph(_))
            && self.para_mut(block).text.edit().touch_object(id);
        if bumped {
            self.touch(block);
        }
        bumped
    }

    /// Version-bump the EMBED block at `block` — the
    /// [`crate::DocEmbedEvent::Changed`] path: an interactive embed
    /// mutated its (shared, interior-mutable) payload, so caches keyed
    /// `(BlockId, version)` must re-measure and repaint it. `false`
    /// (and no bump) for non-embeds / out-of-range.
    #[must_use = "false = target not found; no damage was recorded"]
    pub fn touch_embed(&mut self, block: usize) -> bool {
        if block < self.blocks.len() && matches!(self.blocks[block], DocBlock::Embed(_)) {
            self.touch(block);
            true
        } else {
            false
        }
    }

    /// Set the user-dragged **display box size** of the EMBED block at `block`
    /// — the framework home for an image's resized box. `Some(size)`
    /// pins the row to that size; `None` resets to renderer-measured (today's
    /// default). Because the field rides the derived [`Clone`], every
    /// [`crate::DocHistory`] snapshot carries it, so undo restores it for free.
    ///
    /// Returns `true` when `block` is a real embed and the value is
    /// ACCEPTED — whether or not it differed from the current one; the version
    /// bump (and the caller's need to snapshot) is signalled by the
    /// [`version()`](Self::version) delta, not the bool. Returns `false`
    /// (storing nothing, bumping nothing) when `block` is out of range, is not
    /// an embed (mirroring [`Self::touch_embed`]), or the `Some(size)` carries
    /// a non-finite or `<= 0` width or height — garbage never reaches the store.
    ///
    /// An equal-value write is accepted but bumps NO version (no layout-cache
    /// churn). A real change bumps BOTH the block and the document version,
    /// with the same damage semantics as [`Self::touch_embed`] — so the
    /// version-keyed embed row re-lays-out on the next relayout.
    #[must_use = "false = rejected; the document is untouched"]
    pub fn set_embed_display(&mut self, block: usize, display: Option<Size>) -> bool {
        if let Some(size) = display {
            let ok = size.width.is_finite()
                && size.width > 0.0
                && size.height.is_finite()
                && size.height > 0.0;
            if !ok {
                return false;
            }
        }
        match self.blocks.get_mut(block) {
            Some(DocBlock::Embed(e)) => {
                let sizing = display.map_or(DocEmbedSizing::Measured, DocEmbedSizing::Explicit);
                if e.sizing != sizing {
                    e.sizing = sizing;
                    self.touch(block);
                }
                true
            }
            _ => false,
        }
    }

    /// Set the **horizontal offset** of the EMBED block's display box from the
    /// content left edge, in logical px. Negatives are permitted
    /// (the box shifts left of the content edge); only a non-finite value is
    /// rejected. Like [`Self::set_embed_display`] the field round-trips through
    /// every history snapshot, so undo restores it for free.
    ///
    /// Returns `true` when `block` is a real embed and `x` is finite (whether
    /// or not it differed); `false` (bumping nothing) for a non-embed /
    /// out-of-range block or a non-finite `x`. An equal-value write bumps no
    /// version; a real change bumps both versions with [`Self::touch_embed`]'s
    /// damage semantics.
    #[must_use = "false = rejected; the document is untouched"]
    pub fn set_embed_x_offset(&mut self, block: usize, x: f32) -> bool {
        if !x.is_finite() {
            return false;
        }
        match self.blocks.get_mut(block) {
            Some(DocBlock::Embed(e)) => {
                if e.placement != DocEmbedPlacement::Offset(x) {
                    e.placement = DocEmbedPlacement::Offset(x);
                    self.touch(block);
                }
                true
            }
            _ => false,
        }
    }

    /// Replace the EMBED block's payload `Rc` under a version bump — **THE
    /// undo-correct route for a payload change**. Because a
    /// [`crate::DocHistory`] snapshot is a `model.clone()` that SHARES the
    /// payload `Rc`, swapping the whole `Rc` here (rather than mutating the
    /// payload's interior) leaves the snapshot pointing at the OLD payload — so
    /// undo genuinely restores it. In-place interior mutation of a shared
    /// payload, by contrast, is visible through every snapshot at once and
    /// remains outside history by construction (that is the `Rc`-sharing
    /// consequence, not a limitation this op could lift).
    ///
    /// Returns `true` and bumps both the block and the document version when
    /// `block` is an embed (the same damage semantics as [`Self::touch_embed`],
    /// so the row re-measures / repaints); `false` (bumping nothing) for a
    /// non-embed / out-of-range block.
    #[must_use = "false = rejected; the document is untouched"]
    pub fn replace_embed_payload(&mut self, block: usize, payload: Rc<dyn Any>) -> bool {
        match self.blocks.get_mut(block) {
            Some(DocBlock::Embed(e)) => {
                e.payload = payload;
                self.touch(block);
                true
            }
            _ => false,
        }
    }

    /// The [`DocTable`] at `idx` — panics on a non-table block. POST-validation
    /// re-borrows only: every public table op resolves (and rejects) its target
    /// through [`Self::table_mut_checked`] FIRST, so reaching this panic means
    /// an internal logic error, never bad caller input (mirroring
    /// [`Self::para_mut`] for paragraph ops).
    #[track_caller]
    fn table_mut(&mut self, idx: usize) -> &mut DocTable {
        match &mut self.blocks[idx] {
            DocBlock::Table(t) => t,
            _ => panic!("table structure op addressed a non-table block"),
        }
    }

    /// The [`DocTable`] at `idx`, or `None` for an out-of-range index or a
    /// non-table block — the VALIDATING resolver every public table op leads
    /// with, so bad caller input surfaces as the op's version-silent `false`
    /// (the [`Self::set_table_cell`] contract), never as a panic.
    fn table_mut_checked(&mut self, idx: usize) -> Option<&mut DocTable> {
        match self.blocks.get_mut(idx) {
            Some(DocBlock::Table(t)) => Some(t),
            _ => None,
        }
    }

    /// Insert a `rows`×`cols` [`DocBlock::Table`] AFTER the caret's paragraph
    /// (the [`Self::insert_rule_after`] / [`Self::insert_embed_after`] atomic
    /// splice convention: a paragraph is guaranteed to follow the table).
    /// The table wraps a fresh GR1 [`SparseGridModel`] of empty
    /// [`StyledParagraphCell`]s (sparse — unset cells cost nothing) and
    /// `version: 0`, is stamped through `touch`, and the returned caret lands
    /// at the start of the paragraph after the table (so the table's own
    /// index is `returned.block - 1`).
    ///
    /// Behavioral target (A): after this, `matches!(m.block(idx),
    /// DocBlock::Table(_))` and `m.block(idx).as_table().is_some()` are both
    /// `true`.
    pub fn insert_table_block(&mut self, caret: DocCaret, rows: u32, cols: u32) -> DocCaret {
        let table = self.mint_table(rows, cols);
        self.insert_atomic_after(caret, DocBlock::Table(table))
    }

    /// Insert a `rows`×`cols` [`DocBlock::Table`] DIRECTLY after the block
    /// at `idx` — the index-addressed twin of [`Self::insert_table_block`]
    /// (same conventions: `idx` clamps to the last block, a fresh empty
    /// [`DocTable`] with the K3 width-SSOT seeding, a paragraph is
    /// guaranteed to follow, returns the caret at its start so the table's
    /// own index is `returned.block - 1`).
    pub fn insert_table_after_block(&mut self, idx: usize, rows: u32, cols: u32) -> DocCaret {
        let table = self.mint_table(rows, cols);
        self.insert_atomic_after_index(idx, DocBlock::Table(table))
    }

    /// Mint a fresh empty `rows`×`cols` [`DocTable`] (the SSOT shared by
    /// [`Self::insert_table_block`] and [`Self::insert_table_after_block`]):
    /// a fresh GR1 [`SparseGridModel`] of empty [`StyledParagraphCell`]s,
    /// `version: 0`, and the K3 width-SSOT seeding (uniform default column
    /// weights, content-sized rows). The caller stamps it through `touch`
    /// on splice.
    fn mint_table(&mut self, rows: u32, cols: u32) -> DocTable {
        let id = self.mint_id();
        let row_ids = (0..rows).map(|_| RowId(self.mint_axis_id())).collect();
        let col_ids = (0..cols).map(|_| ColId(self.mint_axis_id())).collect();
        DocTable {
            id,
            version: 0,
            rows,
            cols,
            header_rows: 0,
            style_binding: None,
            style_look: DocTableStyleLook::default(),
            spacing: DocTableSpacing::default(),
            border_segments: HashMap::new(),
            border_defaults: None,
            inset_defaults: None,
            direct_insets: None,
            paragraph_defaults: self.styles.defaults_binding(),
            row_ids,
            col_ids,
            grid: Rc::new(SparseGridModel::<StyledParagraphCell>::new()),
            row_versions: HashMap::new(),
            col_versions: HashMap::new(),
            // The K3 SSOT: every column seeds a uniform default WEIGHT (equal
            // weights == today's even split under the K4 proportional layout);
            // every row seeds `0.0` (no minimum — content-sized).
            // U5-20: the document's table defaults (stock: Fill at 96.0).
            col_widths: vec![self.table_defaults.col_width; cols as usize],
            row_min_heights: vec![0.0; rows as usize],
            row_can_split: vec![true; rows as usize],
            // Stock: a fresh table AUTO-FILLS the wrap (byte-identical to pre-G86).
            sizing: self.table_defaults.sizing,
            x_offset: 0.0,
        }
    }

    /// The SINGLE sanctioned table-cell WRITE door (K4) — write `cell` into the
    /// table block at `table_idx`, cell address `addr`, with the block-version
    /// damage the version-keyed layout cache needs.
    ///
    /// # Why this is the only public write path
    ///
    /// [`DocTable`]'s grid is interior-mutable, so a raw `grid().set_cell` writes
    /// a cell WITHOUT bumping the owning block's [`version`](DocTable::version).
    /// The doc-tier layout cache (`doc_layout.rs`, keyed on `(BlockId, version)`)
    /// then reuses the STALE laid-out cell shapes — the written cell never
    /// repaints. So `grid()` is
    /// `pub(crate)` and every out-of-crate cell write routes here.
    ///
    /// # Semantics
    ///
    /// Returns `false` **version-silent** (no grid write, no `touch`, no stamp)
    /// when the write cannot be placed:
    /// - `table_idx` is out of bounds or names a non-[`Table`](DocBlock::Table)
    ///   block, or
    /// - `addr.row >= rows` or `addr.col >= cols` (outside the logical extent).
    ///
    /// Otherwise writes the cell through the grid, routes the damage through
    /// `touch` (bumping the document counter and stamping ONLY
    /// `blocks[table_idx]`, so every sibling block's `version` is provably
    /// unchanged), stamps `row_versions[addr.row]` and `col_versions[addr.col]`
    /// with the fresh block version (the [`insert_row`](Self::insert_row)
    /// convention), and returns `true`.
    #[must_use = "false = rejected; the document is untouched"]
    pub fn set_table_cell(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        mut cell: StyledParagraphCell,
    ) -> bool {
        let Some(table) = self.blocks.get(table_idx).and_then(DocBlock::as_table) else {
            return false;
        };
        if addr.row >= table.rows || addr.col >= table.cols || cell.props.normalized().is_none() {
            return false;
        }
        let mut adoption = named_styles::StyleAdoption::new(&self.styles, &self.lists);
        adoption.cell(&mut cell);
        let wrote = self.write_cell(table_idx, addr, cell, CellAnchorWrite::ReplaceContent);
        if wrote {
            adoption.commit(self);
        }
        wrote
    }

    fn write_cell(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        mut cell: StyledParagraphCell,
        anchors: CellAnchorWrite<'_>,
    ) -> bool {
        // Version-silent validation: an OOB / non-table index or an out-of-range
        // address must not touch anything (no phantom damage, no stray cell).
        let (rows, cols) = match self.blocks.get(table_idx).and_then(|b| b.as_table()) {
            Some(t) => (t.rows, t.cols),
            None => return false,
        };
        if addr.row >= rows || addr.col >= cols {
            return false;
        }
        // Projection-only table context is never authored into original cells.
        for paragraph in &mut cell.paras {
            paragraph.formatting.table_context = None;
        }
        // Validate the entire raw import before changing anchors or revisions.
        let Some(props) = cell.props.normalized() else {
            return false;
        };
        cell.props = props;
        let table = self.blocks[table_idx].as_table().expect("validated table");
        if table.resolve_cell_props(addr, props).is_none() {
            return false;
        }
        let owner = AnchorTextOwner::Cell {
            table: table.id(),
            row: table.row_id(addr.row).expect("validated row"),
            col: table.col_id(addr.col).expect("validated column"),
        };
        match anchors {
            CellAnchorWrite::PreservePositions => {}
            CellAnchorWrite::ExactSplices(splices) => {
                for splice in splices {
                    self.transform_anchors(AnchorChange::Splice {
                        owner,
                        removed: splice.removed.clone(),
                        inserted_bytes: splice.inserted_bytes,
                    });
                }
            }
            CellAnchorWrite::ReplaceContent => {
                let old_len = table.cell_or_default(addr.row, addr.col).flat_len();
                self.transform_anchors(AnchorChange::Splice {
                    owner,
                    removed: BytePos(0)..BytePos(old_len),
                    inserted_bytes: cell.flat_len(),
                });
            }
        }
        // Write through the crate-internal grid, then bump the block version so
        // the version-keyed cache invalidates exactly this table block.
        self.table_mut(table_idx).grid.set_cell(addr, cell);
        self.touch(table_idx);
        let v = self.blocks[table_idx].version();
        let t = self.table_mut(table_idx);
        t.row_versions.insert(addr.row, v);
        t.col_versions.insert(addr.col, v);
        true
    }

    /// Set authored cell properties without replacing its text or anchors.
    /// Invalid targets/nonfinite widths reject silently; normalized same values
    /// are accepted without revision. Text-only story edits preserve these props.
    #[must_use = "false = invalid target or properties; the document is untouched"]
    pub fn set_table_cell_props(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        props: DocCellProps,
    ) -> bool {
        let Some(table) = self.blocks.get(table_idx).and_then(DocBlock::as_table) else {
            return false;
        };
        if addr.row >= table.rows || addr.col >= table.cols {
            return false;
        }
        let Some(props) = props.normalized() else {
            return false;
        };
        let mut cell = table.cell_or_default(addr.row, addr.col);
        if cell.props == props {
            return true;
        }
        cell.props = props;
        self.write_cell(table_idx, addr, cell, CellAnchorWrite::PreservePositions)
    }

    /// Merge one finite original range without moving or deleting its contents.
    /// Overlap, one-cell ranges and header/body crossings are inert refusals.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a successfully merged range whose origin cell reports no span.
    pub fn merge_table_cells(&mut self, table_idx: usize, rect: openapp_model::CellRect) -> bool {
        let Some(table) = self.blocks.get(table_idx).and_then(DocBlock::as_table) else {
            return false;
        };
        if !table.can_merge_cells(rect) {
            return false;
        }
        if self.table_mut(table_idx).grid.merge(rect).is_err() {
            return false;
        }
        let span = self.blocks[table_idx]
            .as_table()
            .unwrap()
            .span_at(CellAddr::new(rect.r0, rect.c0))
            .unwrap();
        self.touch_table_span(table_idx, span);
        true
    }
    /// Unmerge the span covering an original address. An absent valid span is
    /// accepted without revision; original hidden stories become visible again.
    pub fn unmerge_table_cell(&mut self, table_idx: usize, addr: CellAddr) -> bool {
        let Some(table) = self.blocks.get(table_idx).and_then(DocBlock::as_table) else {
            return false;
        };
        if addr.row >= table.rows || addr.col >= table.cols {
            return false;
        }
        let Some(span) = table.grid.unmerge(addr) else {
            return true;
        };
        self.touch_table_span(table_idx, span);
        true
    }
    fn touch_table_span(&mut self, table_idx: usize, span: openapp_model::Span) {
        self.touch(table_idx);
        let version = self.blocks[table_idx].version();
        let table = self.table_mut(table_idx);
        for row in span.anchor.row..span.anchor.row + span.rows {
            table.row_versions.insert(row, version);
        }
        for col in span.anchor.col..span.anchor.col + span.cols {
            table.col_versions.insert(col, version);
        }
    }

    /// Set the original leading header prefix, clamped to the table's rows.
    /// Invalid/non-table targets return false without a revision. A same-value
    /// normalized count is accepted, version-silent; no cells or axis IDs change.
    #[must_use = "false = invalid table; the document is untouched"]
    pub fn set_table_header_rows(&mut self, table_idx: usize, count: u32) -> bool {
        let Some(table) = self.blocks.get(table_idx).and_then(DocBlock::as_table) else {
            return false;
        };
        let count = count.min(table.rows);
        if !table.header_rows_valid(count) {
            return false;
        }
        if table.header_rows == count {
            return true;
        }
        let mut candidate = table.clone();
        candidate.header_rows = count;
        if !candidate.valid_cell_context() {
            return false;
        }
        self.table_mut(table_idx).header_rows = count;
        self.touch(table_idx);
        true
    }

    /// Set the original row's page/column splitting policy. Invalid table/row
    /// targets return false without mutation; the same value is accepted
    /// without a revision. A real change damages only this table and row.
    #[must_use = "false = invalid table or row; the document is untouched"]
    pub fn set_table_row_can_split(&mut self, table_idx: usize, row: u32, can_split: bool) -> bool {
        let Some(table) = self.blocks.get(table_idx).and_then(DocBlock::as_table) else {
            return false;
        };
        if row >= table.rows {
            return false;
        }
        if table.row_can_split(row) == can_split {
            return true;
        }
        self.table_mut(table_idx).row_can_split[row as usize] = can_split;
        self.touch(table_idx);
        let version = self.blocks[table_idx].version();
        self.table_mut(table_idx).row_versions.insert(row, version);
        true
    }

    /// Insert a row at logical index `at` in the table block at `table_idx`.
    ///
    /// Runs the GR1 [`SparseGridModel::insert_rows`] structure op on the
    /// table's grid (remaps occupied cells at/after `at` down by one), grows
    /// the logical row count, then routes the damage through `touch` — the
    /// SINGLE SSOT that bumps the document counter and stamps ONLY
    /// `blocks[table_idx]`. Because `touch` stamps exactly one block, every
    /// SIBLING block's `version` is provably unchanged (behavioral target
    /// (B)). The inserted row's per-row damage counter is stamped with the
    /// fresh block version so the doc-tier layout cache reflows only that row.
    ///
    /// `at` is CLAMPED to `<= rows` (the append variant `at == rows` falls out —
    /// a new bottom row), keeping the dense `row_min_heights` vector valid; the
    /// inserted row seeds a `0.0` minimum (content-sized) at that index (K3).
    ///
    /// Returns `true` when the row was inserted (a clamped `at` is ACCEPTED);
    /// `false` — version-silent, document untouched — when `table_idx` is out
    /// of range or not a table (the [`Self::set_table_cell`] rejection
    /// contract, harmonized across the structure ops).
    ///
    /// Damage note (v1): ONLY key `at` is stamped — the rows that shift DOWN
    /// from `at` are NOT remapped and keep their old
    /// [`row_version`](DocTable::row_version) keys. Harmless while the layout
    /// cache reflows a table off the block `version()`; see the
    /// [`row_version`](DocTable::row_version) non-remap contract.
    #[must_use = "false = rejected (invalid target); the document is untouched"]
    pub fn insert_row(&mut self, table_idx: usize, at: u32) -> bool {
        let Some(table) = self.blocks.get(table_idx).and_then(DocBlock::as_table) else {
            return false;
        };
        let at = at.min(table.rows);
        let mut candidate = table.clone();
        candidate.grid.insert_rows(at, 1);
        candidate.rows = candidate.rows.saturating_add(1);
        if self.next_axis_id == u64::MAX {
            return false;
        }
        candidate
            .row_ids
            .insert(at as usize, RowId(self.next_axis_id));
        candidate.row_min_heights.insert(at as usize, 0.0);
        candidate.row_can_split.insert(at as usize, true);
        if at < candidate.header_rows {
            candidate.header_rows += 1;
        }
        if !candidate.valid_cell_context() {
            return false;
        }
        let id = RowId(self.mint_axis_id());
        {
            let table = self.table_mut(table_idx);
            table.grid.insert_rows(at, 1);
            if at < table.header_rows {
                table.header_rows += 1;
            }
            table.rows = table.rows.saturating_add(1);
            table.row_ids.insert(at as usize, id);
            table.row_min_heights.insert(at as usize, 0.0);
            table.row_can_split.insert(at as usize, true);
        }
        self.touch(table_idx);
        let version = self.blocks[table_idx].version();
        self.table_mut(table_idx).row_versions.insert(at, version);
        true
    }

    /// Delete the column at logical index `col` in the table block at
    /// `table_idx`.
    ///
    /// Runs the GR1 [`SparseGridModel::remove_cols`] structure op (drops that
    /// column's cells, shifts the columns after it left), shrinks the logical
    /// column count, then routes the damage through `touch` — so it STRICTLY
    /// bumps only the table block's `version`, leaving sibling blocks
    /// unchanged (behavioral target (C)).
    ///
    /// Removes the column's [`col_width`](DocTable::col_width) weight entry so
    /// the dense width vector stays `len == cols` (K3). Deleting the LAST column
    /// is allowed (the table goes to `cols == 0` — layout guards the empty
    /// case).
    ///
    /// Returns `true` when the column was deleted; `false` — version-silent,
    /// document untouched, no phantom damage — when `table_idx` is out of
    /// range or not a table, or `col >= cols` (the [`Self::set_table_cell`]
    /// rejection contract).
    ///
    /// Damage note (v1): ONLY key `col` is stamped — the columns that shift
    /// LEFT are NOT remapped and keep their old
    /// [`col_version`](DocTable::col_version) keys. Harmless while the layout
    /// cache reflows a table off the block `version()`; see the
    /// [`col_version`](DocTable::col_version) non-remap contract.
    #[must_use = "false = rejected (invalid target); the document is untouched"]
    pub fn delete_col(&mut self, table_idx: usize, col: u32) -> bool {
        let Some(table) = self.blocks.get(table_idx).and_then(DocBlock::as_table) else {
            return false;
        };
        let Some(removed) = table.col_id(col) else {
            return false;
        };
        let mut candidate = table.clone();
        candidate.grid.remove_cols(col, 1);
        candidate.cols = candidate.cols.saturating_sub(1);
        if !candidate.valid_cell_context() {
            return false;
        }
        let table = table.id();
        self.transform_anchors(AnchorChange::RemoveCol {
            table,
            col: removed,
        });
        {
            let Some(t) = self.table_mut_checked(table_idx) else {
                return false;
            };
            if col >= t.cols {
                return false;
            }
            t.grid.remove_cols(col, 1);
            t.cols = t.cols.saturating_sub(1);
            t.col_ids.remove(col as usize);
            t.prune_border_col(removed);
            if (col as usize) < t.col_widths.len() {
                t.col_widths.remove(col as usize);
            }
        }
        self.touch(table_idx);
        let v = self.blocks[table_idx].version();
        self.table_mut(table_idx).col_versions.insert(col, v);
        true
    }

    /// Resize the column at logical index `col` to `width` (the K3 column-width
    /// SSOT, a WEIGHT — logical px) in the table block at `table_idx`, using
    /// **neighbor scaling** so the table's total width weight is invariant.
    ///
    /// Writes the `DocTable` dense `col_widths` vec — the doc-tier width SSOT — NOT the grid's
    /// sparse `col_width` map (which structure ops do not remap; the recorded
    /// trap). `width` is clamped to at least 8 logical pixels, and a **non-finite**
    /// `width` (`NaN` / `±∞`, e.g. from a degenerate divider drag) is a **no-op**
    /// (no touch, no version bump).
    ///
    /// # Neighbor scaling — the pair sum is preserved
    ///
    /// The delta comes out of the RIGHT neighbor (`col + 1`), or the LEFT
    /// neighbor (`col - 1`) when `col` is the LAST column. The delta is CAPPED so
    /// the scaled-from neighbor never drops below 8 logical pixels, so the
    /// pair's summed weight is invariant (dragging a divider trades width between
    /// the two adjacent columns, never the whole row). A drag past the neighbor's
    /// floor caps the column's growth (the neighbor pins at the floor).
    ///
    /// Returns `true` when the resize was ACCEPTED — including the
    /// version-silent same-value drag below (the [`Self::set_page_setup`]
    /// "stored -> `true` even when version-silent" precedent). Returns `false`
    /// — version-silent, document untouched — for a non-finite `width`, an
    /// out-of-range or non-table `table_idx`, an out-of-range `col`, or a
    /// **single-column** table (no neighbor to trade with: under the K4
    /// proportional layout a lone column always fills the whole span
    /// regardless of its weight, so nothing can ever be resized).
    ///
    /// Damage: on a real resize, `touch` bumps the table block's `version`
    /// (damage-scoped to this block only — behavioral target (C)) and BOTH
    /// changed columns' per-col damage counters are stamped. No cell or cell
    /// version is perturbed. A drag whose clamped width resolves to the
    /// column's CURRENT weight is **version-silent** (no touch, no stamps) — a
    /// degenerate drag-to-identical-width must not record phantom damage.
    ///
    /// The pair trade holds in every stored-width mode: under
    /// [`TableSizing::Fixed`] the widths are px and the table's width
    /// (`Σ col_width`) is unchanged by an interior drag (G86's pin). Under
    /// [`TableSizing::FitContent`] the columns are content-sized, so there is
    /// no stored width to drag: `false` (switch the mode with
    /// [`Self::set_table_sizing`] first).
    #[must_use = "false = rejected (invalid target or input); the document is untouched"]
    pub fn resize_col(&mut self, table_idx: usize, col: u32, width: f32) -> bool {
        if !width.is_finite() {
            return false;
        }
        if self
            .table_mut_checked(table_idx)
            .is_some_and(|t| t.sizing == TableSizing::FitContent)
        {
            return false;
        }
        let neighbor = {
            let Some(t) = self.table_mut_checked(table_idx) else {
                return false;
            };
            let n = t.cols as usize;
            let c = col as usize;
            if c >= n || n <= 1 {
                return false;
            }
            // Right neighbor, except the last column trades with its left one.
            let neighbor = if c + 1 < n { c + 1 } else { c - 1 };
            let pair = t.col_widths[c] + t.col_widths[neighbor];
            // Exact imported source can be smaller than the interactive floor.
            // A same-value request remains quiet even for such historical data.
            if width == t.col_widths[c] {
                return true;
            }
            if !pair.is_finite() || pair < 2.0 * TABLE_COL_MIN_WIDTH {
                return false;
            }
            // A feasible pair is >= twice TABLE_COL_MIN_WIDTH, so
            // `pair - MIN >= MIN`: the clamp window `[MIN, pair - MIN]` is
            // non-empty and keeps BOTH the column and its neighbor >= the floor
            // while preserving `pair`.
            let new_c = width
                .max(TABLE_COL_MIN_WIDTH)
                .min(pair - TABLE_COL_MIN_WIDTH);
            // A drag that resolves to the CURRENT weight is ACCEPTED but
            // version-silent — no phantom damage: no version bump, no per-col
            // stamp (a degenerate divider drag must not record a spurious
            // undo-relevant step).
            if new_c == t.col_widths[c] {
                return true;
            }
            t.col_widths[c] = new_c;
            t.col_widths[neighbor] = pair - new_c;
            neighbor as u32
        };
        self.touch(table_idx);
        let v = self.blocks[table_idx].version();
        let t = self.table_mut(table_idx);
        t.col_versions.insert(col, v);
        t.col_versions.insert(neighbor, v);
        true
    }

    /// **The table width door.** Put the table at `table_idx` in
    /// `sizing` mode with column widths `widths` (weights under
    /// [`TableSizing::Fill`], logical px under [`TableSizing::Fixed`]; kept but
    /// not read under [`TableSizing::FitContent`]). Fill weights are RELATIVE:
    /// they are stored scaled to a mean of the stock `96.0` (so `[2.0, 1.0]`
    /// splits the wrap 2:1). Each stored width is floored at
    /// 8 logical pixels (the [`Self::resize_col`] pair-trade
    /// invariant); `x_offset` is unchanged. A fixed table wider
    /// than the wrap lays out CLAMPED to it, its columns scaled down
    /// proportionally.
    ///
    /// Returns `true` when stored, including a version-silent same-value
    /// write; `false` — document untouched — for a non-finite or non-positive
    /// width, an out-of-range or non-table `table_idx`, or a `widths.len()`
    /// that is not the column count. Damage as
    /// [`Self::set_table_columns_px`]: the block version and every column's
    /// damage counter.
    #[must_use = "false = rejected (invalid target or input); the document is untouched"]
    pub fn set_table_sizing(
        &mut self,
        table_idx: usize,
        sizing: TableSizing,
        widths: &[f32],
    ) -> bool {
        if widths.iter().any(|w| !w.is_finite() || *w <= 0.0) {
            return false;
        }
        let changed = {
            let Some(t) = self.table_mut_checked(table_idx) else {
                return false;
            };
            if widths.len() != t.cols as usize {
                return false;
            }
            let scale = match sizing {
                TableSizing::Fill => {
                    let sum: f32 = widths.iter().sum();
                    TABLE_COL_DEFAULT_WIDTH * widths.len() as f32 / sum
                }
                _ => 1.0,
            };
            if !scale.is_finite() {
                return false;
            }
            let new_widths: Vec<f32> = widths
                .iter()
                .map(|w| (w * scale).max(TABLE_COL_MIN_WIDTH))
                .collect();
            if t.sizing == sizing && t.col_widths == new_widths {
                false
            } else {
                t.col_widths = new_widths;
                t.sizing = sizing;
                true
            }
        };
        if !changed {
            return true;
        }
        self.touch(table_idx);
        let v = self.blocks[table_idx].version();
        let t = self.table_mut(table_idx);
        for c in 0..t.cols {
            t.col_versions.insert(c, v);
        }
        true
    }

    /// Set the table's columns to EXPLICIT PIXEL widths and its left-edge
    /// `x_offset`, taking the table OUT of the auto-fill default (G86 — the
    /// outer-border resize's write door).
    ///
    /// Unlike [`resize_col`](Self::resize_col) (which trades WEIGHT between two
    /// adjacent columns, leaving the table's total invariant), this replaces the
    /// whole column vector with absolute px and puts the table in
    /// [`TableSizing::Fixed`] — the table is `Σ col_widths` wide, so each
    /// column paints at exactly its stored px (clamped to the wrap) and the
    /// table lays out at its own width instead of filling the wrap. This is what the widget's
    /// outer-edge drag arms call each step: the right-outer arm grows the last
    /// column (the table widens), the left-outer arm shrinks the first column
    /// and moves `x_offset` (the right edge stays pinned). Interior column drags
    /// keep using [`resize_col`](Self::resize_col) — its weight pair-sum
    /// invariant is untouched.
    ///
    /// Sanitation (no panic, no NaN into layout): each width is clamped to
    /// at least 8 logical pixels and a **non-finite** width is a **no-op**
    /// (reject); `x_offset` is clamped `>= 0` and a non-finite `x_offset` is a
    /// reject. `widths.len()` MUST equal the table's column count.
    ///
    /// Returns `true` when stored — INCLUDING a version-silent same-value write
    /// (the [`Self::set_page_setup`] / [`resize_col`](Self::resize_col)
    /// same-value precedent): if the resolved column px, width and `x_offset`
    /// all already match, nothing is touched and no phantom damage is recorded.
    /// Returns `false` — version-silent, document untouched — for a non-finite
    /// input, an out-of-range or non-table `table_idx`, or a `widths.len()`
    /// that does not match the column count.
    ///
    /// Damage: on a real change, `touch` bumps the table block's `version`
    /// (damage-scoped to this block only) and every column's per-col damage
    /// counter is stamped (the whole vector was rewritten). No cell is
    /// perturbed.
    #[must_use = "false = rejected (invalid target or input); the document is untouched"]
    pub fn set_table_columns_px(
        &mut self,
        table_idx: usize,
        widths: &[f32],
        x_offset: f32,
    ) -> bool {
        if !x_offset.is_finite() || widths.iter().any(|w| !w.is_finite()) {
            return false;
        }
        let changed = {
            let Some(t) = self.table_mut_checked(table_idx) else {
                return false;
            };
            if widths.len() != t.cols as usize {
                return false;
            }
            let new_xoff = x_offset.max(0.0);
            let new_widths: Vec<f32> = widths.iter().map(|w| w.max(TABLE_COL_MIN_WIDTH)).collect();
            // Same-value write is ACCEPTED but version-silent — no phantom
            // damage (mirrors `resize_col`'s / `resize_row`'s same-value guard).
            let same = t.sizing == TableSizing::Fixed
                && t.x_offset == new_xoff
                && t.col_widths == new_widths;
            if same {
                false
            } else {
                t.col_widths = new_widths;
                t.sizing = TableSizing::Fixed;
                t.x_offset = new_xoff;
                true
            }
        };
        if !changed {
            return true;
        }
        self.touch(table_idx);
        let v = self.blocks[table_idx].version();
        let cols = self.table_mut(table_idx).cols;
        let t = self.table_mut(table_idx);
        for c in 0..cols {
            t.col_versions.insert(c, v);
        }
        true
    }

    /// Insert a column at logical index `at` in the table block at `table_idx`.
    ///
    /// Runs the GR1 [`SparseGridModel::insert_cols`] structure op (remaps
    /// occupied cells at/after `at` right by one), grows the logical column
    /// count, then routes the damage through `touch` — the SINGLE SSOT that
    /// bumps the document counter and stamps ONLY `blocks[table_idx]`, so every
    /// sibling block's `version` is provably unchanged (mirrors target (B)).
    ///
    /// `at` is CLAMPED to `<= cols` (the append variant `at == cols` falls out —
    /// a new right-hand column). The inserted column's [`col_width`](DocTable::col_width)
    /// weight is the table's MEAN existing weight (empty table → the stock `96.0`);
    /// under the K4 proportional layout "new columns get width by scaling
    /// existing ones into the available span" falls out of that.
    ///
    /// Returns `true` when the column was inserted (a clamped `at` is
    /// ACCEPTED); `false` — version-silent, document untouched — when
    /// `table_idx` is out of range or not a table (the
    /// [`Self::set_table_cell`] rejection contract).
    ///
    /// Damage note (v1): ONLY key `at` is stamped — the columns that shift RIGHT
    /// are NOT remapped and keep their old
    /// [`col_version`](DocTable::col_version) keys (the same v1 non-remap
    /// contract [`delete_col`](Self::delete_col) carries).
    #[must_use = "false = rejected (invalid target); the document is untouched"]
    pub fn insert_col(&mut self, table_idx: usize, at: u32) -> bool {
        let Some(table) = self.blocks.get(table_idx).and_then(DocBlock::as_table) else {
            return false;
        };
        let at = at.min(table.cols);
        let mut candidate = table.clone();
        candidate.grid.insert_cols(at, 1);
        candidate.cols = candidate.cols.saturating_add(1);
        if self.next_axis_id == u64::MAX {
            return false;
        }
        candidate
            .col_ids
            .insert(at as usize, ColId(self.next_axis_id));
        candidate
            .col_widths
            .insert(at as usize, table.mean_col_width());
        if !candidate.valid_cell_context() {
            return false;
        }
        let id = ColId(self.mint_axis_id());
        {
            let table = self.table_mut(table_idx);
            table.grid.insert_cols(at, 1);
            table.cols = table.cols.saturating_add(1);
            table.col_ids.insert(at as usize, id);
            let mean = table.mean_col_width();
            table.col_widths.insert(at as usize, mean);
        }
        self.touch(table_idx);
        let version = self.blocks[table_idx].version();
        self.table_mut(table_idx).col_versions.insert(at, version);
        true
    }

    /// Delete the row at logical index `row` in the table block at `table_idx`.
    ///
    /// Runs the GR1 [`SparseGridModel::remove_rows`] structure op (drops that
    /// row's cells, shifts the rows after it up), shrinks the logical row count,
    /// removes the row's [`row_min_height`](DocTable::row_min_height) entry (the
    /// dense vector stays `len == rows`), then routes the damage through `touch`
    /// — damage-scoped to the table block only (mirrors target (B)/(C)).
    /// Deleting the LAST row is allowed (the table goes to `rows == 0` — layout
    /// guards the empty case).
    ///
    /// Returns `true` when the row was deleted; `false` — version-silent,
    /// document untouched, no phantom damage — when `table_idx` is out of
    /// range or not a table, or `row >= rows` (the [`Self::set_table_cell`]
    /// rejection contract).
    ///
    /// Damage note (v1): ONLY key `row` is stamped — the rows that shift UP are
    /// NOT remapped and keep their old
    /// [`row_version`](DocTable::row_version) keys (the same v1 non-remap
    /// contract [`insert_row`](Self::insert_row) carries).
    #[must_use = "false = rejected (invalid target); the document is untouched"]
    pub fn delete_row(&mut self, table_idx: usize, row: u32) -> bool {
        let Some(table) = self.blocks.get(table_idx).and_then(DocBlock::as_table) else {
            return false;
        };
        let Some(removed) = table.row_id(row) else {
            return false;
        };
        let mut candidate = table.clone();
        candidate.grid.remove_rows(row, 1);
        candidate.rows = candidate.rows.saturating_sub(1);
        candidate.row_ids.remove(row as usize);
        candidate.prune_border_row(removed);
        candidate.row_min_heights.remove(row as usize);
        candidate.row_can_split.remove(row as usize);
        if row < candidate.header_rows {
            candidate.header_rows -= 1;
        }
        if !candidate.valid_cell_context() {
            return false;
        }
        let table = table.id();
        self.transform_anchors(AnchorChange::RemoveRow {
            table,
            row: removed,
        });
        {
            let Some(t) = self.table_mut_checked(table_idx) else {
                return false;
            };
            if row >= t.rows {
                return false;
            }
            t.grid.remove_rows(row, 1);
            if row < t.header_rows {
                t.header_rows -= 1;
            }
            t.rows = t.rows.saturating_sub(1);
            t.row_ids.remove(row as usize);
            t.prune_border_row(removed);
            t.row_can_split.remove(row as usize);
            if (row as usize) < t.row_min_heights.len() {
                t.row_min_heights.remove(row as usize);
            }
        }
        self.touch(table_idx);
        let v = self.blocks[table_idx].version();
        self.table_mut(table_idx).row_versions.insert(row, v);
        true
    }

    /// Set the minimum height of the row at logical index `row` (logical px) in
    /// the table block at `table_idx` — the consumer's row-header divider drag
    /// (K3). `min_height` is clamped to `>= 0.0`; `0.0` means "no minimum" (the
    /// row is content-sized).
    ///
    /// Returns `true` when the minimum was ACCEPTED — including a same-value
    /// write, which is version-silent (the [`Self::set_page_setup`] "stored ->
    /// `true` even when version-silent" precedent, mirroring
    /// [`Self::resize_col`]'s same-value guard). Returns `false` —
    /// version-silent, document untouched, no phantom damage — for a
    /// non-finite `min_height`, an out-of-range or non-table `table_idx`, or
    /// `row >= rows`.
    ///
    /// Writes the `DocTable` dense `row_min_heights` vec — the row-minimum SSOT — and routes
    /// the damage through `touch` (damage-scoped to the table block only).
    /// Consumers MUST NOT reach through the grid's `set_row_height` to set a
    /// row minimum: that sparse map is not the doc-tier SSOT and bypasses the
    /// `touch`/damage bump, so a layout would not reflow.
    #[must_use = "false = rejected (invalid target or input); the document is untouched"]
    pub fn resize_row(&mut self, table_idx: usize, row: u32, min_height: f32) -> bool {
        if !min_height.is_finite() {
            return false;
        }
        {
            let Some(t) = self.table_mut_checked(table_idx) else {
                return false;
            };
            if row >= t.rows {
                return false;
            }
            let clamped = min_height.max(0.0);
            if let Some(slot) = t.row_min_heights.get_mut(row as usize) {
                // A write that resolves to the CURRENT minimum is ACCEPTED but
                // version-silent — no phantom damage (mirrors `resize_col`'s
                // same-value guard).
                if *slot == clamped {
                    return true;
                }
                *slot = clamped;
            } else {
                // Defensive: the vector is `len == rows` by invariant, so a
                // `row < rows` index is always present. Never panic if it drifts.
                return false;
            }
        }
        self.touch(table_idx);
        let v = self.blocks[table_idx].version();
        self.table_mut(table_idx).row_versions.insert(row, v);
        true
    }

    /// Restore this model to `snapshot`'s content (the undo/redo
    /// surface). Block list and identities come from the snapshot, BUT
    /// every restored block is re-stamped from THIS model's (still
    /// monotonic) counter, and `next_id` keeps whichever is larger — so
    /// no `(BlockId, version)` pair a layout cache saw before the
    /// restore can ever recur with different content, and no future
    /// mint can collide with a restored id. Cost: every restored block
    /// reshapes once on the next relayout (correctness over reuse; a
    /// finer content-diff restore is a recorded follow-on).
    pub fn restore(&mut self, snapshot: &RichDocModel) {
        self.keep_restore(&snapshot.blocks);
        self.blocks = snapshot.blocks.clone();
        self.anchors.restore_from(&snapshot.anchors);
        self.regions.restore_from(&snapshot.regions);
        self.notes = snapshot.notes.clone();
        self.sections = snapshot.sections.clone();
        self.styles.restore_from(&snapshot.styles);
        // Pagination P1: page geometry is document state — an undo of a
        // margin/column edit restores it exactly like block content.
        self.page_setup = snapshot.page_setup.clone();
        self.table_defaults = snapshot.table_defaults;
        self.page_numbering = snapshot.page_numbering.clone();
        self.lists = snapshot.lists.clone();
        self.next_id = self.next_id.max(snapshot.next_id);
        self.next_axis_id = self.next_axis_id.max(snapshot.next_axis_id);
        for i in 0..self.blocks.len() {
            self.touch(i);
        }
        self.restamp_regions();
    }

    /// What a new table seeds from — see [`DocTableDefaults`].
    pub fn table_defaults(&self) -> DocTableDefaults {
        self.table_defaults
    }

    /// Set what a new table seeds from. Existing tables are
    /// untouched. A non-finite or non-positive `col_width` REJECTS the write
    /// (`false`, document untouched); a positive width below
    /// the 8-pixel column minimum is repaired up to it. A same-value write is
    /// version-silent. Undoable like [`Self::set_page_setup`]: callers record
    /// a structural [`crate::DocHistory`] snapshot BEFORE calling, and
    /// [`Self::restore`] carries the defaults back.
    #[must_use = "false = rejected; the document is untouched"]
    pub fn set_table_defaults(&mut self, defaults: DocTableDefaults) -> bool {
        if !defaults.col_width.is_finite() || defaults.col_width <= 0.0 {
            return false;
        }
        let d = DocTableDefaults {
            col_width: defaults.col_width.max(TABLE_COL_MIN_WIDTH),
            ..defaults
        };
        if self.table_defaults != d {
            self.table_defaults = d;
            self.version += 1;
        }
        true
    }

    /// The document's page geometry (pagination P1) — see [`PageSetup`].
    pub fn page_setup(&self) -> PageSetup {
        self.page_setup.clone()
    }

    /// Set the document's page geometry (pagination P1). Sanitized at the
    /// model boundary (the [`Self::set_embed_display`] stance):
    ///
    /// * any non-finite field, a non-positive page extent, or margins
    ///   that consume an entire page axis (no positive content extent
    ///   left) REJECT the whole write — `false`, document untouched;
    /// * recoverable slop is repaired instead: a negative margin or
    ///   column gap clamps to `0.0`, a `column_count` of `0` clamps to
    ///   `1`;
    /// * a same-value write is version-silent (no phantom damage —
    ///   [`Self::resize_col`]'s guard).
    ///
    /// Returns `true` when the (possibly repaired) setup was stored. The
    /// write is undoable via the standard protocol: callers record a
    /// [`crate::SnapshotSource::Structural`] [`crate::DocHistory`]
    /// snapshot BEFORE calling, and [`Self::restore`] carries the
    /// geometry back.
    #[must_use = "false = rejected; the document is untouched"]
    pub fn set_page_setup(&mut self, setup: PageSetup) -> bool {
        let Some(s) = setup.normalized() else {
            return false;
        };
        if self.page_setup != s {
            self.page_setup = s;
            self.version += 1;
        }
        true
    }

    /// Clamp `caret` to a valid PARAGRAPH position in the current
    /// document: the block index is clamped, a structural block
    /// resolves to the nearest paragraph (forward first, then
    /// backward — the ≥1-paragraph invariant guarantees one), and the
    /// byte offset lands on a char boundary within it.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a document without a paragraph (the model always holds at least one).
    pub fn clamp(&self, caret: DocCaret) -> DocCaret {
        let mut block = caret.block.min(self.blocks.len() - 1);
        let mut pos = caret.pos;
        if self.blocks[block].is_atomic() {
            if let Some(n) = (block..self.blocks.len()).find(|&i| !self.blocks[i].is_atomic()) {
                block = n;
                pos = BytePos(0);
            } else {
                let p = self
                    .prev_paragraph(block)
                    .expect("document always contains a paragraph");
                block = p;
                pos = self.paragraph(p).len();
            }
        }
        let para = self.paragraph(block);
        let mut pos = pos.min(para.len());
        // Never land mid-scalar: walk back to a boundary.
        pos = BytePos(crate::grapheme::floor_char_boundary(
            para.text.as_str(),
            pos.0,
        ));
        DocCaret { block, pos }
    }

    /// Insert `text` at `caret` (style inherited from the insertion
    /// boundary per the [`StyledTextModel`] contract). Returns the
    /// caret after the inserted text.
    ///
    /// **LEFT-bias.** Typed text continues the LEFT neighbor's style —
    /// the same convention the framework caret's
    /// [`BoundaryInsertionStyle::Active`] resolution and the IME composition
    /// path (`StyledString::set_composition`) use, and the convention
    /// `RichDocArea`'s `caret_format` left-neighbor probe reflects. The plain
    /// [`StyledTextModel::replace`](crate::GapBuffer::replace) would adopt the RIGHT run's style
    /// (`style_at(start)`), which is correct for a programmatic range
    /// replacement but WRONG for typing: at an interior boundary between a
    /// styled run and a plain run it silently drops the style off continued
    /// typing and disagrees with the toolbar read-back. `replace_styled` with
    /// the left-bias boundary style is the typing-correct path (witness:
    /// `insert_text_at_interior_boundary_inherits_left_run`).
    pub fn insert_text(&mut self, caret: DocCaret, text: &str) -> DocCaret {
        let caret = self.clamp(caret);
        story_edit::insert(&mut story_edit::Body(self), caret, text)
    }

    /// Insert an INLINE object at `caret`: mints a `U+FFFC` char + a table
    /// entry in the paragraph's [`StyledString`]
    /// ([`StyledString::insert_object`]), bumps the block version, and returns
    /// the post-object caret plus the fresh [`ObjectId`]. The object is a
    /// single-grapheme character, so it rides split / merge / delete / undo
    /// exactly like any other character (see the `ie1_object_runs_*` witnesses).
    pub fn insert_object(&mut self, caret: DocCaret, payload: Rc<dyn Any>) -> (DocCaret, ObjectId) {
        let caret = self.clamp(caret);
        self.transform_anchors(AnchorChange::Splice {
            owner: AnchorTextOwner::Body(self.blocks[caret.block].id()),
            removed: caret.pos..caret.pos,
            inserted_bytes: OBJECT_REPLACEMENT.len_utf8(),
        });
        let id = self
            .para_mut(caret.block)
            .text
            .edit()
            .insert_object(caret.pos, payload);
        self.touch(caret.block);
        let end = BytePos(caret.pos.0 + OBJECT_REPLACEMENT.len_utf8());
        (
            DocCaret {
                block: caret.block,
                pos: end,
            },
            id,
        )
    }

    /// Delete one grapheme boundary-step backward from `caret`. At a
    /// paragraph start: a preceding RULE is deleted whole (atomic); a
    /// preceding paragraph absorbs this one ([`Self::merge_with_previous`]).
    /// Returns the caret after the deletion.
    pub fn delete_backward(&mut self, caret: DocCaret) -> DocCaret {
        let caret = self.clamp(caret);
        story_edit::backward(&mut story_edit::Body(self), caret)
    }

    /// Delete one grapheme boundary-step forward from `caret`. At a
    /// paragraph end: a following RULE is deleted whole; a following
    /// paragraph merges into this one.
    pub fn delete_forward(&mut self, caret: DocCaret) -> DocCaret {
        let caret = self.clamp(caret);
        story_edit::forward(&mut story_edit::Body(self), caret)
    }

    /// Split the paragraph at `caret` (the Enter key): text after the
    /// caret moves — styles preserved run-by-run — into a freshly
    /// minted paragraph inserted right after. Returns the caret at the
    /// start of the new paragraph.
    pub fn split_paragraph(&mut self, caret: DocCaret) -> DocCaret {
        let caret = self.clamp(caret);
        story_edit::split(&mut story_edit::Body(self), caret)
    }

    /// Normalize selection endpoints without turning a structural boundary into
    /// a paragraph caret. An atomic block is addressed at its leading boundary;
    /// `block_count()` addresses the exclusive document end. Positional edits
    /// and navigation continue to use [`Self::clamp`].
    pub fn selection_range(&self, a: DocCaret, b: DocCaret) -> (DocCaret, DocCaret) {
        let endpoint = |c: DocCaret| {
            if c.block >= self.blocks.len() {
                DocCaret {
                    block: self.blocks.len(),
                    pos: BytePos(0),
                }
            } else if self.blocks[c.block].is_atomic() {
                DocCaret {
                    block: c.block,
                    pos: BytePos(0),
                }
            } else {
                self.clamp(c)
            }
        };
        let (a, b) = (endpoint(a), endpoint(b));
        (a.min(b), a.max(b))
    }

    /// The plain text between two carets (normalized internally),
    /// blocks joined by `\n` (a structural block contributes an empty
    /// line) — the clipboard-copy surface.
    pub fn text_in_range(&self, a: DocCaret, b: DocCaret) -> String {
        let (start, end) = self.selection_range(a, b);
        if start == end {
            return String::new();
        }
        let mut out = String::new();
        for bi in start.block..=end.block.min(self.blocks.len() - 1) {
            if bi > start.block {
                out.push('\n');
            }
            if let Some(p) = self.blocks[bi].as_paragraph() {
                let from = if bi == start.block {
                    start.pos
                } else {
                    BytePos(0)
                };
                let to = if bi == end.block { end.pos } else { p.len() };
                out.push_str(&p.text.text_slice(from..to));
            } else if bi < end.block {
                out.push_str(&self.block_flat_text(bi));
            }
        }
        out
    }

    /// Delete everything between two carets (normalized internally):
    /// within one block a plain range delete; across blocks the head is
    /// truncated, whole middle blocks (of any kind) are removed, the
    /// tail's remainder merges into the head (styles preserved
    /// run-by-run). Returns the caret at the deletion point.
    pub fn delete_range(&mut self, a: DocCaret, b: DocCaret) -> DocCaret {
        let (start, end) = self.selection_range(a, b);
        let at = story_edit::delete_range(&mut story_edit::Body(self), start, end);
        self.clamp(at)
    }

    /// Write `text` over `[a, b]` in the look of the first character it
    /// replaces, `\n` splitting paragraphs. Returns the caret after it.
    #[doc(hidden)]
    pub fn replace_range(&mut self, a: DocCaret, b: DocCaret, text: &str) -> DocCaret {
        let (start, end) = self.selection_range(a, b);
        story_edit::write_over(self, start, end, text)
    }

    /// **Clipboard.** Extract `[a, b]` as a portable
    /// [`DocClipSlice`]: the range's text (blocks `\n`-joined, exactly like
    /// [`Self::text_in_range`]) PLUS every inline object's shared payload
    /// `Rc` at its byte offset into that text. The copy/cut carrier — a
    /// later [`Self::insert_slice`] re-materializes the objects with their
    /// payload identity preserved.
    pub fn slice_in_range(&self, a: DocCaret, b: DocCaret) -> DocClipSlice {
        self.slice_in_range_attributed(a, b, None)
    }
    fn slice_in_range_attributed(
        &self,
        a: DocCaret,
        b: DocCaret,
        mut visit: Option<&mut story_edit::ClipObjectVisitor<'_>>,
    ) -> DocClipSlice {
        let (start, end) = self.selection_range(a, b);
        let mut slice = DocClipSlice {
            notes: Vec::new(),
            sections: Vec::new(),
            section_regions: Vec::new(),
            anchors: Vec::new(),
            list_definitions: self.lists.snapshot(),
            text: String::new(),
            objects: Vec::new(),
            runs: Vec::new(),
            breaks: Vec::new(),
            atomics: Vec::new(),
            paragraphs: Vec::new(),
            page_counters: Vec::new(),
            restore_paragraphs: false,
        };
        if start != end {
            for bi in start.block..=end.block.min(self.blocks.len() - 1) {
                if bi > start.block {
                    slice.text.push('\n');
                }
                if let Some(p) = self.blocks[bi].as_paragraph() {
                    let from = if bi == start.block {
                        start.pos
                    } else {
                        BytePos(0)
                    };
                    let to = if bi == end.block { end.pos } else { p.len() };
                    if from == BytePos(0) && to == p.len() {
                        slice
                            .paragraphs
                            .push((slice.text.len(), p.props, p.formatting.clone()));
                        let counter = self
                            .page_numbering
                            .restarts
                            .iter()
                            .find(|r| r.block == p.id())
                            .map(|r| r.counter)
                            .or_else(|| {
                                (bi == 0
                                    && self.page_numbering.initial != DocPageCounter::default())
                                .then_some(self.page_numbering.initial)
                            });
                        if let Some(counter) = counter {
                            slice.page_counters.push((slice.text.len(), counter));
                        }
                    }
                    self.append_slice_region(bi, from, to, &mut slice, &mut visit);
                } else if bi < end.block {
                    let base = slice.text.len();
                    slice.text.push_str(&self.block_flat_text(bi));
                    // Source attribution for fields inside a copied whole
                    // native table uses the SAME flat cell order as its text.
                    // Existing native table carrier/paste semantics stay intact.
                    if let (Some(observer), Some(table)) =
                        (visit.as_mut(), self.blocks[bi].as_table())
                    {
                        story_edit::visit_table_clip_objects(table, base, &mut **observer);
                    }
                    if matches!(
                        self.blocks[bi],
                        DocBlock::Rule(_) | DocBlock::Embed(_) | DocBlock::Table(_)
                    ) {
                        slice
                            .atomics
                            .push((base..slice.text.len(), self.blocks[bi].clone()));
                    }
                    if let Some(kind) = self.blocks[bi].break_kind() {
                        slice.breaks.push((slice.text.len(), kind));
                    }
                }
            }
        }
        if let (Some(caret), Some(anchor)) = (
            self.address_of(ResolvedDocAddress::Document {
                caret: end,
                affinity: Affinity::Downstream,
            }),
            self.address_of(ResolvedDocAddress::Document {
                caret: start,
                affinity: Affinity::Downstream,
            }),
        ) {
            self.capture_clip_anchors(
                DocSelection {
                    caret,
                    anchor: Some(anchor),
                },
                &mut slice,
            );
        }
        self.capture_clip_default_context(&mut slice);
        slice
    }

    /// Append paragraph `block`'s `[from, to)` bytes to `text`, capturing any
    /// inline objects into `objects` AND the per-run styling into `runs`, both
    /// at their rebased offset (the current `text.len()` base + their in-region
    /// offset). The object char itself IS part of the text slice — a `U+FFFC` —
    /// so the offset always names the object's char. Runs are clipped to the
    /// `[from, to)` window and rebased, so a partial-run selection carries
    /// exactly the covered style span (T4 clipboard fidelity).
    fn append_slice_region(
        &self,
        block: usize,
        from: BytePos,
        to: BytePos,
        slice: &mut DocClipSlice,
        visit: &mut Option<&mut story_edit::ClipObjectVisitor<'_>>,
    ) {
        let paragraph = self.paragraph(block);
        let first_run = slice.runs.len();
        story_edit::append_clip_region_with_objects(
            &paragraph.text,
            from,
            to,
            &mut slice.text,
            &mut slice.objects,
            &mut slice.runs,
            |object, pos, output, payload| {
                if let Some(observer) = visit.as_mut() {
                    observer(
                        output,
                        DocAddress::Document {
                            block: paragraph.id(),
                            pos,
                            affinity: Affinity::Downstream,
                        },
                        object,
                        payload,
                    );
                }
            },
        );
        for (_, _, raw) in &mut slice.runs[first_run..] {
            if raw.default_context.is_none() {
                raw.default_context = paragraph.formatting.document_defaults.clone();
            }
        }
    }

    /// **Clipboard (styled round-trip).** Insert a
    /// [`DocClipSlice`] at `caret`: `\n`s split paragraphs (like
    /// [`Self::insert_multiline`]), each captured object is re-minted via
    /// [`Self::insert_object`] — a fresh [`ObjectId`] over the SAME payload
    /// `Rc` (identity preserved) — and each captured RUN is re-inserted with
    /// its [`RichStyle`] via [`Self::insert_styled_text`], so color / highlight
    /// / super-subscript / family / run-size / link round-trip verbatim.
    /// Returns the caret after the inserted content.
    ///
    /// Reverting the object-insert arm (splicing the `U+FFFC` as plain text or
    /// dropping it) loses the object on round-trip; reverting the styled-insert
    /// to a plain [`Self::insert_text`] loses the run styling — both are
    /// load-bearing reverts.
    pub fn insert_slice(&mut self, caret: DocCaret, slice: &DocClipSlice) -> DocCaret {
        let mut adoption = named_styles::StyleAdoption::new(&self.styles, &self.lists);
        let mut prepared = slice.clone();
        // This legacy raw-run insertion retains its established exact plain
        // partition in an ordinary context-free destination. Explicit native
        // source paste uses the addressed splice and retains absent provenance.
        if self.styles.defaults_binding().is_none() {
            for (_, _, raw) in &mut prepared.runs {
                if raw
                    .default_context
                    .as_ref()
                    .is_some_and(|source| source.is_absent())
                {
                    raw.default_context = None;
                }
            }
        }
        adoption.clip(&mut prepared);
        let before = self.version;
        let mut caret = self.clamp(caret);
        if prepared
            .sections
            .first()
            .is_some_and(|section| section.offset == 0)
            && caret.pos != BytePos(0)
        {
            caret = self.split_paragraph(caret);
        }
        let origin = self
            .address_of(ResolvedDocAddress::Document {
                caret,
                affinity: Affinity::Downstream,
            })
            .and_then(|caret| {
                self.clip_origin(DocSelection {
                    caret,
                    anchor: None,
                })
            });
        let after = self.insert_slice_prepared(caret, &prepared);
        if self.version != before {
            adoption.commit(self);
            if let Some(origin) = origin {
                self.adopt_clip_anchors(&prepared, origin);
            }
        }
        after
    }

    fn insert_slice_prepared(&mut self, caret: DocCaret, slice: &DocClipSlice) -> DocCaret {
        let mut at = self.clamp(caret);
        if !slice.has_atomic_blocks() && !slice.has_breaks() {
            return story_edit::insert_clip(&mut story_edit::Body(self), at, slice);
        }
        story_edit::apply_clip_paragraph(&mut story_edit::Body(self), at, slice, 0);
        let mut objs = slice.objects.iter().peekable();
        let mut brks = slice.breaks.iter().peekable();
        let mut pending = String::new();
        let mut pending_style = RichStyle::plain();
        let mut atomics = slice.atomics.iter().peekable();
        let mut chars = slice.text.char_indices().peekable();
        while let Some((this, ch)) = chars.next() {
            if atomics.peek().is_some_and(|(range, _)| range.start == this) {
                if !pending.is_empty() {
                    at = self.insert_styled_text_prepared(at, &pending, &pending_style);
                    pending.clear();
                }
                let (range, block) = atomics.next().expect("peeked structural payload");
                at = self.insert_clip_atomic_before(at, block);
                while chars.peek().is_some_and(|(offset, _)| *offset < range.end) {
                    chars.next();
                }
                // The receiving paragraph already supplies the following block
                // boundary. Do not materialize a second blank paragraph.
                if range.end > this
                    && chars
                        .peek()
                        .is_some_and(|(offset, ch)| *offset == range.end && *ch == '\n')
                {
                    chars.next();
                }
                // An empty atomic consumed its separator as `this`; a nonempty
                // one consumed it above. Both next source paragraphs start here.
                story_edit::apply_clip_paragraph(
                    &mut story_edit::Body(self),
                    at,
                    slice,
                    range.end + 1,
                );
                continue;
            }
            let ch_style = slice_style_at(&slice.runs, this);
            if ch == '\n' {
                if !pending.is_empty() {
                    at = self.insert_styled_text_prepared(at, &pending, &pending_style);
                    pending.clear();
                }
                // Pagination P1: a `\n` carrying a break marker IS the
                // break's own block separation — splice the break block
                // BEFORE the caret's paragraph instead of splitting a
                // second time (the preceding join `\n` already split, so a
                // split here would mint a phantom blank paragraph).
                if brks.peek().is_some_and(|(off, _)| *off == this) {
                    let (_, kind) = brks.next().expect("peeked Some above");
                    at = self.insert_break_before(at, *kind);
                } else {
                    at = self.split_paragraph(at);
                }
                story_edit::apply_clip_paragraph(&mut story_edit::Body(self), at, slice, this + 1);
            } else if ch == OBJECT_REPLACEMENT && objs.peek().is_some_and(|(off, _)| *off == this) {
                if !pending.is_empty() {
                    at = self.insert_styled_text_prepared(at, &pending, &pending_style);
                    pending.clear();
                }
                let (_, payload) = objs.next().expect("peeked Some above");
                let (next, _id) = self.insert_object(at, payload.clone());
                at = next;
            } else {
                // Flush at a style boundary so each run inserts under its own
                // style; then accumulate this char under `ch_style`.
                if !pending.is_empty() && ch_style != pending_style {
                    at = self.insert_styled_text_prepared(at, &pending, &pending_style);
                    pending.clear();
                }
                if pending.is_empty() {
                    pending_style = ch_style;
                }
                pending.push(ch);
            }
        }
        if !pending.is_empty() {
            at = self.insert_styled_text_prepared(at, &pending, &pending_style);
        }
        for (_, block) in atomics {
            at = self.insert_clip_atomic_before(at, block);
        }
        // The editable receiving suffix is the caret after a terminal atomic,
        // matching insert_atomic_after: subsequent typing lands after it.
        at
    }

    fn insert_clip_atomic_before(&mut self, caret: DocCaret, source: &DocBlock) -> DocCaret {
        let mut at = self.clamp(caret);
        if at.pos != BytePos(0) {
            at = self.split_paragraph(at);
        }
        let mut block = source.clone();
        let id = self.mint_id();
        match &mut block {
            DocBlock::Rule(b) => b.id = id,
            DocBlock::Embed(b) => b.id = id,
            DocBlock::Table(b) => {
                b.id = id;
                let rows: Vec<_> = (0..b.rows).map(|_| RowId(self.mint_axis_id())).collect();
                let cols: Vec<_> = (0..b.cols).map(|_| ColId(self.mint_axis_id())).collect();
                b.remap_spacing_rows(&rows);
                b.remap_border_axes(&rows, &cols);
                b.row_ids = rows;
                b.col_ids = cols;
            }
            // Captures carry only the three native atomic kinds above.
            _ => return at,
        }
        self.blocks.insert(at.block, block);
        self.touch(at.block);
        DocCaret {
            block: at.block + 1,
            pos: BytePos(0),
        }
    }

    /// Insert `text` at `caret` carrying `style` over the whole insertion — the
    /// styled sibling of [`Self::insert_text`], used by [`Self::insert_slice`]
    /// to restore a clipboard run's styling. Returns the post-insert caret.
    pub fn insert_styled_text(
        &mut self,
        caret: DocCaret,
        text: &str,
        style: &RichStyle,
    ) -> DocCaret {
        // The legacy empty styled insertion stores no incoming run style.
        if text.is_empty() {
            return self.insert_styled_text_prepared(caret, text, style);
        }
        let mut adoption = named_styles::StyleAdoption::new(&self.styles, &self.lists);
        let style = adoption.run(style);
        let before = self.version;
        let after = self.insert_styled_text_prepared(caret, text, &style);
        if self.version != before {
            adoption.commit(self);
        }
        after
    }

    fn insert_styled_text_prepared(
        &mut self,
        caret: DocCaret,
        text: &str,
        style: &RichStyle,
    ) -> DocCaret {
        let caret = self.clamp(caret);
        story_edit::insert_styled(&mut story_edit::Body(self), caret, text, style)
    }

    /// Insert possibly-multi-line plain `text` at `caret`: `\n`s become
    /// paragraph splits (the paste surface; line endings must already be
    /// normalized to `\n` by the caller). Returns the caret after the
    /// inserted text.
    pub fn insert_multiline(&mut self, caret: DocCaret, text: &str) -> DocCaret {
        let mut at = self.clamp(caret);
        let mut first = true;
        for segment in text.split('\n') {
            if !first {
                at = self.split_paragraph(at);
            }
            first = false;
            if !segment.is_empty() {
                at = self.insert_text(at, segment);
            }
        }
        at
    }

    /// Set the paragraph-level font-size override of every PARAGRAPH
    /// block the (normalized) caret span touches (`None` = inherit the
    /// widget base size). Bumps each changed paragraph's version.
    pub fn set_font_size(&mut self, a: DocCaret, b: DocCaret, font_size: Option<f32>) {
        story_edit::format_body(self, a, b, DocParagraphEdit::FontSize(font_size));
    }

    /// Toolbar-toggle list semantics over the (normalized) caret span:
    /// if EVERY paragraph in the span already carries `style`, the span
    /// is cleared to [`ListStyle::None`]; otherwise every paragraph is
    /// set to `style`. Atomic blocks are skipped; changed paragraphs
    /// version-bump.
    pub fn toggle_list(&mut self, a: DocCaret, b: DocCaret, style: ListStyle) {
        story_edit::format_body(self, a, b, DocParagraphEdit::ToggleList(style));
    }

    /// Clear the list membership of ONE paragraph (the Enter-on-empty-
    /// item exit). Version-bumps when it changes anything.
    pub fn clear_list(&mut self, caret: DocCaret) {
        story_edit::format_body(self, caret, caret, DocParagraphEdit::ClearList);
    }

    /// Indent every LIST item in `[a, b]` one nesting level (Tab at a
    /// list item). Non-list paragraphs and items already at
    /// [`MAX_LIST_LEVEL`] are untouched; version-silent when nothing
    /// changes.
    pub fn indent_list(&mut self, a: DocCaret, b: DocCaret) {
        story_edit::format_body(self, a, b, DocParagraphEdit::IndentList);
    }

    /// Outdent every LIST item in `[a, b]` one level (⇧Tab / Backspace
    /// at the item start); an item already at level 0 LEAVES the list
    /// (the unmark convention). Version-silent when nothing changes.
    pub fn outdent_list(&mut self, a: DocCaret, b: DocCaret) {
        story_edit::format_body(self, a, b, DocParagraphEdit::OutdentList);
    }

    /// Set the alignment of every PARAGRAPH block the (normalized)
    /// caret span touches — atomic blocks inside the span are skipped.
    /// Paragraph-level like the document lineage's op; bumps each
    /// touched paragraph's version (block-granular damage/reshape).
    pub fn set_alignment(&mut self, a: DocCaret, b: DocCaret, align: TextAlign) {
        story_edit::format_body(self, a, b, DocParagraphEdit::Alignment(align));
    }

    /// Set the line-spacing multiplier of every PARAGRAPH block the
    /// (normalized) caret span touches — atomic blocks inside the span are
    /// skipped. Mirrors [`Self::set_alignment`]; bumps each changed
    /// paragraph's version (block-granular damage/reshape).
    ///
    /// **Hardening.** `ParagraphProps::line_spacing` is a `pub` field and
    /// the multiplier flows to layout, where a `NaN` / `0` / negative value
    /// would corrupt line geometry. The entry normalizes `spacing` through
    /// the [`finite_positive_line_height`]
    /// SSOT, so any non-finite / `<= 0` input becomes `1.0` (the
    /// no-override default) before it is ever stored.
    pub fn set_line_spacing(&mut self, a: DocCaret, b: DocCaret, spacing: f32) {
        story_edit::format_body(self, a, b, DocParagraphEdit::LineSpacing(spacing));
    }

    /// Set the fixed numbering convention of every PARAGRAPH block the
    /// (normalized) caret span touches — atomic blocks inside the span are
    /// skipped. Mirrors [`Self::set_alignment`]; bumps each changed
    /// paragraph's version. A non-[`Auto`](NumberStyle::Auto) style is
    /// honored at every list depth (layout's concern).
    pub fn set_number_style(&mut self, a: DocCaret, b: DocCaret, style: NumberStyle) {
        story_edit::format_body(self, a, b, DocParagraphEdit::NumberStyle(style));
    }

    /// Set ALL paragraph-level properties of ONE block in a SINGLE call — the
    /// document-import op. Every other paragraph-props op is toggle-,
    /// increment- or single-field-shaped (`toggle_list` flips, `indent_list`
    /// is +1 per call clamped to [`MAX_LIST_LEVEL`], `set_alignment` /
    /// `set_line_spacing` / `set_number_style` each write one field), so
    /// importing a paragraph already at `list_level` 5 would cost five
    /// [`Self::indent_list`] calls; this op sets the whole
    /// [`ParagraphProps`] (align + font_size + list + list_level +
    /// line_spacing + number_style) at once, ONE call per imported paragraph.
    ///
    /// Tolerant addressing (mirrors [`Self::remove_atomic`]): an out-of-range or
    /// ATOMIC (non-paragraph) `block` is a no-op — no panic, no version bump.
    ///
    /// Normalization (mirrors [`Self::toggle_list`] / [`Self::outdent_list`] /
    /// [`Self::set_line_spacing`]): `props.list_level` is clamped to
    /// [`MAX_LIST_LEVEL`], forced to `0` when `props.list == ListStyle::None`
    /// (nesting depth is meaningless off a list), and `props.line_spacing` is
    /// normalized through the
    /// [`finite_positive_line_height`]
    /// SSOT (non-finite / `<= 0` becomes `1.0`, the no-override default) so
    /// the import path cannot smuggle a degenerate multiplier past the
    /// [`Self::set_line_spacing`] hardening. The NORMALIZED props are what
    /// gets compared and stored.
    ///
    /// Version-silence (mirrors [`Self::toggle_run_format`]'s idempotent-
    /// re-apply contract): when the normalized props already equal the block's
    /// current props the op writes nothing and bumps NO version — neither the
    /// block's nor the document counter. Otherwise it writes through the `touch`
    /// SSOT so EXACTLY this block is version-stamped, leaving every sibling
    /// block's `version()` provably unchanged (block-granular damage). Undo-
    /// coherence is the ambient snapshot mechanism ([`crate::DocHistory`]);
    /// nothing op-specific is required.
    /// A non-finite or non-positive explicit font size refuses the whole write
    /// without changing either version counter. Original stored-source admission
    /// separately preserves raw inheritance values after validating their domain.
    /// On a named paragraph this is a full direct import, including neutral values;
    /// per-property commands leave unrelated named defaults inherited.
    pub fn set_paragraph_props(&mut self, block: usize, props: ParagraphProps) {
        if block >= self.blocks.len() || self.blocks[block].is_atomic() {
            return;
        }
        // Normalize before compare/apply: clamp the nesting level, drop it to
        // 0 off a list (the toggle_list / outdent_list invariant), and route
        // the line-spacing multiplier through the set_line_spacing SSOT.
        let Ok(mut props) = props.validated() else {
            return;
        };
        self.lists.props(&mut props);
        let mut formatting = self.paragraph(block).formatting.clone();
        if formatting.named_style.is_some() {
            formatting.direct = ParagraphStyleFields::ALL;
        }
        if self.paragraph(block).props() == props && self.paragraph(block).formatting == formatting
        {
            return;
        }
        self.para_mut(block).props = props;
        self.para_mut(block).formatting = formatting;
        self.touch(block);
    }

    /// Merge PARAGRAPH block `idx` into the paragraph before it,
    /// preserving the absorbed paragraph's styled runs. Returns the
    /// caret at the join point. Both `idx` and `idx - 1` must be
    /// paragraphs (the rule-aware deletion arms guarantee this).
    ///
    /// # Panics
    ///
    /// If `idx` is 0 or out of range.
    pub fn merge_with_previous(&mut self, idx: usize) -> DocCaret {
        assert!(
            idx >= 1 && idx < self.blocks.len(),
            "merge index out of range"
        );
        story_edit::merge(&mut story_edit::Body(self), idx)
    }
}

/// Split `[lo, hi)` into the maximal byte sub-ranges that contain NO inline
/// object, given `objs` — the sorted byte offsets of the paragraph's `U+FFFC`
/// chars (each object occupies exactly the 3 UTF-8 bytes of `U+FFFC`). Interval subtraction: the run-format ops operate only on the
/// returned text sub-ranges, so objects carry no run flags. An empty result
/// means `[lo, hi)` is entirely object bytes.
fn text_subranges_excluding_objects(
    lo: BytePos,
    hi: BytePos,
    objs: &[usize],
) -> Vec<Range<BytePos>> {
    let obj_len = OBJECT_REPLACEMENT.len_utf8();
    let mut out: Vec<Range<BytePos>> = Vec::new();
    let mut cur = lo.0;
    for &p in objs {
        let os = p;
        let oe = p + obj_len;
        if oe <= cur {
            continue; // object entirely before the cursor
        }
        if os >= hi.0 {
            break; // objects are sorted — the rest are past `hi`
        }
        let os = os.max(lo.0);
        if os > cur {
            out.push(BytePos(cur)..BytePos(os));
        }
        cur = oe.min(hi.0).max(cur);
        if cur >= hi.0 {
            break;
        }
    }
    if cur < hi.0 {
        out.push(BytePos(cur)..BytePos(hi.0));
    }
    out
}

impl RichDocModel {
    /// Apply a closed authored case edit through the existing mapped story owner.
    /// Selection/paragraph/atom barriers remain explicit; raw source provenance,
    /// anchors and original story identities are retained across length changes.
    pub fn transform_text_with(
        &mut self,
        selection: DocSelection,
        request: crate::DocCaseEdit,
    ) -> Option<DocSelection> {
        story_edit::transform::selection_with(self, selection, request)
    }
}

impl RichDocModel {
    /// Translate a parked native point through one same-carrier replacement,
    /// using the canonical anchor splice mapper without allocating a source
    /// anchor. Other carriers remain unchanged. Paragraph-splitting replacement
    /// explicitly retires a same-paragraph point; flat original-cell positions
    /// retain their existing byte-address contract, including inserted newlines.
    pub fn point_after_text_replacement(
        &self,
        selection: DocSelection,
        inserted: &str,
        point: DocAddress,
    ) -> Option<DocAddress> {
        use anchors::{AnchorChange, AnchorTextOwner as Owner};
        let a = selection.anchor?;
        let b = selection.caret;
        let (owner, x, y) = match (a, b) {
            (
                DocAddress::Document {
                    block: a, pos: x, ..
                },
                DocAddress::Document {
                    block: b, pos: y, ..
                },
            ) if a == b => (Owner::Body(a), x, y),
            (
                DocAddress::Region {
                    region: r,
                    block: a,
                    pos: x,
                    ..
                },
                DocAddress::Region {
                    region: s,
                    block: b,
                    pos: y,
                    ..
                },
            ) if r == s && a == b => (
                Owner::Region {
                    region: r,
                    block: a,
                },
                x,
                y,
            ),
            (
                DocAddress::Cell {
                    table: a,
                    row: r,
                    col: c,
                    pos: x,
                    ..
                },
                DocAddress::Cell {
                    table: b,
                    row: s,
                    col: d,
                    pos: y,
                    ..
                },
            ) if (a, r, c) == (b, s, d) => (
                Owner::Cell {
                    table: a,
                    row: r,
                    col: c,
                },
                x,
                y,
            ),
            _ => return None,
        };
        if !owner.contains(point) {
            return Some(point);
        }
        self.resolve_address(point)?;
        if inserted.contains('\n') && !matches!(owner, Owner::Cell { .. }) {
            return None;
        }
        match anchors::transform(
            point,
            AnchorGravity::After,
            &AnchorChange::Splice {
                owner,
                removed: x.min(y)..x.max(y),
                inserted_bytes: inserted.len(),
            },
        ) {
            AnchorState::Attached(at) => Some(at),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc_history::{DocHistory, SnapshotSource};
    use openapp_paint::Color;

    /// Lane-A closer: a paragraph's USV length is cached on its version; an
    /// edit to it recounts once, and `restore` re-stamps every block's version
    /// so a restored block recounts (a restored text never answers the length
    /// cached for the text the edit left).
    #[test]
    fn usv_len_recounts_after_an_edit_and_after_restore() {
        let mut m = RichDocModel::new();
        m.push_paragraph("h\u{e9}llo", RichStyle::plain());
        let _ = DocParagraph::take_usv_recounts_for_test();
        assert_eq!(m.paragraph(0).usv_len(), 5);
        assert_eq!(m.paragraph(0).usv_len(), 5);
        assert_eq!(
            DocParagraph::take_usv_recounts_for_test(),
            1,
            "one count, then the cache"
        );
        let snapshot = m.clone();
        let before = m.paragraph(0).version();
        let _ = m.insert_text(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            "\u{f6}\u{f6}",
        );
        assert!(
            m.paragraph(0).version() != before,
            "an edit bumps the version"
        );
        assert_eq!(m.paragraph(0).usv_len(), 7);
        assert_eq!(
            DocParagraph::take_usv_recounts_for_test(),
            1,
            "the edited block recounts once"
        );
        let edited = m.paragraph(0).version();
        m.restore(&snapshot);
        assert!(
            m.paragraph(0).version() != edited,
            "restore re-stamps the version"
        );
        assert_eq!(
            m.paragraph(0).usv_len(),
            5,
            "the restored text's length, not the edited one's"
        );
        assert_eq!(
            DocParagraph::take_usv_recounts_for_test(),
            1,
            "the restored block recounts once"
        );
    }

    /// Owned (text, style) runs of paragraph `idx` — the styled-content
    /// equality surface the round-trip assertions compare.
    fn owned_runs(m: &RichDocModel, idx: usize) -> Vec<(String, RichStyle)> {
        let t = m.paragraph(idx).text();
        let rs: Vec<(Range<BytePos>, RichStyle)> = t
            .runs_in(BytePos(0)..t.len())
            .map(|(r, s)| (r, s.clone()))
            .collect();
        rs.into_iter()
            .map(|(r, s)| (t.text_slice(r).into_owned(), s))
            .collect()
    }

    #[test]
    fn span_run_format_mixed_span_reads_is_mixed_and_unpressed() {
        let mut m = RichDocModel::new();
        m.push_paragraph("ab", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let mid = DocCaret {
            block: 0,
            pos: BytePos(1),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(2),
        };
        // Bold only "a": the full span now mixes flagged + unflagged.
        m.toggle_run_format(a, mid, RunFormat::Bold);
        let state = m
            .span_run_format(a, b, RunFormat::Bold)
            .expect("span state");
        assert!(state.is_mixed(), "half-bold span is the Mixed tri-state");
        assert!(!state.is_on(), "Mixed reads un-pressed (toggle would SET)");
        assert!(!FormatState::On.is_mixed());
        assert!(!FormatState::Off.is_mixed());
    }

    #[test]
    fn new_document_is_one_empty_paragraph() {
        let m = RichDocModel::new();
        assert_eq!(m.block_count(), 1);
        assert!(m.paragraph(0).is_empty());
    }

    /// **Defect witness — `insert_text` is LEFT-biased.**
    ///
    /// Typing at an INTERIOR boundary between a styled run and a plain run must
    /// continue the LEFT (preceding) run's style — the documented LEFT-bias contract
    /// the IME path and the `caret_format` left-neighbor probe both assume.
    /// The pre-fix body called the plain `replace`, which adopts the RIGHT
    /// run's style, silently dropping the style off continued typing.
    ///
    /// Revert check: restore the `insert_text` body to
    /// `para.text.replace(caret.pos..caret.pos, text)` and this flips RED (the
    /// inserted char reads `color == None` — the right/plain run).
    #[test]
    fn insert_text_at_interior_boundary_inherits_left_run() {
        let red = Color::rgb(0xFF, 0, 0);
        let mut m = RichDocModel::new();
        m.push_paragraph("AX", RichStyle::plain());
        // Color "A" (0..1) red; "X" (1..2) stays plain.
        m.set_run_color(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 0,
                pos: BytePos(1),
            },
            Some(red),
        );
        // Type "B" at the interior boundary between red-A and plain-X (pos 1).
        m.insert_text(
            DocCaret {
                block: 0,
                pos: BytePos(1),
            },
            "B",
        );
        assert_eq!(m.paragraph(0).text().as_str(), "ABX");
        // D1 left-bias: B continues A's (left) red — NOT X's (right) plain.
        assert_eq!(
            m.paragraph(0).text().style_at(BytePos(1)).color,
            Some(red),
            "typed text at an interior boundary must inherit the LEFT run's style"
        );
        // The pre-existing neighbors are untouched.
        assert_eq!(
            m.paragraph(0).text().style_at(BytePos(0)).color,
            Some(red),
            "A stays red"
        );
        assert_eq!(
            m.paragraph(0).text().style_at(BytePos(2)).color,
            None,
            "X stays plain"
        );
    }

    // ── T4: slice_in_range captures + insert_slice restores run styling ──

    /// A styled run copied via `slice_in_range` and re-inserted via
    /// `insert_slice` round-trips every `RichStyle` field verbatim.
    #[test]
    fn slice_round_trip_preserves_run_styling() {
        let mut m = RichDocModel::new();
        m.push_paragraph("STYLEDtail", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let mid = DocCaret {
            block: 0,
            pos: BytePos(6),
        };
        m.set_run_color(a, mid, Some(Color::rgb(0xC0, 0x10, 0x20)));
        m.set_run_highlight(a, mid, Some(Color::rgb(0xFF, 0xE0, 0x40)));
        m.set_run_font_family(a, mid, Some("Menlo".to_string()));
        m.set_run_font_size(a, mid, Some(22.0));
        m.set_run_link(a, mid, Some("https://x.test".to_string()));
        m.toggle_run_format(a, mid, RunFormat::Superscript);
        let want = m.paragraph(0).text().style_at(BytePos(0)).clone();

        let slice = m.slice_in_range(a, mid);
        assert!(
            slice.has_styling(),
            "the captured slice reports run styling"
        );
        // Paste into a fresh empty document.
        let mut dst = RichDocModel::new();
        let end = dst.insert_slice(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            &slice,
        );
        assert_eq!(dst.paragraph(0).text().as_str(), "STYLED");
        assert_eq!(end.block, 0);
        let got = dst.paragraph(0).text().style_at(BytePos(0)).clone();
        assert_eq!(got, want, "insert_slice restored every RichStyle field");
    }

    /// A multi-run selection (styled head + plain tail) restores BOTH runs at
    /// their correct byte boundaries — the run boundary is not smeared.
    #[test]
    fn slice_round_trip_preserves_multiple_runs() {
        let mut m = RichDocModel::new();
        m.push_paragraph("boldplain", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let mid = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        let end = DocCaret {
            block: 0,
            pos: BytePos(9),
        };
        m.toggle_run_format(a, mid, RunFormat::Bold);

        let slice = m.slice_in_range(a, end);
        let mut dst = RichDocModel::new();
        dst.insert_slice(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            &slice,
        );
        let runs = owned_runs(&dst, 0);
        assert_eq!(
            runs,
            vec![
                (
                    "bold".to_string(),
                    RichStyle {
                        bold: true,
                        ..RichStyle::plain()
                    }
                ),
                ("plain".to_string(), RichStyle::plain()),
            ],
            "the bold|plain boundary round-trips exactly"
        );
    }

    /// A pure-plain slice carries no styling (so the widget keeps the plain
    /// paste path) and still round-trips its text.
    #[test]
    fn plain_slice_has_no_styling_but_round_trips_text() {
        let mut m = RichDocModel::new();
        m.push_paragraph("just text", RichStyle::plain());
        let slice = m.slice_in_range(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 0,
                pos: BytePos(9),
            },
        );
        assert!(!slice.has_styling(), "a plain slice reports no styling");
        assert!(!slice.has_objects(), "and no objects");
        let mut dst = RichDocModel::new();
        dst.insert_slice(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            &slice,
        );
        assert_eq!(dst.paragraph(0).text().as_str(), "just text");
        assert_eq!(
            dst.paragraph(0).text().style_at(BytePos(0)).clone(),
            RichStyle::plain()
        );
    }

    /// `DocClipSlice::runs()` exposes the captured per-run styling — the same
    /// `(byte_range, RichStyle)` partition `insert_slice` restores — in
    /// SLICE-text byte space (rebased off the source paragraph), over mixed
    /// styled + object content.
    #[test]
    fn doc_clip_slice_runs_exposes_the_captured_partition_in_slice_space() {
        let mut m = RichDocModel::new();
        m.push_paragraph("hello", RichStyle::plain());
        let red = Some(Color::rgb(0xC0, 0x30, 0x40));
        // Colour "he" (bytes 0..2) red BEFORE inserting the object — a later
        // `set_run_color` would SKIP the object's bytes, so the object takes its
        // colour at insertion (left-biased) by inheriting the red run.
        m.set_run_color(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 0,
                pos: BytePos(2),
            },
            red,
        );
        // "he" | <obj> | "llo" — object rides paragraph byte 2, inherits red.
        m.insert_object(
            DocCaret {
                block: 0,
                pos: BytePos(2),
            },
            Rc::new(7u16),
        );

        // Slice a SUB-range that STARTS at the object (paragraph byte 2), so the
        // run offsets must be rebased into slice-text space (0-based), not left
        // in paragraph space — the load-bearing rebase `append_slice_region`
        // performs. Whole paragraph is 8 bytes ("he" + 3-byte U+FFFC + "llo").
        let slice = m.slice_in_range(
            DocCaret {
                block: 0,
                pos: BytePos(2),
            },
            DocCaret {
                block: 0,
                pos: BytePos(8),
            },
        );
        assert_eq!(slice.text(), "\u{FFFC}llo", "slice text is object + 'llo'");

        let runs: Vec<(Range<usize>, RichStyle)> =
            slice.runs().map(|(r, s)| (r, s.clone())).collect();
        assert_eq!(runs.len(), 2, "two runs partition the slice, got {runs:?}");
        // Object run — red — offsets in SLICE space (0..3), NOT paragraph (2..5).
        assert_eq!(runs[0].0, 0..3, "the object run is rebased to slice byte 0");
        assert_eq!(
            runs[0].1.color, red,
            "the object run's authored colour survives"
        );
        // Plain tail, contiguous, covering the rest of the slice text.
        assert_eq!(runs[1].0, 3..6);
        assert_eq!(runs[1].1.color, None, "the tail run is plain");
        assert_eq!(
            runs[0].0.end, runs[1].0.start,
            "runs are contiguous (no gap)"
        );
        assert_eq!(
            runs[1].0.end,
            slice.text().len(),
            "runs cover the whole slice text"
        );
    }

    #[test]
    fn push_paragraph_replaces_pristine_seed_then_appends() {
        let mut m = RichDocModel::new();
        m.push_paragraph("first", RichStyle::plain());
        assert_eq!(m.block_count(), 1);
        m.push_paragraph("second", RichStyle::plain());
        assert_eq!(m.block_count(), 2);
        assert_eq!(m.full_text(), "first\nsecond");
    }

    // ── K4: push_embed / push_table + pristine-seed hoist ───────────

    /// **K4 (a) — a document can START with a table.** `new()` →
    /// `push_table(2, 2)` slides the pristine seed to the end, so block 0
    /// IS the table (no leading empty paragraph) and the returned
    /// `BlockId` names it.
    ///
    /// Revert check: neuter `push_atomic`'s seed-slide (always
    /// `at = self.blocks.len()`) and this flips RED — block 0 is the seed
    /// paragraph, block 1 the appended table.
    #[test]
    fn push_table_seeds_a_table_first_document() {
        let mut m = RichDocModel::new();
        let id = m.push_table(2, 2);
        assert_eq!(m.block_count(), 2, "[Table, seed] — no leading paragraph");
        assert!(
            matches!(m.block(0), DocBlock::Table(_)),
            "block 0 is the table, not a leading empty paragraph"
        );
        assert_eq!(m.block(0).id(), id, "the returned BlockId names the table");
        assert_eq!(m.block(0).as_table().unwrap().rows, 2);
        assert_eq!(m.block(0).as_table().unwrap().cols, 2);
        // The residual convention: one trailing empty paragraph (the
        // ≥1-paragraph invariant), the swallowed seed slid to the end.
        assert!(m.block(1).as_paragraph().is_some_and(|p| p.is_empty()));
    }

    /// **K4 (b) — the trailing seed of a table-first document is
    /// replaced in place, then a further push appends.** `push_table` →
    /// `push_paragraph("x")` yields `[Table, Para("x")]` (no husk at
    /// EITHER end); a SECOND `push_paragraph("y")` appends.
    #[test]
    fn push_table_then_push_paragraph_replaces_trailing_seed_then_appends() {
        let mut m = RichDocModel::new();
        m.push_table(2, 2);
        m.push_paragraph("x", RichStyle::plain());
        assert_eq!(
            m.block_count(),
            2,
            "[Table, Para(x)] — seed replaced in place"
        );
        assert!(matches!(m.block(0), DocBlock::Table(_)));
        assert_eq!(m.paragraph(1).text().as_str(), "x");

        m.push_paragraph("y", RichStyle::plain());
        assert_eq!(
            m.block_count(),
            3,
            "the trailing non-seed paragraph is not swallowed"
        );
        assert_eq!(m.paragraph(1).text().as_str(), "x");
        assert_eq!(m.paragraph(2).text().as_str(), "y");
    }

    /// **K4 (c) — `push_embed` mirror of (a).** A document can START with
    /// an app-defined embed.
    #[test]
    fn push_embed_seeds_an_embed_first_document() {
        let mut m = RichDocModel::new();
        let id = m.push_embed(Rc::new(7u32) as Rc<dyn Any>);
        assert_eq!(m.block_count(), 2, "[Embed, seed] — no leading paragraph");
        assert!(
            matches!(m.block(0), DocBlock::Embed(_)),
            "block 0 is the embed, not a leading empty paragraph"
        );
        assert_eq!(m.block(0).id(), id, "the returned BlockId names the embed");
        assert_eq!(
            *m.block(0)
                .as_embed()
                .unwrap()
                .payload()
                .downcast_ref::<u32>()
                .unwrap(),
            7,
            "the type-erased payload round-trips"
        );
        assert!(m.block(1).as_paragraph().is_some_and(|p| p.is_empty()));
    }

    /// **K4 (d) — two `push_table`s keep exactly ONE trailing seed.**
    /// `[T1, T2, seed]` — the second atomic also slides in before the
    /// seed, never after it.
    #[test]
    fn two_push_tables_keep_one_trailing_seed() {
        let mut m = RichDocModel::new();
        let t1 = m.push_table(1, 1);
        let t2 = m.push_table(3, 3);
        assert_eq!(m.block_count(), 3, "[T1, T2, seed]");
        assert_eq!(m.block(0).id(), t1);
        assert_eq!(m.block(1).id(), t2);
        assert!(matches!(m.block(0), DocBlock::Table(_)));
        assert!(matches!(m.block(1), DocBlock::Table(_)));
        assert!(m.block(2).as_paragraph().is_some_and(|p| p.is_empty()));
    }

    /// **K4 (e) — an IMPORTED empty paragraph is NOT the seed.** A
    /// pushed `""` mints a fresh `id != 0`, so the next `push_paragraph`
    /// appends rather than swallowing it — two paragraphs survive. (The
    /// seed-identity id-check, not merely the version/empty check.)
    #[test]
    fn imported_empty_paragraph_is_not_swallowed_as_the_seed() {
        let mut m = RichDocModel::new();
        m.push_paragraph("", RichStyle::plain()); // replaces the id-0 seed with a fresh id
        m.push_paragraph("x", RichStyle::plain());
        assert_eq!(
            m.block_count(),
            2,
            "the freshly-minted empty paragraph is not mistaken for the pristine seed"
        );
        assert!(m.paragraph(0).is_empty());
        assert_eq!(m.paragraph(1).text().as_str(), "x");
    }

    /// **K4 (f) — caret sanity on an atomic-first document.** On
    /// `[Table, seed]`, `clamp` at block 0 resolves FORWARD to the
    /// paragraph; `remove_atomic(0)` leaves `[Para]` with a valid caret
    /// (mirrors `clamp_resolves_rule_to_nearest_paragraph`).
    #[test]
    fn atomic_first_document_clamps_and_removes_with_a_valid_caret() {
        let mut m = RichDocModel::new();
        m.push_table(2, 2);
        // Forward resolution off the leading table.
        let c = m.clamp(DocCaret {
            block: 0,
            pos: BytePos(0),
        });
        assert_eq!(
            c,
            DocCaret {
                block: 1,
                pos: BytePos(0)
            },
            "clamp resolves forward to the paragraph"
        );

        let caret = m.remove_atomic(0);
        assert_eq!(
            m.block_count(),
            1,
            "[Para] — the leading table is removed whole"
        );
        assert!(m.block(0).as_paragraph().is_some());
        assert_eq!(
            caret,
            DocCaret {
                block: 0,
                pos: BytePos(0)
            },
            "caret lands on the surviving paragraph"
        );
    }

    /// **K4 (g) — `push_rule` new order pinned (KNOWN BREAKING).** On a
    /// pristine document the rule now LEADS: `[Rule, seed]`, not the old
    /// `[seed, Rule]`.
    #[test]
    fn push_rule_on_pristine_document_leads_with_the_rule() {
        let mut m = RichDocModel::new();
        let id = m.push_rule();
        assert_eq!(m.block_count(), 2, "[Rule, seed]");
        assert!(m.block(0).is_rule(), "the rule leads (new K4 order)");
        assert_eq!(m.block(0).id(), id);
        assert!(
            m.block(1).as_paragraph().is_some_and(|p| p.is_empty()),
            "seed slid to the end"
        );
    }

    /// **K4 (h) — an EDITED-then-emptied paragraph is NOT the seed.**
    /// Type then delete leaves `version > 0`, so `push_table` APPENDS
    /// after it (never swallows it): `[Para(empty, v>0), Table]`.
    #[test]
    fn edited_then_emptied_paragraph_is_not_the_seed() {
        let mut m = RichDocModel::new();
        m.insert_text(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            "z",
        );
        m.delete_backward(DocCaret {
            block: 0,
            pos: BytePos(1),
        });
        assert!(m.paragraph(0).is_empty(), "block 0 is empty again");
        assert!(m.paragraph(0).version() > 0, "but edited — version bumped");

        m.push_table(2, 2);
        assert_eq!(
            m.block_count(),
            2,
            "the table appends AFTER the edited-empty paragraph"
        );
        assert!(
            m.block(0).as_paragraph().is_some(),
            "the edited paragraph survives at block 0"
        );
        assert!(matches!(m.block(1), DocBlock::Table(_)));
    }

    #[test]
    fn insert_bumps_only_touched_paragraph_version() {
        let mut m = RichDocModel::new();
        m.push_paragraph("aaa", RichStyle::plain());
        m.push_paragraph("bbb", RichStyle::plain());
        let v0 = m.paragraph(0).version();
        let v1 = m.paragraph(1).version();
        m.insert_text(
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            "x",
        );
        assert_eq!(
            m.paragraph(0).version(),
            v0,
            "untouched block version stable"
        );
        assert!(m.paragraph(1).version() > v1);
        assert_eq!(m.full_text(), "aaa\nxbbb");
    }

    #[test]
    fn split_keeps_head_identity_and_mints_tail_id() {
        let mut m = RichDocModel::new();
        m.push_paragraph("hello", RichStyle::plain());
        let head_id = m.paragraph(0).id();
        let caret = m.split_paragraph(DocCaret {
            block: 0,
            pos: BytePos(2),
        });
        assert_eq!(m.block_count(), 2);
        assert_eq!(
            caret,
            DocCaret {
                block: 1,
                pos: BytePos(0)
            }
        );
        assert_eq!(m.paragraph(0).text().as_str(), "he");
        assert_eq!(m.paragraph(1).text().as_str(), "llo");
        assert_eq!(m.paragraph(0).id(), head_id, "head keeps its identity");
        assert_ne!(m.paragraph(1).id(), head_id, "tail gets a fresh id");
    }

    #[test]
    fn backspace_at_start_merges_and_returns_join_caret() {
        let mut m = RichDocModel::new();
        m.push_paragraph("ab", RichStyle::plain());
        m.push_paragraph("cd", RichStyle::plain());
        let caret = m.delete_backward(DocCaret {
            block: 1,
            pos: BytePos(0),
        });
        assert_eq!(m.block_count(), 1);
        assert_eq!(m.paragraph(0).text().as_str(), "abcd");
        assert_eq!(
            caret,
            DocCaret {
                block: 0,
                pos: BytePos(2)
            }
        );
    }

    #[test]
    fn delete_forward_at_end_merges_next() {
        let mut m = RichDocModel::new();
        m.push_paragraph("ab", RichStyle::plain());
        m.push_paragraph("cd", RichStyle::plain());
        let caret = m.delete_forward(DocCaret {
            block: 0,
            pos: BytePos(2),
        });
        assert_eq!(m.block_count(), 1);
        assert_eq!(m.paragraph(0).text().as_str(), "abcd");
        assert_eq!(
            caret,
            DocCaret {
                block: 0,
                pos: BytePos(2)
            }
        );
    }

    #[test]
    fn text_in_range_spans_blocks_with_newlines() {
        let mut m = RichDocModel::new();
        m.push_paragraph("alpha", RichStyle::plain());
        m.push_paragraph("beta", RichStyle::plain());
        m.push_paragraph("gamma", RichStyle::plain());
        let s = m.text_in_range(
            DocCaret {
                block: 0,
                pos: BytePos(2),
            },
            DocCaret {
                block: 2,
                pos: BytePos(3),
            },
        );
        assert_eq!(s, "pha\nbeta\ngam");
        // Reversed endpoints normalize.
        let r = m.text_in_range(
            DocCaret {
                block: 2,
                pos: BytePos(3),
            },
            DocCaret {
                block: 0,
                pos: BytePos(2),
            },
        );
        assert_eq!(r, s);
    }

    #[test]
    fn delete_range_within_one_block() {
        let mut m = RichDocModel::new();
        m.push_paragraph("hello world", RichStyle::plain());
        let caret = m.delete_range(
            DocCaret {
                block: 0,
                pos: BytePos(5),
            },
            DocCaret {
                block: 0,
                pos: BytePos(11),
            },
        );
        assert_eq!(m.full_text(), "hello");
        assert_eq!(
            caret,
            DocCaret {
                block: 0,
                pos: BytePos(5)
            }
        );
    }

    #[test]
    fn delete_range_across_blocks_merges_and_preserves_tail_style() {
        let red = RichStyle {
            color: Some(Color::rgb(0xFF, 0, 0)),
            ..RichStyle::plain()
        };
        let mut m = RichDocModel::new();
        m.push_paragraph("head text", RichStyle::plain());
        m.push_paragraph("middle", RichStyle::plain());
        m.push_paragraph("tail RED", red.clone());
        let caret = m.delete_range(
            DocCaret {
                block: 0,
                pos: BytePos(4),
            },
            DocCaret {
                block: 2,
                pos: BytePos(5),
            },
        );
        assert_eq!(m.block_count(), 1);
        assert_eq!(m.full_text(), "headRED");
        assert_eq!(
            caret,
            DocCaret {
                block: 0,
                pos: BytePos(4)
            }
        );
        // The surviving tail run keeps its style.
        assert_eq!(owned_runs(&m, 0).last().unwrap(), &("RED".to_string(), red));
    }

    #[test]
    fn insert_multiline_splits_into_paragraphs() {
        let mut m = RichDocModel::new();
        m.push_paragraph("ab", RichStyle::plain());
        let caret = m.insert_multiline(
            DocCaret {
                block: 0,
                pos: BytePos(1),
            },
            "one\ntwo\nthree",
        );
        assert_eq!(m.block_count(), 3);
        assert_eq!(m.full_text(), "aone\ntwo\nthreeb");
        assert_eq!(
            caret,
            DocCaret {
                block: 2,
                pos: BytePos(5)
            }
        );
    }

    #[test]
    fn split_then_merge_round_trips_styled_runs() {
        // Two-run paragraph: "plain" default + "RED" colored.
        let red = RichStyle {
            color: Some(Color::rgb(0xFF, 0, 0)),
            ..RichStyle::plain()
        };
        let mut para_text = StyledString::with_text("plain", RichStyle::plain());
        let end = para_text.len();
        para_text.replace_styled(end..end, "RED", red);
        let mut m = RichDocModel::new();
        let para = m.mint_paragraph(para_text);
        m.blocks[0] = DocBlock::Paragraph(para);

        let runs_before = owned_runs(&m, 0);
        // Split at the run boundary: tail is exactly the red run.
        let caret = m.split_paragraph(DocCaret {
            block: 0,
            pos: BytePos(5),
        });
        assert_eq!(m.paragraph(1).text().as_str(), "RED");
        m.merge_with_previous(caret.block);
        assert_eq!(owned_runs(&m, 0), runs_before, "split+merge preserves runs");
    }

    // ── slice 6: structural blocks ──────────────────────────────────

    /// `[para "one"] [rule] [para "two"]`
    fn doc_with_rule() -> RichDocModel {
        let mut m = RichDocModel::new();
        m.push_paragraph("one", RichStyle::plain());
        m.push_rule();
        m.push_paragraph("two", RichStyle::plain());
        m
    }

    #[test]
    fn insert_rule_after_places_rule_and_lands_on_next_paragraph() {
        let mut m = RichDocModel::new();
        m.push_paragraph("only", RichStyle::plain());
        let caret = m.insert_rule_after(DocCaret {
            block: 0,
            pos: BytePos(2),
        });
        assert_eq!(m.block_count(), 3, "rule + guaranteed following paragraph");
        assert!(m.block(1).is_rule());
        assert_eq!(
            caret,
            DocCaret {
                block: 2,
                pos: BytePos(0)
            }
        );
        assert!(m.paragraph(2).is_empty());

        // Inserting before an EXISTING paragraph reuses it (no empty
        // paragraph minted).
        let mut m2 = RichDocModel::new();
        m2.push_paragraph("one", RichStyle::plain());
        m2.push_paragraph("two", RichStyle::plain());
        let c2 = m2.insert_rule_after(DocCaret {
            block: 0,
            pos: BytePos(0),
        });
        assert_eq!(m2.block_count(), 3, "only the rule was inserted");
        assert!(m2.block(1).is_rule());
        assert_eq!(
            c2,
            DocCaret {
                block: 2,
                pos: BytePos(0)
            }
        );
        assert_eq!(
            m2.paragraph(2).text().as_str(),
            "two",
            "existing paragraph reused"
        );

        // Inserting before an existing RULE mints a separating
        // paragraph (two rules never sit adjacent without one).
        let mut m3 = doc_with_rule();
        let count = m3.block_count();
        let c3 = m3.insert_rule_after(DocCaret {
            block: 0,
            pos: BytePos(0),
        });
        assert_eq!(m3.block_count(), count + 2, "rule + separating paragraph");
        assert!(m3.block(1).is_rule());
        assert!(m3.paragraph(2).is_empty());
        assert_eq!(
            c3,
            DocCaret {
                block: 2,
                pos: BytePos(0)
            }
        );
    }

    // --- K2: index-addressed atomic insert variants ---------------------

    /// A compact block-kind fingerprint for differential/sequence asserts.
    fn block_kinds(m: &RichDocModel) -> Vec<&'static str> {
        m.blocks()
            .map(|b| match b {
                DocBlock::Paragraph(_) => "Para",
                DocBlock::Rule(_) => "Rule",
                DocBlock::Embed(_) => "Embed",
                DocBlock::Table(_) => "Table",
                DocBlock::PageBreak(_) => "PageBreak",
                DocBlock::ColumnBreak(_) => "ColumnBreak",
            })
            .collect()
    }

    /// The motivating shape: two ADJACENT rules with no paragraph between
    /// them. Caret-addressing cannot express "insert directly after the
    /// FIRST rule" (clamp resolves a caret on an atomic FORWARD, past the
    /// second rule); the index-addressed variant can.
    #[test]
    fn k2_insert_rule_after_block_slots_between_adjacent_atomics() {
        // Build [Para, Rule@1, Rule@2, Para] — two adjacent rules.
        let mut m = RichDocModel::new();
        m.push_paragraph("head", RichStyle::plain());
        m.push_rule();
        m.push_rule();
        m.push_paragraph("tail", RichStyle::plain());
        assert_eq!(
            block_kinds(&m),
            vec!["Para", "Rule", "Rule", "Para"],
            "fixture must have two adjacent rules"
        );
        let rule1 = (m.block(1).id(), m.block(1).version());
        let rule2 = (m.block(2).id(), m.block(2).version());

        // Insert a NEW rule directly after block 1 (between the two rules).
        let caret = m.insert_rule_after_block(1);

        // The new rule lands at index 2; the guaranteed-following-paragraph
        // convention mints an empty paragraph after it (its next block was
        // the second rule, an atomic).
        assert_eq!(
            block_kinds(&m),
            vec!["Para", "Rule", "Rule", "Para", "Rule", "Para"],
            "new rule slots at index 2, with a guaranteed following paragraph"
        );
        assert_eq!(
            caret,
            DocCaret {
                block: 3,
                pos: BytePos(0)
            },
            "caret lands at the start of the guaranteed following paragraph"
        );
        assert!(m.paragraph(3).is_empty());
        // Both neighbor rules keep their exact (BlockId, version) identity —
        // touch() re-stamped only the newly spliced blocks.
        assert_eq!(
            (m.block(1).id(), m.block(1).version()),
            rule1,
            "the first neighbor rule keeps its identity"
        );
        assert_eq!(
            (m.block(4).id(), m.block(4).version()),
            rule2,
            "the second neighbor rule keeps its identity"
        );
    }

    /// Paragraph-follows invariant under index-addressing: inserting after
    /// the LAST block mints a trailing paragraph; inserting where a
    /// paragraph already follows reuses it.
    #[test]
    fn k2_paragraph_follows_invariant_index_addressed() {
        // Insert after the last block -> trailing paragraph minted.
        let mut m = RichDocModel::new();
        m.push_paragraph("only", RichStyle::plain());
        let last = m.block_count() - 1;
        let caret = m.insert_page_break_after_block(last);
        assert_eq!(
            block_kinds(&m),
            vec!["Para", "PageBreak", "Para"],
            "a trailing paragraph is minted after a last-block atomic"
        );
        assert_eq!(
            caret,
            DocCaret {
                block: 2,
                pos: BytePos(0)
            }
        );
        assert!(m.paragraph(2).is_empty());

        // Insert where a paragraph already follows -> no extra paragraph.
        let mut m2 = RichDocModel::new();
        m2.push_paragraph("one", RichStyle::plain());
        m2.push_paragraph("two", RichStyle::plain());
        let c2 = m2.insert_column_break_after_block(0);
        assert_eq!(
            block_kinds(&m2),
            vec!["Para", "ColumnBreak", "Para"],
            "the existing following paragraph is reused"
        );
        assert_eq!(
            c2,
            DocCaret {
                block: 2,
                pos: BytePos(0)
            }
        );
        assert_eq!(m2.paragraph(2).text().as_str(), "two");
    }

    /// An out-of-range index clamps to the last block (documented) — no
    /// panic. Covers every new variant.
    #[test]
    fn k2_insert_after_block_index_out_of_range_clamps_no_panic() {
        let mint = || {
            let mut m = RichDocModel::new();
            m.push_paragraph("body", RichStyle::plain());
            m
        };
        // Rule.
        let mut m = mint();
        let c = m.insert_rule_after_block(999);
        assert_eq!(block_kinds(&m), vec!["Para", "Rule", "Para"]);
        assert_eq!(c.block, 2);
        // Page break.
        let mut m = mint();
        m.insert_page_break_after_block(999);
        assert_eq!(block_kinds(&m), vec!["Para", "PageBreak", "Para"]);
        // Column break.
        let mut m = mint();
        m.insert_column_break_after_block(999);
        assert_eq!(block_kinds(&m), vec!["Para", "ColumnBreak", "Para"]);
        // Embed.
        let mut m = mint();
        m.insert_embed_after_block(999, Rc::new(7u32));
        assert_eq!(block_kinds(&m), vec!["Para", "Embed", "Para"]);
        // Table.
        let mut m = mint();
        m.insert_table_after_block(999, 2, 3);
        assert_eq!(block_kinds(&m), vec!["Para", "Table", "Para"]);
        assert_eq!(
            m.block(1).as_table().map(|t| (t.rows, t.cols)),
            Some((2, 3))
        );
    }

    // --- G35: index-addressed PARAGRAPH insert --------------------------

    /// The motivating shape: a paragraph BETWEEN two
    /// adjacent atomics. Caret addressing cannot express it — a caret parked
    /// on the first rule clamp-resolves FORWARD past the second — and a
    /// [`RichDocModel::split_paragraph`] emulation would re-mint an existing
    /// paragraph's identity. The index-addressed insert reaches the slot
    /// directly and re-stamps NOTHING pre-existing.
    #[test]
    fn g35_insert_paragraph_after_block_slots_between_adjacent_atomics() {
        let mut m = RichDocModel::new();
        m.push_paragraph("head", RichStyle::plain());
        m.push_rule();
        m.push_rule();
        m.push_paragraph("tail", RichStyle::plain());
        assert_eq!(
            block_kinds(&m),
            vec!["Para", "Rule", "Rule", "Para"],
            "fixture must have two adjacent rules"
        );
        let doc_v = m.version();
        let ids: Vec<(BlockId, u64)> = m.blocks().map(|b| (b.id(), b.version())).collect();

        let caret = m.insert_paragraph_after_block(1);

        assert_eq!(
            block_kinds(&m),
            vec!["Para", "Rule", "Para", "Rule", "Para"],
            "the paragraph slots directly between the two rules"
        );
        assert_eq!(
            caret,
            DocCaret {
                block: 2,
                pos: BytePos(0)
            },
            "caret lands at the new paragraph's start"
        );
        assert!(m.paragraph(2).is_empty());
        // Exactly one fresh (id, version) pair: every pre-existing block keeps
        // its identity bit-for-bit; only the new paragraph is stamped.
        let new_id = m.block(2).id();
        assert!(
            ids.iter().all(|(id, _)| *id != new_id),
            "the new paragraph's id is freshly minted"
        );
        assert_eq!((m.block(0).id(), m.block(0).version()), ids[0]);
        assert_eq!((m.block(1).id(), m.block(1).version()), ids[1]);
        assert_eq!((m.block(3).id(), m.block(3).version()), ids[2]);
        assert_eq!((m.block(4).id(), m.block(4).version()), ids[3]);
        assert_eq!(m.version(), doc_v + 1, "one touch: one doc-counter bump");

        // The returned caret is immediately usable for text.
        let after = m.insert_text(caret, "mid");
        assert_eq!(m.paragraph(2).text().as_str(), "mid");
        assert_eq!(
            after,
            DocCaret {
                block: 2,
                pos: BytePos(3)
            }
        );
    }

    /// Out-of-range clamps to the last block (the family convention), and an
    /// append after a trailing ATOMIC is fine — a paragraph insert can repair
    /// a trailing-atomic document but never violate an invariant.
    #[test]
    fn g35_insert_paragraph_after_block_clamps_and_appends() {
        // Out-of-range on a one-paragraph doc appends after it.
        let mut m = RichDocModel::new();
        m.push_paragraph("body", RichStyle::plain());
        let c = m.insert_paragraph_after_block(999);
        assert_eq!(block_kinds(&m), vec!["Para", "Para"]);
        assert_eq!(
            c,
            DocCaret {
                block: 1,
                pos: BytePos(0)
            }
        );
        assert!(m.paragraph(1).is_empty());

        // Out-of-range clamps to a trailing ATOMIC and appends after it.
        let mut m2 = RichDocModel::new();
        m2.push_paragraph("head", RichStyle::plain());
        m2.push_rule();
        m2.push_rule();
        // [Para, Rule, Rule]: index 2 is the last block and atomic.
        assert_eq!(block_kinds(&m2), vec!["Para", "Rule", "Rule"]);
        let c2 = m2.insert_paragraph_after_block(999);
        assert_eq!(block_kinds(&m2), vec!["Para", "Rule", "Rule", "Para"]);
        assert_eq!(
            c2,
            DocCaret {
                block: 3,
                pos: BytePos(0)
            }
        );
    }

    // --- Cleanup: the structure-op bool contract --------------------------

    /// A `2×2` table after one paragraph; returns `(model, table_idx)`.
    fn table_fixture() -> (RichDocModel, usize) {
        let mut m = RichDocModel::new();
        m.push_paragraph("body", RichStyle::plain());
        let caret = m.insert_table_after_block(0, 2, 2);
        let t = caret.block - 1;
        (m, t)
    }

    /// Every table STRUCTURE op rejects an invalid target with `false`,
    /// VERSION-SILENTLY (no phantom damage) — the [`RichDocModel::set_table_cell`]
    /// contract harmonized across the family, replacing the old panic through
    /// the internal table resolution. A paragraph index, an out-of-range block
    /// index, an out-of-range row/col, a non-finite input, and a single-column
    /// resize (no neighbor to trade with) are all rejections.
    #[test]
    fn structure_ops_reject_invalid_targets_false_and_version_silent() {
        let (mut m, t) = table_fixture();
        // A second, single-column table for the no-neighbor rejection.
        let caret = m.insert_table_after_block(t + 1, 1, 1);
        let t1 = caret.block - 1;
        let doc_v = m.version();
        let vers: Vec<u64> = m.blocks().map(|b| b.version()).collect();

        // Non-table index (block 0 is a paragraph): every op -> false.
        assert!(!m.insert_row(0, 0));
        assert!(!m.insert_col(0, 0));
        assert!(!m.delete_row(0, 0));
        assert!(!m.delete_col(0, 0));
        assert!(!m.resize_col(0, 0, 100.0));
        assert!(!m.resize_row(0, 0, 20.0));
        // Out-of-range BLOCK index: false, no panic.
        assert!(!m.insert_row(99, 0));
        assert!(!m.delete_col(99, 0));
        // Out-of-range row/col on a real table: false.
        assert!(!m.delete_row(t, 99));
        assert!(!m.delete_col(t, 99));
        assert!(!m.resize_col(t, 99, 100.0));
        assert!(!m.resize_row(t, 99, 20.0));
        // Non-finite input: false.
        assert!(!m.resize_col(t, 0, f32::NAN));
        assert!(!m.resize_row(t, 0, f32::INFINITY));
        // Single-column table: no neighbor to trade width with -> false.
        assert!(!m.resize_col(t1, 0, 300.0));

        // Every rejection above was version-silent.
        assert_eq!(m.version(), doc_v, "no doc-counter bump on any rejection");
        let now: Vec<u64> = m.blocks().map(|b| b.version()).collect();
        assert_eq!(now, vers, "no phantom block damage on any rejection");
    }

    /// The ACCEPT half: a valid target returns `true` — including the
    /// documented accepted-but-version-silent shapes (a clamped `at`, a
    /// same-value resize), mirroring [`RichDocModel::set_page_setup`]'s
    /// "stored -> `true` even when version-silent" precedent.
    #[test]
    fn structure_ops_accept_valid_targets_true() {
        let (mut m, t) = table_fixture();

        assert!(m.insert_row(t, 99), "clamped `at` is accepted");
        assert!(m.insert_col(t, 1));
        assert!(m.delete_row(t, 0));
        assert!(m.delete_col(t, 0));
        assert!(m.resize_col(t, 0, 200.0), "a real resize is accepted");

        // Same-value resizes: accepted (`true`) but version-silent.
        let w = m.block(t).as_table().unwrap().col_width(0);
        let v = m.version();
        assert!(m.resize_col(t, 0, w), "same-value col resize is accepted");
        assert_eq!(m.version(), v, "...but version-silent");
        assert!(m.resize_row(t, 0, 24.0));
        let v2 = m.version();
        assert!(
            m.resize_row(t, 0, 24.0),
            "same-value row minimum is accepted"
        );
        assert_eq!(m.version(), v2, "...but version-silent");
    }

    /// Differential: where caret- and index-addressing resolve to the SAME
    /// block, they produce identical documents (block kinds, texts, caret)
    /// — the index variant is a pure superset, never a behavior change on
    /// the overlapping domain. Covers all five variants.
    #[test]
    fn k2_index_and_caret_addressing_agree_differential() {
        // A doc whose caret at {block:0} resolves (clamp) to block 0 — the
        // domain where both addressings agree.
        let seed = || {
            let mut m = RichDocModel::new();
            m.push_paragraph("alpha", RichStyle::plain());
            m.push_paragraph("beta", RichStyle::plain());
            m
        };
        let caret0 = DocCaret {
            block: 0,
            pos: BytePos(1),
        };

        // Rule.
        let mut a = seed();
        let mut b = seed();
        let ca = a.insert_rule_after(caret0);
        let cb = b.insert_rule_after_block(0);
        assert_eq!(block_kinds(&a), block_kinds(&b));
        assert_eq!(ca, cb);

        // Page break.
        let mut a = seed();
        let mut b = seed();
        let ca = a.insert_page_break_after(caret0);
        let cb = b.insert_page_break_after_block(0);
        assert_eq!(block_kinds(&a), block_kinds(&b));
        assert_eq!(ca, cb);

        // Column break.
        let mut a = seed();
        let mut b = seed();
        let ca = a.insert_column_break_after(caret0);
        let cb = b.insert_column_break_after_block(0);
        assert_eq!(block_kinds(&a), block_kinds(&b));
        assert_eq!(ca, cb);

        // Embed.
        let mut a = seed();
        let mut b = seed();
        let ca = a.insert_embed_after(caret0, Rc::new(42u32));
        let cb = b.insert_embed_after_block(0, Rc::new(42u32));
        assert_eq!(block_kinds(&a), block_kinds(&b));
        assert_eq!(ca, cb);

        // Table.
        let mut a = seed();
        let mut b = seed();
        let ca = a.insert_table_block(caret0, 2, 2);
        let cb = b.insert_table_after_block(0, 2, 2);
        assert_eq!(block_kinds(&a), block_kinds(&b));
        assert_eq!(ca, cb);
        assert_eq!(
            a.block(1).as_table().map(|t| (t.rows, t.cols)),
            b.block(1).as_table().map(|t| (t.rows, t.cols)),
        );

        // Both docs still read their original text (nothing else disturbed).
        assert_eq!(b.paragraph(0).text().as_str(), "alpha");
    }

    #[test]
    fn indent_outdent_list_levels_clamp_and_unmark() {
        let mut m = RichDocModel::new();
        m.push_paragraph("item", RichStyle::plain());
        let c = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        m.toggle_list(c, c, ListStyle::Bullet);
        assert_eq!(m.paragraph(0).props().list_level, 0);

        m.indent_list(c, c);
        assert_eq!(m.paragraph(0).props().list_level, 1, "Tab indents");
        for _ in 0..20 {
            m.indent_list(c, c);
        }
        assert_eq!(
            m.paragraph(0).props().list_level,
            MAX_LIST_LEVEL,
            "the level clamps"
        );
        let v = m.version();
        m.indent_list(c, c);
        assert_eq!(m.version(), v, "a clamped indent is version-silent");

        // Outdent back to 0, then once more: the item LEAVES the list.
        for _ in 0..MAX_LIST_LEVEL {
            m.outdent_list(c, c);
        }
        assert_eq!(m.paragraph(0).props().list_level, 0);
        assert_eq!(m.paragraph(0).props().list, ListStyle::Bullet);
        m.outdent_list(c, c);
        assert_eq!(
            m.paragraph(0).props().list,
            ListStyle::None,
            "outdent at level 0 unmarks"
        );
        // Non-list paragraphs ignore both ops.
        let v2 = m.version();
        m.indent_list(c, c);
        m.outdent_list(c, c);
        assert_eq!(m.version(), v2, "non-list paragraphs are untouched");
    }

    #[test]
    fn clearing_a_list_resets_its_level() {
        let mut m = RichDocModel::new();
        m.push_paragraph("item", RichStyle::plain());
        let c = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        m.toggle_list(c, c, ListStyle::Numbered);
        m.indent_list(c, c);
        assert_eq!(m.paragraph(0).props().list_level, 1);
        m.clear_list(c);
        assert_eq!(
            m.paragraph(0).props().list_level,
            0,
            "clear_list zeroes the level"
        );
        // Re-entering a list starts at the top level again.
        m.toggle_list(c, c, ListStyle::Numbered);
        assert_eq!(m.paragraph(0).props().list_level, 0);
    }

    #[test]
    fn toggle_run_format_cross_block_toolbar_convention() {
        // Mixed span (one bold run, rest plain) → first toggle SETS
        // everywhere; second toggle (now all-set) CLEARS everywhere.
        let mut m = RichDocModel::new();
        m.push_paragraph("plain and ", RichStyle::plain());
        m.push_paragraph("tail", RichStyle::plain());
        let bold = RichStyle {
            bold: true,
            ..RichStyle::plain()
        };
        // Make "and " bold inside block 0 (bytes 6..10).
        m.para_mut_for_test(0)
            .text
            .edit()
            .set_style(BytePos(6)..BytePos(10), bold);
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 1,
            pos: BytePos(4),
        };

        m.toggle_run_format(a, b, RunFormat::Bold);
        for (block, hi) in [(0usize, 10usize), (1, 4)] {
            let t = m.paragraph(block).text();
            for (_, s) in t.runs_in(BytePos(0)..BytePos(hi)) {
                assert!(s.bold, "mixed span: first toggle SETS everywhere");
            }
        }
        let v_after_set = m.version();

        m.toggle_run_format(a, b, RunFormat::Bold);
        for (block, hi) in [(0usize, 10usize), (1, 4)] {
            let t = m.paragraph(block).text();
            for (_, s) in t.runs_in(BytePos(0)..BytePos(hi)) {
                assert!(!s.bold, "all-set span: second toggle CLEARS");
            }
        }
        assert!(m.version() > v_after_set);
    }

    #[test]
    fn toggle_run_format_preserves_other_attributes_and_skips_untouched_blocks() {
        let mut m = RichDocModel::new();
        let red = RichStyle {
            color: Some(Color::rgb(0xC0, 0x00, 0x00)),
            ..RichStyle::plain()
        };
        m.push_paragraph("colored", red.clone());
        m.push_paragraph("outside", RichStyle::plain());
        let v_outside = m.paragraph(1).version();
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(7),
        };
        m.toggle_run_format(a, b, RunFormat::Italic);
        let t = m.paragraph(0).text();
        let (_, s) = t.runs_in(BytePos(0)..BytePos(7)).next().unwrap();
        assert!(s.italic, "the flag toggled on");
        assert_eq!(s.color, red.color, "other attributes survive the toggle");
        assert_eq!(
            m.paragraph(1).version(),
            v_outside,
            "blocks outside the span are untouched"
        );

        // Collapsed range: version-silent no-op.
        let v = m.version();
        m.toggle_run_format(a, a, RunFormat::Bold);
        assert_eq!(m.version(), v, "a collapsed range must be a no-op");
    }

    #[test]
    fn merging_into_an_empty_paragraph_adopts_the_absorbed_props() {
        // Live-smoke find (2026-07-20): Backspace at the start of a
        // centered 28px heading with an empty line above restyled the
        // heading left. The empty absorber must adopt the absorbed
        // paragraph's properties (deleting the LINE, not the style)…
        let mut m = RichDocModel::new();
        m.push_paragraph("x", RichStyle::plain());
        m.push_paragraph("Heading", RichStyle::plain());
        // Empty block 0 (a pushed "" would read as the pristine seed
        // and the next push would replace it).
        m.delete_range(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 0,
                pos: BytePos(1),
            },
        );
        let b = DocCaret {
            block: 1,
            pos: BytePos(0),
        };
        m.set_alignment(b, b, TextAlign::Center);
        m.set_font_size(b, b, Some(28.0));
        m.toggle_list(b, b, ListStyle::Numbered);
        let caret = m.merge_with_previous(1);
        assert_eq!(m.block_count(), 1);
        assert_eq!(
            caret,
            DocCaret {
                block: 0,
                pos: BytePos(0)
            }
        );
        let props = m.paragraph(0).props();
        assert_eq!(props.align, TextAlign::Center, "alignment survives");
        assert_eq!(props.font_size, Some(28.0), "heading size survives");
        assert_eq!(props.list, ListStyle::Numbered, "list style survives");
        assert_eq!(m.paragraph(0).text().as_str(), "Heading");

        // …while a NON-empty absorber keeps its own props (joined text
        // reads as part of the existing paragraph).
        let mut m2 = RichDocModel::new();
        m2.push_paragraph("body", RichStyle::plain());
        m2.push_paragraph("Head", RichStyle::plain());
        let b2 = DocCaret {
            block: 1,
            pos: BytePos(0),
        };
        m2.set_alignment(b2, b2, TextAlign::Center);
        m2.merge_with_previous(1);
        assert_eq!(
            m2.paragraph(0).props().align,
            TextAlign::Start,
            "a non-empty absorber keeps its own alignment"
        );
        assert_eq!(m2.paragraph(0).text().as_str(), "bodyHead");
    }

    #[test]
    fn touch_embed_bumps_only_embed_blocks() {
        let mut m = RichDocModel::new();
        m.push_paragraph("p", RichStyle::plain());
        m.insert_embed_after(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            Rc::new(7u32),
        );
        let v0 = m.version();
        assert!(m.touch_embed(1), "block 1 is the embed");
        assert!(m.version() > v0, "a payload change is a versioned edit");
        let v1 = m.version();
        assert!(!m.touch_embed(0), "paragraphs are not embeds");
        assert!(!m.touch_embed(99), "out-of-range is a no-op");
        assert_eq!(m.version(), v1, "refused touches are version-silent");
    }

    #[test]
    fn remove_atomic_deletes_the_block_and_resolves_the_caret() {
        // The block-selection deletion path (slice 10).
        let mut m = doc_with_rule();
        let v0 = m.version();
        let caret = m.remove_atomic(1);
        assert_eq!(m.block_count(), 2);
        assert_eq!(m.full_text(), "one\ntwo", "paragraphs untouched");
        assert_eq!(
            caret,
            DocCaret {
                block: 1,
                pos: BytePos(0)
            },
            "caret at the slot's paragraph"
        );
        assert!(m.version() > v0, "removal must be a versioned edit");

        // A TRAILING atomic resolves the caret backward.
        let mut m2 = RichDocModel::new();
        m2.push_paragraph("abc", RichStyle::plain());
        m2.push_rule();
        let c2 = m2.remove_atomic(1);
        assert_eq!(m2.block_count(), 1);
        assert_eq!(
            c2,
            DocCaret {
                block: 0,
                pos: BytePos(3)
            }
        );

        // Paragraph / out-of-range indices are NO-OPS.
        let mut m3 = doc_with_rule();
        let v3 = m3.version();
        m3.remove_atomic(0);
        m3.remove_atomic(99);
        assert_eq!(
            m3.block_count(),
            3,
            "paragraphs are not structurally removable here"
        );
        assert_eq!(m3.version(), v3, "a no-op must be version-silent");
    }

    #[test]
    fn clamp_resolves_rule_to_nearest_paragraph() {
        let m = doc_with_rule();
        // Forward resolution.
        let c = m.clamp(DocCaret {
            block: 1,
            pos: BytePos(0),
        });
        assert_eq!(
            c,
            DocCaret {
                block: 2,
                pos: BytePos(0)
            }
        );
        // Trailing rule resolves BACKWARD to the previous paragraph end.
        let mut m2 = RichDocModel::new();
        m2.push_paragraph("abc", RichStyle::plain());
        m2.push_rule();
        let c2 = m2.clamp(DocCaret {
            block: 1,
            pos: BytePos(0),
        });
        assert_eq!(
            c2,
            DocCaret {
                block: 0,
                pos: BytePos(3)
            }
        );
    }

    #[test]
    fn backspace_after_rule_deletes_the_rule_not_a_merge() {
        let mut m = doc_with_rule();
        let caret = m.delete_backward(DocCaret {
            block: 2,
            pos: BytePos(0),
        });
        assert_eq!(m.block_count(), 2);
        assert_eq!(m.full_text(), "one\ntwo", "both paragraphs intact");
        assert_eq!(
            caret,
            DocCaret {
                block: 1,
                pos: BytePos(0)
            }
        );
    }

    #[test]
    fn delete_forward_before_rule_deletes_the_rule() {
        let mut m = doc_with_rule();
        let caret = m.delete_forward(DocCaret {
            block: 0,
            pos: BytePos(3),
        });
        assert_eq!(m.block_count(), 2);
        assert_eq!(m.full_text(), "one\ntwo");
        assert_eq!(
            caret,
            DocCaret {
                block: 0,
                pos: BytePos(3)
            }
        );
    }

    #[test]
    fn delete_range_across_a_rule_drops_it() {
        let mut m = doc_with_rule();
        let caret = m.delete_range(
            DocCaret {
                block: 0,
                pos: BytePos(2),
            },
            DocCaret {
                block: 2,
                pos: BytePos(1),
            },
        );
        assert_eq!(m.block_count(), 1);
        assert_eq!(m.full_text(), "onwo");
        assert_eq!(
            caret,
            DocCaret {
                block: 0,
                pos: BytePos(2)
            }
        );
    }

    #[test]
    fn full_text_and_range_render_rule_as_blank_line() {
        let m = doc_with_rule();
        assert_eq!(m.full_text(), "one\n\ntwo");
        let s = m.text_in_range(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 2,
                pos: BytePos(3),
            },
        );
        assert_eq!(s, "one\n\ntwo");
    }

    #[test]
    fn embed_blocks_share_the_atomic_conventions() {
        // [para "one"] [embed] [para "two"] — insert, clamp, delete.
        let mut m = RichDocModel::new();
        m.push_paragraph("one", RichStyle::plain());
        m.push_paragraph("two", RichStyle::plain());
        let payload: Rc<dyn Any> = Rc::new(42u32);
        let caret = m.insert_embed_after(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            payload,
        );
        assert_eq!(m.block_count(), 3);
        assert!(m.block(1).is_atomic());
        assert_eq!(
            m.block(1)
                .as_embed()
                .and_then(|e| e.payload().downcast_ref::<u32>())
                .copied(),
            Some(42),
            "payload round-trips through the type-erased slot"
        );
        assert_eq!(
            caret,
            DocCaret {
                block: 2,
                pos: BytePos(0)
            }
        );

        // Clamp resolves past it; arrows-model helpers skip it.
        assert_eq!(
            m.clamp(DocCaret {
                block: 1,
                pos: BytePos(0)
            }),
            DocCaret {
                block: 2,
                pos: BytePos(0)
            }
        );
        assert_eq!(m.next_paragraph(0), Some(2));
        assert_eq!(m.prev_paragraph(2), Some(0));

        // Backspace at the following paragraph's start deletes the
        // EMBED whole.
        let c = m.delete_backward(DocCaret {
            block: 2,
            pos: BytePos(0),
        });
        assert_eq!(m.block_count(), 2);
        assert_eq!(m.full_text(), "one\ntwo");
        assert_eq!(
            c,
            DocCaret {
                block: 1,
                pos: BytePos(0)
            }
        );
    }

    #[test]
    fn embed_survives_undo_snapshot_round_trip() {
        // The Rc payload clones by reference through model Clone —
        // undo/redo snapshots must keep it reachable.
        let mut m = RichDocModel::new();
        m.push_paragraph("p", RichStyle::plain());
        let payload: Rc<dyn Any> = Rc::new("marker".to_string());
        m.insert_embed_after(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            payload,
        );
        let snap = m.clone();
        m.delete_backward(DocCaret {
            block: 2,
            pos: BytePos(0),
        });
        assert_eq!(m.block_count(), 2, "embed deleted");
        m.restore(&snap);
        assert_eq!(m.block_count(), 3, "restore brings the embed back");
        assert_eq!(
            m.block(1)
                .as_embed()
                .and_then(|e| e.payload().downcast_ref::<String>())
                .map(|s| s.as_str()),
            Some("marker")
        );
    }

    #[test]
    fn set_alignment_bumps_versions_and_split_inherits_props() {
        let mut m = RichDocModel::new();
        m.push_paragraph("centered text", RichStyle::plain());
        m.push_paragraph("plain", RichStyle::plain());
        let v0 = m.paragraph(0).version();
        let v1 = m.paragraph(1).version();
        m.set_alignment(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            TextAlign::Center,
        );
        assert_eq!(m.paragraph(0).props().align, TextAlign::Center);
        assert!(
            m.paragraph(0).version() > v0,
            "align change reshapes the block"
        );
        assert_eq!(m.paragraph(1).version(), v1, "untouched block stable");
        // Idempotent set does NOT bump.
        let v0b = m.paragraph(0).version();
        m.set_alignment(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            TextAlign::Center,
        );
        assert_eq!(
            m.paragraph(0).version(),
            v0b,
            "no-op align set is version-silent"
        );

        // Enter mid-paragraph: the tail INHERITS the alignment.
        let caret = m.split_paragraph(DocCaret {
            block: 0,
            pos: BytePos(8),
        });
        assert_eq!(m.paragraph(caret.block).props().align, TextAlign::Center);
    }

    #[test]
    fn set_line_spacing_and_number_style_are_ranged_skip_atomic_and_version_gated() {
        // [para "one"] [rule] [para "two"] — a span across all three must
        // apply to BOTH paragraphs and SKIP the atomic rule (mirrors
        // set_alignment's atomic-skip contract).
        let mut m = doc_with_rule();
        let v0 = m.paragraph(0).version();
        let v2 = m.paragraph(2).version();
        let span = (
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 2,
                pos: BytePos(0),
            },
        );
        m.set_line_spacing(span.0, span.1, 1.5);
        m.set_number_style(span.0, span.1, NumberStyle::UpperAlpha);
        assert_eq!(m.paragraph(0).props().line_spacing, 1.5);
        assert_eq!(m.paragraph(2).props().line_spacing, 1.5);
        assert_eq!(m.paragraph(0).props().number_style, NumberStyle::UpperAlpha);
        assert_eq!(m.paragraph(2).props().number_style, NumberStyle::UpperAlpha);
        assert!(
            m.paragraph(0).version() > v0,
            "spacing change reshapes block 0"
        );
        assert!(
            m.paragraph(2).version() > v2,
            "spacing change reshapes block 2"
        );
        // The atomic rule between them is untouched (it is not a paragraph).
        assert!(m.block(1).is_rule(), "the rule survives the ranged op");

        // Idempotent re-set is version-silent (no-op does NOT bump).
        let v0b = m.paragraph(0).version();
        let v0c = m.paragraph(0).version();
        m.set_line_spacing(span.0, span.1, 1.5);
        m.set_number_style(span.0, span.1, NumberStyle::UpperAlpha);
        assert_eq!(
            m.paragraph(0).version(),
            v0b,
            "no-op line_spacing set is silent"
        );
        assert_eq!(
            m.paragraph(0).version(),
            v0c,
            "no-op number_style set is silent"
        );
    }

    #[test]
    fn split_copies_line_spacing_and_number_style_head_to_tail() {
        let mut m = RichDocModel::new();
        m.push_paragraph("double spaced heading", RichStyle::plain());
        let only = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        m.set_line_spacing(only, only, 2.0);
        m.set_number_style(only, only, NumberStyle::LowerRoman);
        // Enter mid-paragraph: the tail INHERITS both new props.
        let caret = m.split_paragraph(DocCaret {
            block: 0,
            pos: BytePos(6),
        });
        assert_eq!(m.paragraph(caret.block).props().line_spacing, 2.0);
        assert_eq!(
            m.paragraph(caret.block).props().number_style,
            NumberStyle::LowerRoman
        );
    }

    #[test]
    fn set_line_spacing_normalizes_non_finite_and_non_positive_to_one() {
        let mut m = RichDocModel::new();
        m.push_paragraph("p", RichStyle::plain());
        let only = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        for garbage in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0] {
            // Seed a legit non-default first so a failed normalization would
            // leave the garbage visible rather than coincidentally reading 1.0.
            m.set_line_spacing(only, only, 1.5);
            m.set_line_spacing(only, only, garbage);
            let got = m.paragraph(0).props().line_spacing;
            assert_eq!(
                got, 1.0,
                "garbage {garbage:?} normalizes to 1.0 via the SSOT"
            );
            assert!(got.is_finite());
        }
    }

    #[test]
    fn paragraph_props_default_carries_unit_spacing_and_auto_number_style() {
        let d = ParagraphProps::default();
        assert_eq!(
            d.line_spacing, 1.0,
            "default is the no-override 1.0 multiplier"
        );
        assert_eq!(
            d.number_style,
            NumberStyle::Auto,
            "default is the depth-cycled Auto"
        );
    }

    #[test]
    fn restore_round_trip_preserves_line_spacing_and_number_style() {
        let mut m = RichDocModel::new();
        m.push_paragraph("body", RichStyle::plain());
        let only = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        m.set_line_spacing(only, only, 1.5);
        m.set_number_style(only, only, NumberStyle::Decimal);
        let snap = m.clone();
        // Mutate away, then restore the snapshot.
        m.set_line_spacing(only, only, 1.0);
        m.set_number_style(only, only, NumberStyle::Auto);
        assert_eq!(m.paragraph(0).props().line_spacing, 1.0);
        assert_eq!(m.paragraph(0).props().number_style, NumberStyle::Auto);
        m.restore(&snap);
        assert_eq!(
            m.paragraph(0).props().line_spacing,
            1.5,
            "restore brings spacing back"
        );
        assert_eq!(
            m.paragraph(0).props().number_style,
            NumberStyle::Decimal,
            "restore brings number_style back"
        );
    }

    #[test]
    fn toggle_list_sets_then_toggles_off_and_split_continues() {
        let mut m = RichDocModel::new();
        m.push_paragraph("a", RichStyle::plain());
        m.push_paragraph("b", RichStyle::plain());
        let span = (
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
        );
        m.toggle_list(span.0, span.1, ListStyle::Bullet);
        assert_eq!(m.paragraph(0).props().list, ListStyle::Bullet);
        assert_eq!(m.paragraph(1).props().list, ListStyle::Bullet);

        // Split mid-item: the tail CONTINUES the list.
        let caret = m.split_paragraph(DocCaret {
            block: 0,
            pos: BytePos(1),
        });
        assert_eq!(m.paragraph(caret.block).props().list, ListStyle::Bullet);

        // All-already-set toggle clears the span.
        let end = DocCaret {
            block: 2,
            pos: BytePos(0),
        };
        m.toggle_list(span.0, end, ListStyle::Bullet);
        assert_eq!(m.paragraph(0).props().list, ListStyle::None);
        assert_eq!(m.paragraph(2).props().list, ListStyle::None);

        // clear_list on one paragraph (the Enter-exit path).
        m.toggle_list(span.0, span.0, ListStyle::Numbered);
        m.clear_list(span.0);
        assert_eq!(m.paragraph(0).props().list, ListStyle::None);
    }

    #[test]
    fn paragraph_navigation_skips_rules() {
        let m = doc_with_rule();
        assert_eq!(m.next_paragraph(0), Some(2));
        assert_eq!(m.prev_paragraph(2), Some(0));
        assert_eq!(m.next_paragraph(2), None);
        assert_eq!(m.prev_paragraph(0), None);
    }

    // ---- T2: super/subscript exclusivity + valued range ops + span reads ----

    /// Every run's style over `[lo, hi)` in paragraph `idx` (test read helper).
    fn styles_over(m: &RichDocModel, idx: usize, lo: usize, hi: usize) -> Vec<RichStyle> {
        m.paragraph(idx)
            .text()
            .runs_in(BytePos(lo)..BytePos(hi))
            .map(|(_, s)| s.clone())
            .collect()
    }

    #[test]
    fn toggle_superscript_over_subscript_chars_yields_all_super_zero_sub() {
        // A span mixing already-subscript chars, plain chars, and
        // already-superscript chars. Toggling Superscript (a Mixed span → SET)
        // must leave EVERY char superscript and ZERO chars subscript — the
        // mutual exclusion lives in the model op so every consumer inherits it.
        let mut m = RichDocModel::new();
        m.push_paragraph("abcdef", RichStyle::plain());
        let sub = RichStyle {
            subscript: true,
            ..RichStyle::plain()
        };
        let sup = RichStyle {
            superscript: true,
            ..RichStyle::plain()
        };
        m.para_mut_for_test(0)
            .text
            .edit()
            .set_style(BytePos(0)..BytePos(2), sub);
        m.para_mut_for_test(0)
            .text
            .edit()
            .set_style(BytePos(4)..BytePos(6), sup);
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(6),
        };
        m.toggle_run_format(a, b, RunFormat::Superscript);
        for s in styles_over(&m, 0, 0, 6) {
            assert!(
                s.superscript,
                "toggle Superscript must set the flag everywhere"
            );
            assert!(!s.subscript, "setting superscript must clear subscript");
        }
    }

    #[test]
    fn toggle_subscript_clears_a_preexisting_superscript() {
        // The reverse exclusion direction, and that CLEARING a script flag
        // leaves the sibling alone (a plain second toggle does not resurrect
        // superscript).
        let mut m = RichDocModel::new();
        m.push_paragraph(
            "xy",
            RichStyle {
                superscript: true,
                ..RichStyle::plain()
            },
        );
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(2),
        };
        m.toggle_run_format(a, b, RunFormat::Subscript);
        for s in styles_over(&m, 0, 0, 2) {
            assert!(s.subscript, "subscript set");
            assert!(!s.superscript, "subscript set must clear superscript");
        }
        // All-subscript now → second toggle CLEARS subscript, superscript stays off.
        m.toggle_run_format(a, b, RunFormat::Subscript);
        for s in styles_over(&m, 0, 0, 2) {
            assert!(!s.subscript, "second toggle clears subscript");
            assert!(
                !s.superscript,
                "clearing subscript does not resurrect superscript"
            );
        }
    }

    #[test]
    fn apply_toggle_flips_and_preserves_script_exclusion() {
        // The public single-style toggle primitive (used by the widget's
        // collapsed-caret read-back to FAITHFULLY predict a toggle's outcome):
        // it flips the axis and, through `put`, keeps super/subscript mutually
        // exclusive so a prediction never shows both scripts set.
        let mut s = RichStyle::plain();
        RunFormat::Bold.apply_toggle(&mut s);
        assert!(s.bold, "toggle sets a clear flag");
        RunFormat::Bold.apply_toggle(&mut s);
        assert!(!s.bold, "a second toggle clears it (idempotent as a pair)");

        // Super then Sub on the SAME style (the pended-both scenario): Sub wins
        // and Super is cleared — never both set.
        RunFormat::Superscript.apply_toggle(&mut s);
        assert!(
            s.superscript && !s.subscript,
            "superscript on, subscript off"
        );
        RunFormat::Subscript.apply_toggle(&mut s);
        assert!(
            s.subscript && !s.superscript,
            "toggling subscript on clears superscript (exclusion holds)"
        );
    }

    #[test]
    fn span_run_format_reads_new_script_axes() {
        let mut m = RichDocModel::new();
        m.push_paragraph("ab", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let mid = DocCaret {
            block: 0,
            pos: BytePos(1),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(2),
        };
        assert_eq!(
            m.span_run_format(a, b, RunFormat::Superscript),
            Some(FormatState::Off)
        );
        m.toggle_run_format(a, mid, RunFormat::Superscript);
        assert_eq!(
            m.span_run_format(a, b, RunFormat::Superscript),
            Some(FormatState::Mixed),
            "half-super span reads Mixed on the Superscript axis"
        );
        assert_eq!(
            m.span_run_format(a, mid, RunFormat::Superscript),
            Some(FormatState::On)
        );
    }

    #[test]
    fn set_run_color_preserves_other_attributes() {
        // A bold run keeps its bold when only the color changes.
        let mut m = RichDocModel::new();
        m.push_paragraph(
            "bold",
            RichStyle {
                bold: true,
                ..RichStyle::plain()
            },
        );
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        let red = Some(Color::rgb(0xC0, 0x00, 0x00));
        m.set_run_color(a, b, red);
        for s in styles_over(&m, 0, 0, 4) {
            assert_eq!(s.color, red, "color applied");
            assert!(s.bold, "bold survives a color change");
        }
    }

    #[test]
    fn set_run_valued_ops_skip_inline_object_bytes() {
        // "a" + object + "b"; coloring the whole paragraph must not color the
        // object char (inline objects carry no run attributes).
        let mut m = RichDocModel::new();
        m.push_paragraph("ab", RichStyle::plain());
        let (_after, _id) = m.insert_object(
            DocCaret {
                block: 0,
                pos: BytePos(1),
            },
            Rc::new(1u8),
        );
        // Layout is now "a" [0..1], object [1..4], "b" [4..5].
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(5),
        };
        let red = Some(Color::rgb(0x00, 0x80, 0x00));
        m.set_run_color(a, b, red);
        let t = m.paragraph(0).text();
        assert_eq!(t.style_at(BytePos(0)).color, red, "text 'a' colored");
        assert_eq!(t.style_at(BytePos(4)).color, red, "text 'b' colored");
        assert_eq!(
            t.style_at(BytePos(1)).color,
            None,
            "object byte keeps its own style"
        );
    }

    #[test]
    fn set_run_font_size_works_cross_block_and_leaves_siblings_untouched() {
        let mut m = RichDocModel::new();
        m.push_paragraph("head", RichStyle::plain());
        m.push_paragraph("tail", RichStyle::plain());
        m.push_paragraph("outside", RichStyle::plain());
        let v_outside = m.paragraph(2).version();
        let a = DocCaret {
            block: 0,
            pos: BytePos(2),
        };
        let b = DocCaret {
            block: 1,
            pos: BytePos(2),
        };
        m.set_run_font_size(a, b, Some(18.0));
        // block 0: bytes 2..4 sized; block 1: bytes 0..2 sized.
        assert_eq!(styles_over(&m, 0, 2, 4)[0].font_size, Some(18.0));
        assert_eq!(styles_over(&m, 1, 0, 2)[0].font_size, Some(18.0));
        // bytes before the span in block 0 are untouched.
        assert_eq!(styles_over(&m, 0, 0, 2)[0].font_size, None);
        assert_eq!(
            m.paragraph(2).version(),
            v_outside,
            "a block entirely outside the span is version-silent"
        );
    }

    // ---- K3: set_run_format (absolute-set twin of toggle_run_format) ----

    /// W1 — a mixed span set `on=true` reads `On` over the whole span; set
    /// `on=false` clears it back to `Off`. The absolute set has no toolbar
    /// all-set→clear convention: it drives the span to the requested state.
    #[test]
    fn set_run_format_sets_then_clears_over_mixed_span() {
        let mut m = RichDocModel::new();
        m.push_paragraph("abcd", RichStyle::plain());
        // Bold only "ab" (0..2) so the whole span 0..4 is Mixed.
        m.para_mut_for_test(0).text.edit().set_style(
            BytePos(0)..BytePos(2),
            RichStyle {
                bold: true,
                ..RichStyle::plain()
            },
        );
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        assert_eq!(
            m.span_run_format(a, b, RunFormat::Bold),
            Some(FormatState::Mixed),
            "precondition: the span is Mixed on Bold"
        );
        m.set_run_format(a, b, RunFormat::Bold, true);
        assert_eq!(
            m.span_run_format(a, b, RunFormat::Bold),
            Some(FormatState::On),
            "set on=true drives the whole span On (no all-set→clear convention)"
        );
        m.set_run_format(a, b, RunFormat::Bold, false);
        assert_eq!(
            m.span_run_format(a, b, RunFormat::Bold),
            Some(FormatState::Off),
            "set on=false clears the whole span"
        );
    }

    /// W2 — applying the SAME set twice is version-silent on the second apply:
    /// the doc version and every block version are unchanged, because
    /// `rewrite_runs` only touches (bumps) blocks whose runs actually differ.
    #[test]
    fn set_run_format_idempotent_reapply_is_version_silent() {
        let mut m = RichDocModel::new();
        m.push_paragraph("head", RichStyle::plain());
        m.push_paragraph("tail", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 1,
            pos: BytePos(4),
        };
        m.set_run_format(a, b, RunFormat::Italic, true);
        let doc_v = m.version();
        let blk_v: Vec<u64> = (0..m.block_count())
            .map(|i| m.paragraph(i).version())
            .collect();
        // Identical re-apply: every run already agrees → nothing is rewritten.
        m.set_run_format(a, b, RunFormat::Italic, true);
        assert_eq!(
            m.version(),
            doc_v,
            "idempotent re-apply bumps no doc version"
        );
        assert_eq!(m.block_count(), blk_v.len(), "block count unchanged");
        for (i, &v) in blk_v.iter().enumerate() {
            assert_eq!(
                m.paragraph(i).version(),
                v,
                "block {i} version is unchanged on an idempotent re-apply"
            );
        }
    }

    /// W3 — script-exclusion PRECISION. Three blocks carry runs
    /// `[plain, superscript, subscript]`. `set_run_format(Subscript, on=true)`:
    /// the plain run gains Sub; the SUPER run loses Super and gains Sub (the
    /// mutual exclusion in `put` fires because that run is being CHANGED); the
    /// already-subscript run AGREES with `on`, so `differs` rejects it and it is
    /// never rewritten — its block version stays silent and its other attributes
    /// (here a color) are byte-identical. This is exactly the hand-rolled care
    /// consumers previously needed: an agreeing run's sibling script flag can
    /// never be clobbered because the run is never touched.
    #[test]
    fn set_run_format_script_exclusion_only_touches_disagreeing_runs() {
        let mut m = RichDocModel::new();
        let keep = Color::rgb(0x12, 0x34, 0x56);
        m.push_paragraph("aa", RichStyle::plain());
        m.push_paragraph(
            "bb",
            RichStyle {
                superscript: true,
                ..RichStyle::plain()
            },
        );
        // The already-subscript run carries an extra attribute (color) that must
        // survive byte-identically since the run is never rewritten.
        m.push_paragraph(
            "cc",
            RichStyle {
                subscript: true,
                color: Some(keep),
                ..RichStyle::plain()
            },
        );
        let sub_style_before = m.paragraph(2).text().style_at(BytePos(0)).clone();
        let sub_ver_before = m.paragraph(2).version();

        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 2,
            pos: BytePos(2),
        };
        m.set_run_format(a, b, RunFormat::Subscript, true);

        // Plain run → gained Sub.
        for s in styles_over(&m, 0, 0, 2) {
            assert!(s.subscript, "plain run gained subscript");
            assert!(!s.superscript, "plain run has no superscript");
        }
        // Super run → lost Super, gained Sub (exclusion fired on the CHANGED run).
        for s in styles_over(&m, 1, 0, 2) {
            assert!(s.subscript, "super run gained subscript");
            assert!(
                !s.superscript,
                "setting subscript cleared the superscript on the CHANGED run"
            );
        }
        // Already-subscript run → NOT rewritten: version-silent + byte-identical.
        assert_eq!(
            m.paragraph(2).version(),
            sub_ver_before,
            "an already-agreeing run's block is version-silent (never rewritten)"
        );
        assert_eq!(
            m.paragraph(2).text().style_at(BytePos(0)),
            &sub_style_before,
            "the agreeing run's other attributes are byte-identical (never touched)"
        );
    }

    /// W4 — every OTHER attribute survives a set of one axis: bold/color/link
    /// runs keep bold+color+link through `set_run_format(Italic, true)`.
    #[test]
    fn set_run_format_preserves_other_attributes() {
        let mut m = RichDocModel::new();
        let styled = RichStyle {
            bold: true,
            color: Some(Color::rgb(0xAB, 0xCD, 0xEF)),
            link: Some("https://x.test".to_string()),
            ..RichStyle::plain()
        };
        m.push_paragraph("word", styled.clone());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        m.set_run_format(a, b, RunFormat::Italic, true);
        for s in styles_over(&m, 0, 0, 4) {
            assert!(s.italic, "italic was set");
            assert!(s.bold, "bold survives");
            assert_eq!(s.color, styled.color, "color survives");
            assert_eq!(s.link, styled.link, "link survives");
        }
    }

    /// W5 — cross-block reach, atomic blocks skipped without panic, and a
    /// collapsed range is a version-silent no-op.
    #[test]
    fn set_run_format_cross_block_skips_atomics_and_no_ops_collapsed() {
        let mut m = RichDocModel::new();
        m.push_paragraph("head", RichStyle::plain());
        m.push_paragraph("tail", RichStyle::plain());
        // Layout becomes 0="head", 1=Rule (atomic), 2="tail".
        m.insert_rule_after_block(0);
        assert!(m.blocks[1].is_atomic(), "precondition: block 1 is atomic");
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 2,
            pos: BytePos(4),
        };
        m.set_run_format(a, b, RunFormat::Bold, true);
        for s in styles_over(&m, 0, 0, 4) {
            assert!(s.bold, "head bolded across the atomic");
        }
        for s in styles_over(&m, 2, 0, 4) {
            assert!(s.bold, "tail bolded across the atomic");
        }
        // Collapsed range: version-silent no-op.
        let v = m.version();
        let c = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        m.set_run_format(c, c, RunFormat::Underline, true);
        assert_eq!(m.version(), v, "a collapsed range is a no-op");
    }

    #[test]
    fn set_run_ops_are_version_silent_on_idempotent_reapply() {
        let mut m = RichDocModel::new();
        m.push_paragraph("word", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        let blue = Some(Color::rgb(0x00, 0x00, 0xFF));
        m.set_run_color(a, b, blue);
        let v = m.version();
        m.set_run_color(a, b, blue); // identical re-apply
        assert_eq!(m.version(), v, "an idempotent re-apply bumps no version");
        // A genuine change DOES bump.
        m.set_run_color(a, b, Some(Color::rgb(0xFF, 0, 0)));
        assert!(m.version() > v, "a real change bumps the version");
    }

    #[test]
    fn clear_run_style_strips_every_run_attribute_at_once() {
        // A single run wearing ALL eleven run-level attributes (six flags +
        // five valued) is returned to plain in ONE pass.
        let mut m = RichDocModel::new();
        m.push_paragraph(
            "loud",
            RichStyle {
                bold: true,
                italic: true,
                underline: true,
                strikethrough: true,
                superscript: true,
                color: Some(Color::rgb(0xC0, 0x10, 0x20)),
                highlight: Some(Color::rgb(0xFF, 0xE0, 0x40)),
                link: Some("https://x.test".to_string()),
                font_family: Some("Menlo".to_string()),
                font_size: Some(22.0),
                ..RichStyle::plain()
            },
        );
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        m.clear_run_style(a, b);
        for s in styles_over(&m, 0, 0, 4) {
            assert_eq!(s, RichStyle::default(), "every run attribute cleared");
        }
    }

    #[test]
    fn clear_run_style_over_mixed_span_normalizes_to_plain_cross_block() {
        // A span mixing DIFFERENT run styling per region + a plain sibling
        // region: after the clear the whole span reads plain, and a block
        // entirely outside the span is version-silent.
        let mut m = RichDocModel::new();
        m.push_paragraph("headline", RichStyle::plain());
        m.push_paragraph("tail", RichStyle::plain());
        m.push_paragraph("outside", RichStyle::plain());
        let v_outside = m.paragraph(2).version();
        // block 0 bytes 0..4 bold; block 0 bytes 4..8 colored; block 1 bytes
        // 0..4 font-sized — a genuinely mixed cross-block selection.
        m.toggle_run_format(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 0,
                pos: BytePos(4),
            },
            RunFormat::Bold,
        );
        m.set_run_color(
            DocCaret {
                block: 0,
                pos: BytePos(4),
            },
            DocCaret {
                block: 0,
                pos: BytePos(8),
            },
            Some(Color::rgb(0x00, 0x80, 0x00)),
        );
        m.set_run_font_size(
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            DocCaret {
                block: 1,
                pos: BytePos(4),
            },
            Some(19.0),
        );
        // Clear the whole cross-block span.
        m.clear_run_style(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 1,
                pos: BytePos(4),
            },
        );
        for s in styles_over(&m, 0, 0, 8) {
            assert_eq!(s, RichStyle::default(), "block 0 fully plain after clear");
        }
        for s in styles_over(&m, 1, 0, 4) {
            assert_eq!(s, RichStyle::default(), "block 1 fully plain after clear");
        }
        assert_eq!(
            m.paragraph(2).version(),
            v_outside,
            "a block entirely outside the span is version-silent"
        );
    }

    #[test]
    fn clear_run_style_skips_inline_object_bytes() {
        // "a" + object + "b", all text styled bold+colored. Clearing the whole
        // paragraph neutralizes the TEXT runs but never touches the object char
        // (inline objects carry no run attributes — mirrors
        // `set_run_valued_ops_skip_inline_object_bytes`).
        let mut m = RichDocModel::new();
        m.push_paragraph(
            "ab",
            RichStyle {
                bold: true,
                color: Some(Color::rgb(0x10, 0x20, 0x30)),
                ..RichStyle::plain()
            },
        );
        let (_after, _id) = m.insert_object(
            DocCaret {
                block: 0,
                pos: BytePos(1),
            },
            Rc::new(7u8),
        );
        // Give the object char its OWN distinctive style so a stray clear would
        // be visible.
        let obj_style = RichStyle {
            italic: true,
            highlight: Some(Color::rgb(0x44, 0x55, 0x66)),
            ..RichStyle::plain()
        };
        m.para_mut_for_test(0)
            .text
            .edit()
            .set_style(BytePos(1)..BytePos(4), obj_style.clone());
        m.clear_run_style(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 0,
                pos: BytePos(5),
            },
        );
        let t = m.paragraph(0).text();
        assert_eq!(
            t.style_at(BytePos(0)),
            &RichStyle::default(),
            "text 'a' cleared to plain"
        );
        assert_eq!(
            t.style_at(BytePos(4)),
            &RichStyle::default(),
            "text 'b' cleared to plain"
        );
        assert_eq!(
            t.style_at(BytePos(1)),
            &obj_style,
            "object byte keeps its own style"
        );
    }

    #[test]
    fn clear_run_style_is_version_silent_on_idempotent_reapply() {
        // Mirrors `set_run_ops_are_version_silent_on_idempotent_reapply`: a
        // second clear over already-plain text bumps no version.
        let mut m = RichDocModel::new();
        m.push_paragraph(
            "word",
            RichStyle {
                bold: true,
                color: Some(Color::rgb(0x00, 0x00, 0xFF)),
                ..RichStyle::plain()
            },
        );
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        m.clear_run_style(a, b); // real change
        let v = m.version();
        m.clear_run_style(a, b); // already plain — no-op
        assert_eq!(
            m.version(),
            v,
            "an idempotent re-clear over plain text bumps no version"
        );
        // A collapsed span is likewise a version-silent no-op.
        m.clear_run_style(a, a);
        assert_eq!(m.version(), v, "a collapsed clear is a no-op");
    }

    #[test]
    fn clear_run_style_leaves_paragraph_properties_untouched() {
        // The RUN tier only: alignment / list / spacing / number style / the
        // PARAGRAPH font size survive a run-style clear.
        let mut m = RichDocModel::new();
        m.push_paragraph(
            "para",
            RichStyle {
                bold: true,
                ..RichStyle::plain()
            },
        );
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        m.set_alignment(a, b, TextAlign::Center);
        m.set_font_size(a, b, Some(28.0)); // PARAGRAPH-level size
        m.toggle_list(a, b, ListStyle::Bullet);
        m.clear_run_style(a, b);
        let p = m.paragraph(0);
        assert_eq!(
            p.props().align,
            TextAlign::Center,
            "paragraph alignment survives a run-style clear"
        );
        assert_eq!(
            p.props().font_size,
            Some(28.0),
            "PARAGRAPH font size survives a run-style clear"
        );
        assert_eq!(
            p.props().list,
            ListStyle::Bullet,
            "list membership survives a run-style clear"
        );
        // The RUN styling is gone.
        assert_eq!(styles_over(&m, 0, 0, 4)[0], RichStyle::default());
    }

    #[test]
    fn set_run_font_size_rejects_non_finite_and_nonpositive() {
        let mut m = RichDocModel::new();
        m.push_paragraph("size", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        let v = m.version();
        for bad in [f32::NAN, f32::INFINITY, -1.0, 0.0] {
            m.set_run_font_size(a, b, Some(bad));
            assert_eq!(
                m.version(),
                v,
                "garbage size {bad} is a version-silent no-op"
            );
            assert_eq!(
                styles_over(&m, 0, 0, 4)[0].font_size,
                None,
                "no garbage stored"
            );
        }
        // A finite positive size is stored.
        m.set_run_font_size(a, b, Some(14.0));
        assert_eq!(styles_over(&m, 0, 0, 4)[0].font_size, Some(14.0));
    }

    #[test]
    fn set_run_font_family_normalizes_empty_to_none() {
        let mut m = RichDocModel::new();
        m.push_paragraph("fam", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(3),
        };
        m.set_run_font_family(a, b, Some("Menlo".to_string()));
        assert_eq!(
            styles_over(&m, 0, 0, 3)[0].font_family.as_deref(),
            Some("Menlo")
        );
        // Some("") clears the override rather than storing an empty name.
        m.set_run_font_family(a, b, Some(String::new()));
        assert_eq!(
            styles_over(&m, 0, 0, 3)[0].font_family,
            None,
            "empty family stored as None"
        );
    }

    #[test]
    fn set_run_link_normalizes_empty_to_none() {
        let mut m = RichDocModel::new();
        m.push_paragraph("link", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        m.set_run_link(a, b, Some("https://x".to_string()));
        assert_eq!(
            styles_over(&m, 0, 0, 4)[0].link.as_deref(),
            Some("https://x")
        );
        // Some("") CLEARS the link (empty href carries no destination) — the
        // stored value + the span read are identical to an explicit None.
        m.set_run_link(a, b, Some(String::new()));
        assert_eq!(
            styles_over(&m, 0, 0, 4)[0].link,
            None,
            "empty href stored as None"
        );
        assert_eq!(
            m.span_run_link(a, b),
            SpanValue::Uniform(None),
            "Some(\"\") reads Uniform(None)"
        );
        // An explicit None over the same range is byte-identical.
        m.set_run_link(a, b, Some("https://x".to_string()));
        m.set_run_link(a, b, None);
        assert_eq!(
            m.span_run_link(a, b),
            SpanValue::Uniform(None),
            "explicit None matches Some(\"\")"
        );
    }

    #[test]
    fn set_run_link_and_highlight_round_trip() {
        let mut m = RichDocModel::new();
        m.push_paragraph("link", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        m.set_run_link(a, b, Some("https://x".to_string()));
        m.set_run_highlight(a, b, Some(Color::rgb(0xFF, 0xFF, 0x00)));
        let s = &styles_over(&m, 0, 0, 4)[0];
        assert_eq!(s.link.as_deref(), Some("https://x"));
        assert_eq!(s.highlight, Some(Color::rgb(0xFF, 0xFF, 0x00)));
        assert!(!s.bold, "unrelated attributes stay neutral");
    }

    #[test]
    fn span_run_color_reads_uniform_mixed_and_empty() {
        let mut m = RichDocModel::new();
        m.push_paragraph("abcd", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let mid = DocCaret {
            block: 0,
            pos: BytePos(2),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        // Empty span (collapsed) → Empty sentinel.
        assert!(m.span_run_color(a, a).is_empty());
        // Uniformly un-colored plain text → Uniform(None).
        assert_eq!(m.span_run_color(a, b), SpanValue::Uniform(None));
        // Color the first half only → Mixed.
        let red = Some(Color::rgb(0xFF, 0, 0));
        m.set_run_color(a, mid, red);
        assert_eq!(m.span_run_color(a, b), SpanValue::Mixed);
        // The colored half alone → Uniform(Some(red)).
        assert_eq!(m.span_run_color(a, mid), SpanValue::Uniform(red));
        assert_eq!(m.span_run_color(a, mid).uniform(), Some(red));
    }

    #[test]
    fn span_run_reads_object_only_span_is_empty() {
        // A span covering ONLY inline-object bytes casts no votes → Empty,
        // never a stray Uniform(None) from the object's own style.
        let mut m = RichDocModel::new();
        m.push_paragraph("", RichStyle::plain());
        let (_after, _id) = m.insert_object(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            Rc::new(9u8),
        );
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(OBJECT_REPLACEMENT.len_utf8()),
        };
        assert!(
            m.span_run_color(a, b).is_empty(),
            "object-only span votes nothing"
        );
        assert!(m.span_run_font_size(a, b).is_empty());
        assert!(m.span_run_link(a, b).is_empty());

        // K2 — the asymmetry the `span_run_*` engine deliberately creates.
        // `set_run_color` SKIPS object bytes (an object carries no restyled run
        // attribute), so the object char takes its style at INSERTION, left-
        // biased. Colour "XY" red, then insert the object BETWEEN them so it
        // inherits the red run — the style is then readable through the
        // paragraph buffer's `runs_in` (StyledString does NOT skip object runs),
        // even though the vote engine keeps hiding it (an object-only span casts
        // no vote → still `Empty`). This is exactly the style K2's
        // `DocClipSlice::runs()` surfaces on the copy side.
        let mut m2 = RichDocModel::new();
        m2.push_paragraph("XY", RichStyle::plain());
        let red = Some(Color::rgb(0xF0, 0x10, 0x20));
        m2.set_run_color(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            DocCaret {
                block: 0,
                pos: BytePos(2),
            },
            red,
        ); // "XY" → red
           // Insert the object between X and Y — it inherits the LEFT (red) run.
        m2.insert_object(
            DocCaret {
                block: 0,
                pos: BytePos(1),
            },
            Rc::new(9u8),
        );
        let obj = OBJECT_REPLACEMENT.len_utf8();
        let text = m2.paragraph(0).text();
        let over_obj: Vec<(Range<BytePos>, RichStyle)> = text
            .runs_in(BytePos(1)..BytePos(1 + obj))
            .map(|(r, s)| (r, s.clone()))
            .collect();
        assert!(
            !over_obj.is_empty(),
            "a run covers the object char, got {over_obj:?}"
        );
        assert_eq!(
            over_obj[0].1.color, red,
            "the object run's inherited style IS readable via runs_in (object runs kept)"
        );
        // …but the vote engine still hides the object-only span — asymmetry stands.
        let oa = DocCaret {
            block: 0,
            pos: BytePos(1),
        };
        let ob = DocCaret {
            block: 0,
            pos: BytePos(1 + obj),
        };
        assert!(
            m2.span_run_color(oa, ob).is_empty(),
            "span_run_color still hides an object-only run's style (no vote)"
        );
    }

    #[test]
    fn span_run_valued_reads_cover_every_field() {
        // Each of the five valued fields reads Uniform after a uniform set and
        // Mixed after a half set — proving all five are wired to the vote.
        let mut m = RichDocModel::new();
        m.push_paragraph("abcd", RichStyle::plain());
        let a = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let mid = DocCaret {
            block: 0,
            pos: BytePos(2),
        };
        let b = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        m.set_run_highlight(a, b, Some(Color::rgb(1, 2, 3)));
        m.set_run_link(a, mid, Some("u".to_string()));
        m.set_run_font_family(a, b, Some("Georgia".to_string()));
        m.set_run_font_size(a, mid, Some(20.0));
        assert_eq!(
            m.span_run_highlight(a, b),
            SpanValue::Uniform(Some(Color::rgb(1, 2, 3)))
        );
        assert_eq!(
            m.span_run_font_family(a, b).uniform(),
            Some(Some("Georgia".to_string()))
        );
        assert!(
            m.span_run_link(a, b).is_mixed(),
            "half-linked span is Mixed"
        );
        assert!(
            m.span_run_font_size(a, b).is_mixed(),
            "half-sized span is Mixed"
        );
    }

    // ---- R4: model-owned embed geometry (display size + x_offset) + undoable
    //          payload replace ----

    /// A document `[para "p", embed, para ""]` — the embed sits at block 1.
    fn doc_with_embed(payload: Rc<dyn Any>) -> RichDocModel {
        let mut m = RichDocModel::new();
        m.push_paragraph("p", RichStyle::plain());
        m.insert_embed_after(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            payload,
        );
        m
    }

    #[test]
    fn insert_embed_after_keeps_geometry_defaults() {
        let m = doc_with_embed(Rc::new(1u32));
        let e = m.block(1).as_embed().expect("block 1 is the embed");
        assert_eq!(
            e.display(),
            None,
            "display defaults to None (renderer-measured)"
        );
        assert_eq!(e.x_offset(), 0.0, "x_offset defaults to 0.0");
    }

    #[test]
    fn set_embed_geometry_op_contracts() {
        let mut m = doc_with_embed(Rc::new(1u32));

        // Change → true + version bump.
        let v0 = m.version();
        assert!(m.set_embed_display(
            1,
            Some(Size {
                width: 120.0,
                height: 80.0
            })
        ));
        assert!(
            m.version() > v0,
            "an actual display change bumps the version"
        );
        assert_eq!(
            m.block(1).as_embed().unwrap().display(),
            Some(Size {
                width: 120.0,
                height: 80.0
            })
        );
        let v1 = m.version();
        assert!(m.set_embed_x_offset(1, 16.0));
        assert!(
            m.version() > v1,
            "an actual x_offset change bumps the version"
        );
        assert_eq!(m.block(1).as_embed().unwrap().x_offset(), 16.0);

        // Equal-value write → accepted (true) but NO bump (no cache churn).
        let v2 = m.version();
        assert!(m.set_embed_display(
            1,
            Some(Size {
                width: 120.0,
                height: 80.0
            })
        ));
        assert!(m.set_embed_x_offset(1, 16.0));
        assert_eq!(m.version(), v2, "equal-value writes bump no version");

        // Non-embed / out-of-range → false + no bump.
        assert!(!m.set_embed_display(
            0,
            Some(Size {
                width: 10.0,
                height: 10.0
            })
        ));
        assert!(!m.set_embed_x_offset(0, 4.0));
        assert!(!m.set_embed_display(99, None));
        assert!(!m.set_embed_x_offset(99, 4.0));
        assert_eq!(m.version(), v2, "refused ops are version-silent");

        // Garbage geometry → false + no bump (NaN, +inf, negative, zero).
        for bad in [
            Size {
                width: f32::NAN,
                height: 10.0,
            },
            Size {
                width: 10.0,
                height: f32::INFINITY,
            },
            Size {
                width: -1.0,
                height: 10.0,
            },
            Size {
                width: 10.0,
                height: 0.0,
            },
        ] {
            assert!(!m.set_embed_display(1, Some(bad)), "rejects {bad:?}");
        }
        assert!(
            !m.set_embed_x_offset(1, f32::NAN),
            "rejects non-finite x_offset"
        );
        assert_eq!(
            m.version(),
            v2,
            "rejected garbage stores nothing and bumps nothing"
        );
        assert_eq!(
            m.block(1).as_embed().unwrap().display(),
            Some(Size {
                width: 120.0,
                height: 80.0
            }),
            "the last good value survives a rejected write"
        );

        // display = None is a valid reset back to renderer-measured.
        let v3 = m.version();
        assert!(m.set_embed_display(1, None));
        assert!(m.version() > v3, "reset to None is a change here");
        assert_eq!(m.block(1).as_embed().unwrap().display(), None);
    }

    #[test]
    fn replace_embed_payload_swaps_rc_and_bumps() {
        let mut m = doc_with_embed(Rc::new(1u32));
        let v0 = m.version();
        let next: Rc<dyn Any> = Rc::new(2u32);
        assert!(
            m.replace_embed_payload(1, Rc::clone(&next)),
            "replace on an embed"
        );
        assert!(m.version() > v0, "a payload replace is a versioned edit");
        assert!(
            Rc::ptr_eq(m.block(1).as_embed().unwrap().payload(), &next),
            "the block now holds the new payload Rc"
        );

        // Non-embed / out-of-range → false + no bump.
        let v1 = m.version();
        assert!(
            !m.replace_embed_payload(0, Rc::new(3u32)),
            "block 0 is a paragraph"
        );
        assert!(!m.replace_embed_payload(99, Rc::new(3u32)), "out of range");
        assert_eq!(m.version(), v1, "refused replace is version-silent");
    }

    #[test]
    fn undo_at_model_tier_restores_geometry_and_payload_rc() {
        // Witness (b): snapshot-clone → mutate geometry + replace payload →
        // restore() brings display/x_offset back AND yields the ORIGINAL payload
        // Rc (pointer-identical) — the snapshot kept the old Rc, so undo genuinely
        // restores it; in-place interior payload mutation would have escaped it.
        let orig: Rc<dyn Any> = Rc::new(42u32);
        let mut m = doc_with_embed(Rc::clone(&orig));
        assert!(m.set_embed_display(
            1,
            Some(Size {
                width: 100.0,
                height: 60.0,
            }),
        ));
        assert!(m.set_embed_x_offset(1, 8.0));
        let snap = m.clone();

        // Mutate away.
        assert!(m.set_embed_display(
            1,
            Some(Size {
                width: 999.0,
                height: 12.0,
            }),
        ));
        assert!(m.set_embed_x_offset(1, -40.0));
        let replaced: Rc<dyn Any> = Rc::new(7u32);
        assert!(m.replace_embed_payload(1, Rc::clone(&replaced)));
        assert!(!Rc::ptr_eq(m.block(1).as_embed().unwrap().payload(), &orig));

        m.restore(&snap);
        let e = m.block(1).as_embed().expect("still an embed after restore");
        assert_eq!(
            e.display(),
            Some(Size {
                width: 100.0,
                height: 60.0
            }),
            "restore brings the display box back"
        );
        assert_eq!(e.x_offset(), 8.0, "restore brings x_offset back");
        assert!(
            Rc::ptr_eq(e.payload(), &orig),
            "restore yields the ORIGINAL payload Rc (undo-correct by construction)"
        );
    }
    // ---- K3: set_paragraph_props — one-call paragraph-props import ----------

    /// **K3 (2a) import witness.** A document importer sets all four props of a
    /// paragraph in ONE call and reads them back verbatim — the consumer story
    /// that toggle/increment ops cannot serve (a `list_level` 5 item would
    /// otherwise cost five `indent_list` calls).
    ///
    /// Revert check: delete the `set_paragraph_props` body's write arm
    /// (or the whole op) and this flips RED — the read-back props stay
    /// `ParagraphProps::default()`.
    #[test]
    fn set_paragraph_props_imports_all_fields_in_one_call() {
        let mut m = RichDocModel::new();
        let props = (ParagraphProps::default())
            .with_overflow_wrap(Default::default())
            .with_align(TextAlign::Center)
            .with_font_size(Some(22.0))
            .with_list(ListStyle::Numbered)
            .with_list_level(5)
            .with_line_spacing(1.5)
            .with_number_style(NumberStyle::LowerAlpha)
            .with_list_instance(None)
            .with_list_start(None)
            .with_indents(ParagraphIndents::default())
            .with_heading(None)
            .with_spacing(ParagraphSpacing::default())
            .with_pagination(ParagraphPagination::default());
        m.set_paragraph_props(0, props);
        let got = m.paragraph(0).props();
        assert_eq!(got.align, TextAlign::Center, "align set in one call");
        assert_eq!(got.font_size, Some(22.0), "font_size set in one call");
        assert_eq!(got.list, ListStyle::Numbered, "list set in one call");
        assert_eq!(got.line_spacing, 1.5, "line_spacing set in one call");
        assert_eq!(
            got.number_style,
            NumberStyle::LowerAlpha,
            "number_style set in one call"
        );
        assert_eq!(
            got.list_level, 5,
            "list_level set in one call (no five indent_list calls)"
        );
        assert_eq!(got, props, "all four props land together");
    }

    /// **K3 (2b) undo-coherence.** A `Structural` snapshot pre-op, the props
    /// write, then undo restores the prior (default) props and redo re-applies —
    /// the ambient [`DocHistory`] snapshot mechanism carries it, no op-specific
    /// wiring.
    #[test]
    fn set_paragraph_props_undo_redo_roundtrips() {
        let mut m = RichDocModel::new();
        let mut h = DocHistory::new();
        let at = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let props = (ParagraphProps::default())
            .with_align(TextAlign::End)
            .with_font_size(Some(30.0))
            .with_list(ListStyle::Bullet)
            .with_list_level(2);
        let before = m.paragraph(0).props();

        h.snapshot(&m, at, SnapshotSource::Structural);
        m.set_paragraph_props(0, props);
        assert_eq!(m.paragraph(0).props(), props, "op applied");

        h.undo(&mut m, at).expect("one step to undo");
        assert_eq!(
            m.paragraph(0).props(),
            before,
            "undo restores the pre-op props"
        );

        h.redo(&mut m, at).expect("one step to redo");
        assert_eq!(m.paragraph(0).props(), props, "redo re-applies the props");
    }

    /// **K3 (2c) normalization.** `list_level` 99 clamps to [`MAX_LIST_LEVEL`];
    /// `list == None` with a nonzero `list_level` forces level 0 (nesting depth
    /// is meaningless off a list — the `toggle_list` / `outdent_list`
    /// invariant).
    #[test]
    fn set_paragraph_props_normalizes_list_level() {
        let mut m = RichDocModel::new();
        m.set_paragraph_props(
            0,
            (crate::ParagraphProps::default())
                .with_list(ListStyle::Numbered)
                .with_list_level(99),
        );
        assert_eq!(
            m.paragraph(0).props().list_level,
            MAX_LIST_LEVEL,
            "over-deep list_level clamps to MAX_LIST_LEVEL"
        );

        m.set_paragraph_props(
            0,
            (crate::ParagraphProps::default())
                .with_list(ListStyle::None)
                .with_list_level(3),
        );
        assert_eq!(
            m.paragraph(0).props().list_level,
            0,
            "list == None forces list_level to 0"
        );

        // The set_line_spacing hardening holds through the import path too:
        // a degenerate multiplier normalizes to 1.0, never reaching layout.
        for bad in [f32::NAN, 0.0, -3.0, f32::INFINITY] {
            m.set_paragraph_props(0, (crate::ParagraphProps::default()).with_line_spacing(bad));
            assert_eq!(
                m.paragraph(0).props().line_spacing,
                1.0,
                "degenerate line_spacing {bad} normalizes to the 1.0 default"
            );
        }
    }

    /// **K3 (2d) version-silence + block-granular damage.** Re-applying the
    /// SAME (normalized) props bumps NEITHER the block's version NOR the doc
    /// counter; applying DIFFERENT props bumps ONLY the target block's version,
    /// with every sibling block's `version()` provably unchanged (the house
    /// damage-discipline assertion — cf. `insert_row`).
    #[test]
    fn set_paragraph_props_version_silent_and_block_granular() {
        let mut m = RichDocModel::new();
        // Three paragraphs (blocks 0,1,2) so siblings can be witnessed.
        m.push_paragraph("a", RichStyle::plain());
        m.push_paragraph("b", RichStyle::plain());
        m.push_paragraph("c", RichStyle::plain());
        assert_eq!(m.block_count(), 3);

        let props = (crate::ParagraphProps::default())
            .with_align(TextAlign::Center)
            .with_list(ListStyle::Bullet)
            .with_list_level(1);
        m.set_paragraph_props(1, props);

        let v0 = m.block(0).version();
        let v1 = m.block(1).version();
        let v2 = m.block(2).version();

        // Re-apply IDENTICAL props — normalization-equal, so version-silent.
        let doc_v = m.version();
        m.set_paragraph_props(1, props);
        assert_eq!(
            m.version(),
            doc_v,
            "identical re-apply leaves the doc counter unchanged"
        );
        assert_eq!(
            m.block(1).version(),
            v1,
            "identical re-apply leaves the block version unchanged"
        );

        // A differently-SPELLED but normalization-equal props is also silent:
        // {None, level 9} normalizes to {None, level 0}; the second application
        // of the same normalized target must not bump.
        let none_props = (crate::ParagraphProps::default())
            .with_list(ListStyle::None)
            .with_list_level(9);
        m.set_paragraph_props(1, none_props); // normalizes to {None, level 0}
        let after_none_v = m.block(1).version();
        m.set_paragraph_props(1, none_props); // same normalized target -> silent
        assert_eq!(
            m.block(1).version(),
            after_none_v,
            "re-apply of a differently-spelled but normalization-equal props is silent"
        );

        // Apply DIFFERENT props to block 1 — ONLY block 1 bumps.
        let doc_before = m.version();
        let v1b = m.block(1).version();
        m.set_paragraph_props(
            1,
            (crate::ParagraphProps::default()).with_align(TextAlign::End),
        );
        assert!(
            m.version() > doc_before,
            "a real change bumps the doc counter"
        );
        assert!(
            m.block(1).version() > v1b,
            "the target block's version bumps"
        );
        // Siblings never moved across ANY of the ops above.
        assert_eq!(
            m.block(0).version(),
            v0,
            "sibling block 0 version provably unchanged"
        );
        assert_eq!(
            m.block(2).version(),
            v2,
            "sibling block 2 version provably unchanged"
        );
    }

    /// **K3 (2e) tolerant addressing.** An ATOMIC (rule) block index and an
    /// out-of-range index are both no-ops — no panic, no version bump (mirrors
    /// `remove_atomic`'s tolerance, NOT `table_mut`'s panic).
    #[test]
    fn set_paragraph_props_atomic_and_out_of_range_are_noops() {
        let mut m = RichDocModel::new();
        // Insert a rule so block 1 is ATOMIC (blocks: para, rule, para).
        m.insert_rule_after(DocCaret {
            block: 0,
            pos: BytePos(0),
        });
        assert!(m.block(1).is_atomic(), "block 1 is the rule (atomic)");

        let doc_v = m.version();
        let rule_v = m.block(1).version();
        let props = (crate::ParagraphProps::default()).with_align(TextAlign::Center);

        // Atomic target: no-op.
        m.set_paragraph_props(1, props);
        assert_eq!(
            m.version(),
            doc_v,
            "atomic target leaves the doc counter unchanged"
        );
        assert_eq!(
            m.block(1).version(),
            rule_v,
            "atomic target leaves the rule version unchanged"
        );

        // Out-of-range target: no-op (and no panic).
        m.set_paragraph_props(999, props);
        assert_eq!(
            m.version(),
            doc_v,
            "out-of-range target leaves the doc counter unchanged"
        );
    }

    // ---- K1: move_block ------------------------------------------------

    /// Build a mixed document `[para "a", rule, para "b", embed, para "c",
    /// table]` — the six-kind fixture the K1 witnesses reorder. Returns the
    /// model (the pristine seed is consumed by the first `push_paragraph`).
    fn k1_mixed_doc() -> RichDocModel {
        let mut m = RichDocModel::new();
        m.push_paragraph("a", RichStyle::plain());
        m.push_rule();
        m.push_paragraph("b", RichStyle::plain());
        m.push_embed(Rc::new(7u16));
        m.push_paragraph("c", RichStyle::plain());
        m.push_table(2, 2);
        m
    }

    /// **K1 identity-preservation.** A `move_block` permutes block ORDER while
    /// preserving every block's identity: each non-moved block's
    /// `(BlockId, version)` pair is bit-identical before/after, the moved block
    /// keeps its id and content and bumps its version exactly once, and the doc
    /// counter bumps exactly once.
    #[test]
    fn move_block_preserves_identity_and_bumps_once() {
        let mut m = k1_mixed_doc();
        assert_eq!(m.block_count(), 6);

        // Snapshot the full (id, version) vector + the ordered id list.
        let before: Vec<(BlockId, u64)> = (0..m.block_count())
            .map(|i| (m.block(i).id(), m.block(i).version()))
            .collect();
        let doc_v = m.version();

        // Move block 0 (para "a") to index 3.
        let moved_id = before[0].0;
        let ok = m.move_block(0, 3);
        assert!(ok, "in-range distinct move returns true");
        assert_eq!(m.block_count(), 6, "nothing created or destroyed");
        assert_eq!(m.version(), doc_v + 1, "doc counter bumps exactly once");

        // Expected new order of ORIGINAL ids: remove index 0, insert at 3.
        let mut expected_ids: Vec<BlockId> = before.iter().map(|(id, _)| *id).collect();
        let a = expected_ids.remove(0);
        expected_ids.insert(3, a);
        let got_ids: Vec<BlockId> = (0..m.block_count()).map(|i| m.block(i).id()).collect();
        assert_eq!(
            got_ids, expected_ids,
            "order permuted as remove(from)+insert(to)"
        );

        // Every ORIGINAL block still present, exactly once (no re-minting).
        for (id, _) in &before {
            assert_eq!(
                got_ids.iter().filter(|g| *g == id).count(),
                1,
                "id {id:?} survives exactly once"
            );
        }

        // Non-moved blocks: (id, version) bit-identical.
        for (id, ver) in &before {
            if *id == moved_id {
                continue;
            }
            let idx = (0..m.block_count())
                .find(|&i| m.block(i).id() == *id)
                .unwrap();
            assert_eq!(
                m.block(idx).version(),
                *ver,
                "non-moved block {id:?} version unchanged (shape-cache stays valid)"
            );
        }

        // Moved block: same id, same content, version bumped exactly once.
        let moved_idx = (0..m.block_count())
            .find(|&i| m.block(i).id() == moved_id)
            .unwrap();
        assert_eq!(moved_idx, 3, "moved block landed at the clamped target");
        assert_eq!(
            m.block(moved_idx).id(),
            moved_id,
            "moved block keeps its id"
        );
        assert_eq!(
            m.paragraph(moved_idx).text().as_str(),
            "a",
            "moved block keeps its content"
        );
        let moved_v_before = before.iter().find(|(id, _)| *id == moved_id).unwrap().1;
        assert_eq!(
            m.block(moved_idx).version(),
            doc_v + 1,
            "moved block stamped with the single fresh version"
        );
        assert!(m.block(moved_idx).version() > moved_v_before);
    }

    /// **K1 no-op silence.** An out-of-range `from`, and a move whose clamped
    /// `to` equals `from`, return `false` and leave the doc counter AND every
    /// block version untouched (version-silent — no phantom damage).
    #[test]
    fn move_block_out_of_range_and_noop_are_version_silent() {
        let mut m = k1_mixed_doc();
        let doc_v = m.version();
        let vers: Vec<u64> = (0..m.block_count()).map(|i| m.block(i).version()).collect();

        // from out of range.
        assert!(!m.move_block(6, 0), "from == len returns false");
        assert!(!m.move_block(999, 0), "from >> len returns false");

        // from == to (identity).
        assert!(!m.move_block(2, 2), "from == to returns false");

        // to clamps to from: to beyond the end resolves to len-1; a from at
        // len-1 with an over-large to therefore becomes from == clamped(to).
        assert!(
            !m.move_block(5, 99),
            "last block with over-large to clamps to itself: false"
        );

        // Nothing changed by any of the above.
        assert_eq!(m.version(), doc_v, "doc counter untouched by every no-op");
        assert_eq!(m.block_count(), vers.len(), "block count unchanged");
        for (i, &v) in vers.iter().enumerate() {
            assert_eq!(m.block(i).version(), v, "block {i} version untouched");
        }
    }

    /// **K1 undo round-trip.** A `Structural` snapshot pre-op, `move_block`,
    /// then `DocHistory::undo` restores block ORDER, ids, and text exactly —
    /// the ambient snapshot protocol carries the reorder, no op-specific wiring.
    #[test]
    fn move_block_undo_restores_order_ids_and_text() {
        let mut m = k1_mixed_doc();
        let mut h = DocHistory::new();
        let at = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let ids_before: Vec<BlockId> = (0..m.block_count()).map(|i| m.block(i).id()).collect();
        let text_before = m.full_text();

        h.snapshot(&m, at, SnapshotSource::Structural);
        assert!(m.move_block(0, 4));
        let ids_after: Vec<BlockId> = (0..m.block_count()).map(|i| m.block(i).id()).collect();
        assert_ne!(ids_after, ids_before, "order actually changed");

        h.undo(&mut m, at).expect("one step to undo");
        let ids_restored: Vec<BlockId> = (0..m.block_count()).map(|i| m.block(i).id()).collect();
        assert_eq!(
            ids_restored, ids_before,
            "undo restores block order + ids exactly"
        );
        assert_eq!(m.full_text(), text_before, "undo restores text exactly");
    }

    /// **K1 atomic move.** An atomic block (a table) moves across paragraphs;
    /// `full_text` reflects the new order and `clamp` stays valid (a caret
    /// addressed at the moved atomic resolves to a real paragraph).
    #[test]
    fn move_block_moves_atomic_across_paragraphs() {
        // [para "a"(0), para "b"(1), rule(2), para "c"(3)]
        let mut m = RichDocModel::new();
        m.push_paragraph("a", RichStyle::plain());
        m.push_paragraph("b", RichStyle::plain());
        m.push_rule();
        m.push_paragraph("c", RichStyle::plain());
        assert_eq!(m.full_text(), "a\nb\n\nc");

        // Move the rule (block 2) to the front (block 0).
        let rule_id = m.block(2).id();
        assert!(m.block(2).is_atomic());
        assert!(m.move_block(2, 0));
        assert_eq!(m.block(0).id(), rule_id, "rule now leads");
        assert!(m.block(0).is_atomic());
        // full_text: leading rule contributes a blank line, then a, b, c.
        assert_eq!(
            m.full_text(),
            "\na\nb\nc",
            "full_text reflects the new order"
        );

        // A caret addressed at the (atomic) moved block clamps forward to a
        // real paragraph — reads stay valid.
        let c = m.clamp(DocCaret {
            block: 0,
            pos: BytePos(0),
        });
        assert!(
            !m.block(c.block).is_atomic(),
            "clamp resolves off the atomic"
        );
    }
}

// Lane-A closer — the paragraph USV-length recount counter (A4-17 idiom): a
// true no-op outside test / __test-support.
#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    static USV_RECOUNTS: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "__test-support"))]
#[inline]
fn note_usv_recount() {
    USV_RECOUNTS.with(|c| c.set(c.get().saturating_add(1)));
}

#[cfg(not(any(test, feature = "__test-support")))]
#[inline(always)]
fn note_usv_recount() {}

#[cfg(any(test, feature = "__test-support"))]
fn reset_usv_recounts_for_test() {
    USV_RECOUNTS.with(|c| c.set(0));
}

/// Declare this module's owned test-state resets.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_text::rich_doc::usv_recounts",
        Affinity::OwnerThread,
        &["openapp_text::rich_doc::USV_RECOUNTS"],
        reset_usv_recounts_for_test,
    ))
}

#[cfg(test)]
mod cowriter_inheritance_checks;
#[cfg(test)]
mod cowriter_input_source_checks;

impl DocEmbed {
    /// Exact active source policy; display() returns Some only for Explicit.
    pub fn sizing(&self) -> DocEmbedSizing {
        self.sizing
    }
    /// Resolved native box at this destination width; measured source has no
    /// intrinsic box and keeps its renderer-owned height/full-width convention.
    pub fn resolved_size(&self, width: f32) -> Option<Size> {
        match self.sizing {
            DocEmbedSizing::Measured => None,
            DocEmbedSizing::Explicit(size) => Some(size),
            DocEmbedSizing::ScaleDown(size) => openapp_geo::fit_intrinsic_size(
                size,
                Size {
                    width,
                    height: f32::INFINITY,
                },
                true,
            ),
        }
    }
}
impl RichDocModel {
    /// Set the single active embed sizing source. Invalid intrinsic/explicit
    /// dimensions refuse intact; exact no-ops are version-silent. Payload and
    /// offset survive. Snapshots and clipboard retain this tagged source.
    #[must_use]
    pub fn set_embed_sizing(&mut self, block: usize, value: DocEmbedSizing) -> bool {
        if let DocEmbedSizing::Explicit(size) | DocEmbedSizing::ScaleDown(size) = value {
            if !size.width.is_finite()
                || !size.height.is_finite()
                || size.width <= 0.0
                || size.height <= 0.0
            {
                return false;
            }
        }
        let Some(DocBlock::Embed(embed)) = self.blocks.get_mut(block) else {
            return false;
        };
        if embed.sizing != value {
            embed.sizing = value;
            self.touch(block);
        }
        true
    }
}

impl PageColumnRule {
    /// Construct this retained input from its complete explicit source values.
    /// Validation remains with the existing receiving model or renderer.
    pub fn new(width: f32, color: Color) -> Self {
        Self { width, color }
    }
}

impl RichDocModel {
    /// Select one authored placement source. Nonfinite legacy offsets refuse;
    /// sizing/payload remain exact. Native snapshots and rich clipboard retain it.
    pub fn set_embed_placement(&mut self, block: BlockId, value: DocEmbedPlacement) -> bool {
        if matches!(value,DocEmbedPlacement::Offset(x)if !x.is_finite()) {
            return false;
        }
        let Some(index) = self.blocks.iter().position(|b| b.id() == block) else {
            return false;
        };
        let Some(DocBlock::Embed(embed)) = self.blocks.get_mut(index) else {
            return false;
        };
        if embed.placement != value {
            embed.placement = value;
            self.touch(index);
        }
        true
    }
}

impl RichDocModel {
    /// Transform selected native text with the existing default Unicode case
    /// emitter, preserving scalar-origin raw styles, atoms, paragraph topology
    /// and mapped anchors. Textual context spans style boundaries; paragraph,
    /// selection edges and inline objects are explicit context barriers. Locale
    /// casing/cleanup policy beyond TextTransform is not approximated here.
    pub fn transform_text(
        &mut self,
        selection: DocSelection,
        fold: openapp_style::TextTransform,
    ) -> Option<DocSelection> {
        story_edit::transform::selection(self, selection, fold)
    }
}

impl openapp_geo::MemoEq for DocEmbedPlacement {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Offset(a), Self::Offset(b)) => a.memo_eq(b),
            (Self::Relative(a), Self::Relative(b)) => a == b,
            _ => false,
        }
    }
}

#[cfg(test)]
mod cowriter_g261_g268_checks;

#[cfg(test)]
mod cowriter_g276_g285_checks;

#[cfg(test)]
mod cowriter_g286_g295_checks;
