//! One early byte-admission policy for the existing four editor views.
use super::*;

use openapp_text::{CaretPos, TextError, TextModel};

/// Last refusal from an opted-in native editor admission policy. This is
/// feedback only: it grants no document/history authority and owns no text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextInputRefusal {
    /// The entire normalized replacement would exceed the resulting byte limit.
    Utf8ByteLimit {
        /// Configured resulting UTF-8 byte limit.
        limit: usize,
        /// Resulting length, saturated on arithmetic overflow.
        resulting_bytes: usize,
    },
    /// A non-IME paste/checked write must finish or cancel live composition first.
    CompositionActive,
}
openapp_geo::reflexive_eq!(TextInputRefusal);
impl EditGate {
    pub(crate) fn admit_bytes(
        &self,
        current: usize,
        removed: usize,
        text: &str,
        single_line: bool,
    ) -> Result<(), TextError> {
        let Some(limit) = self.max_utf8_bytes.get() else {
            return Ok(());
        };
        let added = if single_line {
            text.chars()
                .filter(|ch| !openapp_text::is_hard_break(*ch))
                .map(char::len_utf8)
                .sum()
        } else {
            text.len()
        };
        let remaining = current
            .checked_sub(removed)
            .ok_or(TextError::InvalidByteRange)?;
        let resulting = remaining.checked_add(added);
        // Existing over-limit originals may be reduced toward compliance. They
        // are never truncated at mount and Undo remains the model's authority.
        if resulting.is_some_and(|n| n <= limit || (current > limit && n < current)) {
            return Ok(());
        }
        self.refusal.set(Some(TextInputRefusal::Utf8ByteLimit {
            limit,
            resulting_bytes: resulting.unwrap_or(usize::MAX),
        }));
        Err(TextError::InputLimitExceeded)
    }
    pub(crate) fn admit_non_ime<M: TextModel + 'static>(
        &self,
        model: &openapp_text::SharedTextModel<M>,
    ) -> Result<(), TextError> {
        if self.max_utf8_bytes.get().is_some()
            && model.borrow_untracked().composition_range().is_some()
        {
            self.refusal.set(Some(TextInputRefusal::CompositionActive));
            return Err(TextError::EditInProgress);
        }
        Ok(())
    }
}
pub(crate) fn selected<M: TextModel + 'static>(
    gate: &EditGate,
    model: &openapp_text::SharedTextModel<M>,
    caret: &openapp_signals::Signal<Option<openapp_text::Caret>>,
    text: &str,
    single_line: bool,
) -> Result<(), TextError> {
    if gate.max_utf8_bytes.get().is_none() {
        return Ok(());
    }
    gate.admit_non_ime(model)?;
    let m = model.borrow_untracked();
    let slot = caret.peek();
    let removed = slot
        .as_ref()
        .and_then(|c| c.selection())
        .map_or(0, |range| {
            let a = m.caret_pos_to_byte(CaretPos(range.start)).0;
            let b = m.caret_pos_to_byte(CaretPos(range.end)).0;
            a.abs_diff(b)
        });
    gate.admit_bytes(m.len().0, removed, text, single_line)
}
pub(crate) fn checked<M: TextModel + 'static>(
    editor: &ModelEditor<M>,
    range: Option<std::ops::Range<usize>>,
    text: &str,
) -> Result<usize, TextError> {
    if editor
        .model
        .borrow_untracked()
        .composition_range()
        .is_some()
    {
        editor
            .gate
            .refusal
            .set(Some(TextInputRefusal::CompositionActive));
        return Err(TextError::EditInProgress);
    }
    {
        let m = editor.model.borrow_untracked();
        let range = range.clone().unwrap_or(0..m.len().0);
        if range.start > range.end || range.end > m.len().0 {
            return Err(TextError::InvalidByteRange);
        }
        editor
            .gate
            .admit_bytes(m.len().0, range.end - range.start, text, false)?;
    }
    // Programmatic text is verbatim like the existing trusted handle door.
    super::caret_edit::programmatic_replace(&editor.model, &editor.caret, range, text, || {
        editor.publish_programmatic()
    })
}
