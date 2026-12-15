//! Boundary controls for the owner-approved stored/input-safe native commands.
use openapp_model::CellAddr;
use openapp_text::*;
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};
fn at(pos: usize) -> DocCaret {
    DocCaret {
        block: 0,
        pos: BytePos(pos),
    }
}
fn selected(m: &RichDocModel, lo: usize, hi: usize) -> DocSelection {
    let point = |pos| {
        m.address_of(ResolvedDocAddress::Document {
            caret: at(pos),
            affinity: Affinity::Downstream,
        })
        .unwrap()
    };
    DocSelection::new(point(hi)).with_anchor(Some(point(lo)))
}
fn character(name: &str, bold: bool) -> DocCharacterStyle {
    DocCharacterStyle::new(name.into()).with_character(RichStyle::plain().with_bold(bold))
}
#[test]
fn stored_factory_preserves_direct_neutral_intent_and_adopts_foreign_definitions() {
    let mut source = RichDocModel::new();
    let id = source
        .create_paragraph_style(
            DocParagraphStyle::new("foreign paragraph".into())
                .with_paragraph(
                    ParagraphProps::default()
                        .with_align(TextAlign::Center)
                        .with_list(ListStyle::Numbered),
                )
                .with_tab_stops(Default::default())
                .with_character(RichStyle::plain()),
        )
        .unwrap();
    let mut direct = ParagraphStyleFields::EMPTY;
    direct.insert(ParagraphStyleField::Alignment);
    direct.insert(ParagraphStyleField::ListLevel);
    let formatting = ParagraphFormatting::default()
        .with_named_style(Some(source.paragraph_style_binding(&id).unwrap()))
        .with_direct(direct);
    let raw = ParagraphProps::default().with_list_level(2);
    let mut target = RichDocModel::new();
    target
        .push_stored_paragraph(
            StyledString::with_text("item", RichStyle::plain()),
            raw,
            formatting,
        )
        .unwrap();
    assert_eq!(target.paragraph(0).props(), raw);
    assert_eq!(target.paragraph(0).formatting().direct, direct);
    assert_eq!(
        target.paragraph(0).effective_props().align,
        TextAlign::Start
    );
    assert_eq!(
        target.paragraph(0).effective_props().list,
        ListStyle::Numbered
    );
    assert_eq!(target.paragraph(0).effective_props().list_level, 2);
    let adopted = target
        .paragraph(0)
        .formatting()
        .named_style
        .as_ref()
        .unwrap()
        .id()
        .clone();
    assert!(target.paragraph_style(&adopted).is_some());
    assert!(target.paragraph_style(&id).is_none());
    let selection = selected(&target, 0, 4);
    target.bind_paragraph_style(selection, None).unwrap();
    assert_eq!(target.paragraph(0).formatting().direct, direct);
    assert_eq!(target.paragraph(0).props(), raw);
}
#[test]
fn stored_factory_preserves_empty_and_distinct_nonempty_insertion_defaults() {
    let mut source = RichDocModel::new();
    let id = source
        .create_character_style(character("insertion", true))
        .unwrap();
    let default =
        RichStyle::plain().with_named_style(Some(source.character_style_binding(&id).unwrap()));
    for value in ["", "visible"] {
        let mut text = StyledString::with_text(value, default.clone());
        if !value.is_empty() {
            text.set_style(
                BytePos(0)..BytePos(value.len()),
                RichStyle::plain().with_italic(true),
            );
        }
        let mut target = RichDocModel::new();
        target
            .push_stored_paragraph(text, Default::default(), Default::default())
            .unwrap();
        let insertion = target
            .paragraph(0)
            .text()
            .boundary_insertion_style(BytePos(0), BoundaryInsertionStyle::Active);
        assert!(insertion.resolve().bold);
        if !value.is_empty() {
            assert!(
                target
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .resolve()
                    .italic
            );
            assert!(
                !target
                    .paragraph(0)
                    .text()
                    .style_at(BytePos(0))
                    .resolve()
                    .bold
            );
        }
        assert_eq!(target.character_styles().count(), 1);
    }
}
#[test]
fn invalid_stored_paragraphs_preserve_identity_space_and_existing_banks() {
    for text in ["bad\nparagraph", "bad\rparagraph"] {
        let mut model = RichDocModel::new();
        let mut control = model.clone();
        let version = model.version();
        assert_eq!(
            model.push_stored_paragraph(
                StyledString::with_text(text, RichStyle::plain()),
                Default::default(),
                Default::default()
            ),
            Err(DocStyleError::InvalidDefinition)
        );
        assert_eq!(model.version(), version);
        assert_eq!(
            model.push_paragraph("valid", RichStyle::plain()),
            control.push_paragraph("valid", RichStyle::plain())
        );
    }
    for props in [
        ParagraphProps::default().with_line_spacing(f32::NAN),
        ParagraphProps::default().with_font_size(Some(0.0)),
        ParagraphProps::default().with_list_level(MAX_LIST_LEVEL + 1),
    ] {
        let mut model = RichDocModel::new();
        let version = model.version();
        assert_eq!(
            model.push_stored_paragraph(StyledString::new(), props, Default::default()),
            Err(DocStyleError::InvalidDefinition)
        );
        assert_eq!(model.version(), version);
        assert_eq!(model.paragraph_styles().count(), 0);
    }
}
#[test]
fn managed_stored_factory_uses_existing_publication_and_one_native_undo() {
    let m = SharedRichDocModel::new(RichDocModel::new());
    let h = rich_doc_area_shared(m.clone()).handle();
    h.transaction(m.revision(), |draft, state| {
        draft.push_stored_paragraph(
            StyledString::with_text("imported", RichStyle::plain()),
            Default::default(),
            Default::default(),
        )?;
        state.selection = DocSelection::new(
            draft
                .address_of(ResolvedDocAddress::Document {
                    caret: at(0),
                    affinity: Affinity::Downstream,
                })
                .unwrap(),
        );
        state.body_return = state.selection.caret;
        Ok::<_, DocStyleError>(())
    })
    .unwrap();
    assert_eq!(m.borrow_untracked().full_text(), "imported");
    assert!(h.undo());
    assert_eq!(m.borrow_untracked().full_text(), "");
    assert!(!h.undo());
    assert!(h.redo());
    assert_eq!(m.borrow_untracked().full_text(), "imported");
}
#[test]
fn guarded_bank_commands_have_stale_noop_invalid_and_single_undo_boundaries() {
    let mut model = RichDocModel::new();
    model.push_paragraph("x", RichStyle::plain());
    let id = model
        .create_character_style(character("existing", false))
        .unwrap();
    let m = SharedRichDocModel::new(model);
    let h = rich_doc_area_shared(m.clone()).handle();
    h.set_format(RunFormat::Bold, true);
    let revision = m.revision();
    assert!(
        !h.update_character_style(revision, &id, character("existing", false))
            .unwrap()
            .changed
    );
    assert_eq!(m.revision(), revision);
    assert!(!h.undo());
    assert!(h.caret_format().bold.is_on());
    assert!(matches!(
        h.update_character_style(revision - 1, &id, character("new", false)),
        Err(DocTransactionError::StaleRevision { .. })
    ));
    assert!(matches!(
        h.create_character_style(revision, character("   ", false)),
        Err(DocTransactionError::Rejected(DocStyleError::InvalidName))
    ));
    assert_eq!(m.revision(), revision);
    assert!(!h.undo());
    let created = h
        .create_character_style(revision, character("created", false))
        .unwrap()
        .value;
    assert!(h.caret_format().bold.is_on());
    assert!(h.undo());
    assert!(m.borrow_untracked().character_style(&created).is_none());
    assert!(h.redo());
    assert!(m.borrow_untracked().character_style(&created).is_some());
    h.remove_character_style(m.revision(), &created).unwrap();
    assert!(h.undo());
    assert!(m.borrow_untracked().character_style(&created).is_some());
}
#[test]
fn paragraph_definition_commands_share_the_existing_style_bank_history() {
    let m = SharedRichDocModel::new(RichDocModel::new());
    let h = rich_doc_area_shared(m.clone()).handle();
    let mut value = DocParagraphStyle::new("paragraph".into())
        .with_paragraph(Default::default())
        .with_tab_stops(Default::default())
        .with_character(RichStyle::plain());
    let id = h
        .create_paragraph_style(m.revision(), value.clone())
        .unwrap()
        .value;
    value.name = "renamed".into();
    h.update_paragraph_style(m.revision(), &id, value).unwrap();
    assert!(h.undo());
    assert_eq!(
        m.borrow_untracked().paragraph_style(&id).unwrap().name,
        "paragraph"
    );
    assert!(h.redo());
    h.remove_paragraph_style(m.revision(), &id).unwrap();
    assert!(h.undo());
    assert_eq!(
        m.borrow_untracked().paragraph_style(&id).unwrap().name,
        "renamed"
    );
}
#[test]
fn definition_update_refuses_when_it_would_invert_an_armed_pending_choice() {
    let mut model = RichDocModel::new();
    model.push_paragraph("x", RichStyle::plain());
    let id = model
        .create_character_style(character("bound", false))
        .unwrap();
    let range = selected(&model, 0, 1);
    model.bind_character_style(range, Some(&id)).unwrap();
    let m = SharedRichDocModel::new(model);
    let h = rich_doc_area_shared(m.clone()).handle();
    h.select(at(1)..at(1));
    h.toggle_format(RunFormat::Bold);
    assert!(h.caret_format().bold.is_on());
    let version = m.revision();
    assert!(matches!(
        h.update_character_style(version, &id, character("bound", true)),
        Err(DocTransactionError::Rejected(DocStyleError::InputBusy))
    ));
    assert_eq!(m.revision(), version);
    assert!(
        !m.borrow_untracked()
            .character_style(&id)
            .unwrap()
            .character
            .bold
    );
    assert!(h.caret_format().bold.is_on());
    assert!(!h.undo());
}
#[test]
fn absolute_pending_choice_survives_the_same_definition_update() {
    let mut model = RichDocModel::new();
    model.push_paragraph("x", RichStyle::plain());
    let id = model
        .create_character_style(character("bound", false))
        .unwrap();
    let range = selected(&model, 0, 1);
    model.bind_character_style(range, Some(&id)).unwrap();
    let m = SharedRichDocModel::new(model);
    let h = rich_doc_area_shared(m.clone()).handle();
    h.select(at(1)..at(1));
    assert!(h.set_format(RunFormat::Bold, true));
    let version = m.revision();
    assert!(
        h.update_character_style(version, &id, character("bound", true))
            .unwrap()
            .changed
    );
    assert!(h.caret_format().bold.is_on());
    assert!(h.undo());
    assert!(
        !m.borrow_untracked()
            .character_style(&id)
            .unwrap()
            .character
            .bold
    );
    assert!(h.caret_format().bold.is_on());
    assert!(!h.undo());
    assert!(h.redo());
    assert!(
        m.borrow_untracked()
            .character_style(&id)
            .unwrap()
            .character
            .bold
    );
    assert!(h.caret_format().bold.is_on());
    h.insert_text(m.revision(), "typed").unwrap();
    assert!(
        m.borrow_untracked()
            .paragraph(0)
            .text()
            .style_at(BytePos(1))
            .resolve()
            .bold
    );
}

#[test]
fn table_batch_invalid_targets_properties_and_noops_are_atomic() {
    let mut d = RichDocModel::new();
    let table = d.push_table(1, 2);
    let m = SharedRichDocModel::new(d);
    let h = rich_doc_area_shared(m.clone()).handle();
    let version = m.revision();
    let good = DocCellProps::default().with_vertical_align(DocCellVerticalAlign::Bottom);
    let invalid = DocCellProps::default().with_borders(DocCellBorders::default().with_top(
        DocCellBorder::Solid {
            color: openapp_paint::Color::rgb(0, 0, 0),
            width: f32::NAN,
        },
    ));
    for updates in [
        vec![(CellAddr::new(0, 0), good), (CellAddr::new(0, 1), invalid)],
        vec![(CellAddr::new(0, 0), good), (CellAddr::new(8, 0), good)],
    ] {
        assert!(h
            .set_table_cell_properties(version, table, &updates)
            .is_err());
        assert_eq!(m.revision(), version);
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .props,
            DocCellProps::default()
        );
        assert!(!h.undo());
    }
    assert!(
        !h.set_table_cell_properties(version, table, &[])
            .unwrap()
            .changed
    );
    assert!(matches!(
        h.set_table_cell_properties(version - 1, table, &[]),
        Err(DocTransactionError::StaleRevision { .. })
    ));
}
#[test]
fn table_batch_refuses_live_composition_and_preserves_following_commit() {
    openapp_widgets_testkit::on_main(|| {
        let (mut harness, m, h, _) = super::rda_wave_a_story_session::mounted_cell_with_seed(
            Some(("cell", RichStyle::plain())),
            "",
        );
        let table = m.borrow_untracked().block(1).id();
        harness.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((0, 2)),
        });
        harness.tick_until_idle();
        let version = m.revision();
        assert!(matches!(
            h.set_table_cell_properties(
                version,
                table,
                &[(
                    CellAddr::new(0, 0),
                    DocCellProps::default().with_vertical_align(DocCellVerticalAlign::Bottom)
                )]
            ),
            Err(DocTransactionError::Rejected(DocStyleError::InputBusy))
        ));
        assert_eq!(m.revision(), version);
        harness.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "你".into() });
        harness.tick_until_idle();
        assert!(super::rda_wave_a_story_session::cell_text(&m).contains('你'));
    });
}
#[test]
fn table_batch_and_style_commands_honor_native_readonly_gate() {
    let mut d = RichDocModel::new();
    let table = d.push_table(1, 1);
    let m = SharedRichDocModel::new(d);
    let h = rich_doc_area_shared(m.clone()).read_only(true).handle();
    let version = m.revision();
    assert!(matches!(
        h.create_character_style(version, character("new", false)),
        Err(DocTransactionError::EditDenied)
    ));
    assert!(matches!(
        h.set_table_cell_properties(
            version,
            table,
            &[(
                CellAddr::new(0, 0),
                DocCellProps::default().with_vertical_align(DocCellVerticalAlign::Bottom)
            )]
        ),
        Err(DocTransactionError::EditDenied)
    ));
    assert_eq!(m.revision(), version);
    assert!(!h.undo());
}
type Harness = openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>;
fn grid_fixture() -> (
    Harness,
    SharedRichDocModel,
    RichDocAreaHandle,
    openapp_signals::ReadSignal<openapp_grid::engine::Selection2D>,
) {
    use openapp_widget::Styled as _;
    let mut d = RichDocModel::new();
    d.insert_table_block(at(0), 2, 2);
    d.insert_text(at(0), "parked body");
    for row in 0..2 {
        for col in 0..2 {
            assert!(d.set_table_cell(
                1,
                CellAddr::new(row, col),
                StyledParagraphCell::with_text(format!("cell {row}/{col}"), RichStyle::plain())
            ));
        }
    }
    let m = SharedRichDocModel::new(d);
    let area = rich_doc_area_shared(m.clone()).font_size(16.0);
    let handle = area.handle();
    let grid = area.cell_selection_signal();
    let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
        width: 640.0,
        height: 360.0,
    })
    .install(openapp_widget::WidgetApp::new_once(move || {
        openapp_widget::WidgetApp::root(area)
    }));
    h.tick_until_idle();
    let root = h
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .unwrap()
        .root()
        .unwrap();
    let point = {
        let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let area = (arena.get(root).unwrap() as &dyn std::any::Any)
            .downcast_ref::<openapp_widgets::RichDocArea>()
            .unwrap();
        let cell = area.table_cell_rect_for_test(1, 0, 0).unwrap();
        let bounds = h.widget_bounds(root).unwrap();
        openapp_geo::Point::new(
            bounds.origin.x + cell.origin.x + cell.size.width / 2.0,
            bounds.origin.y + cell.origin.y + cell.size.height / 2.0,
        )
    };
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: point,
            button: openapp_platform::MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: point,
            button: openapp_platform::MouseButton::Left,
            modifiers: Default::default(),
        }
        .build(),
    );
    h.tick_until_idle();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(1), CellAddr::new(0, 0)))
    );
    (h, m, handle, grid)
}
#[test]
fn native_two_by_two_grid_and_parked_story_survive_property_apply_undo_redo() {
    openapp_widgets_testkit::on_main(|| {
        let (mut harness, m, h, grid) = grid_fixture();
        for (key, shift) in [
            (openapp_platform::Key::Escape, false),
            (openapp_platform::Key::ArrowRight, true),
            (openapp_platform::Key::ArrowDown, true),
        ] {
            harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: openapp_platform::Modifiers::NONE.with_shift(shift),
                    repeat: false,
                }
                .build(),
            );
            harness.tick_until_idle();
        }
        let selected = grid.peek();
        assert!(selected.contains(openapp_model::CellAddr { row: 1, col: 1 }));
        assert_eq!(
            selected.active(),
            openapp_model::CellAddr { row: 1, col: 1 }
        );
        let state = h.edit_state();
        let text = m.borrow_untracked().full_text();
        let table = m.borrow_untracked().block(1).id();
        openapp_widgets_testkit::dump(&mut harness, "cowriter-g158-grid-before").unwrap();
        let updates = (0..2)
            .flat_map(|row| {
                (0..2).map(move |col| {
                    (
                        CellAddr::new(row, col),
                        DocCellProps::default()
                            .with_fill(Some(openapp_paint::Color::rgb(190, 220, 250))),
                    )
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(
            h.set_table_cell_properties(m.revision(), table, &updates)
                .unwrap()
                .value,
            4
        );
        harness.tick_until_idle();
        assert_eq!(grid.peek(), selected);
        assert_eq!(h.edit_state(), state);
        assert_eq!(m.borrow_untracked().full_text(), text);
        openapp_widgets_testkit::dump(&mut harness, "cowriter-g158-grid-applied").unwrap();
        assert!(h.undo());
        harness.tick_until_idle();
        assert_eq!(grid.peek(), selected);
        assert_eq!(h.edit_state(), state);
        assert_eq!(
            m.borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .props
                .fill,
            None
        );
        openapp_widgets_testkit::dump(&mut harness, "cowriter-g158-grid-undo").unwrap();
        assert!(!h.undo());
        assert!(h.redo());
        harness.tick_until_idle();
        assert_eq!(grid.peek(), selected);
        assert_eq!(h.edit_state(), state);
        assert!(m
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(1, 1)
            .props
            .fill
            .is_some());
    });
}
#[test]
fn plain_prefix_destination_policy_is_shared_with_original_cells_and_regions() {
    let mut text = StyledString::with_text("old suffix", RichStyle::plain());
    text.set_style(BytePos(0)..BytePos(10), RichStyle::plain().with_bold(true));
    let mut cell = StyledParagraphCell::default();
    cell.paras[0].text = text.clone();
    let mut m = RichDocModel::new();
    m.push_table(1, 1);
    assert!(m.set_table_cell(0, CellAddr::new(0, 0), cell));
    let point = |model: &RichDocModel, pos| {
        model
            .address_of(ResolvedDocAddress::Cell {
                caret: CellCaret::new(0, 0, 0, BytePos(pos)),
                affinity: Affinity::Downstream,
            })
            .unwrap()
    };
    let range = DocSelection::new(point(&m, 3)).with_anchor(Some(point(&m, 0)));
    m.paste_special(range, DocPaste::Plain("new\nnext"))
        .unwrap();
    let cell = m.block(0).as_table().unwrap().cell_or_default(0, 0);
    assert_eq!(cell.flat_text(), "new\nnext suffix");
    assert!(cell
        .paras
        .iter()
        .all(|p| p.text.style_at(BytePos(0)).resolve().bold));
    let id = m
        .create_region(vec![RegionParagraphContent::default().with_text(text)])
        .unwrap();
    let block = m.region(id).unwrap().paragraphs()[0].id();
    let point = |pos| DocAddress::Region {
        region: id,
        block,
        pos: BytePos(pos),
        affinity: Affinity::Downstream,
    };
    m.paste_special(
        DocSelection::new(point(3)).with_anchor(Some(point(0))),
        DocPaste::Plain("new\nnext"),
    )
    .unwrap();
    assert!(m.region(id).unwrap().paragraphs().iter().all(|p| p
        .text()
        .style_at(BytePos(0))
        .resolve()
        .bold));
}

#[test]
fn definition_and_graph_batches_refuse_partial_publication_and_keep_one_undo() {
    let mut raw = RichDocModel::new();
    raw.push_paragraph("x", RichStyle::plain());
    let base = raw
        .create_paragraph_style(
            DocParagraphStyle::new("base".into())
                .with_paragraph(ParagraphProps::default().with_font_size(Some(20.0)))
                .with_tab_stops(Default::default())
                .with_character(RichStyle::plain()),
        )
        .unwrap();
    let m = SharedRichDocModel::new(raw);
    let h = rich_doc_area_shared(m.clone()).handle();
    h.set_format(RunFormat::Italic, true);
    let value = DocParagraphStyle::new("child".into())
        .with_paragraph(Default::default())
        .with_tab_stops(Default::default())
        .with_character(RichStyle::plain());
    let id = h
        .create_paragraph_style_with_relations(
            m.revision(),
            value.clone(),
            DocParagraphStyleRelations::default().with_parent(Some(base)),
        )
        .unwrap()
        .value;
    assert!(h.caret_format().italic.is_on());
    assert_eq!(
        m.borrow_untracked()
            .paragraph_style_binding(&id)
            .unwrap()
            .definition()
            .paragraph
            .font_size,
        Some(20.0)
    );
    assert!(h.undo());
    assert_eq!(m.borrow_untracked().paragraph_styles().count(), 1);
    assert!(!h.undo());
    assert!(h.redo());
    let mut foreign = RichDocModel::new();
    let foreign = foreign.create_paragraph_style(value.clone()).unwrap();
    let revision = m.revision();
    let mut changed = value;
    changed.name = "must not publish".into();
    assert!(matches!(
        h.update_paragraph_style_with_relations(
            revision,
            &id,
            changed,
            DocParagraphStyleRelations::default().with_parent(Some(foreign))
        ),
        Err(DocTransactionError::Rejected(DocStyleError::UnknownStyle))
    ));
    assert_eq!(m.revision(), revision);
    assert_eq!(
        m.borrow_untracked().paragraph_style(&id).unwrap().name,
        "child"
    );
    assert!(h.undo());
    assert_eq!(m.borrow_untracked().paragraph_styles().count(), 1);
}

#[test]
fn allocate_and_attach_list_is_one_input_safe_native_undo() {
    let mut raw = RichDocModel::new();
    raw.push_paragraph("numbered", RichStyle::plain());
    raw.set_paragraph_props(0, ParagraphProps::default().with_list(ListStyle::Numbered));
    let m = SharedRichDocModel::new(raw);
    let h = rich_doc_area_shared(m.clone()).handle();
    h.set_format(RunFormat::Italic, true);
    let selection = selected(&m.borrow_untracked(), 0, 0);
    let id = h
        .create_selected_list_instance(m.revision(), selection, std::num::NonZeroU32::new(5))
        .unwrap()
        .value;
    assert!(h.caret_format().italic.is_on());
    assert_eq!(
        m.borrow_untracked().paragraph(0).props().list_instance,
        Some(id)
    );
    assert_eq!(
        m.borrow_untracked()
            .paragraph(0)
            .props()
            .list_start
            .unwrap()
            .get(),
        5
    );
    assert!(h.undo());
    assert_eq!(m.borrow_untracked().list_instances().count(), 0);
    assert_eq!(
        m.borrow_untracked().paragraph(0).props().list_instance,
        None
    );
    assert!(!h.undo());
    assert!(h.redo());
    assert_eq!(
        m.borrow_untracked().paragraph(0).props().list_instance,
        Some(id)
    );
}
