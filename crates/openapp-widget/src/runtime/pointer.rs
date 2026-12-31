//! Per-window pointer presentation state. Geometry and event routing remain in
//! their existing owners; this object owns only presentation and its lifetime.
use super::*;

use openapp_signals::ReadObserver;

pub(crate) struct PointerPresentation {
    pub position: Cell<Option<Point>>,
    pub present: Cell<bool>,
    pub gesture_authority: Cell<bool>,
    pub hold: Cell<Option<crate::event::GestureHold>>,
    pub hold_modal: Cell<Option<openapp_geo::WidgetId>>,
    pub authority: Cell<bool>,
    pub native_facts: Cell<bool>,
    pub epoch: Cell<u64>,
    pub observer: Rc<ReadObserver>,
    pub revision: Cell<u64>,
    pub served: Cell<(u64, u64)>,
    pub applied: Cell<Option<(CursorIcon, u64)>>,
    pub resolved: Cell<CursorIcon>,
    pub reconciling: Rc<Cell<bool>>,
}
impl Default for PointerPresentation {
    fn default() -> Self {
        let observer = Rc::new(ReadObserver::new());
        observer.suspend();
        Self {
            position: Cell::new(None),
            present: Cell::new(false),
            gesture_authority: Cell::new(false),
            hold: Cell::new(None),
            hold_modal: Cell::new(None),
            authority: Cell::new(false),
            native_facts: Cell::new(false),
            epoch: Cell::new(0),
            observer,
            revision: Cell::new(1),
            served: Cell::new((0, 0)),
            applied: Cell::new(None),
            resolved: Cell::new(CursorIcon::Default),
            reconciling: Rc::new(Cell::new(false)),
        }
    }
}
impl PointerPresentation {
    pub fn invalidate(&self) {
        self.revision.set(self.revision.get().wrapping_add(1));
    }
    pub fn moved(&self, pos: Point) {
        self.present.set(true);
        let changed = self.position.replace(Some(pos)) != Some(pos);
        let entered = !self.authority.replace(true);
        if changed || entered {
            self.invalidate();
        }
    }
    pub fn leave(&self) {
        self.present.set(false);
        if self.native_facts.get() && self.gesture_authority.get() {
            self.invalidate();
            return;
        }
        self.position.set(None);
        self.authority.set(false);
        self.applied.set(None);
        self.observer.suspend();
        self.invalidate();
    }
}

pub(crate) struct ReconcileGuard(pub Rc<Cell<bool>>);
impl Drop for ReconcileGuard {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl Runtime {
    /// Apply after query/hover convergence, deduplicating only successful calls
    /// within the current native authority epoch. Failed sinks remain retryable.
    pub(super) fn set_cursor_icon(&self, icon: CursorIcon) {
        self.pointer.resolved.set(icon);
        if self.pointer.native_facts.get() && (!self.pointer.authority.get() || self.is_occluded())
        {
            return;
        }
        let applied = (icon, self.pointer.epoch.get());
        if self.pointer.applied.get() == Some(applied) {
            return;
        }
        if self.window_sink().cursor_icon(icon) {
            self.pointer.applied.set(Some(applied));
        } else {
            self.pointer.applied.set(None);
        }
    }

    /// Resolve one prepared physical surface and its cursor contribution.
    fn query_pointer_surface(&self, pos: Point) -> (CursorIcon, Vec<WidgetId>) {
        if !self.pointer.present.get() {
            return (CursorIcon::Default, Vec::new());
        }
        let Some(root) = self.root else {
            return (CursorIcon::Default, Vec::new());
        };
        let arena = self.arena.borrow();
        let hit = crate::hit_test::hit_test_mapped(&arena, &self.bounds, root, pos);
        let mut resolved = CursorIcon::Default;
        let mut path = Vec::new();
        // Card `w3-05`: from the first DISABLED node down, the pointer shows the
        // default arrow — a disabled control advertises no affordance (no text
        // I-beam, no pointing hand). The path still records every node, so
        // hover and tooltips keep working over it.
        let mut in_disabled = false;
        for entry in hit.entries {
            if arena.in_dropping_subtree(entry.id) {
                continue;
            }
            if let (Some(widget), Some(rect)) = (arena.get(entry.id), self.bounds.get(entry.id)) {
                path.push(entry.id);
                let local = openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    entry.position.x - rect.origin.x,
                    entry.position.y - rect.origin.y,
                );
                if arena.pseudo_state_bits(entry.id) & pseudo::DISABLED != 0 {
                    in_disabled = true;
                    resolved = CursorIcon::Default;
                }
                // Gated on a HELD CURSOR, not on any hold (U5-2): a cursorless
                // gesture hold keeps the hover cursor mid-drag.
                if self
                    .pointer
                    .hold
                    .get()
                    .is_none_or(|hold| hold.icon.is_none())
                    && !in_disabled
                {
                    if let Some(icon) = crate::cursor::resolve_node_cursor(widget, local) {
                        resolved = icon;
                    }
                }
            }
        }
        debug_assert_eq!(hit.generation, self.bounds.generation());
        (resolved, path)
    }

    pub(crate) fn pointer_facts_changed(&mut self, facts: openapp_platform::PointerFacts) {
        self.pointer.native_facts.set(true);
        let changed = self.pointer.position.get() != facts.position
            || self.pointer.authority.get() != facts.authority
            || self.pointer.epoch.get() != facts.generation
            || self.pointer.present.get() != facts.present
            || self.pointer.gesture_authority.get() != facts.gesture_authority;
        self.pointer
            .position
            .set(if facts.present || facts.gesture_authority {
                facts.position
            } else {
                None
            });
        self.pointer.present.set(facts.present);
        self.pointer.gesture_authority.set(facts.gesture_authority);
        self.pointer.authority.set(facts.authority);
        self.pointer.epoch.set(facts.generation);
        if changed {
            self.pointer.invalidate();
        }
        if !facts.authority || (!facts.present && !facts.gesture_authority) {
            self.pointer.observer.suspend();
            self.pointer.applied.set(None);
        }
        if !facts.present || !facts.authority {
            self.publish_physical_hover(&[]);
        }
    }

    pub(super) fn cancel_pointer_hold(&self) {
        if let Some(hold) = self.pointer.hold.take() {
            if !self.id_in_pending_drop_subtree(hold.owner) {
                if let Some(widget) = self.arena.borrow().get(hold.owner) {
                    widget.cancel_pointer_gesture();
                }
            }
            self.pointer.invalidate();
        }
    }

    /// Retire every pointer press owner without delivering a release action.
    /// A window blur may send the eventual MouseUp to another application.
    pub(super) fn cancel_pointer_interaction(&mut self) {
        self.cancel_pointer_hold();
        self.cancel_internal_drag();
        self.produce_item_pointer(Point::ZERO, &[], Some(false));
        if let Some(id) = self.mouse_down_target.take() {
            if self
                .arena
                .borrow()
                .set_pseudo_state_bit(id, pseudo::ACTIVE, false)
            {
                self.mark_paint_dirty(id);
            }
        }
        self.produce_active_within_bits();
        self.release_thumb();
        self.pointer.invalidate();
    }

    pub(crate) fn pointer_released_without_position(&mut self, button: MouseButton) {
        if self
            .pointer
            .hold
            .get()
            .is_some_and(|hold| hold.button == button)
        {
            self.cancel_pointer_hold();
        }
        if button == MouseButton::Left {
            if let Some(id) = self.mouse_down_target.take() {
                if self
                    .arena
                    .borrow()
                    .set_pseudo_state_bit(id, pseudo::ACTIVE, false)
                {
                    self.mark_paint_dirty(id);
                }
            }
        }
        self.produce_active_within_bits();
        self.pointer.invalidate();
    }

    /// The left button came up at an unknown place: an in-app drag, begun or
    /// about to begin, has nowhere to land and ends here. Left alone, the next
    /// move would carry it on with no button held.
    pub(crate) fn cancel_drag_without_position(&mut self) {
        if self.pending_drag.is_some() || self.runtime_active_drag.is_some() {
            self.cancel_internal_drag();
        }
    }

    /// Maintain pointer presentation without dispatching synthetic input or
    /// entering a paint frame. WidgetApp calls this before choosing its wake.
    pub(crate) fn reconcile_pointer(&mut self) {
        if self.pointer.reconciling.replace(true) {
            return;
        }
        let _guard = ReconcileGuard(self.pointer.reconciling.clone());
        let Some(pos) = self
            .pointer
            .position
            .get()
            .filter(|_| self.pointer.authority.get() && !self.is_occluded())
        else {
            self.pointer.observer.suspend();
            self.publish_physical_hover(&[]);
            return;
        };
        self.prepare_geometry();
        if self.pointer.hold.get().is_some_and(|hold| {
            self.arena.borrow().get(hold.owner).is_none()
                || self.id_in_pending_drop_subtree(hold.owner)
                || self.pointer.hold_modal.get() != self.dialog_stack_topmost_id()
        }) {
            self.cancel_pointer_hold();
            self.pointer.invalidate();
        }
        let revision = (self.pointer.revision.get(), self.bounds.generation());
        if self.active_drag_payload.is_none()
            && self.pointer.served.get() == revision
            && !self.pointer.observer.is_dirty()
            && self.pointer.applied.get().is_some()
        {
            return;
        }
        // Resolve drag hover once, before the tracked presentation passes: it
        // writes the targets' `hovered` signals and the placement, and a write
        // inside the tracked closure dirties the very observer it is tracked by,
        // so the passes never converge. Frame ticks re-resolve it during a drag.
        if self.active_drag_payload.is_some() {
            self.update_drag_hover(pos);
        }
        let observer = self.pointer.observer.clone();
        for pass in 0..8 {
            let served = observer.revision();
            let geometry = (self.pointer.revision.get(), self.bounds.generation());
            let (icon, path) = observer.track(|| {
                let (physical_icon, path) = self.query_pointer_surface(pos);
                let icon = if self.active_drag_payload.is_some() {
                    if let Some((_, context)) = self.drop_placement.get() {
                        match context.operation {
                            crate::DragOperation::Copy => CursorIcon::Copy,
                            crate::DragOperation::Move => CursorIcon::Move,
                            crate::DragOperation::Link => CursorIcon::Pointer,
                        }
                    } else {
                        CursorIcon::NotAllowed
                    }
                } else if let Some((owner, held)) = self
                    .pointer
                    .hold
                    .get()
                    .and_then(|hold| Some((hold.owner, hold.icon?)))
                {
                    // Only a hold that carries a cursor pins it; a cursorless
                    // hold (slider, text drag) keeps hover resolution (U5-2).
                    let arena = self.arena.borrow();
                    arena
                        .get(owner)
                        .and_then(|widget| widget.style_properties())
                        .and_then(|props| props.cursor.as_ref())
                        .map(|cursor| cursor.get())
                        .or_else(|| {
                            arena
                                .get(owner)
                                .and_then(|widget| widget.pointer_gesture_cursor())
                        })
                        .unwrap_or(held)
                } else {
                    physical_icon
                };
                (icon, path)
            });
            self.publish_physical_hover(&path);
            // D1: settle the hover-driven derived cursor declaration ONLY when
            // NOT inside a dispatch. Post-dispatch reconciliation (dispatch_depth
            // > 0) must not settle — a running handler's writes are still queued
            // and re-running USER deriveds here is the ARCH §4.2 breach the
            // contract witnesses pin (loop convergence is owned by
            // `observer.acknowledge`, not by settling). In the frame path /
            // before-wake reconciliation (dispatch_depth == 0) the step-4 flush
            // already fixed user deriveds, so this settles only the cursor
            // declaration, exactly as before D1.
            if self.dispatch_depth.get() == 0 {
                SignalRuntime::settle_derived();
            }
            self.pointer.served.set(geometry);
            observer.acknowledge(served);
            // Hover may affect layout or the declaration itself. Reprepare only
            // when its writes invalidated geometry; never replay widget input.
            let invalidated = {
                let visited = self.geometry_visited.borrow();
                self.geometry_preparation_invalidated(&visited)
            };
            if invalidated {
                self.prepare_geometry();
            }
            if !observer.is_dirty()
                && self.pointer.served.get()
                    == (self.pointer.revision.get(), self.bounds.generation())
            {
                self.set_cursor_icon(icon);
                break;
            }
            assert!(pass < 7, "pointer presentation did not converge");
        }
    }
}
