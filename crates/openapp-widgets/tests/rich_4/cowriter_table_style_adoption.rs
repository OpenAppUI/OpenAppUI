//! G160 native adoption, stable structure and input-safe history composition.
use openapp_model::{CellAddr, CellRect};
use openapp_paint::Color;
use openapp_text::*;
use openapp_widgets::rich_doc_area_shared;
fn red() -> Color {
    Color::rgb(210, 30, 40)
}
fn blue() -> Color {
    Color::rgb(30, 60, 200)
}
fn definition(color: Color) -> DocTableStyle {
    DocTableStyle::default()
        .with_name("Same name".into())
        .with_rules(vec![DocTableStyleRule::new(
            DocTableStyleRegion::Whole,
            DocCellProps::default().with_fill(Some(color)),
        )])
}
fn raw() -> RichDocModel {
    let mut m = RichDocModel::new();
    m.push_table(4, 3);
    m
}
#[test]
fn native_definition_and_binding_commands_preserve_pending_state_and_history() {
    openapp_widgets_testkit::on_main(|| {
        let model = SharedRichDocModel::new(raw());
        let denied = openapp_signals::Signal::new(false);
        let area = rich_doc_area_shared(model.clone()).read_only(denied.clone());
        let handle = area.handle();
        handle.set_caret(DocCaret {
            block: 1,
            pos: BytePos(0),
        });
        handle.toggle_format(RunFormat::Bold);
        let state = handle.edit_state();
        let pending = handle.caret_format().bold;
        let id = handle
            .create_table_style(model.revision(), definition(red()))
            .unwrap()
            .value;
        handle
            .bind_table_style(model.revision(), handle.block_id_for_test(0), Some(&id))
            .unwrap();
        let stale = model.revision();
        handle
            .update_table_style(model.revision(), &id, definition(blue()))
            .unwrap();
        let revision = model.revision();
        assert!(
            !handle
                .update_table_style(revision, &id, definition(blue()))
                .unwrap()
                .changed
        );
        assert_eq!(model.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(handle.caret_format().bold, pending);
        assert!(matches!(
            handle.update_table_style(stale, &id, definition(red())),
            Err(DocTransactionError::StaleRevision { .. })
        ));
        {
            let reader = model.borrow_untracked();
            assert!(matches!(
                handle.update_table_style(revision, &id, definition(red())),
                Err(DocTransactionError::Borrowed)
            ));
            drop(reader);
        }
        denied.set(true);
        assert!(matches!(
            handle.bind_table_style(revision, handle.block_id_for_test(0), None),
            Err(DocTransactionError::EditDenied)
        ));
        denied.set(false);
        assert!(handle.undo());
        assert_eq!(
            model.borrow_untracked().table_style(&id).unwrap().rules[0]
                .props
                .fill,
            Some(red())
        );
        assert!(handle.undo());
        assert!(model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .style_binding()
            .is_none());
        assert!(handle.undo());
        assert!(model.borrow_untracked().table_style(&id).is_none());
        assert!(!handle.undo());
        for _ in 0..3 {
            assert!(handle.redo());
        }
        assert_eq!(
            model.borrow_untracked().table_style(&id).unwrap().rules[0]
                .props
                .fill,
            Some(blue())
        );
        assert_eq!(handle.edit_state(), state);
    });
}
#[test]
fn whole_table_clipboard_adopts_owned_historical_bindings_without_name_redirects() {
    let mut source = raw();
    let id = source.create_table_style(definition(red())).unwrap();
    source.bind_table_style(0, Some(&id)).unwrap();
    let clip = source.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
    );
    assert!(clip.has_atomic_blocks());
    source.update_table_style(&id, definition(blue())).unwrap();
    source.insert_slice(
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        &clip,
    );
    let pasted = source
        .blocks()
        .filter_map(DocBlock::as_table)
        .find(|table| table.style_binding().unwrap().id() != &id)
        .expect("historical binding adopts a distinct live definition");
    let imported = pasted.style_binding().unwrap().id().clone();
    assert_eq!(
        source.table_style(&imported).unwrap().rules[0].props.fill,
        Some(red())
    );
    assert_eq!(source.table_styles().count(), 2);
    assert_eq!(
        source.table_style(&id).unwrap().rules[0].props.fill,
        Some(blue())
    );
    source.insert_slice(
        DocCaret {
            block: source.block_count() - 1,
            pos: BytePos(0),
        },
        &clip,
    );
    assert_eq!(
        source.table_styles().count(),
        2,
        "repeated equal captures reuse the native adopted definition"
    );
    let mut destination = raw();
    let collision = destination
        .create_table_style(definition(Color::rgb(40, 180, 40)))
        .unwrap();
    destination.bind_table_style(0, Some(&collision)).unwrap();
    drop(source);
    destination.insert_slice(
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        &clip,
    );
    assert_eq!(destination.table_styles().count(), 2);
    assert_eq!(
        destination.table_style(&collision).unwrap().rules[0]
            .props
            .fill,
        Some(Color::rgb(40, 180, 40))
    );
    let pasted = destination
        .blocks()
        .filter_map(DocBlock::as_table)
        .find(|t| t.style_binding().unwrap().id() != &collision)
        .unwrap();
    let pasted_id = pasted.style_binding().unwrap().id();
    assert!(destination.table_style(pasted_id).is_some());
    assert_eq!(
        pasted
            .resolved_cell_props(CellAddr::new(0, 0))
            .unwrap()
            .fill,
        Some(red())
    );
}
#[test]
fn axis_moves_preserve_original_ids_properties_and_dynamic_bands() {
    let mut m = raw();
    let mut value = definition(red());
    value.rules.push(DocTableStyleRule::new(
        DocTableStyleRegion::OddRows,
        DocCellProps::default().with_fill(Some(blue())),
    ));
    let id = m.create_table_style(value).unwrap();
    m.bind_table_style(0, Some(&id)).unwrap();
    let rows: Vec<_> = (0..4)
        .map(|r| m.block(0).as_table().unwrap().row_id(r).unwrap())
        .collect();
    let columns: Vec<_> = (0..3)
        .map(|c| m.block(0).as_table().unwrap().col_id(c).unwrap())
        .collect();
    for row in 0..4 {
        assert!(m.set_table_cell(
            0,
            CellAddr::new(row, 0),
            StyledParagraphCell::with_text(format!("row {row}"), RichStyle::plain())
        ));
    }
    assert!(m.resize_row(0, 0, 65.0));
    assert!(m.set_table_row_can_split(0, 0, false));
    assert!(m.move_table_rows(0, 0, 1, 1));
    let table = m.block(0).as_table().unwrap();
    assert_eq!(table.row_id(1), Some(rows[0]));
    assert_eq!(table.cell_or_default(1, 0).flat_text(), "row 0");
    assert_eq!(table.row_min_height(1), 65.0);
    assert!(!table.row_can_split(1));
    assert_eq!(
        table.resolved_cell_props(CellAddr::new(1, 0)).unwrap().fill,
        Some(red())
    );
    assert_eq!(
        table.resolved_cell_props(CellAddr::new(0, 0)).unwrap().fill,
        Some(blue())
    );
    assert!(m.move_table_cols(0, 0, 2, 1));
    let table = m.block(0).as_table().unwrap();
    assert_eq!(table.col_id(2), Some(columns[0]));
    assert_eq!(table.cell_or_default(1, 2).flat_text(), "row 0");
    let version = m.version();
    assert!(!m.move_table_rows(0, 0, 0, 1));
    assert!(!m.move_table_cols(0, 0, 3, 1));
    assert_eq!(m.version(), version);
}
#[test]
fn intact_merged_axis_moves_preserve_covered_originals_and_torn_spans_refuse() {
    let mut m = raw();
    assert!(m.set_table_cell(
        0,
        CellAddr::new(1, 0),
        StyledParagraphCell::with_text("covered original", RichStyle::plain())
    ));
    assert!(m.merge_table_cells(
        0,
        CellRect {
            r0: 0,
            c0: 0,
            r1: Some(1),
            c1: Some(0)
        }
    ));
    let before = m.version();
    let original = m.block(0).as_table().unwrap().row_id(0);
    assert!(!m.move_table_rows(0, 0, 3, 1));
    assert_eq!(m.version(), before);
    assert!(m.move_table_rows(0, 0, 2, 2));
    let table = m.block(0).as_table().unwrap();
    assert_eq!(table.row_id(2), original);
    assert_eq!(
        table.span_at(CellAddr::new(3, 0)).unwrap().anchor,
        CellAddr::new(2, 0)
    );
    assert_eq!(table.cell_or_default(3, 0).flat_text(), "covered original");
    assert!(m.set_table_header_rows(0, 1));
    let before = m.version();
    assert!(
        !m.move_table_rows(0, 2, 0, 2),
        "no merged span may cross the native header boundary"
    );
    assert_eq!(m.version(), before);
    assert!(m.set_table_cell(
        0,
        CellAddr::new(0, 1),
        StyledParagraphCell::with_text("covered column", RichStyle::plain())
    ));
    assert!(m.merge_table_cells(
        0,
        CellRect {
            r0: 0,
            c0: 0,
            r1: Some(0),
            c1: Some(1)
        }
    ));
    let before = m.version();
    assert!(!m.move_table_cols(0, 0, 1, 1));
    assert_eq!(m.version(), before);
    assert!(m.move_table_cols(0, 0, 1, 2));
    assert_eq!(
        m.block(0)
            .as_table()
            .unwrap()
            .span_at(CellAddr::new(0, 2))
            .unwrap()
            .anchor,
        CellAddr::new(0, 1)
    );
    assert_eq!(
        m.block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 2)
            .flat_text(),
        "covered column"
    );
}
#[test]
fn public_reconstruction_retains_unbound_definitions_look_and_neutral_intent() {
    let mut source = raw();
    let id = source.create_table_style(definition(red())).unwrap();
    source.create_table_style(definition(blue())).unwrap();
    source.bind_table_style(0, Some(&id)).unwrap();
    source
        .set_table_style_look(0, DocTableStyleLook::default().with_first_row(true))
        .unwrap();
    assert!(source.set_table_cell(
        0,
        CellAddr::new(1, 1),
        StyledParagraphCell::default()
            .with_props(DocCellProps::default().with_direct(DocCellStyleFields::ALL))
    ));
    let bank: Vec<_> = source
        .table_styles()
        .map(|(id, value)| (id, value.clone()))
        .collect();
    let table = source.block(0).as_table().unwrap().clone();
    let binding = bank
        .iter()
        .position(|(id, _)| id == table.style_binding().unwrap().id())
        .unwrap();
    drop(source);
    let mut restored = raw();
    let ids: Vec<_> = bank
        .iter()
        .map(|(_, value)| restored.create_table_style(value.clone()).unwrap())
        .collect();
    assert_ne!(ids[binding], bank[binding].0);
    restored.bind_table_style(0, Some(&ids[binding])).unwrap();
    restored
        .set_table_style_look(0, table.style_look())
        .unwrap();
    for row in 0..table.rows() {
        for col in 0..table.cols() {
            if let Some(cell) = table.cell(CellAddr::new(row, col)) {
                assert!(restored.set_table_cell(0, CellAddr::new(row, col), cell));
            }
        }
    }
    assert_eq!(restored.table_styles().count(), 2);
    assert_eq!(
        restored.block(0).as_table().unwrap().style_look(),
        table.style_look()
    );
    assert_eq!(
        restored
            .block(0)
            .as_table()
            .unwrap()
            .resolved_cell_props(CellAddr::new(1, 1))
            .unwrap()
            .fill,
        None
    );
    assert_eq!(
        restored
            .block(0)
            .as_table()
            .unwrap()
            .resolved_cell_props(CellAddr::new(0, 0))
            .unwrap()
            .fill,
        Some(red())
    );
}
#[test]
fn column_insert_delete_and_reorder_recompute_bands_without_rewriting_originals() {
    let mut m = raw();
    let mut value = definition(red());
    value.rules.push(DocTableStyleRule::new(
        DocTableStyleRegion::OddColumns,
        DocCellProps::default().with_fill(Some(blue())),
    ));
    let id = m.create_table_style(value).unwrap();
    m.bind_table_style(0, Some(&id)).unwrap();
    assert!(m.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("original column", RichStyle::plain())
    ));
    assert!(m.resize_col(0, 0, 140.0));
    let original = m.block(0).as_table().unwrap().col_id(0);
    let width = m.block(0).as_table().unwrap().col_width(0);
    assert!(m.move_table_cols(0, 0, 1, 1));
    let t = m.block(0).as_table().unwrap();
    assert_eq!(t.col_id(1), original);
    assert_eq!(t.col_width(1), width);
    assert_eq!(t.cell_or_default(0, 1).flat_text(), "original column");
    assert_eq!(
        t.resolved_cell_props(CellAddr::new(0, 1)).unwrap().fill,
        Some(red())
    );
    assert!(m.insert_col(0, 0));
    assert_eq!(m.block(0).as_table().unwrap().col_id(2), original);
    assert_eq!(
        m.block(0)
            .as_table()
            .unwrap()
            .resolved_cell_props(CellAddr::new(0, 2))
            .unwrap()
            .fill,
        Some(blue())
    );
    assert!(m.delete_col(0, 0));
    assert_eq!(m.block(0).as_table().unwrap().col_id(1), original);
    assert_eq!(
        m.block(0)
            .as_table()
            .unwrap()
            .resolved_cell_props(CellAddr::new(0, 1))
            .unwrap()
            .fill,
        Some(red())
    );
    let before = m.block(0).as_table().unwrap().row_id(1);
    assert!(m.delete_row(0, 0));
    assert_eq!(m.block(0).as_table().unwrap().row_id(0), before);
}
#[test]
fn native_table_style_command_refuses_live_composition_without_consuming_it() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_geo::Point;
        use openapp_widget::WidgetApp;
        let mut m = raw();
        let id = m.create_table_style(definition(red())).unwrap();
        m.bind_table_style(0, Some(&id)).unwrap();
        let model = SharedRichDocModel::new(m);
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
        h.click_at(Point::new(30.0, 30.0));
        h.tick();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        h.dispatch_event(&openapp_widget::UiEvent::ImeComposition {
            preedit: "marked".into(),
            cursor: Some((0, 6)),
        });
        let revision = model.revision();
        assert!(matches!(
            handle.update_table_style(revision, &id, definition(blue())),
            Err(DocTransactionError::Rejected(DocStyleError::InputBusy))
        ));
        assert!(matches!(
            handle.bind_table_style(revision, handle.block_id_for_test(0), None),
            Err(DocTransactionError::Rejected(DocStyleError::InputBusy))
        ));
        assert_eq!(model.revision(), revision);
        h.dispatch_event(&openapp_widget::UiEvent::ImeCommit {
            text: "kept".into(),
        });
        h.tick();
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "kept"
        );
        assert_eq!(
            model.borrow_untracked().table_style(&id).unwrap().rules[0]
                .props
                .fill,
            Some(red())
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Escape,
                modifiers: openapp_platform::Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        let grid = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::RichDocArea>()
                .unwrap();
            assert!(area.editing_cell_for_test().peek().is_none());
            area.cell_selection_for_test()
        };
        let before = grid(&h);
        assert!(!before.rects().is_empty());
        handle
            .update_table_style(model.revision(), &id, definition(blue()))
            .unwrap();
        h.tick();
        assert_eq!(grid(&h), before);
        assert!(handle.undo());
        h.tick();
        assert_eq!(grid(&h), before);
        assert_eq!(
            model.borrow_untracked().table_style(&id).unwrap().rules[0]
                .props
                .fill,
            Some(red())
        );
        assert!(handle.redo());
        h.tick();
        assert_eq!(grid(&h), before);
    });
}
#[cfg(feature = "pdf")]
#[test]
fn immutable_native_export_retains_named_table_roles_after_definition_and_owner_retire() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_paint::pdf::{PdfMetadata, PdfOptions};
        use openapp_style::{ComputedStyle, Theme};
        use openapp_widgets::{PdfFontPolicy, RichDocPdfSnapshot, RichDocPdfStyle};
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(240.0)
                .with_page_height(160.0)
                .with_margin_top(16.0)
                .with_margin_bottom(16.0)
                .with_margin_left(16.0)
                .with_margin_right(16.0)
                .with_column_count(1)
                .with_column_gap(0.0)
        ));
        m.push_table(8, 2);
        for row in 0..8 {
            assert!(m.resize_row(0, row, 32.0));
            assert!(m.set_table_cell(
                0,
                CellAddr::new(row, 0),
                StyledParagraphCell::with_text(format!("row {row}"), RichStyle::plain())
            ));
        }
        assert!(m.set_table_header_rows(0, 1));
        let mut value = definition(red());
        value
            .rules
            .push(DocTableStyleRule::new(DocTableStyleRegion::Header, {
                let mut sync_fixture = DocCellProps::default();
                sync_fixture.fill = Some(blue());
                sync_fixture
            }));
        let id = m.create_table_style(value).unwrap();
        m.bind_table_style(0, Some(&id)).unwrap();
        m.set_table_style_look(0, {
            let mut sync_fixture = DocTableStyleLook::default();
            sync_fixture.header = true;
            sync_fixture
        })
        .unwrap();
        let style = RichDocPdfStyle::from_theme(Theme::light())
            .text(TextStyle::plain(12.0, Color::rgb(0, 0, 0)))
            .computed(ComputedStyle::root_default())
            .direction(openapp_geo::LayoutDirection::Ltr)
            .block_gap(8.0)
            .table_rule(openapp_widget::HairlineStyle::new());
        let old =
            RichDocPdfSnapshot::prepare(&m, style.clone(), &EmbedRendererRegistry::new(), None)
                .unwrap();
        assert!(old.pages().len() > 1);
        m.update_table_style(&id, definition(Color::rgb(40, 180, 40)))
            .unwrap();
        let current =
            RichDocPdfSnapshot::prepare(&m, style, &EmbedRendererRegistry::new(), None).unwrap();
        assert!(m
            .block(0)
            .as_table()
            .unwrap()
            .cell(CellAddr::new(1, 1))
            .is_none());
        drop(m);
        let old_pdf = old
            .to_bytes(
                &PdfMetadata::default(),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        let current_pdf = current
            .to_bytes(
                &PdfMetadata::default(),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        assert!(old_pdf.starts_with(b"%PDF-"));
        assert!(current_pdf.starts_with(b"%PDF-"));
        if let Some(path) = std::env::var_os("OPENAPP_G160_EVIDENCE_DIR") {
            let path = std::path::PathBuf::from(path);
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("table-styles-frozen.pdf"), old_pdf).unwrap();
            std::fs::write(path.join("table-styles-updated.pdf"), current_pdf).unwrap();
        }
    });
}
