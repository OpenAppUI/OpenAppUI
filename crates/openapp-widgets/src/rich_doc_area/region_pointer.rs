//! Native regional pointer bytes in the SAME transient DocGesture owner.
use super::*;
use openapp_text::{Affinity, DocAddress, DocSelection, RegionId, RegionOccurrenceHint};
impl RichDocArea {
    pub(super) fn region_pointer_press(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
        hit: Option<&editing::PointerHit>,
    ) -> Option<EventResult> {
        let UiEvent::MouseDown {
            pos,
            button,
            modifiers,
            click_count,
            ..
        } = event
        else {
            return None;
        };
        if !matches!(button, MouseButton::Left | MouseButton::Right) {
            return None;
        }
        if !self.edit_gate.permits_input() {
            return Some(EventResult::Ignored);
        }
        let bounds = self.layout_bounds.get()?;
        let (address, hint) = hit?.region_target()?;
        let DocAddress::Region { region: source, .. } = address else {
            return None;
        };
        // Runtime's ordinary MouseDown ending commits at the original source
        // before this route. A direct/busy callback cannot move provisional input.
        if self.preedit.is_active() {
            return Some(EventResult::Handled);
        }
        if *button == MouseButton::Right {
            let selection = {
                let model = self.model.borrow_untracked();
                let view = super::region_source::RegionText::new(&model, source)?;
                let (byte, affinity) = view.position(address)?;
                let current = self.session.edit_state().selection;
                let contains = view
                    .position(current.caret)
                    .zip(view.position(current.anchor.unwrap_or(current.caret)))
                    .is_some_and(|((a, _), (b, _))| a != b && byte >= a.min(b) && byte <= a.max(b));
                if contains {
                    current
                } else {
                    view.selection(current, byte, affinity, false)?
                }
            };
            if !self.session.enter_region(selection.caret, Some(hint)) {
                return Some(EventResult::Handled);
            }
            self.session.set_selection(selection);
            self.pending_format.borrow_mut().take();
            self.history.borrow_mut().break_run();
            self.cell_selection.set_if_changed(Selection2D::default());
            self.publish_hover(None);
            return Some(self.open_context_menu(ctx, *pos, *modifiers));
        }
        self.publish_hover(None);
        if !modifiers.shift {
            if let Some((hit, object_hint)) = self.query_core().region_object_at(
                bounds,
                *pos,
                &super::preedit_cache::PreeditPublication::Committed,
                None,
            ) {
                if object_hint != hint
                    || !matches!(hit.address,DocAddress::Region{region,..}if region==source)
                {
                    return Some(EventResult::Ignored);
                }
                if !self.session.enter_region(hit.address, Some(hint)) {
                    return Some(EventResult::Handled);
                }
                self.pending_format.borrow_mut().take();
                self.cell_selection.set_if_changed(Selection2D::default());
                if let Some(id) = ctx.widget_id() {
                    ctx.request_focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(id));
                }
                return Some(self.handle_object_press(ctx, event, &hit, *click_count));
            }
        }
        let gesture = crate::editor::selection::SelectionModel::default();
        let selected = {
            let model = self.model.borrow_untracked();
            let view = super::region_source::RegionText::new(&model, source)?;
            let (byte, affinity) = view.position(address)?;
            let current = self.session.edit_state().selection;
            if modifiers.shift {
                let selected = view.selection(current, byte, affinity, true)?;
                let anchor = view.position(selected.anchor.unwrap_or(selected.caret))?.0;
                gesture.press(*pos, 1, Some(anchor), byte, |_, _| unreachable!());
                selected
            } else {
                let (a, b) =
                    gesture.press(*pos, *click_count, None, byte, |byte, granularity| {
                        view.unit(byte, granularity)
                    })?;
                let caret = view.address(
                    b,
                    if b == byte {
                        affinity
                    } else {
                        Affinity::Downstream
                    },
                )?;
                let anchor = view.address(a, Affinity::Downstream)?;
                DocSelection::new(caret).with_anchor((caret != anchor).then_some(anchor))
            }
        };
        if !self.session.enter_region(selected.caret, Some(hint)) {
            return Some(EventResult::Handled);
        }
        self.session.set_selection(selected);
        self.pending_format.borrow_mut().take();
        self.history.borrow_mut().break_run();
        self.cell_selection.set_if_changed(Selection2D::default());
        gestures::replace(
            &self.gesture,
            gestures::DocGesture::RegionText(gesture, source, hint, self.model.revision()),
        );
        if let Some(id) = ctx.widget_id() {
            ctx.request_focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(id));
        }
        crate::editor::caret::repaint(&self.editor_repaint);
        ctx.damage_caret();
        ctx.damage_selection();
        Some(EventResult::Handled)
    }
    pub(super) fn extend_region_pointer_selection(
        &self,
        gesture: &crate::editor::selection::SelectionModel<usize>,
        source: RegionId,
        hint: RegionOccurrenceHint,
        point: Point<Committed>,
    ) -> bool {
        if self.preedit.is_active() {
            return false;
        }
        let state = self.session.edit_state();
        if !matches!(state.selection.caret,DocAddress::Region{region,..}if region==source) {
            return false;
        }
        if !gesture.left_tolerance(point) {
            return true;
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return false;
        };
        let Some(address) = self.query_core().region_drag_hit(
            bounds,
            source,
            hint,
            point,
            &super::preedit_cache::PreeditPublication::Committed,
            None,
        ) else {
            return false;
        };
        let selection = {
            let model = self.model.borrow_untracked();
            let Some(view) = super::region_source::RegionText::new(&model, source) else {
                return false;
            };
            let Some((active, _)) = view.position(state.selection.caret) else {
                return false;
            };
            let Some((anchor, _)) =
                view.position(state.selection.anchor.unwrap_or(state.selection.caret))
            else {
                return false;
            };
            let Some((byte, affinity)) = view.position(address) else {
                return false;
            };
            let extended = gesture.extend(
                point,
                (anchor, active),
                || Some(byte),
                |byte, granularity| view.unit(byte, granularity).unwrap_or((byte, byte)),
            );
            let Some((a, b)) = extended else {
                return true;
            };
            let Some(caret) = view.address(
                b,
                if b == byte {
                    affinity
                } else {
                    Affinity::Downstream
                },
            ) else {
                return false;
            };
            let Some(anchor) = view.address(a, Affinity::Downstream) else {
                return false;
            };
            DocSelection::new(caret).with_anchor((caret != anchor).then_some(anchor))
        };
        self.session.set_selection(selection);
        self.session.set_region_occurrence(hint);
        crate::editor::caret::repaint(&self.editor_repaint);
        true
    }
}
