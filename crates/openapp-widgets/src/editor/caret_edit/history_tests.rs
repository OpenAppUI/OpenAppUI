use super::{restore_text_history, HistoryDirection};
use openapp_text::{
    BytePos, Caret, CaretPos, EditHistory, RichStyle, SharedTextModel, StyledString, TextModel,
    TextModelId,
};
use openapp_widget::TextModelToken;

fn exercise<M: TextModel + 'static>(source: M) {
    let model = SharedTextModel::new(source);
    let caret = Caret::new(TextModelId::from_token(TextModelToken::new(700)));
    model
        .borrow_mut()
        .replace_recording_caret(BytePos(1)..BytePos(5), "é", CaretPos(2))
        .unwrap();
    caret.set_selection(CaretPos(0)..CaretPos(1));
    assert!(restore_text_history(
        &model,
        Some(&caret),
        HistoryDirection::Undo
    ));
    assert_eq!(model.borrow_untracked().full_text().as_ref(), "A🦀B");
    assert_eq!(caret.peek_position(), CaretPos(2));
    assert_eq!(
        caret.selection(),
        None,
        "history restoration collapses selection"
    );
    assert!(restore_text_history(
        &model,
        Some(&caret),
        HistoryDirection::Redo
    ));
    assert_eq!(model.borrow_untracked().full_text().as_ref(), "AéB");
    assert_eq!(caret.peek_position(), CaretPos(2));
}

#[test]
fn plain_history_restores_unicode_caret_and_collapses_selection() {
    crate::test_worker::on_main(|| {
        exercise(EditHistory::new(openapp_text::GapBuffer::from(
            "A🦀B".to_owned(),
        )))
    });
}

#[test]
fn styled_history_uses_the_same_caret_restore_operation() {
    crate::test_worker::on_main(|| exercise(StyledString::with_text("A🦀B", RichStyle::plain())));
}

#[test]
fn history_can_restore_before_a_caret_is_installed() {
    crate::test_worker::on_main(|| {
        let model = SharedTextModel::new(EditHistory::new(openapp_text::GapBuffer::from(
            "before".to_owned(),
        )));
        model
            .borrow_mut()
            .replace_recording_caret(BytePos(0)..BytePos(6), "after", CaretPos(6))
            .unwrap();
        assert!(restore_text_history(&model, None, HistoryDirection::Undo));
        assert_eq!(model.borrow_untracked().full_text().as_ref(), "before");
    });
}

#[test]
fn absent_history_leaves_existing_caret_and_selection_unchanged() {
    crate::test_worker::on_main(|| {
        let model = SharedTextModel::new(openapp_text::GapBuffer::from("plain".to_owned()));
        let caret = Caret::new(TextModelId::from_token(TextModelToken::new(701)));
        caret.set_selection(CaretPos(1)..CaretPos(3));
        let before = caret.selection();
        assert!(!restore_text_history(
            &model,
            Some(&caret),
            HistoryDirection::Undo
        ));
        assert!(!restore_text_history(
            &model,
            Some(&caret),
            HistoryDirection::Redo
        ));
        assert_eq!(caret.peek_position(), CaretPos(3));
        assert_eq!(caret.selection(), before);
        assert_eq!(model.borrow_untracked().full_text().as_ref(), "plain");
    });
}

#[test]
fn checkpoint_absence_preserves_false_result_even_if_model_restored_content() {
    struct NoCheckpoint(openapp_text::GapBuffer);
    impl TextModel for NoCheckpoint {
        fn len(&self) -> BytePos {
            TextModel::len(&self.0)
        }
        fn text_slice(&self, range: std::ops::Range<BytePos>) -> std::borrow::Cow<'_, str> {
            self.0.text_slice(range)
        }
        fn replace(
            &mut self,
            range: std::ops::Range<BytePos>,
            text: &str,
        ) -> Result<BytePos, openapp_text::TextError> {
            TextModel::replace(&mut self.0, range, text)
        }
        fn set_composition(&mut self, range: std::ops::Range<usize>, text: &str) {
            self.0.set_composition(range, text);
        }
        fn commit_composition(&mut self) {
            self.0.commit_composition();
        }
        fn composition_range(&self) -> Option<std::ops::Range<usize>> {
            self.0.composition_range()
        }
        fn prev_boundary(&self, position: BytePos) -> BytePos {
            self.0.prev_boundary(position)
        }
        fn next_boundary(&self, position: BytePos) -> BytePos {
            self.0.next_boundary(position)
        }
        fn version(&self) -> u64 {
            self.0.version()
        }
        fn try_undo(&mut self) -> Option<CaretPos> {
            self.0 = openapp_text::GapBuffer::from("restored");
            None
        }
    }
    crate::test_worker::on_main(|| {
        let model = SharedTextModel::new(NoCheckpoint(openapp_text::GapBuffer::from("edited")));
        let caret = Caret::new(TextModelId::from_token(TextModelToken::new(702)));
        caret.set_position(CaretPos(2));
        assert!(!restore_text_history(
            &model,
            Some(&caret),
            HistoryDirection::Undo
        ));
        assert_eq!(model.borrow_untracked().full_text().as_ref(), "restored");
        assert_eq!(caret.peek_position(), CaretPos(2));
    });
}
