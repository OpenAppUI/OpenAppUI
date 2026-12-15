//! Runtime IME target resolution. Model bytes never stand in for caret scalars.
use super::*;

pub(super) struct ModelByte(pub usize);
struct CaretScalar(usize);
pub(super) enum InputKind {
    Preedit,
    Commit,
}

impl Runtime {
    pub(super) fn ime_input_range(
        &self,
        id: WidgetId,
        token: crate::TextModelToken,
        kind: InputKind,
    ) -> Option<std::ops::Range<usize>> {
        let arena = self.arena.borrow();
        let registry = arena.text_registry();
        let len = registry.ime_text_len(token)?;
        if matches!(kind, InputKind::Commit) {
            if let Some(marked) = registry.ime_composition_range(token) {
                return Some(marked);
            }
        }
        if let Some(selection) = arena
            .caret_view_for(id, |v| v.selection_byte_range())
            .flatten()
        {
            return Some(selection);
        }
        let caret = arena
            .caret_view_for(id, |v| v.current_position())
            .flatten()
            .or_else(|| arena.caret_position_signal(id).map(|s| s.peek().usv))
            .map(CaretScalar);
        let byte = ModelByte(
            caret
                .and_then(|p| registry.caret_pos_to_byte_for(token, p.0))
                .unwrap_or(len),
        );
        Some(byte.0..byte.0)
    }

    pub(super) fn place_ime_caret(&self, id: WidgetId, byte: ModelByte) {
        let position = {
            let arena = self.arena.borrow();
            arena
                .ime_text_model_for(id)
                .and_then(|token| arena.text_registry().byte_to_caret_pos_for(token, byte.0))
                .map(CaretScalar)
        };
        if let Some(position) = position {
            self.arena
                .borrow()
                .caret_view_for(id, |v| v.set_position(position.0));
        }
    }
}

impl Runtime {
    /// Complete accepted model work only after releasing its mutation borrow.
    pub(super) fn complete_model_ime(
        &mut self,
        id: WidgetId,
        result: crate::ImeModelResult,
        event: UiEvent,
    ) -> crate::ImeEditOutcome {
        if result.outcome == crate::ImeEditOutcome::Applied {
            if let Some(byte) = result.caret_byte {
                self.place_ime_caret(id, ModelByte(byte));
            }
            self.notify_ime_model(id, event);
        }
        result.outcome
    }
    pub(super) fn publish_ime_change(&self) {
        self.ime_caret_dirty.set(true);
        self.publish_ime_state();
    }
}
