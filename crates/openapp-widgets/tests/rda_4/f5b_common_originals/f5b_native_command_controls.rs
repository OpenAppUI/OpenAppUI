//! Shared native body/cell formatting, storage preservation and real mounted history.
use super::*;
use openapp_text::{FormatState, RunFormat, RunStyleField, RunStyleFields, StyledTextModel as _};
fn inherited(in_cell: bool) -> RichDocModel {
    let mut d = RichDocModel::new();
    if in_cell {
        d.push_table(1, 1);
        assert!(d.set_table_cell(
            0,
            openapp_model::CellAddr::new(0, 0),
            StyledParagraphCell::with_text("native", RichStyle::plain())
        ));
    } else {
        d.push_paragraph("native", RichStyle::plain());
    }
    let mut value = definition(None);
    value.character = RichStyle::plain()
        .with_bold(true)
        .with_subscript(true)
        .with_color(Some(Color::rgb(111, 22, 155)))
        .with_font_family(Some("serif".into()));
    let id = d.create_paragraph_style(value).unwrap();
    let address = if in_cell { cell(&d, 0) } else { body(&d, 0, 0) };
    d.bind_paragraph_style(point(address), Some(&id)).unwrap();
    d
}
#[test]
fn both_storage_carriers_author_only_requested_axis_and_script_sibling_above_the_same_defaults() {
    for in_cell in [false, true] {
        let mut d = inherited(in_cell);
        let addr = openapp_model::CellAddr::new(0, 0);
        if in_cell {
            assert!(d.set_cell_run_format(0, addr, 0, 6, RunFormat::Superscript, true));
        } else {
            d.set_run_format(at(0, 0), at(0, 6), RunFormat::Superscript, true);
        }
        let (raw, resolved) = if in_cell {
            let c = d.block(0).as_table().unwrap().cell_or_default(0, 0);
            let p = &c.paras[0];
            let raw = p.text.style_at(BytePos(0)).clone();
            let resolved = p.formatting.effective_run(p.props, &raw);
            (raw, resolved)
        } else {
            let p = d.paragraph(0);
            let raw = p.text().style_at(BytePos(0)).clone();
            (raw.clone(), p.formatting().effective_run(p.props(), &raw))
        };
        assert!(resolved.superscript && !resolved.subscript && resolved.bold);
        assert_eq!(resolved.color, Some(Color::rgb(111, 22, 155)));
        assert_eq!(resolved.font_family.as_deref(), Some("serif"));
        let mut only = RunStyleFields::EMPTY;
        only.insert(RunStyleField::Superscript);
        only.insert(RunStyleField::Subscript);
        assert_eq!(raw.direct, only);
        assert_eq!(raw.color, None);
        assert_eq!(raw.font_family, None);
        assert!(!raw.bold);
        let revision = d.version();
        if in_cell {
            assert!(!d.set_cell_run_format(0, addr, 0, 6, RunFormat::Superscript, true));
        } else {
            d.set_run_format(at(0, 0), at(0, 6), RunFormat::Superscript, true);
        }
        assert_eq!(d.version(), revision);
    }
}
#[test]
fn real_model_run_rewrite_preserves_object_payload_identity_and_object_only_noop() {
    for in_cell in [false, true] {
        let mut d = inherited(in_cell);
        let original = Rc::new(71_u64);
        let payload: Rc<dyn Any> = original.clone();
        let target = if in_cell { cell(&d, 2) } else { body(&d, 0, 2) };
        let (_, id) = d.insert_object_selection(point(target), payload).unwrap();
        let revision = d.version();
        if in_cell {
            assert!(!d.set_cell_run_color(0, openapp_model::CellAddr::new(0, 0), 2, 5, None));
        } else {
            d.set_run_color(at(0, 2), at(0, 5), None);
        }
        assert_eq!(
            d.version(),
            revision,
            "object-only inherited span cannot author formatting or history"
        );
        if in_cell {
            assert!(d.set_cell_run_color(0, openapp_model::CellAddr::new(0, 0), 0, 9, None));
            let c = d.block(0).as_table().unwrap().cell_or_default(0, 0);
            let p = &c.paras[0];
            assert_eq!(p.text.objects().next().unwrap().0, id);
            assert!(Rc::ptr_eq(
                &p.text
                    .objects()
                    .next()
                    .unwrap()
                    .2
                    .downcast::<u64>()
                    .unwrap(),
                &original
            ));
            assert_eq!(
                p.formatting
                    .effective_run(p.props, p.text.style_at(BytePos(0)))
                    .color,
                None
            );
        } else {
            d.set_run_color(at(0, 0), at(0, 9), None);
            let p = d.paragraph(0);
            let (object, _, payload) = p.text().objects().next().unwrap();
            assert_eq!(object, id);
            assert!(Rc::ptr_eq(&payload.downcast::<u64>().unwrap(), &original));
            assert_eq!(
                p.formatting()
                    .effective_run(p.props(), p.text().style_at(BytePos(0)))
                    .color,
                None
            );
        }
    }
}
#[test]
fn absolute_valued_clear_remains_explicit_when_the_original_named_definition_changes() {
    let mut d = inherited(false);
    let id = d
        .paragraph(0)
        .formatting()
        .named_style
        .as_ref()
        .unwrap()
        .id()
        .clone();
    d.set_run_color(at(0, 0), at(0, 6), None);
    let mut changed = definition(None);
    changed.character = RichStyle::plain()
        .with_bold(true)
        .with_color(Some(Color::rgb(5, 120, 35)));
    assert!(d.update_paragraph_style(&id, changed).unwrap());
    assert_eq!(
        d.span_run_color(at(0, 0), at(0, 6)).uniform().flatten(),
        None
    );
    assert_eq!(
        d.span_run_format(at(0, 0), at(0, 6), RunFormat::Bold),
        Some(FormatState::On)
    );
    let raw = d.paragraph(0).text().style_at(BytePos(0));
    assert!(raw.direct.contains(RunStyleField::Color));
    assert!(!raw.direct.contains(RunStyleField::Bold));
}
#[test]
fn mounted_legacy_value_noop_after_undo_keeps_real_redo_available() {
    crate::common::on_main(|| {
        let mut d = RichDocModel::new();
        d.push_paragraph("native", RichStyle::plain());
        let model = SharedRichDocModel::new(d);
        let area = openapp_widgets::rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        assert!(h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree()
            .nodes
            .iter()
            .any(|(_, n)| n.role() == accesskit::Role::TextRun && n.bounds().is_some()));
        handle.select(at(0, 0)..at(0, 6));
        let blue = Color::rgb(15, 80, 190);
        handle.set_color(Some(blue));
        assert!(handle.undo());
        let revision = model.revision();
        handle.set_color(None);
        assert_eq!(model.revision(), revision);
        assert!(
            handle.redo(),
            "unchanged legacy formatting must preserve the existing real redo step"
        );
        assert_eq!(
            model
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .color,
            Some(blue)
        );
    });
}
#[test]
fn mounted_body_format_preserves_unrelated_native_shape_and_block_version() {
    crate::common::on_main(|| {
        let mut d = inherited(false);
        d.push_paragraph("unrelated", RichStyle::plain());
        let model = SharedRichDocModel::new(d);
        let area = openapp_widgets::rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let _h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        let mut index = DocLayoutIndex::new();
        index.relayout(&model.borrow_untracked(), &base(), 500.0);
        let shape = index.entries()[1].shaped().unwrap().clone();
        let version = model.borrow_untracked().block(1).version();
        handle.select(at(0, 0)..at(0, 6));
        handle.set_format(RunFormat::Bold, false);
        index.relayout(&model.borrow_untracked(), &base(), 500.0);
        assert_eq!(model.borrow_untracked().block(1).version(), version);
        assert!(Rc::ptr_eq(index.entries()[1].shaped().unwrap(), &shape));
        assert_eq!(handle.caret_format().bold, FormatState::Off);
    });
}
#[test]
fn actual_pending_absolute_off_in_inherited_on_paragraph_types_one_direct_axis() {
    crate::common::on_main(|| {
        let model = SharedRichDocModel::new(inherited(false));
        let area = openapp_widgets::rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
        let owner = rt.root().unwrap();
        openapp_widgets_testkit::drive::focus(&mut h, owner);
        handle.set_caret(at(0, 6));
        assert!(handle.set_format(RunFormat::Bold, false));
        h.type_str("z");
        let d = model.borrow_untracked();
        assert_eq!(d.paragraph(0).text().as_str(), "nativez");
        let p = d.paragraph(0);
        assert!(
            p.formatting()
                .effective_run(p.props(), p.text().style_at(BytePos(0)))
                .bold
        );
        let run = p.text().style_at(BytePos(6));
        assert!(!p.formatting().effective_run(p.props(), run).bold);
        let mut only = RunStyleFields::EMPTY;
        only.insert(RunStyleField::Bold);
        assert_eq!(run.direct, only);
        assert_eq!(run.color, None);
    });
}
