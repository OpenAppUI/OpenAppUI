//! Actual cell AX descriptions and native AT mapping, before the AX adapter.
use super::*;
fn enter(h: &mut HeadlessHarness<WidgetApp>, handle: &RichDocAreaHandle) {
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    let b = tree
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == accesskit::Role::Cell
                && n.row_index() == Some(0)
                && n.column_index() == Some(0)
        })
        .unwrap()
        .1
        .bounds()
        .unwrap();
    h.click_at(Point::new((b.x0 + 140.0) as f32, (b.y0 + 15.0) as f32));
    h.tick_until_idle();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
    );
}
fn content(h: &HeadlessHarness<WidgetApp>) -> openapp_a11y::AxTextContent {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = rt.arena();
    arena
        .get(rt.root().unwrap())
        .unwrap()
        .accessibility_text()
        .unwrap()
}
#[test]
fn live_second_paragraph_object_description_keeps_one_character_and_native_at_bytes() {
    on_main(|| {
        let (mut h, model, handle, _) = native();
        let mut cell = StyledParagraphCell::with_text("lead", RichStyle::plain());
        cell.paras
            .extend(StyledParagraphCell::with_text("éz", RichStyle::plain()).paras);
        assert_eq!(
            cell.paras.len(),
            2,
            "two actual cell paragraphs, not a newline in one StyledString"
        );
        let id = cell.paras[1].text.insert_object(BytePos(2), formula());
        assert!(model
            .borrow_mut()
            .set_table_cell(0, CellAddr::new(0, 0), cell));
        h.tick_until_idle();
        let before = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let grid_ids: Vec<_> = before
            .nodes
            .iter()
            .filter(|(_, n)| {
                matches!(
                    n.role(),
                    accesskit::Role::Table | accesskit::Role::Row | accesskit::Role::Cell
                )
            })
            .map(|(id, _)| *id)
            .collect();
        enter(&mut h, &handle);
        let parked = handle.caret();
        let version = model.borrow_untracked().version();
        let published = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let actual = content(&h);
        common::dump(&mut h, "f9f-ax-second-paragraph-object").unwrap();
        assert_eq!(
            actual
                .runs
                .iter()
                .map(|r| r.text.as_str())
                .collect::<String>(),
            "lead\néequation x² + y²z"
        );
        let run = actual
            .runs
            .iter()
            .position(|r| r.text.contains("equation"))
            .unwrap();
        let object = &actual.runs[run];
        assert_eq!(
            object.character_lengths,
            vec![2, "equation x² + y²".len() as u8, 1]
        );
        assert_eq!(object.character_widths.as_ref().unwrap().len(), 3);
        assert!(
            (object.character_widths.as_ref().unwrap()[1] - 80.0).abs() < 1.0,
            "actual native object character geometry remains its80px placeholder"
        );
        assert_eq!(
            published
                .nodes
                .iter()
                .filter(|(_, n)| matches!(
                    n.role(),
                    accesskit::Role::Table | accesskit::Role::Row | accesskit::Role::Cell
                ))
                .map(|(id, _)| *id)
                .collect::<Vec<_>>(),
            grid_ids
        );
        let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let root = rt.root().unwrap();
        common::queue_ax_selection(
            rt,
            root,
            openapp_a11y::AxTextPosition::new(run, 1),
            openapp_a11y::AxTextPosition::new(run, 2),
        );
        h.tick_until_idle();
        let selection = handle.edit_state().selection;
        assert!(
            matches!(selection.anchor,Some(openapp_text::DocAddress::Cell {pos,..}) if pos.0==7)
        );
        assert!(matches!(selection.caret,openapp_text::DocAddress::Cell {pos,..} if pos.0==10));
        assert_eq!(model.borrow_untracked().version(), version);
        assert_eq!(handle.caret(), parked);
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Z".into() }.build());
        h.tick_until_idle();
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "lead\néZz"
        );
        assert!(handle.undo());
        h.tick_until_idle();
        let restored = model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0);
        assert_eq!(restored.paras[1].text.objects().next().unwrap().0, id);
        assert_eq!(handle.caret(), parked);
    });
}
#[test]
fn cell_object_preedit_keeps_described_character_and_off_model_native_selection() {
    on_main(|| {
        let (mut h, model, handle, probe) = native();
        enter(&mut h, &handle);
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::End,
                modifiers: openapp_platform::Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        let parked = handle.caret();
        let version = model.borrow_untracked().version();
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "n".into(),
            cursor: Some((1, 1)),
        });
        h.tick_until_idle();
        let actual = content(&h);
        common::dump(&mut h, "f9f-ax-object-preedit").unwrap();
        assert_eq!(model.borrow_untracked().version(), version);
        assert_eq!(probe.measures.borrow().len(), 1);
        assert_eq!(
            actual
                .runs
                .iter()
                .map(|r| r.text.as_str())
                .collect::<String>(),
            "equation x² + y²n"
        );
        assert_eq!(
            actual.runs[0].character_lengths,
            vec!["equation x² + y²".len() as u8, 1]
        );
        let (a, f) = actual.selection.unwrap();
        assert_eq!((a.run, a.character, f.run, f.character), (0, 2, 0, 2));
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        h.tick_until_idle();
        assert_eq!(content(&h).runs[0].text, "equation x² + y²");
        assert_eq!(handle.caret(), parked);
    });
}
#[test]
fn absent_renderer_keeps_generic_object_description_in_grid_and_live_cell() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let (model, _, _) = seed();
        let model = SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(model).font_size(16.0);
        let handle = area.handle();
        let mut h = common::MountSpec::new(Size {
            width: 600.0,
            height: 240.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let cell = &tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(0)
                    && n.column_index() == Some(0)
            })
            .unwrap()
            .1;
        assert_eq!(cell.label(), Some("object"));
        enter(&mut h, &handle);
        let actual = content(&h);
        assert_eq!(actual.runs[0].text, "object");
        assert_eq!(actual.runs[0].character_lengths, vec![6]);
    });
}
