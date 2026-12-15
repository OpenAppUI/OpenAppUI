//! Addressed context menus reuse sheet hit testing, selection and popup rendering.
use super::*;

/// Surface that invoked an addressed spreadsheet context menu.
/// Cell invocations resolve merged ownership; row and column invocations keep
/// whole-axis selection semantics before the application builds its menu data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetContextTarget {
    /// A cell, resolved to its merged owner.
    Cell,
    /// A row header, preserving an existing whole-row band.
    Row,
    /// A column header, preserving an existing whole-column band.
    Column,
}
/// Per-open context after successful preparation and selection publication.
/// It snapshots the addressed cell, invoking surface and selected ranges for
/// an application menu-data projection; selection remains owned by the sheet.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SheetContext {
    /// Address under the pointer (or active cell for keyboard invocation).
    pub addr: CellAddr,
    /// Cell, row-header or column-header invocation.
    pub target: SheetContextTarget,
    /// The selected ranges; right-click inside a range preserves its active cell.
    pub selection: Selection2D,
}
pub(super) type ContextItems = Rc<dyn Fn(SheetContext) -> Vec<openapp_platform_services::MenuItem>>;
impl SheetView {
    /// Build fresh context-menu rows on right-click, macOS Ctrl+Click or Shift+F10.
    /// Cell clicks inside the selection preserve all ranges; outside clicks select
    /// the merged owner. Header clicks preserve matching whole-axis bands. The
    /// active editor retains its own text menu. No menu is installed by default.
    pub fn context_menu_items(
        mut self,
        items: impl Fn(SheetContext) -> Vec<openapp_platform_services::MenuItem> + 'static,
    ) -> Self {
        self.context_items = Some(Rc::new(items));
        self
    }
    pub(super) fn context_pointer(
        &self,
        ctx: &mut EventCtx<'_>,
        pos: SpacePoint<Local>,
        point: Point,
    ) -> EventResult {
        let (target, cell) = if let Some(col) = self.col_header_at(pos) {
            (SheetContextTarget::Column, grid_cell(0_usize, col))
        } else if let Some(row) = self.row_header_at(pos) {
            (SheetContextTarget::Row, grid_cell(row, 0_usize))
        } else if let Some((row, col)) = self.cell_under(pos) {
            (
                SheetContextTarget::Cell,
                resolve_merged(&self.model, grid_cell(row, col)),
            )
        } else {
            return EventResult::Ignored;
        };
        self.open_context(ctx, target, cell, point)
    }
    fn open_context(
        &self,
        ctx: &mut EventCtx<'_>,
        target: SheetContextTarget,
        cell: GridCell,
        point: Point,
    ) -> EventResult {
        let Some(items) = &self.context_items else {
            return EventResult::Ignored;
        };
        if self.selection_mode == SelectionMode::None
            || target != SheetContextTarget::Cell && !self.extends()
            || target == SheetContextTarget::Cell && !self.cell_is_enabled(cell)
        {
            return EventResult::Handled;
        }
        let prepared = self
            .interaction_policy
            .as_ref()
            .and_then(|policy| policy.prepare_context_menu())
            .unwrap_or_else(|| !self.edit_session().is_editing() || self.edit_session().commit());
        if !prepared {
            return EventResult::Handled;
        }
        let mut selection = self.selection.peek();
        let keep =
            match target {
                SheetContextTarget::Cell => selection.contains(cell),
                SheetContextTarget::Row => selection.rects().iter().any(|r| {
                    r.c1.is_none() && r.r0 <= cell.row && r.r1.is_none_or(|e| cell.row <= e)
                }),
                SheetContextTarget::Column => selection.rects().iter().any(|r| {
                    r.r1.is_none() && r.c0 <= cell.col && r.c1.is_none_or(|e| cell.col <= e)
                }),
            };
        if !keep {
            selection = Selection2D::default();
            match target {
                SheetContextTarget::Cell => selection.click(cell),
                SheetContextTarget::Row => selection.select_row(cell.row),
                SheetContextTarget::Column => selection.select_col(cell.col),
            }
            if !self.publish_selection(selection) {
                return EventResult::Handled;
            }
        } else if !self.prepare_selection(&mut selection) {
            return EventResult::Handled;
        }
        let rows = items(SheetContext {
            addr: CellAddr::new(cell.row, cell.col),
            target,
            selection: self.selection.peek(),
        });
        if rows.is_empty() {
            return EventResult::Handled;
        }
        if let Some(id) = ctx.widget_id() {
            ctx.request_focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(id));
        }
        let mut popup = crate::menu_widget::context_popup(crate::Menu::new(rows), point);
        if let Some(id) = ctx.widget_id() {
            popup = popup.restore_focus_to(openapp_widget::WidgetHandle::<dyn Widget>::from_id(id));
        }
        ctx.present_context_popup(popup);
        EventResult::Handled
    }
    pub(super) fn context_keyboard(&self, ctx: &mut EventCtx<'_>) -> EventResult {
        if self.cell_edit.editing_cell().peek().is_some() {
            return EventResult::Ignored;
        }
        let active = self.selection.peek().active();
        let Some(bounds) = self.geometry_bounds.local_peek() else {
            return EventResult::Ignored;
        };
        let body = sheet_content_rect(bounds, self.bands());
        let rows = self.rows.borrow();
        let cols = self.cols.borrow();
        let rect = super::place_at(
            bounds.origin,
            self.sheet_grid()
                .local(bounds.size)
                .logical_cell_rect(active.row as usize, active.col as usize),
        );
        let fw = cols.offset_of(self.frozen.cols);
        let fh = rows.offset_of(self.frozen.rows);
        let x = body.origin.x
            + if (active.col as usize) >= self.frozen.cols {
                fw
            } else {
                0.0
            };
        let y = body.origin.y
            + if (active.row as usize) >= self.frozen.rows {
                fh
            } else {
                0.0
            };
        let w = if (active.col as usize) >= self.frozen.cols {
            body.size.width - fw
        } else {
            fw
        };
        let h = if (active.row as usize) >= self.frozen.rows {
            body.size.height - fh
        } else {
            fh
        };
        let Some(visible) = rect.intersection(SpaceRect::new(x, y, w.max(0.0), h.max(0.0))) else {
            return EventResult::Ignored;
        };
        let committed = self
            .geometry_bounds
            .to_committed_visual_rect(self.geometry_bounds.visual(bounds, visible));
        let point = ctx.to_window(SpacePoint::new(
            committed.origin.x,
            committed.origin.y + committed.size.height,
        ));
        drop(rows);
        drop(cols);
        let selected = self.selection.peek();
        let target = selected
            .rects()
            .iter()
            .rev()
            .find(|r| {
                r.r0 <= active.row
                    && r.r1.is_none_or(|e| active.row <= e)
                    && r.c0 <= active.col
                    && r.c1.is_none_or(|e| active.col <= e)
            })
            .map_or(SheetContextTarget::Cell, |r| {
                match (r.r1.is_none(), r.c1.is_none()) {
                    (false, true) => SheetContextTarget::Row,
                    (true, false) => SheetContextTarget::Column,
                    _ => SheetContextTarget::Cell,
                }
            });
        self.open_context(ctx, target, active, point)
    }
}
