//! Additional native controls for the one ephemeral paragraph/run fold.
use super::*;
use openapp_text::{ListStyle, ParagraphStyleField, RunStyleField, RunStyleFields};
fn bound(d: &mut RichDocModel, props: ParagraphProps, character: RichStyle) -> ParagraphFormatting {
    let id = d
        .create_paragraph_style(
            DocParagraphStyle::new("Default".into())
                .with_tab_stops(Default::default())
                .with_paragraph(props)
                .with_character(character),
        )
        .unwrap();
    ParagraphFormatting::default().with_named_style(Some(d.paragraph_style_binding(&id).unwrap()))
}
#[test]
fn explicit_run_off_and_valued_clear_override_paragraph_defaults_without_flattening() {
    let mut d = RichDocModel::new();
    let color = Color::rgb(111, 22, 155);
    let formatting = bound(
        &mut d,
        Default::default(),
        RichStyle::plain()
            .with_bold(true)
            .with_color(Some(color))
            .with_font_size(Some(40.0)),
    );
    let mut direct = RunStyleFields::EMPTY;
    for field in [
        RunStyleField::Bold,
        RunStyleField::Color,
        RunStyleField::FontSize,
    ] {
        direct.insert(field);
    }
    let run = RichStyle::plain().with_direct(direct);
    let original = run.clone();
    let resolved = formatting.effective_run(Default::default(), &run);
    assert!(!resolved.bold);
    assert_eq!(resolved.color, None);
    assert_eq!(resolved.font_size, None);
    assert_eq!(run, original);
    let inherited = formatting.effective_run(Default::default(), &RichStyle::plain());
    assert!(inherited.bold);
    assert_eq!(inherited.color, Some(color));
    assert_eq!(inherited.font_size, Some(40.0));
}
#[test]
fn native_original_object_resolves_named_character_and_direct_off_above_paragraph_defaults() {
    let mut d = RichDocModel::new();
    let formatting = bound(
        &mut d,
        Default::default(),
        RichStyle::plain()
            .with_bold(true)
            .with_color(Some(Color::rgb(111, 22, 155)))
            .with_font_size(Some(40.0)),
    );
    let id = d
        .create_character_style(
            DocCharacterStyle::new("Specific".into())
                .with_character(RichStyle::plain().with_font_size(Some(26.0))),
        )
        .unwrap();
    let mut direct = RunStyleFields::EMPTY;
    direct.insert(RunStyleField::Bold);
    direct.insert(RunStyleField::Color);
    let run = RichStyle::plain()
        .with_named_style(Some(d.character_style_binding(&id).unwrap()))
        .with_direct(direct);
    d.push_paragraph("x", run);
    d.insert_object(at(0, 0), Rc::new(7u32));
    let style_id = formatting.named_style.as_ref().unwrap().id().clone();
    d.bind_paragraph_style(point(body(&d, 0, 0)), Some(&style_id))
        .unwrap();
    let provider = Provider(RefCell::new(Vec::new()));
    let mut index = DocLayoutIndex::new();
    index.relayout_with_renderers(&d, &base(), 500.0, None, Some(&provider));
    let measured = &provider.0.borrow()[0];
    assert_eq!(measured.font_size, 26.0);
    assert_eq!(measured.weight, openapp_text::FontWeight::Regular);
    assert_eq!(measured.color, base().color);
    assert_eq!(
        index.entries()[0].shaped().unwrap().placeholder_rects()[0]
            .size
            .width,
        26.0
    );
}
#[test]
fn paragraph_font_property_wins_its_character_default_but_named_run_is_more_specific() {
    let mut d = RichDocModel::new();
    let mut formatting = bound(
        &mut d,
        ParagraphProps::default().with_font_size(Some(32.0)),
        RichStyle::plain().with_font_size(Some(40.0)),
    );
    assert_eq!(
        formatting
            .effective_run(Default::default(), &RichStyle::plain())
            .font_size,
        Some(32.0)
    );
    let id = d
        .create_character_style(
            DocCharacterStyle::new("Specific".into())
                .with_character(RichStyle::plain().with_font_size(Some(26.0))),
        )
        .unwrap();
    let run = RichStyle::plain().with_named_style(Some(d.character_style_binding(&id).unwrap()));
    assert_eq!(
        formatting.effective_run(Default::default(), &run).font_size,
        Some(26.0)
    );
    formatting.direct.insert(ParagraphStyleField::FontSize);
    assert_eq!(
        formatting
            .effective_run(Default::default(), &RichStyle::plain())
            .font_size,
        None
    );
    assert_eq!(
        formatting
            .effective_run(ParagraphProps::default().with_font_size(Some(20.0)), &run)
            .font_size,
        Some(26.0)
    );
}
#[test]
fn named_paragraph_list_marker_uses_the_same_native_default_font_as_its_glyphs() {
    let mut d = RichDocModel::new();
    d.push_paragraph("native", RichStyle::plain());
    let mut value = definition(None);
    value.paragraph.list = ListStyle::Bullet;
    value.character = RichStyle::plain().with_font_size(Some(40.0));
    let id = d.create_paragraph_style(value).unwrap();
    d.bind_paragraph_style(point(body(&d, 0, 0)), Some(&id))
        .unwrap();
    let mut index = DocLayoutIndex::new();
    index.relayout(&d, &base(), 500.0);
    let marker = index.entries()[0]
        .marker
        .as_ref()
        .expect("effective typed list creates original marker");
    assert_eq!(marker.1.height(), height(&marker.0, 40.0));
    assert_eq!(shape(&index, false).height(), height("native", 40.0));
}
#[test]
fn named_paragraph_changes_reprepare_only_the_actual_bound_native_shape() {
    let mut d = RichDocModel::new();
    d.push_paragraph("named", RichStyle::plain());
    d.push_paragraph("unchanged", RichStyle::plain());
    let id = d.create_paragraph_style(definition(Some(32.0))).unwrap();
    d.bind_paragraph_style(point(body(&d, 0, 0)), Some(&id))
        .unwrap();
    let mut index = DocLayoutIndex::new();
    index.relayout(&d, &base(), 500.0);
    let old = Rc::clone(index.entries()[0].shaped().unwrap());
    let other = Rc::clone(index.entries()[1].shaped().unwrap());
    d.update_paragraph_style(&id, definition(Some(48.0)))
        .unwrap();
    index.relayout(&d, &base(), 500.0);
    assert!(!Rc::ptr_eq(&old, index.entries()[0].shaped().unwrap()));
    assert!(Rc::ptr_eq(&other, index.entries()[1].shaped().unwrap()));
    assert_eq!(old.height(), height("named", 32.0));
    assert_eq!(
        index.entries()[0].shaped().unwrap().height(),
        height("named", 48.0)
    );
}
#[test]
fn native_cell_toolbar_projection_reads_effective_typed_paragraph_defaults() {
    let mut d = RichDocModel::new();
    d.push_table(1, 1);
    let mut value = definition(Some(32.0));
    value.paragraph.align = openapp_text::TextAlign::Center;
    let id = d.create_paragraph_style(value).unwrap();
    d.bind_paragraph_style(point(cell(&d, 0)), Some(&id))
        .unwrap();
    let props = d.cell_span_paragraph_props(0, openapp_model::CellAddr::new(0, 0), 0, 0);
    assert_eq!(props.len(), 1);
    assert_eq!(props[0].font_size, Some(32.0));
    assert_eq!(props[0].align, openapp_text::TextAlign::Center);
    assert_eq!(
        d.block(0).as_table().unwrap().cell_or_default(0, 0).paras[0].props,
        ParagraphProps::default()
    );
}

#[test]
fn named_empty_native_list_enter_clears_its_inherited_list_in_one_history_step() {
    crate::common::on_main(|| {
        let mut d = RichDocModel::new();
        d.push_paragraph("", RichStyle::plain());
        let mut value = definition(None);
        value.paragraph.list = openapp_text::ListStyle::Bullet;
        let id = d.create_paragraph_style(value).unwrap();
        d.bind_paragraph_style(point(body(&d, 0, 0)), Some(&id))
            .unwrap();
        let model = SharedRichDocModel::new(d);
        let area = openapp_widgets::rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        let before = model.borrow_untracked().block_count();
        assert_eq!(
            model.borrow_untracked().paragraph(0).effective_props().list,
            openapp_text::ListStyle::Bullet
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Enter,
                modifiers: Default::default(),
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            model.borrow_untracked().block_count(),
            before,
            "Enter on actual empty inherited list clears list rather than splitting"
        );
        assert_eq!(
            model.borrow_untracked().paragraph(0).effective_props().list,
            openapp_text::ListStyle::None
        );
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(
            model.borrow_untracked().paragraph(0).effective_props().list,
            openapp_text::ListStyle::Bullet
        );
        assert_eq!(model.borrow_untracked().block_count(), before);
    });
}

#[test]
fn unbound_paragraph_size_stays_a_base_property_and_keeps_native_empty_object_parity() {
    let formatting = ParagraphFormatting::default();
    let props = ParagraphProps::default().with_font_size(Some(48.0));
    assert_eq!(
        formatting
            .effective_run(props, &RichStyle::plain())
            .font_size,
        None,
        "legacy paragraph size remains separate from a run override"
    );
    let mut d = RichDocModel::new();
    d.push_paragraph("native", RichStyle::plain());
    d.set_paragraph_props(0, props);
    let mut index = DocLayoutIndex::new();
    index.relayout(&d, &base(), 500.0);
    assert_eq!(shape(&index, false).height(), height("native", 48.0));
    let engine = TextLayoutEngine::new();
    let empty = StyledString::with_text("", RichStyle::plain().with_font_size(Some(48.0)));
    let mut cache = openapp_text::ObjectMeasureCache::default();
    let with_objects = engine.layout_styled_with_objects(
        &empty,
        &[],
        &base(),
        500.0,
        Default::default(),
        &mut cache,
        |_, _, _| panic!("empty object list must not measure"),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        with_objects.paragraph().height(),
        height("", 48.0),
        "empty object splice preserves the styled insertion span"
    );
}
