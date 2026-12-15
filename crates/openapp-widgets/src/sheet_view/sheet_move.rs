//! Selection-border movement. The host prepares an action and owns publication.
use super::*;
pub(super) type MoveCommit = Box<dyn SheetMoveCommand>;
#[derive(Clone, Debug, PartialEq)]
pub(super) struct MoveDrag {
    source: FillRange,
    target: FillRange,
    selection: Selection2D,
    grab: (usize, usize),
    start: SpacePoint<Local>,
    engaged: bool,
    version: u64,
    insert: bool,
    copy: bool,
    axis: Option<bool>,
    pub(super) mode: SheetMoveMode,
}
impl MoveDrag {
    pub(super) fn update(
        &mut self,
        pointer: SpacePoint<Local>,
        row: usize,
        col: usize,
        rows: usize,
        cols: usize,
    ) {
        self.engaged |= (pointer.x - self.start.x)
            .abs()
            .max((pointer.y - self.start.y).abs())
            >= 4.;
        self.mode = move_mode(
            self.insert,
            self.copy,
            self.axis
                .unwrap_or((pointer.y - self.start.y).abs() >= (pointer.x - self.start.x).abs()),
        );
        if !self.engaged {
            return;
        }
        let height = self.source.r1 - self.source.r0 + 1;
        let width = self.source.c1 - self.source.c0 + 1;
        let r = row
            .saturating_sub(self.grab.0 - self.source.r0)
            .min(rows.saturating_sub(height));
        let c = col
            .saturating_sub(self.grab.1 - self.source.c0)
            .min(cols.saturating_sub(width));
        self.target = FillRange {
            r0: r,
            c0: c,
            r1: r + height - 1,
            c1: c + width - 1,
        };
    }
}
impl SheetView {
    /// Enable native selection-border movement. The move needs an
    /// [`interaction_policy`](Self::interaction_policy) whose
    /// [`prepare_move`](SheetInteractionPolicy::prepare_move) (or
    /// `prepare_move_mode`) returns the application's command: without one
    /// every move is refused, and a sheet mounted with `drag_move(true)` and
    /// no policy reports that (a debug-build stderr line and the
    /// `sheet::drag_move_without_policy` trace event). A gesture the policy
    /// refuses is reported too (`sheet::drag_move_refused`; the first one
    /// also on stderr in a debug build).
    /// Native cancellation and stale-source guards decide whether a prepared
    /// command may be consumed at the final target anchor.
    pub fn drag_move(mut self, enabled: bool) -> Self {
        self.move_enabled = enabled;
        self
    }
    fn move_source(&self) -> Option<(CellRect, FillRange)> {
        if !self.move_enabled
            || self.editing_addr().is_some()
            || self.selection_mode == SelectionMode::None
        {
            return None;
        }
        let selection = self.selection.peek();
        if selection.rects().len() != 1 {
            return None;
        }
        let rect = selection.rects()[0];
        let rows = self.rows.borrow().count();
        let cols = self.cols.borrow().count();
        let r1 = rect.r1.map(|n| n as usize).unwrap_or(rows.checked_sub(1)?);
        let c1 = rect.c1.map(|n| n as usize).unwrap_or(cols.checked_sub(1)?);
        if r1 >= rows || c1 >= cols || rect.r0 as usize > r1 || rect.c0 as usize > c1 {
            return None;
        }
        let mut source = FillRange {
            r0: rect.r0 as usize,
            c0: rect.c0 as usize,
            r1,
            c1,
        };
        // A selected merged cell owns the entire physical block, including a
        // hidden anchor. Expand rectangle algebraically, never enumerate cells.
        let spans = self.model.spans();
        loop {
            let old = source;
            for span in &spans {
                let last = span_last(*span);
                if source.r0 <= last.row as usize
                    && source.r1 >= span.anchor.row as usize
                    && source.c0 <= last.col as usize
                    && source.c1 >= span.anchor.col as usize
                {
                    source.r0 = source.r0.min(span.anchor.row as usize);
                    source.c0 = source.c0.min(span.anchor.col as usize);
                    source.r1 = source.r1.max(last.row as usize);
                    source.c1 = source.c1.max(last.col as usize);
                }
            }
            if old == source {
                break;
            }
        }
        if source.r1 >= rows || source.c1 >= cols {
            return None;
        }
        let mut expanded = CellRect::new(
            source.r0 as u32,
            source.c0 as u32,
            source.r1 as u32,
            source.c1 as u32,
        );
        if rect.r1.is_none() {
            expanded.r1 = None;
        }
        if rect.c1.is_none() {
            expanded.c1 = None;
        }
        Some((expanded, source))
    }
    // The same physical perimeter fragments drive hit-testing and preview.
    // Each pane translates the original rectangle, then clips its actual edges;
    // a frozen seam or viewport crop never invents another draggable edge.
    fn move_edges(
        &self,
        source: FillRange,
        thickness: f32,
        mode: SheetMoveMode,
    ) -> Vec<SpaceRect<Local>> {
        let prepared = self.prepared_grid.borrow();
        let Some(p) = prepared.as_ref() else {
            return Vec::new();
        };
        let Some(bounds) = self.geometry_bounds.local() else {
            return Vec::new();
        };
        let bands = self.bands();
        let content = sheet_content_rect(bounds, bands).origin;
        let rows = self.rows.borrow();
        let cols = self.cols.borrow();
        let mut edges = Vec::with_capacity(16);
        for (grid, band, offset) in [
            (
                &p.layout.corner,
                p.layout.corner_band,
                p.layout.corner_offset,
            ),
            (
                &p.layout.frozen_row,
                p.layout.frozen_row_band,
                p.layout.frozen_row_offset,
            ),
            (
                &p.layout.frozen_col,
                p.layout.frozen_col_band,
                p.layout.frozen_col_offset,
            ),
            (&p.layout.body, p.layout.body_band, p.layout.body_offset),
        ] {
            if grid.rows.is_empty() || grid.cols.is_empty() {
                continue;
            }
            let clip = SpaceRect::<Local>::new(
                content.x + band.origin.x,
                content.y + band.origin.y,
                band.size.width,
                band.size.height,
            );
            let x = content.x + cols.offset_of(source.c0) - offset.x;
            let y = content.y + rows.offset_of(source.r0) - offset.y;
            let w = cols.offset_of(source.c1 + 1) - cols.offset_of(source.c0);
            let h = rows.offset_of(source.r1 + 1) - rows.offset_of(source.r0);
            if w <= 0. || h <= 0. {
                continue;
            }
            let t = thickness.min(w).min(h);
            for (index, edge) in [
                SpaceRect::<Local>::new(x, y, w, t),
                SpaceRect::new(x, y + h - t, w, t),
                SpaceRect::new(x, y, t, h),
                SpaceRect::new(x + w - t, y, t, h),
            ]
            .into_iter()
            .enumerate()
            {
                if (matches!(
                    mode,
                    SheetMoveMode::InsertDown | SheetMoveMode::InsertCopyDown
                ) && index != 0)
                    || (matches!(
                        mode,
                        SheetMoveMode::InsertRight | SheetMoveMode::InsertCopyRight
                    ) && index != 2)
                {
                    continue;
                }
                let x0 = edge.origin.x.max(clip.origin.x);
                let y0 = edge.origin.y.max(clip.origin.y);
                let x1 = (edge.origin.x + edge.size.width).min(clip.origin.x + clip.size.width);
                let y1 = (edge.origin.y + edge.size.height).min(clip.origin.y + clip.size.height);
                if x1 > x0 && y1 > y0 {
                    edges.push(SpaceRect::new(x0, y0, x1 - x0, y1 - y0));
                }
            }
        }
        edges
    }
    pub(super) fn move_border_at(&self, pos: SpacePoint<Local>) -> Option<(CellRect, FillRange)> {
        let (rect, source) = self.move_source()?;
        self.move_edges(source, 4., SheetMoveMode::Replace)
            .iter()
            .any(|e| {
                pos.x >= e.origin.x
                    && pos.x < e.origin.x + e.size.width
                    && pos.y >= e.origin.y
                    && pos.y < e.origin.y + e.size.height
            })
            .then_some((rect, source))
    }
    fn move_cell_clamped(&self, pos: SpacePoint<Local>) -> (usize, usize) {
        let mut grid = self.sheet_grid();
        grid.spans = None;
        let size = self
            .geometry_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
            .size;
        grid.local(size)
            .cell_clamped_logical(pos.x, pos.y)
            .unwrap_or((0, 0))
    }
    pub(super) fn begin_move(
        &self,
        pos: SpacePoint<Local>,
        modifiers: openapp_platform::Modifiers,
    ) -> bool {
        let Some(copy) = move_copy_modifier(modifiers, openapp_geo::Platform::current()) else {
            return false;
        };
        let Some((rect, source)) = self.move_border_at(pos) else {
            return false;
        };
        let axis = match (rect.r1, rect.c1) {
            (None, Some(_)) => Some(false),
            (Some(_), None) => Some(true),
            _ => None,
        };
        let mode = move_mode(modifiers.shift, copy, axis != Some(false));
        let Some(commit) = self
            .interaction_policy
            .as_ref()
            .and_then(|policy| policy.prepare_move_mode(rect, mode))
        else {
            report_drag_move_refused(self.interaction_policy.is_some());
            return mode == SheetMoveMode::Replace;
        };
        if !commit.supports_mode(mode) {
            return false;
        }
        let (r, c) = self.move_cell_clamped(pos);
        self.move_drag.set(Some(MoveDrag {
            source,
            target: source,
            selection: self.selection.peek(),
            grab: (r.clamp(source.r0, source.r1), c.clamp(source.c0, source.c1)),
            start: pos,
            engaged: false,
            version: self.model.model_version(),
            insert: modifiers.shift,
            copy,
            axis,
            mode,
        }));
        *self.move_commit.borrow_mut() = Some(commit);
        true
    }
    pub(super) fn update_move(
        &self,
        pos: SpacePoint<Local>,
        modifiers: openapp_platform::Modifiers,
    ) -> bool {
        let Some(mut drag) = self.move_drag.get() else {
            return false;
        };
        let Some(copy) = move_copy_modifier(modifiers, openapp_geo::Platform::current()) else {
            self.cancel_move();
            self.disarm_autoscroll();
            return true;
        };
        if drag.version != self.model.model_version() || drag.selection != self.selection.peek() {
            self.cancel_move();
            return true;
        }
        let (r, c) = self.move_cell_clamped(pos);
        drag.insert = modifiers.shift;
        drag.copy = copy;
        drag.update(
            pos,
            r,
            c,
            self.rows.borrow().count(),
            self.cols.borrow().count(),
        );
        if self
            .move_commit
            .borrow()
            .as_ref()
            .is_none_or(|command| !command.supports_mode(drag.mode))
        {
            self.cancel_move();
            self.disarm_autoscroll();
            return true;
        }
        self.move_drag.set_if_changed(Some(drag));
        self.update_autoscroll(pos);
        true
    }
    pub(super) fn cancel_move(&self) {
        self.move_drag.set_if_changed(None);
        self.move_commit.borrow_mut().take();
    }
    pub(super) fn finish_move(
        &self,
        pos: SpacePoint<Local>,
        modifiers: openapp_platform::Modifiers,
    ) -> bool {
        if self.move_drag.get().is_none() {
            return false;
        }
        self.update_move(pos, modifiers);
        self.disarm_autoscroll();
        let drag = self.move_drag.get();
        self.move_drag.set_if_changed(None);
        let commit = self.move_commit.borrow_mut().take();
        if let Some(drag) = drag
            && drag.engaged
            // A copy inserted at its source boundary still adds another block.
            && (drag.target != drag.source || matches!(drag.mode, SheetMoveMode::InsertCopyDown | SheetMoveMode::InsertCopyRight))
            && drag.version == self.model.model_version()
            && drag.selection == self.selection.peek()
            && let Some(commit) = commit
        {
            if commit.supports_mode(drag.mode) {
                commit.commit_with_mode(
                    CellAddr::new(drag.target.r0 as u32, drag.target.c0 as u32),
                    drag.mode,
                );
            }
        }
        true
    }
    pub(super) fn paint_move_preview(&self, ctx: &mut PaintCtx<'_>, paint: &Paint) {
        let Some(drag) = self.move_drag.get() else {
            return;
        };
        if !drag.engaged
            || (drag.source == drag.target
                && !matches!(
                    drag.mode,
                    SheetMoveMode::InsertCopyDown | SheetMoveMode::InsertCopyRight
                ))
            || drag.version != self.model.model_version()
            || drag.selection != self.selection.peek()
        {
            return;
        }
        for edge in self.move_edges(drag.target, 3., drag.mode) {
            ctx.painter.fill_rect(
                self.place_visual(
                    self.geometry_bounds
                        .to_committed_rect_with_offset(edge, 0., 0.),
                ),
                paint,
            );
        }
    }
}

// Modifier decisions are values so Mac and Windows/Linux are covered on every host.
fn move_copy_modifier(
    modifiers: openapp_platform::Modifiers,
    platform: openapp_geo::Platform,
) -> Option<bool> {
    use openapp_platform::{ModifierMatch, Modifiers, Shortcut};
    // Shift selects insertion in the same MoveDrag; copy membership uses the
    // platform's canonical shortcut matcher, including virtual accelerator twins.
    let held = modifiers.with_shift(false);
    let copy = if platform == openapp_geo::Platform::MacOs {
        Modifiers::ALT
    } else {
        Modifiers::ACCELERATOR
    };
    if Shortcut::modifiers_match(copy, held, platform, ModifierMatch::Exact) {
        Some(true)
    } else if Shortcut::modifiers_match(Modifiers::NONE, held, platform, ModifierMatch::Exact) {
        Some(false)
    } else {
        None
    }
}
fn move_mode(insert: bool, copy: bool, rows: bool) -> SheetMoveMode {
    match (insert, copy, rows) {
        (false, false, _) => SheetMoveMode::Replace,
        (false, true, _) => SheetMoveMode::Copy,
        (true, false, true) => SheetMoveMode::InsertDown,
        (true, false, false) => SheetMoveMode::InsertRight,
        (true, true, true) => SheetMoveMode::InsertCopyDown,
        (true, true, false) => SheetMoveMode::InsertCopyRight,
    }
}
/// A sheet mounted with `drag_move(true)` and no interaction policy refuses
/// every move: say so (a debug-build stderr line and a trace event).
pub(super) fn report_drag_move_without_policy() {
    #[cfg(debug_assertions)]
    eprintln!(
        "[openapp] SheetView: drag_move(true) needs an interaction_policy whose \
         prepare_move returns a command; without one every move is refused"
    );
    openapp_trace::event!("sheet::drag_move_without_policy", "level" => "warn");
}

/// A move gesture the policy refused (or no policy prepared): a trace event
/// each time, and one debug-build stderr line per process (the first).
fn report_drag_move_refused(has_policy: bool) {
    static REPORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let first = !REPORTED.swap(true, std::sync::atomic::Ordering::Relaxed);
    #[cfg(debug_assertions)]
    if first {
        eprintln!(
            "[openapp] SheetView: a drag_move gesture was refused: {}",
            if has_policy {
                "the interaction policy's prepare_move returned no command"
            } else {
                "no interaction_policy is set"
            }
        );
    }
    #[cfg(not(debug_assertions))]
    let _ = first;
    openapp_trace::event!("sheet::drag_move_refused", "level" => "warn",
        "has_policy" => has_policy);
}

#[cfg(test)]
mod copy_modifier_tests {
    use super::*;
    use openapp_geo::Platform as P;
    use openapp_platform::Modifiers as M;
    #[test]
    fn every_modifier_set_keeps_copy_and_move_membership_exact() {
        // Bit positions: Shift, Control, Option/Alt, Command/Super, virtual
        // accelerator. Enumerate the admitted physical chords, including the
        // native Control + virtual twin off macOS, independently of the matcher.
        for platform in [P::MacOs, P::Windows, P::Linux] {
            let copy_sets: &[u8] = if platform == P::MacOs {
                &[4, 5]
            } else {
                &[2, 3, 16, 17, 18, 19]
            };
            for bits in 0u8..32 {
                let held = [M::SHIFT, M::CTRL, M::ALT, M::CMD, M::ACCELERATOR]
                    .into_iter()
                    .enumerate()
                    .filter(|(index, _)| bits & (1 << index) != 0)
                    .fold(M::NONE, |held, (_, flag)| held | flag);
                let expected = if bits <= 1 {
                    Some(false)
                } else if copy_sets.contains(&bits) {
                    Some(true)
                } else {
                    None
                };
                assert_eq!(
                    move_copy_modifier(held, platform),
                    expected,
                    "{platform:?}: modifier bits {bits:05b}"
                );
            }
        }
    }
    #[test]
    fn physical_copy_chords_do_not_confuse_command_control_and_alt_between_platforms() {
        for platform in [P::MacOs, P::Windows, P::Linux] {
            assert_eq!(move_copy_modifier(M::NONE, platform), Some(false));
            assert_eq!(move_copy_modifier(M::SHIFT, platform), Some(false));
            assert_eq!(move_copy_modifier(M::CMD, platform), None);
            assert_eq!(
                move_copy_modifier(M::ALT, platform),
                if platform == P::MacOs {
                    Some(true)
                } else {
                    None
                }
            );
            assert_eq!(
                move_copy_modifier(M::CTRL, platform),
                if platform == P::MacOs {
                    None
                } else {
                    Some(true)
                }
            );
            assert_eq!(
                move_copy_modifier(M::ACCELERATOR, platform),
                if platform == P::MacOs {
                    None
                } else {
                    Some(true)
                }
            );
        }
        assert_eq!(move_mode(true, true, true), SheetMoveMode::InsertCopyDown);
        assert_eq!(move_mode(true, true, false), SheetMoveMode::InsertCopyRight);
    }
}
