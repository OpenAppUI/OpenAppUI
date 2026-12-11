//! Model-backed editor IME registration and mutation policy.
use openapp_signals::SignalSetFallback as _;
use openapp_text::{pack_text_model, BytePos, Caret, TextError, TextModel, TextModelId};
use std::{ops::Range, rc::Rc};

pub(crate) struct SharedModelAdapter<M: TextModel + 'static> {
    pub(crate) inner: openapp_text::SharedTextModel<M>,
    pub(crate) gate: Rc<crate::editor::EditGate>,
    pub(crate) max_length: Option<usize>,
    pub(crate) single_line: bool,
}

impl<M: TextModel + 'static> SharedModelAdapter<M> {
    fn cap_ime_replace(&self, range: &Range<BytePos>, with: &str) -> Result<String, TextError> {
        let current = self.inner.borrow_untracked().len().0;
        if range.start.0 > range.end.0 || range.end.0 > current {
            return Err(TextError::InvalidByteRange);
        }
        self.gate
            .admit_bytes(current, range.end.0 - range.start.0, with, self.single_line)?;
        if self.max_length.is_none() {
            return Ok(crate::editor::user_replacement(
                0,
                0,
                with,
                self.single_line,
                None,
            ));
        }
        let inner = self.inner.borrow_untracked();
        let current = super::caret_edit::grapheme_count(&inner.text_slice(BytePos(0)..inner.len()));
        let removed = super::caret_edit::grapheme_count(&inner.text_slice(range.clone()));
        Ok(crate::editor::user_replacement(
            current,
            removed,
            with,
            self.single_line,
            self.max_length,
        ))
    }
}

impl<M: TextModel + 'static> TextModel for SharedModelAdapter<M> {
    fn set_typing_edit(&mut self, typing: bool) -> bool {
        self.inner.borrow_mut().set_typing_edit(typing)
    }

    fn break_typing_run(&mut self) {
        self.inner.borrow_mut().break_typing_run();
    }

    fn len(&self) -> BytePos {
        self.inner.borrow_untracked().len()
    }

    fn text_slice(&self, range: Range<BytePos>) -> std::borrow::Cow<'_, str> {
        let text = self.inner.borrow_untracked().text_slice(range).into_owned();
        std::borrow::Cow::Owned(text)
    }

    fn replace(&mut self, range: Range<BytePos>, with: &str) -> Result<BytePos, TextError> {
        if !self.gate.permits_edit() {
            return Ok(range.start);
        }
        let with = self.cap_ime_replace(&range, with)?;
        self.inner.borrow_mut().replace(range, &with)
    }

    fn replace_recording_caret(
        &mut self,
        range: Range<BytePos>,
        with: &str,
        caret_before: openapp_text::CaretPos,
    ) -> Result<BytePos, TextError> {
        if !self.gate.permits_edit() {
            return Ok(range.start);
        }
        let with = self.cap_ime_replace(&range, with)?;
        self.inner
            .borrow_mut()
            .replace_recording_caret(range, &with, caret_before)
    }

    fn try_undo(&mut self) -> Option<openapp_text::CaretPos> {
        self.inner.borrow_mut().try_undo()
    }

    fn try_redo(&mut self) -> Option<openapp_text::CaretPos> {
        self.inner.borrow_mut().try_redo()
    }

    fn try_begin_transaction(&mut self) -> bool {
        self.inner.borrow_mut().try_begin_transaction()
    }

    fn try_commit_transaction(&mut self) -> bool {
        self.inner.borrow_mut().try_commit_transaction()
    }

    fn can_set_composition(&self, range: &Range<usize>, text: &str) -> bool {
        if !self.gate.permits_edit() {
            return false;
        }
        let m = self.inner.borrow_untracked();
        if !m.can_set_composition(range, text) {
            return false;
        }
        let range = m.composition_range().unwrap_or(range.clone());
        range.start <= range.end
            && range.end <= m.len().0
            && self
                .gate
                .admit_bytes(m.len().0, range.end - range.start, text, self.single_line)
                .is_ok()
    }
    fn set_composition(&mut self, range: Range<usize>, text: &str) {
        if !self.can_set_composition(&range, text) {
            return;
        }
        if !self.gate.permits_edit() {
            return;
        }
        self.inner.borrow_mut().set_composition(range, text);
    }

    fn can_commit_composition(&self) -> bool {
        self.gate.permits_edit() && self.inner.input_is_writable()
    }
    fn commit_composition(&mut self) {
        if !self.gate.permits_edit() {
            return;
        }
        // Local settlement (navigation/focus/quit) must obey the same replacement
        // policy as a native Commit, while preedit itself retains native byte offsets.
        let replacement = {
            let inner = self.inner.borrow_untracked();
            inner.composition_range().map(|range| {
                let bytes = BytePos(range.start)..BytePos(range.end);
                let text = inner.text_slice(bytes.clone()).into_owned();
                (bytes, text)
            })
        };
        let normalized = replacement.map(|(range, text)| {
            let normalized = self.cap_ime_replace(&range, &text);
            (range, text, normalized)
        });
        let mut inner = self.inner.borrow_mut();
        if let Some((range, text, normalized)) = normalized {
            let Ok(normalized) = normalized else {
                return;
            };
            if normalized != text {
                let caret = inner.byte_to_caret_pos(range.start);
                if inner
                    .replace_recording_caret(range, &normalized, caret)
                    .is_err()
                {
                    return;
                }
            }
        }
        inner.commit_composition();
    }

    fn abort_composition(&mut self) {
        self.inner.borrow_mut().abort_composition();
    }

    fn composition_range(&self) -> Option<Range<usize>> {
        self.inner.borrow_untracked().composition_range()
    }

    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        self.inner.borrow_untracked().prev_boundary(pos)
    }

    fn next_boundary(&self, pos: BytePos) -> BytePos {
        self.inner.borrow_untracked().next_boundary(pos)
    }

    fn version(&self) -> u64 {
        self.inner.borrow_untracked().version()
    }
}

/// Register the shared model and install its canonical caret before publishing geometry.
pub(crate) fn binding<M: TextModel + 'static>(
    adapter: SharedModelAdapter<M>,
    caret_slot: openapp_signals::Signal<Option<Caret>>,
    document: impl FnOnce(Caret) -> Rc<dyn super::caret::EditDocument> + 'static,
) -> openapp_widget::ImeBinding {
    let payload = pack_text_model(Box::new(adapter) as Box<dyn TextModel>);
    openapp_widget::ImeBinding::model(payload, move |token| {
        let caret = Caret::new(TextModelId::from_token(token));
        caret_slot.set(Some(caret.clone()));
        super::caret::declaration(document(caret))
    })
}

/// Model completion has host-specific publication but one preedit damage policy.
pub(crate) fn notification(
    ctx: &mut openapp_widget::EventCtx<'_>,
    event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    bounds: Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    committed: impl FnOnce(),
) -> Option<openapp_widget::EventResult> {
    match event {
        openapp_platform::UiEvent::ImeModelCommitted => committed(),
        openapp_platform::UiEvent::ImeModelPreeditChanged => {
            if let Some(bounds) = bounds {
                ctx.damage_rect(openapp_geo::space::Rect::new(
                    0.0,
                    0.0,
                    bounds.size.width,
                    bounds.size.height,
                ));
            }
        }
        _ => return None,
    }
    Some(openapp_widget::EventResult::Handled)
}
