//! S1b prepared existing-API behavioral REDs; register only at its checkpoint.
use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, RichDocModel, RichStyle, SharedRichDocModel, StyledTextModel as _};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

fn mounted_cell(
    text: &str,
) -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    WidgetId,
) {
    mounted_cell_with_seed(None, text)
}
pub(super) fn mounted_cell_with_seed(
    seed: Option<(&str, RichStyle)>,
    text: &str,
) -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    WidgetId,
) {
    mounted_cell_with_properties(seed, text, openapp_text::ParagraphProps::default())
}
pub(super) fn mounted_cell_with_properties(
    seed: Option<(&str, RichStyle)>,
    text: &str,
    props: openapp_text::ParagraphProps,
) -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    WidgetId,
) {
    let mut model = RichDocModel::new();
    model.insert_table_block(DocCaret::start(), 1, 1);
    model.insert_text(DocCaret::start(), "unrelated body");
    let seed_text = seed.as_ref().map_or("", |(text, _)| *text).to_owned();
    if let Some((text, style)) = seed {
        let mut cell = openapp_text::StyledParagraphCell::with_text(text, style);
        cell.paras[0].props = props;
        assert!(model.set_table_cell(1, CellAddr::new(0, 0), cell));
    }
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone()).font_size(16.0);
    let handle = area.handle();
    let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
        width: 640.0,
        height: 360.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    for _ in 0..3 {
        harness.tick();
    }
    let root = harness
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .root()
        .unwrap();
    let point = {
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let area = (arena.get(root).unwrap() as &dyn std::any::Any)
            .downcast_ref::<RichDocArea>()
            .unwrap();
        let cell = area.table_cell_rect_for_test(1, 0, 0).unwrap();
        let owner = harness.widget_bounds(root).unwrap();
        Point::new(
            owner.origin.x + cell.origin.x + cell.size.width / 2.0,
            owner.origin.y + cell.origin.y + cell.size.height / 2.0,
        )
    };
    harness.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: point,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    harness.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: point,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    harness.tick();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(1), CellAddr::new(0, 0)))
    );
    if !text.is_empty() {
        {
            let h = &mut harness;
            let text: &str = text;
            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
            );
            h.tick();
        };
    }
    assert_eq!(cell_text(&model), format!("{seed_text}{text}"));
    (harness, model, handle, root)
}

pub(super) fn cell_text(model: &SharedRichDocModel) -> String {
    model
        .borrow_untracked()
        .block(1)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0)
        .flat_text()
}
fn body_text(model: &SharedRichDocModel) -> String {
    model.borrow_untracked().paragraph(0).text().as_str().into()
}
fn cell_paragraphs(model: &SharedRichDocModel) -> Vec<String> {
    model
        .borrow_untracked()
        .block(1)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0)
        .paras
        .iter()
        .map(|p| p.text.as_str().into())
        .collect()
}
fn cell_style_at(model: &SharedRichDocModel, byte: usize) -> RichStyle {
    let cell = model
        .borrow_untracked()
        .block(1)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0);
    cell.paras[0]
        .text
        .runs_in(openapp_text::BytePos(byte)..openapp_text::BytePos(byte + 1))
        .next()
        .expect("actual selected run")
        .1
        .clone()
}

#[test]
fn typing_replaces_the_selected_three_grapheme_cell_span() {
    let (mut harness, model, handle, _root) = mounted_cell("a\u{301}bc");
    handle.select_all();
    harness.tick();
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(0, 0)
        ))
    );
    {
        let h = &mut harness;
        let text: &str = "Z";
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: text.into() }.build());
        h.tick();
    };
    assert_eq!(
        cell_text(&model),
        "Z",
        "the active story selection is replaced, not appended to"
    );
    assert_eq!(body_text(&model), "unrelated body");
}

#[test]
fn enter_splits_at_the_live_cell_caret_and_backspace_merges() {
    let (mut harness, model, handle, _root) = mounted_cell("abcd");
    {
        let h = &mut harness;
        let key = openapp_platform::Key::ArrowLeft;
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        h.tick();
    };
    {
        let h = &mut harness;
        let key = openapp_platform::Key::ArrowLeft;
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        h.tick();
    };
    {
        let h = &mut harness;
        let key = openapp_platform::Key::Enter;
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        h.tick();
    };
    assert_eq!(
        cell_paragraphs(&model),
        ["ab", "cd"],
        "Enter splits the addressed paragraph at byte two"
    );
    {
        let h = &mut harness;
        let key = openapp_platform::Key::Backspace;
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        h.tick();
    };
    assert_eq!(
        cell_paragraphs(&model),
        ["abcd"],
        "Backspace joins paragraphs and preserves the suffix"
    );
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(0, 0)
        ))
    );
}

#[test]
fn typing_at_a_bold_cell_boundary_inherits_the_active_run_style() {
    let mut style = RichStyle::plain();
    style.bold = true;
    let (mut harness, model, _handle, _root) = mounted_cell_with_seed(Some(("bold", style)), "");
    {
        let h = &mut harness;
        let key = Key::End;
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        h.tick();
    };
    {
        let h = &mut harness;
        let text: &str = "x";
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: text.into() }.build());
        h.tick();
    };
    assert_eq!(cell_text(&model), "boldx");
    assert!(
        cell_style_at(&model, 4).bold,
        "body and cell insertion both inherit the active boundary style"
    );
}

#[test]
fn native_undo_redo_keeps_the_same_cell_session() {
    let (mut harness, model, handle, _root) = mounted_cell("before");
    handle
        .edit_cell_characters(
            model.revision(),
            openapp_text::RunEdit::Toggle(openapp_text::RunFormat::Bold),
        )
        .unwrap();
    harness.tick();
    assert!(handle.undo(), "Undo is admitted during a live cell edit");
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(0, 0)
        ))
    );
    assert_eq!(cell_text(&model), "before");
    assert!(!cell_style_at(&model, 0).bold);
    assert!(handle.redo());
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(0, 0)
        ))
    );
    assert!(cell_style_at(&model, 0).bold);
}

// Added with the native session API; included in the one parent S1 AP18.
#[test]
fn deleting_the_active_cell_exits_to_following_body_and_native_undo_restores_session() {
    let (mut harness, model, handle, _root) = mounted_cell("before");
    handle.select_all();
    harness.tick();
    assert!(handle.delete_table_row(handle.block_id_for_test(1), 0));
    harness.tick();
    assert_eq!(handle.active_cell(), None);
    assert_eq!(
        handle.caret().block,
        2,
        "the following body paragraph is the deletion fallback"
    );
    assert!(handle.undo());
    harness.tick();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(1), CellAddr::new(0, 0)))
    );
    assert_eq!(cell_text(&model), "before");
    {
        let h = &mut harness;
        let text: &str = "restored";
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: text.into() }.build());
        h.tick();
    };
    assert_eq!(
        cell_text(&model),
        "restored",
        "Undo restored the cell selection as well as its identity"
    );
    assert_eq!(body_text(&model), "unrelated body");
}

#[test]
fn inserting_before_the_active_cell_keeps_its_story_and_native_undo_target() {
    let (mut harness, model, handle, _root) = mounted_cell("before");
    assert!(handle.insert_table_row(handle.block_id_for_test(1), 0));
    harness.tick();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(1), CellAddr::new(1, 0)))
    );
    {
        let h = &mut harness;
        let text: &str = "x";
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: text.into() }.build());
        h.tick();
    };
    {
        let model = model.borrow_untracked();
        let table = model.block(1).as_table().unwrap();
        assert_eq!(table.cell_or_default(0, 0).flat_text(), "");
        assert_eq!(table.cell_or_default(1, 0).flat_text(), "beforex");
    }
    assert!(handle.undo());
    harness.tick();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(1), CellAddr::new(1, 0)))
    );
    assert_eq!(
        model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(1, 0)
            .flat_text(),
        "before"
    );
    assert_eq!(body_text(&model), "unrelated body");
}

use super::rda_source;
fn cell_mutation_twins(source: &str) -> Vec<String> {
    let parsed = syn::parse_file(source).unwrap();
    let names = [
        "type_into_cell",
        "backspace_in_cell",
        "delete_forward_in_cell",
        "newline_in_cell",
    ];
    parsed
        .items
        .into_iter()
        .filter_map(|item| {
            let syn::Item::Impl(item) = item else {
                return None;
            };
            let syn::Type::Path(owner) = item.self_ty.as_ref() else {
                return None;
            };
            if !owner.path.is_ident("RichDocArea") {
                return None;
            }
            Some(item.items.into_iter().filter_map(|item| {
                let syn::ImplItem::Fn(item) = item else {
                    return None;
                };
                let name = item.sig.ident.to_string();
                names.contains(&name.as_str()).then_some(name)
            }))
        })
        .flatten()
        .collect()
}
#[test]
fn widget_cell_mutation_engines_are_retired() {
    let source =
        rda_source::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/rich_doc_area.rs"))
            .unwrap();
    assert!(
        cell_mutation_twins(&source).is_empty(),
        "cell TEXT mode must use the common paragraph-story engine: {:?}",
        cell_mutation_twins(&source)
    );
    assert_eq!(
        cell_mutation_twins("impl RichDocArea {fn type_into_cell(&self){}}"),
        vec!["type_into_cell"]
    );
    assert!(cell_mutation_twins(
        "impl Other {fn type_into_cell(&self){}} // fn newline_in_cell(){}"
    )
    .is_empty());
}

#[test]
fn immediate_foreign_cell_deletion_reconciles_before_the_next_text_event() {
    let (mut harness, model, handle, _root) = mounted_cell("before");
    assert!(model.borrow_mut().delete_row(1, 0)); // Deliberately no frame/flush.
    harness.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "X".into() }.build());
    assert_eq!(
        body_text(&model),
        "unrelated body",
        "the stale body return is not the deleted story fallback"
    );
    assert_eq!(model.borrow_untracked().paragraph(2).text().as_str(), "X");
    harness.tick();
    assert_eq!(handle.active_cell(), None);
    assert!(handle.undo());
    harness.tick();
    assert_eq!(
        model.borrow_untracked().block(1).as_table().unwrap().rows(),
        0,
        "local Undo does not rewind an external row deletion"
    );
    assert_eq!(model.borrow_untracked().paragraph(2).text().as_str(), "");
}

#[test]
fn a_fresh_cell_session_survives_delivery_of_an_older_foreign_notification() {
    let (mut harness, model, handle, root) = mounted_cell("before");
    let point = {
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let area = (arena.get(root).unwrap() as &dyn std::any::Any)
            .downcast_ref::<RichDocArea>()
            .unwrap();
        let cell = area.table_cell_rect_for_test(1, 0, 0).unwrap();
        let bounds = harness.widget_bounds(root).unwrap();
        Point::new(
            bounds.origin.x + cell.origin.x + cell.size.width / 2.0,
            bounds.origin.y + cell.origin.y + cell.size.height / 2.0,
        )
    };
    assert!(handle.commit_cell_edit());
    model.borrow_mut().insert_text(DocCaret::start(), "!"); // No frame/flush.
    harness.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: point,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    harness.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: point,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    harness.tick();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(1), CellAddr::new(0, 0))),
        "an older queued notification cannot dismiss the new session"
    );
}

#[test]
fn handle_readback_observes_the_current_session_before_a_frame() {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "abcd");
    let model = SharedRichDocModel::new(doc);
    let area = rich_doc_area_shared(model.clone());
    let handle = area.handle();
    let at = |byte| DocCaret {
        block: 0,
        pos: openapp_text::BytePos(byte),
    };
    handle.set_caret(at(2));
    assert_eq!(
        handle.caret(),
        at(2),
        "native readback observes the canonical session immediately"
    );
    handle.select(at(1)..at(3));
    assert_eq!(
        handle.selection(),
        Some(at(1)..at(3)),
        "native selection readback does not await a reactive frame"
    );
    handle.toggle_format(openapp_text::RunFormat::Bold);
    assert!(
        model
            .borrow_untracked()
            .paragraph(0)
            .text()
            .style_at(openapp_text::BytePos(1))
            .bold,
        "the next command targets that actual selection"
    );
    assert!(
        !model
            .borrow_untracked()
            .paragraph(0)
            .text()
            .style_at(openapp_text::BytePos(0))
            .bold
    );
}

#[test]
fn select_all_keeps_a_terminal_atomic_block_in_the_body_selection() {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "body");
    doc.push_rule();
    assert_eq!(doc.block_count(), 2);
    assert!(doc.block(1).is_atomic());
    let model = SharedRichDocModel::new(doc);
    let area = rich_doc_area_shared(model.clone());
    let handle = area.handle();
    let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
        width: 420.0,
        height: 220.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    for _ in 0..3 {
        harness.tick();
    }
    handle.select_all();
    for _ in 0..2 {
        harness.tick();
    }
    assert_eq!(
        handle.selection(),
        Some(
            DocCaret::start()..DocCaret {
                block: 2,
                pos: openapp_text::BytePos(0)
            }
        ),
        "the canonical body range retains the exclusive boundary after a terminal atomic unit"
    );
    assert_eq!(
        handle.selected_text().map(|t| t.to_string()).as_deref(),
        Some("body\n")
    );
    assert_eq!(
        handle.selection_signal().get(),
        handle.selection(),
        "reactive selection preserves the same whole-unit endpoints"
    );
}

#[test]
fn select_all_observes_a_cell_exit_before_the_next_frame() {
    let (mut harness, model, handle, _root) = mounted_cell("cell");
    assert!(handle.commit_cell_edit());
    let at = |byte| DocCaret {
        block: 0,
        pos: openapp_text::BytePos(byte),
    };
    handle.select(at(1)..at(3));
    assert_eq!(handle.selection(), Some(at(1)..at(3)));
    handle.select_all(); // Deliberately no frame after cell exit.
    let end = {
        let m = model.borrow_untracked();
        let block = m.block_count() - 1;
        DocCaret {
            block,
            pos: m.paragraph(block).len(),
        }
    };
    assert_eq!(
        handle.selection(),
        Some(DocCaret::start()..end),
        "native Select All resolves the current story after a cell exit"
    );
    harness.tick();
}
