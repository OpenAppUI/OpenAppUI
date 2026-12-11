//! G162: empty original paragraphs retain durable native defaults for later typing.
use openapp_model::CellAddr;
use openapp_text::*;
use openapp_widgets::rich_doc_area_shared;
fn body(m: &RichDocModel) -> DocAddress {
    DocAddress::Document {
        block: m.block(0).id(),
        pos: BytePos(0),
        affinity: Affinity::Downstream,
    }
}
fn seed() -> RichStyle {
    RichStyle::plain()
        .with_font_family(Some("Georgia".into()))
        .with_font_size(Some(20.0))
}
fn all_stories() -> (RichDocModel, Vec<DocAddress>) {
    let mut m = RichDocModel::new();
    m.push_paragraph("", seed());
    m.insert_table_block(DocCaret::start(), 1, 1);
    assert!(m.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("", seed())
    ));
    let region = m
        .create_region(vec![
            RegionParagraphContent::default().with_text(StyledString::with_text("", seed()))
        ])
        .unwrap();
    let t = m.block(1).as_table().unwrap();
    let cell = DocAddress::Cell {
        table: t.id(),
        row: t.row_id(0).unwrap(),
        col: t.col_id(0).unwrap(),
        pos: BytePos(0),
        affinity: Affinity::Downstream,
    };
    let regional = DocAddress::Region {
        region,
        block: m.region(region).unwrap().paragraphs()[0].id(),
        pos: BytePos(0),
        affinity: Affinity::Downstream,
    };
    let addresses = vec![body(&m), cell, regional];
    (m, addresses)
}
fn focus_at(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    pos: openapp_geo::Point,
) {
    use openapp_platform::{
        input_recipe::{MouseDown, MouseUp},
        Modifiers, MouseButton,
    };
    h.dispatch_event(
        &MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    h.tick();
}
fn edits() -> [RunEdit; 2] {
    [
        RunEdit::FontFamily(Some("Arial".into())),
        RunEdit::FontSize(Some(16.0)),
    ]
}
#[test]
fn empty_defaults_are_stored_for_body_original_cell_and_shared_region() {
    let (mut m, addresses) = all_stories();
    for address in addresses {
        let collapsed = DocSelection::new(address);
        let before = m.version();
        assert_eq!(
            m.edit_runs(collapsed, RunEdit::FontSize(Some(16.0))),
            Some(false)
        );
        assert_eq!(
            m.version(),
            before,
            "collapsed range commands keep their existing no-op contract"
        );
        assert_eq!(m.edit_empty_paragraph_defaults(address, &edits()), Ok(true));
        let sample = m.format_at(address).unwrap();
        assert_eq!(sample.style().font_family.as_deref(), Some("Arial"));
        assert_eq!(sample.style().font_size, Some(16.0));
        let revision = m.version();
        assert_eq!(
            m.edit_empty_paragraph_defaults(address, &edits()),
            Ok(false)
        );
        assert_eq!(m.version(), revision);
        m.paste_special(collapsed, DocPaste::Plain("typed"))
            .unwrap();
        let typed = m.run_format(DocSelection::new(address)).unwrap();
        assert_eq!(
            typed.insertion_style().unwrap().font_family.as_deref(),
            Some("Arial")
        );
        assert_eq!(typed.insertion_style().unwrap().font_size, Some(16.0));
        assert_eq!(
            m.edit_empty_paragraph_defaults(address, &edits()),
            Err(DocStyleError::InvalidSelection)
        );
    }
}
#[test]
fn empty_default_batches_refuse_before_any_write_and_author_neutral_intent() {
    let (mut m, addresses) = all_stories();
    let address = addresses[0];
    let before = m.version();
    assert_eq!(
        m.edit_empty_paragraph_defaults(
            address,
            &[
                RunEdit::FontFamily(Some("Arial".into())),
                RunEdit::FontSize(Some(f32::NAN))
            ]
        ),
        Err(DocStyleError::InvalidDefinition)
    );
    assert_eq!(m.version(), before);
    assert_eq!(
        m.format_at(address).unwrap().style().font_family.as_deref(),
        Some("Georgia")
    );
    let bad = DocAddress::Document {
        block: m.block(0).id(),
        pos: BytePos(1),
        affinity: Affinity::Downstream,
    };
    assert_eq!(
        m.edit_empty_paragraph_defaults(bad, &edits()),
        Err(DocStyleError::InvalidSelection)
    );
    assert_eq!(
        m.edit_empty_paragraph_defaults(
            addresses[1],
            &[RunEdit::Link(Some("https://example.com".into()))]
        ),
        Err(DocStyleError::InvalidSelection)
    );
    assert_eq!(m.version(), before);
    assert_eq!(
        m.edit_empty_paragraph_defaults(address, &[RunEdit::absolute_flag(RunFormat::Bold, false)]),
        Ok(true)
    );
    assert!(
        m.format_at(address)
            .unwrap()
            .style()
            .direct
            .contains(RunStyleField::Bold),
        "an explicit Off survives a later named binding"
    );
    assert_eq!(
        m.edit_empty_paragraph_defaults(address, &[RunEdit::Clear]),
        Ok(true)
    );
    assert_eq!(m.format_at(address).unwrap().style(), &RichStyle::plain());
}
#[test]
fn empty_default_command_keeps_pending_view_state_and_native_history() {
    openapp_widgets_testkit::on_main(|| {
        let (mut raw, _) = all_stories();
        raw.push_paragraph("parked", RichStyle::plain());
        let address = body(&raw);
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone());
        let handle = area.handle();
        handle.set_caret(DocCaret {
            block: 3,
            pos: BytePos(2),
        });
        handle.set_format(RunFormat::Italic, true);
        let state = handle.edit_state();
        let revision = model.revision();
        assert!(
            handle
                .edit_empty_paragraph_defaults(revision, address, &edits())
                .unwrap()
                .changed
        );
        assert_eq!(handle.edit_state(), state);
        assert!(handle.caret_format().italic.is_on());
        assert!(handle.undo());
        assert_eq!(
            model
                .borrow_untracked()
                .format_at(address)
                .unwrap()
                .style()
                .font_family
                .as_deref(),
            Some("Georgia")
        );
        assert!(handle.redo());
        assert_eq!(
            model
                .borrow_untracked()
                .format_at(address)
                .unwrap()
                .style()
                .font_size,
            Some(16.0)
        );
        let revision = model.revision();
        assert!(
            !handle
                .edit_empty_paragraph_defaults(revision, address, &edits())
                .unwrap()
                .changed
        );
        assert_eq!(model.revision(), revision);
        assert!(matches!(
            handle.edit_empty_paragraph_defaults(revision + 1, address, &edits()),
            Err(DocTransactionError::StaleRevision { .. })
        ));
        {
            let _guard = model.borrow_untracked();
            assert!(matches!(
                handle.edit_empty_paragraph_defaults(revision, address, &edits()),
                Err(DocTransactionError::Borrowed)
            ));
        }
        assert!(handle.undo());
        assert_eq!(
            model
                .borrow_untracked()
                .format_at(address)
                .unwrap()
                .style()
                .font_family
                .as_deref(),
            Some("Georgia"),
            "same-value/refused commands add no phantom history"
        );
    });
}
#[test]
fn empty_default_command_changes_real_later_body_typing_without_dummy_text() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::WidgetApp;
        let mut raw = RichDocModel::new();
        raw.push_paragraph("", seed());
        let address = body(&raw);
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 500.0,
            height: 260.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        focus_at(&mut h, openapp_geo::Point::new(16.0, 16.0));
        assert!(
            handle
                .edit_empty_paragraph_defaults(model.revision(), address, &edits())
                .unwrap()
                .changed
        );
        h.tick();
        assert_eq!(model.borrow_untracked().full_text(), "");
        h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "real typing".into(),
            }
            .build(),
        );
        h.tick();
        {
            let m = model.borrow_untracked();
            assert_eq!(m.full_text(), "real typing");
            let style = m.paragraph(0).text().style_at(BytePos(0));
            assert_eq!(style.font_family.as_deref(), Some("Arial"));
            assert_eq!(style.font_size, Some(16.0));
        }
        if let Some(path) = std::env::var_os("OPENAPP_G162_EVIDENCE_DIR") {
            let path = std::path::PathBuf::from(path);
            std::fs::create_dir_all(&path).unwrap();
            h.snapshot()
                .write_png(&path.join("empty-default-later-typing.png"));
        }
        assert!(handle.undo());
        h.tick();
        assert_eq!(model.borrow_untracked().full_text(), "");
        assert!(handle.undo());
        h.tick();
        assert_eq!(
            model
                .borrow_untracked()
                .format_at(address)
                .unwrap()
                .style()
                .font_family
                .as_deref(),
            Some("Georgia")
        );
    });
}
#[test]
fn empty_default_direct_axes_preserve_named_inheritance_and_clear_restores_it() {
    let mut m = RichDocModel::new();
    m.push_paragraph("", RichStyle::plain());
    let address = body(&m);
    let selected = DocSelection::new(address);
    let definition = |name: &str, size: f32, bold: bool| {
        DocParagraphStyle::new("empty defaults".into())
            .with_tab_stops(Default::default())
            .with_character(
                RichStyle::plain()
                    .with_font_family(Some(name.into()))
                    .with_font_size(Some(size))
                    .with_bold(bold)
                    .with_italic(true),
            )
    };
    let id = m
        .create_paragraph_style(definition("Georgia", 20.0, false))
        .unwrap();
    m.bind_paragraph_style(selected, Some(&id)).unwrap();
    m.edit_empty_paragraph_defaults(
        address,
        &[
            RunEdit::FontFamily(Some("Arial".into())),
            RunEdit::FontSize(Some(16.0)),
            RunEdit::absolute_flag(RunFormat::Bold, false),
        ],
    )
    .unwrap();
    m.update_paragraph_style(&id, definition("Times", 30.0, true))
        .unwrap();
    let query = m.run_format(selected).unwrap();
    let style = query.insertion_style().unwrap();
    assert_eq!(style.font_family.as_deref(), Some("Arial"));
    assert_eq!(style.font_size, Some(16.0));
    assert!(!style.bold);
    assert!(style.italic, "unrequested axes keep inheriting");
    assert_eq!(
        m.edit_empty_paragraph_defaults(address, &[RunEdit::Clear]),
        Ok(true)
    );
    let query = m.run_format(selected).unwrap();
    let style = query.insertion_style().unwrap();
    assert_eq!(style.font_family.as_deref(), Some("Times"));
    assert_eq!(style.font_size, Some(30.0));
    assert!(style.bold);
}
#[test]
fn empty_defaults_reach_sparse_and_later_cell_paragraphs_and_stored_factory() {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), 1, 1);
    let t = m.block(1).as_table().unwrap();
    let address = DocAddress::Cell {
        table: t.id(),
        row: t.row_id(0).unwrap(),
        col: t.col_id(0).unwrap(),
        pos: BytePos(0),
        affinity: Affinity::Downstream,
    };
    assert!(t.cell(CellAddr::new(0, 0)).is_none());
    let revision = m.version();
    assert_eq!(m.edit_empty_paragraph_defaults(address, &[]), Ok(false));
    assert_eq!(m.version(), revision);
    assert!(m
        .block(1)
        .as_table()
        .unwrap()
        .cell(CellAddr::new(0, 0))
        .is_none());
    assert_eq!(m.edit_empty_paragraph_defaults(address, &edits()), Ok(true));
    let mut cell = m.block(1).as_table().unwrap().cell_or_default(0, 0);
    let stored = cell.paras[0].text.clone();
    cell.paras.insert(
        0,
        CellParagraph::default()
            .with_text(StyledString::with_text("x", RichStyle::plain()))
            .unwrap(),
    );
    assert!(m.set_table_cell(1, CellAddr::new(0, 0), cell));
    let later = match address {
        DocAddress::Cell {
            table,
            row,
            col,
            affinity,
            ..
        } => DocAddress::Cell {
            table,
            row,
            col,
            affinity,
            pos: BytePos(2),
        },
        _ => unreachable!(),
    };
    assert_eq!(
        m.edit_empty_paragraph_defaults(later, &[RunEdit::absolute_flag(RunFormat::Italic, true)]),
        Ok(true)
    );
    m.paste_special(DocSelection::new(later), DocPaste::Plain("z"))
        .unwrap();
    let cell = m.block(1).as_table().unwrap().cell_or_default(0, 0);
    assert_eq!(cell.paras[0].text.as_str(), "x");
    assert_eq!(cell.paras[1].text.as_str(), "z");
    assert!(cell.paras[1].text.style_at(BytePos(0)).italic);
    let mut restored = RichDocModel::new();
    restored
        .push_stored_paragraph(
            stored,
            ParagraphProps::default(),
            ParagraphFormatting::default(),
        )
        .unwrap();
    let address = body(&restored);
    restored
        .paste_special(
            DocSelection::new(address),
            DocPaste::Plain("factory typing"),
        )
        .unwrap();
    assert_eq!(
        restored
            .paragraph(0)
            .text()
            .style_at(BytePos(0))
            .font_family
            .as_deref(),
        Some("Arial")
    );
    assert_eq!(
        restored.paragraph(0).text().style_at(BytePos(0)).font_size,
        Some(16.0)
    );
}
#[test]
fn empty_default_command_refuses_ime_without_consuming_native_input() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::WidgetApp;
        let mut raw = RichDocModel::new();
        raw.push_paragraph("", seed());
        let address = body(&raw);
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 500.0,
            height: 260.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        focus_at(&mut h, openapp_geo::Point::new(16.0, 16.0));
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((0, 2)),
        });
        h.tick();
        let revision = model.revision();
        assert!(matches!(
            handle.edit_empty_paragraph_defaults(revision, address, &edits()),
            Err(DocTransactionError::Rejected(DocStyleError::InputBusy))
        ));
        assert_eq!(model.revision(), revision);
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "你".into() });
        h.tick();
        let m = model.borrow_untracked();
        assert_eq!(m.full_text(), "你");
        assert_eq!(
            m.paragraph(0)
                .text()
                .style_at(BytePos(0))
                .font_family
                .as_deref(),
            Some("Georgia")
        );
    });
}

#[test]
fn empty_default_command_keeps_active_original_cell_and_changes_its_later_input() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::WindowId;
        use openapp_widget::WidgetApp;
        let (raw, addresses) = all_stories();
        let address = addresses[1];
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 500.0,
            height: 300.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        let point = {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let root = runtime.root().unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::RichDocArea>()
                .unwrap();
            let rect = area.table_cell_rect_for_test(1, 0, 0).unwrap();
            let owner = h.widget_bounds(root).unwrap();
            openapp_geo::Point::new(
                owner.origin.x + rect.origin.x + rect.size.width / 2.0,
                owner.origin.y + rect.origin.y + rect.size.height / 2.0,
            )
        };
        focus_at(&mut h, point);
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(1), CellAddr::new(0, 0)))
        );
        let state = handle.edit_state();
        assert!(
            handle
                .edit_empty_paragraph_defaults(model.revision(), address, &edits())
                .unwrap()
                .changed
        );
        h.tick();
        assert_eq!(handle.edit_state(), state);
        h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "cell typing".into(),
            }
            .build(),
        );
        h.tick();
        {
            let m = model.borrow_untracked();
            let cell = m.block(1).as_table().unwrap().cell_or_default(0, 0);
            assert_eq!(cell.flat_text(), "cell typing");
            let style = cell.paras[0].text.style_at(BytePos(0));
            assert_eq!(style.font_family.as_deref(), Some("Arial"));
            assert_eq!(style.font_size, Some(16.0));
        }
        assert!(handle.undo());
        h.tick();
        assert!(handle.undo());
        h.tick();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(1), CellAddr::new(0, 0)))
        );
        assert_eq!(
            model
                .borrow_untracked()
                .format_at(address)
                .unwrap()
                .style()
                .font_family
                .as_deref(),
            Some("Georgia")
        );
    });
}
#[test]
fn empty_default_command_preserves_pending_flips_and_refuses_a_changed_base() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = RichDocModel::new();
        raw.push_paragraph("", seed());
        let address = body(&raw);
        let model = SharedRichDocModel::new(raw);
        let handle = rich_doc_area_shared(model.clone()).handle();
        handle.toggle_format(RunFormat::Bold);
        assert!(handle.caret_format().bold.is_on());
        assert!(
            handle
                .edit_empty_paragraph_defaults(model.revision(), address, &edits())
                .unwrap()
                .changed
        );
        assert!(handle.caret_format().bold.is_on());
        let revision = model.revision();
        let state = handle.edit_state();
        assert!(matches!(
            handle.edit_empty_paragraph_defaults(
                revision,
                address,
                &[RunEdit::absolute_flag(RunFormat::Bold, true)]
            ),
            Err(DocTransactionError::Rejected(DocStyleError::InputBusy))
        ));
        assert_eq!(model.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        assert!(handle.caret_format().bold.is_on());
        assert!(handle.undo());
        assert_eq!(
            model
                .borrow_untracked()
                .format_at(address)
                .unwrap()
                .style()
                .font_family
                .as_deref(),
            Some("Georgia")
        );
    });
}
