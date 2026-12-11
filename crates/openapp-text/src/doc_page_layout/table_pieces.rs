//! Original native-cell progress and physical render receipts for table rows.
//! Reads prepared line geometry and the shared paragraph transition policy.
use crate::doc_layout::{
    finite_add, FirstLineSlot, ParagraphBoundary, TableCellLayout, TableRowLayout,
    TABLE_ROW_MIN_HEIGHT,
};
use openapp_model::CellAddr;
#[path = "current_cell_windows.rs"]
mod current_cell_windows;
pub(crate) use current_cell_windows::prepare_current_cell_windows_reflow;
pub use current_cell_windows::{
    prepare_current_cell_windows, CurrentCellDestination, CurrentCellPiece, CurrentCellTerminal,
    CurrentCellWindows,
};
pub(super) const NATIVE_LINE_FIT_EPSILON: f32 = 0.5;

/// A contiguous published native line window of one ORIGINAL cell paragraph.
/// The window retains source paragraph and line ordinals; destination_y places
/// its first native line inside this physical cell band without reshaping it.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct TableParagraphPiece {
    /// Zero-based paragraph ordinal in the original source cell.
    pub paragraph: usize,
    /// First included published native visual line of that paragraph.
    pub first_line: usize,
    /// Number of contiguous published native lines in this physical piece.
    pub line_count: usize,
    /// Physical top of the first included line, relative to this piece's padded
    /// cell top. Subtract that line's native top to locate the paragraph origin.
    pub destination_y: f32,
}

impl TableParagraphPiece {
    /// A window of `line_count` published lines of paragraph `paragraph`, starting at `first_line`, placed at `destination_y`.
    pub fn new(paragraph: usize, first_line: usize, line_count: usize, destination_y: f32) -> Self {
        Self {
            paragraph,
            first_line,
            line_count,
            destination_y,
        }
    }
}
impl PartialEq for TableParagraphPiece {
    fn eq(&self, other: &Self) -> bool {
        self.paragraph == other.paragraph
            && self.first_line == other.first_line
            && self.line_count == other.line_count
            && self.destination_y.to_bits() == other.destination_y.to_bits()
    }
}
/// Actual continuous physical band of a merged original in this column.
/// Coordinates are relative to the containing original-row piece's top.
/// The band can continue across physical row pieces while the original merged
/// cell remains the single owner of its text, selection and layout resources.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct TableCellBand {
    /// Cumulative physical native band height already emitted for this original
    /// cell. Derived paint phase only; never a second source or flow cursor.
    pub source_y: f32,
    /// Physical top offset from the containing row piece.
    pub top: f32,
    /// Full physical span band including its two outer paddings.
    pub height: f32,
    /// This band begins the original merged source, not a continuation cut.
    pub first: bool,
    /// This band completes its original span and minimum-height progress.
    pub last: bool,
}
impl PartialEq for TableCellBand {
    fn eq(&self, other: &Self) -> bool {
        self.source_y.to_bits() == other.source_y.to_bits()
            && self.top.to_bits() == other.top.to_bits()
            && self.height.to_bits() == other.height.to_bits()
            && self.first == other.first
            && self.last == other.last
    }
}
/// Original column identity is never compacted when neighboring cells finish.
/// Each piece names its original cell and the exact paragraph-line windows
/// assigned here; a finished neighbor remains present with no lines to replay.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TableCellPiece {
    /// Original source cell, separate from its current physical row band.
    pub cell: CellAddr,
    /// Merged original band; ordinary cells retain their containing row band.
    pub band: Option<TableCellBand>,
    /// Original paragraph/line windows present on this piece. Empty after this
    /// cell's native story finishes; it never requests whole-story replay.
    pub paragraphs: Vec<TableParagraphPiece>,
}
/// Render data deliberately does not expose the private pagination cursor.
/// The original row identity and first/last flags describe ordered physical
/// progress, while cell windows retain their original paragraph-line ranges.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct TableRowPiece {
    /// Cumulative physical height of preceding pieces of this same original row.
    /// The native carve owns this accepted paint phase, including empty neighbors;
    /// clipping, repeating headers and partial paragraphs cannot reanchor it.
    pub source_y: f32,
    /// Original zero-based source row represented by this physical band.
    pub row: usize,
    /// Physical row-slot top in its fragment, assigned once by the parent carve.
    pub top: f32,
    /// Content and TWO physical paddings; parent charges actual grid borders.
    pub height: f32,
    /// Original cell projections, retaining source addresses. A completed
    /// neighbor remains a physical cell with no paragraph windows to replay.
    pub cells: Vec<TableCellPiece>,
    /// True only on the first physical piece of this original source row.
    pub first: bool,
    /// True when this piece completes all cell stories and authored minimum.
    pub last: bool,
}
impl PartialEq for TableRowPiece {
    fn eq(&self, other: &Self) -> bool {
        self.row == other.row
            && self.source_y.to_bits() == other.source_y.to_bits()
            && self.top.to_bits() == other.top.to_bits()
            && self.height.to_bits() == other.height.to_bits()
            && self.cells == other.cells
            && self.first == other.first
            && self.last == other.last
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum CellPhase {
    Alignment,
    Before,
    Lines,
    After,
    Complete,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct CellProgress {
    paragraph: usize,
    line: usize,
    pub(super) phase: CellPhase,
    alignment_remaining_bits: u32,
    alignment_whitespace_pieces: u32,
    pub(super) alignment_overflow: Option<AlignmentOverflowReason>,
}
impl CellProgress {
    pub(super) fn flow_window(
        &self,
        row: usize,
        column: usize,
        cell: &TableCellLayout,
    ) -> Option<Option<crate::doc_layout::CellSourceWindow>> {
        if self.phase != CellPhase::Lines {
            return Some(None);
        }
        let paragraph = cell.paras.get(self.paragraph)?;
        let byte = if self.line < paragraph.shaped.line_count() {
            paragraph.shaped.line_range(self.line).start
        } else {
            paragraph.shaped.text_byte_len()
        };
        Some(Some(crate::doc_layout::CellSourceWindow {
            row,
            column,
            paragraph: self.paragraph,
            byte,
        }))
    }
    pub(super) fn rebase_flow_lines(&mut self, cell: &TableCellLayout) {
        if self.phase == CellPhase::Lines {
            self.line = cell
                .paras
                .get(self.paragraph)
                .map_or(0, |paragraph| paragraph.shaped.source_window_first_line());
        }
    }
    pub(super) fn new(cell: &TableCellLayout) -> Self {
        Self {
            paragraph: 0,
            line: 0,
            phase: if cell.content_origin == 0.0 {
                CellPhase::Before
            } else {
                CellPhase::Alignment
            },
            alignment_remaining_bits: cell.content_origin.to_bits(),
            alignment_whitespace_pieces: 0,
            alignment_overflow: None,
        }
    }
}
/// Distinct from authored rowminimum policy: the full original lead and its
/// native tail remain together once on a fresh destination, without truncation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum AlignmentOverflowReason {
    NoInnerCapacity,
    NondecrementingDebt,
    ProjectedPieceLimit,
}
const MAX_ALIGNMENT_WHITESPACE_PIECES: u32 = 16_384;
fn alignment_overflow_reason(
    remaining: f32,
    fresh: f32,
    count: u32,
) -> Option<AlignmentOverflowReason> {
    if fresh <= 0.0 {
        return Some(AlignmentOverflowReason::NoInnerCapacity);
    }
    if (remaining - remaining.min(fresh)).to_bits() == remaining.to_bits() {
        return Some(AlignmentOverflowReason::NondecrementingDebt);
    }
    (f64::from(count) + (f64::from(remaining) / f64::from(fresh)).ceil()
        > f64::from(MAX_ALIGNMENT_WHITESPACE_PIECES))
    .then_some(AlignmentOverflowReason::ProjectedPieceLimit)
}
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct RowProgress {
    row: usize,
    cells: Vec<CellProgress>,
    minimum_remaining_bits: u32,
    painted_height_bits: u32,
    whitespace_pieces: u32,
    started: bool,
    minimum_fallback_reason: Option<MinimumOverflowReason>,
}
// SAME accepted native-cell validation for original rows and current previews.
fn prepared_cell_is_valid(cell: &TableCellLayout) -> bool {
    cell.content_height.is_finite()
        && cell.content_height >= 0.0
        && cell.content_origin.is_finite()
        && cell.content_origin >= 0.0
        && cell.x.is_finite()
        && cell.width.is_finite()
        && cell.width >= 0.0
        && cell.paras.iter().all(|para| {
            para.y.is_finite() && para.indent.is_finite() && para.shaped.height().is_finite()
        })
}
impl RowProgress {
    pub(super) fn new(row_index: usize, row: &TableRowLayout) -> Option<Self> {
        if !row.minimum_height.is_finite()
            || row.minimum_height < 0.0
            || !row.top.is_finite()
            || !row.height.is_finite()
            || row.height < 0.0
            || row.cells.iter().any(|cell| !prepared_cell_is_valid(cell))
        {
            return None;
        }
        let minimum =
            (row.minimum_height.max(TABLE_ROW_MIN_HEIGHT) - row.vertical_inset()).max(0.0);
        Some(Self {
            row: row_index,
            cells: row.cells.iter().map(CellProgress::new).collect(),
            minimum_remaining_bits: minimum.to_bits(),
            painted_height_bits: 0.0_f32.to_bits(),
            whitespace_pieces: 0,
            started: false,
            minimum_fallback_reason: None,
        })
    }
    pub(super) fn flow_windows(
        &self,
        row: &TableRowLayout,
    ) -> Option<Vec<crate::doc_layout::CellSourceWindow>> {
        let mut windows = Vec::new();
        for (column, (cursor, cell)) in self.cells.iter().zip(&row.cells).enumerate() {
            if let Some(window) = cursor.flow_window(self.row, column, cell)? {
                windows.push(window);
            }
        }
        Some(windows)
    }
    pub(super) fn rebase_flow_lines(&mut self, row: &TableRowLayout) {
        for (cursor, cell) in self.cells.iter_mut().zip(&row.cells) {
            cursor.rebase_flow_lines(cell);
        }
    }

    pub(super) fn row(&self) -> usize {
        self.row
    }
    pub(super) fn painted_height(&self) -> f32 {
        f32::from_bits(self.painted_height_bits)
    }
    pub(super) fn set_painted_height(&mut self, height: f32) {
        self.painted_height_bits = height.to_bits();
    }
    pub(super) fn native_advanced(&self, previous: &Self, row: &TableRowLayout) -> bool {
        self.cells
            .iter()
            .zip(&previous.cells)
            .zip(&row.cells)
            .any(|((after, before), cell)| !cell.paras.is_empty() && after != before)
    }
    pub(super) fn started(&self) -> bool {
        self.started
    }
    pub(super) fn alignment_fallback_started(&self, previous: &Self) -> bool {
        self.cells
            .iter()
            .zip(&previous.cells)
            .any(|(next, before)| {
                next.alignment_overflow.is_some() && before.alignment_overflow.is_none()
            })
    }
    pub(super) fn minimum_fallback_completed(&self) -> bool {
        self.minimum_fallback_reason().is_some() && self.complete()
    }
    pub(super) fn minimum_fallback_reason(&self) -> Option<MinimumOverflowReason> {
        self.minimum_fallback_reason
    }
    pub(super) fn complete(&self) -> bool {
        self.cells
            .iter()
            .all(|cell| cell.phase == CellPhase::Complete)
            && f32::from_bits(self.minimum_remaining_bits) == 0.0
    }
}

pub(super) enum RowPlan {
    NeedsFreshColumn,
    NeedsFreshPage,
    /// Source-only completion (for example a pending zero/capped After).
    /// It creates neither a decoration-only row nor a new blank destination.
    Finished(RowProgress),
    Emit {
        piece: TableRowPiece,
        next: RowProgress,
        page_break: bool,
    },
}
pub(super) struct CellAdvance {
    pub(super) next: CellProgress,
    pub(super) paragraphs: Vec<TableParagraphPiece>,
    pub(super) height: f32,
    lines: usize,
    pub(super) page_break: bool,
}

/// Read ONLY existing published native geometry; never shape/measure/callback.
/// Preparation policy belongs to the same carve. Committed calls always
/// retain terminal_overflow=false; only the final fixed current destination
/// admits its remaining native source once beyond the physical ink budget.
pub(super) struct CellAdvanceContext {
    pub(super) fresh_body: bool,
    pub(super) continuing: bool,
    pub(super) terminal_overflow: bool,
    pub(super) page_start: Option<bool>,
}
pub(super) fn advance_cell(
    cell: &TableCellLayout,
    initial: CellProgress,
    available: f32,
    fresh_inner: f32,
    context: CellAdvanceContext,
    epsilon: f32,
) -> Option<CellAdvance> {
    let CellAdvanceContext {
        fresh_body,
        continuing,
        mut terminal_overflow,
        page_start,
    } = context;
    let mut next = initial;
    let mut pieces: Vec<TableParagraphPiece> = Vec::new();
    let mut used = 0.0_f32;
    let mut lines = 0_usize;
    let mut boundary_pending = true;
    let carried_after = initial.phase == CellPhase::After;
    let mut oversized = false;
    let mut page_break = false;
    let mut requirements = if cell
        .paras
        .iter()
        .any(|p| p.transition.pagination().keep_with_next)
    {
        vec![0.0; cell.paras.len()]
    } else {
        Vec::new()
    };
    for i in (0..requirements.len()).rev() {
        if i == 0 || !cell.paras[i - 1].transition.pagination().keep_with_next {
            continue;
        }
        let p = &cell.paras[i];
        let policy = p.transition.pagination();
        if policy.page_break_before {
            continue;
        }
        let n = if !terminal_overflow && policy.keep_together && p.shaped.height() <= fresh_inner {
            p.shaped.line_count()
        } else {
            usize::from(policy.orphan_lines.max(1)).min(p.shaped.line_count())
        };
        let minimum = (0..n).fold(0.0, |h, line| finite_add(h, p.shaped.line_box(line).1));
        let follower = requirements.get(i + 1).copied().unwrap_or(0.0);
        let chain = finite_add(p.shaped.height(), follower);
        let own = if policy.keep_with_next && follower > 0.0 && chain <= fresh_inner {
            chain
        } else {
            minimum
        };
        requirements[i] = finite_add(p.transition.leading(ParagraphBoundary::SameFlow, None), own);
    }
    if cell.paras.is_empty() {
        next.phase = CellPhase::Complete;
    }
    while next.phase != CellPhase::Complete {
        let para = cell.paras.get(next.paragraph)?;
        match next.phase {
            CellPhase::Alignment => {
                let remaining = f32::from_bits(next.alignment_remaining_bits);
                if !remaining.is_finite() || remaining < 0.0 {
                    return None;
                }
                if remaining == 0.0 {
                    next.phase = CellPhase::Before;
                    continue;
                }
                let left = (available - used).max(0.0);
                if remaining <= left || terminal_overflow {
                    used = finite_add(used, remaining);
                    next.alignment_remaining_bits = 0.0_f32.to_bits();
                    next.phase = CellPhase::Before;
                    continue;
                }
                if fresh_body {
                    if let Some(reason) = alignment_overflow_reason(
                        remaining,
                        fresh_inner,
                        next.alignment_whitespace_pieces,
                    ) {
                        used = finite_add(used, remaining);
                        next.alignment_remaining_bits = 0.0_f32.to_bits();
                        next.alignment_overflow = Some(reason);
                        next.phase = CellPhase::Before;
                        // The true original lead and complete native tail belong
                        // to this one physical overflow, behind its paper clip.
                        terminal_overflow = true;
                        continue;
                    }
                }
                let paid = remaining.min(left);
                let remainder = remaining - paid;
                if paid == 0.0 || remainder.to_bits() == remaining.to_bits() {
                    break;
                }
                used = finite_add(used, paid);
                next.alignment_remaining_bits = remainder.to_bits();
                next.alignment_whitespace_pieces =
                    next.alignment_whitespace_pieces.checked_add(1)?;
                break;
            }
            CellPhase::Before => {
                if para.transition.pagination().page_break_before
                    && page_start.is_some_and(|fresh_page| !fresh_page || lines > 0)
                {
                    page_break = true;
                    break;
                }
                let first_height = if para.shaped.line_count() == 0 {
                    0.0
                } else {
                    para.shaped.line_box(0).1
                };
                if !first_height.is_finite() || first_height < 0.0 {
                    return None;
                }
                // An original cell start remains Start until actually consumed.
                // A later paragraph pending at a physical cut enters Soft.
                let boundary = if para.transition.pagination().page_break_before {
                    ParagraphBoundary::Hard
                } else if next.paragraph == 0 {
                    ParagraphBoundary::Start
                } else if boundary_pending && continuing {
                    ParagraphBoundary::Soft
                } else {
                    ParagraphBoundary::SameFlow
                };
                let lead = para.transition.leading(
                    boundary,
                    Some(FirstLineSlot {
                        capacity: fresh_inner,
                        line_height: first_height,
                    }),
                );
                if !lead.is_finite() || lead < 0.0 {
                    return None;
                }
                let left = (available - used).max(0.0);
                let force = fresh_body
                    && used == 0.0
                    && lead == 0.0
                    && first_height > fresh_inner + epsilon;
                if finite_add(lead, first_height) > left + epsilon && !force && !terminal_overflow {
                    break;
                }
                used = finite_add(used, lead);
                next.phase = CellPhase::Lines;
                next.line = 0;
                boundary_pending = false;
            }
            CellPhase::Lines => {
                let count = para.shaped.line_count();
                if next.line > count {
                    return None;
                }
                if next.line == count {
                    next.phase = CellPhase::After;
                    continue;
                }
                if oversized && !terminal_overflow {
                    break;
                }
                let left = (available - used).max(0.0);
                let fresh = fresh_body && lines == 0;
                let policy = para.transition.pagination();
                let (last_top, last_height) = para.shaped.line_box(count - 1);
                let full_height =
                    finite_add(last_top, last_height) - para.shaped.line_box(next.line).0;
                if !full_height.is_finite() || full_height < 0.0 {
                    return None;
                }
                // Inspect only the prefix that can fit. A long paragraph is
                // linear across its pieces, rather than rescanning its tail.
                let mut fitting = 0;
                let mut projected_used = used;
                for line in next.line..count {
                    let (top, height) = para.shaped.line_box(line);
                    if !top.is_finite() || !height.is_finite() || height < 0.0 {
                        return None;
                    }
                    if height > (available - projected_used).max(0.0) + epsilon {
                        break;
                    }
                    projected_used = finite_add(projected_used, height);
                    fitting += 1;
                }
                if !terminal_overflow
                    && policy.keep_together
                    && next.line == 0
                    && full_height <= fresh_inner + epsilon
                    && full_height > left + epsilon
                    && !fresh
                {
                    break;
                }
                let mut take = if terminal_overflow {
                    count - next.line
                } else {
                    policy.split(count - next.line, fitting, fresh)
                };
                if !terminal_overflow
                    && policy.keep_with_next
                    && next.paragraph + 1 < cell.paras.len()
                    && !cell.paras[next.paragraph + 1]
                        .transition
                        .pagination()
                        .page_break_before
                {
                    let following = requirements[next.paragraph + 1];
                    if next.line == 0
                        && full_height + following <= fresh_inner + epsilon
                        && full_height + following > left + epsilon
                        && !fresh
                    {
                        break;
                    }
                    if next.line + take == count && full_height + following > left + epsilon {
                        let tail = usize::from(policy.widow_lines.max(1)).min(count - next.line);
                        let tail_height = (count - tail..count)
                            .fold(0.0, |h, line| finite_add(h, para.shaped.line_box(line).1));
                        if tail_height + following <= fresh_inner + epsilon {
                            let head = count - next.line - tail;
                            if head >= usize::from(policy.orphan_lines.max(1)) {
                                take = head;
                            } else if !fresh {
                                take = 0;
                            }
                        }
                    }
                }
                if take == 0 {
                    break;
                }
                pieces.push(TableParagraphPiece {
                    paragraph: next.paragraph,
                    first_line: next.line,
                    line_count: take,
                    destination_y: used,
                });
                // Retain the original native per-line addition order.
                for line in next.line..next.line + take {
                    used = finite_add(used, para.shaped.line_box(line).1);
                }
                lines += take;
                next.line += take;
                boundary_pending = false;
                oversized = used > available + epsilon;
                if next.line == count {
                    next.phase = CellPhase::After;
                } else {
                    break;
                }
            }
            CellPhase::After => {
                if next.paragraph + 1 < cell.paras.len() {
                    // Its authored After is already transferred into the NEXT
                    // canonical prepared lead. Charging trailing too doubles it.
                    next.paragraph += 1;
                    next.line = 0;
                    next.phase = CellPhase::Before;
                } else {
                    let outgoing = if carried_after && boundary_pending {
                        ParagraphBoundary::Soft
                    } else {
                        ParagraphBoundary::SameFlow
                    };
                    let tail = para
                        .transition
                        .physical_trailing(outgoing, (available - used).max(0.0));
                    if !tail.is_finite() || tail < 0.0 {
                        return None;
                    }
                    used = finite_add(used, tail);
                    next.phase = CellPhase::Complete;
                }
            }
            CellPhase::Complete => unreachable!(),
        }
    }
    Some(CellAdvance {
        next,
        paragraphs: pieces,
        height: used,
        lines,
        page_break,
    })
}

/// Pure plan: a failed fit can be discarded before any model, renderer or
/// source cursor mutates. `available_inner` and `fresh_inner` come from the
/// SAME actual D/carve capacity, AFTER prefix/borders/padding. Epsilon is the
/// existing parent native-line fit tolerance, not another application setting.
/// Destinations retain original source identity; fragment placement never
/// reshapes text or independently recenters a cell's original story.
pub(super) fn plan_row(
    row: &TableRowLayout,
    initial: &RowProgress,
    available_inner: f32,
    fresh_inner: f32,
    fresh_body: bool,
    epsilon: f32,
) -> Option<RowPlan> {
    plan_row_at_page(
        row,
        initial,
        available_inner,
        fresh_inner,
        fresh_body,
        true,
        epsilon,
    )
}

pub(super) fn plan_row_at_page(
    row: &TableRowLayout,
    initial: &RowProgress,
    available_inner: f32,
    fresh_inner: f32,
    fresh_body: bool,
    fresh_page: bool,
    epsilon: f32,
) -> Option<RowPlan> {
    if !available_inner.is_finite()
        || !fresh_inner.is_finite()
        || !epsilon.is_finite()
        || epsilon < 0.0
        || initial.cells.len() != row.cells.len()
    {
        return None;
    }
    if initial.complete() {
        return Some(RowPlan::Finished(initial.clone()));
    }
    let available = available_inner.max(0.0);
    let mut next = initial.clone();
    let mut cells = Vec::with_capacity(row.cells.len());
    let mut used = 0.0_f32;
    let mut native_lines = 0_usize;
    let mut blocked_cell = false;
    let mut page_break = false;
    for (column, cell) in row.cells.iter().enumerate() {
        let extra = (row.vertical_inset() - cell.vertical_inset()).max(0.0);
        let advanced = advance_cell(
            cell,
            initial.cells[column],
            finite_add(available, extra),
            finite_add(fresh_inner, extra),
            CellAdvanceContext {
                fresh_body,
                continuing: initial.started,
                terminal_overflow: false,
                page_start: Some(fresh_page),
            },
            epsilon,
        )?;
        page_break |= advanced.page_break;
        // A finished neighbor is exempt; every unfinished original cell must
        // advance an actual native/canonical source phase or complete.
        if initial.cells[column].phase != CellPhase::Complete
            && advanced.next == initial.cells[column]
        {
            blocked_cell = true;
        }
        next.cells[column] = advanced.next;
        used = used.max(
            (finite_add(advanced.height, cell.vertical_inset()) - row.vertical_inset()).max(0.0),
        );
        native_lines += advanced.lines;
        if !cell.is_covered() {
            cells.push(TableCellPiece {
                cell: CellAddr::new(
                    u32::try_from(initial.row).ok()?,
                    u32::try_from(column).ok()?,
                ),
                band: None,
                paragraphs: advanced.paragraphs,
            });
        }
    }
    // This is still a trial. No caller sees speculative tiny-cell progress if
    // its unfinished neighbor is blocked in the current physical remainder.
    if blocked_cell {
        return Some(if page_break {
            RowPlan::NeedsFreshPage
        } else {
            RowPlan::NeedsFreshColumn
        });
    }
    // Native content and actually retained gaps pay independent minimum debt.
    // Dropped source gap does not pay a physical minimum that remains owed.
    let old_minimum = f32::from_bits(initial.minimum_remaining_bits);
    if !old_minimum.is_finite() || old_minimum < 0.0 {
        return None;
    }
    let mut minimum = old_minimum - used.min(old_minimum);
    let no_cell_height = used == 0.0;
    let cells_complete = next
        .cells
        .iter()
        .all(|cell| cell.phase == CellPhase::Complete);
    // Do not start a row with a padding/minimum-only fragment while its real
    // native content cannot fit. Minimum-only continuations become legal once
    // all cell stories finish; a zero-height REAL native line still advances.
    if used == 0.0 && native_lines == 0 && !cells_complete {
        return Some(RowPlan::NeedsFreshColumn);
    }
    if minimum > 0.0 && cells_complete {
        match plan_minimum_whitespace(minimum, fresh_inner, next.whitespace_pieces)? {
            MinimumWhitespacePlan::OverflowOnce { remaining, reason } => {
                if !fresh_body {
                    return Some(RowPlan::NeedsFreshColumn);
                }
                used = finite_add(used, remaining);
                minimum = 0.0;
                next.minimum_fallback_reason = Some(reason);
            }
            MinimumWhitespacePlan::Pay => {
                let paid = minimum.min((available - used).max(0.0));
                let remainder = minimum - paid;
                if no_cell_height && (paid == 0.0 || remainder.to_bits() == minimum.to_bits()) {
                    return Some(RowPlan::NeedsFreshColumn);
                }
                used = finite_add(used, paid);
                minimum = remainder;
                if no_cell_height && paid > 0.0 {
                    next.whitespace_pieces = next.whitespace_pieces.checked_add(1)?;
                }
            }
            MinimumWhitespacePlan::Complete => minimum = 0.0,
        }
    } else if minimum > 0.0 {
        let paid = minimum.min((available - used).max(0.0));
        used = finite_add(used, paid);
        minimum -= paid;
    }
    next.minimum_remaining_bits = minimum.to_bits();
    if used == 0.0 && native_lines == 0 {
        return Some(if next.complete() {
            RowPlan::Finished(next)
        } else {
            RowPlan::NeedsFreshColumn
        });
    }
    // Reject a decoration-only retry with no source/debt progress.
    if next == *initial {
        return Some(RowPlan::NeedsFreshColumn);
    }
    let first = !initial.started;
    next.started = true;
    let last = next.complete();
    let height = finite_add(used, row.vertical_inset());
    let source_y = initial.painted_height();
    // After the existing source/debt progress checks: metadata cannot make a
    // stalled native carve appear to advance its workload.
    next.set_painted_height(finite_add(source_y, height));
    Some(RowPlan::Emit {
        piece: TableRowPiece {
            row: initial.row,
            top: 0.0,
            source_y,
            height,
            cells,
            first,
            last,
        },
        next,
        page_break,
    })
}

// Authored-row minimum progress is independent of paragraph spacing.
// No B paragraph gap or E alignment debt may enter this helper.
const MAX_MINIMUM_WHITESPACE_PIECES: u32 = 16_384;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum MinimumOverflowReason {
    NoInnerCapacity,
    NondecrementingDebt,
    ProjectedPieceLimit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum MinimumWhitespacePlan {
    Complete,
    Pay,
    /// The caller moves to a fresh physical column, emits this remainder ONCE,
    /// and records completed fallback in the original row cursor/checkpoint.
    /// Authored model minimum stays unchanged. Decoration uses B's finite_add.
    OverflowOnce {
        remaining: f32,
        reason: MinimumOverflowReason,
    },
}

/// Plan one wholly whitespace fragment from remaining authored minimum debt.
/// `fresh_inner` is ACTUAL current fresh-column capacity after repeated header,
/// physical borders and padding, supplied by the same carve/capacity owner.
/// already_emitted counts THIS original row’s prior wholly whitespace pieces
/// and is part of its complete restart/convergence cursor. Projection includes
/// those pieces so varying future capacity cannot reset the practical bound.
/// Projection uses that current budget; the caller re-evaluates on each actual
/// destination if capacity varies. This is not an additional page/layout cache.
/// None delegates malformed native/prepared input to the existing typed failure.
fn plan_minimum_whitespace(
    remaining: f32,
    fresh_inner: f32,
    already_emitted: u32,
) -> Option<MinimumWhitespacePlan> {
    if !remaining.is_finite() || remaining < 0.0 || !fresh_inner.is_finite() {
        return None;
    }
    if remaining == 0.0 {
        return Some(MinimumWhitespacePlan::Complete);
    }
    if fresh_inner <= 0.0 {
        return Some(MinimumWhitespacePlan::OverflowOnce {
            remaining,
            reason: MinimumOverflowReason::NoInnerCapacity,
        });
    }
    let height = remaining.min(fresh_inner);
    let next = remaining - height;
    if next.to_bits() == remaining.to_bits() {
        return Some(MinimumWhitespacePlan::OverflowOnce {
            remaining,
            reason: MinimumOverflowReason::NondecrementingDebt,
        });
    }
    // f32 finite inputs widened to f64 cannot overflow this ratio; keep the
    // source subtraction above in f32 to detect REAL representability failure.
    let projected =
        f64::from(already_emitted) + (f64::from(remaining) / f64::from(fresh_inner)).ceil();
    if projected > f64::from(MAX_MINIMUM_WHITESPACE_PIECES) {
        return Some(MinimumWhitespacePlan::OverflowOnce {
            remaining,
            reason: MinimumOverflowReason::ProjectedPieceLimit,
        });
    }
    Some(MinimumWhitespacePlan::Pay)
}
