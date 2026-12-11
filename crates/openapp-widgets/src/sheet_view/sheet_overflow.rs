//! Horizontal text overflow is paint-only; tracks, editors and AX stay cell-sized.
use super::*;

pub(super) struct CellText {
    paragraph: Rc<openapp_text::LaidOutParagraph>,
    text_origin: CommittedPoint,
    content: Rect,
    clip: Rect,
    ink_left: f32,
    ink_right: f32,
    text_ink: openapp_paint::Color,
    can_overflow: bool,
    overflowed: bool,
}
struct PaintCell {
    addr: CellAddr,
    rect: Rect,
    look: SheetCellPresentation,
    borders: crate::SheetCellBorders,
    selected: bool,
    editing: bool,
    text: Option<CellText>,
}

impl SheetView {
    pub(super) fn prepare_cell_text(
        &self,
        ctx: &PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        addr: CellAddr,
        cell_rect: Rect,
        presentation: &SheetCellPresentation,
        borders: &crate::SheetCellBorders,
    ) -> Option<CellText> {
        if self.editing_addr() == Some(addr) || presentation.hide_value {
            return None;
        }
        let Some(CellContent::Value(value)) = self.model.cell(addr) else {
            return None;
        };
        let text = self.cell_display(&value);
        if text.is_empty() {
            return None;
        }
        let cell = frame.cell;
        let mut text_style = ctx.theme.clone();
        if let Some(family) = &presentation.font_family {
            text_style.font_family = family.to_string();
        }
        if let Some(weight) = presentation.font_weight {
            text_style.font_weight = weight;
        }
        if let Some(style) = presentation.font_style {
            text_style.font_style = style;
        }
        let text_ink = presentation
            .color
            .map(|c| c.resolve(ctx.app_theme()))
            .unwrap_or(cell.ink);
        let content = openapp_geo::ContentInsets::new(sheet_actions::action_padding(
            border_content_padding(borders, presentation.border_padding, cell.padding),
            self.cell_actions.as_ref(),
            addr,
        ))
        .content_rect(cell_rect);
        let font_size = presentation
            .font_size
            .filter(|n| n.is_finite() && *n > 0.0)
            .map(|n| n.clamp(4.0, 512.0))
            .unwrap_or_else(|| self.cell_font_size.get());
        let fitted_paragraph = presentation.fit_text.as_ref().and_then(|policy| {
            let measure = |candidate: &str| {
                crate::typography::shared_content_paragraph(
                    &text_style,
                    ctx.direction,
                    candidate,
                    font_size,
                    text_ink,
                )
            };
            let mut fits =
                |candidate: &str| measure(candidate).intrinsic_size().width <= content.size.width;
            let candidate = policy(&mut fits)?;
            let paragraph = measure(&candidate);
            (paragraph.intrinsic_size().width <= content.size.width).then_some(paragraph)
        });
        let wrapping = !presentation.numeric && (presentation.wrap || text.contains(['\n', '\r']));
        let paragraph = if let Some(paragraph) = fitted_paragraph {
            paragraph
        } else if wrapping {
            Rc::new(crate::typography::wrapped_content_paragraph(
                &text_style,
                ctx.direction,
                &text,
                font_size,
                text_ink,
                if presentation.wrap {
                    content.size.width
                } else {
                    f32::INFINITY
                },
            ))
        } else {
            crate::typography::shared_content_paragraph(
                &text_style,
                ctx.direction,
                &text,
                font_size,
                text_ink,
            )
        };
        let numeric = matches!(value, CellValue::Int(_) | CellValue::Float(_));
        let horizontal = match presentation.alignment {
            SheetCellAlignment::Center => 1,
            SheetCellAlignment::Start => {
                if ctx.direction.is_rtl() {
                    2
                } else {
                    0
                }
            }
            SheetCellAlignment::End => {
                if ctx.direction.is_rtl() {
                    0
                } else {
                    2
                }
            }
            SheetCellAlignment::Automatic => {
                if numeric != ctx.direction.is_rtl() {
                    2
                } else {
                    0
                }
            }
        };
        let alignment = match (presentation.vertical_alignment, horizontal) {
            (SheetCellVerticalAlignment::Top, 0) => Alignment::TopLeft,
            (SheetCellVerticalAlignment::Top, 1) => Alignment::TopCenter,
            (SheetCellVerticalAlignment::Top, _) => Alignment::TopRight,
            (SheetCellVerticalAlignment::Bottom, 0) => Alignment::BottomLeft,
            (SheetCellVerticalAlignment::Bottom, 1) => Alignment::BottomCenter,
            (SheetCellVerticalAlignment::Bottom, _) => Alignment::BottomRight,
            (_, 0) => Alignment::CenterLeft,
            (_, 1) => Alignment::Center,
            (_, _) => Alignment::CenterRight,
        };
        // Keep the legacy full-height centre band for inherited
        // one-line cells; explicit text layouts use padded bounds.
        let band = if !wrapping
            && presentation.font_size.is_none()
            && presentation.vertical_alignment == SheetCellVerticalAlignment::Middle
            && presentation.borders.is_none()
            && presentation.border_padding.is_none()
        {
            Rect::new(
                content.origin.x,
                cell_rect.origin.y,
                content.size.width,
                cell_rect.size.height,
            )
        } else {
            content
        };
        let legacy_band = !wrapping
            && presentation.font_size.is_none()
            && presentation.vertical_alignment == SheetCellVerticalAlignment::Middle
            && presentation.borders.is_none()
            && presentation.border_padding.is_none();
        let text_origin = paragraph.origin_in(
            self.place_visual(band),
            if legacy_band {
                TextBox::CapBand
            } else {
                TextBox::Advance
            },
            alignment,
        );

        let width = paragraph.intrinsic_size().width;
        let logical_horizontal = if ctx.direction.is_rtl() {
            2 - horizontal
        } else {
            horizontal
        };
        let ink_left = content.origin.x
            + match logical_horizontal {
                0 => 0.,
                1 => (content.size.width - width) * 0.5,
                _ => content.size.width - width,
            };
        Some(CellText {
            paragraph,
            text_origin,
            content,
            clip: cell_rect,
            ink_left,
            ink_right: ink_left + width,
            text_ink,
            can_overflow: matches!(value, CellValue::Text(_))
                && !presentation.numeric
                && !presentation.wrap
                && presentation.text_overflow != Some(false),
            overflowed: false,
        })
    }

    pub(super) fn paint_cell_text(
        &self,
        ctx: &mut PaintCtx<'_>,
        text: &CellText,
        look: &SheetCellPresentation,
    ) {
        ctx.painter.save();
        ctx.painter.clip_rect(self.place_visual(text.clip));
        // not-a-boxed-label: the prepared cell text carries the actual Paragraph::origin_in result from cell_text; this helper only clips/submits it, including overflow across empty cells.
        ctx.painter
            .draw_paragraph(&*text.paragraph, text.text_origin);
        if look.underline != openapp_paint::ParagraphUnderline::None || look.strikethrough {
            let mut area = text.content;
            if text.overflowed {
                let left = area.origin.x.min(text.ink_left).max(text.clip.origin.x);
                let right = (area.origin.x + area.size.width)
                    .max(text.ink_right)
                    .min(text.clip.origin.x + text.clip.size.width);
                area.origin.x = left;
                area.size.width = (right - left).max(0.);
            }
            for stroke in openapp_paint::paragraph_decoration_rects(
                text.paragraph.decoration_lines(),
                look.underline,
                look.strikethrough,
                text.text_origin,
                self.place_visual(area),
            ) {
                ctx.painter.fill_rect(stroke, &Paint::Solid(text.text_ink));
            }
        }
        ctx.painter.restore();
    }

    // Physical border projection is shared by ordinary cells and the one
    // merged-cell owner. Each call visits only the current visible pane tracks.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_cell_borders(
        &self,
        ctx: &mut PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        grid: &VisibleGrid,
        clip: Rect,
        addr: CellAddr,
        cell_rect: Rect,
        borders: &crate::SheetCellBorders,
    ) {
        let (row, col) = (addr.row as usize, addr.col as usize);
        let cell = frame.cell;
        // Physical perimeter segments stay inside their logical union.
        // Neighboring cells resolve the same shared edge, with one
        // right/bottom owner. Work visits visible tracks only.
        let rows = self.rows.borrow();
        let cols = self.cols.borrow();
        let first_row = rows.next_visible(grid.rows.start);
        let first_col = cols.next_visible(grid.cols.start);
        if let Some(span) = self.span_at(addr) {
            if let Some((r0, c0, r1, c1)) = span_visible_bounds(span, &rows, &cols) {
                let leading_top =
                    first_row == Some(r0) && !(self.frozen.rows > 0 && r0 == self.frozen.rows);
                let leading_left =
                    first_col == Some(c0) && !(self.frozen.cols > 0 && c0 == self.frozen.cols);
                for c in cols.visible_indices(
                    c0.max(grid.cols.start)..(c1.saturating_add(1)).min(grid.cols.end),
                ) {
                    for (r, side, enabled) in [
                        (r0, crate::sheet_borders::Side::Top, leading_top),
                        (r1, crate::sheet_borders::Side::Bottom, true),
                    ] {
                        if !enabled {
                            continue;
                        }
                        let segment = Rect {
                            origin: CommittedPoint::new(
                                cell_rect.origin.x + cols.offset_of(c) - cols.offset_of(col),
                                cell_rect.origin.y,
                            ),
                            size: Size {
                                width: cols.extent_of(c),
                                height: cell_rect.size.height,
                            },
                        };
                        let physical = resolved_physical_borders(
                            self.cell_presentation.as_ref(),
                            &self.model,
                            &rows,
                            &cols,
                            CellAddr::new(r as u32, c as u32),
                            None,
                            self.may_merge(),
                        );
                        let edge = match side {
                            crate::sheet_borders::Side::Top => physical.top,
                            _ => physical.bottom,
                        };
                        self.paint_border(ctx, edge.as_ref(), segment, clip, side, cell.ink);
                    }
                }
                for r in rows.visible_indices(
                    r0.max(grid.rows.start)..(r1.saturating_add(1)).min(grid.rows.end),
                ) {
                    for (c, side, enabled) in [
                        (c0, crate::sheet_borders::Side::Left, leading_left),
                        (c1, crate::sheet_borders::Side::Right, true),
                    ] {
                        if !enabled {
                            continue;
                        }
                        let segment = Rect {
                            origin: CommittedPoint::new(
                                cell_rect.origin.x,
                                cell_rect.origin.y + rows.offset_of(r) - rows.offset_of(row),
                            ),
                            size: Size {
                                width: cell_rect.size.width,
                                height: rows.extent_of(r),
                            },
                        };
                        let physical = resolved_physical_borders(
                            self.cell_presentation.as_ref(),
                            &self.model,
                            &rows,
                            &cols,
                            CellAddr::new(r as u32, c as u32),
                            None,
                            self.may_merge(),
                        );
                        let edge = match side {
                            crate::sheet_borders::Side::Left => physical.left,
                            _ => physical.right,
                        };
                        self.paint_border(ctx, edge.as_ref(), segment, clip, side, cell.ink);
                    }
                }
            }
        } else {
            let leading_top =
                first_row == Some(row) && !(self.frozen.rows > 0 && row == self.frozen.rows);
            let leading_left =
                first_col == Some(col) && !(self.frozen.cols > 0 && col == self.frozen.cols);
            for (side, edge) in [
                (crate::sheet_borders::Side::Right, borders.right.as_ref()),
                (crate::sheet_borders::Side::Bottom, borders.bottom.as_ref()),
                (
                    crate::sheet_borders::Side::Top,
                    if leading_top {
                        borders.top.as_ref()
                    } else {
                        None
                    },
                ),
                (
                    crate::sheet_borders::Side::Left,
                    if leading_left {
                        borders.left.as_ref()
                    } else {
                        None
                    },
                ),
            ] {
                self.paint_border(ctx, edge, cell_rect, clip, side, cell.ink);
            }
        }
        drop(cols);
        drop(rows);
    }

    // Explicit geometry/state keeps the legacy and staged paint paths identical.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_cell_edges(
        &self,
        ctx: &mut PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        grid: &VisibleGrid,
        clip: Rect,
        addr: CellAddr,
        cell_rect: Rect,
        borders: &crate::SheetCellBorders,
        in_selection: bool,
        is_editing_cell: bool,
    ) {
        self.paint_cell_borders(ctx, frame, grid, clip, addr, cell_rect, borders);
        let (row, col) = (addr.row as usize, addr.col as usize);
        let sel = frame.sel;
        // ACTIVE-CELL OUTLINE — the Excel heavy border: four
        // `ACTIVE_OUTLINE_THICKNESS` strips on the active cell's own
        // edges, over everything (last ink in the cell).
        //
        // V02-C: SUPPRESS the outline on the cell under a LIVE in-cell
        // edit (`!is_editing_cell`). The mounted editor is a `TextField`
        // whose ROUNDED-rect chrome (4px corner radius) is the cell's
        // frame while live; a SQUARE outline painted underneath pokes
        // stray blue corner ticks past the rounding (the typing-start
        // artifact the owner saw). The editor owns the cell's appearance
        // while mounted, so the sheet paints no competing outline there.
        let active = sel.active();
        let is_active = (active.row as usize) == row && (active.col as usize) == col;
        if is_active && !is_editing_cell {
            self.paint_active_outline(ctx, cell_rect, frame.outline_paint);
        }
        if in_selection && !is_active && !is_editing_cell {
            self.paint_range_perimeter(ctx, sel, row, col, cell_rect, frame.outline_paint);
        }
    }

    fn overflow_look(&self, addr: CellAddr) -> SheetCellPresentation {
        self.cell_presentation
            .as_ref()
            .map(|project| {
                project(&CellRef {
                    addr,
                    model: &self.model,
                })
            })
            .unwrap_or_default()
    }
    fn overflow_blocks(&self, addr: CellAddr, content: Option<&CellContent>) -> bool {
        self.overflow_look(addr)
            .overflow_occupied
            .unwrap_or(!matches!(content, None | Some(CellContent::Empty)))
    }
    fn overflow_neighbor(&self, row: u32, mut col: u32, before: bool) -> Option<CellAddr> {
        loop {
            let (addr, value) = if before {
                self.model.row_cell_before(row, col)?
            } else {
                self.model.row_cell_after(row, col)?
            };
            col = addr.col;
            if self.overflow_blocks(addr, Some(&value)) {
                return Some(addr);
            }
        }
    }
    /// The columns of `cols` whose cell in `row` a repaint of `damage` (the
    /// widget's paint space) must prepare: each cell `damage` reaches, and,
    /// outward from it on both sides, every cell up to and including the
    /// first that stops overflowing text, since the text of any of those may
    /// run into it. Empty when `damage` reaches no cell of the row.
    fn cells_in_damage(
        &self,
        frame: &QuadrantFrame<'_, '_>,
        row: usize,
        cols: &[usize],
        damage: &[Rect],
    ) -> std::collections::HashSet<u32> {
        // A border or the active cell's outline is drawn on a cell's edge
        // and reaches a little into its neighbour.
        const REACH: f32 = 4.0;
        let mut wanted = std::collections::HashSet::new();
        for &col in cols {
            let rect = self.place_visual(place_at(
                frame.origin,
                frame.grid.logical_cell_rect(row, col),
            ));
            let reached = damage.iter().any(|part| {
                part.origin.x - REACH < rect.origin.x + rect.size.width
                    && rect.origin.x < part.origin.x + part.size.width + REACH
                    && part.origin.y - REACH < rect.origin.y + rect.size.height
                    && rect.origin.y < part.origin.y + part.size.height + REACH
            });
            if reached {
                wanted.insert(col as u32);
            }
        }
        let reached: Vec<u32> = wanted.iter().copied().collect();
        for from in reached {
            for before in [true, false] {
                let mut col = from;
                loop {
                    let next = if before {
                        self.model.row_cell_before(row as u32, col)
                    } else {
                        self.model.row_cell_after(row as u32, col)
                    };
                    let Some((addr, value)) = next else {
                        break;
                    };
                    col = addr.col;
                    let known = !wanted.insert(col);
                    if known || self.overflow_blocks(addr, Some(&value)) {
                        break;
                    }
                }
            }
        }
        wanted
    }

    fn overflow_cell(
        &self,
        ctx: &PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        addr: CellAddr,
        look: Option<SheetCellPresentation>,
    ) -> PaintCell {
        let rect = place_at(
            frame.origin,
            frame
                .grid
                .logical_cell_rect(addr.row as usize, addr.col as usize),
        );
        let look = look.unwrap_or_else(|| self.overflow_look(addr));
        let borders = resolved_borders(
            self.cell_presentation.as_ref(),
            &self.model,
            &self.rows.borrow(),
            &self.cols.borrow(),
            addr,
            look.borders.as_deref(),
            self.may_merge(),
        );
        let selected =
            self.cell_selected(frame.sel, grid_cell(addr.row as usize, addr.col as usize));
        let editing = self.editing_addr() == Some(addr);
        let text = self.prepare_cell_text(ctx, frame, addr, rect, &look, &borders);
        PaintCell {
            addr,
            rect,
            look,
            borders,
            selected,
            editing,
            text,
        }
    }

    pub(super) fn paint_overflow_quadrant(
        &self,
        ctx: &mut PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        grid: &VisibleGrid,
        band: SpaceRect<Local>,
    ) {
        if grid.rows.is_empty() || grid.cols.is_empty() {
            return;
        }
        let clip = Rect {
            origin: CommittedPoint::new(
                frame.content_origin.x + band.origin.x,
                frame.content_origin.y + band.origin.y,
            ),
            size: band.size,
        };
        // Under a damage clip only the cells it can reach are prepared:
        // those whose own rectangle it reaches, and those whose text may run
        // into it. A row it reaches nowhere is skipped whole.
        let visual_clip = self.place_visual(clip);
        let damage = ctx.repaint_rects(visual_clip);
        let everything = damage.iter().any(|part| {
            part.origin.x <= visual_clip.origin.x
                && part.origin.y <= visual_clip.origin.y
                && part.origin.x + part.size.width >= visual_clip.origin.x + visual_clip.size.width
                && part.origin.y + part.size.height
                    >= visual_clip.origin.y + visual_clip.size.height
        });
        let visible_cols: Vec<usize> = self
            .cols
            .borrow()
            .visible_indices(grid.cols.clone())
            .collect();
        let mut skipped_rows = std::collections::HashSet::new();
        let mut cells = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for r in self.rows.borrow().visible_indices(grid.rows.clone()) {
            let wanted =
                (!everything).then(|| self.cells_in_damage(frame, r, &visible_cols, &damage));
            if wanted.as_ref().is_some_and(|wanted| wanted.is_empty()) {
                skipped_rows.insert(r);
                continue;
            }
            for &c in &visible_cols {
                if wanted
                    .as_ref()
                    .is_some_and(|wanted| !wanted.contains(&(c as u32)))
                {
                    continue;
                }
                if self.span_at(CellAddr::new(r as u32, c as u32)).is_some() {
                    continue;
                }
                let addr = self
                    .span_at(CellAddr::new(r as u32, c as u32))
                    .map_or(CellAddr::new(r as u32, c as u32), |s| s.anchor);
                if seen.insert(addr) {
                    cells.push(self.overflow_cell(ctx, frame, addr, None));
                }
            }
        }
        let col_count = self.cols.borrow().count();
        let pane_min = if grid.cols.start < self.frozen.cols {
            0
        } else {
            self.frozen.cols
        };
        let pane_max = if grid.cols.start < self.frozen.cols {
            self.frozen.cols.min(col_count)
        } else {
            col_count
        };
        let mut extra = Vec::new();
        for r in self.rows.borrow().visible_indices(grid.rows.clone()) {
            if skipped_rows.contains(&r) {
                continue;
            }
            for (column, before) in [
                (grid.cols.start as u32, true),
                ((grid.cols.end - 1) as u32, false),
            ] {
                if let Some(addr) = self.overflow_neighbor(r as u32, column, before) {
                    if addr.col as usize >= pane_min
                        && (addr.col as usize) < pane_max
                        && self.cols.borrow().extent_of(addr.col as usize) > 0.
                        && seen.insert(addr)
                    {
                        let look = self.overflow_look(addr);
                        if !look.numeric
                            && !look.wrap
                            && look.text_overflow != Some(false)
                            && self.span_at(addr).is_none()
                            && matches!(
                                self.model.cell(addr),
                                Some(CellContent::Value(CellValue::Text(_)))
                            )
                        {
                            extra.push(self.overflow_cell(ctx, frame, addr, Some(look)));
                        }
                    }
                }
            }
        }
        let needs_spans = cells.iter().chain(extra.iter()).any(|c| {
            c.text.as_ref().is_some_and(|t| {
                t.can_overflow
                    && (t.ink_left < c.rect.origin.x
                        || t.ink_right > c.rect.origin.x + c.rect.size.width)
            })
        });
        let spans = if needs_spans {
            self.model.spans()
        } else {
            Vec::new()
        };
        let actions = self.cell_actions.as_ref().map(|a| a.get());
        let editing = self.editing_addr();
        for cell in cells.iter_mut().chain(extra.iter_mut()) {
            let Some(text) = &mut cell.text else {
                continue;
            };
            if !text.can_overflow
                || self.span_at(cell.addr).is_some()
                || actions
                    .as_ref()
                    .is_some_and(|a| a.get(&cell.addr).is_some())
            {
                continue;
            }
            let own_left = cell.rect.origin.x;
            let own_right = own_left + cell.rect.size.width;
            if text.ink_left >= own_left && text.ink_right <= own_right {
                continue;
            }
            let mut left = pane_min;
            let mut right = pane_max;
            if let Some(a) = self.overflow_neighbor(cell.addr.row, cell.addr.col, true) {
                left = left.max(a.col as usize + 1);
            }
            if let Some(a) = self.overflow_neighbor(cell.addr.row, cell.addr.col, false) {
                right = right.min(a.col as usize);
            }
            for span in &spans {
                let last = span_last(*span);
                if cell.addr.row < span.anchor.row || cell.addr.row > last.row {
                    continue;
                }
                if last.col < cell.addr.col {
                    left = left.max(last.col as usize + 1);
                }
                if span.anchor.col > cell.addr.col {
                    right = right.min(span.anchor.col as usize);
                }
            }
            if let Some(a) = editing.filter(|a| a.row == cell.addr.row) {
                if a.col < cell.addr.col {
                    left = left.max(a.col as usize + 1);
                } else if a.col > cell.addr.col {
                    right = right.min(a.col as usize);
                }
            }
            if let Some(actions) = &actions {
                let (before, after) = actions.row_neighbors(cell.addr);
                if let Some(a) = before {
                    left = left.max(a.col as usize + 1);
                }
                if let Some(a) = after {
                    right = right.min(a.col as usize);
                }
            }
            let cols = self.cols.borrow();
            let x0 = (own_left + cols.offset_of(left) - cols.offset_of(cell.addr.col as usize))
                .max(text.ink_left.min(own_left));
            let x1 = (own_left + cols.offset_of(right) - cols.offset_of(cell.addr.col as usize))
                .min(text.ink_right.max(own_right));
            if x1 > x0 {
                text.clip = Rect::new(x0, cell.rect.origin.y, x1 - x0, cell.rect.size.height);
                text.overflowed = x0 < own_left || x1 > own_right;
            }
        }
        ctx.painter.save();
        ctx.painter.clip_rect(self.place_visual(clip));
        // One substrate per visible cell. Suppress only default vertical rules
        // crossed by overflowing text; explicit borders paint above all ink.
        let mut crossed_rules = std::collections::BTreeMap::<u32, Vec<(f32, f32)>>::new();
        for source in cells.iter().chain(extra.iter()) {
            if let Some(text) = source.text.as_ref().filter(|t| t.overflowed) {
                crossed_rules.entry(source.addr.row).or_default().push((
                    text.ink_left.max(text.clip.origin.x),
                    text.ink_right
                        .min(text.clip.origin.x + text.clip.size.width),
                ));
            }
        }
        let grounds: Vec<CellGround<'_>> = cells
            .iter()
            .map(|cell| {
                let edge = cell.rect.origin.x + cell.rect.size.width;
                let crossed = crossed_rules
                    .get(&cell.addr.row)
                    .is_some_and(|ranges| ranges.iter().any(|&(a, b)| a < edge && b > edge));
                CellGround {
                    rect: cell.rect,
                    key: (cell.addr.row as usize, cell.addr.col as usize),
                    selected: cell.selected,
                    look: &cell.look,
                    vertical_rule: !crossed,
                }
            })
            .collect();
        self.paint_cell_grounds(ctx, frame, clip, &grounds);
        let mut values: Vec<_> = cells.iter().chain(extra.iter()).collect();
        values.sort_by_key(|cell| (cell.addr.row, cell.addr.col));
        for cell in values {
            if let Some(text) = &cell.text {
                self.paint_cell_text(ctx, text, &cell.look);
            }
        }
        for cell in &cells {
            if let Some(marker) = cell.look.note_marker {
                ctx.painter.fill_rect(
                    self.place_visual(Rect::new(
                        cell.rect.origin.x + cell.rect.size.width - 7.,
                        cell.rect.origin.y + 3.,
                        4.,
                        4.,
                    )),
                    &Paint::Solid(marker.resolve(ctx.app_theme())),
                );
            }
            self.paint_cell_action(
                ctx,
                cell.addr,
                cell.look
                    .color
                    .map(|c| c.resolve(ctx.app_theme()))
                    .unwrap_or(frame.cell.ink),
            );
            self.paint_cell_edges(
                ctx,
                frame,
                grid,
                clip,
                cell.addr,
                cell.rect,
                &cell.borders,
                cell.selected,
                cell.editing,
            );
        }
        self.paint_cut_range(ctx, frame, grid, clip);
        ctx.painter.restore();
    }
}

/// One cell's ground, as [`SheetView::paint_cell_grounds`] takes it.
pub(super) struct CellGround<'a> {
    pub(super) rect: Rect,
    pub(super) key: (usize, usize),
    pub(super) selected: bool,
    pub(super) look: &'a SheetCellPresentation,
    pub(super) vertical_rule: bool,
}

/// Solid rectangles of one paint layer that overlap nowhere, drawn as few
/// rectangles as cover the same pixels. Two rectangles become one only where
/// they share a whole edge and the joined rectangle has bit for bit the outer
/// edges the two had, so the painter is handed the same coordinates either
/// way and every pixel gets the colour it got from the separate fills.
#[derive(Default)]
pub(super) struct FillRuns {
    colors: Vec<(openapp_paint::Color, Vec<Rect>)>,
}

impl FillRuns {
    pub(super) fn push(&mut self, rect: Rect, color: openapp_paint::Color) {
        if rect.size.width <= 0.0 || rect.size.height <= 0.0 {
            return;
        }
        match self.colors.iter_mut().find(|(have, _)| *have == color) {
            Some((_, rects)) => rects.push(rect),
            None => self.colors.push((color, vec![rect])),
        }
    }

    /// Draw what was pushed and forget it.
    pub(super) fn flush(&mut self, ctx: &mut PaintCtx<'_>) {
        for (color, rects) in self.colors.drain(..) {
            let paint = Paint::Solid(color);
            for rect in joined(rects) {
                ctx.painter.fill_rect(rect, &paint);
            }
        }
    }
}

/// `rects` with neighbours along a row joined, then equal runs in adjacent
/// rows joined.
fn joined(mut rects: Vec<Rect>) -> Vec<Rect> {
    let order = |a: f32, b: f32| a.total_cmp(&b);
    rects.sort_by(|a, b| {
        order(a.origin.y, b.origin.y)
            .then(order(a.size.height, b.size.height))
            .then(order(a.origin.x, b.origin.x))
    });
    let mut rows: Vec<Rect> = Vec::with_capacity(rects.len());
    for rect in rects {
        if let Some(last) = rows.last_mut()
            && last.origin.y == rect.origin.y
            && last.size.height == rect.size.height
            && last.origin.x + last.size.width == rect.origin.x
        {
            let width = rect.origin.x + rect.size.width - last.origin.x;
            if last.origin.x + width == rect.origin.x + rect.size.width {
                last.size.width = width;
                continue;
            }
        }
        rows.push(rect);
    }
    rows.sort_by(|a, b| {
        order(a.origin.x, b.origin.x)
            .then(order(a.size.width, b.size.width))
            .then(order(a.origin.y, b.origin.y))
    });
    let mut out: Vec<Rect> = Vec::with_capacity(rows.len());
    for rect in rows {
        if let Some(last) = out.last_mut()
            && last.origin.x == rect.origin.x
            && last.size.width == rect.size.width
            && last.origin.y + last.size.height == rect.origin.y
        {
            let height = rect.origin.y + rect.size.height - last.origin.y;
            if last.origin.y + height == rect.origin.y + rect.size.height {
                last.size.height = height;
                continue;
            }
        }
        out.push(rect);
    }
    out
}

#[cfg(test)]
mod fill_run_tests {
    use super::*;

    fn cell(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(x, y, w, h)
    }

    #[test]
    fn cells_of_a_block_join_into_one_rectangle() {
        let mut rects = Vec::new();
        for row in 0..4 {
            for col in 0..5 {
                rects.push(cell(
                    10.0 + 80.0 * col as f32,
                    20.0 + 32.0 * row as f32,
                    80.0,
                    32.0,
                ));
            }
        }
        // Order does not matter: a mirrored sheet hands them over reversed.
        rects.reverse();
        assert_eq!(joined(rects), vec![cell(10.0, 20.0, 400.0, 128.0)]);
    }

    #[test]
    fn only_rectangles_that_share_a_whole_edge_join() {
        // A gap, a different height, and a ragged second row.
        let rects = vec![
            cell(0.0, 0.0, 80.0, 32.0),
            cell(81.0, 0.0, 80.0, 32.0),
            cell(161.0, 0.0, 80.0, 30.0),
            cell(0.0, 32.0, 60.0, 32.0),
        ];
        let mut out = joined(rects.clone());
        let order = |a: &Rect, b: &Rect| {
            a.origin
                .y
                .total_cmp(&b.origin.y)
                .then(a.origin.x.total_cmp(&b.origin.x))
        };
        out.sort_by(order);
        let mut want = rects;
        want.sort_by(order);
        assert_eq!(out, want);
    }

    #[test]
    fn a_join_that_would_move_an_outer_edge_is_not_made() {
        // The second starts where the first ends, but the sum of the widths
        // from the first's origin does not land on the second's end in f32.
        let a = cell(0.1, 0.0, 0.2, 10.0);
        let b = cell(a.origin.x + a.size.width, 0.0, 16_777_216.0, 10.0);
        let out = joined(vec![a, b]);
        for rect in &out {
            let right = rect.origin.x + rect.size.width;
            assert!(
                right == a.origin.x + a.size.width || right == b.origin.x + b.size.width,
                "an outer edge moved to {right}"
            );
        }
    }
}
