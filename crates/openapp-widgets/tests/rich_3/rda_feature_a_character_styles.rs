//! Native character bindings share body/cell storage, transactions and the real shaper.
use openapp_paint::Color;
use openapp_text::{
    Affinity, BytePos, CellCaret, DocAddress, DocCaret, DocCharacterStyle, DocSelection,
    DocStyleError, DocTextEdit, DocTransactionError, RegionParagraphContent, ResolvedDocAddress,
    RichDocModel, RichStyle, RunFormat, RunStyleField, ShapedRunStyle as _, SharedRichDocModel,
    StyledParagraphCell, StyledString, StyledTextModel as _,
};
use openapp_widgets::rich_doc_area_shared;
fn at(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}
fn body(d: &RichDocModel, b: usize, p: usize) -> DocAddress {
    d.address_of(ResolvedDocAddress::Document {
        caret: at(b, p),
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn cell(d: &RichDocModel, b: usize, p: usize) -> DocAddress {
    d.address_of(ResolvedDocAddress::Cell {
        caret: CellCaret::new(b, 0, 0, BytePos(p)),
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn span(a: DocAddress, b: DocAddress) -> DocSelection {
    DocSelection::new(a).with_anchor(Some(b))
}
fn def(size: f32) -> DocCharacterStyle {
    DocCharacterStyle::new("Named".into()).with_character(
        RichStyle::plain()
            .with_bold(true)
            .with_font_size(Some(size))
            .with_color(Some(Color::rgb(100, 20, 130))),
    )
}
fn read(d: &RichDocModel, b: usize) -> RichStyle {
    d.paragraph(b).text().style_at(BytePos(0)).clone()
}
#[test]
fn named_defaults_direct_off_and_clear_direct_remain_independent() {
    let mut d = RichDocModel::new();
    d.push_paragraph("target", RichStyle::plain());
    let id = d.create_character_style(def(24.0)).unwrap();
    let selection = span(body(&d, 0, 0), body(&d, 0, 6));
    assert_eq!(d.bind_character_style(selection, Some(&id)), Ok(true));
    assert!(read(&d, 0).resolve().bold);
    assert_eq!(read(&d, 0).resolve().size, Some(24.0));
    d.set_run_format(at(0, 0), at(0, 6), RunFormat::Bold, false);
    d.set_run_color(at(0, 0), at(0, 6), None);
    let s = read(&d, 0);
    assert!(!s.resolve().bold);
    assert!(s.resolve().explicit_off.contains(RunStyleField::Bold));
    assert_eq!(s.resolve().color, None);
    assert_eq!(s.resolve().size, Some(24.0));
    let v = d.version();
    d.set_run_format(at(0, 0), at(0, 6), RunFormat::Bold, false);
    assert_eq!(d.version(), v);
    assert_eq!(d.clear_character_direct(selection), Ok(true));
    assert!(read(&d, 0).resolve().bold);
    assert_eq!(read(&d, 0).resolve().color, def(24.0).character.color);
    assert_eq!(d.clear_character_direct(selection), Ok(false));
    assert_eq!(d.bind_character_style(selection, None), Ok(true));
    assert_eq!(read(&d, 0), RichStyle::plain());
}
#[test]
fn cell_binding_never_edits_parked_body_and_refresh_stamps_only_dependents() {
    let mut d = RichDocModel::new();
    d.push_paragraph("body", RichStyle::plain());
    d.push_table(1, 1);
    assert!(d.set_table_cell(
        1,
        openapp_model::CellAddr::new(0, 0),
        StyledParagraphCell::with_text("cell", RichStyle::plain())
    ));
    let id = d.create_character_style(def(20.0)).unwrap();
    let selection = span(cell(&d, 1, 0), cell(&d, 1, 4));
    let untouched = d.block(0).version();
    assert_eq!(d.bind_character_style(selection, Some(&id)), Ok(true));
    let before = d.block(1).version();
    assert_eq!(d.update_character_style(&id, def(30.0)), Ok(true));
    assert!(d.block(1).version() > before);
    assert_eq!(d.block(0).version(), untouched);
    assert_eq!(
        d.block(1).as_table().unwrap().cell_or_default(0, 0).paras[0]
            .text
            .style_at(BytePos(0))
            .resolve()
            .size,
        Some(30.0)
    );
    assert_eq!(read(&d, 0), RichStyle::plain());
    assert_eq!(d.bind_character_style(selection, None), Ok(true));
    d.remove_character_style(&id).unwrap();
}
#[test]
fn body_and_region_references_refresh_and_old_bindings_keep_their_snapshot() {
    let mut d = RichDocModel::new();
    d.push_paragraph("bound", RichStyle::plain());
    d.push_paragraph("unrelated", RichStyle::plain());
    let id = d.create_character_style(def(20.0)).unwrap();
    let binding = d.character_style_binding(&id).unwrap();
    let region = d
        .create_region(vec![RegionParagraphContent::default()
            .with_formatting(Default::default())
            .with_text(StyledString::with_text(
                "header",
                RichStyle::plain().with_named_style(Some(binding.clone())),
            ))])
        .unwrap();
    let sel = span(body(&d, 0, 0), body(&d, 0, 5));
    d.bind_character_style(sel, Some(&id)).unwrap();
    let untouched = d.block(1).version();
    let rv = d.region(region).unwrap().version();
    assert_eq!(d.remove_character_style(&id), Err(DocStyleError::InUse));
    assert!(d.update_character_style(&id, def(32.0)).unwrap());
    assert_eq!(d.block(1).version(), untouched);
    assert!(d.region(region).unwrap().version() > rv);
    assert_eq!(read(&d, 0).resolve().size, Some(32.0));
    assert_eq!(
        d.region(region).unwrap().paragraphs()[0]
            .text()
            .style_at(BytePos(0))
            .resolve()
            .size,
        Some(32.0)
    );
    assert_eq!(binding.definition().character.font_size, Some(20.0));
    drop(d);
    assert_eq!(binding.definition().name, "Named");
}
#[test]
fn binding_preserves_original_inline_object_id_and_payload() {
    let mut d = RichDocModel::new();
    d.push_paragraph("ab", RichStyle::plain());
    let payload: std::rc::Rc<dyn std::any::Any> = std::rc::Rc::new(42u32);
    let (_, object) = d.insert_object(at(0, 1), payload.clone());
    let id = d.create_character_style(def(27.0)).unwrap();
    let sel = span(body(&d, 0, 0), body(&d, 0, 5));
    assert!(d.bind_character_style(sel, Some(&id)).unwrap());
    let (actual, _, held) = d.paragraph(0).text().objects().next().unwrap();
    assert_eq!(actual, object);
    assert!(std::rc::Rc::ptr_eq(&held, &payload));
    assert_eq!(
        d.paragraph(0).text().style_at(BytePos(1)).resolve().size,
        Some(27.0)
    );
    d.clear_character_direct(sel).unwrap();
    assert_eq!(d.paragraph(0).text().objects().next().unwrap().0, object);
}
#[test]
fn invalid_foreign_cross_story_and_collapsed_commands_are_revision_silent() {
    let mut d = RichDocModel::new();
    d.push_paragraph("abc", RichStyle::plain());
    d.push_table(1, 1);
    let mut foreign = RichDocModel::new();
    let other = foreign.create_character_style(def(18.0)).unwrap();
    let id = d.create_character_style(def(20.0)).unwrap();
    let p = body(&d, 0, 0);
    let v = d.version();
    assert_eq!(
        d.bind_character_style(DocSelection::new(p), Some(&id)),
        Ok(false)
    );
    assert_eq!(
        d.bind_character_style(span(p, body(&d, 0, 3)), Some(&other)),
        Err(DocStyleError::UnknownStyle)
    );
    assert_eq!(
        d.bind_character_style(span(p, cell(&d, 1, 0)), Some(&id)),
        Err(DocStyleError::InvalidSelection)
    );
    let mut invalid = p;
    if let DocAddress::Document { pos, .. } = &mut invalid {
        *pos = BytePos(999);
    }
    assert_eq!(
        d.clear_character_direct(DocSelection::new(invalid)),
        Err(DocStyleError::InvalidSelection)
    );
    assert_eq!(d.version(), v);
}
#[test]
fn recursive_named_definition_is_refused_before_bank_or_revision_mutation() {
    let mut d = RichDocModel::new();
    let id = d.create_character_style(def(20.0)).unwrap();
    let mut recursive = def(24.0);
    recursive.character.named_style = Some(d.character_style_binding(&id).unwrap());
    let v = d.version();
    assert_eq!(
        d.create_character_style(recursive.clone()),
        Err(DocStyleError::InvalidDefinition)
    );
    assert_eq!(
        d.update_character_style(&id, recursive),
        Err(DocStyleError::InvalidDefinition)
    );
    assert_eq!(d.version(), v);
}
#[test]
fn empty_split_tail_and_subsequent_typing_keep_native_named_boundary_style() {
    for in_cell in [false, true] {
        let mut d = RichDocModel::new();
        d.push_paragraph("abc", RichStyle::plain());
        d.push_table(1, 1);
        assert!(d.set_table_cell(
            1,
            openapp_model::CellAddr::new(0, 0),
            StyledParagraphCell::with_text("abc", RichStyle::plain())
        ));
        let id = d.create_character_style(def(25.0)).unwrap();
        let addr = |d: &RichDocModel, p| {
            if in_cell {
                cell(d, 1, p)
            } else {
                body(d, 0, p)
            }
        };
        d.bind_character_style(span(addr(&d, 0), addr(&d, 3)), Some(&id))
            .unwrap();
        let selection = DocSelection::new(addr(&d, 3));
        let tail = d.edit_text(selection, DocTextEdit::Split).unwrap();
        d.edit_text(tail, DocTextEdit::Insert("z")).unwrap();
        let style = if in_cell {
            d.block(1).as_table().unwrap().cell_or_default(0, 0).paras[1]
                .text
                .style_at(BytePos(0))
                .clone()
        } else {
            read(&d, 1)
        };
        assert_eq!(style.resolve().size, Some(25.0));
    }
}
#[test]
fn native_body_bind_and_definition_update_share_one_history_and_real_frame() {
    openapp_widgets_testkit::on_main(|| {
        let mut d = RichDocModel::new();
        d.push_paragraph("Named native text", RichStyle::plain());
        let id = d.create_character_style(def(28.0)).unwrap();
        let model = SharedRichDocModel::new(d);
        let area = rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 640.0,
            height: 260.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        handle.select(at(0, 0)..at(0, 17));
        let state = handle.edit_state();
        assert!(
            handle
                .bind_character_style(model.revision(), Some(&id))
                .unwrap()
                .changed
        );
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "f5b-character-bound-native").unwrap();
        assert!(read(&model.borrow_untracked(), 0).resolve().bold);
        assert!(handle.undo());
        assert_eq!(read(&model.borrow_untracked(), 0), RichStyle::plain());
        assert_eq!(handle.edit_state(), state);
        assert!(!handle.undo());
        assert!(handle.redo());
        assert!(
            handle
                .transaction(model.revision(), |draft, _| {
                    draft.update_character_style(&id, def(36.0))?;
                    Ok::<(), DocStyleError>(())
                })
                .unwrap()
                .changed
        );
        assert_eq!(
            read(&model.borrow_untracked(), 0).resolve().size,
            Some(36.0)
        );
        assert!(handle.undo());
        assert_eq!(
            read(&model.borrow_untracked(), 0).resolve().size,
            Some(28.0)
        );
    });
}
#[test]
fn native_cell_binding_keeps_session_parked_body_and_one_undo() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, model, handle, _) = super::rda_wave_a_story_session::mounted_cell_with_seed(
            Some(("cell", RichStyle::plain())),
            "",
        );
        let id = style_in_mounted_cell(&mut h, &model, &handle);
        handle.select_all();
        let state = handle.edit_state();
        // The fixture's style creation is the app's own (undoable) write; the bind adds exactly one step on top.
        let before = handle.history_checkpoint();
        assert!(
            handle
                .bind_character_style(model.revision(), Some(&id))
                .unwrap()
                .changed
        );
        h.tick_until_idle();
        assert_eq!(handle.edit_state(), state);
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .text
                .style_at(BytePos(0))
                .resolve()
                .size,
            Some(25.0)
        );
        assert!(handle.undo());
        assert_eq!(handle.edit_state(), state);
        assert_eq!(
            handle.history_checkpoint(),
            before,
            "one Undo steps back over the whole bind"
        );
        assert!(handle.redo());
    });
}
#[test]
fn native_style_gates_preserve_history_and_addressed_content() {
    for denied in [false, true] {
        let mut d = RichDocModel::new();
        d.push_paragraph("abc", RichStyle::plain());
        let id = d.create_character_style(def(20.0)).unwrap();
        let model = SharedRichDocModel::new(d);
        let denied_flag = openapp_signals::Signal::new(false);
        let area = rich_doc_area_shared(model.clone()).read_only(denied_flag.clone());
        let handle = area.handle();
        handle.select(at(0, 0)..at(0, 3));
        let revision = model.revision();
        assert!(matches!(
            handle.bind_character_style(revision - 1, Some(&id)),
            Err(DocTransactionError::StaleRevision { .. })
        ));
        {
            let _borrow = model.borrow_mut();
            assert!(matches!(
                handle.clear_character_direct(revision),
                Err(DocTransactionError::Borrowed)
            ));
        }
        if denied {
            denied_flag.set(true);
            assert!(matches!(
                handle.bind_character_style(revision, Some(&id)),
                Err(DocTransactionError::EditDenied)
            ));
            assert_eq!(model.revision(), revision);
            assert!(!handle.undo());
        }
    }
}

#[test]
fn live_composition_refuses_named_commands_without_cancelling_native_input() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, model, handle, _) = super::rda_wave_a_story_session::mounted_cell_with_seed(
            Some(("cell", RichStyle::plain())),
            "",
        );
        let id = style_in_mounted_cell(&mut h, &model, &handle);
        let revision = model.revision();
        let state = handle.edit_state();
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "n".into(),
            cursor: Some((1, 1)),
        });
        h.tick_until_idle();
        assert!(matches!(
            handle.bind_character_style(revision, Some(&id)),
            Err(DocTransactionError::Rejected(DocStyleError::InputBusy))
        ));
        assert!(matches!(
            handle.clear_character_direct(revision),
            Err(DocTransactionError::Rejected(DocStyleError::InputBusy))
        ));
        assert_eq!(model.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "n".into() });
        h.tick_until_idle();
        assert!(super::rda_wave_a_story_session::cell_text(&model).contains('n'));
        assert!(handle.undo());
        assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell");
    });
}
#[test]
fn named_body_and_cell_real_object_measure_and_native_shapes_refresh_selectively() {
    use openapp_geo::{
        space::{Local, Rect},
        Size,
    };
    use openapp_text::{
        BlockLayoutKind, DocLayoutIndex, DocObjectRenderer, ObjectMeasureCtx, TextStyle,
    };
    use std::{any::Any, cell::RefCell, rc::Rc};
    struct Provider(RefCell<Vec<TextStyle>>);
    impl DocObjectRenderer for Provider {
        fn measure(&self, _: &dyn Any, ctx: &ObjectMeasureCtx) -> Size {
            self.0.borrow_mut().push(ctx.style.clone());
            Size {
                width: ctx.style.font_size,
                height: ctx.style.font_size,
            }
        }
        fn paint(
            &self,
            _: &dyn Any,
            _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            _: Rect<Local>,
        ) {
        }
    }
    for in_cell in [false, true] {
        let mut d = RichDocModel::new();
        if in_cell {
            d.push_table(1, 1);
            let mut c = StyledParagraphCell::with_text("iiii", RichStyle::plain());
            c.paras[0].text.insert_object(BytePos(0), Rc::new(7u32));
            assert!(d.set_table_cell(0, openapp_model::CellAddr::new(0, 0), c));
        } else {
            d.push_paragraph("iiii", RichStyle::plain());
            d.insert_object(at(0, 0), Rc::new(7u32));
        }
        d.push_paragraph("unrelated", RichStyle::plain());
        let id = d.create_character_style(def(20.0)).unwrap();
        let address = |d: &RichDocModel, p| {
            if in_cell {
                cell(d, 0, p)
            } else {
                body(d, 0, p)
            }
        };
        let selection = span(address(&d, 0), address(&d, 7));
        assert!(d.bind_character_style(selection, Some(&id)).unwrap());
        let provider = Provider(RefCell::new(Vec::new()));
        let mut index = DocLayoutIndex::new();
        let base = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
        index.relayout_with_renderers(&d, &base, 600.0, None, Some(&provider));
        let shape = |index: &DocLayoutIndex| match &index.entries()[0].kind {
            BlockLayoutKind::Table(rows) => rows[0].cells[0].paras[0].shaped.clone(),
            _ => index.entries()[0].shaped().unwrap().clone(),
        };
        let original = shape(&index);
        let unrelated = index.entries()[1].shaped().unwrap().clone();
        assert_eq!(original.placeholder_rects()[0].size.width, 20.0);
        assert_eq!(provider.0.borrow()[0].font_size, 20.0);
        assert_eq!(
            provider.0.borrow()[0].color,
            def(20.0).character.color.unwrap()
        );
        assert!(d.update_character_style(&id, def(32.0)).unwrap());
        index.relayout_with_renderers(&d, &base, 600.0, None, Some(&provider));
        assert_eq!(shape(&index).placeholder_rects()[0].size.width, 32.0);
        assert!(!Rc::ptr_eq(&original, &shape(&index)));
        assert!(Rc::ptr_eq(&unrelated, index.entries()[1].shaped().unwrap()));
        assert_eq!(provider.0.borrow().len(), 2);
        assert_eq!(provider.0.borrow()[1].font_size, 32.0);
        index.relayout_with_renderers(&d, &base, 600.0, None, Some(&provider));
        assert_eq!(provider.0.borrow().len(), 2);
        assert!(Rc::ptr_eq(&unrelated, index.entries()[1].shaped().unwrap()));
    }
}

// Bank creation here is an external managed write and intentionally ends the
// old live cell session. Finish that publication before selecting the actual
// original cell again; the command witnesses start from a settled live target.
fn style_in_mounted_cell(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    model: &SharedRichDocModel,
    handle: &openapp_widgets::RichDocAreaHandle,
) -> openapp_text::CharacterStyleId {
    let id = model
        .borrow_mut()
        .create_character_style(def(25.0))
        .unwrap();
    h.tick_until_idle();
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
        ((b.x0 + b.x1) / 2.0) as f32,
        ((b.y0 + b.y1) / 2.0) as f32,
    ));
    h.tick_until_idle();
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(0, 0)
        ))
    );
    id
}

#[test]
fn empty_native_split_tail_shapes_with_its_named_size_in_body_and_cell() {
    use openapp_geo::LayoutDirection;
    use openapp_paint::Paragraph as _;
    use openapp_text::{BlockLayoutKind, DocLayoutIndex, TextLayoutEngine, TextStyle};
    for in_cell in [false, true] {
        let mut d = RichDocModel::new();
        if in_cell {
            d.push_table(1, 1);
            assert!(d.set_table_cell(
                0,
                openapp_model::CellAddr::new(0, 0),
                StyledParagraphCell::with_text("abc", RichStyle::plain())
            ));
        } else {
            d.push_paragraph("abc", RichStyle::plain());
        }
        let id = d.create_character_style(def(48.0)).unwrap();
        let address = |d: &RichDocModel, p| {
            if in_cell {
                cell(d, 0, p)
            } else {
                body(d, 0, p)
            }
        };
        d.bind_character_style(span(address(&d, 0), address(&d, 3)), Some(&id))
            .unwrap();
        d.edit_text(DocSelection::new(address(&d, 3)), DocTextEdit::Split)
            .unwrap();
        let base = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
        let mut index = DocLayoutIndex::new();
        index.relayout(&d, &base, 600.0);
        let tail = if in_cell {
            let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
                panic!("native table")
            };
            rows[0].cells[0].paras[1].shaped.clone()
        } else {
            index.entries()[1].shaped().unwrap().clone()
        };
        let expected = TextLayoutEngine::new().layout(
            "",
            &base
                .clone()
                .with_font_size(48.0)
                .with_weight(openapp_text::FontWeight::Bold),
            600.0,
            LayoutDirection::Ltr,
        );
        assert_eq!(tail.line_count(), 1);
        assert_eq!(
            tail.intrinsic_size().height,
            expected.intrinsic_size().height
        );
        assert!(tail.intrinsic_size().height > base.font_size * 2.0);
    }
}

#[test]
fn immutable_named_run_values_keep_send_sync_and_outlive_document_on_another_thread() {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<RichStyle>();
    send_sync::<openapp_text::CharacterStyleBinding>();
    let mut d = RichDocModel::new();
    let id = d.create_character_style(def(29.0)).unwrap();
    let style = RichStyle::plain().with_named_style(Some(d.character_style_binding(&id).unwrap()));
    drop(d);
    let resolved = std::thread::spawn(move || style.resolve()).join().unwrap();
    assert_eq!(resolved.size, Some(29.0));
    assert!(resolved.bold);
    assert_eq!(resolved.color, def(29.0).character.color);
}

#[test]
fn named_region_refresh_rebuilds_native_occurrences_and_keeps_unrelated_body_shape() {
    use openapp_geo::{
        space::{Local, Rect},
        Size,
    };
    use openapp_text::{
        DocLayoutIndex, DocObjectRenderer, DocPageLayout, ObjectMeasureCtx, PageRegionBinding,
        PageRegionRole, PageRegionSettings, TextStyle,
    };
    use std::{any::Any, cell::RefCell, rc::Rc};
    struct Provider(RefCell<Vec<f32>>);
    impl DocObjectRenderer for Provider {
        fn measure(&self, _: &dyn Any, ctx: &ObjectMeasureCtx) -> Size {
            self.0.borrow_mut().push(ctx.style.font_size);
            Size {
                width: ctx.style.font_size,
                height: ctx.style.font_size,
            }
        }
        fn paint(
            &self,
            _: &dyn Any,
            _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            _: Rect<Local>,
        ) {
        }
    }
    let mut d = RichDocModel::new();
    d.push_paragraph("unrelated body", RichStyle::plain());
    d.push_page_break();
    d.push_paragraph("second page", RichStyle::plain());
    let id = d.create_character_style(def(72.0)).unwrap();
    let mut text = StyledString::with_text(
        "region",
        RichStyle::plain().with_named_style(Some(d.character_style_binding(&id).unwrap())),
    );
    text.insert_object(BytePos(0), Rc::new(7u32));
    let region = d
        .create_region(vec![RegionParagraphContent::default()
            .with_formatting(Default::default())
            .with_text(text)])
        .unwrap();
    for role in [PageRegionRole::Header, PageRegionRole::Footer] {
        d.set_page_region(
            role,
            Some(
                PageRegionBinding::new(region).with_settings(
                    PageRegionSettings::default()
                        .with_edge_distance(0.0)
                        .with_body_gap(0.0),
                ),
            ),
        )
        .unwrap();
    }
    let provider = Provider(RefCell::new(Vec::new()));
    let base = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
    let mut index = DocLayoutIndex::new();
    index.relayout_with_renderers(&d, &base, 600.0, None, Some(&provider));
    let original_body = index.entries()[0].shaped().unwrap().clone();
    let mut pages = DocPageLayout::new();
    pages.try_paginate(&index, d.page_setup()).unwrap();
    assert_eq!(pages.pages().len(), 2);
    let (_, old_rect, entries) = pages.pages()[0]
        .region_layout(PageRegionRole::Header)
        .unwrap();
    let original_header = entries[0].shaped().unwrap().clone();
    assert_eq!(original_header.placeholder_rects()[0].size.width, 72.0);
    assert!(Rc::ptr_eq(
        &original_header,
        pages.pages()[1]
            .region_layout(PageRegionRole::Footer)
            .unwrap()
            .2[0]
            .shaped()
            .unwrap()
    ));
    assert_eq!(&*provider.0.borrow(), &[72.0]);
    d.update_character_style(&id, def(96.0)).unwrap();
    index.relayout_with_renderers(&d, &base, 600.0, None, Some(&provider));
    pages.try_paginate(&index, d.page_setup()).unwrap();
    let (_, new_rect, entries) = pages.pages()[0]
        .region_layout(PageRegionRole::Header)
        .unwrap();
    let current = entries[0].shaped().unwrap();
    assert_eq!(current.placeholder_rects()[0].size.width, 96.0);
    assert!(!Rc::ptr_eq(&original_header, current));
    assert!(new_rect.size.height > old_rect.size.height);
    assert!(Rc::ptr_eq(
        &original_body,
        index.entries()[0].shaped().unwrap()
    ));
    assert!(Rc::ptr_eq(
        current,
        pages.pages()[1]
            .region_layout(PageRegionRole::Footer)
            .unwrap()
            .2[0]
            .shaped()
            .unwrap()
    ));
    assert_eq!(&*provider.0.borrow(), &[72.0, 96.0]);
    assert_eq!(original_header.placeholder_rects()[0].size.width, 72.0);
}
