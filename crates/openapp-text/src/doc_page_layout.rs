//! Pagination P2 — the page/column carving ENGINE.
//!
//! Turns a laid-out document ([`DocLayoutIndex`]) into a sequence of
//! [`PageAssignment`]s: fixed-size pages, each divided into equal columns,
//! filled column-major. Paragraphs that overflow a column are split at LINE
//! boundaries (the largest line prefix whose cumulative bottom fits the
//! remaining height), with the tail continuing in the next column / page.
//! Rules and embeds are atomic — placed whole, and
//! allowed to overflow a column they could never fit. Splittable table rows
//! continue through original native cell lines and separate authored minimum
//! debt. Kept rows move whole when a fresh destination fits; intrinsically
//! oversized rows use bounded native continuation windows. Forced
//! [`crate::rich_doc::DocBlock::PageBreak`] / `ColumnBreak` markers carve at
//! their positions.
//!
//! This is a pure ENGINE tier: no widget, no painting. P3 (the paged
//! RichDocArea) and any page-preview / AI-outline consumer read the output
//! contract; the engine itself only needs the shaped geometry the layout index
//! already holds.
//!
//! # Units — points == logical pixels, 1:1
//!
//! [`PageSetup`] is authored in typographic points; [`DocLayoutIndex`] measures
//! in logical pixels. The doc tier fixes **1 pt == 1 logical px** (the macOS
//! 72-dpi-logical convention — the display scale factor handles Hi-DPI), so the
//! engine consumes both without a conversion layer. A consumer holding a
//! different unit converts at its own boundary.
//!
//! # Sequence
//!
//! The order of [`BlockSlice`]s within a page, and of pages within
//! [`DocPageLayout::pages`], is document order: a reader walks slices to
//! reconstruct the visual flow.
//!
//! # Identity, not position
//!
//! Page assignment deliberately avoids array indices and `0` stand-ins:
//! - [`BlockSlice::block`] is a stable [`BlockId`], not an index — an edit that
//!   renumbers blocks does not invalidate a slice's identity.
//! - [`PageAssignment::first_block`] / [`PageAssignment::last_block`] return
//!   `Option<BlockId>` (an empty page has no first block — honest, not a
//!   `0` stand-in).
//! - The engine charges an inter-block gap (the framework index stacks blocks
//!   with inter-block spacing), sourced
//!   from the index's own [`DocLayoutIndex::block_gap`] rather than passed in.
//!   An index whose gap is `0.0` reproduces gap-blind arithmetic exactly.
//!
//! # Incremental repagination (K3)
//!
//! A long-lived [`DocPageLayout`] repaginates a lightly-edited document without
//! re-carving from the top. Each [`DocPageLayout::paginate`] snapshots a
//! per-block *fingerprint* (`(BlockId, para_version, height_bits, kind_tag)` plus
//! the [`PageSetup`] and `block_gap` in force) and a per-page *checkpoint* (the
//! block position + first line a page opens on). The next call:
//! 1. re-carves fully if the page setup or block gap changed (their arithmetic
//!    touches every page);
//! 2. otherwise prefix-diffs the fingerprint for the first changed position `d`
//!    (a length change or reorder counts) — identical fingerprints keep every
//!    page untouched;
//! 3. picks the restart page `r` = the page holding the *last* slice of any block
//!    BEFORE `d` (NOT `d`'s own page: a shrunken `d` can slide back onto the
//!    previous page, whose closing decision depended on `d`'s old size) — no such
//!    slice means `d` is at or before the first placed block, so re-carve fully;
//! 4. keeps `pages[..r]` verbatim and re-runs the shared carve core from
//!    checkpoint `r` (with the leading-empty-page rule disabled, since `r > 0`
//!    means pages already exist — matching a scratch carve at that page).
//!
//! Both the scratch and incremental paths route through the one private carve
//! core, so there is no duplicated placement logic; the equivalence property test
//! (`p2_page_layout_incremental`) pins incremental-equals-scratch under random
//! edit sequences.

use crate::doc_layout::{
    finite_add, BlockLayout, BlockLayoutKind, DocLayoutIndex, FirstLineSlot, ParagraphBoundary,
    PreparedParagraphTransition, TableRowLayout,
};
use crate::paragraph::LaidOutParagraph;
use crate::rich_doc::{BlockId, PageSetup};
mod notes;
mod page_regions;
pub use notes::{DocNoteFragment, DocNoteLabel, DocNoteLayoutError, DocNoteLineWindow};
mod table_flow;
mod table_merged;
mod table_pieces;
pub use page_regions::PageRegionLayoutError;
use page_regions::{CarveGeometry, PageRegionGeometry, RegionGeometryKey};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use table_flow::TableProgress;
use table_flow::{place_table, TablePageProgress};
pub use table_pieces::{
    prepare_current_cell_windows, CurrentCellDestination, CurrentCellPiece, CurrentCellTerminal,
    CurrentCellWindows, TableCellBand, TableCellPiece, TableParagraphPiece, TableRowPiece,
};

/// A portion of a laid-out block placed on one page, in one column.
///
/// For a paragraph split across a column boundary, one [`BlockSlice`] per column
/// carries a contiguous run of visual lines (`first_line .. first_line +
/// line_count`); the tail's [`Self::is_continuation`] is `true`. A non-paragraph
/// block (rule / embed) is atomic — one slice with `line_count == 0`. Tables
/// split between original rows identified by `table_rows`; their line fields
/// remain zero and do not encode row ordinals.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct BlockSlice {
    /// Original UTF-8 start of a width-qualified native continuation. Equal
    /// layouts keep zero and use the established visual-line window.
    pub source_start: usize,
    /// The stable id of the block this slice belongs to (NOT an array index —
    /// see the module deltas).
    pub block: BlockId,
    /// First visual line of the block placed here (`0` = the block's start).
    pub first_line: usize,
    /// Number of visual lines placed here; `0` for non-paragraph blocks.
    /// A table fragment uses `table_rows` instead of line indices.
    pub line_count: usize,
    /// Half-open membership of original body rows placed here. When a row
    /// splits, successive memberships may include that same original ordinal;
    /// table_pieces carries its source-disjoint native windows. The height
    /// includes leading/trailing fragment borders. None for other block kinds.
    pub table_rows: Option<Range<usize>>,
    /// View-only original leading prefix repeated before this continuation body.
    /// Never part of the original body membership in `table_rows`.
    pub repeated_table_rows: Option<Range<usize>>,
    /// Original-cell native line windows when a row splits within its story.
    /// None retains the exact original whole-row projection and arithmetic.
    pub table_pieces: Option<Vec<TableRowPiece>>,
    /// Resolved spacing before the native content origin in this destination.
    pub leading: f32,
    /// Terminal authored after actually retained in this destination.
    pub trailing: f32,
    /// Native content height, excluding the separately resolved spacing.
    pub height: f32,
    /// The 0-based column this slice sits in.
    pub column: u32,
}

impl BlockSlice {
    /// An empty slice of `block`: no lines, no table rows, zero spacing and height, in column 0.
    pub fn new(block: BlockId) -> Self {
        Self {
            source_start: 0,
            block,
            first_line: 0,
            line_count: 0,
            table_rows: None,
            repeated_table_rows: None,
            table_pieces: None,
            leading: 0.0,
            trailing: 0.0,
            height: 0.0,
            column: 0,
        }
    }

    /// This value with [`Self::source_start`] set to `source_start`.
    #[must_use]
    pub fn with_source_start(mut self, source_start: usize) -> Self {
        self.source_start = source_start;
        self
    }

    /// This value with [`Self::first_line`] set to `first_line`.
    #[must_use]
    pub fn with_first_line(mut self, first_line: usize) -> Self {
        self.first_line = first_line;
        self
    }

    /// This value with [`Self::line_count`] set to `line_count`.
    #[must_use]
    pub fn with_line_count(mut self, line_count: usize) -> Self {
        self.line_count = line_count;
        self
    }

    /// This value with [`Self::table_rows`] set to `table_rows`.
    #[must_use]
    pub fn with_table_rows(mut self, table_rows: Option<Range<usize>>) -> Self {
        self.table_rows = table_rows;
        self
    }

    /// This value with [`Self::repeated_table_rows`] set to `repeated_table_rows`.
    #[must_use]
    pub fn with_repeated_table_rows(mut self, repeated_table_rows: Option<Range<usize>>) -> Self {
        self.repeated_table_rows = repeated_table_rows;
        self
    }

    /// This value with [`Self::table_pieces`] set to `table_pieces`.
    #[must_use]
    pub fn with_table_pieces(mut self, table_pieces: Option<Vec<TableRowPiece>>) -> Self {
        self.table_pieces = table_pieces;
        self
    }

    /// This value with [`Self::leading`] set to `leading`.
    #[must_use]
    pub fn with_leading(mut self, leading: f32) -> Self {
        self.leading = leading;
        self
    }

    /// This value with [`Self::trailing`] set to `trailing`.
    #[must_use]
    pub fn with_trailing(mut self, trailing: f32) -> Self {
        self.trailing = trailing;
        self
    }

    /// This value with [`Self::height`] set to `height`.
    #[must_use]
    pub fn with_height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// This value with [`Self::column`] set to `column`.
    #[must_use]
    pub fn with_column(mut self, column: u32) -> Self {
        self.column = column;
        self
    }
}

impl BlockSlice {
    /// Whether this is a paragraph or original-table-row tail that began in an
    /// earlier column or page.
    pub fn is_continuation(&self) -> bool {
        self.source_start > 0
            || self.first_line > 0
            || self.table_rows.as_ref().is_some_and(|rows| rows.start > 0)
            || self
                .table_pieces
                .as_ref()
                .is_some_and(|pieces| pieces.first().is_some_and(|piece| !piece.first))
    }
}

/// One page's worth of placed block slices, in document order.
///
/// Forward/inverse queries consume each slice's resolved physical spacing;
/// they do not reconstruct a second inter-block gap policy.
#[derive(Clone)]
pub struct PageAssignment {
    /// The slices placed on this page, in document order (column-major fill:
    /// column 0 top-to-bottom, then column 1, …).
    pub slices: Vec<BlockSlice>,
    // Private builders attach this before any successful public publication.
    geometry: Option<PageRegionGeometry>,
    notes: Vec<DocNoteFragment>,
    section: Option<BlockId>,
    automatic_padding: bool,
    frames: Vec<page_regions::FrameInterval>,
    prepared_layouts: Vec<(BlockId, u32, usize, usize, std::rc::Rc<BlockLayout>)>,
    table_progress: TablePageProgress,
}

impl std::fmt::Debug for PageAssignment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageAssignment")
            .field("slices", &self.slices)
            .field("geometry", &self.geometry)
            .field("table_progress", &self.table_progress)
            .field("prepared_layouts", &self.prepared_layouts.len())
            .finish()
    }
}

impl PageAssignment {
    fn new(slices: Vec<BlockSlice>, _block_gap: f32, table_progress: TablePageProgress) -> Self {
        Self {
            slices,
            notes: Vec::new(),
            geometry: None,
            section: None,
            automatic_padding: false,
            frames: Vec::new(),
            table_progress,
            prepared_layouts: Vec::new(),
        }
    }

    /// Accepted native footnote/endnote windows on this physical paper.
    pub fn notes(&self) -> &[DocNoteFragment] {
        &self.notes
    }

    /// Actual width-qualified native shape for this assigned source window.
    /// None uses the existing original index entry. This is an immutable output
    /// of the same page preparation, never a second model or layout engine.
    pub fn prepared_layout(&self, slice: &BlockSlice) -> Option<&BlockLayout> {
        self.prepared_layouts
            .iter()
            .find(|(block, column, line, source, _)| {
                *block == slice.block
                    && *column == slice.column
                    && *line == slice.first_line
                    && *source == slice.source_start
            })
            .map(|(_, _, _, _, layout)| layout.as_ref())
    }

    /// Shared immutable shape receipt for a page consumer which must outlive
    /// a borrow of this assignment. It owns no model or preparation callback.
    pub fn prepared_layout_shared(&self, slice: &BlockSlice) -> Option<&std::rc::Rc<BlockLayout>> {
        self.prepared_layouts
            .iter()
            .find(|(block, column, line, source, _)| {
                *block == slice.block
                    && *column == slice.column
                    && *line == slice.first_line
                    && *source == slice.source_start
            })
            .map(|(_, _, _, _, layout)| layout)
    }
    /// The first block placed on this page, or `None` for an empty page.
    pub fn first_block(&self) -> Option<BlockId> {
        self.slices.first().map(|s| s.block)
    }

    /// The last block placed on this page, or `None` for an empty page.
    pub fn last_block(&self) -> Option<BlockId> {
        self.slices.last().map(|s| s.block)
    }

    /// Whether any slice of `block` is on this page.
    pub fn contains_block(&self, block: BlockId) -> bool {
        self.slices.iter().any(|s| s.block == block)
    }

    /// The column `block` sits in on this page, or `None` if absent.
    pub fn column_for_block(&self, block: BlockId) -> Option<u32> {
        self.slices
            .iter()
            .find(|s| s.block == block)
            .map(|s| s.column)
    }

    /// The slice for `block` on this page, if present.
    pub fn slice_for_block(&self, block: BlockId) -> Option<&BlockSlice> {
        self.slices.iter().find(|s| s.block == block)
    }

    /// The single accounting loop for forward/inverse queries and painting.
    /// Only the prepared physical leading/trailing receipts charge spacing.
    fn column_walk(
        &self,
        col: Option<u32>,
    ) -> impl Iterator<Item = (usize, &BlockSlice, f32)> + '_ {
        let mut offsets = std::collections::BTreeMap::<(usize, u32), f32>::new();
        self.slices
            .iter()
            .enumerate()
            .filter(move |(_, slice)| col.is_none_or(|col| slice.column == col))
            .map(move |(i, slice)| {
                let frame = self
                    .frames
                    .iter()
                    .position(|frame| i >= frame.start && i < frame.end)
                    .unwrap_or(0);
                let y = offsets.entry((frame, slice.column)).or_default();
                let top = finite_add(*y, slice.leading);
                *y = finite_add(finite_add(top, slice.height), slice.trailing);
                (i, slice, top)
            })
    }

    /// Source-ordered immutable fragments; each section frame has its own
    /// column origin and spacing accumulator on shared physical paper.
    pub fn placed_slices(&self) -> impl Iterator<Item = (&BlockSlice, f32)> + '_ {
        self.column_walk(None).map(|(_, slice, top)| (slice, top))
    }
    /// Original slices assigned to a column, retaining section frame order.
    pub fn slices_in_column(&self, col: u32) -> impl Iterator<Item = &BlockSlice> + '_ {
        self.column_walk(Some(col)).map(|(_, slice, _)| slice)
    }

    /// The native content origin of `block` in its column, including the
    /// preceding slices and their resolved physical spacing.
    ///
    /// `None` for an absent block — the honest answer (the `0.0` a present
    /// top-of-column slice reports is a real offset, so a sentinel `0.0` for
    /// "absent" was ambiguous; this is the P3 hardening).
    pub fn y_offset_for_block(&self, block: BlockId) -> Option<f32> {
        let target_col = self.column_for_block(block)?;
        self.column_walk(Some(target_col))
            .find(|(_, s, _)| s.block == block)
            .map(|(_, _, top)| top)
    }

    /// The INVERSE of [`Self::y_offset_for_block`]: the slice in `col` whose
    /// vertical extent covers `y`, as `(index-into-self.slices, that slice's
    /// top)`.
    ///
    /// A positive-height slice owns the half-open band `[top, top + height)`; a
    /// weightless (`height == 0`) slice owns the single point `{top}` (so an
    /// empty paragraph's slice is still addressable — the round-trip
    /// `slice_at_y(col, y_offset_for_block(b))` recovers `b`). A `y` in a
    /// gap interior (strictly between one slice's bottom and the next slice's
    /// top), before the column's first slice, or at/after its content bottom
    /// belongs to **no** slice and returns `None` — the gap band is charged to
    /// neither neighbour.
    ///
    /// The first matching slice in document order wins. Only under `block_gap
    /// == 0` can a weightless slice share its `top` with the following slice; it
    /// then resolves to the earlier (weightless) slice — an inherent ambiguity
    /// of zero-gap zero-height stacking that a real paged layout (positive gap)
    /// never hits.
    pub fn slice_at_y(&self, col: u32, y: f32) -> Option<(usize, f32)> {
        for (i, s, top) in self.column_walk(Some(col)) {
            let owns = if s.height > 0.0 {
                y >= top && y < top + s.height
            } else {
                y == top
            };
            if owns {
                return Some((i, top));
            }
        }
        None
    }

    /// The tallest column's consumed height, including resolved leading and
    /// retained terminal after, through the same `Self::column_walk`.
    pub fn total_height(&self) -> f32 {
        let Some(max_col) = self.slices.iter().map(|s| s.column).max() else {
            return 0.0;
        };
        (0..=max_col)
            .map(|col| {
                self.column_walk(Some(col))
                    .last()
                    .map(|(_, s, top)| finite_add(finite_add(top, s.height), s.trailing))
                    .unwrap_or(0.0)
            })
            .fold(0.0f32, f32::max)
    }
}

/// A weak receipt of the existing native paragraph shape, not another
/// generation or retained layout. Keeping its weak allocation identity alive
/// prevents pointer reuse from making a different shape look unchanged.
#[derive(Debug, Clone)]
struct ParagraphShapeIdentity(std::rc::Weak<LaidOutParagraph>);
impl PartialEq for ParagraphShapeIdentity {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Weak::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for ParagraphShapeIdentity {}

/// A per-block change fingerprint entry — the incremental cache's detector.
///
/// One tuple per layout entry, snapshotted each [`DocPageLayout::paginate`]: the
/// block's stable id, the layout version it shaped under, its row height
/// (bit-exact via [`f32::to_bits`], so a sub-epsilon height change still
/// registers), and a tag disambiguating a paragraph from a rule / embed / table /
/// break at the same position. A prefix diff of old vs new finds the first
/// changed position; a length change or reorder registers as a diff too.
#[derive(Debug, Clone, PartialEq)]
struct FingerprintEntry {
    block: BlockId,
    para_version: u64,
    height_bits: u32,
    kind_tag: u8,
    paragraph_shape: Option<ParagraphShapeIdentity>,
    // Exact row geometry: equal total height need not mean equal row breaks.
    table_geometry: Vec<u32>,
    table_shapes: Vec<ParagraphShapeIdentity>,
    transition: PreparedParagraphTransition,
    table_header_rows: u32,
    table_rule_bits: u32,
}

impl FingerprintEntry {
    fn of(entry: &BlockLayout) -> Self {
        Self {
            block: entry.id,
            para_version: entry.para_version,
            height_bits: entry.height.to_bits(),
            transition: entry.transition,
            kind_tag: kind_tag(&entry.kind),
            table_header_rows: entry.table_header_rows,
            table_rule_bits: entry.table_rule.to_bits(),
            paragraph_shape: match &entry.kind {
                BlockLayoutKind::Paragraph(shaped) => {
                    Some(ParagraphShapeIdentity(std::rc::Rc::downgrade(shaped)))
                }
                _ => None,
            },
            table_shapes: match &entry.kind {
                BlockLayoutKind::Table(rows) => rows
                    .iter()
                    .flat_map(|row| &row.cells)
                    .flat_map(|cell| &cell.paras)
                    .map(|para| ParagraphShapeIdentity(std::rc::Rc::downgrade(&para.shaped)))
                    .collect(),
                _ => Vec::new(),
            },
            table_geometry: match &entry.kind {
                BlockLayoutKind::Table(rows) => {
                    let mut bits = Vec::new();
                    for row in rows {
                        bits.extend([
                            row.top.to_bits(),
                            row.height.to_bits(),
                            row.cells.len() as u32,
                            u32::from(row.can_split),
                            row.minimum_height.to_bits(),
                        ]);
                        for cell in &row.cells {
                            if let Some(span) = cell.span {
                                bits.extend([
                                    1,
                                    span.anchor.row,
                                    span.anchor.col,
                                    span.rows,
                                    span.cols,
                                    u32::from(span.covered),
                                    span.x.to_bits(),
                                    span.width.to_bits(),
                                    span.height.to_bits(),
                                ]);
                            } else {
                                bits.push(0);
                            }
                            bits.extend([
                                cell.x.to_bits(),
                                cell.width.to_bits(),
                                cell.content_height.to_bits(),
                                cell.content_origin.to_bits(),
                                cell.paras.len() as u32,
                            ]);
                            for para in &cell.paras {
                                bits.extend([
                                    para.y.to_bits(),
                                    para.indent.to_bits(),
                                    para.transition
                                        .leading(ParagraphBoundary::Start, None)
                                        .to_bits(),
                                    para.transition
                                        .leading(ParagraphBoundary::SameFlow, None)
                                        .to_bits(),
                                    para.transition.terminal_after().to_bits(),
                                    para.shaped.line_count() as u32,
                                ]);
                                let p = para.transition.pagination();
                                bits.extend([
                                    u32::from(p.keep_with_next),
                                    u32::from(p.keep_together),
                                    u32::from(p.orphan_lines),
                                    u32::from(p.widow_lines),
                                    u32::from(p.page_break_before),
                                ]);
                                for line in 0..para.shaped.line_count() {
                                    let (top, height) = para.shaped.line_box(line);
                                    bits.extend([top.to_bits(), height.to_bits()]);
                                }
                            }
                        }
                    }
                    bits
                }
                _ => Vec::new(),
            },
        }
    }
}

/// The convergence-stop callback [`DocPageLayout::paginate`] threads into the
/// carve core: offered each freshly finalized page, answering the OLD page
/// index it matches (splice point) or `None` to keep carving.
type ConvergenceStop<'a> = &'a dyn Fn(usize, &PageAssignment) -> Option<usize>;

/// A per-page carve checkpoint: where a page begins.
///
/// A page start is a natural restart point — a fresh page opens at column 0 with
/// the full content height, so re-running the carve from here reproduces the tail
/// exactly (the one global dependency, the leading-empty-page rule, touches page
/// 0 alone and is threaded as `had_prior_pages`). Block/line/row ordinals come
/// from the first slice. A midrow start additionally reads that page's complete
/// private independent-cell/minimum cursor recorded before its first piece.
#[derive(Debug, Clone)]
struct PageStart {
    /// Absolute index into the layout entries of the block whose slice opens the
    /// page. A placeholder `0` for an empty page — an empty page carries no slice
    /// and so is never a restart target, so the value is inert.
    block_pos: usize,
    /// First visual line of that block placed on the page — non-zero only when a
    /// paragraph split across the PAGE boundary and the page opens on its tail.
    first_line: usize,
    /// Original row when a table tail opens this page.
    first_row: usize,
    table: Option<TableProgress>,
}

/// A tag distinguishing the block kinds a fingerprint must not confuse (a
/// paragraph edited into a rule at the same position, etc.).
fn kind_tag(kind: &BlockLayoutKind) -> u8 {
    match kind {
        BlockLayoutKind::Paragraph(_) => 0,
        BlockLayoutKind::Rule => 1,
        BlockLayoutKind::Embed => 2,
        BlockLayoutKind::Table(_) => 3,
        BlockLayoutKind::PageBreak => 4,
        BlockLayoutKind::ColumnBreak => 5,
    }
}

/// The first index where two fingerprints differ; `min(len)` when one is a
/// prefix of the other (a pure append or truncate), and `len` for equal vectors.
fn prefix_diff(old: &[FingerprintEntry], new: &[FingerprintEntry]) -> usize {
    let n = old.len().min(new.len());
    for i in 0..n {
        if old[i] != new[i] {
            return i;
        }
    }
    n
}

/// Data-only identity of an accepted native preparation. Reflow, changed field
/// reservations or invalidation replace it through the existing preparation
/// owner. It retains no layout, source, callbacks or global lookup registry.
#[derive(Clone, Debug)]
pub struct DocPreparationToken(std::sync::Arc<()>);
impl PartialEq for DocPreparationToken {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for DocPreparationToken {}
openapp_geo::reflexive_eq!(DocPreparationToken);
/// The canonical incremental native paginator and accepted page preparation.
/// Its assignments supply physical fragments to document views and immutable
/// export. Pair it with the matching [`crate::DocLayoutIndex`]; source edits,
/// font and resource changes must prepare fresh assignments before querying
/// physical occurrences or printed counters.
///
/// The pagination engine: carve a [`DocLayoutIndex`] into pages.
///
/// [`Self::paginate`] repaginates incrementally when a long-lived engine sees a
/// lightly-edited document — see the module docs' *Incremental repagination*
/// section. Both the scratch and incremental paths route through the one private
/// carve core (`Self::carve_with_stop`), so there is no duplicated placement logic.
#[derive(Debug, Clone)]
pub struct DocPageLayout {
    preparation_token: DocPreparationToken,
    pages: Vec<PageAssignment>,
    /// The per-entry fingerprint the current pages were carved under (K3).
    fingerprint: Vec<FingerprintEntry>,
    setup: PageSetup,
    block_gap: f32,
    column_width: f32,
    /// Whether a prior paginate populated the cache. A fresh engine keys every
    /// input as changed, so its first call is always a full scratch carve.
    cached: bool,
    region_key: Option<RegionGeometryKey>,
    preparation_error: Option<crate::doc_layout::DocPreparationError>,
    prepared_generation: u64,
    // SAME accepted page preparation owns the immutable native field receipt.
    // Its source IDs and glyphs are original-derived; no second page plan.
    field_frame: Option<std::rc::Rc<crate::doc_layout::fields::PreparedFieldFrame>>,
}

impl Default for DocPageLayout {
    fn default() -> Self {
        Self::new()
    }
}

impl DocPageLayout {
    /// A fresh, un-paginated engine (no pages until the first
    /// [`Self::paginate`]).
    pub fn new() -> Self {
        Self {
            preparation_token: DocPreparationToken(std::sync::Arc::new(())),
            pages: Vec::new(),
            fingerprint: Vec::new(),
            setup: PageSetup::default(),
            block_gap: 0.0,
            column_width: PageSetup::default().column_width(),
            cached: false,
            region_key: None,
            preparation_error: None,
            prepared_generation: 0,
            field_frame: None,
        }
    }

    /// Current data-only preparation identity. Receipts still require current
    /// source/resource admission; equality alone does not prepare geometry.
    pub fn preparation_token(&self) -> DocPreparationToken {
        self.preparation_token.clone()
    }
    /// Carve `index` into pages under `setup`.
    ///
    /// A long-lived engine repaginates INCREMENTALLY: a changed page setup or
    /// block gap re-carves fully (their arithmetic touches every page); otherwise
    /// the per-block fingerprint is prefix-diffed and only the pages from the
    /// affected checkpoint onward are re-run (see the module docs). The result is
    /// identical to a scratch carve — the equivalence property test pins it.
    ///
    /// The inter-block gap is sourced from the index itself
    /// ([`DocLayoutIndex::block_gap`]) — the value it stacked its blocks with —
    /// and is counted between consecutive slices of the SAME column. It is NOT a
    /// parameter: an earlier signature took one, and a caller passing a gap the
    /// index did not carry silently carved page geometry the measured index
    /// never had *and* defeated the incremental fast path (the fingerprint
    /// mismatched every call). Sourcing it here makes the two agree by
    /// construction. An index whose gap is `0.0` reproduces the gap-blind
    /// arithmetic exactly.
    pub fn paginate(&mut self, index: &DocLayoutIndex, setup: PageSetup) {
        let _ = self.try_paginate(index, setup);
    }

    fn paginate_body(
        &mut self,
        index: &DocLayoutIndex,
        setup: PageSetup,
    ) -> Result<bool, PageRegionLayoutError> {
        let block_gap = index.block_gap();
        let entries = index.entries();
        let new_fp: Vec<FingerprintEntry> = entries.iter().map(FingerprintEntry::of).collect();

        // (1) A geometry change (page setup or inter-block gap), or a cold cache,
        // invalidates every page's fill arithmetic — full scratch.
        if !self.cached
            || setup != self.setup
            || block_gap != self.block_gap
            || !index.page_regions().notes.is_empty()
        {
            self.carve_full(entries, index.page_regions(), setup, block_gap, new_fp)?;
            return Ok(true);
        }

        // (2) Prefix-diff the fingerprint. Identical => keep every page, no work.
        let mut d = prefix_diff(&self.fingerprint, &new_fp);
        if d == self.fingerprint.len() && d == new_fp.len() {
            return Ok(false);
        }

        // (3) Restart page r = the page holding the last slice of any block
        // BEFORE d (not d's own page — a shrunken d can slide back onto the
        // previous page, whose close depended on d's old size). None => the diff
        // is at or before the first placed block, so nothing can be kept.
        // A changed follower can move an earlier keep chain. Rewind through
        // BOTH histories, including a link that this edit removed.
        while d > 0
            && (self
                .fingerprint
                .get(d - 1)
                .is_some_and(|e| e.transition.pagination().keep_with_next)
                || new_fp
                    .get(d - 1)
                    .is_some_and(|e| e.transition.pagination().keep_with_next))
        {
            d -= 1;
        }
        match self.restart_page(d) {
            Some(r) => {
                // (4) Keep pages[..r]; re-run the shared carve core from the
                // checkpoint. r > 0 => pages already exist, so the carve uses the
                // pages-nonempty leading-break semantics that match scratch.
                //
                // **Tail CONVERGENCE (perf: mid-document keystroke).** Without a
                // stop, the tail re-carves from the restart page to the END of
                // the document — O(remaining pages) per keystroke, ~half the
                // book for a mid-document edit. But a page boundary is a
                // MEMORYLESS checkpoint (the K3 premise): the carve state after
                // finalizing a page is fully determined by that page's own
                // content plus its complete private row progress (fresh column
                // stack; independent cell/minimum continuation is retained). So the moment a freshly-carved
                // page comes out IDENTICAL to an old page whose blocks — and
                // every block after them — are fingerprint-UNCHANGED, the rest
                // of the re-carve would reproduce the old pages verbatim, and
                // the carve stops there; `paginate` splices the old tail back.
                // The incremental-equals-scratch property test pins the
                // equivalence.
                //
                // The candidate index: old page q (≥ r, non-empty) keyed by its
                // opening `(BlockId, first_line, first_row)` — block ids are stable across
                // the edit, so no position shift is needed. The suffix gate
                // (`tail_start_new`) admits a match only when the page's opening
                // block sits inside the common fingerprint SUFFIX (everything it
                // and its followers place is unchanged).
                let common_suffix = common_suffix_len(&self.fingerprint, &new_fp);
                let tail_start_new = new_fp.len() - common_suffix;
                let mut old_by_start: HashMap<
                    (BlockId, usize, Option<usize>, Option<TableProgress>),
                    usize,
                > = HashMap::new();
                for (q, page) in self.pages.iter().enumerate().skip(r) {
                    if let Some(first) = page.slices.first() {
                        old_by_start
                            .entry((
                                first.block,
                                first.first_line,
                                first.table_rows.as_ref().map(|rows| rows.start),
                                page.table_progress
                                    .before
                                    .as_ref()
                                    .map(|(_, progress)| progress.clone()),
                            ))
                            .or_insert(q);
                    }
                }
                let new_pos_of: HashMap<BlockId, usize> = new_fp
                    .iter()
                    .enumerate()
                    .map(|(i, f)| (f.block, i))
                    .collect();
                let old_pages = &self.pages;
                let stop = |physical_page: usize, page: &PageAssignment| -> Option<usize> {
                    let first = page.slices.first()?;
                    let q = *old_by_start.get(&(
                        first.block,
                        first.first_line,
                        first.table_rows.as_ref().map(|rows| rows.start),
                        page.table_progress
                            .before
                            .as_ref()
                            .map(|(_, progress)| progress.clone()),
                    ))?;
                    let first_pos = *new_pos_of.get(&first.block)?;
                    // A reused tail keeps exact physical page ownership. This
                    // conservative gate also preserves first/parity variants.
                    if q != physical_page || first_pos < tail_start_new {
                        return None;
                    }
                    pages_equal(page, &old_pages[q]).then_some(q)
                };
                let seed = Self::page_start_of(&self.pages[r], entries);
                let (tail, converged) = Self::carve_with_stop(
                    entries,
                    &setup.clone(),
                    CarveGeometry::native(index.page_regions(), setup, r),
                    block_gap,
                    seed.block_pos,
                    seed.first_line,
                    seed.first_row,
                    seed.table,
                    r > 0,
                    Some(&stop),
                )?;
                match converged {
                    Some(q) => {
                        // Splice: kept prefix + re-carved bridge (whose LAST
                        // page equals old page q) + the old tail AFTER q.
                        let saved_tail = self.pages.split_off(q + 1);
                        self.pages.truncate(r);
                        self.pages.extend(tail);
                        self.pages.extend(saved_tail);
                    }
                    None => {
                        self.pages.truncate(r);
                        self.pages.extend(tail);
                    }
                }
                self.fingerprint = new_fp;
                // setup / block_gap / column_width are unchanged on this path.
            }
            None => self.carve_full(entries, index.page_regions(), setup, block_gap, new_fp)?,
        }
        Ok(true)
    }

    /// Re-carve the whole document from scratch, refreshing every cache field.
    fn carve_full(
        &mut self,
        entries: &[BlockLayout],
        regions: &crate::doc_layout::RegionPreparation,
        setup: PageSetup,
        block_gap: f32,
        new_fp: Vec<FingerprintEntry>,
    ) -> Result<(), PageRegionLayoutError> {
        self.setup = setup.clone();
        self.block_gap = block_gap;
        self.column_width = setup.column_width();
        self.pages = Self::carve_with_stop(
            entries,
            &setup,
            CarveGeometry::native(regions, setup.clone(), 0),
            block_gap,
            0,
            0,
            0,
            None,
            false,
            None,
        )?
        .0;
        self.fingerprint = new_fp;
        self.cached = true;
        Ok(())
    }

    /// The restart page for a fingerprint diff at position `d`: the highest page
    /// index whose slices reference any block at a position `< d` (in the OLD
    /// layout). `None` when no placed block precedes `d`.
    fn restart_page(&self, d: usize) -> Option<usize> {
        let ids: HashSet<BlockId> = self.fingerprint[..d].iter().map(|f| f.block).collect();
        if ids.is_empty() {
            return None;
        }
        let mut r = None;
        for (p, page) in self.pages.iter().enumerate() {
            if page.slices.iter().any(|s| ids.contains(&s.block)) {
                r = Some(p);
            }
        }
        r
    }

    /// Derive the entry position from the existing immutable page receipt.
    /// Full independent midrow state is stored once on that page, never guessed
    /// from its public row ordinal or repeated header view.
    fn page_start_of(page: &PageAssignment, entries: &[BlockLayout]) -> PageStart {
        let first = page.slices.first();
        PageStart {
            block_pos: first
                .and_then(|slice| entries.iter().position(|entry| entry.id == slice.block))
                .unwrap_or(0),
            first_line: first.map_or(0, |slice| slice.first_line),
            first_row: first
                .and_then(|slice| slice.table_rows.as_ref())
                .map_or(0, |rows| rows.start),
            table: page
                .table_progress
                .before
                .as_ref()
                .map(|(_, progress)| progress.clone()),
        }
    }

    /// Current accepted pages, or none after a typed preparation failure.
    pub fn pages(&self) -> &[PageAssignment] {
        &self.pages
    }

    /// Echo of the [`PageSetup`] the current pages were carved under.
    pub fn setup(&self) -> PageSetup {
        self.setup.clone()
    }

    /// Echo of the per-column wrap width ([`PageSetup::column_width`]) — the
    /// seam P3 feeds back into relayout so paragraphs wrap at column width.
    pub fn column_width(&self) -> f32 {
        self.column_width
    }

    /// The page index carrying (any part of) `block`, or `None` if absent.
    pub fn page_for_block(&self, block: BlockId) -> Option<usize> {
        self.pages.iter().position(|p| p.contains_block(block))
    }

    /// Every fragment of `block` across all pages, as `(page_index, &slice)` in
    /// document order — the substrate for a cross-page block rectangle.
    ///
    /// A paragraph split across a page (or column) boundary yields one entry per
    /// fragment, first-line-ascending. Tables yield original-row fragments in
    /// ascending row order; an atomic block (rule / embed) or
    /// a weightless empty paragraph yields exactly one entry. Empty for an
    /// absent block.
    pub fn slices_for_block(&self, block: BlockId) -> Vec<(usize, &BlockSlice)> {
        self.pages
            .iter()
            .enumerate()
            .flat_map(|(p, page)| {
                page.slices
                    .iter()
                    .filter(move |s| s.block == block)
                    .map(move |s| (p, s))
            })
            .collect()
    }

    /// The page index carrying visual line `line` of `block`, or `None` if no
    /// slice covers it.
    ///
    /// A `line_count == 0` slice has no line structure — an atomic block
    /// (rule / embed), a table fragment or a weightless empty paragraph. Such a slice
    /// answers **line 0** with its first page (the block-level position) and
    /// every other line with `None`; an absent block is `None` for all lines.
    /// (Previously the `first_line .. first_line + line_count` half-open test
    /// was empty for `line_count == 0`, so an atomic/weightless block matched no
    /// line at all — the P3 fix.)
    pub fn page_for_block_line(&self, block: BlockId, line: usize) -> Option<usize> {
        self.pages.iter().position(|p| {
            p.slices.iter().any(|s| {
                s.block == block
                    && if s.line_count == 0 {
                        line == 0
                    } else {
                        line >= s.first_line && line < s.first_line + s.line_count
                    }
            })
        })
    }

    /// The pure carve core: assign `entries[start_pos..]` to pages under `setup`
    /// / `block_gap`, beginning a fresh page whose first block is placed from
    /// visual line `start_first_line` (non-zero only for a page-boundary
    /// paragraph continuation), or table row `start_first_row`.
    ///
    /// `had_prior_pages` reports whether pages already exist before this carve
    /// (the incremental tail keeps `pages[..r]`): it disables the leading-empty-
    /// page rule and the final empty-page guarantee, both of which are page-0-only
    /// global effects. A scratch carve passes `start_pos = 0`, `start_first_line
    /// = 0`, `had_prior_pages = false`.
    ///
    /// Kept a free-standing function over the entry slice (rather than reaching
    /// into `self`) so the incremental path can seed it from a page checkpoint —
    /// the page starts are natural checkpoints (fresh page, column 0, full
    /// height).
    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    fn carve(
        entries: &[BlockLayout],
        setup: &PageSetup,
        content_height: f32,
        block_gap: f32,
        start_pos: usize,
        start_first_line: usize,
        start_first_row: usize,
        had_prior_pages: bool,
    ) -> Vec<PageAssignment> {
        Self::carve_with_stop(
            entries,
            setup,
            CarveGeometry::fixed(content_height),
            block_gap,
            start_pos,
            start_first_line,
            start_first_row,
            None,
            had_prior_pages,
            None,
        )
        .expect("valid private scratch fixture")
        .0
    }

    /// [`Self::carve_with_stop`] with an optional CONVERGENCE stop for the incremental
    /// tail (see `paginate`): after each freshly FINALIZED page, `stop` may
    /// identify it as identical to an old page `q` whose followers are all
    /// unchanged — the carve then returns early with `Some(q)` and the pages
    /// carved so far (the matched page last; any partially-carved successor is
    /// discarded — the old pages after `q` ARE what it would have become).
    /// `None` (or no hit) carves to the end exactly as before.
    #[allow(clippy::too_many_arguments)]
    fn carve_with_stop(
        entries: &[BlockLayout],
        setup: &PageSetup,
        mut geometry: CarveGeometry<'_>,
        block_gap: f32,
        start_pos: usize,
        start_first_line: usize,
        start_first_row: usize,
        start_table: Option<TableProgress>,
        had_prior_pages: bool,
        stop: Option<ConvergenceStop<'_>>,
    ) -> Result<(Vec<PageAssignment>, Option<usize>), PageRegionLayoutError> {
        geometry.block_gap = block_gap;
        let mut col_count = setup.effective_column_count();

        let mut pages: Vec<PageAssignment> = Vec::new();
        let mut table_progress = TablePageProgress::default();
        let mut slices: Vec<BlockSlice> = Vec::new();
        let mut column_remaining = 0.0;
        let mut current_column: u32 = 0;
        // Convergence bookkeeping: pages[..checked] have been offered to
        // `stop` (a single block placement — a long split paragraph — can
        // finalize several pages at once, so this trails `pages.len()`).
        let mut checked = 0usize;
        let mut boundary = if start_first_line > 0 || start_first_row > 0 {
            ParagraphBoundary::Soft
        } else if start_pos == 0 {
            ParagraphBoundary::Start
        } else if matches!(
            entries[start_pos - 1].kind,
            BlockLayoutKind::PageBreak | BlockLayoutKind::ColumnBreak
        ) {
            ParagraphBoundary::Hard
        } else {
            ParagraphBoundary::Soft
        };

        let mut keep_capacity = None;
        let mut keep_requirements = Vec::new();
        for (i, entry) in entries.iter().enumerate().skip(start_pos) {
            if let Some(stop) = stop {
                while checked < pages.len() {
                    if let Some(q) = stop(geometry.physical_page(checked), &pages[checked]) {
                        pages.truncate(checked + 1);
                        return Ok((pages, Some(q)));
                    }
                    checked += 1;
                }
            }
            if let Some((section, kind)) = geometry.section_at(entry.id) {
                use crate::DocSectionBreak as Break;
                geometry.flush_notes(
                    true,
                    &mut slices,
                    &mut table_progress,
                    &mut pages,
                    block_gap,
                )?;
                let mut shared = false;
                if (!slices.is_empty() || geometry.has_note_content()) && kind == Break::Continuous
                {
                    let top = geometry.used_bottom(&slices);
                    // An exhausted interval advances before publishing the new
                    // section; zero-height frames never request an empty loop.
                    let bottom = geometry.current_bottom(pages.len())?;
                    if top < bottom && geometry.section_fits_shared_paper(section, top) {
                        geometry.begin_interval(section, pages.len(), slices.len(), Some(top))?;
                        current_column = 0;
                        shared = true;
                    }
                } else if !slices.is_empty() && kind == Break::NextColumn {
                    let next = current_column.saturating_add(1);
                    let occupied = geometry.current_column_right(current_column, pages.len())?;
                    if geometry
                        .section_column_left(section, next)
                        .is_some_and(|left| left >= occupied)
                    {
                        geometry.begin_interval(section, pages.len(), slices.len(), None)?;
                        current_column = next;
                        shared = true;
                    }
                }
                if !shared {
                    if !slices.is_empty() || geometry.has_note_content() {
                        geometry.finish(
                            PageAssignment::new(
                                std::mem::take(&mut slices),
                                block_gap,
                                std::mem::take(&mut table_progress),
                            ),
                            &mut pages,
                        )?;
                    }
                    current_column = 0;
                    geometry.activate_section(section, pages.len());
                    let parity = match kind {
                        Break::OddPage => Some(0),
                        Break::EvenPage => Some(1),
                        _ => None,
                    };
                    if parity
                        .is_some_and(|parity| geometry.physical_page(pages.len()) % 2 != parity)
                    {
                        geometry.first_content_after_blank(pages.len());
                        geometry.finish_padding(
                            PageAssignment::new(
                                Vec::new(),
                                block_gap,
                                TablePageProgress::default(),
                            ),
                            &mut pages,
                        )?;
                        geometry.activate_section(section, pages.len());
                    }
                }
                col_count = geometry.column_count(col_count);
                column_remaining = geometry.height(pages.len())?;
                boundary = ParagraphBoundary::Hard;
                keep_capacity = None;
            }
            // Breaks do not prepare a successor which might never be used.
            // Every actual content destination reads this physical page.
            if !matches!(
                entry.kind,
                BlockLayoutKind::PageBreak | BlockLayoutKind::ColumnBreak
            ) && !column_has_content(&slices, current_column)
            {
                column_remaining = geometry.height(pages.len())?;
            }
            match &entry.kind {
                BlockLayoutKind::PageBreak => {
                    // Finalize a non-empty page; a leading break (nothing placed
                    // yet, no pages, and not a seeded tail) pushes exactly ONE
                    // empty page; consecutive breaks collapse.
                    if !slices.is_empty() {
                        geometry.finish(
                            PageAssignment::new(
                                std::mem::take(&mut slices),
                                block_gap,
                                std::mem::take(&mut table_progress),
                            ),
                            &mut pages,
                        )?;
                    } else if pages.is_empty() && !had_prior_pages {
                        geometry.finish(
                            PageAssignment::new(
                                Vec::new(),
                                block_gap,
                                TablePageProgress::default(),
                            ),
                            &mut pages,
                        )?;
                    }
                    current_column = 0;
                    column_remaining = 0.0;
                    boundary = ParagraphBoundary::Hard;
                }
                BlockLayoutKind::ColumnBreak => {
                    // No-op at a fresh page head (col 0, nothing placed);
                    // otherwise advance a column (finalizing the page from the
                    // last column).
                    if !slices.is_empty() || current_column > 0 {
                        advance_column(
                            &mut current_column,
                            &mut column_remaining,
                            &mut geometry,
                            col_count,
                            &mut slices,
                            &mut pages,
                            block_gap,
                            &mut table_progress,
                        )?;
                    }
                    boundary = ParagraphBoundary::Hard;
                }
                BlockLayoutKind::Paragraph(_) => {
                    // Only the very first block of a seeded tail resumes at
                    // `start_first_line`; every other paragraph starts at line 0.
                    let start_line = if i == start_pos { start_first_line } else { 0 };
                    if start_line == 0 && entry.transition.pagination().page_break_before {
                        if !slices.is_empty() {
                            geometry.finish(
                                PageAssignment::new(
                                    std::mem::take(&mut slices),
                                    block_gap,
                                    std::mem::take(&mut table_progress),
                                ),
                                &mut pages,
                            )?;
                        }
                        current_column = 0;
                        column_remaining = 0.0;
                        boundary = ParagraphBoundary::Hard;
                    }
                    let capacity = geometry.height(pages.len())?;
                    if keep_capacity != Some(capacity.to_bits()) {
                        keep_requirements =
                            paragraph_keep_requirements(entries, capacity, block_gap);
                        keep_capacity = Some(capacity.to_bits());
                    }
                    place_paragraph(
                        entry,
                        boundary,
                        &mut geometry,
                        col_count,
                        block_gap,
                        start_line,
                        keep_requirements.get(i + 1).copied().unwrap_or(0.0),
                        &mut current_column,
                        &mut column_remaining,
                        &mut slices,
                        &mut pages,
                        &mut table_progress,
                    )?;
                }
                BlockLayoutKind::Table(rows) => {
                    let first_row = if i == start_pos { start_first_row } else { 0 };
                    place_table(
                        entry,
                        rows,
                        boundary,
                        &mut geometry,
                        col_count,
                        block_gap,
                        first_row,
                        if i == start_pos {
                            start_table.clone()
                        } else {
                            None
                        },
                        &mut current_column,
                        &mut column_remaining,
                        &mut slices,
                        &mut pages,
                        &mut table_progress,
                    )?;
                }
                BlockLayoutKind::Rule | BlockLayoutKind::Embed => {
                    // Atomic block: if it does not fit AND the column has content,
                    // advance first; then place it (an oversized block overflows
                    // an empty column — v1: no atomic split).
                    let mut prepared = if matches!(entry.kind, BlockLayoutKind::Embed) {
                        geometry.flow_source(
                            entry.id,
                            &crate::doc_layout::NativeFlowWindow::Paragraph(0),
                            current_column,
                            pages.len(),
                        )?
                    } else {
                        None
                    };
                    let mut block_height = prepared.as_deref().map_or(entry.height, |e| e.height);
                    let content_height = geometry.height(pages.len())?;
                    let transition = entry.transition.with_block_gap(block_gap);
                    let gap = transition.leading(
                        boundary,
                        Some(FirstLineSlot {
                            capacity: content_height,
                            line_height: block_height,
                        }),
                    );
                    if block_height > column_remaining - gap
                        && column_has_content(&slices, current_column)
                    {
                        advance_column(
                            &mut current_column,
                            &mut column_remaining,
                            &mut geometry,
                            col_count,
                            &mut slices,
                            &mut pages,
                            block_gap,
                            &mut table_progress,
                        )?;
                    }
                    if matches!(entry.kind, BlockLayoutKind::Embed) {
                        prepared = geometry.flow_source(
                            entry.id,
                            &crate::doc_layout::NativeFlowWindow::Paragraph(0),
                            current_column,
                            pages.len(),
                        )?;
                        block_height = prepared.as_deref().map_or(entry.height, |e| e.height);
                    }
                    let content_height = geometry.height(pages.len())?;
                    if !column_has_content(&slices, current_column) {
                        column_remaining = content_height;
                    }
                    let gap = if column_has_content(&slices, current_column) {
                        gap
                    } else {
                        transition.leading(
                            if boundary == ParagraphBoundary::SameFlow {
                                ParagraphBoundary::Soft
                            } else {
                                boundary
                            },
                            Some(FirstLineSlot {
                                capacity: content_height,
                                line_height: block_height,
                            }),
                        )
                    };
                    slices.push(BlockSlice {
                        source_start: 0,
                        block: entry.id,
                        first_line: 0,
                        line_count: 0,
                        table_rows: None,
                        repeated_table_rows: None,
                        table_pieces: None,
                        height: block_height,
                        leading: gap,
                        trailing: 0.0,
                        column: current_column,
                    });
                    geometry.record_flow_layout(
                        slices.last().expect("atomic slice"),
                        prepared.as_ref(),
                    );
                    column_remaining -= finite_add(gap, block_height);
                }
            }
            if geometry.prefix_done(pages.len()) {
                return Ok((pages, None));
            }
            if !matches!(
                entry.kind,
                BlockLayoutKind::PageBreak | BlockLayoutKind::ColumnBreak
            ) {
                if entries.get(i + 1).is_none_or(|next| {
                    matches!(
                        next.kind,
                        BlockLayoutKind::PageBreak | BlockLayoutKind::ColumnBreak
                    )
                }) {
                    let outgoing = if entries.get(i + 1).is_some() {
                        ParagraphBoundary::Hard
                    } else {
                        ParagraphBoundary::SameFlow
                    };
                    let after = entry
                        .transition
                        .physical_trailing(outgoing, column_remaining);
                    if let Some(last) = slices
                        .last_mut()
                        .filter(|last| last.block == entry.id && last.column == current_column)
                    {
                        last.trailing = after;
                        column_remaining -= after;
                    }
                }
                boundary = ParagraphBoundary::SameFlow;
            }
        }

        // Finalize the last page only if non-empty (a trailing break leaves no
        // trailing empty page); guarantee at least one page overall — but only
        // for a scratch carve (a seeded tail's page-0 guarantee already holds in
        // the kept prefix, and an empty tail must contribute no page).
        geometry.flush_notes(
            false,
            &mut slices,
            &mut table_progress,
            &mut pages,
            block_gap,
        )?;
        if !slices.is_empty() || geometry.has_note_content() {
            geometry.finish(
                PageAssignment::new(slices, block_gap, table_progress),
                &mut pages,
            )?;
        }
        if pages.is_empty() && !had_prior_pages {
            geometry.finish(
                PageAssignment::new(Vec::new(), block_gap, TablePageProgress::default()),
                &mut pages,
            )?;
        }
        Ok((pages, None))
    }
}

/// Length of the longest common SUFFIX of two fingerprint sequences — the
/// count of trailing entries equal pairwise from the back. The convergence
/// anchor gate: a block position at or past `len - common_suffix_len` is
/// UNCHANGED (identity, version, height, kind) relative to its old
/// counterpart shifted by the length delta.
fn common_suffix_len(old: &[FingerprintEntry], new: &[FingerprintEntry]) -> usize {
    old.iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| a == b)
        .count()
}

/// Slice-for-slice page equality for the convergence stop: identical block
/// ids, line windows, columns, and heights (exact float compare — both sides
/// read the same stacked entry heights, and the suffix gate guarantees those
/// entries are bit-unchanged).
fn pages_equal(a: &PageAssignment, b: &PageAssignment) -> bool {
    a.table_progress == b.table_progress
        && a.slices.len() == b.slices.len()
        && a.slices.iter().zip(b.slices.iter()).all(|(x, y)| {
            x.block == y.block
                && x.first_line == y.first_line
                && x.line_count == y.line_count
                && x.table_rows == y.table_rows
                && x.repeated_table_rows == y.repeated_table_rows
                && x.table_pieces == y.table_pieces
                && x.column == y.column
                && x.height.to_bits() == y.height.to_bits()
                && x.leading.to_bits() == y.leading.to_bits()
                && x.trailing.to_bits() == y.trailing.to_bits()
        })
}

/// Whether the current page already has a slice in `col`.
fn column_has_content(slices: &[BlockSlice], col: u32) -> bool {
    slices.iter().any(|s| s.column == col)
}

/// Advance to the next column, or finalize the page (from the last column) and
/// start a fresh one at column 0.
#[allow(clippy::too_many_arguments)]
fn advance_column(
    current_column: &mut u32,
    column_remaining: &mut f32,
    geometry: &mut CarveGeometry<'_>,
    col_count: u32,
    slices: &mut Vec<BlockSlice>,
    pages: &mut Vec<PageAssignment>,
    block_gap: f32,
    table_progress: &mut TablePageProgress,
) -> Result<(), PageRegionLayoutError> {
    if *current_column + 1 < col_count {
        *current_column += 1;
    } else {
        geometry.finish(
            PageAssignment::new(
                std::mem::take(slices),
                block_gap,
                std::mem::take(table_progress),
            ),
            pages,
        )?;
        *current_column = 0;
    }
    *column_remaining = if *current_column == 0 {
        0.0
    } else {
        geometry.height(pages.len())?
    };
    Ok(())
}

/// Requirements are derived backwards from published native lines. A link
/// whose complete chain cannot fit relaxes before a predecessor uses it.
fn paragraph_keep_requirements(entries: &[BlockLayout], capacity: f32, gap: f32) -> Vec<f32> {
    let mut requirements = vec![0.0; entries.len()];
    for i in (0..entries.len()).rev() {
        // Only a predecessor's keep consumes this requirement. Ordinary
        // documents never pay a table-planning probe here.
        if i == 0 || !entries[i - 1].transition.pagination().keep_with_next {
            continue;
        }
        let entry = &entries[i];
        let policy = entry.transition.pagination();
        if policy.page_break_before {
            continue;
        }
        let minimum = match &entry.kind {
            BlockLayoutKind::PageBreak | BlockLayoutKind::ColumnBreak => continue,
            BlockLayoutKind::Paragraph(para) => {
                let count = para.line_count();
                let wanted = if policy.keep_together && para.height() <= capacity {
                    count
                } else {
                    usize::from(policy.orphan_lines.max(1)).min(count)
                };
                if wanted == 0 {
                    0.0
                } else {
                    let (top, height) = para.line_box(wanted - 1);
                    finite_add(top, height)
                }
            }
            BlockLayoutKind::Table(rows) => {
                // An authored break at the beginning of ANY parallel cell
                // wins over a preceding heading's keep, without moving that
                // heading onto an otherwise unnecessary intermediate page.
                if rows.first().is_some_and(|row| {
                    row.cells.iter().any(|cell| {
                        cell.paras
                            .first()
                            .is_some_and(|p| p.transition.pagination().page_break_before)
                    })
                }) {
                    continue;
                }
                // Ask the existing original-cell planner for the smallest
                // feasible first piece; never substitute the full tall row.
                rows.first()
                    .and_then(|row| {
                        let initial = table_pieces::RowProgress::new(0, row)?;
                        if !row.can_split {
                            return Some(finite_add(row.height, 2.0 * entry.table_rule));
                        }
                        let overhead = 2.0 * entry.table_rule + row.vertical_inset();
                        let fresh_inner = (capacity - overhead).max(0.0);
                        let mut low = 0.0;
                        let mut high = fresh_inner;
                        for _ in 0..24 {
                            let mid = (low + high) * 0.5;
                            match table_pieces::plan_row(
                                row,
                                &initial,
                                mid,
                                fresh_inner,
                                false,
                                0.0,
                            )? {
                                table_pieces::RowPlan::NeedsFreshColumn
                                | table_pieces::RowPlan::NeedsFreshPage => low = mid,
                                _ => high = mid,
                            }
                        }
                        Some(finite_add(high, overhead))
                    })
                    .unwrap_or(entry.height)
            }
            _ => entry.height,
        };
        let next = requirements.get(i + 1).copied().unwrap_or(0.0);
        let chain = finite_add(entry.height, next);
        let own = if policy.keep_with_next && next > 0.0 && chain <= capacity {
            chain
        } else {
            minimum
        };
        requirements[i] = finite_add(
            entry
                .transition
                .with_block_gap(gap)
                .leading(ParagraphBoundary::SameFlow, None),
            own,
        );
    }
    requirements
}

/// Original source progress; zero spacing and oversized lines still advance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParagraphFlowPhase {
    Before,
    Line(usize),
    After,
}

/// Place a paragraph — whole if it fits the current column, else split at line
/// boundaries. See the module docs for the split rule + the `+0.5` epsilon.
///
/// `start_line` is the first visual line to place: `0` for a head placement
/// (which takes the whole-paragraph fast path when it fits), non-zero for a
/// page-boundary continuation resumed on a fresh page (which goes straight to the
/// line loop, resuming at `start_line`). The incremental restart seeds the loop
/// at exactly the line a kept page ended on, so the tail reproduces scratch.
#[allow(clippy::too_many_arguments)]
fn place_paragraph(
    entry: &BlockLayout,
    mut boundary: ParagraphBoundary,
    geometry: &mut CarveGeometry<'_>,
    col_count: u32,
    block_gap: f32,
    start_line: usize,
    following_requirement: f32,
    current_column: &mut u32,
    column_remaining: &mut f32,
    slices: &mut Vec<BlockSlice>,
    pages: &mut Vec<PageAssignment>,
    table_progress: &mut TablePageProgress,
) -> Result<(), PageRegionLayoutError> {
    // Cumulative per-line bottoms (paragraph-local): cum[i] = line_box(i).top +
    // line_box(i).height. Mirrors the spec's `line_cum_heights`. The paragraph
    // height is the last cumulative bottom — used for the whole-fit check so it
    // stays consistent with the split arithmetic (both off the same line boxes,
    // not the index's stacked row height).
    let block = entry.id;
    let mut prepared_width = geometry.flow_width(*current_column, pages.len())?;
    let mut prepared = geometry.flow_paragraph(block, 0, *current_column, pages.len())?;
    let mut para = prepared
        .as_ref()
        .and_then(|entry| entry.shaped())
        .or_else(|| entry.shaped())
        .expect("paragraph entry")
        .clone();
    let mut line_count = para.line_count();
    let transition = entry.transition.with_block_gap(block_gap);
    let mut phase = if start_line > 0 {
        ParagraphFlowPhase::Line(start_line)
    } else {
        ParagraphFlowPhase::Before
    };
    if start_line > 0 {
        boundary = ParagraphBoundary::Soft;
    }
    let lead = |boundary, content_height, para: &LaidOutParagraph| {
        transition.leading(
            boundary,
            Some(FirstLineSlot {
                capacity: content_height,
                line_height: if para.line_count() == 0 {
                    0.0
                } else {
                    para.line_box(0).1
                },
            }),
        )
    };
    let mut cum: Vec<f32> = (0..line_count)
        .map(|i| {
            let (top, h) = para.line_box(i);
            finite_add(top, h)
        })
        .collect();
    let para_height = cum.last().copied().unwrap_or(0.0);
    let mut content_height = geometry.height(pages.len())?;
    if !column_has_content(slices, *current_column) {
        *column_remaining = content_height;
    }
    let policy = transition.pagination();
    let following = if policy.keep_with_next {
        following_requirement
    } else {
        0.0
    };
    macro_rules! reflow {
        ($byte:expr) => {
            let width = geometry.flow_width(*current_column, pages.len())?;
            // Equal destinations retain the original native paragraph and line
            // cursor, including full shaping/bidi context. Only a real width
            // change requests a source-position continuation.
            if width != prepared_width
                && let Some(next) =
                    geometry.flow_paragraph(block, $byte, *current_column, pages.len())?
            {
                prepared_width = width;
                para = next
                    .shaped()
                    .expect("native paragraph continuation")
                    .clone();
                prepared = Some(next);
                line_count = para.line_count();
                cum = (0..line_count)
                    .map(|line| {
                        let (top, height) = para.line_box(line);
                        finite_add(top, height)
                    })
                    .collect();
                phase = ParagraphFlowPhase::Line(para.source_window_first_line());
            }
        };
    }
    // Only feasible constraints move an intact paragraph. An oversized keep
    // chain relaxes its earliest unsatisfiable link instead of cycling pages.
    if start_line == 0 && line_count > 0 && column_has_content(slices, *current_column) {
        let required = finite_add(para_height, following);
        let feasible_keep = (policy.keep_together && para_height <= content_height)
            || (following > 0.0 && required <= content_height);
        let required = if following > 0.0 && required <= content_height {
            required
        } else {
            para_height
        };
        if feasible_keep
            && finite_add(lead(boundary, content_height, &para), required) > *column_remaining + 0.5
        {
            advance_column(
                current_column,
                column_remaining,
                geometry,
                col_count,
                slices,
                pages,
                block_gap,
                table_progress,
            )?;
            if geometry.prefix_done(pages.len()) {
                return Ok(());
            }
            reflow!(0);
            content_height = geometry.height(pages.len())?;
            if !column_has_content(slices, *current_column) {
                *column_remaining = content_height;
            }
            boundary = ParagraphBoundary::Soft;
        }
    }

    let para_height = cum.last().copied().unwrap_or(0.0);
    let kept_tail = usize::from(policy.widow_lines.max(1)).min(line_count);
    let tail_start = line_count - kept_tail;
    let tail_base = if tail_start == 0 {
        0.0
    } else {
        cum[tail_start - 1]
    };
    let tail_with_following_fits = para_height - tail_base + following <= content_height + 0.5;

    // A zero-line paragraph — post-G77 only the UNSHAPED placeholder (an
    // empty-but-shaped paragraph now counts its one line box and takes the
    // generic paths below with real height) — still owns a block identity
    // every consumer anchors to (caret rows, outline, `page_for_block`), so
    // it ALWAYS emits its weightless slice. The generic paths below cannot guarantee that: the whole-fit
    // check rejects it when the column's remaining height is below the gap
    // charge (most simply: negative, after a sanctioned oversized overflow)
    // and the line loop has zero lines to run — the block would silently
    // vanish from every page. Mirror the first-line-does-not-fit rule
    // instead: advance at most one column (a column that cannot take even a
    // weightless slice necessarily has content), then place.
    if line_count == 0 {
        let gap = lead(boundary, content_height, &para);
        if para_height > *column_remaining - gap && column_has_content(slices, *current_column) {
            advance_column(
                current_column,
                column_remaining,
                geometry,
                col_count,
                slices,
                pages,
                block_gap,
                table_progress,
            )?;
            if geometry.prefix_done(pages.len()) {
                return Ok(());
            }
            boundary = ParagraphBoundary::Soft;
        }
        let content_height = geometry.height(pages.len())?;
        if !column_has_content(slices, *current_column) {
            *column_remaining = content_height;
        }
        let gap = lead(boundary, content_height, &para);
        slices.push(BlockSlice {
            source_start: para.source_window_start(),
            block,
            first_line: 0,
            line_count: 0,
            table_rows: None,
            repeated_table_rows: None,
            table_pieces: None,
            height: para_height,
            leading: gap,
            trailing: 0.0,
            column: *current_column,
        });
        geometry.record_flow_layout(slices.last().expect("emitted paragraph"), prepared.as_ref());
        *column_remaining -= finite_add(gap, para_height);
        return Ok(());
    }

    // The whole-paragraph fast path is a HEAD-placement optimization only: a
    // continuation (start_line > 0) resumes in the line loop below, which places
    // as many remaining lines as fit (possibly all, in one continuation slice).
    if start_line == 0 && !geometry.note_references(block) {
        let gap = lead(boundary, content_height, &para);
        if para_height <= *column_remaining - gap
            && (following == 0.0
                || para_height + following <= *column_remaining - gap
                || !tail_with_following_fits)
        {
            // Whole paragraph fits in the current column.
            slices.push(BlockSlice {
                source_start: para.source_window_start(),
                block,
                first_line: 0,
                line_count,
                table_rows: None,
                repeated_table_rows: None,
                table_pieces: None,
                height: para_height,
                leading: gap,
                trailing: 0.0,
                column: *current_column,
            });
            geometry
                .record_flow_layout(slices.last().expect("emitted paragraph"), prepared.as_ref());
            *column_remaining -= finite_add(gap, para_height);
            return Ok(());
        }
    }

    // Line-level split.
    if phase == ParagraphFlowPhase::Before {
        phase = ParagraphFlowPhase::Line(0);
    }
    while let ParagraphFlowPhase::Line(first_line) = phase {
        let content_height = geometry.height(pages.len())?;
        if !column_has_content(slices, *current_column) {
            *column_remaining = content_height;
        }
        let base = if first_line > 0 {
            cum[first_line - 1]
        } else {
            0.0
        };
        let gap = lead(boundary, content_height, &para);
        let avail = *column_remaining - gap;

        // Largest prefix whose bottom fits `avail` (with the +0.5 epsilon).
        let mut lines_fit = 0usize;
        for &c in &cum[first_line..] {
            let line_bottom = c - base;
            if line_bottom > avail + 0.5 {
                break;
            }
            lines_fit += 1;
        }

        let fresh = !column_has_content(slices, *current_column);
        lines_fit = policy.split(line_count - first_line, lines_fit, fresh);
        // If the paragraph end fits but would strand its follower, reserve its
        // final native lines on the next destination when that pair can fit.
        if following > 0.0
            && first_line + lines_fit == line_count
            && cum[line_count - 1] - base + following > avail + 0.5
        {
            let tail = usize::from(policy.widow_lines.max(1)).min(line_count - first_line);
            let tail_start = line_count - tail;
            let tail_base = if tail_start == 0 {
                0.0
            } else {
                cum[tail_start - 1]
            };
            if cum[line_count - 1] - tail_base + following <= content_height + 0.5 {
                let head = tail_start - first_line;
                if head >= usize::from(policy.orphan_lines.max(1)) {
                    lines_fit = head;
                } else if !fresh {
                    lines_fit = 0;
                }
            }
        }
        let before_notes = geometry.height(pages.len())?;
        while lines_fit > 0 {
            let height = cum[first_line + lines_fit - 1] - base;
            if geometry.admit_note_lines(page_regions::NoteLineTrial {
                block,
                shape: &para,
                lines: first_line..first_line + lines_fit,
                column: *current_column,
                slices,
                leading: gap,
                height,
                page: pages.len(),
            })? {
                break;
            }
            let smaller = lines_fit - 1;
            lines_fit = if smaller == 0 {
                0
            } else {
                policy
                    .split(line_count - first_line, smaller, fresh)
                    .min(smaller)
            };
        }
        let note_delta = before_notes - geometry.height(pages.len())?;
        *column_remaining -= note_delta;
        if lines_fit == 0 {
            if column_has_content(slices, *current_column) || geometry.has_note_content() {
                // The column has content — advance and retry this prefix in the
                // fresh column.
                let resume = para.line_range(first_line).start;
                advance_column(
                    current_column,
                    column_remaining,
                    geometry,
                    col_count,
                    slices,
                    pages,
                    block_gap,
                    table_progress,
                )?;
                if geometry.prefix_done(pages.len()) {
                    return Ok(());
                }
                reflow!(resume);
                boundary = ParagraphBoundary::Soft;
                continue;
            }
            if geometry.note_references(block)
                && geometry.maximum_fresh_height(pages.len()) > content_height + 0.5
            {
                let resume = para.line_range(first_line).start;
                advance_column(
                    current_column,
                    column_remaining,
                    geometry,
                    col_count,
                    slices,
                    pages,
                    block_gap,
                    table_progress,
                )?;
                if geometry.prefix_done(pages.len()) {
                    return Ok(());
                }
                reflow!(resume);
                boundary = ParagraphBoundary::Soft;
                continue;
            }
            // Empty column but not even one line fits (an oversized single
            // line): force exactly one line — it overflows, but never a
            // zero-line slice and never an infinite loop.
            if geometry.note_references(block)
                && !geometry.admit_note_lines(page_regions::NoteLineTrial {
                    block,
                    shape: &para,
                    lines: first_line..first_line + 1,
                    column: *current_column,
                    slices,
                    leading: gap,
                    height: cum[first_line] - base,
                    page: pages.len(),
                })?
            {
                if let Some(note) = geometry
                    .notes
                    .as_ref()
                    .expect("reference note flow")
                    .ids_for_body_lines(block, &para, first_line, first_line + 1)
                    .first()
                {
                    return Err(DocNoteLayoutError::NoUsableSpace {
                        page: geometry.physical_page(pages.len()),
                        note: *note,
                    }
                    .into());
                }
                return Err(PageRegionLayoutError::NoUsableBody {
                    page: geometry.physical_page(pages.len()),
                });
            }
            lines_fit = 1;
        }

        let end_line = (first_line + lines_fit).min(line_count);
        let slice_height = cum[end_line - 1] - base;
        let content_height = geometry.height(pages.len())?;
        if !column_has_content(slices, *current_column) {
            *column_remaining = content_height;
        }
        let gap = lead(boundary, content_height, &para);
        slices.push(BlockSlice {
            source_start: para.source_window_start(),
            block,
            first_line,
            line_count: end_line - first_line,
            table_rows: None,
            repeated_table_rows: None,
            table_pieces: None,
            height: slice_height,
            leading: gap,
            trailing: 0.0,
            column: *current_column,
        });
        geometry.record_flow_layout(slices.last().expect("emitted paragraph"), prepared.as_ref());
        *column_remaining -= finite_add(gap, slice_height);
        phase = if end_line < line_count {
            ParagraphFlowPhase::Line(end_line)
        } else {
            ParagraphFlowPhase::After
        };

        if end_line < line_count {
            let resume = para.line_range(end_line - 1).end;
            // More lines remain — advance to the next column / page.
            advance_column(
                current_column,
                column_remaining,
                geometry,
                col_count,
                slices,
                pages,
                block_gap,
                table_progress,
            )?;
            if geometry.prefix_done(pages.len()) {
                return Ok(());
            }
            reflow!(resume);
            boundary = ParagraphBoundary::Soft;
        }
    }
    debug_assert_eq!(phase, ParagraphFlowPhase::After);
    Ok(())
}

#[cfg(test)]
mod f9a_cache_identity_tests;

#[cfg(test)]
mod f9c_progress_receipt_tests;

#[cfg(test)]
mod paragraph_pagination_tests;

#[cfg(all(test, feature = "skia"))]
#[path = "doc_page_layout/f9e_alignment_receipt_tests.rs"]
mod f9e_alignment_receipt_tests;

#[cfg(all(test, feature = "skia"))]
mod f9d_merged_progress_tests;

#[cfg(test)]
mod merged_paragraph_policy_checks;

mod cell_piece_projection;
mod cell_row_projection;
mod table_projection;
pub use cell_piece_projection::{
    native_caret_line, native_caret_line_in_window, CellParagraphProjection,
};
pub use cell_row_projection::{
    CellParagraphProjections, CellProjection, CellProjections, CellRowProjection,
    CellRowProjections,
};
pub use table_projection::{
    table_grid_bottom, table_sections_for_fragment, TableFragmentView, TableSection,
};

impl DocPageLayout {
    pub(crate) fn paginate_flow_sources(
        &mut self,
        entries: &[BlockLayout],
        regions: &crate::doc_layout::RegionPreparation,
        setup: PageSetup,
        block_gap: f32,
        sections: &[crate::doc_layout::PreparedSection],
        flow: &mut impl FnMut(
            BlockId,
            &crate::doc_layout::NativeFlowWindow,
            f32,
        ) -> Option<std::rc::Rc<BlockLayout>>,
    ) -> Result<(), PageRegionLayoutError> {
        self.field_frame = None;
        let geometry = CarveGeometry::native(regions, setup.clone(), 0)
            .with_sections(sections)
            .with_flow(flow);
        match Self::carve_with_stop(
            entries, &setup, geometry, block_gap, 0, 0, 0, None, false, None,
        ) {
            Ok((pages, _)) => {
                self.pages = pages;
                self.setup = setup;
                self.block_gap = block_gap;
                self.column_width = self.setup.column_width();
                self.fingerprint = entries.iter().map(FingerprintEntry::of).collect();
                // Unchanged accepted requests reuse the enclosing field/native
                // preparation key. A changed source starts at original bytes;
                // an old uniform visual-line checkpoint cannot seed new widths.
                self.cached = false;
                self.region_key = None;
                self.preparation_error = None;
                self.advance_prepared_generation();
                Ok(())
            }
            Err(error) => {
                self.refuse_current_preparation(Some(error.into()));
                Err(error)
            }
        }
    }
}

pub(crate) use table_pieces::prepare_current_cell_windows_reflow;
