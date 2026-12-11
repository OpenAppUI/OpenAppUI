//! Paragraph defaults remain on the original native body/cell/region carriers.
use openapp_geo::MemoEq as _;
use openapp_text::{
    Affinity, BytePos, CellCaret, DocAddress, DocCaret, DocParagraphEdit, DocParagraphStyle,
    DocSelection, DocStyleError, DocTextEdit, HeadingLevel, ListStyle, NumberStyle,
    ParagraphFormatting, ParagraphIndents, ParagraphProps, ParagraphSpacing, ParagraphStyleField,
    ParagraphStyleFields, RegionParagraphContent, ResolvedDocAddress, RichDocModel, RichStyle,
    SharedRichDocModel, StyledParagraphCell, StyledString, TextAlign,
};
fn at(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}
fn address(d: &RichDocModel, in_cell: bool, pos: usize) -> DocAddress {
    d.address_of(if in_cell {
        ResolvedDocAddress::Cell {
            caret: CellCaret::new(1, 0, 0, BytePos(pos)),
            affinity: Affinity::Downstream,
        }
    } else {
        ResolvedDocAddress::Document {
            caret: at(0, pos),
            affinity: Affinity::Downstream,
        }
    })
    .unwrap()
}
fn selection(d: &RichDocModel, in_cell: bool, pos: usize) -> DocSelection {
    DocSelection::new(address(d, in_cell, pos))
}
fn seed() -> RichDocModel {
    let mut d = RichDocModel::new();
    d.push_paragraph("abcd", RichStyle::plain());
    d.push_table(1, 1);
    assert!(d.set_table_cell(
        1,
        openapp_model::CellAddr::new(0, 0),
        StyledParagraphCell::with_text("abcd", RichStyle::plain())
    ));
    d.push_paragraph("untouched", RichStyle::plain());
    d
}
fn definition(size: f32) -> DocParagraphStyle {
    {
        let mut sync_fixture = DocParagraphStyle::new("Paragraph".into());
        sync_fixture.paragraph = (ParagraphProps::default())
            .with_overflow_wrap(Default::default())
            .with_align(TextAlign::Center)
            .with_font_size(Some(size))
            .with_list(ListStyle::Bullet)
            .with_list_level(2)
            .with_line_spacing(2.0)
            .with_number_style(NumberStyle::LowerRoman)
            .with_indents({
                let mut sync_fixture = ParagraphIndents::default();
                sync_fixture.left = 12.0;
                sync_fixture.right = 3.0;
                sync_fixture.first_line = 4.0;
                sync_fixture
            })
            .with_heading(Some(HeadingLevel::H2))
            .with_spacing({
                let mut sync_fixture = ParagraphSpacing::default();
                sync_fixture.before = 7.0;
                sync_fixture.after = 9.0;
                sync_fixture
            })
            .with_pagination(Default::default())
            .with_list_instance(None)
            .with_list_start(None);
        sync_fixture.character = RichStyle::plain();
        sync_fixture.tab_stops = Default::default();
        sync_fixture
    }
}
fn read(d: &RichDocModel, in_cell: bool, index: usize) -> (ParagraphProps, ParagraphFormatting) {
    if in_cell {
        let p = &d.block(1).as_table().unwrap().cell_or_default(0, 0).paras[index];
        (p.props, p.formatting.clone())
    } else {
        let p = d.paragraph(index);
        (p.props(), p.formatting().clone())
    }
}
#[test]
fn all_explicit_neutral_paragraph_axes_override_named_defaults_without_flattening_other_fields() {
    for in_cell in [false, true] {
        let mut d = seed();
        let id = d.create_paragraph_style(definition(28.0)).unwrap();
        let selected = selection(&d, in_cell, 0);
        let sibling = d.block(2).version();
        assert_eq!(d.bind_paragraph_style(selected, Some(&id)), Ok(true));
        let (raw, f) = read(&d, in_cell, 0);
        assert_eq!(raw, ParagraphProps::default());
        assert_eq!(f.direct, ParagraphStyleFields::EMPTY);
        assert_eq!(f.effective(raw), definition(28.0).paragraph);
        let edits = [
            DocParagraphEdit::Alignment(TextAlign::default()),
            DocParagraphEdit::FontSize(None),
            DocParagraphEdit::LineSpacing(1.0),
            DocParagraphEdit::NumberStyle(NumberStyle::Auto),
            DocParagraphEdit::Indents(ParagraphIndents::default()),
            DocParagraphEdit::Spacing(ParagraphSpacing::default()),
            DocParagraphEdit::Heading(None),
            DocParagraphEdit::ClearList,
            DocParagraphEdit::Pagination(Default::default()),
        ];
        for edit in edits {
            assert!(d.edit_paragraphs(selected, edit));
        }
        assert_eq!(d.set_list_numbering(selected, None, None), Ok(true));
        // These commands author whole Indents/Spacing groups, retaining their
        // grouped ownership rather than the five newer component-mode fields.
        let expected = {
            use ParagraphStyleField::*;
            let mut fields = ParagraphStyleFields::EMPTY;
            for field in [
                Alignment,
                FontSize,
                List,
                ListLevel,
                LineSpacing,
                NumberStyle,
                Indents,
                Heading,
                Spacing,
                KeepWithNext,
                KeepTogether,
                OrphanLines,
                WidowLines,
                PageBreakBefore,
                ListInstance,
                ListStart,
            ] {
                fields.insert(field);
            }
            fields
        };
        let (raw, f) = read(&d, in_cell, 0);
        assert_eq!(raw, ParagraphProps::default());
        assert_eq!(f.direct, expected);
        assert_eq!(f.effective(raw), ParagraphProps::default());
        assert!(!f.direct.uses_components(ParagraphStyleField::Indents));
        assert!(!f.direct.uses_components(ParagraphStyleField::Spacing));
        let v = d.version();
        for edit in edits {
            assert!(!d.edit_paragraphs(selected, edit));
        }
        assert_eq!(d.set_list_numbering(selected, None, None), Ok(false));
        assert_eq!(d.version(), v);
        d.update_paragraph_style(&id, definition(40.0)).unwrap();
        let (raw, f) = read(&d, in_cell, 0);
        assert_eq!(f.effective(raw), ParagraphProps::default());
        assert_eq!(d.block(2).version(), sibling);
        assert_eq!(d.clear_paragraph_direct(selected), Ok(true));
        let (raw, f) = read(&d, in_cell, 0);
        assert_eq!(f.effective(raw), definition(40.0).paragraph);
        assert_eq!(d.clear_paragraph_direct(selected), Ok(false));
        assert_eq!(d.bind_paragraph_style(selected, None), Ok(true));
        let (raw, f) = read(&d, in_cell, 0);
        assert_eq!(f.effective(raw), ParagraphProps::default());
    }
}
#[test]
fn list_and_size_steps_read_effective_defaults_and_write_only_their_direct_properties() {
    for in_cell in [false, true] {
        let mut d = seed();
        let id = d.create_paragraph_style(definition(28.0)).unwrap();
        let s = selection(&d, in_cell, 0);
        d.bind_paragraph_style(s, Some(&id)).unwrap();
        assert!(d.edit_paragraphs(s, DocParagraphEdit::step_font_size(2.0, 11.0)));
        assert!(d.edit_paragraphs(s, DocParagraphEdit::IndentList));
        let (raw, f) = read(&d, in_cell, 0);
        assert_eq!(raw.font_size, Some(30.0));
        assert_eq!(raw.list, ListStyle::None);
        assert_eq!(raw.list_level, 3);
        assert_eq!(f.effective(raw).list, ListStyle::Bullet);
        assert_eq!(f.effective(raw).align, TextAlign::Center);
        assert!(d.edit_paragraphs(s, DocParagraphEdit::OutdentList));
        assert_eq!(read(&d, in_cell, 0).0.list_level, 2);
        assert!(d.edit_paragraphs(s, DocParagraphEdit::ToggleList(ListStyle::Bullet)));
        let (raw, f) = read(&d, in_cell, 0);
        assert_eq!(f.effective(raw).list, ListStyle::None);
        d.update_paragraph_style(&id, definition(42.0)).unwrap();
        let (raw, f) = read(&d, in_cell, 0);
        assert_eq!(f.effective(raw).font_size, Some(30.0));
        assert_eq!(f.effective(raw).list, ListStyle::None);
        assert_eq!(f.effective(raw).spacing, definition(42.0).paragraph.spacing);
    }
}
#[test]
fn split_and_empty_destination_merge_preserve_the_entire_native_paragraph_carrier() {
    for in_cell in [false, true] {
        let mut d = seed();
        let id = d.create_paragraph_style(definition(28.0)).unwrap();
        let s = selection(&d, in_cell, 0);
        d.bind_paragraph_style(s, Some(&id)).unwrap();
        d.edit_paragraphs(s, DocParagraphEdit::Heading(None));
        let original = read(&d, in_cell, 0);
        let tail = d.edit_text(s, DocTextEdit::Split).unwrap();
        assert_eq!(read(&d, in_cell, 0), original);
        assert_eq!(read(&d, in_cell, 1), original);
        // Empty left destination takes the absorbed paragraph's FULL carrier.
        d.bind_paragraph_style(selection(&d, in_cell, 0), None)
            .unwrap();
        d.edit_text(tail, DocTextEdit::DeleteBackward).unwrap();
        assert_eq!(read(&d, in_cell, 0), original);
        assert_eq!(
            if in_cell {
                d.block(1)
                    .as_table()
                    .unwrap()
                    .cell_or_default(0, 0)
                    .flat_text()
            } else {
                d.block_flat_text(0)
            },
            "abcd"
        );
    }
}
#[test]
fn definition_update_refreshes_only_bound_native_containers_and_refuses_live_removal() {
    let mut d = seed();
    let id = d.create_paragraph_style(definition(28.0)).unwrap();
    let binding = d.paragraph_style_binding(&id).unwrap();
    let region = d
        .create_region(vec![RegionParagraphContent::default()
            .with_formatting(ParagraphFormatting::default().with_named_style(Some(binding.clone())))
            .with_text(StyledString::with_text("region", RichStyle::plain()))
            .with_props(ParagraphProps::default())])
        .unwrap();
    for in_cell in [false, true] {
        d.bind_paragraph_style(selection(&d, in_cell, 0), Some(&id))
            .unwrap();
    }
    let before = (
        d.block(0).version(),
        d.block(1).version(),
        d.block(2).version(),
        d.region(region).unwrap().version(),
    );
    assert_eq!(d.remove_paragraph_style(&id), Err(DocStyleError::InUse));
    assert!(d.update_paragraph_style(&id, definition(36.0)).unwrap());
    assert!(d.block(0).version() > before.0);
    assert!(d.block(1).version() > before.1);
    assert_eq!(d.block(2).version(), before.2);
    assert!(d.region(region).unwrap().version() > before.3);
    for in_cell in [false, true] {
        let (raw, f) = read(&d, in_cell, 0);
        assert_eq!(f.effective(raw).font_size, Some(36.0));
    }
    assert_eq!(
        d.region(region).unwrap().paragraphs()[0]
            .effective_props()
            .font_size,
        Some(36.0)
    );
    assert_eq!(binding.definition().paragraph.font_size, Some(28.0));
    for in_cell in [false, true] {
        d.bind_paragraph_style(selection(&d, in_cell, 0), None)
            .unwrap();
    }
    d.replace_region_content(region, vec![]).unwrap();
    d.remove_paragraph_style(&id).unwrap();
    drop(d);
    assert_eq!(binding.definition().paragraph.font_size, Some(28.0));
}
#[test]
fn foreign_cross_story_invalid_and_virtual_empty_noops_preserve_revisions() {
    let mut d = seed();
    let mut foreign = RichDocModel::new();
    let id = foreign.create_paragraph_style(definition(20.0)).unwrap();
    let v = d.version();
    assert_eq!(
        d.bind_paragraph_style(selection(&d, false, 0), Some(&id)),
        Err(DocStyleError::UnknownStyle)
    );
    let crossed = DocSelection::new(address(&d, false, 0)).with_anchor(Some(address(&d, true, 0)));
    assert_eq!(
        d.clear_paragraph_direct(crossed),
        Err(DocStyleError::InvalidSelection)
    );
    let mut invalid = address(&d, false, 0);
    if let DocAddress::Document { pos, .. } = &mut invalid {
        *pos = BytePos(999);
    }
    assert_eq!(
        d.clear_paragraph_direct(DocSelection::new(invalid)),
        Err(DocStyleError::InvalidSelection)
    );
    assert_eq!(d.version(), v);
    let mut sparse = RichDocModel::new();
    sparse.push_table(1, 1);
    let addr = sparse
        .address_of(ResolvedDocAddress::Cell {
            caret: CellCaret::new(0, 0, 0, BytePos(0)),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    let s = DocSelection::new(addr);
    let v = sparse.version();
    assert_eq!(sparse.clear_paragraph_direct(s), Ok(false));
    assert_eq!(sparse.bind_paragraph_style(s, None), Ok(false));
    assert_eq!(sparse.version(), v);
    assert!(sparse
        .block(0)
        .as_table()
        .unwrap()
        .cell(openapp_model::CellAddr::new(0, 0))
        .is_none());
}
#[test]
fn full_property_import_over_a_binding_is_explicit_but_legacy_default_noop_stays_silent() {
    let mut d = seed();
    let v = d.version();
    d.set_paragraph_props(0, ParagraphProps::default());
    assert_eq!(d.version(), v);
    let id = d.create_paragraph_style(definition(28.0)).unwrap();
    d.bind_paragraph_style(selection(&d, false, 0), Some(&id))
        .unwrap();
    d.set_paragraph_props(0, ParagraphProps::default());
    let (raw, f) = read(&d, false, 0);
    assert_eq!(f.direct, ParagraphStyleFields::ALL);
    assert_eq!(f.effective(raw), ParagraphProps::default());
    let v = d.version();
    d.set_paragraph_props(0, ParagraphProps::default());
    assert_eq!(d.version(), v);
    let mut raw = ParagraphProps::default()
        .with_list(ListStyle::Bullet)
        .with_list_level(255);
    assert_eq!(
        ParagraphFormatting::default().effective(raw).list_level,
        255
    );
    raw.font_size = Some(f32::NAN);
    assert!(ParagraphFormatting::default()
        .effective(raw)
        .font_size
        .unwrap()
        .is_nan());
}
#[test]
fn format_samples_keep_named_paragraph_snapshot_and_direct_neutral_fields() {
    let mut d = seed();
    let id = d.create_paragraph_style(definition(28.0)).unwrap();
    let source = selection(&d, false, 0);
    d.bind_paragraph_style(source, Some(&id)).unwrap();
    d.edit_paragraphs(source, DocParagraphEdit::Heading(None));
    let sample = d.format_at(source.caret).unwrap();
    assert!(sample.memo_eq(&sample));
    let destination = selection(&d, true, 0);
    assert_eq!(
        d.apply_format(
            destination,
            &sample,
            openapp_text::DocFormatScope::Paragraph
        ),
        Some(true)
    );
    let (raw, f) = read(&d, true, 0);
    assert!(f.memo_eq(sample.paragraph_formatting()));
    assert_eq!(f.effective(raw).font_size, Some(28.0));
    assert_eq!(f.effective(raw).heading, None);
    assert_eq!(
        d.apply_format(
            destination,
            &sample,
            openapp_text::DocFormatScope::Paragraph
        ),
        Some(false)
    );
    d.update_paragraph_style(&id, definition(36.0)).unwrap();
    assert_eq!(
        sample
            .paragraph_formatting()
            .named_style
            .as_ref()
            .unwrap()
            .definition()
            .paragraph
            .font_size,
        Some(28.0)
    );
}
#[test]
fn immutable_paragraph_binding_keeps_send_sync_and_outlives_the_native_model() {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<ParagraphFormatting>();
    send_sync::<openapp_text::ParagraphStyleBinding>();
    let mut d = seed();
    let id = d.create_paragraph_style(definition(28.0)).unwrap();
    let binding = d.paragraph_style_binding(&id).unwrap();
    drop(d);
    assert_eq!(
        std::thread::spawn(move || binding.definition().paragraph.font_size)
            .join()
            .unwrap(),
        Some(28.0)
    );
}
#[test]
fn native_body_and_cell_binding_use_one_history_and_preserve_original_story_state() {
    openapp_widgets_testkit::on_main(|| {
        for in_cell in [false, true] {
            let mut d = seed();
            let id = d.create_paragraph_style(definition(28.0)).unwrap();
            let model = SharedRichDocModel::new(d);
            let area = openapp_widgets::rich_doc_area_shared(model.clone());
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
                width: 640.0,
                height: 320.0,
            })
            .install(openapp_widget::WidgetApp::new_once(move || {
                openapp_widget::WidgetApp::root(area)
            }));
            if in_cell {
                let tree = h
                    .app()
                    .runtime(openapp_platform::WindowId::MAIN)
                    .unwrap()
                    .publish_full_ax_tree();
                let (_, cell) = tree
                    .nodes
                    .iter()
                    .find(|(_, n)| {
                        n.role() == accesskit::Role::Cell
                            && n.row_index() == Some(0)
                            && n.column_index() == Some(0)
                    })
                    .unwrap();
                let b = cell.bounds().unwrap();
                h.click_at(openapp_geo::Point::new(
                    (b.x0 + 20.0) as f32,
                    (b.y0 + 12.0) as f32,
                ));
                h.tick_until_idle();
                assert_eq!(
                    handle.active_cell(),
                    Some((
                        handle.block_id_for_test(1),
                        openapp_model::CellAddr::new(0, 0)
                    ))
                );
            } else {
                handle.select(at(0, 0)..at(0, 4));
            }
            let state = handle.edit_state();
            assert!(
                handle
                    .bind_paragraph_style(model.revision(), Some(&id))
                    .unwrap()
                    .changed
            );
            h.tick_until_idle();
            assert_eq!(handle.edit_state(), state);
            assert_eq!(
                read(&model.borrow_untracked(), in_cell, 0)
                    .1
                    .named_style
                    .as_ref()
                    .unwrap()
                    .id(),
                &id
            );
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(handle.edit_state(), state);
            assert!(read(&model.borrow_untracked(), in_cell, 0)
                .1
                .named_style
                .is_none());
            assert!(!handle.undo());
            assert!(handle.redo());
            h.tick_until_idle();
            assert_eq!(handle.edit_state(), state);
            let revision = model.revision();
            assert!(!handle.clear_paragraph_direct(revision).unwrap().changed);
            assert_eq!(model.revision(), revision);
        }
    });
}
#[test]
fn native_paragraph_input_gates_refuse_without_cancelling_composition_or_history() {
    openapp_widgets_testkit::on_main(|| {
        let mut d = seed();
        let id = d.create_paragraph_style(definition(28.0)).unwrap();
        let model = SharedRichDocModel::new(d);
        let denied = openapp_signals::Signal::new(false);
        let area = openapp_widgets::rich_doc_area_shared(model.clone()).read_only(denied.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 640.0,
            height: 320.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        handle.select(at(0, 0)..at(0, 0));
        let revision = model.revision();
        assert!(matches!(
            handle.bind_paragraph_style(revision - 1, Some(&id)),
            Err(openapp_text::DocTransactionError::StaleRevision { .. })
        ));
        denied.set(true);
        assert!(matches!(
            handle.clear_paragraph_direct(revision),
            Err(openapp_text::DocTransactionError::EditDenied)
        ));
        denied.set(false);
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "n".into(),
            cursor: Some((1, 1)),
        });
        h.tick_until_idle();
        let state = handle.edit_state();
        assert!(matches!(
            handle.bind_paragraph_style(revision, Some(&id)),
            Err(openapp_text::DocTransactionError::Rejected(
                DocStyleError::InputBusy
            ))
        ));
        assert!(matches!(
            handle.clear_paragraph_direct(revision),
            Err(openapp_text::DocTransactionError::Rejected(
                DocStyleError::InputBusy
            ))
        ));
        assert_eq!(model.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "n".into() });
        h.tick_until_idle();
        assert_eq!(model.borrow_untracked().block_flat_text(0), "nabcd");
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().block_flat_text(0), "abcd");
        assert!(!handle.undo());
    });
}
