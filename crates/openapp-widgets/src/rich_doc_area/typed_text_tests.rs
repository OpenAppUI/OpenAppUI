//! What is typed, pasted plain or put in by a command in a document looks like
//! the text it replaces, or at a caret like the text before it. A link ends
//! where its text ends.
use super::*;
use crate::editor::clipboard::{ClipboardDocument as _, ClipboardInput};
use openapp_test_worker::on_main;
use openapp_text::{DocTextEdit, RunEdit, SharedRichDocModel, StyledString};

const PAGE: &str = "https://example.test";

fn at(block: usize, byte: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(byte),
    }
}

fn bold() -> RichStyle {
    RichStyle::plain().with_bold(true)
}

/// "aa **bold** cc".
fn words() -> StyledString {
    let mut text = StyledString::with_text("aa ", RichStyle::plain());
    for (more, style) in [("bold", bold()), (" cc", RichStyle::plain())] {
        let end = text.len();
        text.replace_styled(end..end, more, style);
    }
    text
}

/// The text with `*` around what is bold and `[ ]` around what is linked.
fn marked(text: &StyledString) -> String {
    let mut shown = String::new();
    for (range, style) in text.runs_in(BytePos(0)..text.len()) {
        let mut words = text.text_slice(range).into_owned();
        if style.bold {
            words = format!("*{words}*");
        }
        if style.link.is_some() {
            words = format!("[{words}]");
        }
        shown.push_str(&words);
    }
    shown
}

fn document(model: &SharedRichDocModel) -> String {
    let model = model.borrow_untracked();
    let paragraphs = model.blocks().filter_map(|block| block.as_paragraph());
    let shown: Vec<String> = paragraphs.map(|p| marked(p.text())).collect();
    shown.join("\n")
}

fn editor(text: StyledString) -> (SharedRichDocModel, RichDocAreaHandle) {
    let mut model = RichDocModel::new();
    let runs: Vec<_> = text
        .runs_in(BytePos(0)..text.len())
        .map(|(range, style)| (text.text_slice(range).into_owned(), style.clone()))
        .collect();
    let mut caret = at(0, 0);
    for (words, style) in runs {
        caret = model.insert_styled_text(caret, &words, &style);
    }
    let document = SharedRichDocModel::new(model);
    let editor = rich_doc_area_shared(document.clone()).handle();
    (document, editor)
}

#[test]
fn words_over_a_selection_in_a_document_keep_its_look() {
    on_main(|| {
        let writes: [fn(&SharedRichDocModel, &RichDocAreaHandle); 4] = [
            |model, editor| {
                editor.select(at(0, 3)..at(0, 7));
                editor.insert_text(model.revision(), "new").unwrap();
            },
            // Selected from its end to its start.
            |model, editor| {
                editor.select(at(0, 7)..at(0, 3));
                editor.insert_text(model.revision(), "new").unwrap();
            },
            |_, editor| {
                editor.select(at(0, 3)..at(0, 7));
                assert!(editor
                    .clipboard_apply(ClipboardInput::Document(PasteContent::Plain("new".into()))));
            },
            |_, editor| {
                assert_eq!(editor.replace(at(0, 3)..at(0, 7), "new"), Ok(at(0, 6)));
            },
        ];
        for (index, write) in writes.into_iter().enumerate() {
            let (model, editor) = editor(words());
            write(&model, &editor);
            assert_eq!(document(&model), "aa *new* cc", "{index}");
            assert!(editor.undo());
            assert_eq!(document(&model), "aa *bold* cc", "{index}");
        }
    });
}

/// The app puts in another text: it does not start in the bold of the old one.
#[test]
fn a_new_text_for_the_whole_document_is_plain() {
    on_main(|| {
        let (model, editor) = editor(words());
        editor.replace(at(0, 0)..at(0, 3), "").unwrap();
        editor.set_text("one\ntwo");
        assert_eq!(document(&model), "one\ntwo");
    });
}

#[test]
fn a_selection_that_starts_plain_is_replaced_by_plain_words() {
    on_main(|| {
        let (model, editor) = editor(words());
        editor.replace(at(0, 0)..at(0, 7), "x\ny").unwrap();
        assert_eq!(document(&model), "x\ny cc");
        // From the end of a line, where there is no character to look like.
        editor.select(at(0, 1)..at(1, 0));
        editor.insert_text(model.revision(), "z").unwrap();
        assert_eq!(document(&model), "xzy cc");
    });
}

#[test]
fn words_and_paragraphs_after_a_link_in_a_document_are_not_linked() {
    on_main(|| {
        let (model, editor) = editor(StyledString::with_text("see ", RichStyle::plain()));
        editor.set_caret(at(0, 4));
        let link = Some(PAGE.to_owned());
        editor
            .insert_linked_text(model.revision(), "site", link)
            .unwrap();
        editor.edit_story_text(DocTextEdit::Split);
        editor.edit_story_text(DocTextEdit::Insert("next"));
        assert_eq!(document(&model), "see [site]\nnext");
        editor.set_caret(at(0, 8));
        editor.edit_story_text(DocTextEdit::Insert("!"));
        assert_eq!(document(&model), "see [site]!\nnext");
    });
}

/// An app can turn a link on at the caret, as it does bold.
#[test]
fn a_link_turned_on_at_the_caret_holds_for_the_words_typed_there() {
    on_main(|| {
        let (model, editor) = editor(StyledString::with_text("see ", RichStyle::plain()));
        editor.set_caret(at(0, 4));
        editor
            .edit_characters(model.revision(), RunEdit::Link(Some(PAGE.into())))
            .unwrap();
        for letter in ["s", "i", "t", "e"] {
            editor.edit_story_text(DocTextEdit::Insert(letter));
        }
        assert_eq!(document(&model), "see [site]");
        editor
            .edit_characters(model.revision(), RunEdit::Link(None))
            .unwrap();
        editor.edit_story_text(DocTextEdit::Insert("!"));
        assert_eq!(document(&model), "see [site]!");
    });
}
