//! Merged originals use the existing serial row and native cell cursors.
use super::table_flow::{full_piece, whole_span, TablePageProgress, TableProgress};
use super::table_pieces::{
    advance_cell, plan_row_at_page, CellAdvanceContext, CellPhase, CellProgress, RowPlan,
    RowProgress, TableCellBand, TableCellPiece, TableRowPiece, NATIVE_LINE_FIT_EPSILON,
};
use super::{
    advance_column, column_has_content, finite_add, BlockLayout, BlockSlice, CarveGeometry,
    PageAssignment, PageRegionLayoutError, ParagraphBoundary, TableRowLayout,
};

use openapp_model::CellAddr;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SpanProgress {
    addr: CellAddr,
    end: usize,
    cursor: CellProgress,
    started: bool,
    painted_height_bits: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct MergedProgress {
    first: usize,
    end: usize,
    row: usize,
    normal: RowProgress,
    spans: Vec<SpanProgress>,
    started: bool,
}
fn normal_row(source: &TableRowLayout) -> TableRowLayout {
    let mut row = source.clone();
    for cell in &mut row.cells {
        if cell.is_covered() || cell.span.is_some_and(|span| span.rows > 1) {
            cell.paras.clear();
            cell.content_height = 0.0;
            cell.content_origin = 0.0;
            // The original merged band owns its decoration once. A cleared
            // ordinary-row placeholder cannot charge that inset a second time.
            cell.props.insets = crate::DocCellInsets::all(0.0);
        }
    }
    row
}
impl MergedProgress {
    fn new(rows: &[TableRowLayout], first: usize) -> Option<Self> {
        let mut end = first.checked_add(1)?;
        let mut at = first;
        let mut spans = Vec::new();
        while at < end {
            for (col, cell) in rows.get(at)?.cells.iter().enumerate() {
                if let Some(span) = cell.span.filter(|span| !span.covered && span.rows > 1) {
                    let stop = (span.anchor.row as usize).checked_add(span.rows as usize)?;
                    if stop > rows.len() {
                        return None;
                    }
                    end = end.max(stop);
                    spans.push(SpanProgress {
                        addr: CellAddr::new(at as u32, col as u32),
                        end: stop,
                        cursor: CellProgress::new(cell),
                        started: false,
                        painted_height_bits: 0.0_f32.to_bits(),
                    });
                }
            }
            at += 1;
        }
        let normal = RowProgress::new(first, &normal_row(rows.get(first)?))?;
        Some(Self {
            first,
            end,
            row: first,
            normal,
            spans,
            started: false,
        })
    }
    fn flow_windows(
        &self,
        rows: &[TableRowLayout],
    ) -> Option<Vec<crate::doc_layout::CellSourceWindow>> {
        let mut windows = self.normal.flow_windows(&normal_row(rows.get(self.row)?))?;
        for span in &self.spans {
            let cell = rows
                .get(span.addr.row as usize)?
                .cells
                .get(span.addr.col as usize)?;
            if let Some(window) =
                span.cursor
                    .flow_window(span.addr.row as usize, span.addr.col as usize, cell)?
            {
                windows.push(window);
            }
        }
        Some(windows)
    }
    fn rebase_flow_lines(&mut self, rows: &[TableRowLayout]) {
        self.normal.rebase_flow_lines(&normal_row(&rows[self.row]));
        for span in &mut self.spans {
            span.cursor
                .rebase_flow_lines(&rows[span.addr.row as usize].cells[span.addr.col as usize]);
        }
    }
    fn fallback_started(&self, before: &Self) -> bool {
        self.spans.iter().zip(&before.spans).any(|(after, before)| {
            after.cursor.alignment_overflow.is_some() && before.cursor.alignment_overflow.is_none()
        })
    }
}
struct SpanTrial {
    index: usize,
    at: usize,
    height: f32,
    piece: TableCellPiece,
    next: SpanProgress,
    page_break: bool,
}
struct SpanBudget {
    paper: f32,
    fresh_inner: f32,
    fresh: bool,
    to_paper: bool,
    page_start: bool,
}
fn span_trial(
    rows: &[TableRowLayout],
    state: &MergedProgress,
    index: usize,
    pieces: &[TableRowPiece],
    budget: SpanBudget,
) -> Option<Option<SpanTrial>> {
    let SpanBudget {
        paper,
        fresh_inner,
        fresh,
        to_paper: extend_to_paper,
        page_start,
    } = budget;
    let original = state.spans.get(index)?;
    let start = original.addr.row as usize;
    let Some(at) = pieces
        .iter()
        .position(|piece| piece.row >= start && piece.row < original.end)
    else {
        return Some(None);
    };
    let last = pieces
        .iter()
        .rposition(|piece| piece.row >= start && piece.row < original.end)?;
    let top = pieces[at].top;
    let bottom = if extend_to_paper {
        paper
    } else {
        finite_add(pieces[last].top, pieces[last].height).min(paper)
    };
    let cell = rows.get(start)?.cells.get(original.addr.col as usize)?;
    let available = bottom - top - cell.vertical_inset();
    let advance = advance_cell(
        cell,
        original.cursor,
        available.max(0.0),
        (fresh_inner - cell.vertical_inset()).max(0.0),
        CellAdvanceContext {
            fresh_body: fresh && at == 0,
            continuing: original.started,
            terminal_overflow: false,
            page_start: Some(page_start && at == 0),
        },
        NATIVE_LINE_FIT_EPSILON,
    )?;
    let mut next = original.clone();
    next.cursor = advance.next;
    next.started |= advance.next != original.cursor;
    Some(Some(SpanTrial {
        index,
        at,
        height: finite_add(advance.height, cell.vertical_inset()),
        piece: TableCellPiece {
            cell: original.addr,
            band: Some(TableCellBand {
                top: 0.0,
                height: 0.0,
                source_y: f32::from_bits(original.painted_height_bits),
                first: !original.started,
                last: false,
            }),
            paragraphs: advance.paragraphs,
        },
        next,
        page_break: advance.page_break,
    }))
}
enum GroupPlan {
    NeedsFresh,
    NeedsFreshPage,
    Emit(Box<GroupEmission>),
}
struct GroupEmission {
    pieces: Vec<TableRowPiece>,
    height: f32,
    next: Option<MergedProgress>,
    minimum: Vec<RowProgress>,
    alignment: Vec<RowProgress>,
    span_fallback: Option<MergedProgress>,
    page_break: bool,
}
/// One physical column trial. Ordinary row stories are strictly serial. Every
/// span trial is rerun from the SAME column-initial cursor over the growing
/// continuous band; only the final trial commits its native source windows.
#[allow(clippy::too_many_arguments)]
fn plan_group(
    rows: &[TableRowLayout],
    initial: &MergedProgress,
    budget: f32,
    fresh_budget: f32,
    keep_budget: f32,
    fresh: bool,
    page_start: bool,
    rule: f32,
) -> Option<GroupPlan> {
    let mut state = initial.clone();
    let mut pieces = Vec::new();
    let mut height = 0.0;
    let mut force_page = false;
    let mut ordinary_native = false;
    let mut minimum = Vec::new();
    let mut alignment = Vec::new();
    let fresh_inner = fresh_budget - rule;
    while state.row < state.end {
        let row = normal_row(rows.get(state.row)?);
        let before = state.normal.clone();
        if !row.can_split
            && !before.started()
            && finite_add(row.height, rule) <= keep_budget
            && finite_add(row.height, rule) > budget - height
        {
            break; // A fitting ordinary original row retains its keep within the span group.
        }
        let plan = plan_row_at_page(
            &row,
            &before,
            budget - height - rule - row.vertical_inset(),
            fresh_inner - row.vertical_inset(),
            fresh && pieces.is_empty(),
            page_start && pieces.is_empty(),
            NATIVE_LINE_FIT_EPSILON,
        )?;
        let (mut piece, next) = match plan {
            RowPlan::NeedsFreshColumn => break,
            RowPlan::NeedsFreshPage => {
                force_page = true;
                break;
            }
            RowPlan::Finished(next) => {
                // A normal story already finished on an earlier column while
                // this actual last original row still carries a span tail.
                (
                    TableRowPiece {
                        row: state.row,
                        top: 0.0,
                        source_y: before.painted_height(),
                        height: row.vertical_inset(),
                        cells: row
                            .cells
                            .iter()
                            .enumerate()
                            .filter(|(_, cell)| {
                                !cell.is_covered() && cell.span.is_none_or(|span| span.rows == 1)
                            })
                            .map(|(column, _)| {
                                Some(TableCellPiece {
                                    cell: CellAddr::new(
                                        u32::try_from(state.row).ok()?,
                                        u32::try_from(column).ok()?,
                                    ),
                                    band: None,
                                    paragraphs: Vec::new(),
                                })
                            })
                            .collect::<Option<Vec<_>>>()?,
                        first: false,
                        last: true,
                    },
                    next,
                )
            }
            RowPlan::Emit {
                piece,
                next,
                page_break,
            } => {
                force_page |= page_break;
                (piece, next)
            }
        };
        ordinary_native |= next.native_advanced(&before, &row);
        if next.minimum_fallback_completed() && !before.minimum_fallback_completed() {
            minimum.push(next.clone());
        }
        if next.alignment_fallback_started(&before) {
            alignment.push(next.clone());
        }
        piece.top = height;
        piece.cells.retain(|cell| {
            rows[cell.cell.row as usize].cells[cell.cell.col as usize]
                .span
                .is_none_or(|span| !span.covered && span.rows == 1)
        });
        let normal_complete = next.complete();
        state.normal = next;
        pieces.push(piece);
        // Ending spans may extend ONLY their final original row, using the
        // actual parent paper budget. Never consume another peer's overflow.
        let current = pieces.len() - 1;
        for index in 0..initial.spans.len() {
            if initial.spans[index].end == state.row + 1 {
                if let Some(trial) = span_trial(
                    rows,
                    initial,
                    index,
                    &pieces,
                    SpanBudget {
                        paper: budget - rule,
                        fresh_inner,
                        fresh,
                        to_paper: true,
                        page_start,
                    },
                )? {
                    let needed = finite_add(pieces[trial.at].top, trial.height);
                    let row_top = pieces[current].top;
                    pieces[current].height =
                        pieces[current].height.max((needed - row_top).max(0.0));
                }
            }
        }
        height = finite_add(
            pieces[current].top,
            finite_add(pieces[current].height, rule),
        );
        let mut ending_complete = true;
        for index in 0..initial.spans.len() {
            if initial.spans[index].end == state.row + 1 {
                let trial = span_trial(
                    rows,
                    initial,
                    index,
                    &pieces,
                    SpanBudget {
                        paper: budget - rule,
                        fresh_inner,
                        fresh,
                        to_paper: false,
                        page_start,
                    },
                )??;
                force_page |= trial.page_break;
                ending_complete &= trial.next.cursor.phase == CellPhase::Complete;
            }
        }
        pieces[current].last = normal_complete && ending_complete;
        if !pieces[current].last {
            break;
        }
        state.row += 1;
        if state.row < state.end {
            state.normal = RowProgress::new(state.row, &normal_row(rows.get(state.row)?))?;
        }
        if height >= budget {
            break;
        }
    }
    if pieces.is_empty() {
        return Some(if force_page {
            GroupPlan::NeedsFreshPage
        } else {
            GroupPlan::NeedsFresh
        });
    }
    let mut span_native = false;
    let mut unfinished_span = false;
    let mut trials = Vec::new();
    for index in 0..initial.spans.len() {
        if let Some(trial) = span_trial(
            rows,
            initial,
            index,
            &pieces,
            SpanBudget {
                paper: budget - rule,
                fresh_inner,
                fresh,
                to_paper: false,
                page_start,
            },
        )? {
            force_page |= trial.page_break;
            span_native |= trial.next.cursor != initial.spans[index].cursor;
            unfinished_span |= initial.spans[index].cursor.phase != CellPhase::Complete;
            state.spans[trial.index] = trial.next.clone();
            trials.push(trial);
        }
    }
    // An anchor's own overflow retains its complete native extent. Only the
    // physical allocation grows here; every peer trial above used PAPER.
    let last_row = pieces.last()?.row;
    let required = trials
        .iter()
        .filter(|trial| initial.spans[trial.index].end > last_row)
        .map(|trial| finite_add(pieces[trial.at].top, trial.height))
        .reduce(f32::max)
        .unwrap_or(0.0);
    if let Some(last) = pieces.last_mut() {
        last.height = last.height.max((required - last.top).max(0.0));
        height = finite_add(last.top, finite_add(last.height, rule));
    }
    for mut trial in trials {
        let span = &initial.spans[trial.index];
        let last = pieces
            .iter()
            .rposition(|piece| piece.row >= span.addr.row as usize && piece.row < span.end)?;
        let bottom = finite_add(pieces[last].top, pieces[last].height);
        let first = trial.piece.band.expect("native span trial band").first;
        let complete = trial.next.cursor.phase == CellPhase::Complete
            && pieces[last].last
            && pieces[last].row + 1 >= span.end;
        trial.piece.band = Some(TableCellBand {
            top: 0.0,
            height: (bottom - pieces[trial.at].top).max(0.0),
            source_y: f32::from_bits(span.painted_height_bits),
            first,
            last: complete,
        });
        pieces[trial.at].cells.push(trial.piece);
    }
    // Minimum/padding alone cannot justify a fragment whose real span did
    // not advance. Positive canonical alignment debt IS source progress.
    if unfinished_span && !span_native && !ordinary_native {
        return Some(if force_page {
            GroupPlan::NeedsFreshPage
        } else {
            GroupPlan::NeedsFresh
        });
    }
    // Paint-only phases are finalized after all existing native progress
    // proofs and after merged spans extend their accepted physical bands.
    for piece in &pieces {
        if piece.row == state.normal.row() {
            state
                .normal
                .set_painted_height(finite_add(piece.source_y, piece.height));
        }
        for cell in &piece.cells {
            if let Some(band) = cell.band
                && let Some(span) = state.spans.iter_mut().find(|span| span.addr == cell.cell)
            {
                span.painted_height_bits = finite_add(band.source_y, band.height).to_bits();
            }
        }
    }
    state.started = true;
    for piece in &mut pieces {
        piece
            .cells
            .sort_by_key(|cell| (cell.cell.row, cell.cell.col));
    }
    let span_fallback = state.fallback_started(initial).then_some(state.clone());
    let next = (state.row < state.end).then_some(state);
    Some(GroupPlan::Emit(Box::new(GroupEmission {
        pieces,
        height,
        next,
        minimum,
        alignment,
        span_fallback,
        page_break: force_page,
    })))
}
fn full_group(
    rows: &[TableRowLayout],
    state: &MergedProgress,
    top: f32,
    rule: f32,
) -> Option<Vec<TableRowPiece>> {
    let mut pieces = Vec::new();
    let mut y = top;
    for (row, source) in rows.iter().enumerate().take(state.end).skip(state.first) {
        let mut piece = full_piece(row, source, y)?;
        piece
            .cells
            .retain(|cell| !source.cells[cell.cell.col as usize].is_covered());
        y = finite_add(y, finite_add(piece.height, rule));
        pieces.push(piece);
    }
    for at in 0..pieces.len() {
        let bands: Vec<_> = pieces[at]
            .cells
            .iter()
            .filter_map(|cell| {
                let span = rows[cell.cell.row as usize].cells[cell.cell.col as usize]
                    .span
                    .filter(|span| span.rows > 1)?;
                let end = span.anchor.row as usize + span.rows as usize;
                let last = pieces
                    .iter()
                    .rposition(|piece| piece.row >= span.anchor.row as usize && piece.row < end)?;
                Some((
                    cell.cell,
                    finite_add(pieces[last].top, pieces[last].height) - pieces[at].top,
                ))
            })
            .collect();
        for cell in &mut pieces[at].cells {
            if let Some((_, height)) = bands.iter().find(|(addr, _)| *addr == cell.cell) {
                cell.band = Some(TableCellBand {
                    top: 0.0,
                    height: *height,
                    source_y: 0.0,
                    first: true,
                    last: true,
                });
            }
        }
    }
    Some(pieces)
}
#[allow(clippy::too_many_arguments)]
pub(super) fn place_merged_table(
    entry: &BlockLayout,
    rows: &[TableRowLayout],
    mut boundary: ParagraphBoundary,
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
    // The grid-line stride the rows were laid out with (hunt U5-19).
    let rule = entry.table_rule;
    let invalid = |row| PageRegionLayoutError::InvalidTableProgress {
        block: entry.id,
        row,
    };
    let mut first = start_row;
    let mut progress = match seed {
        Some(TableProgress::Merged(state)) => Some(state),
        None => None,
        Some(TableProgress::Ordinary(_)) => return Err(invalid(first)),
    };
    if first > 0 || progress.is_some() {
        boundary = ParagraphBoundary::Soft;
    }
    let headers = (entry.table_header_rows as usize).min(rows.len());
    let transition = entry.transition.with_block_gap(block_gap);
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
                .flow_windows(previous_rows)
                .ok_or_else(|| invalid(first))?,
            None => Vec::new(),
        };
        let width = geometry.flow_width(*current_column, pages.len())?;
        if width != prepared_width
            && let Some(next) = geometry.flow_source(
                entry.id,
                &crate::doc_layout::NativeFlowWindow::Table(windows),
                *current_column,
                pages.len(),
            )?
        {
            if let Some(progress) = progress.as_mut() {
                let super::BlockLayoutKind::Table(rows) = &next.kind else {
                    return Err(invalid(first));
                };
                progress.rebase_flow_lines(rows);
            }
            prepared = Some(next);
            prepared_width = width;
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
        let mut state = progress
            .take()
            .or_else(|| MergedProgress::new(rows, first))
            .ok_or_else(|| invalid(first))?;
        if state.row != first {
            return Err(invalid(first));
        }
        let prefix = if headers > 0 && headers < rows.len() && first >= headers {
            whole_span(rows, 0, headers, 0.0, rule) - rule
        } else {
            0.0
        };
        let repeat = if prefix > 0.0 {
            let group_height = whole_span(rows, state.first, state.end, 0.0, rule) - rule;
            let next = &rows[state.row];
            if !next.can_split
                && !state.normal.started()
                && next.height + 2.0 * rule <= content_height
                && next.height + 2.0 * rule + prefix > content_height
            {
                false
            } else if !state.started && group_height + rule + prefix <= content_height {
                true
            } else if !state.started
                && rows[state.first..state.end]
                    .iter()
                    .any(|row| !row.can_split)
                && group_height + rule <= content_height
            {
                false
            } else {
                matches!(plan_group(rows,&state,content_height-rule-prefix,
                content_height-rule-prefix,geometry.maximum_fresh_height(pages.len())-rule,false,false,rule).ok_or_else(||invalid(first))?,
                GroupPlan::Emit(plan)if plan.height+rule+prefix<=content_height+NATIVE_LINE_FIT_EPSILON)
            }
        } else {
            false
        };
        let base = finite_add(rule, if repeat { prefix } else { 0.0 });
        let leading = transition.leading(boundary, None);
        let mut height = base;
        let mut body = Vec::new();
        let opening = state
            .started
            .then_some((entry.id, TableProgress::Merged(state.clone())));
        let mut force_page = false;
        let mut pending = None;
        let mut minimum = Vec::new();
        let mut alignment = Vec::new();
        let mut fallback = Vec::new();
        while state.row < rows.len() {
            let group_height = whole_span(rows, state.first, state.end, 0.0, rule) - rule;
            let whole = finite_add(height, group_height);
            let unsplittable = rows[state.first..state.end]
                .iter()
                .any(|row| !row.can_split);
            let has_page_break = rows[state.first..state.end]
                .iter()
                .flat_map(|row| &row.cells)
                .flat_map(|cell| &cell.paras)
                .any(|paragraph| paragraph.transition.pagination().page_break_before);
            let before_notes = geometry.height(pages.len())?;
            let whole_admitted =
                if !state.started && !has_page_break && whole <= *column_remaining - leading {
                    if geometry.notes.is_none() {
                        true
                    } else {
                        let mut whole_body = body.clone();
                        whole_body.extend(
                            full_group(rows, &state, height, rule)
                                .ok_or_else(|| invalid(state.row))?,
                        );
                        let trial = BlockSlice::new(entry.id)
                            .with_table_rows(Some(
                                whole_body.first().map_or(state.row, |piece| piece.row)..state.end,
                            ))
                            .with_table_pieces(Some(whole_body))
                            .with_repeated_table_rows(repeat.then_some(0..headers))
                            .with_leading(leading)
                            .with_height(whole)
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
                body.extend(
                    full_group(rows, &state, height, rule).ok_or_else(|| invalid(state.row))?,
                );
                height = whole;
                first = state.end;
            } else {
                if unsplittable
                    && !state.started
                    && !has_page_break
                    && group_height + rule <= geometry.maximum_fresh_height(pages.len())
                    && geometry.minimum_table_note_reserve(entry.id, state.first, state.end)? == 0.0
                {
                    pending = Some(state);
                    break;
                }
                let fresh =
                    body.is_empty() && !column_has_content(slices, *current_column) && !repeat;
                let page_start = *current_column == 0 && slices.is_empty() && body.is_empty();
                let note_minimum =
                    geometry.minimum_table_note_reserve(entry.id, state.first, state.end)?;
                match plan_group(
                    rows,
                    &state,
                    *column_remaining - leading - height - note_minimum,
                    content_height - base,
                    geometry.maximum_fresh_height(pages.len()) - rule,
                    fresh,
                    page_start,
                    rule,
                )
                .ok_or_else(|| invalid(state.row))?
                {
                    GroupPlan::NeedsFresh => {
                        if fresh && geometry.maximum_fresh_height(pages.len()) <= content_height {
                            return Err(invalid(state.row));
                        }
                        pending = Some(state);
                        break;
                    }
                    GroupPlan::NeedsFreshPage => {
                        if page_start {
                            return Err(invalid(state.row));
                        }
                        force_page = true;
                        pending = Some(state);
                        break;
                    }
                    GroupPlan::Emit(plan) => {
                        let GroupEmission {
                            mut pieces,
                            height: used,
                            next,
                            minimum: mins,
                            alignment: aligns,
                            span_fallback,
                            page_break,
                        } = *plan;
                        for piece in &mut pieces {
                            piece.top = finite_add(height, piece.top);
                        }
                        if geometry.notes.is_some() {
                            let mut candidate = body.clone();
                            candidate.extend(pieces.clone());
                            let trial = BlockSlice::new(entry.id)
                                .with_table_rows(Some(
                                    candidate.first().map_or(state.row, |piece| piece.row)
                                        ..candidate
                                            .last()
                                            .map_or(state.row + 1, |piece| piece.row + 1),
                                ))
                                .with_table_pieces(Some(candidate))
                                .with_repeated_table_rows(repeat.then_some(0..headers))
                                .with_leading(leading)
                                .with_height(finite_add(height, used))
                                .with_column(*current_column);
                            let before_notes = geometry.height(pages.len())?;
                            if !geometry.admit_table_notes(
                                prepared.as_deref().unwrap_or(entry),
                                &trial,
                                slices,
                                pages.len(),
                                block_gap,
                            )? {
                                if page_start && !geometry.has_note_content() {
                                    return Err(invalid(state.row));
                                }
                                pending = Some(state);
                                break;
                            }
                            *column_remaining -= before_notes - geometry.height(pages.len())?;
                        }
                        force_page |= page_break;
                        body.extend(pieces);
                        height = finite_add(height, used);
                        minimum.extend(mins);
                        alignment.extend(aligns);
                        if let Some(event) = span_fallback {
                            fallback.push((entry.id, event));
                        }
                        if let Some(next) = next {
                            first = next.row;
                            pending = Some(next);
                            break;
                        }
                        first = state.end;
                    }
                }
            }
            if first >= rows.len() {
                break;
            }
            state = MergedProgress::new(rows, first).ok_or_else(|| invalid(first))?;
        }
        if !body.is_empty() {
            let first_row = body[0].row;
            let end = body.last().ok_or_else(|| invalid(first))?.row + 1;
            if slices.is_empty() {
                page_progress.before = opening;
            }
            page_progress
                .minimum_fallbacks
                .extend(minimum.into_iter().map(|state| (entry.id, state)));
            page_progress
                .alignment_fallbacks
                .extend(alignment.into_iter().map(|state| (entry.id, state)));
            page_progress.merged_fallbacks.extend(fallback);
            page_progress.after = pending
                .as_ref()
                .filter(|state| state.started)
                .map(|state| (entry.id, TableProgress::Merged(state.clone())));
            slices.push(BlockSlice {
                source_start: 0,
                block: entry.id,
                first_line: 0,
                line_count: 0,
                table_rows: Some(first_row..end),
                repeated_table_rows: repeat.then_some(0..headers),
                table_pieces: Some(body),
                leading,
                trailing: 0.0,
                height,
                column: *current_column,
            });
            geometry.record_flow_layout(
                slices.last().expect("emitted merged original"),
                prepared.as_ref(),
            );
            *column_remaining -= finite_add(leading, height);
        }
        if let Some(state) = pending {
            first = state.row;
            progress = Some(state);
        }
        if first < rows.len() {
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
