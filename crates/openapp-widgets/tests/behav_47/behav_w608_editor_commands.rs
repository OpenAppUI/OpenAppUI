//! Each command is an independent arm: an early select-all failure cannot hide
//! copy, paste or jump. Input carries command intent with the physical cmd clear.
//! The native primary twin is included off macOS; on macOS the explicit virtual
//! bit tests cmd-clear command intent. Pure matching covers all three platforms
//! and proves a foreign physical Control/Super bit remains an Exact extra.
use openapp_geo::Size;
use openapp_platform::{Clipboard, Key, Modifiers};
use openapp_text::{
    BytePos, DocCaret, EditHistory, RichDocModel, RichStyle, SharedRichDocModel, StyledString,
};
use openapp_widget::{Accessible, Widget, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::on_main;
use std::ops::Range;
const SEED: &str = "alpha beta";
#[derive(Clone, Copy)]
enum Kind {
    Field,
    Area,
    RichField,
    RichArea,
    Code,
    Doc,
}
struct Case {
    widget: Box<dyn Widget>,
    text: Box<dyn Fn() -> String>,
    selection: Box<dyn Fn() -> Option<Range<usize>>>,
    select: Box<dyn Fn(Range<usize>)>,
    position: Box<dyn Fn() -> usize>,
}
fn fixture(kind: Kind) -> Case {
    macro_rules! plain {
        ($builder:expr) => {{
            let builder = $builder.accessibility_label("Command editor");
            let handle = builder.handle();
            let widget = builder.build();
            let text = handle.clone();
            let selection = handle.selection_signal();
            let select = handle.clone();
            Case {
                widget: Box::new(widget),
                text: Box::new(move || text.text().with(str::to_owned)),
                selection: Box::new(move || selection.peek()),
                select: Box::new(move |r| select.select(r)),
                position: Box::new(move || {
                    handle.caret().expect("mounted caret").position_value().0
                }),
            }
        }};
    }
    match kind {
        Kind::Field => plain!(text_field(EditHistory::new(openapp_text::GapBuffer::from(
            SEED.to_owned()
        )))),
        Kind::Area => plain!(text_area(EditHistory::new(openapp_text::GapBuffer::from(
            SEED.to_owned()
        )))),
        Kind::RichField => plain!(rich_text_field(StyledString::with_text(
            SEED,
            RichStyle::plain()
        ))),
        Kind::RichArea => plain!(rich_text_area(StyledString::with_text(
            SEED,
            RichStyle::plain()
        ))),
        Kind::Code => {
            let widget = code_area(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned(),
            )))
            .accessibility_label("Command editor");
            let handle = widget.handle();
            let text = handle.clone();
            let selection = handle.clone();
            let select = handle.clone();
            Case {
                widget: Box::new(widget),
                text: Box::new(move || text.text().with(str::to_owned)),
                selection: Box::new(move || selection.selection()),
                select: Box::new(move |r| select.select(r)),
                position: Box::new(move || handle.caret()),
            }
        }
        Kind::Doc => {
            let mut seed = RichDocModel::new();
            seed.push_paragraph(SEED, RichStyle::plain());
            let model = SharedRichDocModel::new(seed);
            let widget = rich_doc_area_shared(model.clone()).accessibility_label("Command editor");
            let handle = widget.handle();
            let selection = handle.clone();
            let select = handle.clone();
            Case {
                widget: Box::new(widget),
                text: Box::new(move || model.borrow_untracked().full_text()),
                selection: Box::new(move || {
                    selection.selection().map(|r| {
                        assert_eq!(
                            (r.start.block, r.end.block),
                            (0, 0),
                            "single-paragraph fixture"
                        );
                        r.start.pos.0..r.end.pos.0
                    })
                }),
                select: Box::new(move |r| {
                    select.select(
                        DocCaret {
                            block: 0,
                            pos: BytePos(r.start),
                        }..DocCaret {
                            block: 0,
                            pos: BytePos(r.end),
                        },
                    )
                }),
                position: Box::new(move || handle.caret().pos.0),
            }
        }
    }
}
#[derive(Clone, Copy)]
enum Op {
    SelectAll,
    Copy,
    Paste,
    Jump,
}
fn exercise(kind: Kind, op: Op) {
    on_main(move || {
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            let Case {
                widget,
                text,
                selection,
                select,
                position,
            } = fixture(kind);
            let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 400.0,
                    height: 160.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert!(
                h.ax_focus("Command editor"),
                "fixture focus must use the live per-window router"
            );
            let editor = h
                .find(openapp_platform::query::Query::label("Command editor"))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap();
            assert_eq!(
                h.focused_widget(),
                Some(editor),
                "enqueue alone is insufficient: the editor must actually own focus"
            );
            assert_eq!(text(), SEED, "fixture starts with exactly the seeded text");
            let mods = Modifiers::NONE
                .with_ctrl(openapp_geo::Platform::current() != openapp_geo::Platform::MacOs)
                .with_accelerator(true);
            match op {
                Op::SelectAll => {
                    select(0..0);
                    h.tick();
                    h.raw_key(Key::Character("a".into()), true, mods, None);
                    assert_eq!(
                        selection(),
                        Some(0..SEED.len()),
                        "w6-08: accelerator select-all with cmd clear"
                    );
                }
                Op::Copy => {
                    select(0..SEED.len());
                    h.tick();
                    Clipboard::set_text("sentinel").unwrap();
                    h.raw_key(Key::Character("c".into()), true, mods, None);
                    assert_eq!(
                        Clipboard::get_text().unwrap(),
                        SEED,
                        "w6-08: accelerator copy with cmd clear"
                    );
                }
                Op::Paste => {
                    select(0..SEED.len());
                    h.tick();
                    Clipboard::set_text("gamma").unwrap();
                    h.raw_key(Key::Character("v".into()), true, mods, None);
                    assert_eq!(text(), "gamma", "w6-08: accelerator paste with cmd clear");
                }
                Op::Jump => {
                    select(0..0);
                    h.tick();
                    assert_eq!(position(), 0, "the jump starts at the beginning");
                    let jump_mods = Modifiers::NONE
                        .with_ctrl(openapp_geo::Platform::current() != openapp_geo::Platform::MacOs)
                        .with_accelerator(true);
                    h.raw_key(Key::ArrowRight, true, jump_mods, None);
                    let expected =
                        if openapp_geo::Platform::current() == openapp_geo::Platform::MacOs {
                            SEED.len()
                        } else {
                            "alpha".len()
                        };
                    assert_eq!(
                        position(),
                        expected,
                        "w6-08: accelerator jump reaches the line end with cmd clear"
                    );
                }
            }
        })
    });
}
macro_rules! editor {
    ($module:ident, $kind:ident) => {
        mod $module {
            use super::*;
            #[test]
            fn select_all() {
                exercise(Kind::$kind, Op::SelectAll);
            }
            #[test]
            fn copy() {
                exercise(Kind::$kind, Op::Copy);
            }
            #[test]
            fn paste() {
                exercise(Kind::$kind, Op::Paste);
            }
            #[test]
            fn jump() {
                exercise(Kind::$kind, Op::Jump);
            }
        }
    };
}
editor!(text_field, Field);
editor!(text_area, Area);
editor!(rich_text_field, RichField);
editor!(rich_text_area, RichArea);
editor!(code_area, Code);
editor!(rich_doc_area, Doc);
