//! Text that is typed, composed or pasted plain looks like the text it
//! replaces, or at a caret like the text before it. A link ends where its text
//! ends.
use openapp_model::CellAddr;
use openapp_text::{
    Affinity, BytePos, DocSelection, DocTextEdit, ResolvedDocAddress, RichDocModel, RichStyle,
    StyledParagraphCell, StyledString, StyledTextModel, TextModel,
};

const PAGE: &str = "https://example.test";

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

#[test]
fn words_over_a_selection_in_a_cell_keep_its_look() {
    let mut model = RichDocModel::new();
    model.push_paragraph("body", RichStyle::plain());
    model.push_table(1, 1);
    let cell = StyledParagraphCell::with_text("bold", bold());
    assert!(model.set_table_cell(1, CellAddr::new(0, 0), cell));
    let address = |model: &RichDocModel, byte| {
        let caret = openapp_text::CellCaret::new(1, 0, 0, BytePos(byte));
        let affinity = Affinity::Downstream;
        model
            .address_of(ResolvedDocAddress::Cell { caret, affinity })
            .unwrap()
    };
    let selection = DocSelection::new(address(&model, 4)).with_anchor(Some(address(&model, 1)));
    model
        .edit_text(selection, DocTextEdit::Insert("ye"))
        .unwrap();
    let table = model.block(1).as_table().unwrap();
    assert_eq!(marked(&table.cell_or_default(0, 0).paras[0].text), "*bye*");
}

#[test]
fn typed_and_composed_words_go_on_like_the_text_before_the_caret() {
    for (caret, shown) in [
        (0, "xaa *bold* cc"),
        (3, "aa x*bold* cc"),
        (7, "aa *boldx* cc"),
        (10, "aa *bold* ccx"),
    ] {
        let mut typed = words();
        let mut composed = words();
        typed.replace(BytePos(caret)..BytePos(caret), "x").unwrap();
        composed.set_composition(caret..caret, "x");
        composed.commit_composition();
        assert_eq!(marked(&typed), shown, "typed at {caret}");
        assert_eq!(marked(&composed), shown, "composed at {caret}");
    }
    // At the very end of the text too.
    let mut text = StyledString::new();
    text.replace_styled(BytePos(0)..BytePos(0), "bold", bold());
    text.replace(BytePos(4)..BytePos(4), "er").unwrap();
    assert_eq!(marked(&text), "*bolder*");
}

#[test]
fn composed_words_over_a_selection_keep_its_look() {
    let mut text = words();
    text.set_composition(3..7, "n");
    text.set_composition(3..4, "new");
    text.commit_composition();
    assert_eq!(marked(&text), "aa *new* cc");
}

fn linked() -> StyledString {
    let mut text = StyledString::with_text("see ", RichStyle::plain());
    text.replace_styled(
        BytePos(4)..BytePos(4),
        "site",
        RichStyle::plain().with_link(Some(PAGE.into())),
    );
    text
}

#[test]
fn a_link_ends_where_its_text_ends() {
    let mut text = linked();
    text.replace(BytePos(8)..BytePos(8), " now").unwrap();
    assert_eq!(marked(&text), "see [site] now");
    // Inside it, and over all of it, words are still the link's.
    text.replace(BytePos(6)..BytePos(6), "x").unwrap();
    assert_eq!(marked(&text), "see [sixte] now");
    text.replace(BytePos(4)..BytePos(9), "page").unwrap();
    assert_eq!(marked(&text), "see [page] now");
}
