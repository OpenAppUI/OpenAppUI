//! One table carve over immutable original rows and native cell line windows.
use super::table_pieces::{
    plan_row, plan_row_at_page, RowPlan, RowProgress, TableCellPiece, TableParagraphPiece,
    TableRowPiece, NATIVE_LINE_FIT_EPSILON,
};
use super::{
    advance_column, column_has_content, finite_add, BlockLayout, BlockSlice, CarveGeometry,
    PageAssignment, PageRegionLayoutError, ParagraphBoundary, TableRowLayout,
};

use crate::rich_doc::BlockId;

use super::table_merged::{place_merged_table, MergedProgress};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum TableProgress {
    Ordinary(RowProgress),
    Merged(MergedProgress),
}

/// Full private restart/convergence state, owned by the existing page receipt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct TablePageProgress {
    pub(super) before: Option<(BlockId, TableProgress)>,
    pub(super) after: Option<(BlockId, TableProgress)>,
    /// Completed fallback events remain on this same page receipt even after
    /// the source row finishes or a later column places another table.
    pub(super) minimum_fallbacks: Vec<(BlockId, RowProgress)>,
    /// Actual newly consumed original alignment overflow events on THIS page.
    /// Retained even if a neighbor continues or this row completes here.
    pub(super) alignment_fallbacks: Vec<(BlockId, RowProgress)>,
    pub(super) merged_fallbacks: Vec<(BlockId, MergedProgress)>,
}

/// Keep original whole-row arithmetic, including its finite-MAX fallback.
/// `rule` is the index's table grid-line width (each row boundary's stride).
pub(super) fn whole_span(
    rows: &[TableRowLayout],
    first: usize,
    end: usize,
    prefix: f32,
    rule: f32,
) -> f32 {
    let source_top = rows[first].top - rule;
    let last = &rows[end - 1];
    let original = prefix + last.top + last.height + rule - source_top;
    if (original.is_finite() && source_top < f32::MAX)
        || rows[first..end]
            .iter()
            .any(|row| !row.top.is_finite() || !row.height.is_finite())
    {
        original
    } else {
        finite_add(
            prefix,
            rows[first..end].iter().fold(rule, |height, row| {
                finite_add(height, finite_add(row.height, rule))
            }),
        )
    }
}

pub(super) fn full_piece(row: usize, source: &TableRowLayout, top: f32) -> Option<TableRowPiece> {
    let cells = source
        .cells
        .iter()
        .enumerate()
        .filter(|(_, cell)| !cell.is_covered())
        .map(|(column, cell)| {
            Some(TableCellPiece {
                cell: openapp_model::CellAddr::new(
                    u32::try_from(row).ok()?,
                    u32::try_from(column).ok()?,
                ),
                band: None,
                paragraphs: cell
                    .paras
                    .iter()
                    .enumerate()
                    .map(|(paragraph, para)| TableParagraphPiece {
                        paragraph,
                        first_line: 0,
                        line_count: para.shaped.line_count(),
                        destination_y: cell.content_origin + para.y,
                    })
                    .collect(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(TableRowPiece {
        row,
        top,
        source_y: 0.0,
        height: source.height,
        cells,
        first: true,
        last: true,
    })
}

fn whole_row_top(rows: &[TableRowLayout], first: usize, row: usize, prefix: f32, rule: f32) -> f32 {
    let source_top = rows[first].top - rule;
    let original = prefix + rows[row].top - source_top;
    if original.is_finite() && source_top < f32::MAX {
        original
    } else if row == first {
        finite_add(rule, prefix)
    } else {
        whole_span(rows, first, row, prefix, rule)
    }
}

fn invalid(block: BlockId, row: usize) -> PageRegionLayoutError {
    PageRegionLayoutError::InvalidTableProgress { block, row }
}

fn inner_capacity(total: f32, leading: f32, base: f32, row: &TableRowLayout, rule: f32) -> f32 {
    total - leading - base - rule - row.vertical_inset()
}

/// A repeated prefix must leave the SAME meaningful progress as an ordinary
/// fragment. A forced oversized line does not make an otherwise blocking
/// prefix fit: retry the fresh physical destination without that prefix.
fn prefix_fits(
    row: &TableRowLayout,
    progress: &RowProgress,
    total: f32,
    prefix: f32,
    rule: f32,
) -> Option<bool> {
    let base = finite_add(rule, prefix);
    if !progress.started() && finite_add(base, finite_add(row.height, rule)) <= total {
        return Some(true);
    }
    if !row.can_split
        && !progress.started()
        && finite_add(rule, finite_add(row.height, rule)) <= total
    {
        return Some(false);
    }
    let inner = inner_capacity(total, 0.0, base, row, rule);
    Some(
        match plan_row(row, progress, inner, inner, false, NATIVE_LINE_FIT_EPSILON)? {
            RowPlan::Emit { piece, .. } => {
                finite_add(base, finite_add(piece.height, rule)) <= total + NATIVE_LINE_FIT_EPSILON
            }
            RowPlan::Finished(next) => next.complete(),
            RowPlan::NeedsFreshColumn | RowPlan::NeedsFreshPage => false,
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn place_table(
    entry: &BlockLayout,
    rows: &[TableRowLayout],
    boundary: ParagraphBoundary,
    geometry: &mut CarveGeometry<'_>,
    col_count: u32,
    block_gap: f32,
    start_row: usize,
    seed: Option<TableProgress>,
    current_column: &mut u32,
    column_remaining: &mut f32,
    slices: &mut Vec<BlockSlice>,
    pages: &mut Vec<PageAssignment>,
    page_progress: &mut TablePageProgress,
) -> Result<(), PageRegionLayoutError> {
    if rows
        .iter()
        .flat_map(|row| &row.cells)
        .any(|cell| cell.span.is_some_and(|span| span.rows > 1))
    {
        return place_merged_table(
            entry,
            rows,
            boundary,
            geometry,
            col_count,
            block_gap,
            start_row,
            seed,
            current_column,
            column_remaining,
            slices,
            pages,
            page_progress,
        );
    }
    let seed = match seed {
        Some(TableProgress::Ordinary(state)) => Some(state),
        None => None,
        Some(TableProgress::Merged(_)) => return Err(invalid(entry.id, start_row)),
    };
    place_ordinary_table(
        entry,
        rows,
        boundary,
        geometry,
        col_count,
        block_gap,
        start_row,
        seed,
        current_column,
        column_remaining,
        slices,
        pages,
        page_progress,
    )
}
#[allow(clippy::too_many_arguments)]
fn place_ordinary_table(
    entry: &BlockLayout,
    rows: &[TableRowLayout],
    mut boundary: ParagraphBoundary,
    geometry: &mut CarveGeometry<'_>,
    col_count: u32,
    block_gap: f32,
    start_row: usize,
    seed: Option<RowProgress>,
    current_column: &mut u32,
    column_remaining: &mut f32,
    slices: &mut Vec<BlockSlice>,
    pages: &mut Vec<PageAssignment>,
    page_progress: &mut TablePageProgress,
) -> Result<(), PageRegionLayoutError> {
    // The grid-line stride the rows were laid out with (hunt U5-19).
    let rule = entry.table_rule;
    let transition = entry.transition.with_block_gap(block_gap);
    let content_height = geometry.height(pages.len())?;
    if !column_has_content(slices, *current_column) {
        *column_remaining = content_height;
    }
    if start_row > 0 || seed.is_some() {
        boundary = ParagraphBoundary::Soft;
    }
    if rows.is_empty() {
        let gap = transition.leading(boundary, None);
        if entry.height > *column_remaining - gap && column_has_content(slices, *current_column) {
            advance_column(
                current_column,
                column_remaining,
                geometry,
                col_count,
                slices,
                pages,
                block_gap,
                page_progress,
            )?;
            boundary = ParagraphBoundary::Soft;
        }
        if !column_has_content(slices, *current_column) {
            *column_remaining = geometry.height(pages.len())?;
        }
        let gap = transition.leading(boundary, None);
        slices.push(BlockSlice {
            source_start: 0,
            block: entry.id,
            first_line: 0,
            line_count: 0,
            table_rows: Some(0..0),
            repeated_table_rows: None,
            table_pieces: None,
            height: entry.height,
            leading: gap,
            trailing: 0.0,
            column: *current_column,
        });
        *column_remaining -= finite_add(gap, entry.height);
        return Ok(());
    }
    let headers = (entry.table_header_rows as usize).min(rows.len());
    let mut first = start_row;
    let mut progress = seed;
    let mut prepared: Option<std::rc::Rc<BlockLayout>> = None;
    let mut prepared_width = None;
    while first < rows.len() {
        let previous_rows = prepared
            .as_ref()
            .and_then(|entry| match &entry.kind {
                super::BlockLayoutKind::Table(rows) => Some(rows.as_slice()),
                _ => None,
            })
            .unwrap_or(rows);
        let windows = match progress.as_ref() {
            Some(progress) => progress
                .flow_windows(&previous_rows[first])
                .ok_or_else(|| invalid(entry.id, first))?,
            None => Vec::new(),
        };
        let width = geometry.flow_width(*current_column, pages.len())?;
        if width != prepared_width {
            let next = geometry.flow_source(
                entry.id,
                &crate::doc_layout::NativeFlowWindow::Table(windows),
                *current_column,
                pages.len(),
            )?;
            if let Some(next) = next {
                if let Some(progress) = progress.as_mut() {
                    let super::BlockLayoutKind::Table(rows) = &next.kind else {
                        return Err(invalid(entry.id, first));
                    };
                    progress.rebase_flow_lines(&rows[first]);
                }
                prepared = Some(next);
                prepared_width = width;
            }
        }
        let rows = prepared
            .as_ref()
            .and_then(|entry| match &entry.kind {
                super::BlockLayoutKind::Table(rows) => Some(rows.as_slice()),
                _ => None,
            })
            .unwrap_or(rows);
        let content_height = geometry.height(pages.len())?;
        if !column_has_content(slices, *current_column) {
            *column_remaining = content_height;
        }
        let original = &rows[first];
        let initial = progress
            .take()
            .or_else(|| RowProgress::new(first, original))
            .ok_or_else(|| invalid(entry.id, first))?;
        if initial.row() != first {
            return Err(invalid(entry.id, first));
        }
        let prefix = if headers > 0 && headers < rows.len() && first >= headers {
            whole_span(rows, 0, headers, 0.0, rule) - rule
        } else {
            0.0
        };
        let repeat = prefix > 0.0
            && prefix_fits(original, &initial, content_height, prefix, rule)
                .ok_or_else(|| invalid(entry.id, first))?;
        let prefix = if repeat { prefix } else { 0.0 };
        let base = finite_add(rule, prefix);
        let fresh_inner = inner_capacity(content_height, 0.0, base, original, rule);
        let leading = transition.leading(boundary, None);
        let mut height = base;
        let mut end = first;
        let mut pieces: Option<Vec<TableRowPiece>> = None;
        let mut has_body = false;
        let mut minimum_fallbacks = Vec::new();
        let mut alignment_fallbacks = Vec::new();
        let mut current = initial.clone();
        let opening = current
            .started()
            .then_some((entry.id, TableProgress::Ordinary(current.clone())));
        let mut next_partial = None;
        let mut force_page = false;
        while end < rows.len() {
            let row = &rows[end];
            let whole_height = if pieces.is_some() {
                finite_add(height, finite_add(row.height, rule))
            } else {
                whole_span(rows, first, end + 1, prefix, rule)
            };
            let has_page_break = row.cells.iter().any(|cell| {
                cell.paras
                    .iter()
                    .any(|p| p.transition.pagination().page_break_before)
            });
            let before_notes = geometry.height(pages.len())?;
            let whole_admitted = if !current.started()
                && !has_page_break
                && whole_height <= *column_remaining - leading
            {
                if geometry.notes.is_none() {
                    true
                } else {
                    let trial = BlockSlice::new(entry.id)
                        .with_table_rows(Some(first..end + 1))
                        .with_table_pieces(pieces.as_ref().map(|previous| {
                            let mut all = previous.clone();
                            if let Some(piece) = full_piece(end, row, height) {
                                all.push(piece);
                            }
                            all
                        }))
                        .with_repeated_table_rows(repeat.then_some(0..headers))
                        .with_leading(leading)
                        .with_height(whole_height)
                        .with_column(*current_column);
                    geometry.admit_table_notes(
                        prepared.as_deref().unwrap_or(entry),
                        &trial,
                        slices,
                        pages.len(),
                        block_gap,
                    )?
                }
            } else {
                false
            };
            if whole_admitted {
                *column_remaining -= before_notes - geometry.height(pages.len())?;
                has_body = true;
                if let Some(pieces) = pieces.as_mut() {
                    pieces
                        .push(full_piece(end, row, height).ok_or_else(|| invalid(entry.id, end))?);
                    height = finite_add(height, finite_add(row.height, rule));
                } else {
                    height = whole_height;
                }
                end += 1;
                if let Some(row) = rows.get(end) {
                    current = RowProgress::new(end, row).ok_or_else(|| invalid(entry.id, end))?;
                }
                continue;
            }
            if !row.can_split && !current.started() && !has_page_break {
                let kept_height = whole_span(rows, end, end + 1, 0.0, rule);
                if kept_height <= geometry.maximum_fresh_height(pages.len()) {
                    // It fits a real current/future first/parity destination:
                    // move the untouched row instead of cutting or overflowing it.
                    if end > first
                        || column_has_content(slices, *current_column)
                        || kept_height > content_height
                    {
                        break;
                    }
                    if geometry.minimum_table_note_reserve(entry.id, end, end + 1)? == 0.0 {
                        has_body = true;
                        height = whole_height;
                        end += 1;
                        break;
                    }
                    // The same native row splitter may shorten a row whose
                    // note minimum cannot coexist with its whole first view.
                }
                // Intrinsically oversized keep: consume the SAME bounded native
                // line/minimum/alignment cursors as an authored splittable row.
            }
            let note_minimum = geometry.minimum_table_note_reserve(entry.id, end, end + 1)?;
            let available =
                inner_capacity(*column_remaining - note_minimum, leading, height, row, rule);
            // A real predecessor in this column excludes the fresh overflow
            // exception, even if this table's own body fragment is still empty.
            let fresh = end == first && !column_has_content(slices, *current_column);
            let fresh_page = fresh && *current_column == 0 && slices.is_empty();
            let plan = plan_row_at_page(
                row,
                &current,
                available,
                fresh_inner,
                fresh && !repeat,
                fresh_page,
                NATIVE_LINE_FIT_EPSILON,
            )
            .ok_or_else(|| invalid(entry.id, end))?;
            match plan {
                RowPlan::Finished(next) => {
                    if !next.complete() {
                        return Err(invalid(entry.id, end));
                    }
                    end += 1;
                    if let Some(row) = rows.get(end) {
                        current =
                            RowProgress::new(end, row).ok_or_else(|| invalid(entry.id, end))?;
                    }
                }
                RowPlan::NeedsFreshColumn => {
                    if fresh {
                        return Err(invalid(entry.id, end));
                    }
                    next_partial = Some(current.clone());
                    break;
                }
                RowPlan::NeedsFreshPage => {
                    if fresh_page {
                        return Err(invalid(entry.id, end));
                    }
                    force_page = true;
                    next_partial = Some(current.clone());
                    break;
                }
                RowPlan::Emit {
                    mut piece,
                    next,
                    page_break,
                } => {
                    if geometry.notes.is_some() {
                        let mut candidate = pieces.clone().unwrap_or(
                            (first..end)
                                .map(|ordinal| {
                                    full_piece(
                                        ordinal,
                                        &rows[ordinal],
                                        whole_row_top(rows, first, ordinal, prefix, rule),
                                    )
                                })
                                .collect::<Option<Vec<_>>>()
                                .ok_or_else(|| invalid(entry.id, end))?,
                        );
                        let mut projected = piece.clone();
                        projected.top = height;
                        candidate.push(projected);
                        let trial = BlockSlice::new(entry.id)
                            .with_table_rows(Some(first..end + 1))
                            .with_table_pieces(Some(candidate))
                            .with_repeated_table_rows(repeat.then_some(0..headers))
                            .with_leading(leading)
                            .with_height(finite_add(height, finite_add(piece.height, rule)))
                            .with_column(*current_column);
                        let before_notes = geometry.height(pages.len())?;
                        if !geometry.admit_table_notes(
                            prepared.as_deref().unwrap_or(entry),
                            &trial,
                            slices,
                            pages.len(),
                            block_gap,
                        )? {
                            if fresh_page && !geometry.has_note_content() {
                                return Err(invalid(entry.id, end));
                            }
                            next_partial = Some(current.clone());
                            break;
                        }
                        *column_remaining -= before_notes - geometry.height(pages.len())?;
                    }
                    force_page |= page_break;
                    if next.alignment_fallback_started(&current) {
                        alignment_fallbacks.push((entry.id, next.clone()));
                    }
                    if next.minimum_fallback_completed() {
                        minimum_fallbacks.push((entry.id, next.clone()));
                    }
                    if pieces.is_none() {
                        let converted = (first..end)
                            .map(|ordinal| {
                                let top = whole_row_top(rows, first, ordinal, prefix, rule);
                                full_piece(ordinal, &rows[ordinal], top)
                            })
                            .collect::<Option<Vec<_>>>()
                            .ok_or_else(|| invalid(entry.id, end))?;
                        pieces = Some(converted);
                    }
                    let body = pieces.as_mut().expect("converted row-piece receipt");
                    piece.top = height;
                    has_body = true;
                    height = finite_add(height, finite_add(piece.height, rule));
                    let last = piece.last;
                    body.push(piece);
                    if !last {
                        next_partial = Some(next);
                        break;
                    }
                    end += 1;
                    if let Some(row) = rows.get(end) {
                        current =
                            RowProgress::new(end, row).ok_or_else(|| invalid(entry.id, end))?;
                    }
                }
            }
        }
        let partial_emitted = pieces
            .as_ref()
            .is_some_and(|pieces| pieces.last().is_some_and(|piece| !piece.last));
        if has_body {
            // Commit the successful trial only after all EACH fit decisions.
            if slices.is_empty() {
                page_progress.before = opening;
            }
            page_progress.minimum_fallbacks.extend(minimum_fallbacks);
            page_progress
                .alignment_fallbacks
                .extend(alignment_fallbacks);
            page_progress.after = next_partial
                .as_ref()
                .filter(|state| state.started())
                .map(|state| (entry.id, TableProgress::Ordinary(state.clone())));
            slices.push(BlockSlice {
                source_start: 0,
                block: entry.id,
                first_line: 0,
                line_count: 0,
                table_rows: Some(first..end + usize::from(partial_emitted)),
                repeated_table_rows: repeat.then_some(0..headers),
                table_pieces: pieces,
                leading,
                trailing: 0.0,
                height,
                column: *current_column,
            });
            geometry.record_flow_layout(slices.last().expect("emitted table"), prepared.as_ref());
            *column_remaining -= finite_add(leading, height);
        }
        progress = next_partial;
        first = end;
        if first < rows.len() {
            // Current source is unchanged on a failed fit. A fresh destination
            // without a prefix must advance, overflow once, or fail typed.
            if force_page {
                if !slices.is_empty() {
                    geometry.finish(
                        PageAssignment::new(
                            std::mem::take(slices),
                            block_gap,
                            std::mem::take(page_progress),
                        ),
                        pages,
                    )?;
                }
                *current_column = 0;
                *column_remaining = 0.0;
            } else {
                advance_column(
                    current_column,
                    column_remaining,
                    geometry,
                    col_count,
                    slices,
                    pages,
                    block_gap,
                    page_progress,
                )?;
            }
            boundary = ParagraphBoundary::Soft;
        }
    }
    Ok(())
}
