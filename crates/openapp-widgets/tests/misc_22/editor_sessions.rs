//! Carets, selections and undo through longer sequences: two views of one text,
//! edits by the app, input methods, several carets and structural sheet changes.
use openapp_geo::{Point, Size, WidgetId};
use openapp_grid::engine::Selection2D;
use openapp_model::{CellAddr, CellContent, CellValue, GridStructure, SparseGridModel};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Clipboard, Key, Modifiers};
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{
    BytePos, DocCaret, EditHistory, GapBuffer, RichDocModel, RichStyle, SharedRichDocModel,
    SharedTextModel, StyledString, StyledTextModel, TextModel,
};
use openapp_widget::build_arena::paint_build;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{
    code_area_shared, column, container, rich_doc_area_shared, rich_text_area,
    rich_text_area_shared, rich_text_field, rich_text_field_shared, sheet_view, text_area,
    text_area_shared, text_field, text_field_shared,
};
use openapp_widgets_testkit::{on_main, MountSpec};
use std::rc::Rc;

type Harness = HeadlessHarness<WidgetApp>;
const ACCEL: Modifiers = Modifiers::NONE.with_ctrl(true).with_accelerator(true);
const SHIFT: Modifiers = Modifiers::NONE.with_shift(true);

fn mount(editors: Vec<Box<dyn Widget>>) -> Harness {
    let size = Size {
        width: 640.0,
        height: 320.0,
    };
    let mut h = MountSpec::new(size)
        .unpainted()
        .install(WidgetApp::new_once(move || {
            let wells = editors.into_iter().fold(column(), |column, editor| {
                column.child(container().width(600.0).height(140.0).body(editor))
            });
            WidgetApp::root(wells)
        }));
    for _ in 0..3 {
        h.tick();
    }
    h
}

/// The caret and the selection of one view, in characters (bytes for code; the
/// texts below are ASCII).
type Read = Box<dyn Fn() -> (usize, Option<(usize, usize)>)>;
/// An edit by the app: the replaced bytes and the new text.
type Edit = Box<dyn Fn(usize, usize, &str)>;
struct View {
    id: WidgetId,
    select: Box<dyn Fn(usize, usize)>,
    read: Read,
}
struct Split {
    h: Harness,
    first: View,
    second: View,
    text: Box<dyn Fn() -> String>,
    app_edit: Edit,
}

macro_rules! split {
    ($ctor:path, $model:expr, $select:expr, $read:expr) => {{
        install_default_text_model_registry_factory();
        let model = SharedTextModel::new($model);
        let (a, b) = paint_build(|| ($ctor(model.clone()), $ctor(model.clone())));
        let (first, second) = (a.handle(), b.handle());
        let editors = paint_build(|| -> Vec<Box<dyn Widget>> {
            vec![a.build().into_boxed_widget(), b.build().into_boxed_widget()]
        });
        let h = mount(editors);
        macro_rules! view {
            ($handle:expr) => {{
                let (to, from) = ($handle.clone(), $handle.clone());
                View {
                    id: $handle.widget_id().expect("mounted"),
                    select: Box::new(move |x, y| $select(&to, x, y)),
                    read: Box::new(move || $read(&from)),
                }
            }};
        }
        let (shown, edited) = (model.clone(), model);
        Split {
            h,
            first: view!(first),
            second: view!(second),
            text: Box::new(move || shown.borrow_untracked().full_text().into_owned()),
            app_edit: Box::new(move |x, y, text| {
                edited
                    .replace(BytePos(x)..BytePos(y), text)
                    .expect("edit in range");
            }),
        }
    }};
    ($ctor:path, $model:expr) => {
        split!(
            $ctor,
            $model,
            |handle: &_, x, y| select_in(handle, x, y),
            |handle: &_| read_from(handle)
        )
    };
}

trait TextView {
    fn select_range(&self, x: usize, y: usize);
    fn caret_and_selection(&self) -> (usize, Option<(usize, usize)>);
}
macro_rules! text_view {
    ($($handle:ident: $model:ident),*) => {$(
        impl<M: $model + 'static> TextView for openapp_widgets::$handle<M> {
            fn select_range(&self, x: usize, y: usize) {
                self.select(x..y);
            }
            fn caret_and_selection(&self) -> (usize, Option<(usize, usize)>) {
                let caret = self.caret().expect("mounted caret");
                let selection = caret.peek_selection().map(|r| (r.start, r.end));
                (caret.peek_position().0, selection)
            }
        }
    )*};
}
text_view!(
    TextFieldHandle: TextModel,
    TextAreaHandle: TextModel,
    RichTextFieldHandle: StyledTextModel,
    RichTextAreaHandle: StyledTextModel
);
fn select_in(view: &impl TextView, x: usize, y: usize) {
    view.select_range(x, y);
}
fn read_from(view: &impl TextView) -> (usize, Option<(usize, usize)>) {
    view.caret_and_selection()
}

fn plain(text: &str) -> EditHistory<GapBuffer> {
    EditHistory::new(GapBuffer::from(text))
}
fn styled(text: &str) -> StyledString {
    StyledString::with_text(text, RichStyle::plain())
}

/// Every editor of plain or styled text, in two views of "abcdef".
fn splits() -> Vec<(&'static str, Split)> {
    vec![
        ("text field", split!(text_field_shared, plain("abcdef"))),
        ("text area", split!(text_area_shared, plain("abcdef"))),
        (
            "rich field",
            split!(rich_text_field_shared, styled("abcdef")),
        ),
        ("rich area", split!(rich_text_area_shared, styled("abcdef"))),
        ("code area", code_split()),
    ]
}
fn code_split() -> Split {
    install_default_text_model_registry_factory();
    let model = SharedTextModel::new(plain("abcdef"));
    let (a, b) = paint_build(|| {
        (
            code_area_shared(model.clone()),
            code_area_shared(model.clone()),
        )
    });
    let (first, second) = (a.handle(), b.handle());
    let h = mount(vec![a.into_boxed_widget(), b.into_boxed_widget()]);
    let view = |handle: &openapp_widgets::CodeAreaHandle<_>| {
        let (to, from) = (handle.clone(), handle.clone());
        View {
            id: handle.widget_id().expect("mounted"),
            select: Box::new(move |x, y| {
                if x == y {
                    to.set_caret(x);
                } else {
                    to.select(x..y);
                }
            }),
            read: Box::new(move || (from.caret(), from.selection().map(|r| (r.start, r.end)))),
        }
    };
    let (shown, edited) = (model.clone(), model);
    Split {
        first: view(&first),
        second: view(&second),
        h,
        text: Box::new(move || shown.borrow_untracked().full_text().into_owned()),
        app_edit: Box::new(move |x, y, text| {
            edited
                .replace(BytePos(x)..BytePos(y), text)
                .expect("edit in range");
        }),
    }
}

#[test]
fn a_second_views_caret_and_selection_stay_on_their_text() {
    on_main(|| {
        for (name, mut s) in splits() {
            (s.second.select)(4, 6);
            s.h.click(s.first.id);
            (s.first.select)(1, 1);
            s.h.type_str("XY");
            s.h.tick();
            assert_eq!((s.text)(), "aXYbcdef", "{name}");
            assert_eq!(
                (s.second.read)(),
                (8, Some((6, 8))),
                "{name}: typing before"
            );
            s.h.chord(ACCEL, Key::Character("z".into()));
            s.h.tick();
            assert_eq!((s.text)(), "abcdef", "{name}");
            assert_eq!((s.second.read)(), (6, Some((4, 6))), "{name}: undo");
        }
    });
}

#[test]
fn a_caret_stays_on_its_text_when_the_app_edits_it() {
    on_main(|| {
        for (name, mut s) in splits() {
            s.h.click(s.first.id);
            (s.first.select)(3, 3);
            (s.app_edit)(0, 2, "12345");
            s.h.tick();
            assert_eq!((s.first.read)(), (6, None), "{name}");
            s.h.type_str("!");
            assert_eq!((s.text)(), "12345c!def", "{name}");
        }
    });
}

#[test]
fn backspace_works_after_the_app_deletes_the_selected_text() {
    on_main(|| {
        for (name, mut s) in splits() {
            s.h.click(s.first.id);
            (s.first.select)(2, 4);
            (s.app_edit)(2, 4, "");
            s.h.tick();
            assert_eq!((s.first.read)(), (2, None), "{name}");
            s.h.press_key(Key::Backspace);
            assert_eq!((s.text)(), "aef", "{name}");
        }
    });
}

#[test]
fn a_second_document_views_caret_follows_its_paragraph() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let mut doc = RichDocModel::new();
        for line in ["first", "second", "third"] {
            doc.push_paragraph(line, RichStyle::plain());
        }
        let model = SharedRichDocModel::new(doc);
        let (a, b) = paint_build(|| {
            (
                rich_doc_area_shared(model.clone()),
                rich_doc_area_shared(model.clone()),
            )
        });
        let (first, second) = (a.handle(), b.handle());
        let mut h = mount(vec![a.into_boxed_widget(), b.into_boxed_widget()]);
        let at = |block, pos| DocCaret {
            block,
            pos: BytePos(pos),
        };
        second.select(at(1, 2)..at(1, 4));
        h.click(first.widget_id().expect("mounted"));
        first.set_caret(at(1, 1));
        h.type_str("XY");
        h.tick();
        assert_eq!(second.caret(), at(1, 6), "typing in the same paragraph");
        // Split the paragraph before the other view's selection, then put it back.
        h.press_key(Key::Enter);
        h.tick();
        assert_eq!(first.text().to_string(), "first\nsXY\necond\nthird");
        assert_eq!(second.selection(), Some(at(2, 1)..at(2, 3)), "a split");
        h.chord(ACCEL, Key::Character("z".into()));
        h.tick();
        h.chord(ACCEL, Key::Character("z".into()));
        h.tick();
        assert_eq!(first.text().to_string(), "first\nsecond\nthird");
        assert_eq!(second.selection(), Some(at(1, 2)..at(1, 4)), "undo");
        // Deleting the paragraph leaves the caret where it was, not at the top.
        second.set_caret(at(1, 3));
        first.select(at(0, 5)..at(1, 6));
        h.press_key(Key::Delete);
        h.tick();
        assert_eq!(first.text().to_string(), "first\nthird");
        assert_eq!(second.caret(), at(0, 5), "a removed paragraph");
    });
}

#[test]
fn replace_on_a_handle_leaves_the_caret_after_the_new_text() {
    on_main(|| {
        install_default_text_model_registry_factory();
        macro_rules! check {
            ($name:literal, $editor:expr) => {{
                let editor = paint_build(|| $editor);
                let handle = editor.handle();
                let widget = paint_build(|| editor.build().into_boxed_widget());
                let mut h = mount(vec![widget]);
                h.click(handle.widget_id().expect("mounted"));
                handle.select(3..3);
                assert_eq!(handle.replace(3..3, "XY").unwrap(), 5, $name);
                assert_eq!(read_from(&handle), (5, None), $name);
                handle.replace(0..1, "").unwrap();
                h.type_str("!");
                assert_eq!(handle.text().to_string(), "bcXY!def", $name);
            }};
        }
        check!("text field", text_field(plain("abcdef")));
        check!("text area", text_area(plain("abcdef")));
        check!("rich field", rich_text_field(styled("abcdef")));
        check!("rich area", rich_text_area(styled("abcdef")));
    });
}

#[test]
fn undo_after_an_input_method_commit_restores_the_text_before_it() {
    on_main(|| {
        install_default_text_model_registry_factory();
        macro_rules! check {
            ($name:literal, $editor:expr) => {{
                let editor = paint_build(|| $editor);
                let handle = editor.handle();
                let widget = paint_build(|| editor.build().into_boxed_widget());
                let mut h = mount(vec![widget]);
                h.click(handle.widget_id().expect("mounted"));
                handle.select(1..3);
                h.compose("に", Some((3, 3)));
                h.compose("にほん", Some((9, 9)));
                h.commit("日本");
                h.tick();
                assert_eq!(handle.text().to_string(), "a日本def", $name);
                h.chord(ACCEL, Key::Character("z".into()));
                h.tick();
                assert_eq!(handle.text().to_string(), "abcdef", $name);
                h.chord(ACCEL.with_shift(true), Key::Character("z".into()));
                assert_eq!(handle.text().to_string(), "a日本def", $name);
            }};
        }
        check!("text field", text_field(plain("abcdef")));
        check!("text area", text_area(plain("abcdef")));
        check!("rich field", rich_text_field(styled("abcdef")));
        check!("rich area", rich_text_area(styled("abcdef")));
    });
}

#[test]
fn an_arrow_key_ends_a_selection_at_its_edge() {
    on_main(|| {
        install_default_text_model_registry_factory();
        macro_rules! check {
            ($name:literal, $editor:expr) => {{
                let editor = paint_build(|| $editor);
                let handle = editor.handle();
                let widget = paint_build(|| editor.build().into_boxed_widget());
                let mut h = mount(vec![widget]);
                h.click(handle.widget_id().expect("mounted"));
                for (select, key, caret) in [
                    ((2, 5), Key::ArrowLeft, 2),
                    ((2, 5), Key::ArrowRight, 5),
                    ((0, 6), Key::ArrowLeft, 0),
                    ((0, 6), Key::ArrowRight, 6),
                    ((0, 6), Key::End, 6),
                ] {
                    handle.select(select.0..select.1);
                    h.press_key(key.clone());
                    assert_eq!(read_from(&handle), (caret, None), "{} {key:?}", $name);
                }
                // What is typed next goes after the text, not over it.
                h.chord(ACCEL, Key::Character("a".into()));
                h.press_key(Key::ArrowRight);
                h.type_str("!");
                assert_eq!(handle.text().to_string(), "abcdef!", $name);
            }};
        }
        check!("text field", text_field(plain("abcdef")));
        check!("text area", text_area(plain("abcdef")));
        check!("rich field", rich_text_field(styled("abcdef")));
        check!("rich area", rich_text_area(styled("abcdef")));
    });
}

#[test]
fn several_carets_replace_their_selections_and_survive_undo_and_paste() {
    on_main(|| {
        install_default_text_model_registry_factory();
        with_mock_backend(|| {
            let editor = paint_build(|| text_area(plain("one two six")).multi_cursor(true));
            let handle = editor.handle();
            let widget = paint_build(|| editor.build().into_boxed_widget());
            let mut h = mount(vec![widget]);
            h.click(handle.widget_id().expect("mounted"));
            let caret = handle.caret().expect("mounted caret");
            let carets = || -> Vec<usize> {
                let (cursors, _) = handle.caret().expect("caret").peek_snapshot();
                cursors.iter().map(|cursor| cursor.position).collect()
            };

            // A word is selected at the first caret; the others are bare.
            handle.select(0..0);
            for _ in 0..3 {
                h.chord(SHIFT, Key::ArrowRight);
            }
            caret.add_cursor(7, true);
            caret.add_cursor(11, true);
            h.type_str("x");
            h.tick();
            assert_eq!(handle.text().to_string(), "x twox sixx");
            assert_eq!(carets(), [1, 6, 11]);

            h.chord(ACCEL, Key::Character("z".into()));
            h.tick();
            assert_eq!(handle.text().to_string(), "one two six");
            assert_eq!(carets(), [3, 7, 11], "undo keeps each caret on its text");
            h.type_str("-");
            assert_eq!(handle.text().to_string(), "one- two- six-");
            h.chord(ACCEL, Key::Character("z".into()));
            h.tick();
            h.chord(ACCEL.with_shift(true), Key::Character("z".into()));
            h.tick();
            assert_eq!(carets(), [4, 9, 14], "redo too");

            // The pasted text ends where the next caret still stands.
            handle.select(0..0);
            caret.clear_secondary_cursors();
            caret.add_cursor(2, false);
            let _ = Clipboard::set_text("PQ");
            h.chord(ACCEL, Key::Character("v".into()));
            h.tick();
            assert_eq!(handle.text().to_string(), "PQone- two- six-");
            assert_eq!(carets(), [2, 4]);
        });
    });
}

#[test]
fn a_sheet_moves_on_from_the_edited_cell_after_rows_moved_it() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let grid: Rc<SparseGridModel> = Rc::new(SparseGridModel::new());
        let selection = Signal::new(Selection2D::default());
        let view = paint_build(|| sheet_view(grid.clone()).selection(selection.clone()));
        let mut h = MountSpec::new(Size {
            width: 700.0,
            height: 420.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || {
            WidgetApp::root(column().fill().child(view.fill()))
        }));
        for _ in 0..3 {
            h.tick();
        }
        h.click_at(Point::new(60.0, 40.0));
        h.tick();
        let start = selection.peek().active();
        h.type_str("7");
        GridStructure::Insert {
            rows: true,
            start: 0,
            len: 2,
        }
        .apply(&*grid);
        h.tick();
        let edited = CellAddr::new(start.row + 2, start.col);
        assert_eq!(selection.peek().active(), edited, "the selection moves too");
        h.press_key(Key::Enter);
        h.tick();
        assert_eq!(
            grid.peek_cell(edited),
            Some(CellContent::Value(CellValue::Int(7)))
        );
        let next = CellAddr::new(edited.row + 1, edited.col);
        assert_eq!(
            selection.peek().active(),
            next,
            "Enter goes to the row below"
        );
    });
}
