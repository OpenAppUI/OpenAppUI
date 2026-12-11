//! Visible addressed actions share the sheet's cell/quadrant geometry.
use super::*;
use std::collections::BTreeMap;

const ACTION_WIDTH: f32 = 24.0;

/// A labelled trailing button inside a sheet cell. The application owns its
/// meaning; the grid owns placement, input and accessibility. Empty labels are
/// ignored. The icon follows the cell's foreground unless explicitly tinted.
#[derive(Clone)]
#[non_exhaustive]
pub struct SheetCellAction {
    /// Explicit accessible action name, independent of icon metadata.
    pub label: String,
    /// Native icon resource drawn inside the button.
    pub icon: openapp_paint::Icon,
}
impl SheetCellAction {
    /// Construct an action from an accessible name and native icon resource.
    pub fn new(label: impl Into<String>, icon: impl Into<openapp_paint::Icon>) -> Self {
        Self {
            label: label.into(),
            icon: icon.into(),
        }
    }
}
/// One action per addressed cell. Share the map through `Rc` so a visible-cell
/// query never clones its contents; only the mounted viewport is published.
#[derive(Clone, Default)]
pub struct SheetCellActions(BTreeMap<(u32, u32), SheetCellAction>);
impl SheetCellActions {
    /// Construct an empty addressed action map.
    pub fn new() -> Self {
        Self::default()
    }
    /// Insert or replace the action at a cell, retaining row-major ordering.
    pub fn insert(&mut self, addr: CellAddr, action: SheetCellAction) -> Option<SheetCellAction> {
        self.0.insert((addr.row, addr.col), action)
    }
    /// Look up one action without scanning the map.
    pub fn get(&self, addr: &CellAddr) -> Option<&SheetCellAction> {
        self.0.get(&(addr.row, addr.col))
    }
    pub(super) fn row_neighbors(&self, addr: CellAddr) -> (Option<CellAddr>, Option<CellAddr>) {
        use std::ops::Bound::{Excluded, Included};
        let before = self
            .0
            .range((Included((addr.row, 0)), Excluded((addr.row, addr.col))))
            .next_back()
            .map(|(&(r, c), _)| CellAddr::new(r, c));
        let after = self
            .0
            .range((
                Excluded((addr.row, addr.col)),
                Included((addr.row, u32::MAX)),
            ))
            .next()
            .map(|(&(r, c), _)| CellAddr::new(r, c));
        (before, after)
    }

    /// Number of addressed actions, including currently offscreen cells.
    pub fn len(&self) -> usize {
        self.0.len()
    }
    /// Whether this map contains no actions.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Iterate addressed actions in row-major order.
    pub fn iter(&self) -> impl Iterator<Item = (CellAddr, &SheetCellAction)> {
        self.0.iter().map(|(&(r, c), v)| (CellAddr::new(r, c), v))
    }
}
impl FromIterator<(CellAddr, SheetCellAction)> for SheetCellActions {
    fn from_iter<T: IntoIterator<Item = (CellAddr, SheetCellAction)>>(iter: T) -> Self {
        let mut actions = Self::new();
        for (a, v) in iter {
            actions.insert(a, v);
        }
        actions
    }
}

fn action_rect<S>(
    cell: SpaceRect<S>,
    clip: SpaceRect<S>,
    padding: openapp_geo::Insets,
) -> Option<SpaceRect<S>> {
    // Text padding must not remove an otherwise usable compact-row control.
    // Normal rows retain their existing inner height; short rows reserve a
    // compact 16px button with at least a 1px inset from the physical cell.
    let height = (cell.size.height - padding.top - padding.bottom)
        .max((cell.size.height - 2.0).min(16.0))
        .min(28.0);
    if cell.size.width - padding.left - padding.right < ACTION_WIDTH + 4.0 || height < 10.0 {
        return None;
    }

    let rect = SpaceRect::<S>::new(
        cell.origin.x + cell.size.width - ACTION_WIDTH - padding.right,
        cell.origin.y + (cell.size.height - height) * 0.5,
        ACTION_WIDTH,
        height,
    );
    // A partial arrow at a frozen seam/viewport edge is not an operable button.
    // Compare edges rather than the reconstructed intersection size. Subtracting
    // the origin changes the low bits of fractional f32 extents (e.g. Calc's
    // 17.9904px rows), even when the complete rectangle is inside the clip.
    (rect.origin.x >= clip.origin.x
        && rect.origin.y >= clip.origin.y
        && rect.origin.x + rect.size.width <= clip.origin.x + clip.size.width
        && rect.origin.y + rect.size.height <= clip.origin.y + clip.size.height)
        .then_some(rect)
}
pub(super) fn action_padding(
    mut padding: openapp_geo::Insets,
    actions: Option<&openapp_widget::MaybeSignal<Rc<SheetCellActions>>>,
    addr: CellAddr,
) -> openapp_geo::Insets {
    if actions.is_some_and(|s| {
        s.get()
            .get(&addr)
            .is_some_and(|a| !a.label.trim().is_empty())
    }) {
        // Scalar x is oriented by the grid; trailing padding mirrors with it.
        padding.right += ACTION_WIDTH + 2.0;
    }
    padding
}
impl SheetView {
    /// Supply reactive addressed cell buttons. This does not create a widget per
    /// cell or change the cell's stored data/selection. Covered merged addresses
    /// and hidden/offscreen buttons are not published. Alt+Down activates the
    /// active cell's button; pointer/AX activation uses the same event.
    pub fn cell_actions(
        mut self,
        actions: impl Into<openapp_widget::MaybeSignal<Rc<SheetCellActions>>>,
    ) -> Self {
        self.cell_actions = Some(actions.into());
        self
    }
    /// Observe a cell action after a pending grid edit commits successfully.
    /// A rejected edit emits nothing and preserves the live editor. The event
    /// carries its original address without moving the selected range.
    pub fn cell_action_activated(&self) -> openapp_signals::Event<CellAddr> {
        self.cell_action_events.get()
    }

    /// A factory for owner-bound popup attachments at cell buttons. Call it
    /// before opening the popup. Geometry is refreshed during preparation and
    /// follows scrolling, frozen panes, sizing and direction. Removing/hiding
    /// the button makes the attachment unavailable to the popup runtime.
    /// A visible cell too narrow to paint a button remains a keyboard anchor.
    pub fn cell_action_region_factory(
        &self,
    ) -> impl Fn(CellAddr) -> openapp_widget::PopupRegion + 'static {
        let regions = self.cell_action_regions.clone();
        let owner = self.geometry_bounds.clone();
        move |addr| {
            let key = (addr.row, addr.col);
            regions.borrow_mut().entry(key).or_insert(None);
            let regions = regions.clone();
            openapp_widget::PopupRegion::new(owner.clone(), move |_| {
                regions.borrow().get(&key).copied().flatten()
            })
        }
    }
    pub(super) fn prepare_cell_action_regions(&self) {
        let keys: Vec<_> = self.cell_action_regions.borrow().keys().copied().collect();
        let Some(bounds) = self.geometry_bounds.local_peek() else {
            return;
        };
        for (row, col) in keys {
            let addr = CellAddr::new(row, col);
            let rect = self
                .action_for(addr)
                .and_then(|_| self.action_attachment_rect(addr))
                .map(|r| {
                    let r = self.geometry_bounds.visual(bounds, r);
                    SpaceRect::<Local>::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
                });
            self.cell_action_regions
                .borrow_mut()
                .insert((row, col), rect);
        }
    }

    pub(super) fn action_for(&self, addr: CellAddr) -> Option<SheetCellAction> {
        self.cell_actions
            .as_ref()?
            .get()
            .get(&addr)
            .filter(|a| !a.label.trim().is_empty())
            .cloned()
    }
    fn action_base_padding(&self, addr: CellAddr) -> openapp_geo::Insets {
        let look = self
            .cell_presentation
            .as_ref()
            .map(|p| {
                p(&CellRef {
                    addr,
                    model: &self.model,
                })
            })
            .unwrap_or_default();
        let borders = resolved_borders(
            self.cell_presentation.as_ref(),
            &self.model,
            &self.rows.borrow(),
            &self.cols.borrow(),
            addr,
            look.borders.as_deref(),
            self.may_merge(),
        );
        border_content_padding(
            &borders,
            look.border_padding,
            self.measure_context.borrow().2,
        )
    }
    pub(super) fn action_rect_local(&self, addr: CellAddr) -> Option<SpaceRect<Local>> {
        let (cell, clip) = self.action_cell_local(addr)?;
        action_rect(cell, clip, self.action_base_padding(addr))
    }
    fn action_attachment_rect(&self, addr: CellAddr) -> Option<SpaceRect<Local>> {
        let (cell, clip) = self.action_cell_local(addr)?;
        action_rect(cell, clip, self.action_base_padding(addr)).or_else(|| cell.intersection(clip))
    }
    fn action_cell_local(&self, addr: CellAddr) -> Option<(SpaceRect<Local>, SpaceRect<Local>)> {
        if self.editing_addr() == Some(addr) {
            return None;
        }
        if self.span_at(addr).is_some_and(|span| span.anchor != addr) {
            return None;
        }
        let rows = self.rows.borrow();
        let cols = self.cols.borrow();
        let (r, c) = (addr.row as usize, addr.col as usize);
        if r >= rows.count()
            || c >= cols.count()
            || rows.extent_of(r) <= 0.0
            || cols.extent_of(c) <= 0.0
        {
            return None;
        }
        let prepared = self.prepared_grid.borrow();
        let geometry = prepared.as_ref()?;
        let layout = &geometry.layout;
        let window = GridWindow::from_axes(&rows, &cols);
        let bands = self.bands();
        for (grid, band, offset) in [
            (&layout.corner, layout.corner_band, layout.corner_offset),
            (
                &layout.frozen_row,
                layout.frozen_row_band,
                layout.frozen_row_offset,
            ),
            (
                &layout.frozen_col,
                layout.frozen_col_band,
                layout.frozen_col_offset,
            ),
            (&layout.body, layout.body_band, layout.body_offset),
        ] {
            if !grid.rows.contains(&r) || !grid.cols.contains(&c) {
                continue;
            }
            let cr = window.span_rect(&self.model, grid_cell(r, c));
            let cell = SpaceRect::<Local>::new(
                bands.row_width + cr.origin.x - offset.x,
                bands.col_height + cr.origin.y - offset.y,
                cr.size.width,
                cr.size.height,
            );
            let clip = SpaceRect::<Local>::new(
                bands.row_width + band.origin.x,
                bands.col_height + band.origin.y,
                band.size.width,
                band.size.height,
            );
            return Some((cell, clip));
        }
        None
    }
    pub(super) fn action_at(&self, point: SpacePoint<Local>) -> Option<CellAddr> {
        if self.cell_actions.as_ref()?.get().is_empty() {
            return None;
        }
        let (row, col) = self.cell_under(point)?;
        let addr = CellAddr::new(row as u32, col as u32);
        self.action_for(addr)?;
        self.action_rect_local(addr)?
            .contains(point)
            .then_some(addr)
    }
    pub(super) fn activate_cell_action(&self, addr: CellAddr) -> bool {
        if self.action_for(addr).is_none()
            || !self.cell_is_enabled(grid_cell(addr.row as usize, addr.col as usize))
        {
            return false;
        }
        if self
            .interaction_policy
            .as_ref()
            .is_some_and(|policy| !policy.prepare_cell_action(addr))
        {
            return false;
        }
        if self.cell_edit.editing_cell().peek().is_some() && !self.edit_session().commit() {
            return false;
        }
        if self.action_for(addr).is_none()
            || self.span_at(addr).is_some_and(|span| span.anchor != addr)
            || self.rows.borrow().extent_of(addr.row as usize) <= 0.0
            || self.cols.borrow().extent_of(addr.col as usize) <= 0.0
        {
            return false;
        }
        self.cancel_pointer_gesture();
        self.cell_action_events.fire(addr);
        true
    }
    pub(super) fn paint_cell_action(
        &self,
        ctx: &mut PaintCtx<'_>,
        addr: CellAddr,
        ink: openapp_paint::Color,
    ) {
        // Most cells have no action: ask that first, it is one lookup.
        let Some(action) = self.action_for(addr) else {
            return;
        };
        let Some(local) = self.action_rect_local(addr) else {
            return;
        };
        let rect = self.geometry_bounds.to_committed_visual_rect(
            self.geometry_bounds.visual(
                self.geometry_bounds
                    .local()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG),
                local,
            ),
        );
        let side = 14.0f32.min(rect.size.height - 2.0);
        if let Some(image) = action.icon.rasterized_image_or_tinted(
            side,
            side,
            ctx.scale_factor,
            openapp_paint::IconInk::inherited(ink),
        ) {
            ctx.painter.draw_image(
                &image,
                Rect::new(
                    rect.origin.x + (rect.size.width - side) * 0.5,
                    rect.origin.y + (rect.size.height - side) * 0.5,
                    side,
                    side,
                ),
            );
        }
    }
    pub(super) fn action_ax_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        let actions = self.cell_actions.as_ref()?.get();
        let mut items = Vec::new();
        let bounds = self.geometry_bounds.local_peek()?;
        for (position, (addr, action)) in actions.iter().enumerate() {
            if action.label.trim().is_empty() {
                continue;
            }
            let Some(rect) = self.action_rect_local(addr) else {
                continue;
            };
            let rect = self.geometry_bounds.visual(bounds, rect);
            items.push(
                openapp_a11y::AxItem::new(
                    pack_edit_token(addr),
                    position,
                    AccessibilityNode::new(openapp_a11y::AxRole::Button)
                        .with_name(Some(action.label.clone()))
                        .with_value(None)
                        .with_state({
                            let mut sync_init = openapp_a11y::AxState::default();
                            sync_init.disabled = !self
                                .cell_is_enabled(grid_cell(addr.row as usize, addr.col as usize));
                            sync_init
                        }),
                )
                .with_rect(Some([
                    rect.origin.x,
                    rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                ])),
            );
        }
        Some(openapp_a11y::AxItemCollection::new(actions.len(), items))
    }
}

/// Named workbook policy for sheet interaction admission and application mutations.
/// This is the synchronous decision boundary for external drafts and workbook
/// transactions. Framework selection, editing, pointer lifecycle and model-version
/// checks remain in their existing owners. Implement it on a named application
/// type; there is deliberately no blanket implementation for closures.
/// User-implementable: no required items; every item has a default.
pub trait SheetInteractionPolicy {
    /// Admit an edit before the buffer or editor mount changes. Defaults to true.
    fn prepare_edit(&self, _addr: CellAddr) -> bool {
        true
    }
    /// Admit an action before the ordinary grid editor commits. Defaults to true.
    fn prepare_cell_action(&self, _addr: CellAddr) -> bool {
        true
    }
    /// Commit or reject external pending input before a context menu opens.
    /// None delegates to the grid editor's normal commit; false preserves state.
    fn prepare_context_menu(&self) -> Option<bool> {
        None
    }
    /// Freeze an application move command. None refuses the gesture. The command
    /// is discarded on cancellation, stale model versions or unchanged targets.
    fn prepare_move(&self, _source: CellRect) -> Option<Box<dyn SheetMoveCommand>> {
        None
    }
    /// Initial typed placement allows hosts to distinguish copy-only admission
    /// (for example freezing a spill child) from a destructive move. The frozen
    /// command must still validate whichever mode is selected at release.
    fn prepare_move_mode(
        &self,
        source: CellRect,
        _mode: SheetMoveMode,
    ) -> Option<Box<dyn SheetMoveCommand>> {
        self.prepare_move(source)
    }
    /// Handle application cut without clearing framework cells. None declines;
    /// Some(None) handles clipboard ownership itself; Some(Some(text)) asks the
    /// native clipboard door to publish that text. Editors retain their own cut.
    fn cut(&self, _selection: &Selection2D) -> Option<Option<String>> {
        None
    }
    /// Commit an application-owned fill transaction. None delegates to the
    /// existing CellWriter fill; false rejects, true confirms host publication.
    fn fill_range(&self, _source: CellRect, _target: CellRect) -> Option<bool> {
        None
    }
}

/// Placement requested by a selection-border drag. Insertions preserve existing
/// destination cells and shift down/right; whole-axis bands use their own axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetMoveMode {
    /// Replace the destination rectangle, subject to the host's review policy.
    #[default]
    Replace,
    /// Insert before the target row, shifting cells down.
    InsertDown,
    /// Insert before the target column, shifting cells right.
    InsertRight,
    /// Copy into the destination rectangle, retaining the source.
    Copy,
    /// Insert a copy before the target row.
    InsertCopyDown,
    /// Insert a copy before the target column.
    InsertCopyRight,
}
impl SheetMoveMode {
    /// Whether this mode copies rather than relocates its source.
    pub fn is_copy(self) -> bool {
        matches!(
            self,
            Self::Copy | Self::InsertCopyDown | Self::InsertCopyRight
        )
    }
}

/// One prepared application move, consumed once after native gesture validation.
/// It owns the application's frozen source snapshot and transaction policy;
/// cancellation drops it without publication. The native sheet never duplicates
/// workbook movement or clipboard state through this command.
/// User-implementable: required `commit`.
pub trait SheetMoveCommand {
    /// Publish at the validated target anchor, consuming the prepared command.
    fn commit(self: Box<Self>, target: CellAddr);
    /// Opt into a placement mode. Existing hosts only admit replacement moves.
    fn supports_mode(&self, mode: SheetMoveMode) -> bool {
        mode == SheetMoveMode::Replace
    }
    /// Consume the frozen command using the final pointer modifier snapshot.
    /// Hosts admitting insertion must implement this and preserve atomicity.
    fn commit_with_mode(self: Box<Self>, target: CellAddr, mode: SheetMoveMode) {
        if mode == SheetMoveMode::Replace {
            self.commit(target);
        }
    }
}
