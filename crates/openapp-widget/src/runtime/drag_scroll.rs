//! Drag edge scrolling through the runtime's existing viewport declarations.
use super::*;
impl Runtime {
    pub(crate) fn drag_owner_live(&self, source: WidgetId) -> bool {
        let arena = self.arena.borrow();
        arena.get(source).is_some() && !arena.in_dropping_subtree(source)
    }
    /// The mounted source of the drag in flight.
    pub(super) fn drag_source_id(&self) -> Option<WidgetId> {
        self.runtime_active_drag
            .as_ref()
            .map(|drag| drag.source_id)
            .or(self.typed_drag_source)
    }
    fn drag_source_retired(&self) -> bool {
        let source = self
            .runtime_active_drag
            .as_ref()
            .map(|drag| drag.source_id)
            .or_else(|| self.pending_drag.as_ref().map(|drag| drag.widget_id))
            .or(self.typed_drag_source);
        source.is_some_and(|source| !self.drag_owner_live(source))
    }
    pub(super) fn reconcile_drag_owner(&mut self) {
        if self.drag_source_retired() {
            self.cancel_internal_drag();
        }
    }

    fn drag_scroll_plan(&self) -> Option<(crate::ScrollViewport, f32, f32)> {
        let (kind, _) = self.active_drag_payload.as_ref()?;
        let (target, _) = self.drop_placement.get()?;
        let cursor = self.pointer.position.get()?;
        let arena = self.arena.borrow();
        if self.drag_source_retired() {
            return None;
        }
        if arena.in_dropping_subtree(target) || !arena.drop_autoscroll(target, *kind) {
            return None;
        }
        fn edge(position: f32, start: f32, extent: f32) -> f32 {
            let band = 24.0f32.min(extent * 0.5);
            if position < start + band {
                position - start - band
            } else if position > start + extent - band {
                position - start - extent + band
            } else {
                0.0
            }
        }
        // The declaration may wrap a ScrollArea rather than live in its content.
        // Start at the actual hit leaf so both compositions use the same viewport
        // chain, and refuse a stale placement outside that chain.
        let path = hit_test(&arena, &self.bounds, self.root?, cursor);
        if !path.contains(&target) {
            return None;
        }
        let mut current = path.last().copied();
        while let Some(id) = current {
            if let (Some(viewport), Some(bounds), Some(local)) = (
                arena.scroll_viewport_for(id),
                self.bounds.get(id),
                self.map_pointer_to_widget_local(id, cursor),
            ) {
                let body = viewport.committed_body(bounds);
                let dx = if viewport.axes.horizontal() {
                    crate::edge_scroll::autoscroll_axis_step(edge(
                        local.x,
                        body.origin.x - bounds.origin.x,
                        body.size.width,
                    ))
                } else {
                    0.0
                };
                let dy = if viewport.axes.vertical() {
                    crate::edge_scroll::autoscroll_axis_step(edge(
                        local.y,
                        body.origin.y - bounds.origin.y,
                        body.size.height,
                    ))
                } else {
                    0.0
                };
                let dx = viewport.horizontal_runs(self.direction.peek()).delta(dx);
                let offset = viewport.controller.offset.peek();
                let size = viewport.controller.content_size.peek();
                let visible = viewport.controller.viewport_size.peek();
                let x = (offset.x + dx).clamp(0.0, (size.width - visible.width).max(0.0));
                let y = (offset.y + dy).clamp(0.0, (size.height - visible.height).max(0.0));
                if x != offset.x || y != offset.y {
                    return Some((viewport, x, y));
                }
                if (dx != 0.0 || dy != 0.0) && matches!(viewport.edge, crate::EdgePolicy::Contain) {
                    return None;
                }
            }
            current = arena.parent_of(id);
        }
        None
    }
    pub(super) fn reconcile_drag_scroll(&self) {
        if self.drag_scroll_plan().is_none() {
            self.drag_scroll_timer.borrow_mut().take();
            self.drag_scroll_pending.set(false);
            return;
        }
        if self.drag_scroll_timer.borrow().is_some() {
            return;
        }
        let pending = self.drag_scroll_pending.clone();
        let timer = crate::timer::with_timer_scope(&self.intervals, || {
            crate::timer::interval(crate::edge_scroll::AUTOSCROLL_PERIOD, move || {
                pending.set(true)
            })
        });
        *self.drag_scroll_timer.borrow_mut() = Some(timer);
    }
    pub(super) fn step_drag_scroll(&self) {
        if let Some((viewport, x, y)) = self.drag_scroll_plan() {
            viewport.scroll_axis_to(crate::ScrollbarAxis::Horizontal, x);
            viewport.scroll_axis_to(crate::ScrollbarAxis::Vertical, y);
            viewport.note_user_scroll();
            self.pointer.invalidate();
        } else {
            self.drag_scroll_timer.borrow_mut().take();
        }
    }
}
